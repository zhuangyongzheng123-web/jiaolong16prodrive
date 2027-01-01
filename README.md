# 蛟龙 16 Pro Linux 驱动与控制面板

面向机械革命蛟龙 16 Pro 潮玩版平台的社区项目。包含 Linux 内核模块 `jiaolong_ro`、GTK 3 控制面板和 Cinnamon 桌面集成。当前模块版本为 **0.13**。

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

## 功能

- 读取 CPU、GPU 温度和两路风扇转速。接电、固件均衡档且两路温度低于 65°C 时可运行 8 秒或 30 秒强冷测试，随后恢复自动调速。
- 切换办公、均衡、狂暴三档固件模式。机身模式键触发 Cinnamon 屏幕提示。Linux 电源模式和 CPU 频率上限可单独设置。
- 控制键盘背光亮度、单区 RGB 常亮、彩虹和呼吸。提供 Fn 锁和摄像头电源开关。
- 读取和设置电池充电上限。已验证设置、回读与恢复，实际到达阈值时的停充行为待验证。
- 启动应用时指定核显或独显。可选的显卡模式工具可保存下次启动的混合或独显直连模式。
- 提供前台应用与 Linux 电源档位联动、登录背光亮度、屏幕亮度调节和可选的 PipeWire 人声均衡。

## 安装与使用

在 Mint / Ubuntu 系发行版上安装依赖，并从仓库根目录运行脚本。

```bash
sudo apt install build-essential dkms "linux-headers-$(uname -r)"   python3-gi gir1.2-gtk-3.0 desktop-file-utils power-profiles-daemon
bash install-dkms.sh
bash install-panel.sh
```

应用菜单搜索 **蛟龙控制面板**，点击 **连接固件**。安装、加载模块和硬件设置可能需要本机管理员认证。启用了 Secure Boot 的系统需要按发行版流程注册 DKMS 签名密钥。更新内核后，DKMS 会在有配套头文件时尝试重建。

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
rm -f "$HOME/.local/share/jiaolong-lab/"{jiaolong.py,extras.py,extras_ui.py,cpu_limit.py,mode_osd.py,LICENSE,voice-filter.conf}
systemctl --user daemon-reload
```

如之前安装了显卡模式工具，可单独删除 `/usr/local/sbin/jiaolong-gpu-mode`。DKMS 可能会恢复此前归档的手工安装模块。固件里的限充、Fn 锁和显卡模式等设置会保留，可在卸载前通过面板或 BIOS 恢复。

## 开发与测试

```bash
bash tests/check.sh
for test in tests/test_{panel,cpu_limit,extras,gpu_mode,mode_osd}.py; do
  /usr/bin/python3 "$test" || exit 1
done
make -C "/lib/modules/$(uname -r)/build" M="$PWD/driver" W=1 modules
```

上述测试可在普通用户权限下运行。 `tests/test_gpu_gui.py` 需要运行中的 GTK 桌面，测试会打开并取消对话框。

## 许可证与上游

内核模块采用 GPL-2.0-or-later。GTK 面板的衍生代码沿用 MIT。原始版权声明和许可证文本随源码保留。详见[许可证与来源](docs/licenses.md)。
