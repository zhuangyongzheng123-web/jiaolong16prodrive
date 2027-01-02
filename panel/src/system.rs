use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::model::{Card, FirmwareInfo, LinuxPowerInfo, ModeChoice, Snapshot};

pub const HISTORY_LEN: usize = 24;
const TEMP_MIN_PAD: f64 = 1.0;
const FAN_MIN_PAD: f64 = 100.0;
pub const READ_TIMEOUT: Duration = Duration::from_secs(2);
pub const CMD_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdOutput {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CmdOutput {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: None,
            stdout: String::new(),
            stderr: message.into(),
        }
    }

    pub fn success(stdout: impl Into<String>) -> Self {
        Self {
            ok: true,
            code: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn from_output(output: std::process::Output) -> Self {
        let code = output.status.code();
        Self {
            ok: output.status.success(),
            code,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

/// Runs external helpers. Injectable for tests so no real hardware or desktop is touched.
pub trait CommandRunner: Send + Sync {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        input: Option<&str>,
        timeout: Duration,
    ) -> CmdOutput;

    fn run_ok(&self, program: &str, args: &[&str], timeout: Duration) -> Option<String> {
        let output = self.run(program, args, None, timeout);
        if output.ok {
            Some(output.stdout.trim().to_string())
        } else {
            None
        }
    }
}

pub fn spawn_command(
    program: &str,
    args: &[&str],
    input: Option<&str>,
    timeout: Duration,
) -> CmdOutput {
    let seconds = timeout.as_secs().max(1);
    let mut command = Command::new("timeout");
    command
        .arg(format!("{seconds}s"))
        .arg(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return CmdOutput::failed(format!("无法执行 {program}：{error}"));
        }
    };
    if let Some(text) = input {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
    }
    match child.wait_with_output() {
        Ok(output) => CmdOutput::from_output(output),
        Err(error) => CmdOutput::failed(format!("等待 {program} 失败：{error}")),
    }
}

pub struct RealRunner;

impl CommandRunner for RealRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        input: Option<&str>,
        timeout: Duration,
    ) -> CmdOutput {
        spawn_command(program, args, input, timeout)
    }
}

impl<T: CommandRunner + ?Sized> CommandRunner for std::sync::Arc<T> {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        input: Option<&str>,
        timeout: Duration,
    ) -> CmdOutput {
        (**self).run(program, args, input, timeout)
    }
}

#[derive(Debug, Clone)]
pub struct Tools {
    pub pkexec: PathBuf,
    pub tee: PathBuf,
    pub modprobe: PathBuf,
    pub modinfo: PathBuf,
    pub busctl: PathBuf,
    pub xprop: PathBuf,
    pub wmctrl: PathBuf,
    pub xrandr: PathBuf,
    pub switcherooctl: PathBuf,
    pub systemctl: PathBuf,
    pub systemd_run: PathBuf,
    pub pactl: PathBuf,
    pub pipewire: PathBuf,
    pub cinnamon_settings: PathBuf,
    pub mux_helper: PathBuf,
    pub cpu_limit_lock: PathBuf,
    pub powerprofilesctl: String,
    pub nvidia_smi: String,
    pub glxinfo: String,
    pub vulkaninfo: String,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            pkexec: "/usr/bin/pkexec".into(),
            tee: "/usr/bin/tee".into(),
            modprobe: "/usr/sbin/modprobe".into(),
            modinfo: "/usr/sbin/modinfo".into(),
            busctl: "/usr/bin/busctl".into(),
            xprop: "/usr/bin/xprop".into(),
            wmctrl: "/usr/bin/wmctrl".into(),
            xrandr: "/usr/bin/xrandr".into(),
            switcherooctl: "/usr/bin/switcherooctl".into(),
            systemctl: "/usr/bin/systemctl".into(),
            systemd_run: "/usr/bin/systemd-run".into(),
            pactl: "/usr/bin/pactl".into(),
            pipewire: "/usr/bin/pipewire".into(),
            cinnamon_settings: "/usr/bin/cinnamon-settings".into(),
            mux_helper: "/usr/local/sbin/jiaolong-gpu-mode".into(),
            cpu_limit_lock: "/run/jiaolong-cpu-limit.lock".into(),
            powerprofilesctl: "powerprofilesctl".into(),
            nvidia_smi: "nvidia-smi".into(),
            glxinfo: "glxinfo".into(),
            vulkaninfo: "vulkaninfo".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub sys_class: PathBuf,
    pub hwmon: PathBuf,
    pub drm: PathBuf,
    pub cpu_root: PathBuf,
    pub cpufreq: PathBuf,
    pub cpuinfo: PathBuf,
    pub proc_stat: PathBuf,
    pub proc_meminfo: PathBuf,
    pub kernel_release: PathBuf,
    pub module_version: PathBuf,
    pub module_params: PathBuf,
    pub usb: PathBuf,
    pub dmi: PathBuf,
    pub efi_vars: PathBuf,
    pub extras_config: PathBuf,
    pub voice_conf: PathBuf,
    pub runtime_dir: PathBuf,
}

fn config_home() -> PathBuf {
    if let Some(value) = std::env::var_os("XDG_CONFIG_HOME") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config");
    }
    PathBuf::from("/tmp/jiaolong-config")
}

fn runtime_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    PathBuf::from("/tmp")
}

impl Paths {
    pub fn system() -> Self {
        let config = config_home();
        Self {
            sys_class: "/sys/class".into(),
            hwmon: "/sys/class/hwmon".into(),
            drm: "/sys/class/drm".into(),
            cpu_root: "/sys/devices/system/cpu".into(),
            cpufreq: "/sys/devices/system/cpu/cpufreq".into(),
            cpuinfo: "/proc/cpuinfo".into(),
            proc_stat: "/proc/stat".into(),
            proc_meminfo: "/proc/meminfo".into(),
            kernel_release: "/proc/sys/kernel/osrelease".into(),
            module_version: "/sys/module/jiaolong_ro/version".into(),
            module_params: "/sys/module/jiaolong_ro/parameters".into(),
            usb: "/sys/bus/usb/devices".into(),
            dmi: "/sys/class/dmi/id".into(),
            efi_vars: "/sys/firmware/efi/efivars".into(),
            extras_config: config.join("jiaolong-lab/extras.json"),
            voice_conf: config.join("jiaolong-lab/voice-filter.conf"),
            runtime_dir: runtime_dir(),
        }
    }
}

impl Default for Paths {
    fn default() -> Self {
        Self::system()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Environment {
    pub session_id: Option<String>,
    pub session_type: Option<String>,
    pub display: Option<String>,
    pub xdg_current_desktop: Option<String>,
}

impl Environment {
    pub fn from_env() -> Self {
        fn value(name: &str) -> Option<String> {
            std::env::var(name)
                .ok()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        }
        Self {
            session_id: value("XDG_SESSION_ID"),
            session_type: value("XDG_SESSION_TYPE"),
            display: value("DISPLAY"),
            xdg_current_desktop: value("XDG_CURRENT_DESKTOP"),
        }
    }

    pub fn is_x11(&self) -> bool {
        self.session_type.as_deref() == Some("x11")
    }
}

pub struct Sampler {
    paths: Paths,
    runner: Box<dyn CommandRunner>,
    seq: u64,
    prev_ticks: Option<(u64, u64)>,
    history: HashMap<&'static str, VecDeque<f64>>,
}

impl Sampler {
    pub fn new(paths: Paths, runner: Box<dyn CommandRunner>) -> Self {
        Self {
            paths,
            runner,
            seq: 0,
            prev_ticks: None,
            history: HashMap::new(),
        }
    }

    pub fn system() -> Self {
        Self::new(Paths::system(), Box::new(RealRunner))
    }

    pub fn snapshot(&mut self) -> Snapshot {
        let hwmon = read_hwmon(&self.paths);
        let drm_cards = find_drm_cards(&self.paths);
        let jl = hwmon.get("jiaolong_ro");

        let firmware_connected = jl.is_some();
        let firmware_mode = jl.and_then(|p| read_trim(&p.join("firmware_mode")));
        let firmware = FirmwareInfo {
            connected: firmware_connected,
            version: read_trim(&self.paths.module_version),
            mode: firmware_mode.clone(),
        };

        let cpu_temp = hwmon
            .get("k10temp")
            .and_then(|p| read_f64(&p.join("temp1_input")))
            .map(|v| v / 1000.0)
            .filter(|v| valid_temp(*v));
        let usage = fs::read_to_string(&self.paths.proc_stat)
            .ok()
            .and_then(|text| parse_proc_stat(&text))
            .and_then(|cur| {
                let result = cpu_usage(self.prev_ticks, cur);
                self.prev_ticks = Some(cur);
                result
            });
        let freq = cpu_average_ghz(&self.paths);
        let mut cpu_meta = Vec::new();
        if let Some(usage) = usage {
            cpu_meta.push(format!("负载 {:.0}%", usage));
        }
        if let Some(freq) = freq {
            cpu_meta.push(format!("{:.2} GHz", freq));
        }
        let cpu_meta = (!cpu_meta.is_empty()).then(|| cpu_meta.join(" · "));

        let cpuinfo = fs::read_to_string(&self.paths.cpuinfo).unwrap_or_default();
        let gpu = self
            .nvidia_gpu(&drm_cards)
            .or_else(|| igpu_gpu(&drm_cards, &hwmon, &cpuinfo));
        let (gpu_temp, gpu_meta) = match gpu {
            Some((temp, meta)) => (
                Some(temp).filter(|v| valid_temp(*v)),
                (!meta.is_empty()).then_some(meta),
            ),
            None => (None, None),
        };

        let fan1 = jl.and_then(|p| read_f64(&p.join("fan1_input")));
        let fan2 = jl.and_then(|p| read_f64(&p.join("fan2_input")));

        let ppd = self
            .runner
            .run_ok("powerprofilesctl", &["get"], CMD_TIMEOUT)
            .and_then(|out| out.lines().next().map(|line| line.trim().to_string()))
            .filter(|mode| !mode.is_empty() && !mode.chars().any(char::is_whitespace));
        let linux_power = LinuxPowerInfo {
            available: ppd.is_some(),
            mode: ppd.clone(),
        };

        let mut firmware_modes = vec![
            ModeChoice {
                key: "office".into(),
                label: "办公".into(),
            },
            ModeChoice {
                key: "balanced".into(),
                label: "均衡".into(),
            },
            ModeChoice {
                key: "turbo".into(),
                label: "狂暴".into(),
            },
        ];
        if firmware_mode.as_deref() == Some("custom") {
            firmware_modes.push(ModeChoice {
                key: "custom".into(),
                label: "自定义".into(),
            });
        }

        let mut linux_modes = vec![
            ModeChoice {
                key: "power-saver".into(),
                label: "节能".into(),
            },
            ModeChoice {
                key: "balanced".into(),
                label: "均衡".into(),
            },
            ModeChoice {
                key: "performance".into(),
                label: "性能".into(),
            },
        ];
        if let Some(mode) = &ppd {
            if !linux_modes.iter().any(|choice| choice.key == *mode) {
                linux_modes.push(ModeChoice {
                    key: mode.clone(),
                    label: mode.clone(),
                });
            }
        }

        let cards = vec![
            make_card(
                &mut self.history,
                CardSpec {
                    id: "cpu_temp",
                    label: "CPU 温度",
                    unit: "°C",
                    raw: cpu_temp,
                    meta: cpu_meta,
                    min_pad: TEMP_MIN_PAD,
                    format: format_temp,
                },
            ),
            make_card(
                &mut self.history,
                CardSpec {
                    id: "gpu_temp",
                    label: "GPU 温度",
                    unit: "°C",
                    raw: gpu_temp,
                    meta: gpu_meta,
                    min_pad: TEMP_MIN_PAD,
                    format: format_temp,
                },
            ),
            make_card(
                &mut self.history,
                CardSpec {
                    id: "fan1",
                    label: "风扇 1",
                    unit: "RPM",
                    raw: fan1,
                    meta: None,
                    min_pad: FAN_MIN_PAD,
                    format: format_fan,
                },
            ),
            make_card(
                &mut self.history,
                CardSpec {
                    id: "fan2",
                    label: "风扇 2",
                    unit: "RPM",
                    raw: fan2,
                    meta: None,
                    min_pad: FAN_MIN_PAD,
                    format: format_fan,
                },
            ),
        ];

        let mut missing: Vec<&str> = cards
            .iter()
            .filter(|card| card.value.is_none())
            .map(|card| card.label)
            .collect();
        if !linux_power.available {
            missing.push("Linux 电源模式");
        }
        if firmware_connected && firmware.mode.is_none() {
            missing.push("固件档位");
        }

        let (state, note) = if !firmware_connected {
            (
                "offline",
                "固件未连接，暂时无法读取风扇转速和固件档位。".to_string(),
            )
        } else if !missing.is_empty() {
            (
                "partial",
                format!("部分读数暂时不可用：{}。", missing.join("、")),
            )
        } else {
            ("normal", "固件档位与 Linux 电源模式独立生效。".to_string())
        };

        self.seq += 1;
        Snapshot {
            seq: self.seq,
            updated_at_ms: now_ms(),
            state,
            note,
            firmware,
            linux_power,
            cards,
            firmware_modes,
            linux_modes,
        }
    }

    fn nvidia_gpu(&self, cards: &[(String, PathBuf)]) -> Option<(f64, String)> {
        let (_, device) = cards
            .iter()
            .find(|(_, device)| read_trim(&device.join("vendor")).as_deref() == Some("0x10de"))?;
        if read_trim(&device.join("power/runtime_status")).as_deref() != Some("active") {
            return None;
        }
        let pci = fs::canonicalize(device)
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .filter(|name| name.contains(':') && name.contains('.'));

        let mut args: Vec<String> = Vec::new();
        if let Some(pci) = pci {
            args.push("-i".into());
            args.push(pci);
        }
        args.push(
            "--query-gpu=name,temperature.gpu,utilization.gpu,power.draw,memory.used,memory.total,enforced.power.limit"
                .into(),
        );
        args.push("--format=csv,noheader,nounits".into());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let csv = self
            .runner
            .run_ok(&self.paths_nvidia(), &refs, CMD_TIMEOUT)?;
        let line = csv.lines().find(|line| !line.trim().is_empty())?;
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() < 7 {
            return None;
        }
        let temp = fields[1]
            .parse::<f64>()
            .ok()
            .filter(|value| valid_temp(*value))?;

        let mut meta = Vec::new();
        let name = fields[0]
            .trim_start_matches("NVIDIA GeForce ")
            .trim_end_matches(" Laptop GPU")
            .trim();
        if !name.is_empty() && name != "[N/A]" {
            meta.push(name.to_string());
        }
        if let Ok(util) = fields[2].parse::<f64>() {
            meta.push(format!("{:.0}%", util));
        }
        if let Ok(power) = fields[3].parse::<f64>() {
            if power.is_finite() && power >= 0.0 {
                meta.push(format_power(power));
            }
        }
        Some((temp, meta.join(" · ")))
    }

    fn paths_nvidia(&self) -> String {
        // The overview uses the PATH-resolved nvidia-smi; keep tests keyed on the same name.
        "nvidia-smi".to_string()
    }
}

struct CardSpec {
    id: &'static str,
    label: &'static str,
    unit: &'static str,
    raw: Option<f64>,
    meta: Option<String>,
    min_pad: f64,
    format: fn(f64) -> String,
}

fn make_card(history: &mut HashMap<&'static str, VecDeque<f64>>, spec: CardSpec) -> Card {
    let CardSpec {
        id,
        label,
        unit,
        raw,
        meta,
        min_pad,
        format,
    } = spec;
    if let Some(value) = raw {
        let entries = history.entry(id).or_default();
        entries.push_back(value);
        while entries.len() > HISTORY_LEN {
            entries.pop_front();
        }
    } else {
        history.remove(id);
    }
    let series: Vec<f64> = history
        .get(id)
        .map(|entries| entries.iter().copied().collect())
        .unwrap_or_default();
    let domain = domain(&series, min_pad);
    Card {
        id,
        label,
        value: raw.map(format),
        unit,
        meta,
        series,
        domain,
    }
}

pub(crate) fn read_trim(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buffer = [0u8; 4096];
    // Sysfs attributes report a 4 KiB size and may block on a second read
    // until the driver has filled the buffer. Take one chunk only.
    let count = file.read(&mut buffer).ok()?;
    let text = String::from_utf8_lossy(&buffer[..count]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub(crate) fn read_bytes(path: &Path) -> Option<Vec<u8>> {
    fs::read(path).ok()
}

pub(crate) fn read_f64(path: &Path) -> Option<f64> {
    read_trim(path)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(crate) fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse::<u64>().ok()
}

pub(crate) fn read_u32(path: &Path) -> Option<u32> {
    read_trim(path)?.parse::<u32>().ok()
}

pub(crate) fn valid_temp(value: f64) -> bool {
    value > 0.0 && value <= 120.0
}

pub(crate) fn attribute_writable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o200 != 0)
        .unwrap_or(false)
}

pub(crate) fn read_hwmon(paths: &Paths) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    let Ok(entries) = fs::read_dir(&paths.hwmon) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = read_trim(&path.join("name")) {
            found.entry(name).or_insert(path);
        }
    }
    found
}

pub(crate) fn firmware_path(paths: &Paths) -> Option<PathBuf> {
    read_hwmon(paths).remove("jiaolong_ro")
}

pub(crate) fn find_drm_cards(paths: &Paths) -> Vec<(String, PathBuf)> {
    let mut cards = Vec::new();
    let Ok(entries) = fs::read_dir(&paths.drm) else {
        return cards;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("card") else {
            continue;
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let device = entry.path().join("device");
        if device.is_dir() {
            cards.push((name, device));
        }
    }
    cards.sort_by(|a, b| a.0.cmp(&b.0));
    cards
}

fn igpu_gpu(
    cards: &[(String, PathBuf)],
    hwmon: &HashMap<String, PathBuf>,
    cpuinfo: &str,
) -> Option<(f64, String)> {
    let temp = hwmon
        .get("amdgpu")
        .and_then(|path| read_f64(&path.join("temp1_input")))
        .map(|value| value / 1000.0)
        .filter(|value| valid_temp(*value))?;

    let mut meta = vec![if cpuinfo.contains("780M") {
        "Radeon 780M".to_string()
    } else {
        "AMD Radeon".to_string()
    }];
    if let Some((_, device)) = cards
        .iter()
        .find(|(_, device)| read_trim(&device.join("vendor")).as_deref() == Some("0x1002"))
    {
        if let Some(busy) = read_u64(&device.join("gpu_busy_percent")) {
            meta.push(format!("{}%", busy));
        }
    }
    Some((temp, meta.join(" · ")))
}

pub(crate) fn parse_proc_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().next()?;
    let mut fields = line.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let values: Vec<u64> = fields.take(8).filter_map(|v| v.parse().ok()).collect();
    if values.len() < 8 {
        return None;
    }
    let total: u64 = values.iter().sum();
    let idle = values[3] + values[4];
    Some((total, idle))
}

fn cpu_usage(prev: Option<(u64, u64)>, cur: (u64, u64)) -> Option<f64> {
    let (prev_total, prev_idle) = prev?;
    if cur.0 <= prev_total {
        return None;
    }
    let total_delta = (cur.0 - prev_total) as f64;
    let idle_delta = cur.1.saturating_sub(prev_idle) as f64;
    let usage = 100.0 * (1.0 - idle_delta / total_delta);
    Some(usage.clamp(0.0, 100.0))
}

fn cpu_average_ghz(paths: &Paths) -> Option<f64> {
    let entries = fs::read_dir(&paths.cpu_root).ok()?;
    let mut total = 0u64;
    let mut count = 0u64;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("cpu") else {
            continue;
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Some(khz) = read_u64(&entry.path().join("cpufreq/scaling_cur_freq")) {
            total += khz;
            count += 1;
        }
    }
    if count > 0 {
        Some(total as f64 / count as f64 / 1_000_000.0)
    } else {
        None
    }
}

fn domain(series: &[f64], min_pad: f64) -> [f64; 2] {
    if series.is_empty() {
        return [0.0, 1.0];
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for value in series {
        lo = lo.min(*value);
        hi = hi.max(*value);
    }
    let pad = ((hi - lo) * 0.15).max(min_pad);
    [round1(lo - pad), round1(hi + pad)]
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

pub(crate) fn format_temp(value: f64) -> String {
    format!("{:.0}", value.round())
}

pub(crate) fn format_power(value: f64) -> String {
    if (value - value.round()).abs() < 0.05 {
        format!("{:.0}W", value.round())
    } else {
        format!("{:.1}W", value)
    }
}

pub(crate) fn format_fan(value: f64) -> String {
    format_thousands(value.round().max(0.0) as u64)
}

pub(crate) fn format_thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn cpu_model(cpuinfo: &str) -> String {
    for line in cpuinfo.lines() {
        if line.starts_with("model name") {
            if let Some((_, value)) = line.split_once(':') {
                return value
                    .trim()
                    .split(" W/ ")
                    .next()
                    .unwrap_or("CPU")
                    .replace(" with Radeon Graphics", "");
            }
        }
    }
    "CPU".to_string()
}

pub(crate) fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let mut total = None;
    let mut available = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next()?;
        let value = parts.next().and_then(|v| v.parse::<u64>().ok());
        match key {
            "MemTotal:" => total = value,
            "MemAvailable:" => available = value,
            _ => {}
        }
    }
    Some((total?, available?))
}

pub(crate) fn parse_oem_event(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 2 {
        return None;
    }
    let count = parts[0];
    let valid_count = count == "0"
        || (count
            .chars()
            .next()
            .map(|c| ('1'..='9').contains(&c))
            .unwrap_or(false)
            && count.chars().all(|c| c.is_ascii_digit()));
    if !valid_count {
        return None;
    }
    let event = parts[1];
    if !event.starts_with("0x")
        || event.len() != 10
        || !event[2..]
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return None;
    }
    if count == "0" {
        Some("尚未记录事件".to_string())
    } else {
        Some(format!("{count} 次，最近事件 {event}"))
    }
}

fn parse_display_size(token: &str) -> Option<(&str, bool)> {
    let (width, rest) = token.split_once('x')?;
    if width.is_empty() || !width.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (height, interlaced) = match rest.strip_suffix('i') {
        Some(height) => (height, true),
        None => (rest, false),
    };
    if height.is_empty() || !height.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((token, interlaced))
}

fn parse_rate_token(token: &str) -> Option<f64> {
    let core = token.strip_suffix('+').unwrap_or(token);
    let number = core.strip_suffix('*')?;
    if number.is_empty() {
        return None;
    }
    let mut seen_dot = false;
    for ch in number.chars() {
        if ch == '.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
        } else if !ch.is_ascii_digit() {
            return None;
        }
    }
    number.parse::<f64>().ok()
}

/// Parse `xrandr --current` output into `(output, mode, rate)`.
pub(crate) fn parse_display_modes(report: &str) -> Vec<(String, String, f64)> {
    let mut output: Option<String> = None;
    let mut modes = Vec::new();
    for line in report.lines() {
        let first_ws = line
            .chars()
            .next()
            .map(|c| c.is_whitespace())
            .unwrap_or(false);
        if !first_ws {
            output = connected_output(line);
        } else if let Some(name) = &output {
            let trimmed = line.trim_start();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let mode = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("");
            if parse_display_size(mode).is_none() {
                continue;
            }
            for token in rest.split_whitespace() {
                if let Some(rate) = parse_rate_token(token) {
                    modes.push((name.clone(), mode.to_string(), rate));
                    break;
                }
            }
        }
    }
    modes
}

fn connected_output(line: &str) -> Option<String> {
    let mut parts = line.split_whitespace();
    let name = parts.next()?;
    if parts.next()? == "connected" {
        Some(name.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_usage() {
        let first = "cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(parse_proc_stat(first), Some((1000, 850)));
        let second = "cpu  200 0 100 1700 0 0 0 0 0 0\n";
        assert_eq!(parse_proc_stat(second), Some((2000, 1700)));
        let usage = cpu_usage(Some((1000, 850)), (2000, 1700)).unwrap();
        assert!((usage - 15.0).abs() < 1e-9);
        assert_eq!(cpu_usage(None, (2000, 1700)), None);
        assert_eq!(cpu_usage(Some((2000, 1700)), (2000, 1700)), None);
        assert_eq!(parse_proc_stat("intr 1 2 3"), None);
        assert_eq!(parse_proc_stat("cpu 1 2"), None);
    }

    #[test]
    fn formats_thousands() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1000), "1,000");
        assert_eq!(format_thousands(2020), "2,020");
        assert_eq!(format_thousands(1234567), "1,234,567");
    }

    #[test]
    fn formats_power() {
        assert_eq!(format_power(0.0), "0W");
        assert_eq!(format_power(4.0), "4W");
        assert_eq!(format_power(12.5), "12.5W");
        assert_eq!(format_power(75.04), "75W");
    }

    #[test]
    fn pads_domain() {
        assert_eq!(domain(&[], 1.0), [0.0, 1.0]);
        assert_eq!(domain(&[50.0], 1.0), [49.0, 51.0]);
        let range = domain(&[40.0, 50.0], 1.0);
        assert_eq!(range, [38.5, 51.5]);
    }

    #[test]
    fn parses_oem_event() {
        for bad in ["", "bad", "2 garbage", "-1 0x00000001"] {
            assert_eq!(parse_oem_event(bad), None, "{bad}");
        }
        assert_eq!(
            parse_oem_event("0 0x00000000").as_deref(),
            Some("尚未记录事件")
        );
        assert_eq!(
            parse_oem_event("3 0x000000b0").as_deref(),
            Some("3 次，最近事件 0x000000b0")
        );
    }

    #[test]
    fn parses_display_modes() {
        assert!(parse_display_modes("").is_empty());
        let report = "Screen 0: minimum 8 x 8, current 4096 x 2560
DP-0 connected primary 4096x2560+0+0
   2560x1600     60.00 + 180.00*
DP-1 disconnected
   1920x1080     75.00*
HDMI-0 connected 1920x1080+0+0
   1920x1080     59.94*+  60.00
";
        assert_eq!(
            parse_display_modes(report),
            vec![
                ("DP-0".to_string(), "2560x1600".to_string(), 180.0),
                ("HDMI-0".to_string(), "1920x1080".to_string(), 59.94),
            ]
        );
    }
}
