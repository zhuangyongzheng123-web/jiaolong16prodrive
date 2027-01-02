# 蛟龙 16 Pro Linux 驱动与控制面板

面向机械革命蛟龙 16 Pro 潮玩版平台的社区项目。包含 Linux 内核模块 `jiaolong_ro`、Rust 控制面板和 Cinnamon 桌面集成。当前模块版本为 **0.13**。

## 兼容性

| 项目 | 实测配置 |
|---|---|
| DMI 产品 / 系列 | `JIAOLONG Series` / `HPT_FP8` |
| 主板 | `JIAOLONG Series-XxHP45xx-B2` |
| BIOS / EC | `N.1.10MRO17` / `1.33` |
| 处理器 / 显卡 | Ryzen 7 H 255、Radeon 780M、RTX 5060 Laptop |
| 系统 | Linux Mint 27 Cinnamon（X11），内核 `7.0.0-56-generic` |
| DKMS 构建 | `7.0.0-48-generic` 和 `7.0.0-56-generic` |

模块同时核对机型、主板、BIOS、EC 和 ACPI 设备。固件更新或换机后，如果模块拒绝加载，请先验证兼容性。混合模式已通过实机唤醒测试。独显直连下挂起黑屏仍可复现。详见[实测与已知限制](docs/compatibility.md)。

## 项目结构

- `driver/`：C 内核模块 `jiaolong_ro`（DKMS 构建，当前版本 0.13）
- `panel/`：Rust 控制面板（后端、内嵌 Web 界面、命令行、systemd 单元和测试）
- `gpu/`：可选的显卡模式工具 `jiaolong-gpu-mode`
- `tests/`：内核模块解码与显卡模式工具测试
- `docs/`：兼容性实测与许可证说明
- `packaging/`：`.deb` 和 AppImage 的打包脚本及桌面集成文件
- `install-dkms.sh`、`install-panel.sh`、`install-gpu-mode.sh`、`autoload-driver.sh`：安装与开机加载脚本

修改后建议运行：

```bash
bash tests/check.sh
/usr/bin/python3 tests/test_gpu_mode.py
cargo test --manifest-path panel/Cargo.toml
cargo clippy --manifest-path panel/Cargo.toml --all-targets -- -D warnings
```

改动面板后执行 `bash install-panel.sh` 重新安装；改动内核模块后执行 `bash install-dkms.sh` 重建并加载。

## 功能

- 读取 CPU、GPU 温度和两路风扇转速。接电、固件均衡档且两路温度低于 65°C 时可运行 8 秒或 30 秒强冷测试，随后恢复自动调速。
- 切换办公、均衡、狂暴三档固件模式。机身模式键触发 Cinnamon 屏幕提示。Linux 电源模式和 CPU 频率上限可单独设置。
- 控制键盘背光亮度、单区 RGB 常亮、彩虹和呼吸。提供 Fn 锁和摄像头电源开关。
- 读取和设置电池充电上限。已验证设置、回读与恢复，实际到达阈值时的停充行为待验证。
- 启动应用时指定核显或独显。可选的显卡模式工具可保存下次启动的混合或独显直连模式。
- 提供前台应用与 Linux 电源档位联动、登录背光亮度、屏幕亮度调节和可选的 PipeWire 人声均衡。

## 控制面板

`panel/` 是完整的 Rust 控制面板，覆盖原 Python/GTK 面板的全部功能：总览读数、电源模式与 CPU 频率上限、风扇测试、亮度 / 限充 / 键盘灯 / 摄像头 / Fn 锁、显卡 MUX 与选卡启动、渲染器检查、内核模块与诊断、应用联动、人声均衡、机身模式键 OSD 和命令行诊断。所有硬件读写、采样、状态逻辑、HTTP 服务和命令行都在 Rust 中完成，界面是内嵌的本地 Web 单页应用，默认用 Chrome 应用窗口打开，关闭窗口后服务自动退出。

```bash
cd panel
./run.sh
```

`./run.sh --snapshot` 输出完整状态 JSON；`./run.sh --no-open --stay` 只启动本地服务；其余命令行参数与旧版面板对齐。详见 [panel/README.md](panel/README.md)。

## 安装与使用

### 预编译安装包

[GitHub Releases](https://github.com/zhuangyongzheng123-web/jiaolong16prodrive/releases/latest) 提供 Linux x86_64 控制面板安装包，需要 glibc 2.39 或更新版本。驱动仍通过源码中的 `install-dkms.sh` 安装。

- **`.deb`**：运行 `sudo apt install ./jiaolong-panel_0.2.0_amd64.deb`，安装桌面菜单、登录联动和 Cinnamon 模式提示服务。
- **AppImage**：运行 `chmod +x jiaolong-panel-0.2.0-x86_64.AppImage` 后双击或从终端启动；不安装登录自启或模式提示服务。

维护者可运行 `bash packaging/build-packages.sh` 重新打包，产物位于 `dist/`。

### 从源码安装

在 Mint / Ubuntu 系发行版上安装依赖，并从仓库根目录运行脚本。构建控制面板需要 Rust 工具链（`cargo`），运行界面需要 Chrome / Chromium 或 Firefox。

```bash
sudo apt install build-essential dkms "linux-headers-$(uname -r)" desktop-file-utils power-profiles-daemon
bash install-dkms.sh
bash install-panel.sh
```

`install-panel.sh` 会编译并安装 `~/.local/share/jiaolong-lab/jiaolong-panel`，创建应用菜单项、登录自启项和 `jiaolong-mode-osd.service`，并清理旧版 Python 面板文件。应用菜单搜索 **蛟龙控制面板**，点击 **连接固件**。安装、加载模块和硬件设置可能需要本机管理员认证。启用了 Secure Boot 的系统需要按发行版流程注册 DKMS 签名密钥。更新内核后，DKMS 会在有配套头文件时尝试重建。

应用联动需要 Cinnamon X11、`xprop`（`x11-utils`）和 `wmctrl`。独显监控需要发行版提供的 NVIDIA 驱动和 `nvidia-smi`。已安装 `mesa-utils`、`vulkan-tools` 时可进一步检查 OpenGL 和 Vulkan 的选卡结果。

### 开机加载

先在面板连接固件并确认功能正常，然后运行 `bash autoload-driver.sh enable`。脚本沿用当前加载参数。运行 `bash autoload-driver.sh disable` 可关闭开机加载。面板中的「断开固件」可卸载当前会话的模块。

### 整机显卡模式

BIOS 的 **Hybrid / MSHybrid** 可让核显驱动内屏，RTX 5060 仍可用于应用渲染。本机测试过混合和独显直连。面板内的下次启动模式设置需要通过 `bash install-gpu-mode.sh` 安装可选工具，切换需管理员认证，保存后手动重启。出现显示问题时可返回 BIOS 选回原设置。应用选卡可独立使用。

### 卸载

关闭面板并停用应用档位联动。之前启用了自动加载时，先执行 `bash autoload-driver.sh disable`。然后按需执行以下命令。

```bash
sudo modprobe -r jiaolong_ro
sudo dkms remove -m jiaolong_ro -v 0.13 --all
systemctl --user disable --now jiaolong-mode-osd.service
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/jiaolong-mode-osd.service"
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/jiaolong-extras.desktop"
rm -f "$HOME/.local/share/applications/jiaolong-lab.desktop"
rm -rf "$HOME/.local/share/jiaolong-lab"
systemctl --user daemon-reload
```

如之前安装了显卡模式工具，可单独删除 `/usr/local/sbin/jiaolong-gpu-mode`。DKMS 可能会恢复此前归档的手工安装模块。固件里的限充、Fn 锁和显卡模式等设置会保留，可在卸载前通过面板或 BIOS 恢复。

## 开发与测试

```bash
bash tests/check.sh
/usr/bin/python3 tests/test_gpu_mode.py
cargo test --manifest-path panel/Cargo.toml
cargo clippy --manifest-path panel/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path panel/Cargo.toml -- --check
make -C "/lib/modules/$(uname -r)/build" M="$PWD/driver" W=1 modules
```

上述测试可在普通用户权限下运行。

## 许可证与上游

内核模块采用 GPL-2.0-or-later。控制面板的硬件识别与采样逻辑衍生自 MIT 许可的 Python 面板，Rust 版本沿用 MIT。原始版权声明和许可证文本随源码保留。详见[许可证与来源](docs/licenses.md)。
