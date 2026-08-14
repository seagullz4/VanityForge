use std::str::FromStr;

use bip39::{Language, Mnemonic};
use bitcoin::{Address, CompressedPublicKey, address::KnownHrp, hashes::Hash as BitcoinHash};
use ed25519_dalek::SigningKey;
use k256::{
    FieldBytes, Scalar, SecretKey,
    elliptic_curve::{ff::PrimeField, sec1::ToEncodedPoint},
};
use rand::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest as Sha2Digest, Sha256};
use sha3::Keccak256;
use slip10::{BIP32Path, Curve, derive_key_from_path};
use tiny_hderive::bip32::ExtendedPrivKey;
use zeroize::Zeroize;

const BASE58: &str = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const BECH32_DATA: &str = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Network {
    Tron,
    Ethereum,
    Bsc,
    Polygon,
    Arbitrum,
    Optimism,
    Base,
    Avalanche,
    Bitcoin,
    Litecoin,
    Dogecoin,
    Solana,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VanityPattern {
    pub prefix: String,
    pub suffix: String,
}

impl VanityPattern {
    pub fn character_count(&self) -> usize {
        self.prefix.len() + self.suffix.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkFamily {
    Tron,
    Evm,
    BitcoinSegwit,
    Base58P2pkh,
    Solana,
}

#[derive(Debug, Clone)]
pub struct WalletMaterial {
    pub secret_bytes: [u8; 32],
    pub address: String,
    pub private_key: String,
    pub private_key_format: &'static str,
    pub public_key: String,
}

impl Network {
    pub const ALL: [Self; 12] = [
        Self::Tron,
        Self::Ethereum,
        Self::Bsc,
        Self::Polygon,
        Self::Arbitrum,
        Self::Optimism,
        Self::Base,
        Self::Avalanche,
        Self::Bitcoin,
        Self::Litecoin,
        Self::Dogecoin,
        Self::Solana,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tron => "TRON",
            Self::Ethereum => "Ethereum",
            Self::Bsc => "BNB Smart Chain",
            Self::Polygon => "Polygon",
            Self::Arbitrum => "Arbitrum One",
            Self::Optimism => "Optimism",
            Self::Base => "Base",
            Self::Avalanche => "Avalanche C-Chain",
            Self::Bitcoin => "Bitcoin",
            Self::Litecoin => "Litecoin",
            Self::Dogecoin => "Dogecoin",
            Self::Solana => "Solana",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Tron => "TRX",
            Self::Ethereum => "ETH",
            Self::Bsc => "BSC",
            Self::Polygon => "POL",
            Self::Arbitrum => "ARB",
            Self::Optimism => "OP",
            Self::Base => "BASE",
            Self::Avalanche => "AVAX",
            Self::Bitcoin => "BTC",
            Self::Litecoin => "LTC",
            Self::Dogecoin => "DOGE",
            Self::Solana => "SOL",
        }
    }

    pub fn category(self) -> &'static str {
        match self.family() {
            NetworkFamily::Evm => "EVM 网络",
            NetworkFamily::Tron => "TRON",
            NetworkFamily::BitcoinSegwit | NetworkFamily::Base58P2pkh => "UTXO 网络",
            NetworkFamily::Solana => "Ed25519 网络",
        }
    }

    pub fn family(self) -> NetworkFamily {
        match self {
            Self::Tron => NetworkFamily::Tron,
            Self::Ethereum
            | Self::Bsc
            | Self::Polygon
            | Self::Arbitrum
            | Self::Optimism
            | Self::Base
            | Self::Avalanche => NetworkFamily::Evm,
            Self::Bitcoin => NetworkFamily::BitcoinSegwit,
            Self::Litecoin | Self::Dogecoin => NetworkFamily::Base58P2pkh,
            Self::Solana => NetworkFamily::Solana,
        }
    }

    pub fn path(self, index: u32) -> String {
        match self {
            Self::Tron => format!("m/44'/195'/0'/0/{index}"),
            Self::Ethereum
            | Self::Bsc
            | Self::Polygon
            | Self::Arbitrum
            | Self::Optimism
            | Self::Base
            | Self::Avalanche => format!("m/44'/60'/0'/0/{index}"),
            Self::Bitcoin => format!("m/84'/0'/0'/0/{index}"),
            Self::Litecoin => format!("m/44'/2'/0'/0/{index}"),
            Self::Dogecoin => format!("m/44'/3'/0'/0/{index}"),
            Self::Solana => format!("m/44'/501'/{index}'/0'"),
        }
    }

    pub fn address_format(self) -> &'static str {
        match self {
            Self::Tron => "Base58Check，以 T 开头",
            Self::Ethereum
            | Self::Bsc
            | Self::Polygon
            | Self::Arbitrum
            | Self::Optimism
            | Self::Base
            | Self::Avalanche => "20 字节 EVM 地址，0x 十六进制",
            Self::Bitcoin => "Native SegWit P2WPKH，bc1q 开头",
            Self::Litecoin => "P2PKH，L 开头",
            Self::Dogecoin => "P2PKH，D 开头",
            Self::Solana => "Ed25519 公钥 Base58",
        }
    }

    pub fn fixed_prefix(self) -> &'static str {
        match self {
            Self::Tron => "T",
            Self::Ethereum
            | Self::Bsc
            | Self::Polygon
            | Self::Arbitrum
            | Self::Optimism
            | Self::Base
            | Self::Avalanche => "0x",
            Self::Bitcoin => "bc1q",
            Self::Litecoin => "L",
            Self::Dogecoin => "D",
            Self::Solana => "",
        }
    }

    pub fn pattern_hint(self) -> String {
        let fixed = self.fixed_prefix();
        if fixed.is_empty() {
            "前缀从地址首位开始".into()
        } else {
            format!("前缀位于固定标识 {fixed} 之后")
        }
    }

    pub fn compatibility_note(self) -> &'static str {
        match self.family() {
            NetworkFamily::Evm => "EVM 网络共享同一地址和 m/44'/60' 派生路径。",
            NetworkFamily::Solana => "Solana 使用 Ed25519，与 EVM/TRON 私钥体系不同。",
            NetworkFamily::BitcoinSegwit => "使用 Native SegWit 地址，恢复时请选择 BIP84。",
            NetworkFamily::Base58P2pkh => "使用兼容性较广的传统 P2PKH 地址。",
            NetworkFamily::Tron => "使用 TRON 标准 coin type 195 派生路径。",
        }
    }

    pub fn validate_pattern(self, prefix: &str, suffix: &str) -> Result<VanityPattern, String> {
        let prefix = self.normalize_prefix(prefix.trim());
        let suffix = self.normalize_component(suffix.trim(), "尾号")?;
        let prefix = self.normalize_component(&prefix, "前缀")?;

        if prefix.is_empty() && suffix.is_empty() {
            return Err("请至少输入 1 位自定义前缀或尾号".into());
        }
        if prefix.len() > 12 || suffix.len() > 12 {
            return Err("前缀和尾号分别最多支持 12 位".into());
        }
        if prefix.len() + suffix.len() > 24 {
            return Err("前缀与尾号合计最多支持 24 位".into());
        }

        Ok(VanityPattern { prefix, suffix })
    }

    fn normalize_prefix(self, prefix: &str) -> String {
        let fixed = self.fixed_prefix();
        if fixed.is_empty() {
            return prefix.to_owned();
        }
        if matches!(
            self.family(),
            NetworkFamily::Evm | NetworkFamily::BitcoinSegwit
        ) {
            if prefix
                .get(..fixed.len())
                .is_some_and(|value| value.eq_ignore_ascii_case(fixed))
            {
                prefix.get(fixed.len()..).unwrap_or_default().to_owned()
            } else {
                prefix.to_owned()
            }
        } else {
            prefix.strip_prefix(fixed).unwrap_or(prefix).to_owned()
        }
    }

    fn normalize_component(self, value: &str, label: &str) -> Result<String, String> {
        if value.is_empty() {
            return Ok(String::new());
        }
        match self.family() {
            NetworkFamily::Evm => {
                let value = value.strip_prefix("0x").unwrap_or(value);
                if !value.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err(format!("EVM {label}只能包含 0-9、a-f"));
                }
                Ok(value.to_ascii_lowercase())
            }
            NetworkFamily::BitcoinSegwit => {
                let normalized = value.to_ascii_lowercase();
                if !normalized.chars().all(|c| BECH32_DATA.contains(c)) {
                    return Err(format!("Bitcoin Bech32 {label}包含无效字符"));
                }
                Ok(normalized)
            }
            NetworkFamily::Tron | NetworkFamily::Base58P2pkh | NetworkFamily::Solana => {
                if !value.chars().all(|c| BASE58.contains(c)) {
                    return Err(format!("Base58 {label}不能包含 0、O、I、l 等字符"));
                }
                Ok(value.to_owned())
            }
        }
    }

    pub fn alphabet_size(self) -> f64 {
        match self.family() {
            NetworkFamily::Evm => 16.0,
            NetworkFamily::BitcoinSegwit => 32.0,
            NetworkFamily::Tron | NetworkFamily::Base58P2pkh | NetworkFamily::Solana => 58.0,
        }
    }

    pub fn expected_attempts(self, suffix_len: usize) -> f64 {
        self.alphabet_size().powi(suffix_len as i32)
    }
}

pub fn random_secret_with<R>(network: Network, rng: &mut R) -> [u8; 32]
where
    R: RngCore + CryptoRng,
{
    if network.family() == NetworkFamily::Solana {
        let mut bytes = [0_u8; 32];
        rng.fill_bytes(&mut bytes);
        return bytes;
    }

    loop {
        let mut bytes = [0_u8; 32];
        rng.fill_bytes(&mut bytes);
        if SecretKey::from_slice(&bytes).is_ok() {
            return bytes;
        }
    }
}

pub fn random_mnemonic_with<R>(rng: &mut R) -> Result<Mnemonic, String>
where
    R: RngCore + CryptoRng,
{
    let entropy = random_mnemonic_entropy_with(rng);
    mnemonic_from_entropy(&entropy)
}

pub fn random_mnemonic_entropy_with<R>(rng: &mut R) -> [u8; 16]
where
    R: RngCore + CryptoRng,
{
    let mut entropy = [0_u8; 16];
    rng.fill_bytes(&mut entropy);
    entropy
}

pub fn mnemonic_from_entropy(entropy: &[u8; 16]) -> Result<Mnemonic, String> {
    Mnemonic::from_entropy_in(Language::English, entropy).map_err(|e| e.to_string())
}

pub fn parse_mnemonic(words: &str) -> Result<Mnemonic, String> {
    Mnemonic::parse_in_normalized(Language::English, words.trim())
        .map_err(|e| format!("助记词无效：{e}"))
}

pub fn derive_from_mnemonic(
    mnemonic: &Mnemonic,
    passphrase: &str,
    network: Network,
    index: u32,
) -> Result<WalletMaterial, String> {
    let mut secret_bytes = derive_secret_from_mnemonic(mnemonic, passphrase, network, index)?;
    let wallet = wallet_from_secret(&secret_bytes, network);
    secret_bytes.zeroize();
    wallet
}

pub fn derive_secret_from_mnemonic(
    mnemonic: &Mnemonic,
    passphrase: &str,
    network: Network,
    index: u32,
) -> Result<[u8; 32], String> {
    let mut seed = mnemonic.to_seed_normalized(passphrase);
    let path = network.path(index);

    let result = (|| {
        if network.family() == NetworkFamily::Solana {
            let path = BIP32Path::from_str(&path).map_err(|e| format!("Solana 路径无效：{e}"))?;
            derive_key_from_path(&seed, Curve::Ed25519, &path)
                .map(|key| key.key)
                .map_err(|e| format!("Solana 私钥派生失败：{e}"))
        } else {
            ExtendedPrivKey::derive(&seed, path.as_str())
                .map(|child| child.secret())
                .map_err(|e| format!("派生路径失败：{e:?}"))
        }
    })();
    seed.zeroize();
    result
}

pub fn wallet_from_secret(
    secret_bytes: &[u8; 32],
    network: Network,
) -> Result<WalletMaterial, String> {
    if network.family() == NetworkFamily::Solana {
        return solana_wallet(secret_bytes);
    }

    let secret = SecretKey::from_slice(secret_bytes)
        .map_err(|_| "私钥不在 secp256k1 有效范围内".to_string())?;
    let public = secret.public_key();
    let compressed = public.to_encoded_point(true);
    let uncompressed = public.to_encoded_point(false);
    let public_key = hex::encode(compressed.as_bytes());

    let (address, private_key, private_key_format) = match network {
        Network::Tron => {
            let digest = Keccak256::digest(&uncompressed.as_bytes()[1..]);
            let mut payload = Vec::with_capacity(21);
            payload.push(0x41);
            payload.extend_from_slice(&digest[12..]);
            (
                base58check(&payload),
                hex::encode(secret_bytes),
                "TRON 十六进制私钥",
            )
        }
        Network::Ethereum
        | Network::Bsc
        | Network::Polygon
        | Network::Arbitrum
        | Network::Optimism
        | Network::Base
        | Network::Avalanche => {
            let digest = Keccak256::digest(&uncompressed.as_bytes()[1..]);
            (
                format!("0x{}", hex::encode(&digest[12..])),
                format!("0x{}", hex::encode(secret_bytes)),
                "EVM 十六进制私钥",
            )
        }
        Network::Bitcoin => {
            let key = CompressedPublicKey::from_slice(compressed.as_bytes())
                .map_err(|e| format!("Bitcoin 公钥转换失败：{e}"))?;
            (
                Address::p2wpkh(&key, KnownHrp::Mainnet).to_string(),
                wif(secret_bytes, 0x80),
                "Bitcoin WIF（压缩）",
            )
        }
        Network::Litecoin => (
            p2pkh(compressed.as_bytes(), 0x30),
            wif(secret_bytes, 0xb0),
            "Litecoin WIF（压缩）",
        ),
        Network::Dogecoin => (
            p2pkh(compressed.as_bytes(), 0x1e),
            wif(secret_bytes, 0x9e),
            "Dogecoin WIF（压缩）",
        ),
        Network::Solana => unreachable!(),
    };

    Ok(WalletMaterial {
        secret_bytes: *secret_bytes,
        address,
        private_key,
        private_key_format,
        public_key,
    })
}

pub fn public_key_xy_hex(secret_bytes: &[u8; 32]) -> Result<String, String> {
    let secret = SecretKey::from_slice(secret_bytes)
        .map_err(|_| "私钥不在 secp256k1 有效范围内".to_string())?;
    let public = secret.public_key().to_encoded_point(false);
    Ok(hex::encode(&public.as_bytes()[1..]))
}

pub fn add_secp256k1_scalars(
    secret_bytes: &[u8; 32],
    offset_bytes: &[u8; 32],
) -> Result<[u8; 32], String> {
    let secret = Option::<Scalar>::from(Scalar::from_repr(FieldBytes::from(*secret_bytes)))
        .ok_or_else(|| "GPU 种子私钥不在 secp256k1 有效范围内".to_string())?;
    let offset = Option::<Scalar>::from(Scalar::from_repr(FieldBytes::from(*offset_bytes)))
        .ok_or_else(|| "GPU 返回的偏移量不在 secp256k1 有效范围内".to_string())?;
    let combined = secret + offset;
    if combined == Scalar::ZERO {
        return Err("GPU 合成后的私钥为零，请重新生成".into());
    }
    Ok(combined.to_bytes().into())
}

pub fn secret_matches_pattern(
    secret_bytes: &[u8; 32],
    network: Network,
    pattern: &VanityPattern,
) -> Result<bool, String> {
    if network.family() != NetworkFamily::Evm {
        return wallet_from_secret(secret_bytes, network)
            .map(|wallet| matches_pattern(&wallet.address, network, pattern));
    }

    let secret = SecretKey::from_slice(secret_bytes)
        .map_err(|_| "私钥不在 secp256k1 有效范围内".to_string())?;
    let public = secret.public_key().to_encoded_point(false);
    let digest = Keccak256::digest(&public.as_bytes()[1..]);
    Ok(hex_pattern_matches(&digest[12..], pattern))
}

pub fn benchmark_secret(secret_bytes: &[u8; 32], network: Network) -> Result<(), String> {
    if network.family() != NetworkFamily::Evm {
        return wallet_from_secret(secret_bytes, network).map(|_| ());
    }

    let secret = SecretKey::from_slice(secret_bytes)
        .map_err(|_| "私钥不在 secp256k1 有效范围内".to_string())?;
    let public = secret.public_key().to_encoded_point(false);
    let _ = Keccak256::digest(&public.as_bytes()[1..]);
    Ok(())
}

fn hex_pattern_matches(bytes: &[u8], pattern: &VanityPattern) -> bool {
    if pattern.character_count() > bytes.len() * 2 {
        return false;
    }
    let prefix_matches = pattern.prefix.bytes().enumerate().all(|(index, value)| {
        let byte = bytes[index / 2];
        let actual = if index % 2 == 0 {
            byte >> 4
        } else {
            byte & 0x0f
        };
        actual == hex_nibble(value)
    });
    prefix_matches
        && pattern
            .suffix
            .bytes()
            .rev()
            .enumerate()
            .all(|(index, value)| {
                let byte = bytes[bytes.len() - 1 - index / 2];
                let actual = if index % 2 == 0 {
                    byte & 0x0f
                } else {
                    byte >> 4
                };
                actual == hex_nibble(value)
            })
}

fn hex_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => u8::MAX,
    }
}

fn solana_wallet(secret_bytes: &[u8; 32]) -> Result<WalletMaterial, String> {
    let signing_key = SigningKey::from_bytes(secret_bytes);
    let verifying_key = signing_key.verifying_key();
    let public_bytes = verifying_key.to_bytes();
    let mut keypair = [0_u8; 64];
    keypair[..32].copy_from_slice(secret_bytes);
    keypair[32..].copy_from_slice(&public_bytes);

    Ok(WalletMaterial {
        secret_bytes: *secret_bytes,
        address: bs58::encode(public_bytes).into_string(),
        private_key: bs58::encode(keypair).into_string(),
        private_key_format: "Solana 64 字节 Keypair Base58",
        public_key: hex::encode(public_bytes),
    })
}

pub fn matches_pattern(address: &str, network: Network, pattern: &VanityPattern) -> bool {
    let variable = address
        .strip_prefix(network.fixed_prefix())
        .unwrap_or(address);
    if matches!(
        network.family(),
        NetworkFamily::Evm | NetworkFamily::BitcoinSegwit
    ) {
        let variable = variable.to_ascii_lowercase();
        variable.starts_with(&pattern.prefix) && variable.ends_with(&pattern.suffix)
    } else {
        variable.starts_with(&pattern.prefix) && variable.ends_with(&pattern.suffix)
    }
}

fn p2pkh(compressed_public_key: &[u8], version: u8) -> String {
    let hash = bitcoin::hashes::hash160::Hash::hash(compressed_public_key);
    let mut payload = Vec::with_capacity(21);
    payload.push(version);
    payload.extend_from_slice(hash.as_byte_array());
    base58check(&payload)
}

fn wif(secret_bytes: &[u8; 32], version: u8) -> String {
    let mut payload = Vec::with_capacity(34);
    payload.push(version);
    payload.extend_from_slice(secret_bytes);
    payload.push(0x01);
    base58check(&payload)
}

fn base58check(payload: &[u8]) -> String {
    let first = Sha256::digest(payload);
    let second = Sha256::digest(first);
    let mut data = Vec::with_capacity(payload.len() + 4);
    data.extend_from_slice(payload);
    data.extend_from_slice(&second[..4]);
    bs58::encode(data).into_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn private_key_one() -> [u8; 32] {
        let mut key = [0_u8; 32];
        key[31] = 1;
        key
    }

    #[test]
    fn private_key_one_has_known_evm_address() {
        assert_eq!(
            wallet_from_secret(&private_key_one(), Network::Ethereum)
                .unwrap()
                .address,
            "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf"
        );
    }

    #[test]
    fn private_key_one_has_known_tron_address() {
        assert_eq!(
            wallet_from_secret(&private_key_one(), Network::Tron)
                .unwrap()
                .address,
            "TMVQGm1qAQYVdetCeGRRkTWYYrLXuHK2HC"
        );
    }

    #[test]
    fn bitcoin_private_key_one_is_native_segwit() {
        let wallet = wallet_from_secret(&private_key_one(), Network::Bitcoin).unwrap();
        assert!(wallet.address.starts_with("bc1q"));
        assert!(wallet.private_key.starts_with('K') || wallet.private_key.starts_with('L'));
    }

    #[test]
    fn solana_secret_produces_base58_public_key() {
        let wallet = wallet_from_secret(&[0_u8; 32], Network::Solana).unwrap();
        assert_eq!(bs58::decode(&wallet.address).into_vec().unwrap().len(), 32);
        assert_eq!(
            bs58::decode(&wallet.private_key).into_vec().unwrap().len(),
            64
        );
    }

    #[test]
    fn standard_mnemonic_derives_known_evm_address() {
        let mnemonic =
            parse_mnemonic("test test test test test test test test test test test junk").unwrap();
        let wallet = derive_from_mnemonic(&mnemonic, "", Network::Ethereum, 0).unwrap();
        assert_eq!(wallet.address, "0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266");
    }

    #[test]
    fn mnemonic_entropy_round_trip_keeps_standard_words() {
        let entropy = [7_u8; 16];
        let mnemonic = mnemonic_from_entropy(&entropy).unwrap();
        assert_eq!(mnemonic.word_count(), 12);
        assert_eq!(mnemonic.to_entropy(), entropy);
    }

    #[test]
    fn validates_network_alphabets_and_probabilities() {
        assert!(Network::Tron.validate_pattern("T88", "8888").is_ok());
        assert!(Network::Tron.validate_pattern("", "0000").is_err());
        assert_eq!(
            Network::Ethereum.validate_pattern("0xAb", "Cd").unwrap(),
            VanityPattern {
                prefix: "ab".into(),
                suffix: "cd".into(),
            }
        );
        assert!(Network::Bitcoin.validate_pattern("bc1qq8", "s3").is_ok());
        assert!(Network::Bitcoin.validate_pattern("", "b").is_err());
        assert_eq!(Network::Ethereum.expected_attempts(3), 4096.0);
        assert_eq!(Network::Bitcoin.expected_attempts(3), 32768.0);
        assert_eq!(Network::Tron.expected_attempts(3), 195112.0);
    }

    #[test]
    fn matches_prefix_after_each_network_fixed_marker() {
        for network in Network::ALL {
            let wallet = wallet_from_secret(&private_key_one(), network).unwrap();
            let variable = wallet
                .address
                .strip_prefix(network.fixed_prefix())
                .unwrap_or(&wallet.address);
            let prefix: String = variable.chars().take(2).collect();
            let suffix: String = variable
                .chars()
                .rev()
                .take(2)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let pattern = network.validate_pattern(&prefix, &suffix).unwrap();

            assert!(
                matches_pattern(&wallet.address, network, &pattern),
                "{} failed to match {prefix}...{suffix} in {}",
                network.short_label(),
                wallet.address
            );
        }
    }

    #[test]
    fn scalar_addition_matches_private_key_two() {
        let one = private_key_one();
        let combined = add_secp256k1_scalars(&one, &one).unwrap();
        assert_eq!(combined[31], 2);
        assert_eq!(combined[..31], [0_u8; 31]);
    }

    #[test]
    fn optimized_evm_pattern_check_matches_full_address() {
        let one = private_key_one();
        assert!(
            secret_matches_pattern(
                &one,
                Network::Ethereum,
                &VanityPattern {
                    prefix: "7e5f".into(),
                    suffix: "bdf".into(),
                }
            )
            .unwrap()
        );
        assert!(
            !secret_matches_pattern(
                &one,
                Network::Ethereum,
                &VanityPattern {
                    prefix: "888".into(),
                    suffix: String::new(),
                }
            )
            .unwrap()
        );
        assert_eq!(public_key_xy_hex(&one).unwrap().len(), 128);
    }
}
