# 蛟龙控制面板 · Rust 版

`panel/` 是控制面板的完整 Rust 实现，覆盖原有 Python/GTK 面板的全部硬件控制、诊断和桌面联动功能。硬件读写、采样历史、状态判断、JSON、HTTP 服务、浏览器启动和命令行接口都在 Rust 中完成；界面是内嵌在二进制里的 HTML / CSS / JS 单页应用（SPA）。

内核模块 `driver/` 保持独立，通过 sysfs 与面板配合。

## 运行

```bash
cd panel
./run.sh
```

首次运行会编译 release 版本（需要网络拉取 `serde` / `serde_json` / `libc`，之后离线可用）。默认会：

1. 在 `127.0.0.1` 的随机空闲端口启动本地服务；
2. 用 Chrome / Chromium 的应用窗口模式打开控制面板；
3. 页面每 2 秒读取一次状态；
4. 关闭应用窗口后，服务在约 1.5 秒后自动退出（另有 300 秒空闲兜底）。

常用参数：

```bash
./run.sh --no-open --stay    # 只启动本地服务，按 Ctrl+C 结束（方便调试）
./run.sh --no-open           # 不自动打开浏览器，仍随 /api/bye 退出
./run.sh --port 17650        # 使用固定端口
./run.sh --snapshot          # 读取一次完整状态并输出 JSON
./run.sh --version
```

环境变量 `JIAOLONG_BROWSER` 可指定打开页面使用的浏览器程序。

## 安装

从仓库根目录运行 `bash install-panel.sh`。脚本会编译 release 版本并安装：

- 二进制 `~/.local/share/jiaolong-lab/jiaolong-panel`；
- 应用菜单项 `~/.local/share/applications/jiaolong-lab.desktop`；
- 登录自启 `~/.config/autostart/jiaolong-extras.desktop`（应用联动与登录背光）；
- 用户级 systemd 单元 `jiaolong-mode-osd.service`（机身模式键 OSD），并重启该服务；
- 清理旧版 Python 面板文件。

系统需要 Rust 工具链（`cargo`）、`desktop-file-utils`、`power-profiles-daemon`、`pkexec` 和 Chrome / Chromium 或 Firefox。可选组件：

- 显卡模式工具：`bash install-gpu-mode.sh`；
- PipeWire 人声均衡：需要 `pactl` 与对应 PipeWire 配置，面板会在首次启用时写入默认配置。

## 功能

| 页面 | 功能 |
|---|---|
| 总览 | CPU / GPU 温度、双风扇转速卡片（带 24 点趋势线）、固件性能档位、Linux 电源模式、电池 / 内屏连接 / 固件版本摘要 |
| 性能与散热 | 固件档位（办公 / 均衡 / 狂暴）、Linux 电源模式（节能 / 均衡 / 性能）、CPU 加速开关、CPU 频率上限（应用 / 恢复默认）、8 秒与 30 秒风扇强冷测试 |
| 灯光与电池 | 内屏亮度（logind，无需密码）、充电上限（0 = 不限制，50–100）、键盘背光档位 0–4、灯效（常亮 / 彩虹 / 呼吸）、单区 RGB 颜色、摄像头供电、Fn 锁 |
| 显卡 | MUX 模式预览与保存（需安装 `jiaolong-gpu-mode`，校验预览哈希后请求管理员授权）、指定核显 / 独显启动桌面应用或命令、OpenGL / Vulkan 渲染器检查、BIOS 切换步骤 |
| 高级 | 内核模块连接 / 断开、系统诊断（机型、BIOS、EC、内核、内存、电池、内屏、刷新率、EC 温度、WMI 事件、固件诊断寄存器、散热寄存器）、打开 Cinnamon 系统设置页面、应用与电源档位联动配置（extras）、登录键盘背光亮度、PipeWire 人声均衡 |

所有写入操作都会先校验输入，再通过 `pkexec`（或 logind / 用户级 systemd）执行，并在写入后回读确认；失败时返回可读的错误信息。

机身模式键由 `jiaolong-mode-osd.service` 守护进程监听，通过 Cinnamon 的 `org.Cinnamon.ShowOSD` 显示原生提示；也可手动运行 `jiaolong-panel --mode-osd`。

## 命令行（与旧版面板对齐）

成功时静默退出（退出码 0）；读取类命令按原面板格式输出；参数错误退出码 2，运行失败退出码 1。

```bash
jiaolong-panel --snapshot                    # 完整状态 JSON
jiaolong-panel --status                      # 文本摘要
jiaolong-panel --brightness <10-100>
jiaolong-panel --keyboard <0-4>
jiaolong-panel --keyboard-color <#RRGGBB>
jiaolong-panel --keyboard-effect <static|rainbow|breathing>
jiaolong-panel --fn-lock [on|off]
jiaolong-panel --cpu-boost [on|off]
jiaolong-panel --gpu-mode-status
jiaolong-panel --check-gpus                  # OpenGL + Vulkan
jiaolong-panel --check-vulkan-gpus
jiaolong-panel --launch-gpu <amd|nvidia> -- <命令> [参数]
jiaolong-panel --launch-vulkan <amd|nvidia> -- <命令> [参数]
jiaolong-panel --voice-eq <on|off>
jiaolong-panel --oem-status
jiaolong-panel --watch-charge [1-360]        # 观察限充停充行为，默认 120 分钟
jiaolong-panel --watch-fn                    # 观察 Fn / 模式键 / 摄像头键事件 45 秒
jiaolong-panel --mode-osd                    # 机身模式键 OSD 守护进程
jiaolong-panel --apply-cpu-limit <kHz|default>   # 供 pkexec 调用的内部子命令
jiaolong-panel --extras-daemon [--login]         # 应用联动 / 登录亮度守护进程
```

## 安全模型

- 只监听 `127.0.0.1`（或 `localhost`），并校验 `Host` 头；带 `Origin` 的请求必须同源。
- 每次启动生成随机 32 字节十六进制 CSRF 令牌，注入到首页 `<meta name="jiaolong-token">`；所有 POST 请求和较重的读取接口（`/api/gpu/mux`、`/api/gpu/apps`、`/api/gpu/check`、`/api/extras/windows`）都必须携带 `X-Jiaolong-Token` 头（`/api/bye` 可用查询参数令牌）。
- 响应带严格 CSP（`default-src 'none'`，脚本 / 样式仅同源）、`X-Frame-Options: DENY`、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`。
- 前端不使用内联脚本或样式；动作参数按严格 JSON 结构校验。
- 硬件写入只通过 `pkexec` / logind / 用户级 systemd 执行，不直接以 root 运行整个面板。

## 数据来源

| 读数 | 来源 |
|---|---|
| CPU 温度 | `k10temp` hwmon 的 `temp1_input` |
| CPU 负载 / 频率 | `/proc/stat` 两次采样差值；`cpufreq/scaling_cur_freq` |
| 独显温度 / 负载 / 功耗 | 独显 `power/runtime_status == active` 时才调用 `nvidia-smi` |
| 集显温度 / 负载 | `amdgpu` hwmon 与 DRM `gpu_busy_percent` |
| 双风扇转速 / EC 温度 | `jiaolong_ro` hwmon 的 `fan1_input`、`fan2_input`、`temp1_input`、`temp2_input` |
| 固件档位 / 充电 / 键盘 / Fn 锁 / 摄像头 / 寄存器 | `jiaolong_ro` hwmon 属性 |
| 亮度 | `/sys/class/backlight/*` 与 logind 会话 |
| Linux 电源模式 | `powerprofilesctl` |
| 显卡模式 / 选卡 / 渲染器 | `switcheroo-control`、`jiaolong-gpu-mode`、`glxinfo`、`vulkaninfo` |
| 桌面应用 / 窗口 | `.desktop` 扫描、`xprop` / `wmctrl` |

## 界面

- 深色 / 浅色主题切换并记忆在 `localStorage`；可用 `?theme=light` 或 `?theme=dark` 强制主题。
- 数值变化触发交叉淡入淡出、卡片边框高亮和趋势线平滑过渡；遵循 `prefers-reduced-motion`。
- 状态徽标区分「固件已连接」「固件未连接」「读数缺失」；缺失读数单独显示「暂无读数」。
- 危险操作（MUX 切换）使用确认弹窗并展示校验值；extras 规则编辑带未保存提示。

## 架构

```
panel/
├── Cargo.toml
├── LICENSE
├── run.sh
├── jiaolong-mode-osd.service
├── src/
│   ├── main.rs        # 命令行接口、服务启动、浏览器启动、退出策略
│   ├── server.rs      # 本地 HTTP 服务、令牌 / Host / Origin / CSP 校验
│   ├── controls.rs    # 状态汇总、全部读写动作、诊断
│   ├── system.rs      # sysfs / proc / nvidia-smi / 采样历史
│   ├── model.rs       # JSON 数据模型
│   ├── privileged.rs  # pkexec 封装与输入传递
│   ├── cpu_limit.rs   # CPU 频率上限策略、回读、回滚、锁
│   ├── gpu.rs         # MUX、选卡启动、渲染器检查、系统设置
│   ├── extras.rs      # 应用联动配置与守护进程
│   ├── desktop.rs     # .desktop 应用扫描
│   ├── logind.rs      # 亮度 / 会话
│   ├── mode_osd.rs    # 机身模式键 OSD 守护进程
│   ├── watch.rs       # 限充与 Fn 事件观察
│   └── lib.rs
├── assets/
│   ├── index.html
│   ├── styles.css
│   ├── app.js
│   └── voice-filter.conf
└── tests/
    ├── common/        # 临时 sysfs / 假命令 / 假特权执行器
    ├── overview.rs    # 采样与状态测试
    ├── controls.rs    # 控制器与动作测试
    └── server.rs      # HTTP 安全、路由、资源契约、CLI 参数测试
```

界面层使用内嵌的 HTML / CSS / JS，原因是本机当前没有 `libgtk-3-dev` / `libwebkit2gtk-4.1-dev` 和 Node.js，也没有免密 sudo 权限，无法直接编译 Tauri 或 GTK 原生窗口。`system.rs` / `model.rs` / `controls.rs` 等 Rust 核心与界面解耦，等原生依赖可用后可直接复用并替换 `server.rs` 外壳。

## 测试

```bash
cd panel
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt -- --check
```

测试覆盖读数采样、固件离线、独显休眠不调用 `nvidia-smi`、`[N/A]` 回退、缺失读数、历史长度上限、全部写动作的参数校验与回读、CPU 上限回滚、HTTP 令牌 / Host / Origin / CSP / 内容类型检查、退出信号、模式 OSD 状态机与限充观察逻辑，以及 CLI 参数错误退出码。
