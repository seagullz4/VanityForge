#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autosave;
mod crypto;
mod export;
mod gpu;
mod search;

use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use crypto::{Network, NetworkFamily};
use eframe::egui::{
    self, Align, Color32, FontData, FontDefinitions, FontFamily, Id, Layout, ProgressBar, RichText,
    Sense, Stroke, Vec2,
};
use gpu::GpuDevice;
use search::{
    BenchmarkEvent, ComputeBackend, SearchConfig, SearchEvent, SearchHandle, SearchMode,
    SearchResult,
};

const BG: Color32 = Color32::from_rgb(13, 17, 21);
const SIDEBAR: Color32 = Color32::from_rgb(17, 22, 27);
const PANEL: Color32 = Color32::from_rgb(23, 29, 35);
const PANEL_ALT: Color32 = Color32::from_rgb(29, 36, 43);
const PANEL_HOVER: Color32 = Color32::from_rgb(37, 45, 53);
const ACCENT: Color32 = Color32::from_rgb(41, 203, 158);
const ACCENT_BRIGHT: Color32 = Color32::from_rgb(67, 226, 181);
const BLUE: Color32 = Color32::from_rgb(80, 159, 224);
const WARNING: Color32 = Color32::from_rgb(239, 182, 73);
const DANGER: Color32 = Color32::from_rgb(218, 92, 103);
const TEXT: Color32 = Color32::from_rgb(231, 237, 242);
const MUTED: Color32 = Color32::from_rgb(145, 158, 170);
const BORDER: Color32 = Color32::from_rgb(43, 52, 61);

type BenchmarkKey = (Network, SearchMode, ComputeBackend, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComputePreference {
    Auto,
    Cpu,
    Gpu,
}

impl ComputePreference {
    const ALL: [Self; 3] = [Self::Auto, Self::Cpu, Self::Gpu];

    fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("靓址工坊 VanityForge")
            .with_inner_size([1220.0, 820.0])
            .with_min_inner_size([980.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "靓址工坊 VanityForge",
        options,
        Box::new(|cc| Ok(Box::new(VanityApp::new(cc)))),
    )
}

struct VanityApp {
    mode: SearchMode,
    network: Network,
    prefix: String,
    suffix: String,
    threads: usize,
    mnemonic: String,
    passphrase: String,
    start_index: u32,
    max_index: u32,
    compute_preference: ComputePreference,
    gpu_devices: Vec<GpuDevice>,
    selected_gpu: usize,
    gpu_probe_receiver: Option<Receiver<Result<Vec<GpuDevice>, String>>>,
    gpu_status: String,
    task_backend: ComputeBackend,

    running: bool,
    attempts: u64,
    rate: f64,
    elapsed_seconds: f64,
    status: String,
    error: Option<String>,
    result: Option<SearchResult>,
    receiver: Option<Receiver<SearchEvent>>,
    handle: Option<SearchHandle>,

    benchmarking: bool,
    benchmark_receiver: Option<Receiver<BenchmarkEvent>>,
    benchmark_handle: Option<SearchHandle>,
    benchmark_rates: HashMap<BenchmarkKey, f64>,
    benchmark_status: Option<String>,

    export_password: String,
    export_status: Option<String>,
}

impl VanityApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let (gpu_tx, gpu_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = gpu_tx.send(gpu::detect_devices());
        });
        Self {
            mode: SearchMode::PrivateKey,
            network: Network::Tron,
            prefix: String::new(),
            suffix: "888".into(),
            threads: num_cpus::get().max(1),
            mnemonic: String::new(),
            passphrase: String::new(),
            start_index: 0,
            max_index: 100_000,
            compute_preference: ComputePreference::Auto,
            gpu_devices: Vec::new(),
            selected_gpu: 0,
            gpu_probe_receiver: Some(gpu_rx),
            gpu_status: "正在检测 OpenCL 计算设备".into(),
            task_backend: ComputeBackend::Cpu,
            running: false,
            attempts: 0,
            rate: 0.0,
            elapsed_seconds: 0.0,
            status: "准备就绪".into(),
            error: None,
            result: None,
            receiver: None,
            handle: None,
            benchmarking: false,
            benchmark_receiver: None,
            benchmark_handle: None,
            benchmark_rates: HashMap::new(),
            benchmark_status: None,
            export_password: String::new(),
            export_status: None,
        }
    }

    fn current_benchmark_key(&self) -> BenchmarkKey {
        let backend = self.active_backend();
        let workload = if backend == ComputeBackend::Gpu {
            self.selected_gpu_index()
        } else if self.mode.supports_threads() {
            self.threads
        } else {
            1
        };
        (self.network, self.mode, backend, workload)
    }

    fn gpu_supported_for_task(&self) -> bool {
        self.mode == SearchMode::PrivateKey
            && gpu::supports_network(self.network)
            && !self.gpu_devices.is_empty()
    }

    fn active_backend(&self) -> ComputeBackend {
        if self.running || self.benchmarking {
            return self.task_backend;
        }
        self.configured_backend()
    }

    fn configured_backend(&self) -> ComputeBackend {
        match self.compute_preference {
            ComputePreference::Cpu => ComputeBackend::Cpu,
            ComputePreference::Auto | ComputePreference::Gpu if self.gpu_supported_for_task() => {
                ComputeBackend::Gpu
            }
            ComputePreference::Auto | ComputePreference::Gpu => ComputeBackend::Cpu,
        }
    }

    fn selected_gpu_index(&self) -> usize {
        self.gpu_devices
            .get(self.selected_gpu)
            .map(|device| device.index)
            .unwrap_or(0)
    }

    fn compute_note(&self) -> String {
        if self.active_backend() == ComputeBackend::Gpu {
            return self
                .gpu_devices
                .get(self.selected_gpu)
                .map(|device| {
                    format!(
                        "GPU {} · {} · {} CU",
                        device.index, device.name, device.compute_units
                    )
                })
                .unwrap_or_else(|| "GPU 加速 · OpenCL".into());
        }
        if self.compute_preference == ComputePreference::Gpu {
            if self.gpu_devices.is_empty() {
                return "未发现可用 GPU，已回落 CPU".into();
            }
            if self.mode != SearchMode::PrivateKey {
                return "助记词派生保持 CPU，确保标准路径一致".into();
            }
        }
        format!("CPU · {} 线程", self.threads)
    }

    fn measured_rate(&self) -> Option<f64> {
        if self.rate > 0.0 && self.running {
            return Some(self.rate);
        }
        let benchmark_rate = self
            .benchmark_rates
            .get(&self.current_benchmark_key())
            .copied()
            .filter(|rate| *rate > 0.0);
        benchmark_rate.or_else(|| {
            let result_matches_backend = self.result.as_ref().is_some_and(|result| {
                let backend = if result.compute_backend.starts_with("GPU") {
                    ComputeBackend::Gpu
                } else {
                    ComputeBackend::Cpu
                };
                backend == self.active_backend()
            });
            (result_matches_backend && self.rate > 0.0).then_some(self.rate)
        })
    }

    fn normalized_pattern_len(&self) -> usize {
        self.network
            .validate_pattern(&self.prefix, &self.suffix)
            .map(|pattern| pattern.character_count())
            .unwrap_or_else(|_| self.prefix.trim().len() + self.suffix.trim().len())
    }

    fn expected_attempts(&self) -> f64 {
        self.network
            .expected_attempts(self.normalized_pattern_len())
    }

    fn hit_probability(&self) -> f64 {
        let expected = self.expected_attempts();
        if expected <= 0.0 {
            return 0.0;
        }
        (1.0 - (-(self.attempts as f64) / expected).exp()).clamp(0.0, 1.0)
    }

    fn reset_task_state(&mut self) {
        self.result = None;
        self.error = None;
        self.export_status = None;
        self.attempts = 0;
        self.rate = 0.0;
        self.elapsed_seconds = 0.0;
        self.status = "准备就绪".into();
    }

    fn start_search(&mut self) {
        self.error = None;
        self.export_status = None;

        let pattern = match self.network.validate_pattern(&self.prefix, &self.suffix) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if self.mode == SearchMode::ExistingMnemonic && self.mnemonic.trim().is_empty() {
            self.error = Some("请输入已有钱包的助记词".into());
            return;
        }
        if self.mode == SearchMode::ExistingMnemonic && self.max_index < self.start_index {
            self.error = Some("结束索引不能小于起始索引".into());
            return;
        }

        let config = SearchConfig {
            mode: self.mode,
            network: self.network,
            pattern,
            threads: self.threads,
            mnemonic: self.mnemonic.clone(),
            passphrase: self.passphrase.clone(),
            start_index: self.start_index,
            max_index: self.max_index,
            backend: self.configured_backend(),
            gpu_device: self.selected_gpu_index(),
        };
        self.task_backend = config.backend;
        let (tx, rx) = mpsc::channel();
        self.handle = Some(search::spawn_search(config, tx));
        self.receiver = Some(rx);
        self.running = true;
        self.attempts = 0;
        self.rate = 0.0;
        self.elapsed_seconds = 0.0;
        self.result = None;
        self.status = format!("正在使用 {} 生成候选地址", self.task_backend.label());
    }

    fn stop_search(&mut self) {
        if let Some(handle) = &self.handle {
            handle.cancel();
        }
        self.running = false;
        self.status = "已停止".into();
    }

    fn start_benchmark(&mut self) {
        if self.running || self.benchmarking {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.task_backend = self.configured_backend();
        self.benchmark_handle = Some(search::spawn_benchmark(
            self.network,
            self.mode,
            self.threads,
            self.task_backend,
            self.selected_gpu_index(),
            tx,
        ));
        self.benchmark_receiver = Some(rx);
        self.benchmarking = true;
        self.benchmark_status = Some(format!(
            "正在测算 {} 速度，首次 GPU 测速需要编译内核",
            self.task_backend.label()
        ));
        self.error = None;
    }

    fn poll_events(&mut self) {
        if let Some(receiver) = &self.gpu_probe_receiver
            && let Ok(result) = receiver.try_recv()
        {
            match result {
                Ok(mut devices) => {
                    devices.sort_by_key(|device| {
                        let vendor = device.vendor.to_ascii_lowercase();
                        if vendor.contains("nvidia") {
                            0
                        } else if vendor.contains("amd") || vendor.contains("advanced micro") {
                            1
                        } else {
                            2
                        }
                    });
                    self.gpu_status = format!(
                        "已检测到 {} 个 GPU，首选 {}",
                        devices.len(),
                        devices
                            .first()
                            .map(|device| device.name.as_str())
                            .unwrap_or("-")
                    );
                    self.gpu_devices = devices;
                    self.selected_gpu = 0;
                }
                Err(error) => self.gpu_status = error,
            }
            self.gpu_probe_receiver = None;
        }

        if let Some(receiver) = &self.receiver {
            while let Ok(event) = receiver.try_recv() {
                match event {
                    SearchEvent::Progress {
                        attempts,
                        rate,
                        elapsed_seconds,
                    } => {
                        self.attempts = attempts;
                        self.rate = rate;
                        self.elapsed_seconds = elapsed_seconds;
                    }
                    SearchEvent::Found(result) => {
                        let result = *result;
                        self.attempts = result.attempts;
                        self.rate = result.average_rate;
                        self.elapsed_seconds = result.elapsed_seconds;
                        self.export_status = Some(match autosave::save_plaintext(&result) {
                            Ok(path) => format!("已自动保存明文结果：{}", path.display()),
                            Err(error) => format!("自动保存失败：{error}"),
                        });
                        self.result = Some(result);
                        self.running = false;
                        self.status = "已命中指定地址条件".into();
                    }
                    SearchEvent::Stopped {
                        attempts,
                        elapsed_seconds,
                    } => {
                        self.attempts = attempts;
                        self.elapsed_seconds = elapsed_seconds;
                        self.running = false;
                        self.status = "搜索范围内未命中".into();
                    }
                    SearchEvent::Error(error) => {
                        self.error = Some(error);
                        self.running = false;
                        self.status = "任务失败".into();
                    }
                }
            }
        }

        if let Some(receiver) = &self.benchmark_receiver {
            while let Ok(event) = receiver.try_recv() {
                match event {
                    BenchmarkEvent::Complete {
                        attempts,
                        elapsed_seconds,
                        rate,
                    } => {
                        self.benchmark_rates
                            .insert(self.current_benchmark_key(), rate);
                        self.benchmark_status = Some(format!(
                            "{} 测速完成：{} candidates/s，{} 个候选 / {}",
                            self.task_backend.label(),
                            format_count(rate),
                            format_count(attempts as f64),
                            format_duration(elapsed_seconds)
                        ));
                        self.benchmarking = false;
                    }
                    BenchmarkEvent::Error(error) => {
                        self.benchmark_status = None;
                        self.error = Some(format!("测速失败：{error}"));
                        self.benchmarking = false;
                    }
                }
            }
        }
    }

    fn export_result(&mut self) {
        let Some(result) = &self.result else {
            return;
        };
        let password = (!self.export_password.is_empty()).then_some(self.export_password.as_str());
        let data = match export::export_json(result, password) {
            Ok(value) => value,
            Err(error) => {
                self.export_status = Some(error);
                return;
            }
        };
        let extension = if password.is_some() {
            "encrypted.json"
        } else {
            "json"
        };
        let tail_start = result.address.len().saturating_sub(7);
        let filename = format!(
            "{}-{}-{}.{}",
            result.network.short_label().to_ascii_lowercase(),
            &result.address[tail_start..],
            result.index.unwrap_or(0),
            extension
        );

        if let Some(path) = rfd::FileDialog::new().set_file_name(&filename).save_file() {
            match std::fs::write(&path, data) {
                Ok(()) => self.export_status = Some(format!("已导出到 {}", path.display())),
                Err(error) => self.export_status = Some(format!("导出失败：{error}")),
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.label(
            RichText::new("VANITYFORGE")
                .size(11.0)
                .color(ACCENT)
                .strong(),
        );
        ui.label(RichText::new("靓址工坊").size(24.0).strong());
        ui.label(RichText::new("VanityForge").size(19.0).strong());
        ui.label(RichText::new("本地离线区块链靓号地址生成器").color(MUTED));
        ui.add_space(24.0);

        ui.label(RichText::new("生成方式").color(MUTED).strong());
        ui.add_space(8.0);
        for mode in SearchMode::ALL {
            let selected = self.mode == mode;
            let response = ui.add_enabled(
                !self.running && !self.benchmarking,
                egui::Button::new(mode.label())
                    .selected(selected)
                    .fill(if selected {
                        PANEL_ALT
                    } else {
                        Color32::TRANSPARENT
                    })
                    .min_size(Vec2::new(210.0, 40.0)),
            );
            if response.clicked() {
                self.mode = mode;
                self.reset_task_state();
                self.benchmark_status = None;
            }
        }

        ui.add_space(20.0);
        ui.separator();
        ui.add_space(16.0);
        ui.label(RichText::new("当前网络").color(MUTED).strong());
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(PANEL)
            .corner_radius(7.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(RichText::new(self.network.label()).size(16.0).strong());
                ui.label(
                    RichText::new(self.network.address_format())
                        .color(MUTED)
                        .size(12.0),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(self.network.path(0))
                        .color(BLUE)
                        .monospace()
                        .size(11.0),
                );
            });

        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("v0.4.0 · Windows x64")
                    .color(MUTED)
                    .size(11.0),
            );
            ui.add_space(12.0);
            security_line(ui, "私钥默认显示");
            security_line(ui, "命中结果自动保存");
            security_line(ui, "无网络请求");
            security_line(ui, "完全本地计算");
            security_line(ui, "GPU 命中由 CPU 复核");
            ui.add_space(8.0);
            ui.label(RichText::new("安全状态").color(MUTED).strong());
        });
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(self.mode.label()).size(22.0).strong());
                ui.label(RichText::new(self.mode.description()).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                status_pill(ui, &self.status, self.running, self.result.is_some());
            });
        });
    }

    fn config_panel(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(8.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("任务配置").size(16.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.network.compatibility_note())
                                .color(MUTED)
                                .size(11.0),
                        );
                    });
                });
                ui.add_space(14.0);

                let previous_network = self.network;
                let previous_threads = self.threads;
                let previous_preference = self.compute_preference;
                let previous_gpu = self.selected_gpu;
                ui.add_enabled_ui(!self.running && !self.benchmarking, |ui| {
                    ui.columns(3, |columns| {
                        field_label(&mut columns[0], "网络");
                        egui::ComboBox::from_id_salt("network_selector")
                            .selected_text(format!(
                                "{}  ·  {}",
                                self.network.short_label(),
                                self.network.label()
                            ))
                            .width(columns[0].available_width())
                            .show_ui(&mut columns[0], |ui| {
                                network_group(
                                    ui,
                                    "EVM 网络",
                                    NetworkFamily::Evm,
                                    &mut self.network,
                                );
                                ui.separator();
                                network_group(ui, "TRON", NetworkFamily::Tron, &mut self.network);
                                network_group(
                                    ui,
                                    "Bitcoin",
                                    NetworkFamily::BitcoinSegwit,
                                    &mut self.network,
                                );
                                network_group(
                                    ui,
                                    "Litecoin / Dogecoin",
                                    NetworkFamily::Base58P2pkh,
                                    &mut self.network,
                                );
                                network_group(
                                    ui,
                                    "Ed25519 网络",
                                    NetworkFamily::Solana,
                                    &mut self.network,
                                );
                            });

                        field_label(&mut columns[1], "自定义前缀");
                        let prefix_response = columns[1].add(
                            egui::TextEdit::singleline(&mut self.prefix)
                                .hint_text("例如 888")
                                .desired_width(f32::INFINITY),
                        );
                        field_label(&mut columns[2], "指定尾号");
                        let suffix_response = columns[2].add(
                            egui::TextEdit::singleline(&mut self.suffix)
                                .hint_text("例如 888")
                                .desired_width(f32::INFINITY),
                        );
                        if prefix_response.changed() || suffix_response.changed() {
                            self.reset_task_state();
                        }
                    });
                    ui.label(
                        RichText::new(format!(
                            "{}；前缀和尾号可单独使用，也可同时组合",
                            self.network.pattern_hint()
                        ))
                        .color(MUTED)
                        .size(11.0),
                    );

                    ui.add_space(14.0);
                    ui.columns(2, |columns| {
                        field_label(&mut columns[0], "计算策略");
                        columns[0].horizontal(|ui| {
                            for preference in ComputePreference::ALL {
                                ui.selectable_value(
                                    &mut self.compute_preference,
                                    preference,
                                    preference.label(),
                                );
                            }
                        });

                        if self.active_backend() == ComputeBackend::Gpu {
                            field_label(&mut columns[1], "GPU 设备");
                            let selected_text = self
                                .gpu_devices
                                .get(self.selected_gpu)
                                .map(|device| format!("GPU {} · {}", device.index, device.name))
                                .unwrap_or_else(|| "正在检测设备".into());
                            egui::ComboBox::from_id_salt("gpu_selector")
                                .selected_text(selected_text)
                                .width(columns[1].available_width())
                                .show_ui(&mut columns[1], |ui| {
                                    for (position, device) in self.gpu_devices.iter().enumerate() {
                                        let memory_gib =
                                            device.memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                                        ui.selectable_value(
                                            &mut self.selected_gpu,
                                            position,
                                            format!(
                                                "GPU {} · {} · {:.1} GiB · {} CU",
                                                device.index,
                                                device.name,
                                                memory_gib,
                                                device.compute_units
                                            ),
                                        );
                                    }
                                });
                        } else if self.mode.supports_threads() {
                            field_label(&mut columns[1], "CPU 工作线程");
                            columns[1].add(
                                egui::Slider::new(&mut self.threads, 1..=num_cpus::get().max(1))
                                    .suffix(" 线程"),
                            );
                        } else {
                            field_label(&mut columns[1], "实际后端");
                            columns[1].label("CPU · 单线程索引扫描");
                        }
                    });
                    ui.label(RichText::new(self.compute_note()).color(BLUE).size(11.0));
                    if self.active_backend() == ComputeBackend::Gpu
                        && let Some(device) = self.gpu_devices.get(self.selected_gpu)
                    {
                        let memory_gib = device.memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {:.1} GiB",
                                device.vendor, device.opencl_version, memory_gib
                            ))
                            .color(MUTED)
                            .size(10.0),
                        );
                    }
                    ui.label(RichText::new(&self.gpu_status).color(MUTED).size(11.0));

                    ui.add_space(14.0);
                    match self.mode {
                        SearchMode::PrivateKey => {}
                        SearchMode::NewMnemonic => {
                            field_label(ui, "BIP39 Passphrase（可选）");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.passphrase)
                                    .password(true)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        SearchMode::ExistingMnemonic => {
                            field_label(ui, "已有助记词");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.mnemonic)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(10.0);
                            ui.columns(3, |columns| {
                                field_label(&mut columns[0], "起始索引");
                                columns[0]
                                    .add(egui::DragValue::new(&mut self.start_index).speed(1));
                                field_label(&mut columns[1], "结束索引");
                                columns[1]
                                    .add(egui::DragValue::new(&mut self.max_index).speed(100));
                                field_label(&mut columns[2], "Passphrase（可选）");
                                columns[2].add(
                                    egui::TextEdit::singleline(&mut self.passphrase)
                                        .password(true)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        }
                    }
                });
                if self.network != previous_network
                    || self.threads != previous_threads
                    || self.compute_preference != previous_preference
                    || self.selected_gpu != previous_gpu
                {
                    self.reset_task_state();
                    self.benchmark_status = None;
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    info_badge(ui, self.network.category(), BLUE);
                    info_badge(ui, &self.compute_note(), WARNING);
                    info_badge(ui, self.network.address_format(), MUTED);
                    info_badge(ui, &format!("标准路径 {}", self.network.path(0)), ACCENT);
                });
            });
    }

    fn estimate_panel(&mut self, ui: &mut egui::Ui) {
        let expected = self.expected_attempts();
        let measured_rate = self.measured_rate();
        let mean = measured_rate.map(|rate| expected / rate);
        let p50 = measured_rate.map(|rate| expected * std::f64::consts::LN_2 / rate);
        let p90 = measured_rate.map(|rate| expected * std::f64::consts::LN_10 / rate);

        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(8.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("算力与预计时间").size(16.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let button_text = if self.benchmarking {
                            "正在测速"
                        } else if measured_rate.is_some() {
                            "重新测速"
                        } else {
                            "测算本机速度"
                        };
                        let response = ui.add_enabled(
                            !self.running && !self.benchmarking,
                            egui::Button::new(button_text).fill(PANEL_ALT),
                        );
                        if response.clicked() {
                            self.start_benchmark();
                        }
                        if self.benchmarking {
                            ui.add(egui::Spinner::new().size(16.0));
                        }
                    });
                });
                ui.add_space(14.0);

                ui.columns(4, |columns| {
                    stat_cell(
                        &mut columns[0],
                        "理论平均尝试",
                        &format_count(expected),
                        None,
                    );
                    stat_cell(
                        &mut columns[1],
                        "本机实测速度",
                        &measured_rate
                            .map(|rate| format!("{}/s", format_count(rate)))
                            .unwrap_or_else(|| "待测速".into()),
                        None,
                    );
                    stat_cell(
                        &mut columns[2],
                        "50% 命中时间",
                        &p50.map(format_duration).unwrap_or_else(|| "待测速".into()),
                        Some("50% 累计概率"),
                    );
                    stat_cell(
                        &mut columns[3],
                        "90% 命中时间",
                        &p90.map(format_duration).unwrap_or_else(|| "待测速".into()),
                        Some("90% 累计概率"),
                    );
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("平均耗时").color(MUTED));
                    ui.label(
                        RichText::new(
                            mean.map(format_duration)
                                .unwrap_or_else(|| "完成一次测速后显示".into()),
                        )
                        .strong(),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new("概率任务没有确定倒计时，实际时间可能更短或更长")
                            .color(WARNING)
                            .size(11.0),
                    );
                });

                if let Some(status) = &self.benchmark_status {
                    ui.add_space(7.0);
                    ui.label(RichText::new(status).color(ACCENT).size(11.0));
                }
            });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.running {
                if ui
                    .add(
                        egui::Button::new("停止任务")
                            .fill(DANGER)
                            .min_size(Vec2::new(120.0, 40.0)),
                    )
                    .clicked()
                {
                    self.stop_search();
                }
                running_pulse(ui);
            } else if ui
                .add_enabled(
                    !self.benchmarking,
                    egui::Button::new("开始生成")
                        .fill(ACCENT)
                        .min_size(Vec2::new(120.0, 40.0)),
                )
                .clicked()
            {
                self.start_search();
            }

            ui.add_space(8.0);
            ui.label(RichText::new(&self.status).color(if self.running { ACCENT } else { MUTED }));
        });

        if let Some(error) = &self.error {
            ui.add_space(10.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(65, 32, 38))
                .stroke(Stroke::new(1.0, DANGER))
                .corner_radius(6.0)
                .inner_margin(11.0)
                .show(ui, |ui| {
                    ui.colored_label(Color32::from_rgb(255, 184, 191), error);
                });
        }
    }

    fn live_panel(&self, ui: &mut egui::Ui) {
        let probability = self.hit_probability();
        let animated_probability =
            ui.ctx()
                .animate_value_with_time(Id::new("hit_probability"), probability as f32, 0.28);
        let measured_rate = self.measured_rate();
        let expected = self.expected_attempts();
        let mean_remaining = measured_rate.map(|rate| expected / rate);

        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(8.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.columns(4, |columns| {
                    stat_cell(
                        &mut columns[0],
                        "已生成候选",
                        &format_count(self.attempts as f64),
                        None,
                    );
                    stat_cell(
                        &mut columns[1],
                        "当前速度",
                        &format!("{}/s", format_count(self.rate)),
                        None,
                    );
                    stat_cell(
                        &mut columns[2],
                        "运行时间",
                        &format_duration(self.elapsed_seconds),
                        None,
                    );
                    stat_cell(
                        &mut columns[3],
                        "平均等待",
                        &mean_remaining
                            .map(format_duration)
                            .unwrap_or_else(|| "待测速".into()),
                        Some("随机搜索具有无记忆性，这是当前算力下的平均等待"),
                    );
                });
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("累计命中概率").color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format_probability(probability)).strong());
                    });
                });
                ui.add(
                    ProgressBar::new(animated_probability)
                        .desired_height(12.0)
                        .fill(ACCENT)
                        .animate(self.running),
                );
            });
    }

    fn result_panel(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.result.clone() else {
            return;
        };
        let reveal_factor = ui
            .ctx()
            .animate_bool_with_time(Id::new("result_visible"), true, 0.22);
        ui.add_space(10.0 * reveal_factor);

        egui::Frame::new()
            .fill(Color32::from_rgb(20, 41, 36))
            .stroke(Stroke::new(1.0, ACCENT))
            .corner_radius(8.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("命中结果 · {}", result.network.label()))
                            .size(18.0)
                            .strong()
                            .color(ACCENT_BRIGHT),
                    );
                });
                ui.add_space(12.0);

                value_row(ui, "地址", &result.address, true);
                value_row(ui, "公钥", &result.public_key, true);
                if let Some(path) = &result.derivation_path {
                    value_row(ui, "派生路径", path, true);
                }

                value_row(
                    ui,
                    &format!("私钥 · {}", result.private_key_format),
                    &result.private_key,
                    true,
                );

                if let Some(mnemonic) = &result.mnemonic {
                    value_row(ui, "助记词", mnemonic, true);
                }

                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if !result.requested_prefix.is_empty() {
                        info_badge(ui, &format!("前缀 {}", result.requested_prefix), ACCENT);
                    }
                    if !result.requested_suffix.is_empty() {
                        info_badge(ui, &format!("尾号 {}", result.requested_suffix), ACCENT);
                    }
                    info_badge(
                        ui,
                        &format!("{} 次尝试", format_count(result.attempts as f64)),
                        MUTED,
                    );
                    info_badge(
                        ui,
                        &format!("耗时 {}", format_duration(result.elapsed_seconds)),
                        MUTED,
                    );
                    info_badge(
                        ui,
                        &format!("平均 {}/s", format_count(result.average_rate)),
                        MUTED,
                    );
                    info_badge(ui, &result.compute_backend, BLUE);
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("导出口令").color(MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.export_password)
                            .password(true)
                            .hint_text("留空导出明文 JSON")
                            .desired_width(260.0),
                    );
                    if ui
                        .add(egui::Button::new("导出结果").fill(PANEL_ALT))
                        .clicked()
                    {
                        self.export_result();
                    }
                });

                let export_hint = if self.export_password.is_empty() {
                    "明文文件包含私钥或助记词，请离线妥善保存。"
                } else {
                    "将使用 Argon2id + XChaCha20-Poly1305 加密。"
                };
                ui.label(
                    RichText::new(export_hint)
                        .color(if self.export_password.is_empty() {
                            WARNING
                        } else {
                            MUTED
                        })
                        .size(11.0),
                );
                if let Some(status) = &self.export_status {
                    ui.label(RichText::new(status).color(ACCENT).size(11.0));
                }
            });
    }
}

impl eframe::App for VanityApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_events();
        if self.running || self.benchmarking || self.result.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(ui, |ui| {
                let height = ui.available_height();
                ui.horizontal_top(|ui| {
                    egui::Frame::new()
                        .fill(SIDEBAR)
                        .inner_margin(20.0)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_min_size(Vec2::new(230.0, height));
                                ui.set_max_width(230.0);
                                self.sidebar(ui);
                            });
                        });

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_min_width((ui.available_width() - 24.0).max(690.0));
                                ui.add_space(22.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(22.0);
                                    ui.vertical(|ui| {
                                        self.header(ui);
                                        ui.add_space(18.0);
                                        self.config_panel(ui);
                                        ui.add_space(14.0);
                                        self.estimate_panel(ui);
                                        ui.add_space(14.0);
                                        self.controls(ui);
                                        ui.add_space(14.0);
                                        self.live_panel(ui);
                                        self.result_panel(ui);
                                        ui.add_space(24.0);
                                    });
                                });
                            });
                        });
                });
            });
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\msyh.ttc") {
        fonts
            .font_data
            .insert("chinese".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "chinese".into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("chinese".into());
    }
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.selection.bg_fill = ACCENT;
    visuals.widgets.inactive.bg_fill = PANEL_ALT;
    visuals.widgets.hovered.bg_fill = PANEL_HOVER;
    visuals.widgets.active.bg_fill = ACCENT_BRIGHT;
    visuals.widgets.inactive.corner_radius = 6.0.into();
    visuals.widgets.hovered.corner_radius = 6.0.into();
    visuals.widgets.active.corner_radius = 6.0.into();
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(15.0, 9.0);
        style.visuals.override_text_color = Some(TEXT);
    });
}

fn network_group(ui: &mut egui::Ui, title: &str, family: NetworkFamily, selected: &mut Network) {
    let networks: Vec<Network> = Network::ALL
        .into_iter()
        .filter(|network| network.family() == family)
        .collect();
    if networks.is_empty() {
        return;
    }
    ui.label(RichText::new(title).color(MUTED).size(11.0));
    for network in networks {
        ui.selectable_value(selected, network, network.label());
    }
}

fn status_pill(ui: &mut egui::Ui, status: &str, running: bool, found: bool) {
    let color = if found {
        ACCENT
    } else if running {
        BLUE
    } else {
        MUTED
    };
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(color, "●");
                ui.label(RichText::new(status).color(color).size(12.0));
            });
        });
}

fn security_line(ui: &mut egui::Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.colored_label(ACCENT, "●");
        ui.label(RichText::new(label).size(12.0));
    });
}

fn field_label(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).color(MUTED).size(12.0));
}

fn info_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(PANEL_ALT)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).size(11.0));
        });
}

fn stat_cell(ui: &mut egui::Ui, label: &str, value: &str, hint: Option<&str>) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).color(MUTED).size(11.0));
        ui.label(RichText::new(value).size(18.0).strong());
        if let Some(hint) = hint {
            ui.label(RichText::new(hint).color(MUTED).size(10.0));
        }
    });
}

fn running_pulse(ui: &mut egui::Ui) {
    let time = ui.input(|input| input.time) as f32;
    let phase = (time * 3.4).sin() * 0.5 + 0.5;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
    let alpha = (70.0 + phase * 150.0) as u8;
    ui.painter().circle_filled(
        rect.center(),
        4.0 + phase * 2.2,
        Color32::from_rgba_unmultiplied(41, 203, 158, alpha),
    );
}

fn value_row(ui: &mut egui::Ui, label: &str, value: &str, copyable: bool) {
    ui.label(RichText::new(label).color(MUTED).size(11.0));
    ui.horizontal(|ui| {
        let mut display = value.to_owned();
        ui.add_sized(
            [ui.available_width() - 66.0, 30.0],
            egui::TextEdit::singleline(&mut display)
                .interactive(false)
                .font(egui::TextStyle::Monospace),
        );
        if copyable && ui.button("复制").clicked() {
            ui.ctx().copy_text(value.to_owned());
        }
    });
    ui.add_space(6.0);
}

fn format_count(value: f64) -> String {
    if !value.is_finite() {
        return "∞".into();
    }
    if value >= 1_000_000_000_000.0 {
        format!("{:.2} T", value / 1_000_000_000_000.0)
    } else if value >= 1_000_000_000.0 {
        format!("{:.2} B", value / 1_000_000_000.0)
    } else if value >= 1_000_000.0 {
        format!("{:.2} M", value / 1_000_000.0)
    } else if value >= 1_000.0 {
        format!("{:.2} K", value / 1_000.0)
    } else {
        format!("{:.0}", value)
    }
}

fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "不可估算".into();
    }
    if seconds == 0.0 {
        "0 秒".into()
    } else if seconds < 0.1 {
        "< 0.1 秒".into()
    } else if seconds < 60.0 {
        format!("{seconds:.1} 秒")
    } else if seconds < 3_600.0 {
        format!("{:.1} 分钟", seconds / 60.0)
    } else if seconds < 86_400.0 {
        format!("{:.1} 小时", seconds / 3_600.0)
    } else if seconds < 31_536_000.0 {
        format!("{:.1} 天", seconds / 86_400.0)
    } else {
        format!("{:.2} 年", seconds / 31_536_000.0)
    }
}

fn format_probability(probability: f64) -> String {
    if probability >= 0.999_999 {
        "> 99.9999%".into()
    } else if probability >= 0.01 {
        format!("{:.4}%", probability * 100.0)
    } else {
        format!("{:.6}%", probability * 100.0)
    }
}
