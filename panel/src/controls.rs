use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::cpu_limit;
use crate::extras;
use crate::gpu;
use crate::logind::logind_brightness;
use crate::model::{
    ActionRequest, ActionResult, BatteryState, BrightnessState, CameraState, ChargeState,
    ControlsState, CpuBoostState, CpuLimitState, ExtrasState, FanTestState, FnLockState, GpuApps,
    GpuCheck, GpuState, KeyValue, KeyboardState, ModuleState, MuxInfo, PanelState, SystemState,
    VoiceState, WindowInfo, WindowsInfo,
};
use crate::privileged::Privileged;
use crate::system::{
    attribute_writable, cpu_model, firmware_path, parse_display_modes, parse_meminfo,
    parse_oem_event, read_f64, read_trim, read_u32, read_u64, valid_temp, CommandRunner,
    Environment, Paths, RealRunner, Sampler, Tools, CMD_TIMEOUT,
};

pub const VOICE_UNIT: &str = "jiaolong-voice-filter.service";
pub const VOICE_SINK: &str = "jiaolong_voice_eq";
const VOICE_CONF_DEFAULT: &str = include_str!("../assets/voice-filter.conf");

pub const FIRMWARE_MODES: [(&str, &str); 4] = [
    ("office", "办公"),
    ("balanced", "均衡"),
    ("turbo", "狂暴"),
    ("custom", "自定义"),
];

pub const KEYBOARD_EFFECTS: [(&str, &str); 3] = [
    ("static", "常亮"),
    ("rainbow", "彩虹"),
    ("breathing", "呼吸"),
];

pub const CINNAMON_PANELS: [(&str, &str); 6] = [
    ("display", "显示与刷新率"),
    ("mouse", "鼠标与触控板"),
    ("keyboard", "键盘与快捷键"),
    ("sound", "声音"),
    ("power", "电源管理"),
    ("color", "色彩管理"),
];

pub fn firmware_label(mode: &str) -> Option<&'static str> {
    FIRMWARE_MODES
        .iter()
        .find(|(key, _)| *key == mode)
        .map(|(_, label)| *label)
}

pub fn effect_label(mode: &str) -> Option<&'static str> {
    KEYBOARD_EFFECTS
        .iter()
        .find(|(key, _)| *key == mode)
        .map(|(_, label)| *label)
}

/// Python-compatible round-half-to-even (used for brightness and color scaling).
pub fn py_round(value: f64) -> f64 {
    let floor = value.floor();
    let diff = value - floor;
    if (diff - 0.5).abs() < 1e-9 {
        if (floor as i64) % 2 == 0 {
            floor
        } else {
            floor + 1.0
        }
    } else {
        value.round()
    }
}

pub fn keyboard_color_hex(rgb: [u8; 3]) -> String {
    let mut out = String::from("#");
    for value in rgb {
        let scaled = py_round(value as f64 * 255.0 / 50.0) as u8;
        out.push_str(&format!("{scaled:02X}"));
    }
    out
}

pub fn read_keyboard_color(control: &std::path::Path) -> Option<[u8; 3]> {
    let text = read_trim(control)?;
    let fields: Vec<&str> = text.split_whitespace().collect();
    if fields.len() != 3 {
        return None;
    }
    let mut rgb = [0u8; 3];
    for (index, field) in fields.iter().enumerate() {
        if field.is_empty() || field.len() > 2 || !field.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        rgb[index] = field.parse::<u8>().ok()?;
    }
    if rgb.iter().all(|value| *value == 0) || rgb.iter().any(|value| *value > 50) {
        return None;
    }
    Some(rgb)
}

/// Parse `#RRGGBB` into the firmware's 0–50 RGB scale.
pub fn parse_hex_color(text: &str) -> Result<[u32; 3], String> {
    let bytes = text.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return Err("请使用 #RRGGBB 格式。".to_string());
    }
    if !bytes[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        return Err("请使用 #RRGGBB 格式。".to_string());
    }
    let mut rgb = [0u32; 3];
    for (index, item) in rgb.iter_mut().enumerate() {
        let start = 1 + index * 2;
        let channel = u8::from_str_radix(&text[start..start + 2], 16)
            .map_err(|_| "请使用 #RRGGBB 格式。".to_string())?;
        *item = py_round(channel as f64 * 50.0 / 255.0) as u32;
    }
    if rgb.iter().all(|value| *value == 0) {
        return Err("关灯请使用背光 0 档。".to_string());
    }
    Ok(rgb)
}

/// `modprobe` options matching the driver capabilities of each module version.
pub fn module_options(version: Option<&str>) -> Vec<&'static str> {
    const VERSIONS: [&str; 10] = [
        "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "0.10", "0.11", "0.12", "0.13",
    ];
    let Some(index) = version.and_then(|value| VERSIONS.iter().position(|item| *item == value))
    else {
        return vec!["charge_control=1"];
    };
    let mut options = vec!["charge_control=1", "profile_control=1"];
    if index >= 1 {
        options.push("fan_test=1");
    }
    if index >= 2 {
        options.extend(["keyboard_control=1", "wmi_monitor=1"]);
    }
    if index >= 3 {
        options.push("rgb_control=1");
    }
    if index >= 5 {
        options.push("rgb_effect_control=1");
    }
    if index >= 6 {
        options.push("camera_control=1");
    }
    if index >= 8 {
        options.push("fn_lock_control=1");
    }
    options
}

fn parse_fan_test(text: &str) -> Option<(u64, u64, u64, u64)> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 8
        || parts[0] != "baseline"
        || parts[3] != "peak"
        || parts[6] != "boost-bit-reset"
        || parts[7] != "1"
    {
        return None;
    }
    Some((
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
        parts[4].parse().ok()?,
        parts[5].parse().ok()?,
    ))
}

pub fn ensure_voice_conf(paths: &Paths) -> bool {
    if paths.voice_conf.is_file() {
        return true;
    }
    let Some(parent) = paths.voice_conf.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    fs::write(&paths.voice_conf, VOICE_CONF_DEFAULT).is_ok()
}

#[derive(Debug)]
pub enum ActionError {
    Busy,
    BadRequest(String),
}

impl ActionError {
    pub fn message(&self) -> String {
        match self {
            ActionError::Busy => "正在执行其他操作，请稍候。".to_string(),
            ActionError::BadRequest(message) => message.clone(),
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            ActionError::Busy => 409,
            ActionError::BadRequest(_) => 400,
        }
    }
}

struct BusyGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

pub struct Controller {
    pub paths: Paths,
    pub tools: Tools,
    pub env: Environment,
    pub runner: Arc<dyn CommandRunner>,
    pub privileged: Arc<dyn Privileged>,
    pub helper_path: PathBuf,
    sampler: Mutex<Sampler>,
    busy: AtomicBool,
}

impl Controller {
    pub fn new(
        paths: Paths,
        tools: Tools,
        env: Environment,
        runner: Arc<dyn CommandRunner>,
        privileged: Arc<dyn Privileged>,
        helper_path: PathBuf,
    ) -> Self {
        let sampler = Sampler::new(paths.clone(), Box::new(Arc::clone(&runner)));
        Self {
            paths,
            tools,
            env,
            runner,
            privileged,
            helper_path,
            sampler: Mutex::new(sampler),
            busy: AtomicBool::new(false),
        }
    }

    pub fn system() -> Self {
        let paths = Paths::system();
        let tools = Tools::default();
        let env = Environment::from_env();
        let runner: Arc<dyn CommandRunner> = Arc::new(RealRunner);
        let privileged: Arc<dyn Privileged> = Arc::new(crate::privileged::RealPrivileged {
            pkexec: tools.pkexec.clone(),
            tee: tools.tee.clone(),
            timeout: Duration::from_secs(120),
        });
        let helper_path =
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("jiaolong-panel"));
        Self::new(paths, tools, env, runner, privileged, helper_path)
    }

    fn begin_busy(&self) -> Option<BusyGuard<'_>> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Some(BusyGuard { flag: &self.busy })
        } else {
            None
        }
    }

    pub fn state(&self) -> PanelState {
        let snapshot = {
            let mut sampler = self.sampler.lock().unwrap_or_else(|e| e.into_inner());
            sampler.snapshot()
        };
        PanelState {
            snapshot,
            controls: self.controls_state(),
            system: self.system_state(),
            gpu: GpuState {
                mux: gpu::mux_state(&self.paths, &self.tools),
            },
            extras: self.extras_state(),
            voice: self.voice_state(),
        }
    }

    pub fn controls_state(&self) -> ControlsState {
        let jl = firmware_path(&self.paths);
        let firmware_writable = jl
            .as_ref()
            .map(|folder| attribute_writable(&folder.join("firmware_mode")))
            .unwrap_or(false);
        ControlsState {
            firmware_writable,
            charge: self.charge_state(),
            brightness: self.brightness_state(),
            keyboard: self.keyboard_state(),
            camera: self.camera_state(),
            fn_lock: self.fn_lock_info(),
            cpu_boost: self.cpu_boost_info(),
            cpu_limit: self.cpu_limit_info(),
            fan_test: self.fan_test_info(),
            module: self.module_info(),
        }
    }

    fn charge_state(&self) -> ChargeState {
        let jl = firmware_path(&self.paths);
        let Some(folder) = jl else {
            return ChargeState {
                available: false,
                threshold: None,
                hint: None,
                text: "固件未连接".to_string(),
            };
        };
        let threshold_path = folder.join("charge_threshold");
        let available = attribute_writable(&threshold_path);
        let threshold = read_u32(&threshold_path);
        let hint = read_u32(&folder.join("charge_limit_hint"));
        let text = match threshold.or(hint) {
            Some(0) | Some(100) => "未设置限充".to_string(),
            Some(value) => format!("充电上限 {value}%"),
            None => "限充字段未知".to_string(),
        };
        ChargeState {
            available,
            threshold,
            hint,
            text,
        }
    }

    fn brightness_state(&self) -> BrightnessState {
        let light = self.backlight();
        let maximum = light
            .as_ref()
            .and_then(|path| read_u64(&path.join("max_brightness")))
            .filter(|value| *value > 0);
        let current = light
            .as_ref()
            .and_then(|path| read_u64(&path.join("brightness")));
        let percent = match (current, maximum) {
            (Some(current), Some(maximum)) => {
                Some(py_round(100.0 * current as f64 / maximum as f64) as u32)
            }
            _ => None,
        };
        BrightnessState {
            available: light.is_some() && maximum.is_some(),
            percent,
            max: maximum,
        }
    }

    fn keyboard_state(&self) -> KeyboardState {
        let light = self.keyboard_backlight();
        let level = light
            .as_ref()
            .and_then(|path| read_u32(&path.join("brightness")))
            .filter(|value| *value <= 4);
        let jl = firmware_path(&self.paths);
        let effect_control = jl.as_ref().map(|folder| folder.join("keyboard_effect"));
        let effect_writable = effect_control
            .as_ref()
            .map(|path| attribute_writable(path))
            .unwrap_or(false);
        let effect = if effect_writable {
            effect_control.as_ref().and_then(|path| read_trim(path))
        } else {
            None
        };
        let rgb_control = jl.as_ref().map(|folder| folder.join("keyboard_rgb"));
        let rgb = if rgb_control
            .as_ref()
            .map(|path| attribute_writable(path))
            .unwrap_or(false)
        {
            rgb_control
                .as_ref()
                .and_then(|path| read_keyboard_color(path))
        } else {
            None
        };
        KeyboardState {
            available: light.is_some(),
            level,
            max: 4,
            effect,
            effect_writable,
            rgb,
            color_hex: rgb.map(keyboard_color_hex),
            color_available: rgb.is_some(),
            effects: KEYBOARD_EFFECTS
                .iter()
                .map(|(key, label)| crate::model::ModeChoice {
                    key: (*key).to_string(),
                    label: (*label).to_string(),
                })
                .collect(),
        }
    }

    fn camera_state(&self) -> CameraState {
        let jl = firmware_path(&self.paths);
        let control = jl.as_ref().map(|folder| folder.join("webcam_power"));
        let writable = control
            .as_ref()
            .map(|path| attribute_writable(path))
            .unwrap_or(false);
        let power = if writable {
            control
                .as_ref()
                .and_then(|path| read_u32(path))
                .filter(|value| *value <= 1)
        } else {
            None
        };
        let presence = self.camera_presence();
        let status = camera_status_label(presence).to_string();
        CameraState {
            writable,
            power,
            presence,
            status,
        }
    }

    fn fn_lock_info(&self) -> FnLockState {
        let jl = firmware_path(&self.paths);
        let control = jl.as_ref().map(|folder| folder.join("fn_lock"));
        let writable = control
            .as_ref()
            .map(|path| attribute_writable(path))
            .unwrap_or(false);
        let state = if writable {
            control
                .as_ref()
                .and_then(|path| read_u32(path))
                .filter(|value| *value <= 1)
        } else {
            None
        };
        FnLockState {
            available: state.is_some(),
            state,
        }
    }

    fn cpu_boost_state(&self) -> Option<u32> {
        let boost = self.paths.cpufreq.join("boost");
        let state = read_u32(&boost)?;
        if state > 1 || !attribute_writable(&boost) {
            return None;
        }
        let entries = fs::read_dir(&self.paths.cpufreq).ok()?;
        let mut policies = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix("policy") else {
                continue;
            };
            if rest.is_empty() || !rest.chars().all(|ch| ch.is_ascii_digit()) {
                continue;
            }
            policies += 1;
            let folder = entry.path();
            if read_trim(&folder.join("scaling_driver")).as_deref() != Some("amd-pstate-epp") {
                return None;
            }
            if read_u32(&folder.join("boost")) != Some(state) {
                return None;
            }
        }
        if policies == 0 {
            None
        } else {
            Some(state)
        }
    }

    fn cpu_boost_info(&self) -> CpuBoostState {
        let state = self.cpu_boost_state();
        CpuBoostState {
            available: state.is_some(),
            enabled: state,
        }
    }

    fn cpu_limit_info(&self) -> CpuLimitState {
        match cpu_limit::policies(&self.paths.cpufreq) {
            Ok(policies) => {
                let mut low: Option<u64> = None;
                let mut high: Option<u64> = None;
                let mut current = Vec::new();
                for (min, max, value) in policies.values() {
                    low = Some(low.map_or(*min, |existing| existing.max(*min)));
                    high = Some(high.map_or(*max, |existing| existing.min(*max)));
                    current.push(*value);
                }
                CpuLimitState {
                    available: true,
                    min_khz: low,
                    max_khz: high,
                    current_khz: current,
                    policy_count: policies.len(),
                    error: None,
                }
            }
            Err(error) => CpuLimitState {
                available: false,
                min_khz: None,
                max_khz: None,
                current_khz: Vec::new(),
                policy_count: 0,
                error: Some(error),
            },
        }
    }

    fn fan_test_info(&self) -> FanTestState {
        let jl = firmware_path(&self.paths);
        let mut reasons = Vec::new();
        if jl.is_none() {
            reasons.push("固件未连接".to_string());
        }
        let mode = jl
            .as_ref()
            .and_then(|folder| read_trim(&folder.join("firmware_mode")));
        if jl.is_some() && mode.as_deref() != Some("balanced") {
            reasons.push("固件档位不是均衡".to_string());
        }
        let ac_online = read_u32(&self.paths.sys_class.join("power_supply/AC0/online")) == Some(1);
        if !ac_online {
            reasons.push("未连接外接电源".to_string());
        }
        let writable = jl
            .as_ref()
            .map(|folder| attribute_writable(&folder.join("fan_boost_test")))
            .unwrap_or(false);
        if jl.is_some() && !writable {
            reasons.push("风扇测试接口不可写".to_string());
        }
        let available_8 =
            jl.is_some() && writable && mode.as_deref() == Some("balanced") && ac_online;
        let version = read_trim(&self.paths.module_version);
        let available_30 =
            available_8 && matches!(version.as_deref(), Some("0.11" | "0.12" | "0.13"));
        if available_8 && !available_30 {
            reasons.push("当前模块版本不支持 30 秒强冷".to_string());
        }
        FanTestState {
            available_8,
            available_30,
            reasons,
        }
    }

    fn driver_available(&self) -> bool {
        if firmware_path(&self.paths).is_some() {
            return true;
        }
        self.runner
            .run_ok(
                &self.tools.modinfo.to_string_lossy(),
                &["-F", "filename", "jiaolong_ro"],
                CMD_TIMEOUT,
            )
            .map(|text| !text.is_empty())
            .unwrap_or(false)
    }

    fn module_info(&self) -> ModuleState {
        let loaded = firmware_path(&self.paths).is_some();
        let driver_available = self.driver_available();
        let version = read_trim(&self.paths.module_version).or_else(|| {
            self.runner
                .run_ok(
                    &self.tools.modinfo.to_string_lossy(),
                    &["-F", "version", "jiaolong_ro"],
                    CMD_TIMEOUT,
                )
                .filter(|text| !text.is_empty())
        });
        let mut parameters = Vec::new();
        if loaded {
            if let Ok(entries) = fs::read_dir(&self.paths.module_params) {
                let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
                files.sort();
                for file in files {
                    let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
                        continue;
                    };
                    if let Some(value) = read_trim(&file) {
                        parameters.push(KeyValue {
                            name: name.to_string(),
                            value,
                        });
                    }
                }
            }
        }
        ModuleState {
            loaded,
            driver_available,
            version,
            parameters,
        }
    }

    pub fn system_state(&self) -> SystemState {
        let dmi = |key: &str| read_trim(&self.paths.dmi.join(key)).unwrap_or_default();
        let cpuinfo = fs::read_to_string(&self.paths.cpuinfo).unwrap_or_default();
        let meminfo = fs::read_to_string(&self.paths.proc_meminfo).unwrap_or_default();
        let memory = parse_meminfo(&meminfo).map(|(total, available)| {
            format!(
                "可用 {:.1} / 共 {:.1} GB",
                available as f64 / 1024.0 / 1024.0,
                total as f64 / 1024.0 / 1024.0
            )
        });
        let ac_online =
            read_u32(&self.paths.sys_class.join("power_supply/AC0/online")).map(|value| value == 1);
        let battery = self.battery_state();
        let displays = self.displays();
        let display_modes = if self.env.is_x11() && self.env.display.is_some() {
            self.runner
                .run_ok(
                    &self.tools.xrandr.to_string_lossy(),
                    &["--current"],
                    CMD_TIMEOUT,
                )
                .map(|report| {
                    parse_display_modes(&report)
                        .into_iter()
                        .map(|(name, mode, rate)| {
                            format!("{name}  {mode}  {} Hz", format_rate(rate))
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let jl = firmware_path(&self.paths);
        let oem_event = jl
            .as_ref()
            .and_then(|folder| read_trim(&folder.join("oem_event")))
            .and_then(|text| parse_oem_event(&text));
        let oem_registers = jl
            .as_ref()
            .and_then(|folder| read_trim(&folder.join("oem_registers")));
        let cooling_registers = jl
            .as_ref()
            .and_then(|folder| read_trim(&folder.join("cooling_registers")));
        let board_temps = match &jl {
            Some(folder) => [
                read_f64(&folder.join("temp1_input"))
                    .map(|value| value / 1000.0)
                    .filter(|value| valid_temp(*value)),
                read_f64(&folder.join("temp2_input"))
                    .map(|value| value / 1000.0)
                    .filter(|value| valid_temp(*value)),
            ],
            None => [None, None],
        };
        SystemState {
            vendor: dmi("sys_vendor"),
            product: dmi("product_name"),
            family: dmi("product_family"),
            board: dmi("board_name"),
            bios: dmi("bios_version"),
            ec: dmi("ec_firmware_release"),
            kernel: read_trim(&self.paths.kernel_release).unwrap_or_default(),
            cpu_model: cpu_model(&cpuinfo),
            memory,
            ac_online,
            battery,
            displays,
            display_modes,
            oem_event,
            oem_registers,
            cooling_registers,
            board_temps,
        }
    }

    fn battery_state(&self) -> BatteryState {
        let battery = self.paths.sys_class.join("power_supply/BAT0");
        let capacity = read_u32(&battery.join("capacity"));
        let status = read_trim(&battery.join("status"));
        let status_label = match status.as_deref() {
            Some("Charging") => "正在充电",
            Some("Not charging") => "未充电",
            Some("Full") => "已充满",
            Some("Discharging") => "放电中",
            _ => "暂无数据",
        }
        .to_string();
        let present = capacity.is_some() || status.is_some();
        let power_w = if matches!(status.as_deref(), Some("Charging" | "Discharging")) {
            let micro_watts = read_u64(&battery.join("power_now")).or_else(|| {
                let volts = read_u64(&battery.join("voltage_now"))?;
                let amps = read_u64(&battery.join("current_now"))?;
                Some(volts.saturating_mul(amps) / 1_000_000)
            });
            micro_watts.map(|value| value as f64 / 1_000_000.0)
        } else {
            None
        };
        let health_percent = ["charge", "energy"].iter().find_map(|prefix| {
            let full = read_u64(&battery.join(format!("{prefix}_full")))?;
            let design = read_u64(&battery.join(format!("{prefix}_full_design")))?;
            if full > 0 && design > 0 {
                Some(100.0 * full as f64 / design as f64)
            } else {
                None
            }
        });
        BatteryState {
            present,
            capacity,
            status,
            status_label,
            power_w,
            health_percent,
        }
    }

    fn displays(&self) -> Vec<String> {
        let mut displays = Vec::new();
        let Ok(entries) = fs::read_dir(&self.paths.drm) else {
            return displays;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for card in &names {
            let Some(rest) = card.strip_prefix("card") else {
                continue;
            };
            if rest.is_empty() || !rest.chars().all(|ch| ch.is_ascii_digit()) {
                continue;
            }
            let device = self.paths.drm.join(card).join("device");
            if !device.is_dir() {
                continue;
            }
            let vendor = read_trim(&device.join("vendor")).unwrap_or_default();
            if read_trim(&device.join("power/runtime_status")).as_deref() == Some("suspended") {
                continue;
            }
            let gpu_label = match vendor.as_str() {
                "0x10de" => "NVIDIA".to_string(),
                "0x1002" => "AMD".to_string(),
                _ => card.clone(),
            };
            let prefix = format!("{card}-");
            for connector in &names {
                let Some(suffix) = connector.strip_prefix(&prefix) else {
                    continue;
                };
                let path = self.paths.drm.join(connector);
                if read_trim(&path.join("status")).as_deref() != Some("connected") {
                    continue;
                }
                let label = if suffix.starts_with("eDP") {
                    "内屏".to_string()
                } else {
                    suffix.to_string()
                };
                displays.push(format!("{label} → {gpu_label}"));
            }
        }
        displays
    }

    pub fn extras_state(&self) -> ExtrasState {
        let (rules, login_brightness) = extras::load_settings(&self.paths.extras_config);
        ExtrasState {
            config_path: self.paths.extras_config.to_string_lossy().into_owned(),
            rules,
            login_brightness,
            x11: self.env.is_x11(),
            display: self.env.display.clone(),
        }
    }

    pub fn voice_ready(&self) -> bool {
        if !(self.tools.pipewire.is_file()
            && self.tools.systemd_run.is_file()
            && self.tools.pactl.is_file())
        {
            return false;
        }
        if self.paths.voice_conf.is_file() {
            return true;
        }
        ensure_voice_conf(&self.paths)
    }

    pub fn voice_active(&self) -> bool {
        self.runner
            .run_ok(
                &self.tools.systemctl.to_string_lossy(),
                &["--user", "is-active", VOICE_UNIT],
                CMD_TIMEOUT,
            )
            .as_deref()
            == Some("active")
    }

    pub fn voice_state(&self) -> VoiceState {
        let ready = self.voice_ready();
        VoiceState {
            ready,
            active: ready && self.voice_active(),
            unit: VOICE_UNIT,
            sink: VOICE_SINK,
        }
    }

    fn backlight(&self) -> Option<PathBuf> {
        let root = self.paths.sys_class.join("backlight");
        let entries = fs::read_dir(&root).ok()?;
        let mut lights: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        lights.sort();
        if lights.len() == 1 {
            return lights.into_iter().next();
        }
        let connected = gpu::internal_gpu_connectors(&self.paths);
        if connected.len() != 1 {
            return None;
        }
        let name = &connected[0].name;
        let connector = self.paths.sys_class.join("drm").join(name);
        let card = name.split_once("-eDP-").map(|(card, _)| card)?;
        let gpu_device = self.paths.sys_class.join("drm").join(card).join("device");
        let panel_path = fs::canonicalize(&connector).ok()?;
        let gpu_path = fs::canonicalize(&gpu_device).ok()?;
        let candidates: Vec<(PathBuf, PathBuf)> = lights
            .iter()
            .filter_map(|light| {
                fs::canonicalize(light)
                    .ok()
                    .map(|target| (light.clone(), target))
            })
            .collect();
        if candidates.len() != lights.len() {
            return None;
        }
        for parent in [&panel_path, &gpu_path] {
            let matches: Vec<&PathBuf> = candidates
                .iter()
                .filter(|(_, target)| target.ancestors().any(|item| item == parent))
                .map(|(light, _)| light)
                .collect();
            if !matches.is_empty() {
                return if matches.len() == 1 {
                    Some(matches[0].clone())
                } else {
                    None
                };
            }
        }
        None
    }

    fn keyboard_backlight(&self) -> Option<PathBuf> {
        keyboard_backlight_for(&self.paths)
    }

    pub fn camera_presence(&self) -> &'static str {
        camera_presence_for(&self.paths)
    }

    pub fn gpu_mux_info(&self) -> MuxInfo {
        gpu::mux_info(&self.paths, &self.tools, self.runner.as_ref())
    }

    pub fn gpu_apps(&self) -> GpuApps {
        gpu::gpu_apps(self.runner.as_ref(), &self.tools, &self.env)
    }

    pub fn gpu_check(&self) -> GpuCheck {
        gpu::gpu_check(self.runner.as_ref(), &self.tools)
    }

    pub fn extras_windows(&self) -> WindowsInfo {
        let x11 = self.env.is_x11();
        if !x11 {
            return WindowsInfo {
                available: false,
                x11,
                windows: Vec::new(),
                message: "应用联动需要 Cinnamon X11 会话。".to_string(),
            };
        }
        let windows = extras::open_windows(self.runner.as_ref(), &self.tools)
            .into_iter()
            .map(|(xid, title)| {
                let class = extras::read_class(self.runner.as_ref(), &self.tools, &xid);
                WindowInfo { xid, title, class }
            })
            .collect::<Vec<_>>();
        let message = if windows.is_empty() {
            "当前没有可读取的窗口。".to_string()
        } else {
            String::new()
        };
        WindowsInfo {
            available: true,
            x11,
            windows,
            message,
        }
    }

    pub fn stage_gpu_mode(&self, mode: &str, expected: &str) -> Result<ActionResult, ActionError> {
        if !matches!(mode, "hybrid" | "discrete")
            || expected.len() != 64
            || !expected
                .chars()
                .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
        {
            return Err(ActionError::BadRequest(
                "无效的预览。请重新打开显卡控制。".to_string(),
            ));
        }
        let _guard = self.begin_busy().ok_or(ActionError::Busy)?;
        let (ok, message) =
            gpu::stage_gpu_mode(self.privileged.as_ref(), &self.tools, mode, expected);
        if ok {
            let text = if message.is_empty() {
                "已保存，下次重启生效。".to_string()
            } else {
                format!("已保存，下次重启生效。{message}")
            };
            Ok(ActionResult::ok(text))
        } else {
            Ok(ActionResult::fail(if message.is_empty() {
                "未确认保存成功。".to_string()
            } else {
                format!("未确认保存成功：{message}")
            }))
        }
    }

    pub fn launch_gpu_app(
        &self,
        gpu_key: &str,
        app_id: Option<&str>,
        command: Option<&str>,
    ) -> Result<ActionResult, ActionError> {
        if !matches!(gpu_key, "amd" | "nvidia") {
            return Err(ActionError::BadRequest("无效的显卡选择。".to_string()));
        }
        let _guard = self.begin_busy().ok_or(ActionError::Busy)?;
        match gpu::launch_app_on_gpu(
            self.runner.as_ref(),
            &self.tools,
            &self.env,
            gpu_key,
            app_id,
            command,
        ) {
            Ok(message) => Ok(ActionResult::ok(message)),
            Err(message) => Ok(ActionResult::fail(message)),
        }
    }

    pub fn handle_action(&self, request: &ActionRequest) -> Result<ActionResult, ActionError> {
        let action = request.action.as_str();
        if !matches!(
            action,
            "set_linux_mode"
                | "set_firmware_mode"
                | "set_brightness"
                | "set_charge_threshold"
                | "set_keyboard_level"
                | "set_keyboard_color"
                | "set_keyboard_effect"
                | "set_camera_power"
                | "set_fn_lock"
                | "set_cpu_boost"
                | "set_cpu_limit"
                | "run_fan_test"
                | "toggle_firmware"
                | "set_voice_filter"
                | "open_settings"
                | "save_extras"
        ) {
            return Err(ActionError::BadRequest("未知操作。".to_string()));
        }
        let _guard = self.begin_busy().ok_or(ActionError::Busy)?;
        match action {
            "set_linux_mode" => self.action_set_linux_mode(&request.value),
            "set_firmware_mode" => self.action_set_firmware_mode(&request.value),
            "set_brightness" => self.action_set_brightness(&request.value),
            "set_charge_threshold" => self.action_set_charge_threshold(&request.value),
            "set_keyboard_level" => self.action_set_keyboard_level(&request.value),
            "set_keyboard_color" => self.action_set_keyboard_color(&request.value),
            "set_keyboard_effect" => self.action_set_keyboard_effect(&request.value),
            "set_camera_power" => self.action_set_camera_power(&request.value),
            "set_fn_lock" => self.action_set_fn_lock(&request.value),
            "set_cpu_boost" => self.action_set_cpu_boost(&request.value),
            "set_cpu_limit" => self.action_set_cpu_limit(&request.value),
            "run_fan_test" => self.action_run_fan_test(&request.value),
            "toggle_firmware" => self.action_toggle_firmware(),
            "set_voice_filter" => self.action_set_voice_filter(&request.value),
            "open_settings" => self.action_open_settings(&request.value),
            "save_extras" => self.action_save_extras(&request.value),
            _ => unreachable!("validated above"),
        }
    }

    fn action_set_linux_mode(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let mode = string_value(value)?;
        let label = match mode {
            "power-saver" => "节能",
            "balanced" => "均衡",
            "performance" => "性能",
            _ => {
                return Err(ActionError::BadRequest(
                    "无效的 Linux 电源模式。".to_string(),
                ))
            }
        };
        let _ = self.runner.run(
            &self.tools.powerprofilesctl,
            &["set", mode],
            None,
            CMD_TIMEOUT,
        );
        let current = self
            .runner
            .run_ok(&self.tools.powerprofilesctl, &["get"], CMD_TIMEOUT)
            .and_then(|output| {
                output
                    .lines()
                    .next()
                    .map(|line| line.trim().to_string())
                    .filter(|line| !line.is_empty())
            });
        if current.as_deref() == Some(mode) {
            Ok(ActionResult::ok(format!("Linux 电源模式已切换为{label}。")))
        } else {
            Ok(ActionResult::fail("模式切换未确认，请检查系统电源设置。"))
        }
    }

    fn action_set_firmware_mode(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let mode = string_value(value)?;
        let Some(label) = firmware_label(mode) else {
            return Err(ActionError::BadRequest("无效的固件档位。".to_string()));
        };
        if mode == "custom" {
            return Err(ActionError::BadRequest(
                "自定义档位不能从面板写入。".to_string(),
            ));
        }
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法切换档位。"));
        };
        let control = folder.join("firmware_mode");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("固件档位当前为只读。"));
        }
        let current = read_trim(&control).unwrap_or_default();
        if !matches!(current.as_str(), "office" | "balanced" | "turbo") {
            return Ok(ActionResult::fail("固件当前档位不支持从面板切换。"));
        }
        if let Err(error) = self.privileged.write(&control, &format!("{mode}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if read_trim(&control).as_deref() == Some(mode) {
            Ok(ActionResult::ok(format!("固件档位已切换为{label}。")))
        } else {
            Ok(ActionResult::fail("固件档位写入未确认。"))
        }
    }

    fn action_set_brightness(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let percent = integer_value(value)?;
        if !(10..=100).contains(&percent) {
            return Err(ActionError::BadRequest(
                "亮度必须在 10% 到 100% 之间。".to_string(),
            ));
        }
        let Some(light) = self.backlight() else {
            return Ok(ActionResult::fail("未找到可控的内屏背光。"));
        };
        let Some(maximum) = read_u64(&light.join("max_brightness")).filter(|value| *value > 0)
        else {
            return Ok(ActionResult::fail("无法读取背光范围。"));
        };
        let raw = (py_round(percent as f64 * maximum as f64 / 100.0) as u64).max(1);
        if logind_brightness(
            self.runner.as_ref(),
            &self.tools,
            &self.env,
            &light,
            "backlight",
            raw,
        ) {
            Ok(ActionResult::ok(format!("内屏亮度已设为 {percent}%。")))
        } else {
            Ok(ActionResult::fail("亮度写入未确认，请检查 logind 会话。"))
        }
    }

    fn action_set_charge_threshold(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let threshold = integer_value(value)?;
        if threshold != 0 && !(50..=100).contains(&threshold) {
            return Err(ActionError::BadRequest(
                "限充值必须为 0 或 50–100。".to_string(),
            ));
        }
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法设置限充。"));
        };
        let control = folder.join("charge_threshold");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("限充设置当前不可写。"));
        }
        if let Err(error) = self.privileged.write(&control, &format!("{threshold}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if read_u64(&control) == Some(threshold) {
            Ok(ActionResult::ok(if threshold == 0 {
                "已解除充电上限。".to_string()
            } else {
                format!("充电上限已设为 {threshold}%。")
            }))
        } else {
            Ok(ActionResult::fail("限充设置未确认，请检查固件状态。"))
        }
    }

    fn action_set_keyboard_level(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let level = integer_value(value)?;
        if level > 4 {
            return Err(ActionError::BadRequest(
                "键盘背光档位必须是 0 到 4。".to_string(),
            ));
        }
        let Some(light) = self.keyboard_backlight() else {
            return Ok(ActionResult::fail("键盘背光接口未启用。"));
        };
        if logind_brightness(
            self.runner.as_ref(),
            &self.tools,
            &self.env,
            &light,
            "leds",
            level,
        ) {
            return Ok(ActionResult::ok(format!("键盘背光已设为 {level} 档。")));
        }
        let control = light.join("brightness");
        if let Err(error) = self.privileged.write(&control, &format!("{level}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if read_u64(&control) == Some(level) {
            Ok(ActionResult::ok(format!("键盘背光已设为 {level} 档。")))
        } else {
            Ok(ActionResult::fail("键盘背光写入未确认。"))
        }
    }

    fn action_set_keyboard_color(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let rgb = rgb_value(value)?;
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法设置键盘颜色。"));
        };
        let control = folder.join("keyboard_rgb");
        if !attribute_writable(&control) || read_keyboard_color(&control).is_none() {
            return Ok(ActionResult::fail(
                "键盘颜色未确认：需要固件当前处于可读取的 RGB 状态。",
            ));
        }
        let request = format!("{} {} {}\n", rgb[0], rgb[1], rgb[2]);
        if let Err(error) = self.privileged.write(&control, &request) {
            return Ok(ActionResult::fail(error));
        }
        if read_keyboard_color(&control) == Some(rgb) {
            Ok(ActionResult::ok(format!(
                "键盘颜色已应用（{}）。",
                keyboard_color_hex(rgb)
            )))
        } else {
            Ok(ActionResult::fail(
                "键盘颜色未确认：需要固件当前处于可读取的 RGB 状态。",
            ))
        }
    }

    fn action_set_keyboard_effect(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let mode = string_value(value)?;
        let Some(label) = effect_label(mode) else {
            return Err(ActionError::BadRequest("无效的键盘灯效。".to_string()));
        };
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法切换灯效。"));
        };
        let control = folder.join("keyboard_effect");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("键盘灯效当前不可写。"));
        }
        if mode != "static" {
            let Some(light) = self.keyboard_backlight() else {
                return Ok(ActionResult::fail("键盘背光接口未启用，无法切换该灯效。"));
            };
            if read_u64(&light.join("brightness")).unwrap_or(0) == 0 {
                return Ok(ActionResult::fail("请先打开键盘背光，再切换该灯效。"));
            }
        }
        if let Err(error) = self.privileged.write(&control, &format!("{mode}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if read_trim(&control).as_deref() == Some(mode) {
            Ok(ActionResult::ok(format!("键盘灯效已切换为{label}。")))
        } else {
            Ok(ActionResult::fail("键盘灯效未确认。"))
        }
    }

    fn action_set_camera_power(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let state = integer_value(value)?;
        if state > 1 {
            return Err(ActionError::BadRequest("摄像头供电状态无效。".to_string()));
        }
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法控制摄像头供电。"));
        };
        let control = folder.join("webcam_power");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("摄像头供电当前不可写。"));
        }
        if let Err(error) = self.privileged.write(&control, &format!("{state}\n")) {
            return Ok(ActionResult::fail(error));
        }
        let target = if state == 1 { "video" } else { "absent" };
        for _ in 0..24 {
            if read_u64(&control) == Some(state) && self.camera_presence() == target {
                return Ok(ActionResult::ok(if state == 1 {
                    "摄像头供电已开启。"
                } else {
                    "摄像头供电已关闭。"
                }));
            }
            thread::sleep(Duration::from_millis(250));
        }
        Ok(ActionResult::fail("摄像头供电状态未确认。"))
    }

    fn action_set_fn_lock(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let state = integer_value(value)?;
        if state > 1 {
            return Err(ActionError::BadRequest("Fn 锁状态无效。".to_string()));
        }
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法控制 Fn 锁。"));
        };
        let control = folder.join("fn_lock");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("Fn 锁接口当前不可写。"));
        }
        if let Err(error) = self.privileged.write(&control, &format!("{state}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if read_u64(&control) == Some(state) {
            Ok(ActionResult::ok(
                "Fn 锁固件状态已回读，请用实体功能键确认翻转。",
            ))
        } else {
            Ok(ActionResult::fail("Fn 锁写入未确认。"))
        }
    }

    fn action_set_cpu_boost(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let state = integer_value(value)?;
        if state > 1 {
            return Err(ActionError::BadRequest("CPU 加速状态无效。".to_string()));
        }
        if self.cpu_boost_state().is_none() {
            return Ok(ActionResult::fail("CPU 加速状态不可用。"));
        }
        let boost = self.paths.cpufreq.join("boost");
        if let Err(error) = self.privileged.write(&boost, &format!("{state}\n")) {
            return Ok(ActionResult::fail(error));
        }
        if self.cpu_boost_state() == Some(state as u32) {
            Ok(ActionResult::ok(if state == 1 {
                "CPU 加速已开启。"
            } else {
                "CPU 加速已关闭。"
            }))
        } else {
            Ok(ActionResult::fail("CPU 加速状态未确认。"))
        }
    }

    fn action_set_cpu_limit(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let raw = string_value(value)?;
        if !cpu_limit::validate_value(raw) {
            return Err(ActionError::BadRequest(
                "请输入 kHz 上限，或用 default 恢复硬件上限。".to_string(),
            ));
        }
        let output = self
            .privileged
            .run(&self.helper_path, &["--apply-cpu-limit", raw], false);
        if output.ok {
            let message = output.stdout.trim();
            Ok(ActionResult::ok(if message.is_empty() {
                "CPU 频率上限已应用并回读确认。".to_string()
            } else {
                message.to_string()
            }))
        } else {
            Ok(ActionResult::fail(command_failure(
                &output,
                "未获授权或写入失败。",
            )))
        }
    }

    fn action_run_fan_test(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let duration = integer_value(value)?;
        if duration != 8 && duration != 30 {
            return Err(ActionError::BadRequest(
                "风扇测试时长只能是 8 秒或 30 秒。".to_string(),
            ));
        }
        let Some(folder) = firmware_path(&self.paths) else {
            return Ok(ActionResult::fail("固件未连接，无法运行风扇测试。"));
        };
        if read_trim(&folder.join("firmware_mode")).as_deref() != Some("balanced") {
            return Ok(ActionResult::fail("风扇测试需要固件处于均衡档。"));
        }
        if read_u32(&self.paths.sys_class.join("power_supply/AC0/online")) != Some(1) {
            return Ok(ActionResult::fail("风扇测试需要连接外接电源。"));
        }
        let version = read_trim(&self.paths.module_version);
        if duration == 30 && !matches!(version.as_deref(), Some("0.11" | "0.12" | "0.13")) {
            return Ok(ActionResult::fail("当前模块版本不支持 30 秒强冷。"));
        }
        let control = folder.join("fan_boost_test");
        if !attribute_writable(&control) {
            return Ok(ActionResult::fail("风扇测试接口当前不可写。"));
        }
        let request = if duration == 30 { "30\n" } else { "1\n" };
        if let Err(error) = self.privileged.write(&control, request) {
            return Ok(ActionResult::fail(error));
        }
        let Some(text) = read_trim(&control) else {
            return Ok(ActionResult::fail("无法读取风扇测试结果。"));
        };
        match parse_fan_test(&text) {
            Some((base1, base2, peak1, peak2)) if peak1 >= base1 + 500 && peak2 >= base2 + 500 => {
                Ok(ActionResult::ok("两路转速均有上升，已确认退出强冷。"))
            }
            _ => Ok(ActionResult::fail("风扇测试未确认两路转速上升。")),
        }
    }

    fn action_toggle_firmware(&self) -> Result<ActionResult, ActionError> {
        if firmware_path(&self.paths).is_some() {
            let output = self
                .privileged
                .run(&self.tools.modprobe, &["-r", "jiaolong_ro"], false);
            if output.ok && firmware_path(&self.paths).is_none() {
                return Ok(ActionResult::ok("固件已断开。"));
            }
            return Ok(ActionResult::fail(command_failure(
                &output,
                "断开固件失败。",
            )));
        }
        if !self.driver_available() {
            return Ok(ActionResult::fail("未找到 jiaolong_ro 驱动模块。"));
        }
        let version = self
            .runner
            .run_ok(
                &self.tools.modinfo.to_string_lossy(),
                &["-F", "version", "jiaolong_ro"],
                CMD_TIMEOUT,
            )
            .filter(|text| !text.is_empty());
        let options = module_options(version.as_deref());
        let mut args = vec!["jiaolong_ro"];
        args.extend(options);
        let output = self.privileged.run(&self.tools.modprobe, &args, false);
        if output.ok && firmware_path(&self.paths).is_some() {
            return Ok(ActionResult::ok("固件已连接。"));
        }
        Ok(ActionResult::fail(command_failure(
            &output,
            "连接固件失败。",
        )))
    }

    fn action_set_voice_filter(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let enabled = value
            .as_bool()
            .ok_or_else(|| ActionError::BadRequest("参数格式无效。".to_string()))?;
        if !self.voice_ready() {
            return Ok(ActionResult::fail("人声均衡组件未安装或配置文件缺失。"));
        }
        let active = self.voice_active();
        if !enabled {
            let stopped = self
                .runner
                .run_ok(
                    &self.tools.systemctl.to_string_lossy(),
                    &["--user", "stop", VOICE_UNIT],
                    CMD_TIMEOUT,
                )
                .is_some();
            if !active || stopped {
                Ok(ActionResult::ok("人声均衡已关闭。"))
            } else {
                Ok(ActionResult::fail("无法关闭人声均衡。"))
            }
        } else {
            if !active {
                let unit = format!("--unit={VOICE_UNIT}");
                let pipewire = self.tools.pipewire.to_string_lossy().into_owned();
                let conf = self.paths.voice_conf.to_string_lossy().into_owned();
                let started = self.runner.run_ok(
                    &self.tools.systemd_run.to_string_lossy(),
                    &["--user", "--collect", &unit, "--", &pipewire, "-c", &conf],
                    CMD_TIMEOUT,
                );
                if started.is_none() {
                    return Ok(ActionResult::fail("无法启动人声均衡服务。"));
                }
            }
            for _ in 0..15 {
                let sinks = self
                    .runner
                    .run_ok(
                        &self.tools.pactl.to_string_lossy(),
                        &["list", "short", "sinks"],
                        CMD_TIMEOUT,
                    )
                    .unwrap_or_default();
                if sinks
                    .lines()
                    .any(|line| line.split_whitespace().nth(1) == Some(VOICE_SINK))
                {
                    return Ok(ActionResult::ok("人声均衡已启用。"));
                }
                thread::sleep(Duration::from_millis(200));
            }
            let _ = self.runner.run(
                &self.tools.systemctl.to_string_lossy(),
                &["--user", "stop", VOICE_UNIT],
                None,
                CMD_TIMEOUT,
            );
            Ok(ActionResult::fail("人声均衡未在声音服务中出现。"))
        }
    }

    fn action_open_settings(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let page = string_value(value)?;
        let Some((_, label)) = CINNAMON_PANELS.iter().find(|(key, _)| *key == page) else {
            return Err(ActionError::BadRequest("无效的系统设置页面。".to_string()));
        };
        if gpu::open_settings(&self.tools, page) {
            Ok(ActionResult::ok(format!("已请求打开系统设置：{label}。")))
        } else {
            Ok(ActionResult::fail("无法打开系统设置。"))
        }
    }

    fn action_save_extras(&self, value: &Value) -> Result<ActionResult, ActionError> {
        let object = value
            .as_object()
            .ok_or_else(|| ActionError::BadRequest("参数格式无效。".to_string()))?;
        let mut rules = BTreeMap::new();
        if let Some(rules_value) = object.get("rules") {
            let entries = rules_value
                .as_object()
                .ok_or_else(|| ActionError::BadRequest("规则格式无效。".to_string()))?;
            if entries.len() > 256 {
                return Err(ActionError::BadRequest("规则数量过多。".to_string()));
            }
            for (key, item) in entries {
                let class = extras::window_class(key)
                    .ok_or_else(|| ActionError::BadRequest("窗口类别无效。".to_string()))?;
                let mode = item
                    .as_str()
                    .ok_or_else(|| ActionError::BadRequest("档位值无效。".to_string()))?;
                if !matches!(mode, "power-saver" | "performance") {
                    return Err(ActionError::BadRequest(
                        "档位只能是节能或性能。".to_string(),
                    ));
                }
                rules.insert(class, mode.to_string());
            }
        }
        let level = match object.get("login_brightness") {
            None | Some(Value::Null) => None,
            Some(item) => {
                let value = item
                    .as_u64()
                    .ok_or_else(|| ActionError::BadRequest("登录亮度无效。".to_string()))?;
                if value > 4 {
                    return Err(ActionError::BadRequest(
                        "登录亮度必须是 0 到 4。".to_string(),
                    ));
                }
                Some(value as u32)
            }
        };
        if let Err(error) = extras::save_settings(&self.paths.extras_config, &rules, level) {
            return Ok(ActionResult::fail(error));
        }
        if self.env.is_x11() && !rules.is_empty() {
            let spawned = Command::new(&self.helper_path)
                .arg("--extras-daemon")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            match spawned {
                Ok(_) => Ok(ActionResult::ok("附加功能已保存，已请求启用应用联动。")),
                Err(error) => Ok(ActionResult::ok(format!(
                    "附加功能已保存，但未能启动应用联动：{error}"
                ))),
            }
        } else {
            Ok(ActionResult::ok("附加功能已保存。"))
        }
    }
}

fn string_value(value: &Value) -> Result<&str, ActionError> {
    value
        .as_str()
        .ok_or_else(|| ActionError::BadRequest("参数格式无效。".to_string()))
}

/// Locate the single-zone keyboard backlight LED if it matches the expected range.
pub fn keyboard_backlight_for(paths: &Paths) -> Option<PathBuf> {
    let light = paths.sys_class.join("leds/jiaolong::kbd_backlight");
    if read_u64(&light.join("max_brightness")) == Some(4) {
        Some(light)
    } else {
        None
    }
}

/// Scan USB devices for the built-in camera and its video node.
pub fn camera_presence_for(paths: &Paths) -> &'static str {
    let Ok(entries) = fs::read_dir(&paths.usb) else {
        return "absent";
    };
    let mut devices: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    devices.sort();
    let video_root = paths.sys_class.join("video4linux");
    let videos: Vec<PathBuf> = fs::read_dir(&video_root)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("video"))
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    for device in devices {
        if read_trim(&device.join("idVendor")).as_deref() != Some("2b7e")
            || read_trim(&device.join("idProduct")).as_deref() != Some("b651")
        {
            continue;
        }
        let Ok(camera) = fs::canonicalize(&device) else {
            return "usb";
        };
        let has_video = videos.iter().any(|node| {
            fs::canonicalize(node)
                .map(|resolved| resolved.ancestors().any(|parent| parent == camera))
                .unwrap_or(false)
        });
        return if has_video { "video" } else { "usb" };
    }
    "absent"
}

pub fn camera_status_label(presence: &str) -> &'static str {
    match presence {
        "video" => "已识别，可由应用调用",
        "usb" => "USB 已识别，暂无视频设备",
        _ => "当前未检测到内置摄像头",
    }
}

fn integer_value(value: &Value) -> Result<u64, ActionError> {
    value
        .as_u64()
        .ok_or_else(|| ActionError::BadRequest("参数格式无效。".to_string()))
}

fn rgb_value(value: &Value) -> Result<[u8; 3], ActionError> {
    let items = value
        .as_array()
        .ok_or_else(|| ActionError::BadRequest("请选择有效的键盘颜色。".to_string()))?;
    if items.len() != 3 {
        return Err(ActionError::BadRequest(
            "请选择有效的键盘颜色。".to_string(),
        ));
    }
    let mut rgb = [0u8; 3];
    for (index, item) in items.iter().enumerate() {
        let channel = item
            .as_u64()
            .ok_or_else(|| ActionError::BadRequest("请选择有效的键盘颜色。".to_string()))?;
        if channel > 50 {
            return Err(ActionError::BadRequest(
                "键盘颜色通道必须在 0 到 50 之间。".to_string(),
            ));
        }
        rgb[index] = channel as u8;
    }
    if rgb.iter().all(|value| *value == 0) {
        return Err(ActionError::BadRequest(
            "黑色请用背光 0 档关灯。".to_string(),
        ));
    }
    Ok(rgb)
}

fn command_failure(output: &crate::system::CmdOutput, fallback: &str) -> String {
    let stderr = output.stderr.trim();
    if !stderr.is_empty() {
        return stderr.to_string();
    }
    let stdout = output.stdout.trim();
    if !stdout.is_empty() {
        return stdout.to_string();
    }
    fallback.to_string()
}

fn format_rate(rate: f64) -> String {
    if (rate - rate.round()).abs() < 1e-9 {
        format!("{:.0}", rate.round())
    } else {
        format!("{rate}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fan_test_records() {
        assert_eq!(
            parse_fan_test("baseline 1800 1700 peak 5600 5000 boost-bit-reset 1"),
            Some((1800, 1700, 5600, 5000))
        );
        assert_eq!(
            parse_fan_test("baseline 0 0 peak 5615 5085 boost-bit-reset 0"),
            None
        );
        assert_eq!(parse_fan_test("not run"), None);
        assert_eq!(
            parse_fan_test("baseline 1 2 peak 3 4 boost-bit-reset 1 extra"),
            None
        );
    }

    #[test]
    fn computes_module_options_by_version() {
        assert_eq!(module_options(None), vec!["charge_control=1"]);
        assert_eq!(module_options(Some("0.3")), vec!["charge_control=1"]);
        assert_eq!(
            module_options(Some("0.4")),
            vec!["charge_control=1", "profile_control=1"]
        );
        assert_eq!(
            module_options(Some("0.10")),
            vec![
                "charge_control=1",
                "profile_control=1",
                "fan_test=1",
                "keyboard_control=1",
                "wmi_monitor=1",
                "rgb_control=1",
                "rgb_effect_control=1",
                "camera_control=1",
            ]
        );
        assert_eq!(
            module_options(Some("0.13")),
            vec![
                "charge_control=1",
                "profile_control=1",
                "fan_test=1",
                "keyboard_control=1",
                "wmi_monitor=1",
                "rgb_control=1",
                "rgb_effect_control=1",
                "camera_control=1",
                "fn_lock_control=1",
            ]
        );
    }

    #[test]
    fn scales_keyboard_colors_like_python() {
        assert_eq!(keyboard_color_hex([0, 50, 50]), "#00FFFF");
        assert_eq!(keyboard_color_hex([50, 0, 0]), "#FF0000");
        assert_eq!(keyboard_color_hex([5, 15, 25]), "#1A4C80");
        assert_eq!(parse_hex_color("#00FFFF").unwrap(), [0, 50, 50]);
        assert_eq!(parse_hex_color("#FF0000").unwrap(), [50, 0, 0]);
        assert!(parse_hex_color("#000000").is_err());
        assert!(parse_hex_color("00FFFF").is_err());
        assert!(parse_hex_color("#GGGGGG").is_err());
    }

    #[test]
    fn rounds_like_python() {
        assert_eq!(py_round(25.5), 26.0);
        assert_eq!(py_round(76.5), 76.0);
        assert_eq!(py_round(127.5), 128.0);
        assert_eq!(py_round(2.5), 2.0);
        assert_eq!(py_round(3.5), 4.0);
    }
}
