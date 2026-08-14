# 靓址工坊 VanityForge

**本地离线区块链靓号地址生成器**，面向 Windows x64，以 Rust 编写桌面界面，并通过 OpenCL 为独立私钥模式提供指定 GPU 加速。

## 支持网络

| 网络 | 地址格式 | GPU 独立私钥 | 标准派生路径 |
| --- | --- | --- | --- |
| TRON | Base58Check，`T` 开头 | secp256k1 + Keccak + SHA-256 + Base58Check | `m/44'/195'/0'/0/i` |
| Ethereum / BSC / Polygon / Arbitrum / Optimism / Base / Avalanche C-Chain | `0x` 十六进制 EVM 地址 | secp256k1 + Keccak | `m/44'/60'/0'/0/i` |
| Bitcoin | Native SegWit P2WPKH，`bc1q` 开头 | secp256k1 + HASH160 + Bech32 | `m/84'/0'/0'/0/i` |
| Litecoin | Legacy P2PKH，`L` 开头 | secp256k1 + HASH160 + Base58Check | `m/44'/2'/0'/0/i` |
| Dogecoin | Legacy P2PKH，`D` 开头 | secp256k1 + HASH160 + Base58Check | `m/44'/3'/0'/0/i` |
| Solana | Ed25519 公钥 Base58 | SHA-512 + Ed25519 + Base58 | `m/44'/501'/i'/0'` |

## 地址条件

- 可只指定前缀、只指定尾号，或同时指定两项。
- EVM 前缀位于固定 `0x` 之后；TRON 位于 `T` 之后；Bitcoin 位于 `bc1q` 之后；Litecoin 和 Dogecoin 位于固定首字符之后；Solana 从地址首位开始。
- 前缀和尾号分别最多 12 位，合计最多 24 位。
- ETA 按 `字符集大小 ^ 条件字符总数` 估算。Base58 地址首部受版本范围影响，前缀 ETA 是近似值，应以本机实测为准。

## 生成模式

- **独立私钥**：全部支持网络均可选择 CPU 或指定 OpenCL GPU。
- **新 Web3 钱包**：生成新的 12 词 BIP39 助记词并检查 Index 0，保持 CPU 计算。
- **已有助记词扫描**：保留原助记词并扫描指定地址索引，保持 CPU 计算。

助记词模式不使用 GPU，因为 BIP39、BIP32/SLIP-0010 派生必须保持完整标准语义，且其工作量不等同于独立私钥搜索。

## GPU 设备

- 自动检测 NVIDIA、AMD、Intel 等提供 OpenCL 运行时的设备。
- UI 可按设备编号选择具体 GPU，并显示厂商、显存、计算单元和 OpenCL 版本。
- 测速缓存按网络、模式、具体 GPU 和 CPU 线程配置隔离。
- 自动策略在独立私钥模式优先使用所选 GPU；没有可用设备或处于助记词模式时回落 CPU。

## 安全边界

- secp256k1 网络由 Rust 生成随机种子私钥，只把种子公钥交给 helper。GPU 返回标量偏移，Rust 按曲线阶合成私钥并完整复算网络地址。
- Solana 标准私钥是 Ed25519 seed，无法通过公钥偏移还原同一标准 seed。Rust 通过 stdin 将一次性随机批次 seed 交给本地 helper，helper 返回候选索引和公钥；Rust 重建候选 seed，并使用 `ed25519-dalek` 复核公钥和 Base58 地址。
- GPU 命中未通过 Rust CPU 复核时会被拒绝，不会进入显示、自动保存或导出流程。
- 程序不联网、不查询余额、不广播交易。

## 保存与显示

- 命中后默认直接显示地址、私钥和助记词，不做遮挡。
- 每次命中自动保存明文 JSON 到程序目录下的 `generated-wallets`。
- 手动导出仍可设置口令，使用 Argon2id + XChaCha20-Poly1305 加密。
- 自动保存文件是明文，包含私钥或助记词。建议仅在离线、受控磁盘环境使用，并及时转移或加密。

## ETA

点击“测算本机速度”后，程序使用当前网络、模式、具体 GPU 或 CPU 线程配置实测：

- 理论平均尝试次数：`字符集大小 ^ 条件字符总数`
- 累计命中概率：`1 - exp(-已尝试次数 / 理论平均尝试次数)`
- 50% 时间：`平均尝试次数 × ln(2) / 实测速率`
- 90% 时间：`平均尝试次数 × ln(10) / 实测速率`

搜索是随机概率任务，不存在确定倒计时。

## 构建

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
.\gpu-helper\build.ps1
```

GPU helper 需要 Visual Studio 2022 C++ Build Tools。项目包含 OpenCL 头文件、内核和构建脚本，不要求安装 CUDA Toolkit。

## 硬件测试

```powershell
cargo test --locked gpu::tests::opencl_ -- --ignored --nocapture
```

硬件测试覆盖 EVM、TRON、Bitcoin、Litecoin、Dogecoin、Solana 的前缀/尾号命中、私钥或 seed 重建、CPU 地址复核和分网络测速。
