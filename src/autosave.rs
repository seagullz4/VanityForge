use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{export, search::SearchResult};

#[derive(Debug, Clone)]
pub struct SavedWallet {
    pub path: PathBuf,
    pub created_at_unix: u64,
    pub result: SearchResult,
}

pub fn save_plaintext(result: &SearchResult) -> Result<PathBuf, String> {
    let directory = output_directory()?;
    save_plaintext_to(&directory, result)
}

fn save_plaintext_to(directory: &Path, result: &SearchResult) -> Result<PathBuf, String> {
    fs::create_dir_all(directory).map_err(|error| format!("创建自动保存目录失败：{error}"))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_millis();
    let tail_start = result.address.len().saturating_sub(8);
    let tail = sanitize_filename(&result.address[tail_start..]);
    let data = export::export_json(result, None)?;
    for sequence in 0..1000_u16 {
        let suffix = if sequence == 0 {
            String::new()
        } else {
            format!("-{sequence}")
        };
        let filename = format!(
            "{}-{}-{}-{timestamp}{suffix}.json",
            result.network.short_label().to_ascii_lowercase(),
            tail,
            result.index.unwrap_or(0)
        );
        let path = directory.join(filename);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(&data)
                    .and_then(|_| file.sync_all())
                    .map_err(|error| format!("写入自动保存文件失败：{error}"))?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("创建自动保存文件失败：{error}")),
        }
    }
    Err("自动保存文件名冲突次数过多".into())
}

pub fn load_saved() -> Result<Vec<SavedWallet>, String> {
    let directory = output_directory()?;
    load_saved_from(&directory)
}

fn load_saved_from(directory: &Path) -> Result<Vec<SavedWallet>, String> {
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let entries =
        fs::read_dir(directory).map_err(|error| format!("读取自动保存目录失败：{error}"))?;
    let mut saved = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let Ok(data) = fs::read(&path) else {
            continue;
        };
        let Ok((created_at_unix, result)) = export::import_plaintext(&data) else {
            continue;
        };
        saved.push(SavedWallet {
            path,
            created_at_unix,
            result,
        });
    }
    saved.sort_by(|left, right| {
        right
            .created_at_unix
            .cmp(&left.created_at_unix)
            .then_with(|| right.path.cmp(&left.path))
    });
    Ok(saved)
}

pub fn delete_saved(path: &Path) -> Result<(), String> {
    let directory = output_directory()?;
    delete_saved_from(&directory, path)
}

fn delete_saved_from(directory: &Path, path: &Path) -> Result<(), String> {
    let canonical_directory =
        fs::canonicalize(directory).map_err(|error| format!("定位自动保存目录失败：{error}"))?;
    let canonical_path =
        fs::canonicalize(path).map_err(|error| format!("定位自动保存文件失败：{error}"))?;
    if canonical_path.parent() != Some(canonical_directory.as_path())
        || canonical_path.extension().and_then(|value| value.to_str()) != Some("json")
    {
        return Err("拒绝删除自动保存目录之外的文件".into());
    }
    fs::remove_file(canonical_path).map_err(|error| format!("删除自动保存结果失败：{error}"))
}

pub fn output_directory() -> Result<PathBuf, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Network;

    fn sample_result() -> SearchResult {
        SearchResult {
            network: Network::Ethereum,
            requested_prefix: "a".into(),
            requested_suffix: String::new(),
            address: "0xabcdef0000000000000000000000000000000000".into(),
            private_key: "0x01".into(),
            private_key_format: "test".into(),
            secret_key_hex: "01".into(),
            public_key: "02".into(),
            mnemonic: None,
            derivation_path: None,
            index: None,
            attempts: 1,
            elapsed_seconds: 0.1,
            average_rate: 10.0,
            compute_backend: "CPU".into(),
        }
    }

    #[test]
    fn saved_wallet_round_trip_and_manual_delete() {
        let directory = std::env::temp_dir().join(format!(
            "vanityforge-autosave-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = save_plaintext_to(&directory, &sample_result()).unwrap();
        let saved = load_saved_from(&directory).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].result.address, sample_result().address);
        delete_saved_from(&directory, &path).unwrap();
        assert!(load_saved_from(&directory).unwrap().is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
}
