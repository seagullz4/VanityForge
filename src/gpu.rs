mod protocol;

pub use protocol::{GpuDevice, detect_devices};

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::Instant,
};

use protocol::{
    decode_32, gpu_command, helper_path, parse_benchmark_line, parse_ed25519_result_line,
    parse_result_line, parse_speed_line, parse_value, terminate,
};

use rand::rngs::OsRng;
use zeroize::Zeroize;

use crate::{
    crypto::{
        Network, NetworkFamily, VanityPattern, add_secp256k1_scalars, matches_pattern,
        public_key_xy_hex, random_secret_with, wallet_from_secret,
    },
    search::{BenchmarkEvent, SearchEvent, build_result},
};

const INVERSE_MULTIPLE: &str = "2048";

pub fn supports_network(_network: Network) -> bool {
    true
}

pub fn spawn_search(
    network: Network,
    pattern: VanityPattern,
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<SearchEvent>,
) {
    thread::spawn(move || {
        if let Err(error) = run_search(network, &pattern, device_index, stop.clone(), tx.clone())
            && !stop.load(Ordering::Relaxed)
        {
            let _ = tx.send(SearchEvent::Error(error));
        }
    });
}

pub fn spawn_benchmark(
    network: Network,
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<BenchmarkEvent>,
) {
    thread::spawn(move || {
        if let Err(error) = run_benchmark(network, device_index, stop.clone(), tx.clone())
            && !stop.load(Ordering::Relaxed)
        {
            let _ = tx.send(BenchmarkEvent::Error(error));
        }
    });
}

fn run_search(
    network: Network,
    pattern: &VanityPattern,
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<SearchEvent>,
) -> Result<(), String> {
    if network == Network::Solana {
        return run_solana_search(pattern, device_index, stop, tx);
    }
    let helper = helper_path().ok_or_else(|| "未找到 GPU 辅助程序".to_string())?;
    let mut seed = random_secret_with(network, &mut OsRng);
    let public_key = public_key_xy_hex(&seed)?;
    let started = Instant::now();
    let mut child = gpu_command(&helper)
        .args([
            "--network",
            gpu_network_name(network),
            "--prefix",
            &pattern.prefix,
            "--suffix",
            &pattern.suffix,
            "-z",
            &public_key,
            "--device",
            &device_index.to_string(),
            "-I",
            INVERSE_MULTIPLE,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("GPU 搜索启动失败：{error}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 GPU 搜索输出".to_string())?;
    let mut attempts = 0_u64;
    let mut last_rate = 0.0_f64;

    for line in BufReader::new(stdout).lines() {
        if stop.load(Ordering::Relaxed) {
            terminate(&mut child);
            seed.zeroize();
            return Ok(());
        }
        let line = line.map_err(|error| format!("读取 GPU 输出失败：{error}"))?;
        if let Some((rate, count)) = parse_speed_line(&line) {
            last_rate = rate;
            attempts = count;
            let _ = tx.send(SearchEvent::Progress {
                attempts,
                rate,
                elapsed_seconds: started.elapsed().as_secs_f64(),
            });
        } else if let Some(count) = parse_value(&line, "VANITY_MATCH_ATTEMPTS value=") {
            attempts = count;
        } else if let Some((offset, reported_address)) = parse_result_line(&line) {
            let offset_bytes = decode_32(&offset, "GPU 偏移量")?;
            let mut combined = add_secp256k1_scalars(&seed, &offset_bytes)?;
            let wallet = wallet_from_secret(&combined, network)?;
            let expected_address = format!("0x{reported_address}");
            let reported_matches =
                network.family() != NetworkFamily::Evm || wallet.address == expected_address;
            if !reported_matches || !matches_pattern(&wallet.address, network, pattern) {
                combined.zeroize();
                seed.zeroize();
                terminate(&mut child);
                return Err("GPU 命中结果未通过 CPU 端地址复核，已拒绝导出".into());
            }
            terminate(&mut child);
            let elapsed = started.elapsed().as_secs_f64();
            let result = build_result(
                network,
                pattern,
                wallet,
                None,
                None,
                None,
                crate::search::ResultStats {
                    attempts: attempts.max(1),
                    elapsed_seconds: elapsed,
                    compute_backend: "GPU / OpenCL",
                    rate_override: Some(last_rate),
                },
            );
            combined.zeroize();
            seed.zeroize();
            let _ = tx.send(SearchEvent::Found(Box::new(result)));
            return Ok(());
        }
    }

    let status = child
        .wait()
        .map_err(|error| format!("等待 GPU 搜索结束失败：{error}"))?;
    seed.zeroize();
    if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(format!("GPU 搜索意外结束，退出码：{status}"))
    }
}

fn run_benchmark(
    network: Network,
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<BenchmarkEvent>,
) -> Result<(), String> {
    if network == Network::Solana {
        return run_solana_benchmark(device_index, stop, tx);
    }
    let helper = helper_path().ok_or_else(|| "未找到 GPU 辅助程序".to_string())?;
    let mut seed = random_secret_with(network, &mut OsRng);
    let public_key = public_key_xy_hex(&seed)?;
    let mut child = gpu_command(&helper)
        .args([
            "--benchmark",
            "--network",
            gpu_network_name(network),
            "-z",
            &public_key,
            "--duration",
            "1.5",
            "--device",
            &device_index.to_string(),
            "-I",
            INVERSE_MULTIPLE,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("GPU 测速启动失败：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 GPU 测速输出".to_string())?;

    for line in BufReader::new(stdout).lines() {
        if stop.load(Ordering::Relaxed) {
            terminate(&mut child);
            seed.zeroize();
            return Ok(());
        }
        let line = line.map_err(|error| format!("读取 GPU 测速输出失败：{error}"))?;
        if let Some((attempts, elapsed, rate)) = parse_benchmark_line(&line) {
            terminate(&mut child);
            seed.zeroize();
            let _ = tx.send(BenchmarkEvent::Complete {
                attempts,
                elapsed_seconds: elapsed,
                rate,
            });
            return Ok(());
        }
    }

    let status = child
        .wait()
        .map_err(|error| format!("等待 GPU 测速结束失败：{error}"))?;
    seed.zeroize();
    if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(format!("GPU 测速意外结束，退出码：{status}"))
    }
}

fn run_solana_search(
    pattern: &VanityPattern,
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<SearchEvent>,
) -> Result<(), String> {
    let helper = helper_path().ok_or_else(|| "未找到 GPU 辅助程序".to_string())?;
    let mut base_seed = random_secret_with(Network::Solana, &mut OsRng);
    let started = Instant::now();
    let mut child = gpu_command(&helper)
        .args([
            "--network",
            "solana",
            "--prefix",
            &pattern.prefix,
            "--suffix",
            &pattern.suffix,
            "--device",
            &device_index.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Solana GPU 搜索启动失败：{error}"))?;
    write_seed_to_child(&mut child, &base_seed)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 Solana GPU 搜索输出".to_string())?;
    let mut attempts = 0_u64;
    let mut last_rate = 0.0_f64;

    for line in BufReader::new(stdout).lines() {
        if stop.load(Ordering::Relaxed) {
            terminate(&mut child);
            base_seed.zeroize();
            return Ok(());
        }
        let line = line.map_err(|error| format!("读取 Solana GPU 输出失败：{error}"))?;
        if let Some((rate, count)) = parse_speed_line(&line) {
            last_rate = rate;
            attempts = count;
            let _ = tx.send(SearchEvent::Progress {
                attempts,
                rate,
                elapsed_seconds: started.elapsed().as_secs_f64(),
            });
        } else if let Some(count) = parse_value(&line, "VANITY_MATCH_ATTEMPTS value=") {
            attempts = count;
        } else if let Some((index, reported_public)) = parse_ed25519_result_line(&line) {
            let mut candidate = add_index_to_seed(base_seed, index);
            let wallet = wallet_from_secret(&candidate, Network::Solana)?;
            if wallet.public_key != reported_public
                || !matches_pattern(&wallet.address, Network::Solana, pattern)
            {
                candidate.zeroize();
                base_seed.zeroize();
                terminate(&mut child);
                return Err("Solana GPU 命中结果未通过 CPU 端 Ed25519 复核，已拒绝导出".into());
            }
            terminate(&mut child);
            let elapsed = started.elapsed().as_secs_f64();
            let result = build_result(
                Network::Solana,
                pattern,
                wallet,
                None,
                None,
                None,
                crate::search::ResultStats {
                    attempts: attempts.max(1),
                    elapsed_seconds: elapsed,
                    compute_backend: "GPU / OpenCL Ed25519",
                    rate_override: Some(last_rate),
                },
            );
            candidate.zeroize();
            base_seed.zeroize();
            let _ = tx.send(SearchEvent::Found(Box::new(result)));
            return Ok(());
        }
    }

    let status = child
        .wait()
        .map_err(|error| format!("等待 Solana GPU 搜索结束失败：{error}"))?;
    base_seed.zeroize();
    if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(format!("Solana GPU 搜索意外结束，退出码：{status}"))
    }
}

fn run_solana_benchmark(
    device_index: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<BenchmarkEvent>,
) -> Result<(), String> {
    let helper = helper_path().ok_or_else(|| "未找到 GPU 辅助程序".to_string())?;
    let mut seed = random_secret_with(Network::Solana, &mut OsRng);
    let mut child = gpu_command(&helper)
        .args([
            "--benchmark",
            "--network",
            "solana",
            "--duration",
            "1.5",
            "--device",
            &device_index.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Solana GPU 测速启动失败：{error}"))?;
    write_seed_to_child(&mut child, &seed)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 Solana GPU 测速输出".to_string())?;
    for line in BufReader::new(stdout).lines() {
        if stop.load(Ordering::Relaxed) {
            terminate(&mut child);
            seed.zeroize();
            return Ok(());
        }
        let line = line.map_err(|error| format!("读取 Solana GPU 测速输出失败：{error}"))?;
        if let Some((attempts, elapsed_seconds, rate)) = parse_benchmark_line(&line) {
            terminate(&mut child);
            seed.zeroize();
            let _ = tx.send(BenchmarkEvent::Complete {
                attempts,
                elapsed_seconds,
                rate,
            });
            return Ok(());
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("等待 Solana GPU 测速结束失败：{error}"))?;
    seed.zeroize();
    if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(format!("Solana GPU 测速意外结束，退出码：{status}"))
    }
}

fn write_seed_to_child(child: &mut Child, seed: &[u8; 32]) -> Result<(), String> {
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法打开 GPU 辅助程序输入".to_string())?;
    let mut encoded = hex::encode(seed);
    let result = writeln!(stdin, "{encoded}")
        .map_err(|error| format!("向 GPU 辅助程序发送随机种子失败：{error}"));
    encoded.zeroize();
    result
}

fn add_index_to_seed(mut seed: [u8; 32], mut index: u64) -> [u8; 32] {
    for byte in seed.iter_mut().rev() {
        if index == 0 {
            break;
        }
        let sum = u64::from(*byte) + (index & 0xff);
        *byte = sum as u8;
        index = (index >> 8) + (sum >> 8);
    }
    seed
}

fn gpu_network_name(network: Network) -> &'static str {
    match network {
        Network::Tron => "tron",
        Network::Ethereum
        | Network::Bsc
        | Network::Polygon
        | Network::Arbitrum
        | Network::Optimism
        | Network::Base
        | Network::Avalanche => "evm",
        Network::Bitcoin => "bitcoin",
        Network::Litecoin => "litecoin",
        Network::Dogecoin => "dogecoin",
        Network::Solana => "solana",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Mutex, MutexGuard, OnceLock, mpsc},
        time::Duration,
    };

    fn hardware_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .expect("hardware test lock")
    }

    #[test]
    #[ignore = "requires a local OpenCL GPU"]
    fn opencl_search_returns_cpu_verified_evm_wallet() {
        let _guard = hardware_lock();
        let devices = detect_devices().expect("OpenCL device");
        let device = devices
            .iter()
            .find(|device| device.vendor.to_ascii_lowercase().contains("nvidia"))
            .unwrap_or(&devices[0]);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        spawn_search(
            Network::Ethereum,
            VanityPattern {
                prefix: String::new(),
                suffix: "8888".into(),
            },
            device.index,
            stop,
            tx,
        );

        loop {
            match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(SearchEvent::Found(result)) => {
                    assert!(result.address.ends_with("8888"));
                    assert_eq!(result.compute_backend, "GPU / OpenCL");
                    assert!(result.private_key.starts_with("0x"));
                    break;
                }
                Ok(SearchEvent::Progress { .. }) => {}
                Ok(other) => panic!("unexpected GPU event: {other:?}"),
                Err(error) => panic!("GPU search timed out: {error}"),
            }
        }
    }

    #[test]
    #[ignore = "requires a local OpenCL GPU"]
    fn opencl_search_verifies_every_secp256k1_network() {
        let _guard = hardware_lock();
        let devices = detect_devices().expect("OpenCL device");
        let device = devices
            .iter()
            .find(|device| device.vendor.to_ascii_lowercase().contains("nvidia"))
            .unwrap_or(&devices[0]);

        for network in [
            Network::Tron,
            Network::Bitcoin,
            Network::Litecoin,
            Network::Dogecoin,
        ] {
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            spawn_search(
                network,
                VanityPattern {
                    prefix: String::new(),
                    suffix: "8".into(),
                },
                device.index,
                stop,
                tx,
            );
            loop {
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(SearchEvent::Found(result)) => {
                        assert!(
                            result.address.ends_with('8'),
                            "{network:?}: {}",
                            result.address
                        );
                        assert_eq!(result.compute_backend, "GPU / OpenCL");
                        break;
                    }
                    Ok(SearchEvent::Progress { .. }) => {}
                    Ok(other) => panic!("unexpected GPU event for {network:?}: {other:?}"),
                    Err(error) => panic!("GPU search timed out for {network:?}: {error}"),
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a local OpenCL GPU"]
    fn opencl_prefix_search_matches_each_secp256k1_address_format() {
        let _guard = hardware_lock();
        let devices = detect_devices().expect("OpenCL device");
        let device = devices
            .iter()
            .find(|device| device.vendor.to_ascii_lowercase().contains("nvidia"))
            .unwrap_or(&devices[0]);
        let mut private_key_one = [0_u8; 32];
        private_key_one[31] = 1;

        for network in [
            Network::Ethereum,
            Network::Tron,
            Network::Bitcoin,
            Network::Litecoin,
            Network::Dogecoin,
        ] {
            let known = wallet_from_secret(&private_key_one, network).unwrap();
            let variable = known
                .address
                .strip_prefix(network.fixed_prefix())
                .unwrap_or(&known.address);
            let prefix = variable.chars().next().unwrap().to_string();
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            spawn_search(
                network,
                VanityPattern {
                    prefix: prefix.clone(),
                    suffix: String::new(),
                },
                device.index,
                stop,
                tx,
            );
            loop {
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(SearchEvent::Found(result)) => {
                        let variable = result
                            .address
                            .strip_prefix(network.fixed_prefix())
                            .unwrap_or(&result.address);
                        assert!(
                            variable.starts_with(&prefix),
                            "{network:?}: {}",
                            result.address
                        );
                        break;
                    }
                    Ok(SearchEvent::Progress { .. }) => {}
                    Ok(other) => panic!("unexpected GPU event for {network:?}: {other:?}"),
                    Err(error) => panic!("GPU prefix search timed out for {network:?}: {error}"),
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a local OpenCL GPU"]
    fn opencl_solana_search_returns_cpu_verified_seed() {
        let _guard = hardware_lock();
        let devices = detect_devices().expect("OpenCL device");
        let device = devices
            .iter()
            .find(|device| device.vendor.to_ascii_lowercase().contains("nvidia"))
            .unwrap_or(&devices[0]);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let known = wallet_from_secret(&[0_u8; 32], Network::Solana).unwrap();
        let prefix = known.address.chars().next().unwrap().to_string();
        spawn_search(
            Network::Solana,
            VanityPattern {
                prefix: prefix.clone(),
                suffix: "8".into(),
            },
            device.index,
            stop,
            tx,
        );
        loop {
            match rx.recv_timeout(Duration::from_secs(90)) {
                Ok(SearchEvent::Found(result)) => {
                    assert!(result.address.starts_with(&prefix));
                    assert!(result.address.ends_with('8'));
                    assert_eq!(result.compute_backend, "GPU / OpenCL Ed25519");
                    assert_eq!(
                        bs58::decode(&result.private_key).into_vec().unwrap().len(),
                        64
                    );
                    break;
                }
                Ok(SearchEvent::Progress { .. }) => {}
                Ok(other) => panic!("unexpected Solana GPU event: {other:?}"),
                Err(error) => panic!("Solana GPU search timed out: {error}"),
            }
        }
    }

    #[test]
    #[ignore = "requires a local OpenCL GPU"]
    fn opencl_benchmark_reports_measured_rate() {
        let _guard = hardware_lock();
        let devices = detect_devices().expect("OpenCL device");
        let device = devices
            .iter()
            .find(|device| device.vendor.to_ascii_lowercase().contains("nvidia"))
            .unwrap_or(&devices[0]);
        for network in [
            Network::Ethereum,
            Network::Tron,
            Network::Bitcoin,
            Network::Solana,
        ] {
            let (tx, rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            spawn_benchmark(network, device.index, stop, tx);
            match rx.recv_timeout(Duration::from_secs(90)) {
                Ok(BenchmarkEvent::Complete {
                    attempts,
                    elapsed_seconds,
                    rate,
                }) => {
                    assert!(attempts > 0, "{network:?}");
                    assert!(elapsed_seconds >= 1.0, "{network:?}");
                    assert!(rate > 100.0, "{network:?}: {rate}");
                }
                Ok(other) => panic!("unexpected GPU benchmark event for {network:?}: {other:?}"),
                Err(error) => panic!("GPU benchmark timed out for {network:?}: {error}"),
            }
        }
    }
}
