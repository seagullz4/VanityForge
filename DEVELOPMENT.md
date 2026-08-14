# 靓址工坊 VanityForge 开发者指南

本文面向维护者、贡献者和 AI 编程助手，目标是在尽量少的上下文下，快速完成本地运行、CPU/GPU 构建、功能扩展、测试和 Windows 发布。

适用版本：`v0.4.1`

## 1. 五分钟开始开发

### 1.1 开发环境

推荐环境：

- Windows 10/11 x64。
- 支持 Rust 2024 edition 的 stable Rust 工具链，建议 Rust 1.85 或更高版本。
- Cargo、Rustfmt 和 Clippy。
- PowerShell 5.1 或 PowerShell 7。
- Visual Studio 2022 C++ Build Tools，包含 MSVC x64 编译器和 Windows SDK。
- 如需 GPU：显卡厂商提供的 OpenCL 驱动。NVIDIA、AMD、Intel 均可，项目不要求安装 CUDA Toolkit。

确认基础工具：

```powershell
rustc --version
cargo --version
cargo fmt --version
cargo clippy --version
```

### 1.2 首次构建

在仓库根目录执行：

```powershell
.\gpu-helper\build.ps1
cargo test --locked
cargo run --release --locked
```

GPU helper 构建结果位于：

```text
gpu-helper\bin\vanity-gpu-helper.exe
```

Rust 主程序构建结果位于：

```text
target\release\vanityforge.exe
```

从仓库根目录运行时，程序会自动发现 `gpu-helper\bin\vanity-gpu-helper.exe`。只开发 CPU 功能时，可以暂时不构建 helper；UI 会报告未发现 GPU，并自动回落到 CPU。

### 1.3 提交前检查

```powershell
cargo fmt --all -- --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

有可用 OpenCL GPU 时，再执行硬件回归测试：

```powershell
cargo test --locked gpu::tests::opencl_ -- --ignored --nocapture
```

## 2. 项目架构

```mermaid
flowchart LR
    UI["egui UI\nsrc/main.rs"] --> CFG["SearchConfig"]
    CFG --> SEARCH["任务调度\nsrc/search.rs"]
    SEARCH --> CPU["CPU 搜索与派生\nsrc/crypto.rs"]
    SEARCH --> GPU["GPU 桥接\nsrc/gpu.rs"]
    GPU --> PROTO["进程与文本协议\nsrc/gpu/protocol.rs"]
    PROTO --> HELPER["C++ OpenCL helper\ngpu-helper/src"]
    HELPER --> KERNEL["OpenCL kernels\ngpu-helper/kernels"]
    CPU --> VERIFY["Rust 地址复算与复核"]
    GPU --> VERIFY
    VERIFY --> EVENT["SearchEvent"]
    EVENT --> UI
    UI --> AUTO["明文自动保存\nsrc/autosave.rs"]
    UI --> EXPORT["明文或加密导出\nsrc/export.rs"]
```

核心原则：

1. UI 线程只负责状态和渲染，搜索、测速、GPU 探测都在工作线程中执行。
2. Rust 是私钥、助记词、派生路径和最终地址正确性的信任边界。
3. GPU helper 只负责高吞吐计算，不得直接决定可导出的最终钱包结果。
4. 所有 GPU 命中必须经过 Rust 独立复核，复核失败必须拒绝显示、保存和导出。

## 3. 仓库结构

```text
.
|-- Cargo.toml                 Rust 依赖、版本和 Release 优化参数
|-- Cargo.lock                 锁定依赖，构建和测试使用 --locked
|-- README.md                  用户说明与功能概览
|-- DEVELOPMENT.md             本开发者指南
|-- src/
|   |-- main.rs                eframe/egui 入口、UI 状态、事件轮询
|   |-- search.rs              搜索模式、任务调度、CPU/混合 GPU 流水线
|   |-- crypto.rs              网络模型、派生路径、地址与私钥编码
|   |-- gpu.rs                 Rust 到 GPU helper 的业务桥接与结果复核
|   |-- gpu/protocol.rs        helper 路径、进程启动、文本协议解析
|   |-- autosave.rs            命中后的明文 JSON 自动保存
|   `-- export.rs              明文 JSON 和口令加密 JSON
|-- gpu-helper/
|   |-- build.ps1              MSVC x64 构建脚本
|   |-- src/                   C++ 调度器、OpenCL 设备和协议实现
|   |-- kernels/               secp256k1、哈希、编码、Ed25519 内核
|   |-- third_party/           OpenCL Headers
|   `-- bin/                   helper 和运行时 GPU 文件
|-- packaging/
|   |-- package.ps1            Windows 发布与源码打包
|   `-- README-使用说明.txt    发布包用户说明
`-- dist/                      发布产物，不作为源码编辑入口
```

`.codegraph/` 存在时，开发者或 AI 应优先使用 CodeGraph 理解符号和调用关系，再进行文本搜索。示例：

```powershell
codegraph explore "SearchConfig 如何从 UI 进入 CPU 或 GPU 搜索，并在哪里进行最终复核？"
```

## 4. Rust 模块职责

### 4.1 `src/main.rs`

负责：

- 创建 `eframe` 原生窗口和全局视觉样式。
- 管理浅色、深色和跟随系统三种主题，以及宽屏/窄屏响应式布局。
- 保存 `VanityApp` UI 状态。
- 选择生成模式、网络、CPU/GPU、具体 GPU 和 CPU 派生线程数。
- 将表单转换为 `SearchConfig`。
- 启动搜索、测速和取消操作。
- 轮询 `SearchEvent`、`BenchmarkEvent` 和 GPU 探测结果。
- 命中后调用自动保存和手动导出。

重要约束：

- 不要在 `eframe::App::update` 或绘制函数中执行阻塞计算。
- 新增会影响测速结果的配置项时，必须同步扩展 `BenchmarkKey`。
- 任务开始后使用 `task_backend` 固定本次后端，避免运行中切换 UI 配置导致状态文案和实际任务不一致。
- GPU 下拉框保存的是 `gpu_devices` 中的位置；传给 helper 的是 `GpuDevice.index`。
- GPU 探测后通过独立/共享内存、计算单元、核心频率和显存容量选择首选位置，不得按具体显卡型号写死。
- 宽屏侧栏纵向显示自动保存记录；低于布局断点时改用顶部导航和结果下拉框。Web3 三项计算控件必须按可用内容宽度降为两列加单行或单列。

### 4.2 `src/search.rs`

核心类型：

- `SearchMode`：`PrivateKey`、`NewMnemonic`、`ExistingMnemonic`。
- `ComputeBackend`：`Cpu` 或 `Gpu`。
- `SearchConfig`：一次任务的完整不可变输入。
- `SearchResult`：显示、自动保存和导出的统一结果。
- `SearchEvent`：进度、命中、停止和错误。
- `BenchmarkEvent`：测速结果、停止和错误。
- `SearchHandle`：通过原子标记取消任务。

`spawn_search` 是统一调度入口。修改搜索模式时，应保持以下属性：

- 工作线程定期检查停止标记。
- 长任务通过 channel 发送进度，不能直接修改 UI 状态。
- 命中只发送一次，随后停止其他工作线程。
- 临时私钥、seed、助记词和 passphrase 应尽早清零或使用 `Zeroizing`。

### 4.3 `src/crypto.rs`

这是网络正确性的核心模块，负责：

- `Network`、`NetworkFamily` 和 `VanityPattern`。
- 地址前缀、字符集、条件规范化和复杂度估算。
- BIP39 助记词解析和随机生成。
- BIP32、BIP44、BIP84、SLIP-0010 路径派生。
- secp256k1、Ed25519 公钥与地址生成。
- TRON、EVM、Bitcoin、Litecoin、Dogecoin、Solana 私钥格式。
- CPU 侧条件匹配和已知向量测试。

任何网络算法变更都必须先在这里建立可信 CPU 实现，再考虑 GPU 加速。

### 4.4 `src/gpu.rs`

负责：

- 把网络映射为 helper 网络名。
- 启动指定设备上的独立私钥搜索与测速。
- 管理 `MnemonicBatchSession` 持久化批处理进程。
- 重建 secp256k1 私钥或 Solana seed。
- 对 helper 返回值进行边界检查。
- 使用 `crypto.rs` 重新计算地址并验证前后缀。

`supports_network` 当前对全部 `Network` 返回 `true`。新增尚未实现 GPU 的网络时，必须先收紧此函数，不能只让 UI 显示 GPU 选项。

### 4.5 `src/gpu/protocol.rs`

负责：

- 查找 `vanity-gpu-helper.exe`。
- 以隐藏控制台窗口方式启动 helper。
- 检测 OpenCL 设备。
- 解析 helper 的机器可读输出。
- 终止子进程。

协议有改动时，Rust 解析器、C++ 输出和 `parses_helper_protocol` 测试必须一起更新。

### 4.6 `src/autosave.rs` 与 `src/export.rs`

- 自动保存目录优先为主程序同级的 `generated-wallets`。
- 自动保存使用 `create_new`，避免覆盖已有文件。
- 启动时读取 `vanityforge/v4` 自动保存记录；UI 删除前必须二次确认，删除函数必须拒绝目录外路径。
- 明文格式标识为 `vanityforge/v4`。
- 口令导出格式为 `vanityforge/encrypted-v1`。
- 加密使用 Argon2id 派生 32 字节密钥，使用 XChaCha20-Poly1305 加密。

当前产品要求命中后默认显示私钥或助记词，并自动保存明文结果。修改这部分行为前，必须同步更新 UI、README、发布说明和安全提示。

## 5. 三种生成模式

| 模式 | CPU | 指定 GPU | 输出材料 | 语义 |
| --- | --- | --- | --- | --- |
| 独立私钥 | 支持 | 支持 | 当前网络私钥或 seed | 只生成当前网络地址 |
| 新 Web3 钱包 | 支持 | 支持，混合流水线 | 12 词助记词及 Index 0 私钥 | 标准路径的新钱包 |
| 已有助记词扫描 | 支持 | 不支持 | 原助记词及命中索引私钥 | 顺序扫描索引范围 |

### 5.1 独立私钥 CPU

每个 CPU 工作线程生成随机 32 字节候选，调用 `wallet_from_secret` 计算地址并匹配条件。secp256k1 网络会拒绝超出曲线阶的私钥；Solana 将 32 字节视为 Ed25519 seed。

### 5.2 独立私钥 GPU

secp256k1 网络：

1. Rust 生成随机有效私钥种子。
2. Rust 将种子公钥交给 helper。
3. GPU 在曲线上批量递增并筛选地址。
4. helper 返回标量偏移和地址信息。
5. Rust 合成最终私钥，重新计算地址并复核条件。

Solana：

1. Rust 生成一次性随机 batch seed。
2. helper 在指定 GPU 上生成并筛选确定性 Ed25519 seed 批次。
3. helper 返回候选索引和公钥。
4. Rust 重建 seed，使用 `ed25519-dalek` 复核公钥和地址。

### 5.3 新 Web3 钱包 GPU

这是 CPU 与 GPU 混合模式：

1. 多个 CPU 线程生成 128 位熵、构造标准 12 词 BIP39 助记词并派生候选私钥。
2. CPU 使用目标网络标准路径派生 Index 0 私钥。
3. 每 2048 个候选组成一次批次；队列只保留熵和一次性私钥，命中后才生成助记词字符串。
4. 只把一次性派生私钥发送给本地 helper。
5. 指定 GPU 计算公钥、地址并匹配条件。
6. helper 只返回批次内候选索引。
7. Rust 使用该候选助记词重新派生私钥并完整复核地址。

助记词和 passphrase 不发送给 helper。增加批次大小前，应实测 CPU 派生吞吐、GPU 占用、进程管道成本、延迟和显存占用，不能只按 GPU 理论吞吐调整。

全 GPU 化需要为 BIP39 词索引、PBKDF2-HMAC-SHA512、BIP32/SLIP-0010 和目标曲线分别实现并验证内核。它可以减少 CPU 派生瓶颈，但每个候选仍必须执行标准规定的 2048 轮 PBKDF2，不能复用独立私钥模式的连续公钥偏移，因此不能把“与独立私钥模式等速”作为正确性承诺。即使实现全 GPU 流水线，最终命中仍必须在 Rust 信任边界重新派生和复核。

### 5.4 已有助记词扫描

该模式按 `start_index..=max_index` 顺序派生，保持 CPU 计算是为了保留明确的索引顺序和停止边界。若将来增加 GPU，必须先定义可重复、无遗漏、可报告精确命中索引的协议。

## 6. 支持网络

| Rust 网络 | 家族 | helper 网络名 | 地址格式 | 标准路径 |
| --- | --- | --- | --- | --- |
| TRON | Tron | `tron` | Base58Check，固定 `T` | `m/44'/195'/0'/0/i` |
| Ethereum | EVM | `evm` | `0x` + 20 字节十六进制 | `m/44'/60'/0'/0/i` |
| BNB Smart Chain | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Polygon | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Arbitrum One | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Optimism | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Base | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Avalanche C-Chain | EVM | `evm` | 同 EVM | `m/44'/60'/0'/0/i` |
| Bitcoin | BitcoinSegwit | `bitcoin` | Native SegWit P2WPKH，固定 `bc1q` | `m/84'/0'/0'/0/i` |
| Litecoin | Base58P2pkh | `litecoin` | P2PKH，固定 `L` | `m/44'/2'/0'/0/i` |
| Dogecoin | Base58P2pkh | `dogecoin` | P2PKH，固定 `D` | `m/44'/3'/0'/0/i` |
| Solana | Solana | `solana` | Ed25519 公钥 Base58 | `m/44'/501'/i'/0'` |

EVM 网络共享同一地址算法和默认派生路径。相同私钥或助记词 Index 0 在这些 EVM 网络上会得到相同地址，这是预期行为。

## 7. 地址条件与 ETA

`Network::validate_pattern` 是 UI、CPU 和 GPU 共用的规范来源：

- 前缀和尾号至少填写一项。
- 前缀和尾号分别最多 12 位，合计最多 24 位。
- EVM 仅允许十六进制字符，比较时转为小写。
- Bitcoin 使用 Bech32 字符集并转为小写。
- TRON、Litecoin、Dogecoin、Solana 使用 Base58 字符集。
- 用户输入固定标识时会被规范化，例如 EVM 的 `0x`、TRON 的 `T`、Bitcoin 的 `bc1q`。

理论平均尝试次数：

```text
alphabet_size ^ (prefix_length + suffix_length)
```

累计命中概率：

```text
1 - exp(-attempts / expected_attempts)
```

50% 和 90% 时间使用当前配置的实测速率计算。搜索是随机过程，ETA 不是确定倒计时；Base58 固定版本字节还会使前缀估算存在近似误差。

## 8. GPU helper

### 8.1 为什么使用 sidecar

C++ helper 将 OpenCL、内核构建和设备差异与 Rust UI 隔离。Rust 主程序不直接链接显卡厂商 SDK，也不要求 CUDA Toolkit。运行时只依赖系统 OpenCL 驱动和打包在程序旁的内核文件。

### 8.2 helper 查找顺序

Rust 按以下顺序查找：

1. 主程序同级 `vanity-gpu-helper.exe`。
2. 主程序同级 `gpu\vanity-gpu-helper.exe`。
3. 当前工作目录 `gpu-helper\bin\vanity-gpu-helper.exe`。

发布包采用第 2 种结构，源码开发通常采用第 3 种结构。

### 8.3 设备探测

可手动检查 helper：

```powershell
.\gpu-helper\bin\vanity-gpu-helper.exe --list-devices
```

输出格式：

```text
VANITY_DEVICE|index|name|vendor|memory_bytes|compute_units|opencl_version|host_unified_memory|max_clock_mhz
```

UI 中选择设备后，必须把 `GpuDevice.index` 作为 `--device` 参数传给搜索、测速和助记词批处理三条路径。

### 8.4 机器协议

Rust 当前识别以下 stdout 记录：

```text
VANITY_DEVICE|...
VANITY_SPEED rate=<float> attempts=<u64>
VANITY_RESULT offset=<hex> address=<text>
VANITY_ED25519_RESULT index=<u64> public=<hex>
VANITY_BENCHMARK attempts=<u64> elapsed=<float> rate=<float>
VANITY_BATCH_RESULT attempts=<u64> index=<integer-or--1>
```

新 Web3 钱包批处理 stdin 帧：

```text
VANITY_BATCH <count>
<32-byte-secret-hex-1>
<32-byte-secret-hex-2>
...
```

规则：

- 单批必须为 1 到 16384 个候选，Rust 当前固定使用 2048。
- `index=-1` 表示该批次未命中。
- 返回的 attempts 必须等于提交数量。
- 返回索引必须小于批次长度。
- 协议字段是内部稳定接口，修改时必须保持 Rust 与 C++ 原子升级。

### 8.5 OpenCL 文件

运行所需文件：

```text
vanity-gpu-helper.exe
keccak.cl
hashes.cl
encoding.cl
profanity.cl
ed25519_math.cl
ed25519_search.cl
ed25519_precomp.bin
```

`cache-opencl.*`、`.obj`、`.lib` 和 `.exp` 是可重新生成的构建或设备缓存，不应进入发布包或源码包。`ed25519_precomp.bin` 是运行必需的预计算数据，不能当作缓存删除。

## 9. 构建 GPU helper

```powershell
.\gpu-helper\build.ps1
```

Ubuntu 22.04+：

```bash
sudo apt install build-essential ocl-icd-opencl-dev
./gpu-helper/build.sh
```

Linux helper 名称为 `vanity-gpu-helper`，Windows helper 名称为
`vanity-gpu-helper.exe`。`src/gpu/protocol.rs` 根据编译目标选择文件名，不能在
跨平台修改中重新写死 `.exe`。

脚本会：

1. 加载 Visual Studio 2022 Build Tools 的 `vcvars64.bat`。
2. 由 `OpenCL.def` 生成导入库。
3. 使用 C++20 和 `/O2` 编译 x64 helper。
4. 把所有运行时内核与预计算文件复制到 `gpu-helper\bin`。

当前脚本固定查找：

```text
C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat
```

使用 Visual Studio Community/Professional/Enterprise 时，可扩展脚本的探测逻辑，但不要提交仅适用于个人机器的绝对路径。

## 10. 新增网络

按以下顺序开发，避免出现“UI 可选但算法不正确”的半成品：

1. 在 `Network` 和 `Network::ALL` 增加枚举项。
2. 实现 `label`、`short_label`、`category`、`family`。
3. 确定标准派生路径、coin type、地址格式和固定前缀。
4. 扩展条件字符集验证和复杂度估算。
5. 在 `wallet_from_secret` 中实现 CPU 地址和私钥格式。
6. 在助记词派生逻辑中实现标准路径。
7. 增加已知私钥、已知助记词和前后缀匹配测试。
8. 决定是否支持 GPU；未完成时让 `supports_network` 返回 `false`。
9. GPU 支持需要同时更新 `gpu_network_name`、C++ CLI 分派、`Mode`、kernel 和 CPU 复核。
10. 更新 README、开发者指南、发布说明和硬件测试矩阵。

新增 EVM 兼容链通常可以复用 `NetworkFamily::Evm` 和 helper 的 `evm` 算法，但仍需确认该链的钱包生态是否确实使用 `m/44'/60'/0'/0/i`。

## 11. 新增或修改 GPU 算法

最低要求：

1. 先存在经过测试的 Rust CPU 实现。
2. 明确定义 Rust 传给 helper 的最少敏感数据。
3. helper 输出可验证的偏移、索引或公钥信息，而不是不可审计的钱包文件。
4. Rust 重建私钥或 seed，并复算完整地址。
5. 验证前缀、尾号、网络编码和 helper 报告内容。
6. 对设备索引、批次数量和候选索引做边界检查。
7. 临时主机缓冲和 GPU 缓冲使用后清零。
8. 分别测试 NVIDIA、AMD 或 Intel 中实际可用的设备。

不要通过只增加下拉框选项或状态文案来宣称 GPU 支持。一次有效的 GPU 支持必须能在硬件测试中证明：所选设备收到任务、返回命中、Rust 能恢复正确私钥或 seed，并且地址复核通过。

## 12. UI 开发约定

- UI 框架为 `eframe = 0.35.0`，后端使用 `glow`。
- 设计目标是桌面工具界面，保持信息密度、对齐和明确的运行状态。
- 网络和模式切换应重置不再适用的测速缓存或任务状态。
- 已自动保存结果不随配置切换或新任务清空，只能通过结果面板的确认删除操作移除。
- 主题使用 `ThemePreference::System`、`Light`、`Dark`，深浅两套 `Style` 必须同时配置。
- 长耗时工作必须用线程和 channel，UI 每帧只调用 `try_recv`。
- 取消操作使用 `Arc<AtomicBool>`，worker 应周期性检查。
- 动画只能表达真实状态，不得掩盖设备回落、错误或未测速状态。
- 敏感字段按当前产品要求默认显示；不要在日志或错误文本中额外复制助记词、passphrase 或私钥。

新增表单项时至少检查 720x560 最小窗口和最大化宽屏窗口。小于 920 像素时使用顶部导航；面板内部小于 760 像素时配置项改为两列或单列，避免文字、下拉框、滑块和按钮重叠。

## 13. 结果与文件格式

`SearchResult` 是结果的唯一业务模型，包含：

```text
network
requested_prefix
requested_suffix
address
private_key
private_key_format
secret_key_hex
public_key
mnemonic
derivation_path
index
attempts
elapsed_seconds
average_rate
compute_backend
```

明文自动保存示意：

```json
{
  "format": "vanityforge/v4",
  "created_at_unix": 0,
  "result": {
    "network": "Tron",
    "requested_prefix": "",
    "requested_suffix": "888",
    "address": "<address>",
    "private_key": "<secret>",
    "mnemonic": null
  }
}
```

自动保存文件名包含网络缩写、地址末尾片段、索引和毫秒时间戳。该文件是明文敏感数据，测试时不要把真实资产凭据提交到仓库。

## 14. 测试策略

### 14.1 常规测试

```powershell
cargo test --locked
```

当前测试覆盖：

- 地址字符集和概率输入。
- secp256k1 标量合成。
- EVM、TRON、Bitcoin 和 Solana 已知结果。
- BIP39 标准助记词派生。
- 固定网络标识之后的前缀匹配。
- CPU 搜索事件与结果。
- GPU 文本协议解析。
- 加密导出不包含明文私钥和地址。

### 14.2 OpenCL 硬件测试

```powershell
cargo test --locked gpu::tests::opencl_ -- --ignored --nocapture
```

硬件测试被标记为 ignored，因为 CI 或开发机不一定有 OpenCL GPU。涉及 `gpu.rs`、helper、kernel、设备选择或打包路径的改动，发布前必须在真实硬件上运行。

测试重点：

- 每个 secp256k1 网络能命中并由 CPU 复核。
- Solana seed 能重建并复核。
- 前缀与尾号均能匹配。
- 新 Web3 钱包在每种地址家族上使用指定 GPU。
- 每个检测到的设备都能建立 `MnemonicBatchSession`。
- 测速报告 attempts、elapsed 和端到端 rate；新 Web3 GPU 模式额外报告 `gpu_filter_rate`。

### 14.3 测试数据安全

- 使用固定测试私钥、公开测试助记词或临时随机材料。
- 不使用有余额的钱包。
- 不把 `generated-wallets` 测试结果加入源码包。
- 失败日志避免输出完整 passphrase 或真实助记词。

## 15. Windows 发布

发布前先构建最新 helper，并完成所有检查：

```powershell
.\gpu-helper\build.ps1
cargo fmt --all -- --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked gpu::tests::opencl_ -- --ignored --nocapture
cargo build --release --locked
.\packaging\package.ps1
```

也可以使用隔离目标目录，避免在仓库产生大型 `target`：

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP "vanityforge-release"
cargo build --release --locked
.\packaging\package.ps1
cargo clean --target-dir $env:CARGO_TARGET_DIR
```

`package.ps1` 不会自动编译 Rust 或 GPU helper，它只打包现有 Release EXE 和 `gpu-helper\bin` 文件。因此必须先完成两部分构建。源码包白名单包含 `assets`，应用图标必须随源码发布并通过 `include_bytes!` 嵌入程序。

发布产物：

```text
dist\靓址工坊-VanityForge-vX.Y.Z-windows-x64.exe
dist\靓址工坊-VanityForge-vX.Y.Z-windows-x64-portable.zip
dist\靓址工坊-VanityForge-vX.Y.Z-source.zip
dist\gpu\...
dist\SHA256SUMS.txt
```

### 15.1 升级版本

至少同步检查：

- `Cargo.toml` 中的 package version。
- `Cargo.lock` 中本项目版本。
- `packaging/package.ps1` 的 `$version`。
- `packaging/README-使用说明.txt` 的显示版本。
- 本文顶部的适用版本。
- 导出格式版本仅在 JSON 兼容性确实变化时升级，不要跟随应用版本机械修改。

### 15.2 发布检查

- 单文件 EXE 可以启动 CPU 模式。
- `dist\gpu` 中 helper、所有内核和预计算文件齐全。
- 便携包能探测 GPU，并能选择不同设备。
- 新 Web3 钱包显示 GPU 设备和 CPU 派生线程。
- 源码包不包含 `dist`、`target`、`gpu-helper\bin`、OpenCL 缓存和对象文件。
- `SHA256SUMS.txt` 与实际文件一致。

## 16. 常见故障

### Cargo 未找到

确认 `%USERPROFILE%\.cargo\bin` 在 `PATH`。临时调用可使用：

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --locked
```

### Visual Studio Build Tools 未找到

确认安装了 VS 2022 C++ Build Tools，或调整 `gpu-helper\build.ps1` 的 `vcvars64.bat` 探测逻辑。

### UI 显示未找到 GPU helper

检查 helper 是否位于三种受支持路径之一，并确认启动程序时的工作目录。源码开发最简单的布局是：

```text
gpu-helper\bin\vanity-gpu-helper.exe
```

### 未发现 OpenCL GPU

运行：

```powershell
.\gpu-helper\bin\vanity-gpu-helper.exe --list-devices
```

若无 `VANITY_DEVICE` 输出，通常是显卡驱动未提供 OpenCL 运行时，而不是 Rust UI 问题。

### 首次 GPU 测速很慢

首次运行会编译 OpenCL kernel 并建立设备缓存。后续运行通常更快。修改 kernel 或缓存版本后应重新测试冷启动。

### OpenCL kernel 编译失败

helper 会输出构建日志。优先检查：

- kernel 使用了目标设备不支持的 OpenCL 特性。
- host 侧参数顺序、类型或大小与 kernel 不一致。
- 发布包缺少 `.cl` 或 `ed25519_precomp.bin`。
- 旧 `cache-opencl.*` 与新 kernel 不兼容。

### 选择 GPU 后仍回落 CPU

检查：

- 当前模式是否支持 GPU。
- `supports_network` 是否返回 true。
- `gpu_devices` 是否非空。
- `selected_gpu_index()` 是否返回实际设备编号。
- 启动任务时 `SearchConfig.backend` 和 `gpu_device` 是否正确。
- 状态文案是否来自已冻结的 `task_backend`。

## 17. AI 编程助手工作约定

AI 修改本仓库时，建议严格按以下顺序：

1. 若存在 `.codegraph/`，先用 `codegraph explore` 定位符号、调用者和测试。
2. 阅读本指南、README 和相关模块，不根据 UI 文案猜测算法实现。
3. 检查工作区已有修改，不覆盖与当前任务无关的内容。
4. 优先沿用现有 `Network`、`SearchConfig`、事件 channel 和 helper 协议结构。
5. 涉及 GPU 时同时检查 Rust、C++、OpenCL kernel、测试和打包文件。
6. 不删除 `ed25519_precomp.bin`、OpenCL Headers、许可证或运行时 kernel。
7. 不允许通过伪造速率、伪 GPU 状态或只增加 UI 选项完成算法需求。
8. 不削弱 Rust 最终复核、索引边界检查、私钥有效性检查和内存清零。
9. 修改后运行格式、常规测试和 Clippy；GPU 改动再运行 ignored 硬件测试。
10. 发布改动必须实际构建、打包、校验 ZIP 内容和 SHA256，并启动最终 EXE 验收。

适合交给 AI 的任务描述应包含：目标网络、生成模式、CPU/GPU 范围、地址格式、派生路径、输出材料、兼容性要求和验收测试。

## 18. 已知局限

- 当前产品和打包流程以 Windows x64 为目标。
- GPU 依赖厂商 OpenCL 驱动，设备可见不代表所有 kernel 都一定兼容。
- 指定位数每增加一位，期望工作量按字符集大小指数增长。
- 新 Web3 钱包 GPU 模式仍受 CPU BIP39 与路径派生吞吐限制。
- 已有助记词扫描当前仅支持 CPU。
- Base58 地址前缀概率会受版本字节和编码长度影响，ETA 是近似值。
- EVM 兼容链共享地址，程序不验证链上余额或网络状态。
- 命中后默认保存明文敏感文件，这是明确的产品行为，也是部署时的主要安全风险。
- 程序不联网、不查询余额、不广播交易，也不验证目标地址是否已有历史活动。

## 19. 完成定义

一次功能修改只有在以下条件满足时才算完成：

- 行为在 CPU 信任实现中正确。
- UI 配置与实际后端一致。
- GPU 功能确实使用所选设备，且 Rust 最终复核通过。
- 敏感材料没有进入不必要的进程、日志或长期缓冲。
- 常规测试、Clippy 和相关硬件测试通过。
- README、开发者指南和发布说明与实现一致。
- 源码包和便携包包含所需文件，不包含中间构建残留。
