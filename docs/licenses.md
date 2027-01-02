# 许可证与来源

- 内核模块源自 Linux v7.0 的 Uniwill ACPI 驱动，保留 Armin Wolf 的版权声明。许可证为 GPL-2.0-or-later。[上游源码](https://github.com/torvalds/linux/blob/v7.0/drivers/platform/x86/uniwill/uniwill-acpi.c) · [GPL 文本](../driver/COPYING)
- 控制面板 `panel/` 的硬件识别与采样逻辑源自 `ss12wzh/mechrevo-linux-control` 的 `1668efc488` 版本（原 Python/GTK 面板，现已由 Rust 版本完整替代）。原项目的 MIT 文本和版权声明随面板打包。音频均衡配置也标注为 MIT。[上游项目](https://github.com/ss12wzh/mechrevo-linux-control/tree/1668efc48828af2bf3a54f1a7290a80c4da060d5) · [MIT 文本](../panel/LICENSE)
- 原厂 ControlCenter 5.56.51.62 和 Uniwill Windows 驱动用于本机接口对照。发布目录中的代码保留其各自的源码来源声明，原厂安装包与固件转储留在本地研究目录。
