use std::env;
use std::io::{self, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use jiaolong_panel::controls::{
    effect_label, firmware_label, keyboard_backlight_for, parse_hex_color, Controller,
    KEYBOARD_EFFECTS,
};
use jiaolong_panel::cpu_limit;
use jiaolong_panel::extras;
use jiaolong_panel::gpu;
use jiaolong_panel::mode_osd;
use jiaolong_panel::model::ActionRequest;
use jiaolong_panel::server::{generate_token, serve, Shared, ShutdownPolicy};
use jiaolong_panel::system::{Paths, Tools};
use jiaolong_panel::watch;

const USAGE: &str = "\
蛟龙控制面板

用法: jiaolong-panel [选项]
      jiaolong-panel --brightness <10-100> | --keyboard <0-4> | --keyboard-color <#RRGGBB>
      jiaolong-panel --keyboard-effect <static|rainbow|breathing>
      jiaolong-panel --fn-lock [on|off] | --cpu-boost [on|off]
      jiaolong-panel --gpu-mode-status | --check-gpus | --check-vulkan-gpus
      jiaolong-panel --launch-gpu <amd|nvidia> -- <命令> [参数]
      jiaolong-panel --voice-eq <on|off> | --oem-status | --status
      jiaolong-panel --watch-charge [1-360] | --watch-fn
      jiaolong-panel --apply-cpu-limit <kHz|default>
      jiaolong-panel --extras-daemon [--login]
      jiaolong-panel --mode-osd

界面选项:
  --no-open        不自动打开应用窗口，只启动本地服务
  --stay           不随窗口关闭自动退出，按 Ctrl+C 结束
  --port <端口>    监听固定端口（默认使用随机空闲端口）
  --snapshot       读取一次并输出 JSON 后退出
  -h, --help       显示此帮助
  -V, --version    显示版本

环境变量:
  JIAOLONG_BROWSER 指定打开页面所用的浏览器程序
";

struct Options {
    no_open: bool,
    stay: bool,
    port: u16,
    snapshot: bool,
}

fn parse_server_args(args: &[String]) -> Result<Option<Options>, String> {
    let mut options = Options {
        no_open: false,
        stay: false,
        port: 0,
        snapshot: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("jiaolong-panel {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--no-open" => options.no_open = true,
            "--stay" => options.stay = true,
            "--snapshot" => options.snapshot = true,
            "--port" => {
                let value = iter.next().ok_or("--port 需要一个端口号")?;
                options.port = value.parse().map_err(|_| format!("无效端口：{value}"))?;
            }
            other => {
                if let Some(value) = other.strip_prefix("--port=") {
                    options.port = value.parse().map_err(|_| format!("无效端口：{value}"))?;
                } else {
                    return Err(format!("未知参数：{other}"));
                }
            }
        }
    }
    Ok(Some(options))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn open_browser(url: &str) {
    if let Ok(custom) = env::var("JIAOLONG_BROWSER") {
        let custom = custom.trim();
        if !custom.is_empty() {
            let _ = Command::new(custom)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            return;
        }
    }

    for browser in [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
    ] {
        if find_in_path(browser).is_some() {
            let spawned = Command::new(browser)
                .arg(format!("--app={url}"))
                .arg("--window-size=1180,780")
                .arg("--class=JiaolongPanel")
                .arg("--no-first-run")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if spawned.is_ok() {
                return;
            }
        }
    }

    if find_in_path("firefox").is_some() {
        let spawned = Command::new("firefox")
            .arg("--new-window")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if spawned.is_ok() {
            return;
        }
    }

    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn run_action(controller: &Controller, action: &str, value: Value) -> ! {
    let request = ActionRequest {
        action: action.to_string(),
        value,
    };
    match controller.handle_action(&request) {
        Ok(result) => {
            if result.ok {
                std::process::exit(0);
            }
            eprintln!("{}", result.message);
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("{}", error.message());
            std::process::exit(if error.status() == 400 { 2 } else { 1 });
        }
    }
}

fn apply_cpu_limit(args: &[String]) -> ! {
    let Some(value) = args.first() else {
        eprintln!("请输入 kHz 上限，或用 default 恢复硬件上限。");
        std::process::exit(2);
    };
    if !cpu_limit::validate_value(value) {
        eprintln!("请输入 kHz 上限，或用 default 恢复硬件上限。");
        std::process::exit(2);
    }
    let paths = Paths::system();
    let tools = Tools::default();
    match cpu_limit::apply(&paths.cpufreq, &tools.cpu_limit_lock, value) {
        Ok(count) => {
            println!("已确认 {count} 组 CPU 调频策略。");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

fn extras_daemon(args: &[String]) -> ! {
    let login = args.iter().any(|arg| arg == "--login");
    let controller = Controller::system();
    let code = extras::run_daemon(
        &controller.paths,
        &controller.tools,
        &controller.env,
        controller.runner.as_ref(),
        login,
        Duration::from_millis(500),
        None,
    );
    std::process::exit(code);
}

fn mode_osd_daemon() -> ! {
    let controller = Controller::system();
    let code = mode_osd::run_daemon(
        &controller.paths,
        &controller.tools,
        controller.runner.as_ref(),
        Duration::from_millis(125),
        None,
    );
    std::process::exit(code);
}

fn cli_main(args: &[String]) -> Option<()> {
    let first = args.first()?.as_str();
    match first {
        "--apply-cpu-limit" => {
            apply_cpu_limit(&args[1..]);
        }
        "--extras-daemon" => {
            extras_daemon(&args[1..]);
        }
        "--mode-osd" => {
            if args.len() != 1 {
                eprintln!("用法：--mode-osd");
                std::process::exit(2);
            }
            mode_osd_daemon();
        }
        "--watch-charge" => {
            let arg = match args.len() {
                1 => "120".to_string(),
                2 => args[1].clone(),
                _ => String::new(),
            };
            let valid = !arg.is_empty()
                && arg.len() <= 3
                && arg.chars().all(|c| c.is_ascii_digit())
                && arg
                    .parse::<u64>()
                    .map(|minutes| (1..=360).contains(&minutes))
                    .unwrap_or(false);
            if !valid {
                eprintln!("观察时长必须为 1–360 分钟。");
                std::process::exit(2);
            }
            let minutes = arg.parse::<u64>().unwrap_or(120);
            let controller = Controller::system();
            std::process::exit(watch::watch_charge(&controller.paths, minutes));
        }
        "--watch-fn" => {
            if args.len() != 1 {
                eprintln!("用法：--watch-fn");
                std::process::exit(2);
            }
            let controller = Controller::system();
            let ok = watch::watch_fn(&controller.paths, Duration::from_secs(45));
            std::process::exit(if ok { 0 } else { 1 });
        }
        "--snapshot" => {
            let controller = Controller::system();
            let state = controller.state();
            match serde_json::to_string_pretty(&state) {
                Ok(json) => println!("{json}"),
                Err(error) => {
                    eprintln!("无法序列化读数：{error}");
                    std::process::exit(1);
                }
            }
            Some(())
        }
        "--status" => {
            let controller = Controller::system();
            let state = controller.state();
            let mode_label = match state.snapshot.linux_power.mode.as_deref() {
                Some("power-saver") => "节能".to_string(),
                Some("balanced") => "均衡".to_string(),
                Some("performance") => "性能".to_string(),
                Some(other) => other.to_string(),
                None => "暂无数据".to_string(),
            };
            println!("系统模式 {mode_label}");
            for card in &state.snapshot.cards {
                let value = match (&card.value, card.meta.as_deref()) {
                    (Some(value), Some(meta)) => format!("{value} {} · {meta}", card.unit),
                    (Some(value), None) => format!("{value} {}", card.unit),
                    (None, _) => "暂无数据".to_string(),
                };
                println!("{} {value}", card.label);
            }
            if let Some(mode) = &state.snapshot.firmware.mode {
                println!("固件档位 {}", firmware_label(mode).unwrap_or(mode.as_str()));
            }
            if let Some(capacity) = state.system.battery.capacity {
                println!("电池 {}% · {}", capacity, state.system.battery.status_label);
            }
            Some(())
        }
        "--brightness" => {
            let Some(raw) = args.get(1) else {
                eprintln!("用法：--brightness <10-100>");
                std::process::exit(2);
            };
            let Ok(percent) = raw.parse::<u64>() else {
                eprintln!("亮度必须在 10% 到 100% 之间。");
                std::process::exit(2);
            };
            let controller = Controller::system();
            run_action(&controller, "set_brightness", json!(percent));
        }
        "--keyboard" => {
            let Some(raw) = args.get(1) else {
                eprintln!("键盘背光档位必须是 0 到 4。");
                std::process::exit(2);
            };
            let Ok(level) = raw.parse::<u64>() else {
                eprintln!("键盘背光档位必须是 0 到 4。");
                std::process::exit(2);
            };
            if level > 4 {
                eprintln!("键盘背光档位必须是 0 到 4。");
                std::process::exit(2);
            }
            let controller = Controller::system();
            run_action(&controller, "set_keyboard_level", json!(level));
        }
        "--keyboard-color" => {
            let Some(raw) = args.get(1) else {
                eprintln!("请使用 #RRGGBB 格式。");
                std::process::exit(2);
            };
            let rgb = match parse_hex_color(raw) {
                Ok(rgb) => rgb,
                Err(message) => {
                    if message.contains("关灯") {
                        eprintln!("关灯请使用 --keyboard 0。");
                    } else {
                        eprintln!("{message}");
                    }
                    std::process::exit(2);
                }
            };
            let controller = Controller::system();
            run_action(&controller, "set_keyboard_color", json!(rgb));
        }
        "--keyboard-effect" => {
            let Some(raw) = args.get(1) else {
                eprintln!("灯效请使用 static、rainbow 或 breathing。");
                std::process::exit(2);
            };
            if !KEYBOARD_EFFECTS.iter().any(|(key, _)| *key == raw) {
                eprintln!("灯效请使用 static、rainbow 或 breathing。");
                std::process::exit(2);
            }
            let controller = Controller::system();
            run_action(&controller, "set_keyboard_effect", json!(raw));
        }
        "--gpu-mode-status" => {
            let controller = Controller::system();
            let info = controller.gpu_mux_info();
            println!("{}", info.report);
            println!("{}", info.bios_steps);
            Some(())
        }
        "--fn-lock" => {
            let controller = Controller::system();
            match args.get(1).map(String::as_str) {
                None => {
                    let state = controller.controls_state().fn_lock;
                    match state.state {
                        Some(1) => {
                            println!("Fn 锁固件位已开启");
                            Some(())
                        }
                        Some(0) => {
                            println!("Fn 锁固件位已关闭");
                            Some(())
                        }
                        _ => {
                            println!("Fn 锁接口未启用");
                            std::process::exit(1);
                        }
                    }
                }
                Some("on") => run_action(&controller, "set_fn_lock", json!(1)),
                Some("off") => run_action(&controller, "set_fn_lock", json!(0)),
                Some(_) => std::process::exit(2),
            }
        }
        "--cpu-boost" => {
            let controller = Controller::system();
            match args.get(1).map(String::as_str) {
                None => {
                    let state = controller.controls_state().cpu_boost;
                    match state.enabled {
                        Some(1) => {
                            println!("CPU 加速已开启");
                            Some(())
                        }
                        Some(0) => {
                            println!("CPU 加速已关闭");
                            Some(())
                        }
                        _ => {
                            println!("CPU 加速状态不可用");
                            std::process::exit(1);
                        }
                    }
                }
                Some("on") => run_action(&controller, "set_cpu_boost", json!(1)),
                Some("off") => run_action(&controller, "set_cpu_boost", json!(0)),
                Some(_) => std::process::exit(2),
            }
        }
        "--check-vulkan-gpus" => {
            let controller = Controller::system();
            let check = controller.gpu_check();
            for gpu in ["amd", "nvidia"] {
                println!(
                    "{gpu} {}",
                    check
                        .vulkan
                        .get(gpu)
                        .map(String::as_str)
                        .unwrap_or("未通过 Vulkan 选择验证")
                );
            }
            std::process::exit(if check.vulkan.len() == 2 { 0 } else { 1 });
        }
        "--check-gpus" => {
            let controller = Controller::system();
            let check = controller.gpu_check();
            for (api, results) in [("opengl", &check.opengl), ("vulkan", &check.vulkan)] {
                for gpu in ["amd", "nvidia"] {
                    println!(
                        "{api} {gpu} {}",
                        results.get(gpu).map(String::as_str).unwrap_or("未通过")
                    );
                }
            }
            std::process::exit(if check.opengl.len() == 2 && check.vulkan.len() == 2 {
                0
            } else {
                1
            });
        }
        "--launch-gpu" | "--launch-vulkan" => {
            let Some(gpu_key) = args.get(1).map(String::as_str) else {
                eprintln!("用法：--launch-gpu amd|nvidia -- 应用命令 [参数]");
                std::process::exit(2);
            };
            if !matches!(gpu_key, "amd" | "nvidia")
                || args.get(2).map(String::as_str) != Some("--")
                || args.len() < 4
            {
                eprintln!("用法：--launch-gpu amd|nvidia -- 应用命令 [参数]");
                std::process::exit(2);
            }
            let controller = Controller::system();
            match gpu::run_on_gpu(
                controller.runner.as_ref(),
                &controller.tools,
                gpu_key,
                &args[3..],
            ) {
                Ok(code) => std::process::exit(code),
                Err(message) => {
                    eprintln!("{message}");
                    std::process::exit(1);
                }
            }
        }
        "--voice-eq" => {
            let Some(mode) = args.get(1).map(String::as_str) else {
                eprintln!("请使用 --voice-eq on 或 --voice-eq off。");
                std::process::exit(2);
            };
            let enabled = match mode {
                "on" => true,
                "off" => false,
                _ => {
                    eprintln!("请使用 --voice-eq on 或 --voice-eq off。");
                    std::process::exit(2);
                }
            };
            let controller = Controller::system();
            run_action(&controller, "set_voice_filter", json!(enabled));
        }
        "--oem-status" => {
            let controller = Controller::system();
            let state = controller.state();
            if !state.snapshot.firmware.connected {
                println!("固件模块未连接。");
                std::process::exit(1);
            }
            let mode = state
                .snapshot
                .firmware
                .mode
                .as_deref()
                .and_then(firmware_label)
                .unwrap_or("暂无数据");
            println!("固件档位 {mode}");
            println!("固件诊断寄存器");
            println!(
                "{}",
                state
                    .system
                    .oem_registers
                    .as_deref()
                    .unwrap_or("当前模块未提供")
            );
            println!(
                "WMI 事件 {}",
                state.system.oem_event.as_deref().unwrap_or("未启用监听")
            );
            let keyboard = &state.controls.keyboard;
            if keyboard.available {
                let level = keyboard
                    .level
                    .map(|level| level.to_string())
                    .unwrap_or_else(|| "暂无数据".to_string());
                println!("键盘当前亮度 {level}");
                if let Some(effect) = &keyboard.effect {
                    if let Some(label) = effect_label(effect) {
                        println!("键盘灯效 {label}");
                    }
                }
                if let Some(hex) = &keyboard.color_hex {
                    println!("键盘当前颜色 {hex}");
                }
                let notified = keyboard_backlight_for(&controller.paths)
                    .and_then(|path| {
                        std::fs::read_to_string(path.join("brightness_hw_changed"))
                            .ok()
                            .and_then(|text| text.trim().parse::<u64>().ok())
                    })
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "本次连接后尚未捕获".to_string());
                println!("最近一次 Fn 亮度通知 {notified}");
            }
            Some(())
        }
        _ => None,
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if cli_main(&args).is_some() {
        return;
    }

    let options = match parse_server_args(&args) {
        Ok(Some(options)) => options,
        Ok(None) => return,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    let controller = Arc::new(Controller::system());

    if options.snapshot {
        match serde_json::to_string_pretty(&controller.state()) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("无法序列化读数：{error}");
                std::process::exit(1);
            }
        }
        return;
    }

    let listener = match TcpListener::bind(("127.0.0.1", options.port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("无法监听本地端口：{error}");
            std::process::exit(1);
        }
    };
    let address = match listener.local_addr() {
        Ok(address) => address,
        Err(error) => {
            eprintln!("无法读取监听地址：{error}");
            std::process::exit(1);
        }
    };
    let url = format!("http://{address}/");

    let shared = Arc::new(Shared::new(controller, generate_token()));
    println!("蛟龙控制面板已启动：{url}");
    if options.no_open {
        println!("未自动打开窗口；按 Ctrl+C 结束。");
    } else {
        println!("关闭应用窗口后服务会自动退出。");
    }
    let _ = io::stdout().flush();

    if !options.no_open {
        open_browser(&url);
    }

    let policy = if options.stay {
        ShutdownPolicy {
            honor_bye: false,
            bye_grace: Duration::from_millis(1500),
            idle_timeout: None,
        }
    } else {
        ShutdownPolicy {
            honor_bye: true,
            bye_grace: Duration::from_millis(1500),
            idle_timeout: Some(Duration::from_secs(300)),
        }
    };
    serve(listener, shared, policy);
}
