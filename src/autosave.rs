use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{export, search::SearchResult};

pub fn save_plaintext(result: &SearchResult) -> Result<PathBuf, String> {
    let directory = output_directory()?;
    fs::create_dir_all(&directory).map_err(|error| format!("创建自动保存目录失败：{error}"))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_millis();
    let tail_start = result.address.len().saturating_sub(8);
    let tail = sanitize_filename(&result.address[tail_start..]);
    let filename = format!(
        "{}-{}-{}-{timestamp}.json",
        result.network.short_label().to_ascii_lowercase(),
        tail,
        result.index.unwrap_or(0)
    );
    let path = directory.join(filename);
    let data = export::export_json(result, None)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| format!("创建自动保存文件失败：{error}"))?;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("写入自动保存文件失败：{error}"))?;
    Ok(path)
}

fn output_directory() -> Result<PathBuf, String> {
    if let Ok(executable) = std::env::current_exe()
        && let Some(parent) = executable.parent()
    {
        return Ok(parent.join("generated-wallets"));
    }
    std::env::current_dir()
        .map(|directory| directory.join("generated-wallets"))
        .map_err(|error| format!("无法确定自动保存目录：{error}"))
}

fn sanitize_filename(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect()
}
