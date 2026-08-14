靓址工坊 VanityForge v0.4.1 - Ubuntu x86_64

支持系统：Ubuntu 22.04 LTS 或更新的 x86_64 桌面系统。

安装运行库：
  sudo apt update
  sudo apt install libgl1 libx11-6 libxcb1 libxkbcommon0 libopencl1 fonts-noto-cjk

安装显卡厂商提供的 OpenCL 驱动后运行：
  chmod +x vanityforge gpu/vanity-gpu-helper
  ./vanityforge

GPU 模式依赖 gpu 目录中的 helper、OpenCL 内核和 ed25519_precomp.bin，
请保持目录结构完整。程序会自动枚举当前 Ubuntu 系统可见的 OpenCL GPU，
不限定 NVIDIA、AMD、Intel 或具体显卡型号。

如果界面显示未发现 GPU，请先执行：
  ./gpu/vanity-gpu-helper --list-devices

若命令报告没有 OpenCL platform，请检查显卡驱动和 ICD loader，而不是删除
或替换内核文件。

命中结果包含明文私钥或助记词，并自动保存在程序同级 generated-wallets
目录。请仅在离线、受控环境使用，正式入金前用可信钱包复核。
