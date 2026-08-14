靓址工坊 VanityForge v0.4.0
本地离线区块链靓号地址生成器

1. 双击“靓址工坊-VanityForge-v0.4.0-windows-x64.exe”。
2. 选择网络、生成方式，以及自定义前缀或指定尾号。
3. 选择“GPU”后，可在右侧下拉框指定具体 OpenCL GPU。
4. 建议先点击“测算本机速度”，再开始长位数任务。

支持网络：TRON、Ethereum、BSC、Polygon、Arbitrum、Optimism、Base、
Avalanche C-Chain、Bitcoin、Litecoin、Dogecoin、Solana。

独立私钥模式支持上述全部网络的 GPU 搜索。新助记词和已有助记词扫描
保持 CPU 计算，以维持 BIP39、BIP32、SLIP-0010 标准派生语义。

命中后会默认显示私钥或助记词，并自动保存明文 JSON 到程序所在目录的
generated-wallets 文件夹。该文件包含敏感资产凭据，请仅在离线、受控环境
使用并及时转移或加密。手动导出可设置口令进行加密。

GPU 文件位于 gpu 子目录，不要单独删除。没有可用 OpenCL GPU 时仍可使用 CPU。

正式入金前，请使用另一个可信钱包工具复核地址与私钥或助记词的对应关系。

