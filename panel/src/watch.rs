use std::ffi::CString;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::controls::{
    camera_presence_for, camera_status_label, firmware_label, keyboard_backlight_for,
};
use crate::system::{firmware_path, parse_oem_event, read_trim, read_u64, Paths};

/// Assess a single uninterrupted charging attempt from sampled power_supply state.
/// Mirrors the Python panel's `ChargeSession`.
pub struct ChargeSession {
    limit: u64,
    started: bool,
    stopped_at: Option<f64>,
    last_sample: Option<f64>,
}

impl ChargeSession {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            started: false,
            stopped_at: None,
            last_sample: None,
        }
    }

    pub fn observe(
        &mut self,
        now: f64,
        online: Option<u64>,
        limit: Option<u64>,
        capacity: Option<u64>,
        status: Option<&str>,
        current: Option<i64>,
    ) -> &'static str {
        if self.last_sample.is_some_and(|last| now - last > 35.0) {
            self.started = false;
            self.stopped_at = None;
        }
        self.last_sample = Some(now);
        if limit != Some(self.limit) {
            return "limit-changed";
        }
        if online != Some(1) || capacity.is_none() {
            self.started = false;
            self.stopped_at = None;
            return "waiting";
        }
        let capacity = capacity.unwrap();
        if capacity < self.limit
            && status == Some("Charging")
            && current.is_some_and(|value| value > 0)
        {
            self.started = true;
        }
        if !self.started {
            return "waiting";
        }
        if capacity > self.limit + 1 {
            return "above-limit";
        }
        if (capacity as i64 - self.limit as i64).abs() <= 1
            && matches!(status, Some("Not charging" | "Full"))
            && current == Some(0)
        {
            if self.stopped_at.is_none() {
                self.stopped_at = Some(now);
            }
            return if now - self.stopped_at.unwrap_or(now) >= 120.0 {
                "stopped"
            } else {
                "observing-stop"
            };
        }
        self.stopped_at = None;
        "charging"
    }
}

fn read_i64(path: &Path) -> Option<i64> {
    read_trim(path)?.parse::<i64>().ok()
}

fn format_time(format: &str) -> String {
    let Ok(format) = CString::new(format) else {
        return String::new();
    };
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return String::new();
        }
        let mut buffer = [0u8; 64];
        let len = libc::strftime(
            buffer.as_mut_ptr() as *mut libc::c_char,
            buffer.len(),
            format.as_ptr(),
            &tm,
        );
        String::from_utf8_lossy(&buffer[..len]).into_owned()
    }
}

fn opt_text<T: ToString>(value: Option<T>) -> String {
    value.map(|item| item.to_string()).unwrap_or_default()
}

/// Observe battery charging against the configured charge threshold.
/// Returns 0 when a stop at the threshold was confirmed, 1 otherwise, 2 for invalid state.
pub fn watch_charge(paths: &Paths, minutes: u64) -> i32 {
    let folder = firmware_path(paths);
    let limit = folder
        .as_ref()
        .and_then(|path| read_u64(&path.join("charge_threshold")))
        .filter(|value| (50..=99).contains(value));
    let Some(limit) = limit else {
        eprintln!("请先设定 50% 到 99% 的限充值。此命令只读取状态。");
        return 2;
    };
    let folder = folder.expect("limit requires firmware folder");
    let power = paths.sys_class.join("power_supply");
    let mut session = ChargeSession::new(limit);
    eprintln!("限充设为 {limit}%。请从低于该值的电量开始充电。最长观察 {minutes} 分钟。");
    println!("time,ac,limit_percent,capacity_percent,status,current_uA,result");
    let _ = io::stdout().flush();
    let start = Instant::now();
    let end = Duration::from_secs(minutes.saturating_mul(60));
    loop {
        let online = read_u64(&power.join("AC0/online"));
        let capacity = read_u64(&power.join("BAT0/capacity"));
        let status = read_trim(&power.join("BAT0/status"));
        let current = read_i64(&power.join("BAT0/current_now"));
        let current_limit = read_u64(&folder.join("charge_threshold"));
        let now = start.elapsed().as_secs_f64();
        let result = session.observe(
            now,
            online,
            current_limit,
            capacity,
            status.as_deref(),
            current,
        );
        println!(
            "{},{},{},{},{},{},{}",
            format_time("%FT%T%z"),
            opt_text(online),
            opt_text(current_limit),
            opt_text(capacity),
            status.unwrap_or_default(),
            opt_text(current),
            result
        );
        let _ = io::stdout().flush();
        if matches!(result, "stopped" | "above-limit" | "limit-changed") {
            return if result == "stopped" { 0 } else { 1 };
        }
        let elapsed = start.elapsed();
        if elapsed >= end {
            return 1;
        }
        let remaining = end.saturating_sub(elapsed);
        thread::sleep(remaining.min(Duration::from_secs(15)));
    }
}

static WATCH_STOP: AtomicBool = AtomicBool::new(false);

type WatchSample = (String, String, Option<u64>, Option<u64>, String);

extern "C" fn watch_stop_handler(_: libc::c_int) {
    WATCH_STOP.store(true, Ordering::SeqCst);
}

/// Observe firmware state only. Does not grab input devices or change settings.
pub fn watch_fn(paths: &Paths, duration: Duration) -> bool {
    let Some(folder) = firmware_path(paths) else {
        eprintln!("请先在控制面板连接固件。");
        return false;
    };
    if read_trim(&folder.join("oem_event")).is_none() {
        eprintln!("请先在控制面板连接固件。");
        return false;
    }
    WATCH_STOP.store(false, Ordering::SeqCst);
    unsafe {
        libc::signal(
            libc::SIGINT,
            watch_stop_handler as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            watch_stop_handler as *const () as libc::sighandler_t,
        );
    }
    println!(
        "{} 秒内逐个按背光 Fn、机身模式键或摄像头键，每次间隔至少两秒。Ctrl+C 可退出。",
        duration.as_secs()
    );
    let _ = io::stdout().flush();
    let start = Instant::now();
    let mut last: Option<WatchSample> = None;
    while start.elapsed() < duration && !WATCH_STOP.load(Ordering::SeqCst) {
        let light = keyboard_backlight_for(paths);
        let level = light
            .as_ref()
            .and_then(|path| read_u64(&path.join("brightness")));
        let notified = light
            .as_ref()
            .and_then(|path| read_u64(&path.join("brightness_hw_changed")));
        let Some(event) =
            read_trim(&folder.join("oem_event")).and_then(|text| parse_oem_event(&text))
        else {
            eprintln!("固件连接已断开。");
            return false;
        };
        let mode_raw = read_trim(&folder.join("firmware_mode")).unwrap_or_default();
        let mode = firmware_label(&mode_raw).unwrap_or("暂无数据").to_string();
        let camera = camera_status_label(camera_presence_for(paths)).to_string();
        let current = (event, mode, level, notified, camera);
        if last.as_ref() != Some(&current) {
            println!(
                "{} {} {} 背光 {} LED 通知 {} {}",
                format_time("%H:%M:%S"),
                current.0,
                current.1,
                current
                    .2
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "None".to_string()),
                current
                    .3
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "无".to_string()),
                current.4
            );
            let _ = io::stdout().flush();
            last = Some(current);
        }
        thread::sleep(Duration::from_millis(250));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_session_matches_python_scenarios() {
        let mut session = ChargeSession::new(80);
        for now in [0.0, 120.0, 240.0] {
            assert_eq!(
                session.observe(now, Some(1), Some(80), Some(100), Some("Full"), Some(0)),
                "waiting"
            );
        }
        assert_eq!(
            session.observe(
                300.0,
                Some(1),
                Some(80),
                Some(78),
                Some("Charging"),
                Some(1750000)
            ),
            "charging"
        );
        assert_eq!(
            session.observe(
                315.0,
                Some(1),
                Some(80),
                Some(80),
                Some("Not charging"),
                Some(0)
            ),
            "observing-stop"
        );
        for now in [330.0, 345.0, 360.0, 375.0, 390.0, 405.0, 420.0] {
            assert_eq!(
                session.observe(
                    now,
                    Some(1),
                    Some(80),
                    Some(80),
                    Some("Not charging"),
                    Some(0)
                ),
                "observing-stop"
            );
        }
        assert_eq!(
            session.observe(
                435.0,
                Some(1),
                Some(80),
                Some(80),
                Some("Not charging"),
                Some(0)
            ),
            "stopped"
        );
        assert_eq!(
            session.observe(
                475.0,
                Some(1),
                Some(80),
                Some(80),
                Some("Not charging"),
                Some(0)
            ),
            "waiting"
        );
        assert_eq!(
            session.observe(
                490.0,
                Some(0),
                Some(80),
                Some(80),
                Some("Discharging"),
                Some(1000000)
            ),
            "waiting"
        );
        assert_eq!(
            session.observe(
                505.0,
                Some(1),
                Some(80),
                Some(78),
                Some("Charging"),
                Some(1750000)
            ),
            "charging"
        );
        assert_eq!(
            session.observe(
                520.0,
                Some(1),
                Some(80),
                Some(82),
                Some("Charging"),
                Some(1750000)
            ),
            "above-limit"
        );
        assert_eq!(
            session.observe(
                535.0,
                Some(1),
                Some(85),
                Some(80),
                Some("Not charging"),
                Some(0)
            ),
            "limit-changed"
        );
    }

    #[test]
    fn formats_local_time() {
        let stamp = format_time("%FT%T%z");
        assert!(stamp.len() >= 19, "unexpected timestamp: {stamp:?}");
        assert!(stamp.contains('T'));
    }
}
