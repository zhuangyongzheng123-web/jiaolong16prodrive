mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use common::{
    base_fixture, controller, controller_with, default_runner, tools_for, FakePrivileged,
    FakeRunner,
};
use jiaolong_panel::controls::{
    keyboard_color_hex, module_options, parse_hex_color, ActionError, Controller,
};
use jiaolong_panel::model::{ActionRequest, ActionResult};
use jiaolong_panel::system::{CmdOutput, Environment};

fn request(action: &str, value: serde_json::Value) -> ActionRequest {
    ActionRequest {
        action: action.to_string(),
        value,
    }
}

fn ok(controller: &Controller, action: &str, value: serde_json::Value) -> ActionResult {
    match controller.handle_action(&request(action, value)) {
        Ok(result) => result,
        Err(error) => panic!("unexpected error for {action}: {}", error.message()),
    }
}

fn bad_request(controller: &Controller, action: &str, value: serde_json::Value) -> String {
    match controller.handle_action(&request(action, value)) {
        Err(ActionError::BadRequest(message)) => message,
        Err(other) => panic!("expected BadRequest, got {}", other.message()),
        Ok(result) => panic!("expected BadRequest, got result: {:?}", result),
    }
}

#[test]
fn state_reports_controls_system_and_flat_serialization() {
    let fx = base_fixture("state");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());
    let state = ctrl.state();

    assert_eq!(state.snapshot.state, "normal");
    assert!(state.controls.firmware_writable);

    let charge = &state.controls.charge;
    assert!(charge.available);
    assert_eq!(charge.threshold, Some(80));
    assert_eq!(charge.hint, Some(80));
    assert_eq!(charge.text, "充电上限 80%");

    let brightness = &state.controls.brightness;
    assert!(brightness.available);
    assert_eq!(brightness.percent, Some(50));
    assert_eq!(brightness.max, Some(65535));

    let keyboard = &state.controls.keyboard;
    assert!(keyboard.available);
    assert_eq!(keyboard.level, Some(2));
    assert_eq!(keyboard.effect.as_deref(), Some("static"));
    assert!(keyboard.effect_writable);
    assert_eq!(keyboard.rgb, Some([10, 20, 30]));
    assert_eq!(keyboard.color_hex.as_deref(), Some("#336699"));
    assert_eq!(keyboard.effects.len(), 3);

    let camera = &state.controls.camera;
    assert!(camera.writable);
    assert_eq!(camera.power, Some(0));
    assert_eq!(camera.presence, "video");
    assert_eq!(camera.status, "已识别，可由应用调用");

    assert!(state.controls.fn_lock.available);
    assert_eq!(state.controls.fn_lock.state, Some(0));
    assert!(state.controls.cpu_boost.available);
    assert_eq!(state.controls.cpu_boost.enabled, Some(1));

    let limit = &state.controls.cpu_limit;
    assert!(limit.available);
    assert_eq!(limit.min_khz, Some(1_100_000));
    assert_eq!(limit.max_khz, Some(4_800_000));
    assert_eq!(limit.current_khz, vec![4_966_640, 4_800_000]);
    assert_eq!(limit.policy_count, 2);

    let fan = &state.controls.fan_test;
    assert!(fan.available_8);
    assert!(fan.available_30);
    assert!(fan.reasons.is_empty());

    let module = &state.controls.module;
    assert!(module.loaded);
    assert_eq!(module.version.as_deref(), Some("0.13"));

    let system = &state.system;
    assert_eq!(system.vendor, "MECHREVO");
    assert_eq!(system.product, "JIAOLONG Series");
    assert_eq!(system.family, "HPT_FP8");
    assert_eq!(system.board, "JIAOLONG Series-XxHP45xx-B2");
    assert_eq!(system.bios, "N.1.10MRO17");
    assert_eq!(system.ec, "1.33");
    assert_eq!(system.kernel, "7.0.0-test");
    assert_eq!(system.cpu_model, "AMD Ryzen 7 H 255");
    assert_eq!(system.memory.as_deref(), Some("可用 8.0 / 共 16.0 GB"));
    assert_eq!(system.ac_online, Some(true));
    assert_eq!(system.battery.capacity, Some(100));
    assert_eq!(system.battery.status_label, "已充满");
    assert_eq!(system.displays, vec!["内屏 → AMD"]);
    assert_eq!(
        system.oem_event.as_deref(),
        Some("3 次，最近事件 0x000000b0")
    );
    assert_eq!(system.oem_registers.as_deref(), Some("00: 12 34"));
    assert_eq!(system.cooling_registers.as_deref(), Some("fan: auto"));
    assert_eq!(system.board_temps, [Some(45.0), Some(52.0)]);

    let json = serde_json::to_value(&state).unwrap();
    assert_eq!(json["state"], "normal");
    assert!(json["cards"].is_array());
    assert_eq!(json["controls"]["keyboard"]["level"], 2);
    assert!(json["gpu"]["mux"].is_object());
    assert!(json["extras"].is_object());
    assert_eq!(json["voice"]["sink"], "jiaolong_voice_eq");
}

#[test]
fn firmware_mode_validates_and_reads_back() {
    let fx = base_fixture("firmware");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());

    let message = bad_request(&ctrl, "set_firmware_mode", json!("custom"));
    assert!(message.contains("自定义"));
    let message = bad_request(&ctrl, "set_firmware_mode", json!("bogus"));
    assert!(message.contains("无效的固件档位"));

    let result = ok(&ctrl, "set_firmware_mode", json!("office"));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "固件档位已切换为办公。");
    assert_eq!(
        fs::read_to_string(fx.path("hwmon/hwmon2/firmware_mode")).unwrap(),
        "office\n"
    );

    fx.chmod("hwmon/hwmon2/firmware_mode", 0o444);
    let result = ok(&ctrl, "set_firmware_mode", json!("turbo"));
    assert!(!result.ok);
    assert_eq!(result.message, "固件档位当前为只读。");

    fx.chmod("hwmon/hwmon2/firmware_mode", 0o644);
    fx.write("hwmon/hwmon2/firmware_mode", "custom\n");
    let result = ok(&ctrl, "set_firmware_mode", json!("office"));
    assert!(!result.ok);
    assert_eq!(result.message, "固件当前档位不支持从面板切换。");

    fx.remove("hwmon/hwmon2");
    let result = ok(&ctrl, "set_firmware_mode", json!("office"));
    assert!(!result.ok);
    assert_eq!(result.message, "固件未连接，无法切换档位。");
}

#[test]
fn fan_test_checks_mode_power_version_and_peaks() {
    let fx = base_fixture("fan");
    let runner = default_runner();

    fx.write("version", "0.10\n");
    let echo = FakePrivileged::echo();
    let ctrl = controller(&fx, runner.clone(), echo.clone());
    let result = ok(&ctrl, "run_fan_test", json!(30));
    assert!(!result.ok);
    assert_eq!(result.message, "当前模块版本不支持 30 秒强冷。");
    assert!(echo.writes().is_empty());

    let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&writes);
    let privileged = FakePrivileged::with_write_hook(move |path, value| {
        sink.lock()
            .unwrap()
            .push((path.to_path_buf(), value.to_string()));
        // The real driver turns a request write into a completed test record.
        fs::write(
            path,
            "baseline 1800 1700 peak 5600 5000 boost-bit-reset 1\n",
        )
        .map_err(|error| error.to_string())
    });
    let ctrl = controller(&fx, runner.clone(), privileged);
    let result = ok(&ctrl, "run_fan_test", json!(8));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "两路转速均有上升，已确认退出强冷。");
    assert_eq!(
        writes.lock().unwrap().as_slice(),
        [(fx.path("hwmon/hwmon2/fan_boost_test"), "1\n".to_string())]
    );
}

#[test]
fn fan_test_rejects_invalid_requests_and_low_peaks() {
    let fx = base_fixture("fan-bad");
    let runner = default_runner();
    let ctrl = controller(&fx, runner.clone(), FakePrivileged::echo());

    let message = bad_request(&ctrl, "run_fan_test", json!(10));
    assert_eq!(message, "风扇测试时长只能是 8 秒或 30 秒。");

    fx.write("hwmon/hwmon2/firmware_mode", "office\n");
    let result = ok(&ctrl, "run_fan_test", json!(8));
    assert!(!result.ok);
    assert_eq!(result.message, "风扇测试需要固件处于均衡档。");
    fx.write("hwmon/hwmon2/firmware_mode", "balanced\n");

    fx.write("sys_class/power_supply/AC0/online", "0\n");
    let result = ok(&ctrl, "run_fan_test", json!(8));
    assert!(!result.ok);
    assert_eq!(result.message, "风扇测试需要连接外接电源。");
    fx.write("sys_class/power_supply/AC0/online", "1\n");

    let privileged = FakePrivileged::with_write_hook(|path, _| {
        fs::write(path, "baseline 0 0 peak 600 5000 boost-bit-reset 0\n")
            .map_err(|error| error.to_string())
    });
    let ctrl = controller(&fx, runner.clone(), privileged);
    let result = ok(&ctrl, "run_fan_test", json!(8));
    assert!(!result.ok);
    assert_eq!(result.message, "风扇测试未确认两路转速上升。");

    let privileged = FakePrivileged::with_write_hook(|path, _| {
        fs::write(path, "baseline 0 0 peak 600 100 boost-bit-reset 1\n")
            .map_err(|error| error.to_string())
    });
    let ctrl = controller(&fx, runner, privileged);
    let result = ok(&ctrl, "run_fan_test", json!(8));
    assert!(!result.ok);
    assert_eq!(result.message, "风扇测试未确认两路转速上升。");
}

#[test]
fn keyboard_level_effect_and_color_actions() {
    let fx = base_fixture("keyboard");
    let runner = default_runner();
    let ctrl = controller(&fx, runner.clone(), FakePrivileged::echo());

    let message = bad_request(&ctrl, "set_keyboard_level", json!(5));
    assert_eq!(message, "键盘背光档位必须是 0 到 4。");

    let result = ok(&ctrl, "set_keyboard_level", json!(0));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "键盘背光已设为 0 档。");
    assert_eq!(
        fs::read_to_string(fx.path("sys_class/leds/jiaolong::kbd_backlight/brightness")).unwrap(),
        "0\n"
    );

    let result = ok(&ctrl, "set_keyboard_effect", json!("rainbow"));
    assert!(!result.ok);
    assert_eq!(result.message, "请先打开键盘背光，再切换该灯效。");

    let result = ok(&ctrl, "set_keyboard_level", json!(2));
    assert!(result.ok, "{}", result.message);
    let result = ok(&ctrl, "set_keyboard_effect", json!("rainbow"));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "键盘灯效已切换为彩虹。");
    assert_eq!(
        fs::read_to_string(fx.path("hwmon/hwmon2/keyboard_effect")).unwrap(),
        "rainbow\n"
    );

    let message = bad_request(&ctrl, "set_keyboard_effect", json!("wave"));
    assert_eq!(message, "无效的键盘灯效。");

    let message = bad_request(&ctrl, "set_keyboard_color", json!([51, 0, 0]));
    assert!(message.contains("0 到 50"));
    let message = bad_request(&ctrl, "set_keyboard_color", json!([0, 0, 0]));
    assert!(message.contains("背光 0 档"));
    let message = bad_request(&ctrl, "set_keyboard_color", json!([1, 2]));
    assert!(message.contains("请选择有效的键盘颜色"));

    let result = ok(&ctrl, "set_keyboard_color", json!([10, 20, 30]));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "键盘颜色已应用（#336699）。");
    assert_eq!(
        fs::read_to_string(fx.path("hwmon/hwmon2/keyboard_rgb")).unwrap(),
        "10 20 30\n"
    );

    fx.chmod("hwmon/hwmon2/keyboard_rgb", 0o444);
    let result = ok(&ctrl, "set_keyboard_color", json!([10, 20, 30]));
    assert!(!result.ok);
    assert!(result.message.contains("键盘颜色未确认"));
}

#[test]
fn brightness_uses_logind_and_validates_range() {
    let fx = base_fixture("brightness");
    let light = fx.path("sys_class/backlight/amdgpu_bl1");
    let light_for_hook = light.clone();
    let runner = FakeRunner::with_hook(move |program, args, _| {
        if !program.ends_with("busctl") {
            return None;
        }
        if args.contains(&"GetSession") {
            return Some(CmdOutput::success(
                "o \"/org/freedesktop/login1/session/_33\"\n",
            ));
        }
        if args.contains(&"SetBrightness") {
            if let Some(raw) = args.last() {
                fs::write(light_for_hook.join("brightness"), format!("{raw}\n")).unwrap();
            }
            return Some(CmdOutput::success(""));
        }
        None
    });
    let mut ctrl = controller(&fx, runner, FakePrivileged::deny());
    ctrl.env = Environment {
        session_id: Some("3".to_string()),
        session_type: Some("x11".to_string()),
        display: Some(":0".to_string()),
        xdg_current_desktop: Some("X-Cinnamon".to_string()),
    };

    let message = bad_request(&ctrl, "set_brightness", json!(5));
    assert_eq!(message, "亮度必须在 10% 到 100% 之间。");

    let result = ok(&ctrl, "set_brightness", json!(25));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "内屏亮度已设为 25%。");
    assert_eq!(
        fs::read_to_string(light.join("brightness")).unwrap(),
        "16384\n"
    );

    let mut ctrl = controller(&fx, default_runner(), FakePrivileged::deny());
    let result = ok(&ctrl, "set_brightness", json!(50));
    assert!(!result.ok);
    assert_eq!(result.message, "亮度写入未确认，请检查 logind 会话。");
    ctrl.env = Environment::default();
}

#[test]
fn camera_power_requires_presence_transition() {
    let fx = base_fixture("camera");
    let runner = default_runner();
    let root = fx.root.clone();

    // Base fixture already reports a present video device; turning power on
    // succeeds once the control reads back 1 and presence is still video.
    let ctrl = controller(&fx, runner.clone(), FakePrivileged::echo());
    let result = ok(&ctrl, "set_camera_power", json!(1));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "摄像头供电已开启。");

    // Turning power off must make the camera disappear from USB.
    let root_for_hook = root.clone();
    let privileged = FakePrivileged::with_write_hook(move |path, value| {
        fs::write(path, value).map_err(|error| error.to_string())?;
        if value.trim() == "0" {
            let _ = fs::remove_dir_all(root_for_hook.join("usb"));
        }
        Ok(())
    });
    let ctrl = controller(&fx, runner.clone(), privileged);
    let result = ok(&ctrl, "set_camera_power", json!(0));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "摄像头供电已关闭。");
    assert_eq!(ctrl.controls_state().camera.presence, "absent");

    let message = bad_request(&ctrl, "set_camera_power", json!(2));
    assert_eq!(message, "摄像头供电状态无效。");

    fx.chmod("hwmon/hwmon2/webcam_power", 0o444);
    let result = ok(&ctrl, "set_camera_power", json!(1));
    assert!(!result.ok);
    assert_eq!(result.message, "摄像头供电当前不可写。");
}

#[test]
fn camera_presence_detects_usb_video_and_absence() {
    let fx = base_fixture("camera-presence");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());
    assert_eq!(ctrl.camera_presence(), "video");
    assert_eq!(ctrl.controls_state().camera.status, "已识别，可由应用调用");

    fx.remove("sys_class/video4linux/video0");
    assert_eq!(ctrl.camera_presence(), "usb");
    assert_eq!(
        ctrl.controls_state().camera.status,
        "USB 已识别，暂无视频设备"
    );

    fx.remove("usb/1-2");
    assert_eq!(ctrl.camera_presence(), "absent");
    assert_eq!(
        ctrl.controls_state().camera.status,
        "当前未检测到内置摄像头"
    );
}

#[test]
fn charge_threshold_validates_and_reads_back() {
    let fx = base_fixture("charge");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());

    let message = bad_request(&ctrl, "set_charge_threshold", json!(49));
    assert_eq!(message, "限充值必须为 0 或 50–100。");
    let message = bad_request(&ctrl, "set_charge_threshold", json!(101));
    assert_eq!(message, "限充值必须为 0 或 50–100。");

    let result = ok(&ctrl, "set_charge_threshold", json!(60));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "充电上限已设为 60%。");
    assert_eq!(
        fs::read_to_string(fx.path("hwmon/hwmon2/charge_threshold")).unwrap(),
        "60\n"
    );

    let result = ok(&ctrl, "set_charge_threshold", json!(0));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "已解除充电上限。");

    fx.chmod("hwmon/hwmon2/charge_threshold", 0o444);
    let result = ok(&ctrl, "set_charge_threshold", json!(80));
    assert!(!result.ok);
    assert_eq!(result.message, "限充设置当前不可写。");
}

#[test]
fn fn_lock_action_reports_exact_confirmation_message() {
    let fx = base_fixture("fn-lock");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());

    let message = bad_request(&ctrl, "set_fn_lock", json!(2));
    assert_eq!(message, "Fn 锁状态无效。");

    let result = ok(&ctrl, "set_fn_lock", json!(1));
    assert!(result.ok, "{}", result.message);
    assert_eq!(
        result.message,
        "Fn 锁固件状态已回读，请用实体功能键确认翻转。"
    );
    assert_eq!(
        fs::read_to_string(fx.path("hwmon/hwmon2/fn_lock")).unwrap(),
        "1\n"
    );

    fx.chmod("hwmon/hwmon2/fn_lock", 0o444);
    let result = ok(&ctrl, "set_fn_lock", json!(0));
    assert!(!result.ok);
    assert_eq!(result.message, "Fn 锁接口当前不可写。");

    fx.chmod("hwmon/hwmon2/fn_lock", 0o644);
    let ctrl = controller(&fx, default_runner(), FakePrivileged::deny());
    let result = ok(&ctrl, "set_fn_lock", json!(0));
    assert!(!result.ok);
    assert_eq!(result.message, "未获授权或写入失败。");
}

#[test]
fn cpu_boost_requires_consistent_policy_state() {
    let fx = base_fixture("cpu-boost");
    let runner = default_runner();
    let privileged = FakePrivileged::with_write_hook(|path, value| {
        fs::write(path, value).map_err(|error| error.to_string())?;
        if let Some(parent) = path.parent() {
            if let Ok(entries) = fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with("policy") {
                        let boost = entry.path().join("boost");
                        if boost.is_file() {
                            fs::write(boost, value).map_err(|error| error.to_string())?;
                        }
                    }
                }
            }
        }
        Ok(())
    });
    let ctrl = controller(&fx, runner.clone(), privileged);

    let message = bad_request(&ctrl, "set_cpu_boost", json!(2));
    assert_eq!(message, "CPU 加速状态无效。");

    let result = ok(&ctrl, "set_cpu_boost", json!(0));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "CPU 加速已关闭。");
    assert_eq!(ctrl.controls_state().cpu_boost.enabled, Some(0));

    fx.write("cpu/cpufreq/policy1/boost", "1\n");
    let state = ctrl.controls_state().cpu_boost;
    assert!(!state.available);
    assert_eq!(state.enabled, None);
    let result = ok(&ctrl, "set_cpu_boost", json!(1));
    assert!(!result.ok);
    assert_eq!(result.message, "CPU 加速状态不可用。");
}

#[test]
fn cpu_limit_action_invokes_privileged_helper() {
    let fx = base_fixture("cpu-limit");
    let helper = fx.path("helper");
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&calls);
    let privileged = FakePrivileged::echo().with_run_hook(move |program, args, disable| {
        sink.lock().unwrap().push((
            program.to_path_buf(),
            args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>(),
            disable,
        ));
        CmdOutput::success("已确认 2 组 CPU 调频策略。\n")
    });
    let ctrl = controller(&fx, default_runner(), privileged);

    let message = bad_request(&ctrl, "set_cpu_limit", json!("abc"));
    assert_eq!(message, "请输入 kHz 上限，或用 default 恢复硬件上限。");
    assert!(calls.lock().unwrap().is_empty());

    let result = ok(&ctrl, "set_cpu_limit", json!("4000000"));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "已确认 2 组 CPU 调频策略。");
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [(
            helper.clone(),
            vec!["--apply-cpu-limit".to_string(), "4000000".to_string()],
            false
        )]
    );

    let privileged = FakePrivileged::echo().with_run_hook(|_, _, _| CmdOutput {
        ok: false,
        code: Some(1),
        stdout: String::new(),
        stderr: "所选频率超出当前调频范围。".to_string(),
    });
    let ctrl = controller(&fx, default_runner(), privileged);
    let result = ok(&ctrl, "set_cpu_limit", json!("default"));
    assert!(!result.ok);
    assert_eq!(result.message, "所选频率超出当前调频范围。");
}

#[test]
fn extras_save_validates_and_persists_rules() {
    let fx = base_fixture("extras");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());

    let result = ok(
        &ctrl,
        "save_extras",
        json!({
            "rules": {"FireFox": "performance", "nemo": "power-saver"},
            "login_brightness": 2
        }),
    );
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "附加功能已保存。");
    let state = ctrl.extras_state();
    assert_eq!(
        state.rules.get("firefox").map(String::as_str),
        Some("performance")
    );
    assert_eq!(
        state.rules.get("nemo").map(String::as_str),
        Some("power-saver")
    );
    assert_eq!(state.login_brightness, Some(2));

    let message = bad_request(
        &ctrl,
        "save_extras",
        json!({"rules": {"firefox": "balanced"}}),
    );
    assert_eq!(message, "档位只能是节能或性能。");

    let message = bad_request(&ctrl, "save_extras", json!({"login_brightness": 5}));
    assert_eq!(message, "登录亮度必须是 0 到 4。");

    let message = bad_request(&ctrl, "save_extras", json!({"rules": []}));
    assert_eq!(message, "规则格式无效。");

    let mut ctrl = controller(&fx, default_runner(), FakePrivileged::echo());
    ctrl.env.session_type = Some("x11".to_string());
    let result = ok(
        &ctrl,
        "save_extras",
        json!({"rules": {"firefox": "performance"}}),
    );
    assert!(result.ok, "{}", result.message);
    assert!(result.message.contains("附加功能已保存"));
}

#[test]
fn voice_filter_toggle_manages_systemd_unit() {
    let fx = base_fixture("voice");
    for tool in ["pipewire", "systemd-run", "pactl"] {
        fx.write(&format!("tools/{tool}"), "");
    }
    let mut tools = tools_for(&fx);
    tools.pipewire = fx.path("tools/pipewire");
    tools.systemd_run = fx.path("tools/systemd-run");
    tools.pactl = fx.path("tools/pactl");
    let runner = FakeRunner::with_hook(|program, args, _| {
        if program.ends_with("systemctl") && args.contains(&"is-active") {
            return Some(CmdOutput::success("inactive\n"));
        }
        if program.ends_with("pactl") {
            return Some(CmdOutput::success(
                "77\tjiaolong_voice_eq\tPipeWire\tfloat32le\n",
            ));
        }
        if program.ends_with("systemd-run") {
            return Some(CmdOutput::success(""));
        }
        None
    });
    let ctrl = controller_with(&fx, tools.clone(), runner.clone(), FakePrivileged::echo());

    let result = ok(&ctrl, "set_voice_filter", json!(true));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "人声均衡已启用。");
    assert!(fx.paths().voice_conf.is_file());
    assert!(runner.called(
        &tools.systemd_run.to_string_lossy(),
        &[
            "--user",
            "--collect",
            "--unit=jiaolong-voice-filter.service",
            "--",
            &tools.pipewire.to_string_lossy(),
            "-c",
            &fx.paths().voice_conf.to_string_lossy(),
        ]
    ));

    let result = ok(&ctrl, "set_voice_filter", json!(false));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "人声均衡已关闭。");
    assert!(runner.called(
        &tools.systemctl.to_string_lossy(),
        &["--user", "stop", "jiaolong-voice-filter.service"]
    ));

    let message = bad_request(&ctrl, "set_voice_filter", json!("yes"));
    assert_eq!(message, "参数格式无效。");

    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());
    let result = ok(&ctrl, "set_voice_filter", json!(true));
    assert!(!result.ok);
    assert_eq!(result.message, "人声均衡组件未安装或配置文件缺失。");
}

#[test]
fn linux_power_mode_reports_readback() {
    let fx = base_fixture("linux-mode");
    let runner = default_runner();
    let ctrl = controller(&fx, runner.clone(), FakePrivileged::echo());

    let result = ok(&ctrl, "set_linux_mode", json!("balanced"));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "Linux 电源模式已切换为均衡。");
    assert!(runner.called("powerprofilesctl", &["set", "balanced"]));

    runner.set("powerprofilesctl", "performance\n");
    let result = ok(&ctrl, "set_linux_mode", json!("balanced"));
    assert!(!result.ok);
    assert_eq!(result.message, "模式切换未确认，请检查系统电源设置。");

    let message = bad_request(&ctrl, "set_linux_mode", json!("turbo"));
    assert_eq!(message, "无效的 Linux 电源模式。");
}

#[test]
fn module_toggle_disconnects_and_connects_with_version_options() {
    let fx = base_fixture("module");
    let runner = default_runner();
    let root = fx.root.clone();
    let privileged = FakePrivileged::echo().with_run_hook(move |_, args, _| {
        if args.contains(&"-r") {
            let _ = fs::remove_dir_all(root.join("hwmon/hwmon2"));
        } else {
            let folder = root.join("hwmon/hwmon2");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("name"), "jiaolong_ro\n").unwrap();
        }
        CmdOutput::success("")
    });
    let ctrl = controller(&fx, runner.clone(), privileged.clone());

    let result = ok(&ctrl, "toggle_firmware", json!(null));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "固件已断开。");
    let runs = privileged.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, vec!["-r".to_string(), "jiaolong_ro".to_string()]);
    assert!(!runs[0].2);

    runner.set_args(
        "/usr/sbin/modinfo",
        &["-F", "filename", "jiaolong_ro"],
        "/lib/modules/x/jiaolong_ro.ko\n",
    );
    runner.set_args(
        "/usr/sbin/modinfo",
        &["-F", "version", "jiaolong_ro"],
        "0.13\n",
    );
    let result = ok(&ctrl, "toggle_firmware", json!(null));
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "固件已连接。");
    let runs = privileged.runs();
    let expected: Vec<String> = std::iter::once("jiaolong_ro".to_string())
        .chain(module_options(Some("0.13")).into_iter().map(str::to_string))
        .collect();
    assert_eq!(runs.last().unwrap().1, expected);

    let fx = base_fixture("module-missing");
    let ctrl = controller(&fx, default_runner(), FakePrivileged::echo());
    fx.remove("hwmon/hwmon2");
    let result = ok(&ctrl, "toggle_firmware", json!(null));
    assert!(!result.ok);
    assert_eq!(result.message, "未找到 jiaolong_ro 驱动模块。");
}

#[test]
fn hybrid_backlight_follows_connected_panel_gpu() {
    let fx = base_fixture("backlight-select");
    // Rebuild sys_class/drm and sys_class/backlight like the Python test:
    // card1 (NVIDIA) disconnected with nvidia_0, card2 (AMD) connected with amdgpu_bl2.
    fx.remove("sys_class/drm");
    fx.remove("sys_class/backlight");
    for (card, vendor, status, light_name, light_parent) in [
        (
            "card1",
            "0x10de",
            "disconnected",
            "nvidia_0",
            "devices/card1",
        ),
        (
            "card2",
            "0x1002",
            "connected",
            "amdgpu_bl2",
            "devices/card2/panel",
        ),
    ] {
        fx.mkdir(&format!("{light_parent}/{light_name}"));
        fx.write(
            &format!("{light_parent}/{light_name}/max_brightness"),
            "100\n",
        );
        fx.write(&format!("{light_parent}/{light_name}/brightness"), "40\n");
        fx.symlink(
            &format!("../../{light_parent}/{light_name}"),
            &format!("sys_class/backlight/{light_name}"),
        );
        fx.mkdir(&format!("devices/{card}"));
        fx.write(&format!("devices/{card}/vendor"), &format!("{vendor}\n"));
        fx.write(
            &format!("devices/{card}/panel/status"),
            &format!("{status}\n"),
        );
        fx.symlink(
            &format!("../../../devices/{card}"),
            &format!("sys_class/drm/{card}/device"),
        );
        fx.symlink(
            &format!("../../devices/{card}/panel"),
            &format!("sys_class/drm/{card}-eDP-1"),
        );
    }
    let mut paths = fx.paths();
    paths.drm = paths.sys_class.join("drm");
    let runner = default_runner();
    let ctrl = Controller::new(
        paths,
        tools_for(&fx),
        Environment::default(),
        Arc::new(runner),
        Arc::new(FakePrivileged::echo()),
        fx.path("helper"),
    );

    let state = ctrl.controls_state();
    assert!(state.brightness.available);
    assert_eq!(state.brightness.percent, Some(40));

    fx.write("devices/card1/panel/status", "connected\n");
    assert!(!ctrl.controls_state().brightness.available);

    fx.write("devices/card2/panel/status", "disconnected\n");
    let state = ctrl.controls_state();
    assert!(state.brightness.available);
    assert_eq!(state.brightness.percent, Some(40));

    let _ = PathBuf::new();
}

#[test]
fn gpu_mode_staging_validates_preview_and_uses_helper() {
    let fx = base_fixture("gpu-mux");
    let expected = "a".repeat(64);
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&calls);
    let privileged = FakePrivileged::echo().with_run_hook(move |program, args, disable| {
        sink.lock().unwrap().push((
            program.to_path_buf(),
            args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>(),
            disable,
        ));
        CmdOutput::success("写后回读成功\n")
    });
    let ctrl = controller(&fx, default_runner(), privileged);

    let error = ctrl.stage_gpu_mode("integrated", &expected).unwrap_err();
    assert_eq!(error.message(), "无效的预览。请重新打开显卡控制。");
    let error = ctrl.stage_gpu_mode("discrete", "short").unwrap_err();
    assert_eq!(error.message(), "无效的预览。请重新打开显卡控制。");

    let result = ctrl.stage_gpu_mode("discrete", &expected).unwrap();
    assert!(result.ok, "{}", result.message);
    assert_eq!(result.message, "已保存，下次重启生效。写后回读成功");
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [(
            fx.path("missing-helper"),
            vec![
                "set".to_string(),
                "discrete".to_string(),
                "--expect".to_string(),
                expected.clone()
            ],
            true
        )]
    );
}

#[test]
fn keyboard_helpers_match_python_scaling() {
    assert_eq!(keyboard_color_hex([0, 50, 50]), "#00FFFF");
    assert_eq!(parse_hex_color("#00FFFF").unwrap(), [0, 50, 50]);
    assert!(parse_hex_color("#000000").is_err());
}
