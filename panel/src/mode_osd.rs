use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::system::{firmware_path, read_trim, CommandRunner, Paths, Tools};

const OSD_MODES: [(&str, &str, &str); 4] = [
    ("office", "节能模式", "power-profile-power-saver-symbolic"),
    ("balanced", "平衡模式", "power-profile-balanced-symbolic"),
    ("turbo", "性能模式", "power-profile-performance-symbolic"),
    ("custom", "自定义模式", "preferences-system-symbolic"),
];

fn osd_style(mode: &str) -> Option<(&'static str, &'static str)> {
    OSD_MODES
        .iter()
        .find(|(key, _, _)| *key == mode)
        .map(|(_, label, icon)| (*label, *icon))
}

fn is_mode(mode: &str) -> bool {
    OSD_MODES.iter().any(|(key, _, _)| *key == mode)
}

/// Parse the raw `oem_event` attribute as `<sequence> 0x<8 lowercase hex>`.
fn parse_event(text: &str) -> Option<(u64, u32)> {
    let (count, event) = text.split_once(' ')?;
    if count.is_empty() || !count.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if event.len() != 10
        || !event.starts_with("0x")
        || !event[2..]
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return None;
    }
    let sequence = count.parse::<u64>().ok()?;
    let code = u32::from_str_radix(&event[2..], 16).ok()?;
    Some((sequence, code))
}

fn read_live_mode(folder: &Path) -> Option<String> {
    let text = read_trim(&folder.join("oem_registers"))?;
    let mut reg_0727: Option<u8> = None;
    let mut reg_0751: Option<u8> = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(value) = parts.next() else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }
        if value.len() != 2
            || !value
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        {
            continue;
        }
        let Ok(parsed) = u8::from_str_radix(value, 16) else {
            continue;
        };
        match key {
            "0727" => reg_0727 = Some(parsed),
            "0751" => reg_0751 = Some(parsed),
            _ => {}
        }
    }
    let flags = reg_0727?;
    let mode = reg_0751?;
    if flags & 0x40 != 0 {
        return Some("custom".to_string());
    }
    match mode & 0x90 {
        0x80 => Some("office".to_string()),
        0 => Some("balanced".to_string()),
        0x10 => Some("turbo".to_string()),
        _ => None,
    }
}

/// Port of the Python panel's `ModeMonitor`: debounce OEM key events, fall back to
/// uncached diagnostic registers, and suppress duplicate or stale readings.
pub struct ModeMonitor {
    folder: Option<PathBuf>,
    sequence: Option<u64>,
    mode: Option<String>,
    pending: Option<f64>,
    ignore_cached_until: f64,
}

impl ModeMonitor {
    pub fn new() -> Self {
        Self {
            folder: None,
            sequence: None,
            mode: None,
            pending: None,
            ignore_cached_until: 0.0,
        }
    }

    pub fn update(&mut self, folder: Option<&Path>, now: f64, fast: bool) -> Option<String> {
        if folder != self.folder.as_deref() || folder.is_none() {
            self.folder = folder.map(Path::to_path_buf);
            self.sequence = None;
            self.mode = None;
            self.pending = None;
            self.ignore_cached_until = 0.0;
        }
        let folder = folder?;

        let event_text = read_trim(&folder.join("oem_event")).unwrap_or_default();
        if let Some((sequence, code)) = parse_event(&event_text) {
            if let Some(previous) = self.sequence {
                if sequence < previous {
                    self.mode = None;
                    self.pending = None;
                } else if sequence > previous && code == 0xb0 {
                    self.pending = Some(now + if fast { 0.4 } else { 0.1 });
                }
            }
            self.sequence = Some(sequence);
        } else if self.sequence.is_some() {
            self.sequence = None;
            self.mode = None;
            self.pending = None;
            self.ignore_cached_until = 0.0;
        }

        let mode = read_trim(&folder.join("firmware_mode")).unwrap_or_default();
        if Some(mode.as_str()) == self.mode.as_deref() {
            self.ignore_cached_until = 0.0;
        }
        if is_mode(&mode)
            && self.mode.is_some()
            && self.mode.as_deref() != Some(mode.as_str())
            && now >= self.ignore_cached_until
        {
            self.mode = Some(mode.clone());
            self.pending = None;
            return Some(mode);
        }
        if let Some(pending) = self.pending {
            if now >= pending {
                let live = if fast {
                    Some(mode.clone())
                } else {
                    read_live_mode(folder)
                };
                if let Some(live) = live {
                    if is_mode(&live) {
                        self.pending = None;
                        if !fast && live != mode {
                            self.ignore_cached_until = now + 2.0;
                        }
                        self.mode = Some(live.clone());
                        return Some(live);
                    }
                }
                if now >= pending + 1.0 {
                    self.pending = None;
                }
            }
        }
        if self.mode.is_none() && is_mode(&mode) {
            self.mode = Some(mode);
        }
        None
    }
}

impl Default for ModeMonitor {
    fn default() -> Self {
        Self::new()
    }
}

fn show_osd(runner: &dyn CommandRunner, tools: &Tools, mode: &str) -> bool {
    let Some((label, icon)) = osd_style(mode) else {
        return false;
    };
    let result = runner.run(
        &tools.busctl.to_string_lossy(),
        &[
            "--user",
            "call",
            "org.Cinnamon",
            "/org/Cinnamon",
            "org.Cinnamon",
            "ShowOSD",
            "a{sv}",
            "3",
            "icon",
            "s",
            icon,
            "label",
            "s",
            label,
            "timeout",
            "i",
            "1500",
        ],
        None,
        Duration::from_secs(1),
    );
    if !result.ok {
        eprintln!("无法显示模式提示：{}", result.stderr.trim());
    }
    result.ok
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop_handler(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// Watch firmware mode changes and show Cinnamon's native OSD.
pub fn run_daemon(
    paths: &Paths,
    tools: &Tools,
    runner: &dyn CommandRunner,
    tick: Duration,
    max_ticks: Option<u64>,
) -> i32 {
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
    let start = Instant::now();
    let mut monitor = ModeMonitor::new();
    let mut ticks = 0u64;
    while !STOP.load(Ordering::SeqCst) {
        let folder = firmware_path(paths);
        let fast = read_trim(&paths.module_version).as_deref() == Some("0.13");
        let now = start.elapsed().as_secs_f64();
        if let Some(mode) = monitor.update(folder.as_deref(), now, fast) {
            show_osd(runner, tools, &mode);
        }
        ticks += 1;
        if let Some(max) = max_ticks {
            if ticks >= max {
                break;
            }
        }
        thread::sleep(tick);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::system::CmdOutput;

    struct TempFolder {
        path: PathBuf,
    }

    impl TempFolder {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "jiaolong-mode-osd-{tag}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.path.join(name), text).unwrap();
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn mode_monitor_matches_python_scenarios() {
        let folder = TempFolder::new("monitor");
        folder.write("oem_event", "1 0x000000b0");
        folder.write("firmware_mode", "balanced");
        folder.write("oem_registers", "0727 00\n0751 20\n");
        let mut monitor = ModeMonitor::new();
        assert_eq!(monitor.update(Some(&folder.path), 1.0, false), None);
        folder.write("oem_event", "2 0x0000003b");
        assert_eq!(monitor.update(Some(&folder.path), 2.0, false), None);
        folder.write("oem_event", "3 0x000000b0");
        assert_eq!(monitor.update(Some(&folder.path), 3.0, false), None);
        folder.write("oem_registers", "0727 00\n0751 30\n");
        assert_eq!(
            monitor.update(Some(&folder.path), 3.25, false).as_deref(),
            Some("turbo")
        );
        assert_eq!(monitor.update(Some(&folder.path), 3.5, false), None);
        folder.write("firmware_mode", "turbo");
        assert_eq!(monitor.update(Some(&folder.path), 3.75, false), None);
        folder.write("firmware_mode", "office");
        folder.write("oem_registers", "0727 00\n0751 a0\n");
        assert_eq!(
            monitor.update(Some(&folder.path), 4.0, false).as_deref(),
            Some("office")
        );
        folder.write("firmware_mode", "invalid");
        folder.write("oem_registers", "0727 unavailable\n0751 30\n");
        assert_eq!(monitor.update(Some(&folder.path), 5.0, true), None);
        folder.write("firmware_mode", "turbo");
        assert_eq!(
            monitor.update(Some(&folder.path), 5.125, true).as_deref(),
            Some("turbo")
        );
        assert_eq!(monitor.update(None, 6.0, false), None);
        folder.write("oem_event", "0 0x00000000");
        folder.write("oem_registers", "0727 00\n0751 30\n");
        assert_eq!(monitor.update(Some(&folder.path), 7.0, false), None);
    }

    #[test]
    fn parses_events_and_live_registers() {
        assert_eq!(parse_event("3 0x000000b0"), Some((3, 0xb0)));
        assert_eq!(parse_event("0 0x00000000"), Some((0, 0)));
        assert_eq!(parse_event("3 0x000000B0"), None);
        assert_eq!(parse_event("3 0x000000b"), None);
        assert_eq!(parse_event("x 0x000000b0"), None);
        let folder = TempFolder::new("regs");
        folder.write("oem_registers", "0727 40\n0751 20\n");
        assert_eq!(read_live_mode(&folder.path).as_deref(), Some("custom"));
        folder.write("oem_registers", "0727 00\n0751 80\n");
        assert_eq!(read_live_mode(&folder.path).as_deref(), Some("office"));
        folder.write("oem_registers", "0727 00\n0751 10\n");
        assert_eq!(read_live_mode(&folder.path).as_deref(), Some("turbo"));
        folder.write("oem_registers", "0727 00\n0751 00\n");
        assert_eq!(read_live_mode(&folder.path).as_deref(), Some("balanced"));
        folder.write("oem_registers", "0727 00\n0751 90\n");
        assert_eq!(read_live_mode(&folder.path), None);
    }

    struct RecordingRunner {
        calls: Arc<Mutex<Vec<Vec<String>>>>,
        ok: bool,
    }

    impl CommandRunner for RecordingRunner {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            _input: Option<&str>,
            _timeout: Duration,
        ) -> CmdOutput {
            let mut call = vec![program.to_string()];
            call.extend(args.iter().map(|arg| arg.to_string()));
            self.calls.lock().unwrap().push(call);
            if self.ok {
                CmdOutput::success("")
            } else {
                CmdOutput::failed("dbus error")
            }
        }
    }

    #[test]
    fn shows_osd_through_cinnamon_dbus() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let runner = RecordingRunner {
            calls: Arc::clone(&calls),
            ok: true,
        };
        let tools = Tools::default();
        assert!(show_osd(&runner, &tools, "balanced"));
        let calls = calls.lock().unwrap();
        let call = &calls[0];
        assert_eq!(call[0], "/usr/bin/busctl");
        assert!(call.contains(&"ShowOSD".to_string()));
        assert!(call.contains(&"平衡模式".to_string()));
        assert!(call.contains(&"power-profile-balanced-symbolic".to_string()));
        assert!(call.contains(&"1500".to_string()));
        let failing = RecordingRunner {
            calls: Arc::new(Mutex::new(Vec::new())),
            ok: false,
        };
        assert!(!show_osd(&failing, &tools, "balanced"));
    }
}
