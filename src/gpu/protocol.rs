use std::{
    path::PathBuf,
    process::{Child, Command},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuDevice {
    pub index: usize,
    pub name: String,
    pub vendor: String,
    pub memory_bytes: u64,
    pub compute_units: u32,
    pub opencl_version: String,
    pub host_unified_memory: bool,
    pub max_clock_mhz: u32,
}

pub fn detect_devices() -> Result<Vec<GpuDevice>, String> {
    let helper = helper_path().ok_or_else(|| "未找到 GPU 辅助程序".to_string())?;
    let output = Command::new(helper)
        .arg("--list-devices")
        .creation_flags_no_window()
        .output()
        .map_err(|error| format!("无法启动 GPU 探测：{error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let devices: Vec<GpuDevice> = text.lines().filter_map(parse_device_line).collect();
    if devices.is_empty() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if detail.is_empty() {
            "未发现支持 OpenCL 的 GPU".into()
        } else {
            format!("未发现可用 GPU：{detail}")
        })
    } else {
        Ok(devices)
    }
}

pub fn preferred_device_position(devices: &[GpuDevice]) -> Option<usize> {
    devices
        .iter()
        .enumerate()
        .max_by_key(|(_, device)| {
            let compute_hint = u64::from(device.compute_units)
                .saturating_mul(u64::from(device.max_clock_mhz.max(1)));
            (
                !device.host_unified_memory,
                compute_hint,
                device.memory_bytes,
            )
        })
        .map(|(position, _)| position)
}

pub(super) fn helper_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe()
        && let Some(directory) = executable.parent()
    {
        candidates.push(directory.join(gpu_helper_name()));
        candidates.push(directory.join("gpu").join(gpu_helper_name()));
    }
    if let Ok(directory) = std::env::current_dir() {
        candidates.push(
            directory
                .join("gpu-helper")
                .join("bin")
                .join(gpu_helper_name()),
        );
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(windows)]
fn gpu_helper_name() -> &'static str {
    "vanity-gpu-helper.exe"
}

#[cfg(not(windows))]
fn gpu_helper_name() -> &'static str {
    "vanity-gpu-helper"
}

pub(super) fn gpu_command(helper: &PathBuf) -> Command {
    let mut command = Command::new(helper);
    command.current_dir(helper.parent().unwrap_or_else(|| std::path::Path::new(".")));
    command.creation_flags_no_window();
    command
}

pub(super) fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub(super) fn parse_speed_line(line: &str) -> Option<(f64, u64)> {
    let rest = line.strip_prefix("VANITY_SPEED rate=")?;
    let (rate, attempts) = rest.split_once(" attempts=")?;
    Some((rate.parse().ok()?, attempts.parse().ok()?))
}

pub(super) fn parse_result_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("VANITY_RESULT offset=")?;
    let (offset, address) = rest.split_once(" address=")?;
    Some((offset.to_string(), address.to_string()))
}

pub(super) fn parse_ed25519_result_line(line: &str) -> Option<(u64, String)> {
    let rest = line.strip_prefix("VANITY_ED25519_RESULT index=")?;
    let (index, public) = rest.split_once(" public=")?;
    Some((index.parse().ok()?, public.to_string()))
}

pub(super) fn parse_benchmark_line(line: &str) -> Option<(u64, f64, f64)> {
    let rest = line.strip_prefix("VANITY_BENCHMARK attempts=")?;
    let (attempts, rest) = rest.split_once(" elapsed=")?;
    let (elapsed, rate) = rest.split_once(" rate=")?;
    Some((
        attempts.parse().ok()?,
        elapsed.parse().ok()?,
        rate.parse().ok()?,
    ))
}

pub(super) fn parse_batch_result_line(line: &str) -> Option<(u64, Option<usize>)> {
    let rest = line.strip_prefix("VANITY_BATCH_RESULT attempts=")?;
    let (attempts, index) = rest.split_once(" index=")?;
    let index = index.parse::<i64>().ok()?;
    Some((
        attempts.parse().ok()?,
        (index >= 0).then_some(index as usize),
    ))
}

pub(super) fn parse_value(line: &str, prefix: &str) -> Option<u64> {
    line.strip_prefix(prefix)?.parse().ok()
}

pub(super) fn decode_32(value: &str, label: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(value).map_err(|error| format!("{label}解析失败：{error}"))?;
    bytes
        .try_into()
        .map_err(|_| format!("{label}长度必须为 32 字节"))
}

fn parse_device_line(line: &str) -> Option<GpuDevice> {
    let mut parts = line.strip_prefix("VANITY_DEVICE|")?.split('|');
    Some(GpuDevice {
        index: parts.next()?.parse().ok()?,
        name: parts.next()?.to_string(),
        vendor: parts.next()?.to_string(),
        memory_bytes: parts.next()?.parse().ok()?,
        compute_units: parts
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
        opencl_version: parts.next().unwrap_or("OpenCL").to_string(),
        host_unified_memory: parts.next().is_some_and(parse_opencl_bool),
        max_clock_mhz: parts
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
    })
}

fn parse_opencl_bool(value: &str) -> bool {
    value == "1" || value.eq_ignore_ascii_case("true")
}

#[cfg(windows)]
trait CommandWindowsExt {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

#[cfg(windows)]
impl CommandWindowsExt for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

#[cfg(not(windows))]
trait CommandWindowsExt {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

#[cfg(not(windows))]
impl CommandWindowsExt for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_protocol() {
        assert_eq!(
            parse_speed_line("VANITY_SPEED rate=1.23e+08 attempts=456"),
            Some((123_000_000.0, 456))
        );
        let device = parse_device_line(
            "VANITY_DEVICE|0|NVIDIA GeForce RTX|NVIDIA Corporation|8589934592|24|OpenCL 3.0 CUDA|0|2370",
        )
        .unwrap();
        assert_eq!(device.index, 0);
        assert_eq!(device.name, "NVIDIA GeForce RTX");
        assert_eq!(device.compute_units, 24);
        assert!(!device.host_unified_memory);
        assert_eq!(device.max_clock_mhz, 2370);
        assert!(parse_opencl_bool("1"));
        assert!(parse_opencl_bool("true"));
        assert!(!parse_opencl_bool("0"));
        assert_eq!(
            parse_ed25519_result_line("VANITY_ED25519_RESULT index=332 public=19d560f76ec1dd6b"),
            Some((332, "19d560f76ec1dd6b".into()))
        );
        assert_eq!(
            parse_batch_result_line("VANITY_BATCH_RESULT attempts=256 index=17"),
            Some((256, Some(17)))
        );
        assert_eq!(
            parse_batch_result_line("VANITY_BATCH_RESULT attempts=256 index=-1"),
            Some((256, None))
        );
    }

    #[test]
    fn prefers_a_capable_discrete_gpu_without_model_specific_rules() {
        let devices = vec![
            GpuDevice {
                index: 0,
                name: "Integrated GPU".into(),
                vendor: "Vendor A".into(),
                memory_bytes: 16 * 1024 * 1024 * 1024,
                compute_units: 32,
                opencl_version: "OpenCL 3.0".into(),
                host_unified_memory: true,
                max_clock_mhz: 2_000,
            },
            GpuDevice {
                index: 1,
                name: "Discrete GPU".into(),
                vendor: "Vendor B".into(),
                memory_bytes: 8 * 1024 * 1024 * 1024,
                compute_units: 24,
                opencl_version: "OpenCL 3.0".into(),
                host_unified_memory: false,
                max_clock_mhz: 2_400,
            },
        ];

        assert_eq!(preferred_device_position(&devices), Some(1));
    }
}
