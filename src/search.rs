use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use rand::{SeedableRng, rngs::StdRng};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::crypto::{
    Network, NetworkFamily, VanityPattern, benchmark_secret, derive_from_mnemonic,
    derive_secret_from_mnemonic, matches_pattern, mnemonic_from_entropy, parse_mnemonic,
    random_mnemonic_entropy_with, random_mnemonic_with, random_secret_with, secret_matches_pattern,
    wallet_from_secret,
};

const MNEMONIC_GPU_BATCH_SIZE: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComputeBackend {
    Cpu,
    Gpu,
}

impl ComputeBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU / OpenCL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchMode {
    PrivateKey,
    NewMnemonic,
    ExistingMnemonic,
}

impl SearchMode {
    pub const ALL: [Self; 3] = [Self::PrivateKey, Self::NewMnemonic, Self::ExistingMnemonic];

    pub fn label(self) -> &'static str {
        match self {
            Self::PrivateKey => "独立私钥",
            Self::NewMnemonic => "新 Web3 钱包",
            Self::ExistingMnemonic => "已有助记词扫描",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::PrivateKey => "高速生成独立密钥，只筛选当前网络地址。",
            Self::NewMnemonic => "生成新的 12 词助记词，可指定 GPU 筛选标准路径 Index 0。",
            Self::ExistingMnemonic => "保留现有助记词，扫描指定网络的地址索引。",
        }
    }

    pub fn supports_threads(self) -> bool {
        self != Self::ExistingMnemonic
    }

    pub fn supports_gpu(self) -> bool {
        self != Self::ExistingMnemonic
    }
}

#[derive(Debug, Clone)]
pub struct SearchConfig {
    pub mode: SearchMode,
    pub network: Network,
    pub pattern: VanityPattern,
    pub threads: usize,
    pub mnemonic: String,
    pub passphrase: String,
    pub start_index: u32,
    pub max_index: u32,
    pub backend: ComputeBackend,
    pub gpu_device: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub network: Network,
    pub requested_prefix: String,
    pub requested_suffix: String,
    pub address: String,
    pub private_key: String,
    pub private_key_format: String,
    pub secret_key_hex: String,
    pub public_key: String,
    pub mnemonic: Option<String>,
    pub derivation_path: Option<String>,
    pub index: Option<u32>,
    pub attempts: u64,
    pub elapsed_seconds: f64,
    pub average_rate: f64,
    pub compute_backend: String,
}

#[derive(Debug, Clone)]
pub enum SearchEvent {
    Progress {
        attempts: u64,
        rate: f64,
        elapsed_seconds: f64,
    },
    Found(Box<SearchResult>),
    Stopped {
        attempts: u64,
        elapsed_seconds: f64,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub enum BenchmarkEvent {
    Complete {
        attempts: u64,
        elapsed_seconds: f64,
        rate: f64,
        gpu_filter_rate: Option<f64>,
    },
    Error(String),
}

pub struct SearchHandle {
    stop: Arc<AtomicBool>,
}

impl SearchHandle {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct MnemonicCandidate {
    entropy: [u8; 16],
    secret: [u8; 32],
}

impl Drop for MnemonicCandidate {
    fn drop(&mut self) {
        self.entropy.zeroize();
        self.secret.zeroize();
    }
}

fn spawn_mnemonic_candidate_workers(
    network: Network,
    passphrase: String,
    threads: usize,
    stop: Arc<AtomicBool>,
) -> Receiver<Result<MnemonicCandidate, String>> {
    let (candidate_tx, candidate_rx) = mpsc::sync_channel(MNEMONIC_GPU_BATCH_SIZE * 2);
    for _ in 0..threads.max(1) {
        let candidate_tx = candidate_tx.clone();
        let passphrase = Zeroizing::new(passphrase.clone());
        let stop = stop.clone();
        thread::spawn(move || {
            let mut rng = StdRng::from_entropy();
            while !stop.load(Ordering::Relaxed) {
                let entropy = random_mnemonic_entropy_with(&mut rng);
                let mnemonic = match mnemonic_from_entropy(&entropy) {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = candidate_tx.send(Err(error));
                        return;
                    }
                };
                let secret =
                    match derive_secret_from_mnemonic(&mnemonic, passphrase.as_str(), network, 0) {
                        Ok(value) => value,
                        Err(error) => {
                            let _ = candidate_tx.send(Err(error));
                            return;
                        }
                    };
                let candidate = MnemonicCandidate { entropy, secret };
                if candidate_tx.send(Ok(candidate)).is_err() {
                    return;
                }
            }
        });
    }
    drop(candidate_tx);
    candidate_rx
}

fn collect_mnemonic_batch(
    receiver: &Receiver<Result<MnemonicCandidate, String>>,
    stop: &AtomicBool,
) -> Result<Option<Vec<MnemonicCandidate>>, String> {
    let mut batch = Vec::with_capacity(MNEMONIC_GPU_BATCH_SIZE);
    while batch.len() < MNEMONIC_GPU_BATCH_SIZE {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(candidate)) => batch.push(candidate),
            Ok(Err(error)) => return Err(error),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err("助记词候选生成线程意外结束".into());
            }
        }
    }
    Ok(Some(batch))
}

fn filter_mnemonic_batch(
    session: &mut crate::gpu::MnemonicBatchSession,
    batch: &[MnemonicCandidate],
) -> Result<Option<usize>, String> {
    let mut secrets: Vec<[u8; 32]> = batch.iter().map(|candidate| candidate.secret).collect();
    let result = session.filter(&secrets);
    secrets.zeroize();
    result
}

fn spawn_new_mnemonic_gpu_search(
    config: SearchConfig,
    stop: Arc<AtomicBool>,
    tx: Sender<SearchEvent>,
) {
    thread::spawn(move || {
        if let Err(error) = run_new_mnemonic_gpu_search(&config, stop.clone(), tx.clone())
            && !stop.load(Ordering::Relaxed)
        {
            stop.store(true, Ordering::Relaxed);
            let _ = tx.send(SearchEvent::Error(error));
        }
    });
}

fn run_new_mnemonic_gpu_search(
    config: &SearchConfig,
    stop: Arc<AtomicBool>,
    tx: Sender<SearchEvent>,
) -> Result<(), String> {
    let receiver = spawn_mnemonic_candidate_workers(
        config.network,
        config.passphrase.clone(),
        config.threads,
        stop.clone(),
    );
    let mut session = crate::gpu::MnemonicBatchSession::start(
        config.network,
        &config.pattern,
        config.gpu_device,
    )?;
    let started = Instant::now();
    let mut attempts = 0_u64;

    while !stop.load(Ordering::Relaxed) {
        let Some(batch) = collect_mnemonic_batch(&receiver, &stop)? else {
            return Ok(());
        };
        let match_index = filter_mnemonic_batch(&mut session, &batch)?;
        attempts += batch.len() as u64;
        let elapsed = started.elapsed().as_secs_f64();
        let rate = attempts as f64 / elapsed.max(0.001);

        if let Some(index) = match_index {
            let candidate = batch
                .get(index)
                .ok_or_else(|| "GPU 返回的助记词候选索引越界".to_string())?;
            let mnemonic = mnemonic_from_entropy(&candidate.entropy)?;
            let mut verified_secret =
                derive_secret_from_mnemonic(&mnemonic, &config.passphrase, config.network, 0)?;
            if verified_secret != candidate.secret {
                verified_secret.zeroize();
                return Err("GPU 候选对应的助记词私钥复核失败，已拒绝导出".into());
            }
            let wallet = wallet_from_secret(&verified_secret, config.network);
            verified_secret.zeroize();
            let wallet = wallet?;
            if !matches_pattern(&wallet.address, config.network, &config.pattern) {
                return Err("GPU 助记词命中结果未通过 Rust 地址复核，已拒绝导出".into());
            }
            let words = mnemonic.to_string();
            if !stop.swap(true, Ordering::SeqCst) {
                let result = build_result(
                    config.network,
                    &config.pattern,
                    wallet,
                    Some(words),
                    Some(config.network.path(0)),
                    Some(0),
                    ResultStats {
                        attempts,
                        elapsed_seconds: elapsed,
                        compute_backend: &format!(
                            "GPU / OpenCL 混合 · CPU BIP39 · GPU {}",
                            config.gpu_device
                        ),
                        rate_override: Some(rate),
                    },
                );
                let _ = tx.send(SearchEvent::Found(Box::new(result)));
            }
            return Ok(());
        }

        let _ = tx.send(SearchEvent::Progress {
            attempts,
            rate,
            elapsed_seconds: elapsed,
        });
    }
    Ok(())
}

fn mnemonic_gpu_benchmark_pattern(network: Network) -> VanityPattern {
    let suffix = match network.family() {
        NetworkFamily::Evm => "000000000000",
        NetworkFamily::BitcoinSegwit => "qqqqqqqqqqqq",
        NetworkFamily::Tron | NetworkFamily::Base58P2pkh | NetworkFamily::Solana => "111111111111",
    };
    VanityPattern {
        prefix: String::new(),
        suffix: suffix.into(),
    }
}

fn spawn_new_mnemonic_gpu_benchmark(
    network: Network,
    threads: usize,
    gpu_device: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<BenchmarkEvent>,
) {
    thread::spawn(move || {
        if let Err(error) =
            run_new_mnemonic_gpu_benchmark(network, threads, gpu_device, stop.clone(), tx.clone())
            && !stop.load(Ordering::Relaxed)
        {
            stop.store(true, Ordering::Relaxed);
            let _ = tx.send(BenchmarkEvent::Error(error));
        }
    });
}

fn run_new_mnemonic_gpu_benchmark(
    network: Network,
    threads: usize,
    gpu_device: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<BenchmarkEvent>,
) -> Result<(), String> {
    let pattern = mnemonic_gpu_benchmark_pattern(network);
    let receiver = spawn_mnemonic_candidate_workers(network, String::new(), threads, stop.clone());
    let mut session = crate::gpu::MnemonicBatchSession::start(network, &pattern, gpu_device)?;

    let Some(warmup) = collect_mnemonic_batch(&receiver, &stop)? else {
        return Ok(());
    };
    let _ = filter_mnemonic_batch(&mut session, &warmup)?;
    drop(warmup);

    let started = Instant::now();
    let duration = Duration::from_millis(1_500);
    let mut attempts = 0_u64;
    let mut gpu_filter_seconds = 0.0_f64;
    while started.elapsed() < duration && !stop.load(Ordering::Relaxed) {
        let Some(batch) = collect_mnemonic_batch(&receiver, &stop)? else {
            return Ok(());
        };
        let gpu_started = Instant::now();
        let _ = filter_mnemonic_batch(&mut session, &batch)?;
        gpu_filter_seconds += gpu_started.elapsed().as_secs_f64();
        attempts += batch.len() as u64;
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let elapsed_seconds = started.elapsed().as_secs_f64();
    let rate = attempts as f64 / elapsed_seconds.max(0.001);
    let _ = tx.send(BenchmarkEvent::Complete {
        attempts,
        elapsed_seconds,
        rate,
        gpu_filter_rate: (gpu_filter_seconds > 0.0).then_some(attempts as f64 / gpu_filter_seconds),
    });
    Ok(())
}

pub fn spawn_search(config: SearchConfig, tx: Sender<SearchEvent>) -> SearchHandle {
    let stop = Arc::new(AtomicBool::new(false));

    if config.backend == ComputeBackend::Gpu {
        match config.mode {
            SearchMode::PrivateKey => crate::gpu::spawn_search(
                config.network,
                config.pattern,
                config.gpu_device,
                stop.clone(),
                tx,
            ),
            SearchMode::NewMnemonic => spawn_new_mnemonic_gpu_search(config, stop.clone(), tx),
            SearchMode::ExistingMnemonic => {
                stop.store(true, Ordering::Relaxed);
                let _ = tx.send(SearchEvent::Error(
                    "已有助记词索引扫描暂不支持 GPU 后端".into(),
                ));
            }
        }
        return SearchHandle { stop };
    }

    let attempts = Arc::new(AtomicU64::new(0));
    let started = Instant::now();

    spawn_telemetry(stop.clone(), attempts.clone(), tx.clone(), started);

    match config.mode {
        SearchMode::PrivateKey => {
            for _ in 0..config.threads.max(1) {
                let config = config.clone();
                let tx = tx.clone();
                let stop = stop.clone();
                let attempts = attempts.clone();
                thread::spawn(move || {
                    let mut rng = StdRng::from_entropy();
                    let mut pending_attempts = 0_u64;
                    while !stop.load(Ordering::Relaxed) {
                        let mut secret = random_secret_with(config.network, &mut rng);
                        pending_attempts += 1;
                        match secret_matches_pattern(&secret, config.network, &config.pattern) {
                            Ok(true) => match wallet_from_secret(&secret, config.network) {
                                Ok(wallet) => {
                                    let count = attempts
                                        .fetch_add(pending_attempts, Ordering::Relaxed)
                                        + pending_attempts;
                                    pending_attempts = 0;
                                    if !stop.swap(true, Ordering::SeqCst) {
                                        let elapsed = started.elapsed().as_secs_f64();
                                        let result = build_result(
                                            config.network,
                                            &config.pattern,
                                            wallet,
                                            None,
                                            None,
                                            None,
                                            ResultStats {
                                                attempts: count,
                                                elapsed_seconds: elapsed,
                                                compute_backend: ComputeBackend::Cpu.label(),
                                                rate_override: None,
                                            },
                                        );
                                        let _ = tx.send(SearchEvent::Found(Box::new(result)));
                                    }
                                }
                                Err(error) => {
                                    stop.store(true, Ordering::Relaxed);
                                    let _ = tx.send(SearchEvent::Error(error));
                                }
                            },
                            Ok(false) => {}
                            Err(error) => {
                                stop.store(true, Ordering::Relaxed);
                                let _ = tx.send(SearchEvent::Error(error));
                            }
                        }
                        if pending_attempts >= 256 {
                            attempts.fetch_add(pending_attempts, Ordering::Relaxed);
                            pending_attempts = 0;
                        }
                        secret.zeroize();
                    }
                    if pending_attempts > 0 {
                        attempts.fetch_add(pending_attempts, Ordering::Relaxed);
                    }
                });
            }
        }
        SearchMode::NewMnemonic => {
            for _ in 0..config.threads.max(1) {
                let config = config.clone();
                let tx = tx.clone();
                let stop = stop.clone();
                let attempts = attempts.clone();
                thread::spawn(move || {
                    let mut rng = StdRng::from_entropy();
                    while !stop.load(Ordering::Relaxed) {
                        let mnemonic = match random_mnemonic_with(&mut rng) {
                            Ok(value) => value,
                            Err(error) => {
                                stop.store(true, Ordering::Relaxed);
                                let _ = tx.send(SearchEvent::Error(error));
                                return;
                            }
                        };
                        let count = attempts.fetch_add(1, Ordering::Relaxed) + 1;
                        match derive_from_mnemonic(&mnemonic, &config.passphrase, config.network, 0)
                        {
                            Ok(wallet)
                                if matches_pattern(
                                    &wallet.address,
                                    config.network,
                                    &config.pattern,
                                ) =>
                            {
                                if !stop.swap(true, Ordering::SeqCst) {
                                    let elapsed = started.elapsed().as_secs_f64();
                                    let result = build_result(
                                        config.network,
                                        &config.pattern,
                                        wallet,
                                        Some(mnemonic.to_string()),
                                        Some(config.network.path(0)),
                                        Some(0),
                                        ResultStats {
                                            attempts: count,
                                            elapsed_seconds: elapsed,
                                            compute_backend: ComputeBackend::Cpu.label(),
                                            rate_override: None,
                                        },
                                    );
                                    let _ = tx.send(SearchEvent::Found(Box::new(result)));
                                }
                            }
                            Ok(_) => {}
                            Err(error) => {
                                stop.store(true, Ordering::Relaxed);
                                let _ = tx.send(SearchEvent::Error(error));
                            }
                        }
                    }
                });
            }
        }
        SearchMode::ExistingMnemonic => {
            let worker_stop = stop.clone();
            thread::spawn(move || {
                let mnemonic = match parse_mnemonic(&config.mnemonic) {
                    Ok(value) => value,
                    Err(error) => {
                        worker_stop.store(true, Ordering::Relaxed);
                        let _ = tx.send(SearchEvent::Error(error));
                        return;
                    }
                };

                for index in config.start_index..=config.max_index {
                    if worker_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let count = attempts.fetch_add(1, Ordering::Relaxed) + 1;
                    match derive_from_mnemonic(&mnemonic, &config.passphrase, config.network, index)
                    {
                        Ok(wallet)
                            if matches_pattern(
                                &wallet.address,
                                config.network,
                                &config.pattern,
                            ) =>
                        {
                            worker_stop.store(true, Ordering::Relaxed);
                            let elapsed = started.elapsed().as_secs_f64();
                            let result = build_result(
                                config.network,
                                &config.pattern,
                                wallet,
                                Some(mnemonic.to_string()),
                                Some(config.network.path(index)),
                                Some(index),
                                ResultStats {
                                    attempts: count,
                                    elapsed_seconds: elapsed,
                                    compute_backend: ComputeBackend::Cpu.label(),
                                    rate_override: None,
                                },
                            );
                            let _ = tx.send(SearchEvent::Found(Box::new(result)));
                            return;
                        }
                        Ok(_) => {}
                        Err(error) => {
                            worker_stop.store(true, Ordering::Relaxed);
                            let _ = tx.send(SearchEvent::Error(error));
                            return;
                        }
                    }
                }

                if !worker_stop.swap(true, Ordering::Relaxed) {
                    let _ = tx.send(SearchEvent::Stopped {
                        attempts: attempts.load(Ordering::Relaxed),
                        elapsed_seconds: started.elapsed().as_secs_f64(),
                    });
                }
            });
        }
    }

    SearchHandle { stop }
}

pub fn spawn_benchmark(
    network: Network,
    mode: SearchMode,
    threads: usize,
    backend: ComputeBackend,
    gpu_device: usize,
    tx: Sender<BenchmarkEvent>,
) -> SearchHandle {
    let stop = Arc::new(AtomicBool::new(false));

    if backend == ComputeBackend::Gpu {
        match mode {
            SearchMode::PrivateKey => {
                crate::gpu::spawn_benchmark(network, gpu_device, stop.clone(), tx)
            }
            SearchMode::NewMnemonic => {
                spawn_new_mnemonic_gpu_benchmark(network, threads, gpu_device, stop.clone(), tx)
            }
            SearchMode::ExistingMnemonic => {
                stop.store(true, Ordering::Relaxed);
                let _ = tx.send(BenchmarkEvent::Error(
                    "已有助记词索引扫描暂不支持 GPU 测速".into(),
                ));
            }
        }
        return SearchHandle { stop };
    }

    let attempts = Arc::new(AtomicU64::new(0));
    let started = Instant::now();
    let duration = Duration::from_millis(1_500);
    let deadline = started + duration;
    let worker_count = if mode.supports_threads() {
        threads.max(1)
    } else {
        1
    };

    for worker in 0..worker_count {
        let stop = stop.clone();
        let attempts = attempts.clone();
        let tx = tx.clone();
        thread::spawn(move || {
            let mut rng = StdRng::from_entropy();
            let mut pending_attempts = 0_u64;
            let test_mnemonic = match mode {
                SearchMode::ExistingMnemonic => match parse_mnemonic(
                    "test test test test test test test test test test test junk",
                ) {
                    Ok(value) => Some(value),
                    Err(error) => {
                        stop.store(true, Ordering::Relaxed);
                        let _ = tx.send(BenchmarkEvent::Error(error));
                        return;
                    }
                },
                _ => None,
            };
            let mut index = worker as u32;

            while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
                let result = match mode {
                    SearchMode::PrivateKey => {
                        let mut secret = random_secret_with(network, &mut rng);
                        let result = benchmark_secret(&secret, network);
                        secret.zeroize();
                        result
                    }
                    SearchMode::NewMnemonic => {
                        random_mnemonic_with(&mut rng).and_then(|mnemonic| {
                            derive_from_mnemonic(&mnemonic, "", network, 0).map(|_| ())
                        })
                    }
                    SearchMode::ExistingMnemonic => derive_from_mnemonic(
                        test_mnemonic.as_ref().expect("benchmark mnemonic"),
                        "",
                        network,
                        index,
                    )
                    .map(|_| ()),
                };

                match result {
                    Ok(()) => {
                        pending_attempts += 1;
                        if pending_attempts >= 256 {
                            attempts.fetch_add(pending_attempts, Ordering::Relaxed);
                            pending_attempts = 0;
                        }
                        index = index.wrapping_add(worker_count as u32);
                    }
                    Err(error) => {
                        stop.store(true, Ordering::Relaxed);
                        let _ = tx.send(BenchmarkEvent::Error(error));
                        return;
                    }
                }
            }
            if pending_attempts > 0 {
                attempts.fetch_add(pending_attempts, Ordering::Relaxed);
            }
        });
    }

    {
        let stop = stop.clone();
        let attempts = attempts.clone();
        thread::spawn(move || {
            thread::sleep(duration + Duration::from_millis(80));
            if stop.swap(true, Ordering::Relaxed) {
                return;
            }
            let elapsed_seconds = started.elapsed().as_secs_f64();
            let count = attempts.load(Ordering::Relaxed);
            let _ = tx.send(BenchmarkEvent::Complete {
                attempts: count,
                elapsed_seconds,
                rate: count as f64 / elapsed_seconds.max(0.001),
                gpu_filter_rate: None,
            });
        });
    }

    SearchHandle { stop }
}

fn spawn_telemetry(
    stop: Arc<AtomicBool>,
    attempts: Arc<AtomicU64>,
    tx: Sender<SearchEvent>,
    started: Instant,
) {
    thread::spawn(move || {
        let mut last_count = 0_u64;
        let mut last_tick = Instant::now();
        let mut smoothed_rate = 0.0_f64;

        while !stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(350));
            let now = Instant::now();
            let count = attempts.load(Ordering::Relaxed);
            let delta_seconds = now.duration_since(last_tick).as_secs_f64().max(0.001);
            let instant_rate = count.saturating_sub(last_count) as f64 / delta_seconds;
            smoothed_rate = if smoothed_rate == 0.0 {
                instant_rate
            } else {
                smoothed_rate * 0.62 + instant_rate * 0.38
            };
            last_count = count;
            last_tick = now;

            if tx
                .send(SearchEvent::Progress {
                    attempts: count,
                    rate: smoothed_rate,
                    elapsed_seconds: started.elapsed().as_secs_f64(),
                })
                .is_err()
            {
                return;
            }
        }
    });
}

pub(crate) struct ResultStats<'a> {
    pub attempts: u64,
    pub elapsed_seconds: f64,
    pub compute_backend: &'a str,
    pub rate_override: Option<f64>,
}

pub(crate) fn build_result(
    network: Network,
    pattern: &VanityPattern,
    wallet: crate::crypto::WalletMaterial,
    mnemonic: Option<String>,
    derivation_path: Option<String>,
    index: Option<u32>,
    stats: ResultStats<'_>,
) -> SearchResult {
    SearchResult {
        network,
        requested_prefix: pattern.prefix.clone(),
        requested_suffix: pattern.suffix.clone(),
        address: wallet.address,
        private_key: wallet.private_key,
        private_key_format: wallet.private_key_format.into(),
        secret_key_hex: hex::encode(wallet.secret_bytes),
        public_key: wallet.public_key,
        mnemonic,
        derivation_path,
        index,
        attempts: stats.attempts,
        elapsed_seconds: stats.elapsed_seconds,
        average_rate: stats
            .rate_override
            .filter(|rate| *rate > 0.0)
            .unwrap_or_else(|| stats.attempts as f64 / stats.elapsed_seconds.max(0.001)),
        compute_backend: stats.compute_backend.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn private_key_search_emits_a_matching_result() {
        let (tx, rx) = mpsc::channel();
        let handle = spawn_search(
            SearchConfig {
                mode: SearchMode::PrivateKey,
                network: Network::Ethereum,
                pattern: VanityPattern {
                    prefix: String::new(),
                    suffix: "a".into(),
                },
                threads: 1,
                mnemonic: String::new(),
                passphrase: String::new(),
                start_index: 0,
                max_index: 0,
                backend: ComputeBackend::Cpu,
                gpu_device: 0,
            },
            tx,
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(SearchEvent::Found(result)) => {
                    assert!(result.address.ends_with('a'));
                    assert_eq!(result.secret_key_hex.len(), 64);
                    break;
                }
                Ok(SearchEvent::Progress { .. }) => {}
                Ok(other) => panic!("unexpected event: {other:?}"),
                Err(error) => panic!("search timed out: {error}"),
            }
        }
        handle.cancel();
    }

    #[test]
    fn private_key_search_emits_a_prefix_matching_result() {
        let (tx, rx) = mpsc::channel();
        let handle = spawn_search(
            SearchConfig {
                mode: SearchMode::PrivateKey,
                network: Network::Ethereum,
                pattern: VanityPattern {
                    prefix: "a".into(),
                    suffix: String::new(),
                },
                threads: 1,
                mnemonic: String::new(),
                passphrase: String::new(),
                start_index: 0,
                max_index: 0,
                backend: ComputeBackend::Cpu,
                gpu_device: 0,
            },
            tx,
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(SearchEvent::Found(result)) => {
                    assert!(result.address[2..].starts_with('a'));
                    assert_eq!(result.secret_key_hex.len(), 64);
                    break;
                }
                Ok(SearchEvent::Progress { .. }) => {}
                Ok(other) => panic!("unexpected event: {other:?}"),
                Err(error) => panic!("search timed out: {error}"),
            }
        }
        handle.cancel();
    }

    fn assert_private_key_search(network: Network, suffix: &str) -> SearchResult {
        let (tx, rx) = mpsc::channel();
        let handle = spawn_search(
            SearchConfig {
                mode: SearchMode::PrivateKey,
                network,
                pattern: VanityPattern {
                    prefix: String::new(),
                    suffix: suffix.into(),
                },
                threads: 1,
                mnemonic: String::new(),
                passphrase: String::new(),
                start_index: 0,
                max_index: 0,
                backend: ComputeBackend::Cpu,
                gpu_device: 0,
            },
            tx,
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining) {
                Ok(SearchEvent::Found(result)) => {
                    handle.cancel();
                    return *result;
                }
                Ok(SearchEvent::Progress { .. }) => {}
                Ok(other) => panic!("unexpected event: {other:?}"),
                Err(error) => panic!("search timed out: {error}"),
            }
        }
    }

    #[test]
    fn bitcoin_search_returns_bech32_and_wif() {
        let result = assert_private_key_search(Network::Bitcoin, "q");
        assert!(result.address.starts_with("bc1q"));
        assert!(result.address.ends_with('q'));
        assert!(result.private_key.starts_with('K') || result.private_key.starts_with('L'));
    }

    #[test]
    fn solana_search_returns_base58_keypair() {
        let result = assert_private_key_search(Network::Solana, "a");
        assert!(result.address.ends_with('a'));
        assert_eq!(bs58::decode(&result.address).into_vec().unwrap().len(), 32);
        assert_eq!(
            bs58::decode(&result.private_key).into_vec().unwrap().len(),
            64
        );
    }

    #[test]
    fn telemetry_probability_inputs_are_finite() {
        let expected = Network::Tron.expected_attempts(3);
        let probability = 1.0 - (-1000.0_f64 / expected).exp();
        assert!(probability.is_finite());
        assert!(probability > 0.0 && probability < 1.0);
    }
}
