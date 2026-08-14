# VanityForge GPU Helper

`vanity-gpu-helper.exe` 是靓址工坊的本地 OpenCL sidecar，不单独生成或保存钱包文件。

## 算法路径

- EVM：secp256k1 点递增 + Keccak + 十六进制前缀/尾号匹配。
- TRON：secp256k1 + Keccak + 双 SHA-256 + Base58Check。
- Bitcoin：secp256k1 + SHA-256 + RIPEMD-160 + Bech32。
- Litecoin / Dogecoin：secp256k1 + SHA-256 + RIPEMD-160 + Base58Check。
- Solana：确定性 seed 批次 + SHA-512 + Ed25519 + Base58。
- 新 Web3 钱包：Rust 在 CPU 上完成标准 BIP39 与路径派生，helper 在指定 GPU
  上批量执行 secp256k1/Ed25519 公钥和地址筛选。

secp256k1 主体和预计算代码源自 MIT 许可的 `profanity2`，许可文件见 `LICENSE-profanity2.txt`。TRON、UTXO、Solana 地址编码和 Ed25519 路径为本项目扩展。

## 安全协议

- secp256k1 网络只接收 Rust 生成的种子公钥，返回标量偏移和地址指纹。
- Solana 从 stdin 接收一次性随机批次 seed，返回候选索引和公钥。
- 助记词混合模式只接收一次性派生私钥批次，不接收助记词或 passphrase，
  返回批次内候选索引。
- Rust 主程序负责最终私钥或 seed 重建，并使用独立密码学实现复核完整地址。

## 构建

```powershell
.\build.ps1
```

需要 Visual Studio 2022 C++ Build Tools。OpenCL Headers 已包含在 `third_party/OpenCL-Headers`。
