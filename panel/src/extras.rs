use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::logind::logind_brightness;
use crate::system::{read_trim, CommandRunner, Environment, Paths, Tools, CMD_TIMEOUT};

pub const PROFILES: [(&str, &str); 2] = [("power-saver", "节能"), ("performance", "性能")];
pub const APP_ID: &str = "io.github.jiaolonglab.AppProfiles";
const SERVICE: &str = "org.freedesktop.UPower.PowerProfiles";
const OBJECT: &str = "/org/freedesktop/UPower/PowerProfiles";

pub fn profile_label(mode: &str) -> Option<&'static str> {
    PROFILES
        .iter()
        .find(|(key, _)| *key == mode)
        .map(|(_, label)| *label)
}

pub fn window_class(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 128 {
        return None;
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return None;
    }
    Some(trimmed.to_lowercase())
}

pub fn load_settings(path: &Path) -> (BTreeMap<String, String>, Option<u32>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (BTreeMap::new(), None);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (BTreeMap::new(), None);
    };
    let Some(object) = value.as_object() else {
        return (BTreeMap::new(), None);
    };
    let mut rules = BTreeMap::new();
    if let Some(entries) = object.get("rules").and_then(Value::as_object) {
        for (key, value) in entries {
            let Some(name) = window_class(key) else {
                continue;
            };
            let Some(mode) = value.as_str() else {
                continue;
            };
            if profile_label(mode).is_some() {
                rules.insert(name, mode.to_string());
            }
        }
    }
    let level = object
        .get("login_brightness")
        .and_then(Value::as_u64)
        .filter(|level| *level <= 4)
        .map(|level| level as u32);
    (rules, level)
}

pub fn save_settings(
    path: &Path,
    rules: &BTreeMap<String, String>,
    level: Option<u32>,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "附加功能配置路径无效。".to_string())?;
    fs::create_dir_all(parent).map_err(|error| format!("无法创建配置目录：{error}"))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let stage = parent.join(format!(".extras-{}-{nanos}.tmp", std::process::id()));
    let payload = json!({
        "rules": rules,
        "login_brightness": level,
    });
    let mut text = serde_json::to_string_pretty(&payload)
        .map_err(|error| format!("无法序列化配置：{error}"))?;
    text.push('\n');
    let result = (|| -> Result<(), String> {
        fs::write(&stage, text).map_err(|error| format!("无法写入配置：{error}"))?;
        fs::rename(&stage, path).map_err(|error| format!("无法保存配置：{error}"))?;
        Ok(())
    })();
    let _ = fs::remove_file(&stage);
    result
}

pub fn read_class(runner: &dyn CommandRunner, tools: &Tools, xid: &str) -> String {
    if !valid_xid(xid) {
        return String::new();
    }
    let output = runner.run_ok(
        &tools.xprop.to_string_lossy(),
        &["-id", xid, "WM_CLASS"],
        Duration::from_secs(1),
    );
    output
        .and_then(|text| parse_wm_class(&text))
        .and_then(|value| window_class(&value))
        .unwrap_or_default()
}

fn valid_xid(xid: &str) -> bool {
    let Some(rest) = xid.strip_prefix("0x") else {
        return false;
    };
    if rest.is_empty() || rest.len() > 8 || !rest.chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    u64::from_str_radix(rest, 16)
        .map(|value| value != 0)
        .unwrap_or(false)
}

fn parse_wm_class(text: &str) -> Option<String> {
    let line = text.trim();
    let rest = line.strip_prefix("WM_CLASS(STRING) = ")?;
    let mut strings = Vec::new();
    let mut chars = rest.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut value = String::new();
        loop {
            match chars.next() {
                Some('"') => break,
                Some('\\') => {
                    if let Some(next) = chars.next() {
                        value.push(next);
                    }
                }
                Some(other) => value.push(other),
                None => return None,
            }
        }
        strings.push(value);
    }
    if strings.len() == 2 {
        Some(strings.remove(1))
    } else {
        None
    }
}

pub fn active_class(runner: &dyn CommandRunner, tools: &Tools) -> String {
    let Some(output) = runner.run_ok(
        &tools.xprop.to_string_lossy(),
        &["-root", "_NET_ACTIVE_WINDOW"],
        Duration::from_secs(1),
    ) else {
        return String::new();
    };
    let line = output.trim();
    let Some(xid) = line.strip_prefix("_NET_ACTIVE_WINDOW(WINDOW): window id # ") else {
        return String::new();
    };
    if !valid_xid(xid.trim()) {
        return String::new();
    }
    read_class(runner, tools, xid.trim())
}

pub fn open_windows(runner: &dyn CommandRunner, tools: &Tools) -> Vec<(String, String)> {
    let Some(output) = runner.run_ok(
        &tools.wmctrl.to_string_lossy(),
        &["-l"],
        Duration::from_secs(1),
    ) else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    for line in output.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 4 && fields[1] != "-1" {
            let title = fields[3..].join(" ");
            windows.push((fields[0].to_string(), title));
        }
    }
    windows
}

pub type HoldFn<'a> = Box<dyn FnMut(&str, &str) -> Option<u32> + Send + 'a>;
pub type ReleaseFn<'a> = Box<dyn FnMut(u32) + Send + 'a>;

pub struct FocusProfiles<'a> {
    hold: HoldFn<'a>,
    release: ReleaseFn<'a>,
    pending: Option<(String, String)>,
    current: Option<(String, String)>,
    cookie: Option<u32>,
}

impl<'a> FocusProfiles<'a> {
    pub fn new(hold: HoldFn<'a>, release: ReleaseFn<'a>) -> Self {
        Self {
            hold,
            release,
            pending: None,
            current: None,
            cookie: None,
        }
    }

    pub fn released(&mut self, cookie: u32) {
        if cookie == self.cookie.unwrap_or(u32::MAX) {
            self.cookie = None;
        }
    }

    pub fn clear(&mut self) {
        if let Some(cookie) = self.cookie.take() {
            (self.release)(cookie);
        }
        self.current = None;
        self.pending = None;
    }

    pub fn update(&mut self, application: &str, rules: &BTreeMap<String, String>) {
        let mode = rules.get(application).cloned();
        let target = mode.map(|mode| (application.to_string(), mode));
        if rules.is_empty() {
            self.clear();
        } else if target != self.pending {
            self.pending = target;
        } else if target != self.current {
            let target = self.pending.clone();
            self.clear();
            self.current = target.clone();
            self.pending = target;
            if let Some((app, mode)) = &self.current {
                self.cookie = (self.hold)(app, mode);
            }
        }
    }

    pub fn cookie(&self) -> Option<u32> {
        self.cookie
    }

    pub fn held(&self) -> Option<(String, String)> {
        self.cookie.and(self.current.clone())
    }
}

fn display_key(display: &str) -> String {
    let trimmed = display.strip_suffix(".0").unwrap_or(display);
    trimmed
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-') {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn screen_unlocked(runner: &dyn CommandRunner, tools: &Tools) -> bool {
    let Some(output) = runner.run_ok(
        &tools.busctl.to_string_lossy(),
        &[
            "--user",
            "call",
            "org.cinnamon.ScreenSaver",
            "/org/cinnamon/ScreenSaver",
            "org.cinnamon.ScreenSaver",
            "GetActive",
        ],
        Duration::from_secs(1),
    ) else {
        return false;
    };
    let value = output.trim();
    value == "b false"
}

fn hold_profile(
    runner: &dyn CommandRunner,
    tools: &Tools,
    application: &str,
    mode: &str,
) -> Option<u32> {
    let reason = format!("Foreground application {application}");
    let output = runner.run_ok(
        &tools.busctl.to_string_lossy(),
        &[
            "--system",
            "call",
            SERVICE,
            OBJECT,
            SERVICE,
            "HoldProfile",
            "sss",
            mode,
            &reason,
            APP_ID,
        ],
        Duration::from_millis(1500),
    )?;
    let value = output.trim().strip_prefix("u ")?;
    value.trim().parse::<u32>().ok()
}

fn release_profile(runner: &dyn CommandRunner, tools: &Tools, cookie: u32) {
    let cookie_text = cookie.to_string();
    let _ = runner.run(
        &tools.busctl.to_string_lossy(),
        &[
            "--system",
            "call",
            SERVICE,
            OBJECT,
            SERVICE,
            "ReleaseProfile",
            "u",
            &cookie_text,
        ],
        None,
        Duration::from_millis(1500),
    );
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop_handler(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// Desktop focus-profile daemon. `login` also restores the configured keyboard level.
pub fn run_daemon(
    paths: &Paths,
    tools: &Tools,
    env: &Environment,
    runner: &dyn CommandRunner,
    login: bool,
    tick: Duration,
    max_ticks: Option<u64>,
) -> i32 {
    let runtime = &paths.runtime_dir;
    if !runtime.is_dir() {
        return 1;
    }
    let display = env.display.clone().unwrap_or_default();
    let key = display_key(&display);
    let lock_path = runtime.join(format!("jiaolong-extras-{key}.lock"));
    let Ok(lock) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lock_path)
    else {
        return 1;
    };
    let locked = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if !locked {
        return 0;
    }

    let (rules, level) = load_settings(&paths.extras_config);
    if login {
        if let Some(level) = level {
            let light = paths.sys_class.join("leds/jiaolong::kbd_backlight");
            if read_trim(&light.join("max_brightness")).as_deref() == Some("4")
                && !logind_brightness(runner, tools, env, &light, "leds", level as u64)
            {
                eprintln!("无法恢复登录背光亮度。");
            }
        }
    }
    if rules.is_empty() || display.is_empty() || !env.is_x11() {
        return 0;
    }

    STOP.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(
            libc::SIGTERM,
            stop_handler as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGINT,
            stop_handler as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGHUP,
            stop_handler as *const () as libc::sighandler_t,
        );
    }

    let hold_runner = runner;
    let hold_tools = tools;
    let hold = Box::new(move |application: &str, mode: &str| {
        hold_profile(hold_runner, hold_tools, application, mode)
    });
    let release_runner = runner;
    let release_tools = tools;
    let release =
        Box::new(move |cookie: u32| release_profile(release_runner, release_tools, cookie));
    let mut profiles = FocusProfiles::new(hold, release);
    let mut failed_x11 = 0u32;
    let mut ticks = 0u64;
    while !STOP.load(Ordering::SeqCst) {
        let (rules, _) = load_settings(&paths.extras_config);
        let focused = if !rules.is_empty() && screen_unlocked(runner, tools) {
            active_class(runner, tools)
        } else {
            String::new()
        };
        if focused.is_empty()
            && runner
                .run_ok(
                    &tools.xprop.to_string_lossy(),
                    &["-root", "_NET_SUPPORTING_WM_CHECK"],
                    Duration::from_secs(1),
                )
                .is_none()
        {
            failed_x11 += 1;
            if failed_x11 >= 5 {
                break;
            }
        } else {
            failed_x11 = 0;
        }
        profiles.update(&focused, &rules);
        // PPD emits ProfileReleased on a manual switch; observe the active profile
        // so a manual override is respected until the focused app changes.
        if let Some((_, held_mode)) = profiles.held() {
            if let Some(active) = runner.run_ok(&tools.powerprofilesctl, &["get"], CMD_TIMEOUT) {
                if active.trim() != held_mode {
                    if let Some(cookie) = profiles.cookie() {
                        profiles.released(cookie);
                    }
                }
            }
        }
        ticks += 1;
        if let Some(max) = max_ticks {
            if ticks >= max {
                break;
            }
        }
        thread::sleep(tick);
    }
    profiles.clear();
    unsafe {
        libc::flock(lock.as_raw_fd(), libc::LOCK_UN);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn config_roundtrip_filters_invalid_entries() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jiaolong-extras-test-{}-{nanos}",
            std::process::id()
        ));
        let path = root.join("jiaolong-lab/extras.json");
        assert_eq!(load_settings(&path), (BTreeMap::new(), None));
        let mut rules = BTreeMap::new();
        rules.insert("FireFox".to_string(), "performance".to_string());
        rules.insert("nemo".to_string(), "power-saver".to_string());
        rules.insert("bad".to_string(), "balanced".to_string());
        save_settings(&path, &rules, Some(0)).unwrap();
        assert_eq!(
            load_settings(&path),
            (
                BTreeMap::from([
                    ("firefox".to_string(), "performance".to_string()),
                    ("nemo".to_string(), "power-saver".to_string()),
                ]),
                Some(0)
            )
        );
        fs::write(&path, "{\"rules\": [], \"login_brightness\": true}").unwrap();
        assert_eq!(load_settings(&path), (BTreeMap::new(), None));
        fs::write(&path, "{").unwrap();
        assert_eq!(load_settings(&path), (BTreeMap::new(), None));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn focus_profiles_debounces_overrides_and_releases() {
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let hold_events = Arc::clone(&events);
        let release_events = Arc::clone(&events);
        let mut focus = FocusProfiles::new(
            Box::new(move |app, mode| {
                let mut events = hold_events.lock().unwrap();
                events.push(format!("hold {app} {mode}"));
                Some(events.len() as u32)
            }),
            Box::new(move |cookie| {
                release_events
                    .lock()
                    .unwrap()
                    .push(format!("release {cookie}"));
            }),
        );
        let rules = BTreeMap::from([
            ("browser".to_string(), "power-saver".to_string()),
            ("game".to_string(), "performance".to_string()),
        ]);
        focus.update("game", &rules);
        focus.update("desktop", &rules);
        assert!(events.lock().unwrap().is_empty());
        for _ in 0..3 {
            focus.update("game", &rules);
        }
        assert_eq!(
            *events.lock().unwrap(),
            vec!["hold game performance".to_string()]
        );
        for _ in 0..2 {
            focus.update("browser", &rules);
        }
        {
            let events = events.lock().unwrap();
            assert_eq!(
                events[events.len() - 2..].to_vec(),
                vec![
                    "release 1".to_string(),
                    "hold browser power-saver".to_string()
                ]
            );
        }
        focus.released(3);
        for _ in 0..3 {
            focus.update("browser", &rules);
        }
        assert_eq!(events.lock().unwrap().len(), 3);
        for _ in 0..2 {
            focus.update("", &rules);
        }
        for _ in 0..2 {
            focus.update("browser", &rules);
        }
        assert_eq!(
            events.lock().unwrap().last().map(String::as_str),
            Some("hold browser power-saver")
        );
        focus.update("browser", &BTreeMap::new());
        assert_eq!(
            events.lock().unwrap().last().map(String::as_str),
            Some("release 4")
        );
    }

    #[test]
    fn parses_wm_class_and_xid() {
        assert!(valid_xid("0x31"));
        assert!(!valid_xid("0x0"));
        assert!(!valid_xid("--help"));
        assert_eq!(
            parse_wm_class("WM_CLASS(STRING) = \"my-instance\", \"Firefox\"").as_deref(),
            Some("Firefox")
        );
    }
}
