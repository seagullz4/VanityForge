# 靓址工坊 VanityForge

**本地离线区块链靓号地址生成器**，面向 Windows x64，以 Rust 编写桌面界面，并通过 OpenCL 为独立私钥和新 Web3 钱包模式提供指定 GPU 加速。

开发、扩展网络、构建 GPU helper 或制作发布包，请阅读 [DEVELOPMENT.md](DEVELOPMENT.md)。

## 支持网络

| 网络 | 地址格式 | GPU 地址算法 | 标准派生路径 |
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
- **新 Web3 钱包**：生成新的 12 词 BIP39 助记词并检查 Index 0，可选择 CPU 或指定 OpenCL GPU。
- **已有助记词扫描**：保留原助记词并扫描指定地址索引，保持 CPU 计算。

新 Web3 钱包的 GPU 模式采用混合流水线：CPU 多线程完成 BIP39、BIP32/SLIP-0010 标准私钥派生，所选 GPU 批量计算公钥、地址并匹配条件。helper 不接收助记词或 passphrase；命中后 Rust 会使用对应助记词重新派生私钥并完整复核地址。

独立私钥 GPU 速度与新 Web3 钱包速度不能直接比较。后者每个候选都必须执行 BIP39 的 PBKDF2 和标准路径派生，因此界面显示的是完整标准钱包吞吐，而不是单独的 GPU 地址内核吞吐。测速会同时显示“完整钱包速度”和“GPU 地址筛选速度”，便于确认所选 GPU 确实参与计算。候选队列只保存 128 位助记词熵与一次性派生私钥，命中后才恢复并显示 12 词助记词。

理论上可以继续开发 BIP39 词索引、PBKDF2-HMAC-SHA512 和 BIP32/SLIP-0010 的全 GPU 内核，但这仍需对每个候选执行标准规定的 2048 轮 PBKDF2 和路径派生，无法使用独立私钥模式的公钥连续偏移算法。因此全 GPU 化可以减少 CPU 瓶颈，但不能保证达到独立私钥模式的同等速度；任何此类实现也必须保留 Rust 端重新派生和地址复核。

## GPU 设备

- 自动检测 NVIDIA、AMD、Intel 等提供 OpenCL 运行时的设备，不依赖 RTX 4060 或任何固定型号。
- 默认根据独立/共享内存、计算单元、核心频率和显存容量选择首选设备，仍可在 UI 中手动切换。
- UI 可按设备编号选择具体 GPU，并显示厂商、显存类型、计算单元、核心频率和 OpenCL 版本。
- 测速缓存按网络、模式、具体 GPU 和 CPU 线程配置隔离。
- 自动策略在独立私钥和新 Web3 钱包模式优先使用所选 GPU；没有可用设备时回落 CPU。已有助记词索引扫描保持 CPU。

## 安全边界

- secp256k1 网络由 Rust 生成随机种子私钥，只把种子公钥交给 helper。GPU 返回标量偏移，Rust 按曲线阶合成私钥并完整复算网络地址。
- Solana 标准私钥是 Ed25519 seed，无法通过公钥偏移还原同一标准 seed。Rust 通过 stdin 将一次性随机批次 seed 交给本地 helper，helper 返回候选索引和公钥；Rust 重建候选 seed，并使用 `ed25519-dalek` 复核公钥和 Base58 地址。
- 新 Web3 钱包混合模式在 CPU 上生成助记词并完成标准路径私钥派生，只把一次性私钥批次交给所选 GPU。GPU 返回批次索引后，Rust 使用原助记词重新派生并复核私钥和地址，任何不一致都会拒绝保存。
- GPU 命中未通过 Rust CPU 复核时会被拒绝，不会进入显示、自动保存或导出流程。
- 程序不联网、不查询余额、不广播交易。

## 保存与显示

- 命中后默认直接显示地址、私钥和助记词，不做遮挡。
- 每次命中自动保存明文 JSON 到程序目录下的 `generated-wallets`。
- 启动时自动载入已保存结果；切换网络、模式或开始新任务不会删除旧记录。
- 宽屏左侧栏按条目纵向排列全部生成记录；窄屏在结果面板使用下拉选择。
- 结果面板可二次确认删除记录，对应 JSON 只有在用户手动确认后才会移除。
- 手动导出仍可设置口令，使用 Argon2id + XChaCha20-Poly1305 加密。
- 自动保存文件是明文，包含私钥或助记词。建议仅在离线、受控磁盘环境使用，并及时转移或加密。

## ETA

点击“测算本机速度”后，程序使用当前网络、模式、具体 GPU 或 CPU 线程配置实测：

- 新 Web3 钱包 GPU 模式同时报告完整钱包吞吐和 GPU 地址筛选吞吐；ETA 使用前者。

- 理论平均尝试次数：`字符集大小 ^ 条件字符总数`
- 累计命中概率：`1 - exp(-已尝试次数 / 理论平均尝试次数)`
- 50% 时间：`平均尝试次数 × ln(2) / 实测速率`
- 90% 时间：`平均尝试次数 × ln(10) / 实测速率`

搜索是随机概率任务，不存在确定倒计时。

## 界面与窗口

- 右上角可选择浅色、深色或跟随 Windows 系统主题。
- 窗口默认按当前屏幕最大化，初始尺寸为 1280×880，仍可自由缩放。
- 宽屏使用固定侧栏；中窄屏自动切换为顶部导航，Web3 的计算策略、GPU 和 CPU 派生线程会按三列、两列加单行或单列自动重排。
- 应用图标嵌入可执行文件的运行时窗口资源，不需要额外携带图片文件。
- 按钮、下拉框和输入控件使用统一圆角、边框与悬停状态。

## 构建

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
.\gpu-helper\build.ps1
```

GPU helper 需要 Visual Studio 2022 C++ Build Tools。项目包含 OpenCL 头文件、内核和构建脚本，不要求安装 CUDA Toolkit。

## 一键上传 GitHub

项目根目录提供 `upload_github.py`。它会临时克隆远程 `main`，只复制源码、文档、图标和 GPU 必需数据，排除 `target`、`dist`、`.codegraph`、`generated-wallets`、`gpu-helper/bin`、缓存、归档和本地编译产物；推送前还会审计 Git 暂存清单，并且不会使用强制推送。

```powershell
# 显示变更并确认后上传
python .\upload_github.py

# 全自动提交和推送
python .\upload_github.py --yes

# 尚未配置全局 Git 身份时
python .\upload_github.py --yes --git-name "seagullz4" --git-email "你的提交邮箱"

# 只检查将要上传的内容，不修改 GitHub
python .\upload_github.py --dry-run
```

GitHub 登录由 Git Credential Manager 处理，脚本不会读取或保存 Token。

## 硬件测试

```powershell
cargo test --locked gpu::tests::opencl_ -- --ignored --nocapture
```

硬件测试覆盖 EVM、TRON、Bitcoin、Litecoin、Dogecoin、Solana 的前缀/尾号命中、私钥或 seed 重建、CPU 地址复核和分网络测速。
