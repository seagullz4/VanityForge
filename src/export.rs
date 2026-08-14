use argon2::Argon2;
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::search::SearchResult;

#[derive(Serialize)]
struct PlainExport<'a> {
    format: &'static str,
    created_at_unix: u64,
    result: &'a SearchResult,
}

#[derive(Deserialize)]
struct PlainImport {
    format: String,
    created_at_unix: u64,
    result: SearchResult,
}

#[derive(Serialize)]
struct EncryptedExport {
    format: &'static str,
    kdf: &'static str,
    cipher: &'static str,
    salt_hex: String,
    nonce_hex: String,
    ciphertext_hex: String,
}

pub fn export_json(result: &SearchResult, password: Option<&str>) -> Result<Vec<u8>, String> {
    let created_at_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let payload = serde_json::to_vec_pretty(&PlainExport {
        format: "vanityforge/v4",
        created_at_unix,
        result,
    })
    .map_err(|e| e.to_string())?;

    let Some(password) = password.filter(|value| !value.is_empty()) else {
        return Ok(payload);
    };

    let mut salt = [0_u8; 16];
    let mut nonce = [0_u8; 24];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);

    let mut key = [0_u8; 32];
    Argon2::default()
        .hash_password_into(password.as_bytes(), &salt, &mut key)
        .map_err(|e| format!("密钥派生失败：{e}"))?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), payload.as_ref())
        .map_err(|e| format!("加密失败：{e}"))?;
    key.zeroize();

    serde_json::to_vec_pretty(&EncryptedExport {
        format: "vanityforge/encrypted-v1",
        kdf: "Argon2id",
        cipher: "XChaCha20-Poly1305",
        salt_hex: hex::encode(salt),
        nonce_hex: hex::encode(nonce),
        ciphertext_hex: hex::encode(ciphertext),
    })
    .map_err(|e| e.to_string())
}

pub fn import_plaintext(data: &[u8]) -> Result<(u64, SearchResult), String> {
    let stored: PlainImport =
        serde_json::from_slice(data).map_err(|error| format!("读取自动保存结果失败：{error}"))?;
    if stored.format != "vanityforge/v4" {
        return Err(format!("不支持的自动保存格式：{}", stored.format));
    }
    Ok((stored.created_at_unix, stored.result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Network;

    fn sample_result() -> SearchResult {
        SearchResult {
            network: Network::Tron,
            requested_prefix: String::new(),
            requested_suffix: "2HC".into(),
            address: "TMVQGm1qAQYVdetCeGRRkTWYYrLXuHK2HC".into(),
            private_key: "0000000000000000000000000000000000000000000000000000000000000001".into(),
            private_key_format: "TRON 十六进制私钥".into(),
            secret_key_hex: "0000000000000000000000000000000000000000000000000000000000000001"
                .into(),
            public_key: "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798".into(),
            mnemonic: None,
            derivation_path: None,
            index: None,
            attempts: 1,
            elapsed_seconds: 0.01,
            average_rate: 100.0,
            compute_backend: "CPU".into(),
        }
    }

    #[test]
    fn encrypted_export_does_not_contain_plaintext_secret() {
        let bytes = export_json(&sample_result(), Some("correct horse battery staple")).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("vanityforge/encrypted-v1"));
        assert!(!text.contains("0000000000000000000000000000000000000000000000000000000000000001"));
        assert!(!text.contains("TMVQGm1qAQYVdetCeGRRkTWYYrLXuHK2HC"));
    }
}
