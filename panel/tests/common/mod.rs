#![allow(dead_code)]

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiaolong_panel::controls::Controller;
use jiaolong_panel::privileged::Privileged;
use jiaolong_panel::system::{CmdOutput, CommandRunner, Environment, Paths, Tools};

pub struct Fixture {
    pub root: PathBuf,
}

impl Fixture {
    pub fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jiaolong-panel-it-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn write(&self, rel: &str, content: &str) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn write_bytes(&self, rel: &str, content: &[u8]) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn mkdir(&self, rel: &str) {
        fs::create_dir_all(self.path(rel)).unwrap();
    }

    pub fn symlink(&self, target: &str, rel: &str) {
        let link = self.path(rel);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    pub fn chmod(&self, rel: &str, mode: u32) {
        fs::set_permissions(self.path(rel), fs::Permissions::from_mode(mode)).unwrap();
    }

    pub fn remove(&self, rel: &str) {
        let path = self.path(rel);
        if path.is_dir() {
            let _ = fs::remove_dir_all(path);
        } else {
            let _ = fs::remove_file(path);
        }
    }

    pub fn paths(&self) -> Paths {
        let mut paths = Paths::system();
        paths.sys_class = self.root.join("sys_class");
        paths.hwmon = self.root.join("hwmon");
        paths.drm = self.root.join("drm");
        paths.cpu_root = self.root.join("cpu");
        paths.cpufreq = self.root.join("cpu/cpufreq");
        paths.cpuinfo = self.root.join("cpuinfo");
        paths.proc_stat = self.root.join("stat");
        paths.proc_meminfo = self.root.join("meminfo");
        paths.kernel_release = self.root.join("osrelease");
        paths.module_version = self.root.join("version");
        paths.module_params = self.root.join("module_params");
        paths.usb = self.root.join("usb");
        paths.dmi = self.root.join("dmi");
        paths.efi_vars = self.root.join("efi");
        paths.extras_config = self.root.join("config/extras.json");
        paths.voice_conf = self.root.join("config/voice-filter.conf");
        paths.runtime_dir = self.root.join("run");
        paths
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn base_fixture(tag: &str) -> Fixture {
    let fx = Fixture::new(tag);
    fx.write("hwmon/hwmon0/name", "k10temp\n");
    fx.write("hwmon/hwmon0/temp1_input", "50000\n");
    fx.write("hwmon/hwmon1/name", "amdgpu\n");
    fx.write("hwmon/hwmon1/temp1_input", "47000\n");
    fx.write("hwmon/hwmon2/name", "jiaolong_ro\n");
    fx.write("hwmon/hwmon2/fan1_input", "2000\n");
    fx.write("hwmon/hwmon2/fan2_input", "1800\n");
    fx.write("hwmon/hwmon2/firmware_mode", "balanced\n");
    fx.write("hwmon/hwmon2/temp1_input", "45000\n");
    fx.write("hwmon/hwmon2/temp2_input", "52000\n");
    fx.write("hwmon/hwmon2/charge_threshold", "80\n");
    fx.write("hwmon/hwmon2/charge_limit_hint", "80\n");
    fx.write("hwmon/hwmon2/keyboard_rgb", "10 20 30\n");
    fx.write("hwmon/hwmon2/keyboard_effect", "static\n");
    fx.write("hwmon/hwmon2/fn_lock", "0\n");
    fx.write("hwmon/hwmon2/webcam_power", "0\n");
    fx.write(
        "hwmon/hwmon2/fan_boost_test",
        "baseline 1800 1700 peak 5600 5000 boost-bit-reset 1\n",
    );
    fx.write("hwmon/hwmon2/oem_event", "3 0x000000b0\n");
    fx.write("hwmon/hwmon2/oem_registers", "00: 12 34\n");
    fx.write("hwmon/hwmon2/cooling_registers", "fan: auto\n");
    fx.write("version", "0.13\n");
    fx.write(
        "cpuinfo",
        "model name\t: AMD Ryzen 7 H 255 W/ Radeon 780M\n",
    );
    fx.write("stat", "cpu  100 0 50 850 0 0 0 0 0 0\n");
    fx.write(
        "meminfo",
        "MemTotal: 16777216 kB\nMemAvailable: 8388608 kB\n",
    );
    fx.write("osrelease", "7.0.0-test\n");
    for (key, value) in [
        ("sys_vendor", "MECHREVO"),
        ("product_name", "JIAOLONG Series"),
        ("product_family", "HPT_FP8"),
        ("board_name", "JIAOLONG Series-XxHP45xx-B2"),
        ("bios_version", "N.1.10MRO17"),
        ("ec_firmware_release", "1.33"),
    ] {
        fx.write(&format!("dmi/{key}"), &format!("{value}\n"));
    }
    fx.write("cpu/cpu0/cpufreq/scaling_cur_freq", "3800000\n");
    fx.write("cpu/cpu1/cpufreq/scaling_cur_freq", "4000000\n");
    fx.write("cpu/cpufreq/boost", "1\n");
    for (index, maximum) in [4966640u64, 4800000].into_iter().enumerate() {
        let folder = format!("cpu/cpufreq/policy{index}");
        fx.write(&format!("{folder}/scaling_driver"), "amd-pstate-epp\n");
        fx.write(&format!("{folder}/boost"), "1\n");
        fx.write(&format!("{folder}/scaling_min_freq"), "1100000\n");
        fx.write(
            &format!("{folder}/cpuinfo_max_freq"),
            &format!("{maximum}\n"),
        );
        fx.write(
            &format!("{folder}/scaling_max_freq"),
            &format!("{maximum}\n"),
        );
    }
    fx.write("drm/card1/device/vendor", "0x1002\n");
    fx.write("drm/card1/device/gpu_busy_percent", "7\n");
    fx.write("drm/card1/device/power/runtime_status", "active\n");
    fx.write("drm/card1-eDP-2/status", "connected\n");
    fx.write("drm/card2/device/vendor", "0x10de\n");
    fx.write("drm/card2/device/power/runtime_status", "suspended\n");
    fx.write("drm/card2-eDP-1/status", "disconnected\n");
    fx.write("sys_class/backlight/amdgpu_bl1/max_brightness", "65535\n");
    fx.write("sys_class/backlight/amdgpu_bl1/brightness", "32768\n");
    fx.write(
        "sys_class/leds/jiaolong::kbd_backlight/max_brightness",
        "4\n",
    );
    fx.write("sys_class/leds/jiaolong::kbd_backlight/brightness", "2\n");
    fx.write("sys_class/power_supply/AC0/online", "1\n");
    fx.write("sys_class/power_supply/BAT0/capacity", "100\n");
    fx.write("sys_class/power_supply/BAT0/status", "Full\n");
    fx.write("usb/1-2/idVendor", "2b7e\n");
    fx.write("usb/1-2/idProduct", "b651\n");
    fx.mkdir("usb/1-2/video0");
    fx.symlink("../../usb/1-2/video0", "sys_class/video4linux/video0");
    fx
}

#[derive(Clone, Debug)]
pub struct Call {
    pub program: String,
    pub args: Vec<String>,
    pub input: Option<String>,
}

type RunnerHook = Arc<dyn Fn(&str, &[&str], Option<&str>) -> Option<CmdOutput> + Send + Sync>;

#[derive(Clone)]
pub struct FakeRunner {
    outputs: Arc<Mutex<HashMap<String, CmdOutput>>>,
    calls: Arc<Mutex<Vec<Call>>>,
    hook: Option<RunnerHook>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self {
            outputs: Arc::new(Mutex::new(HashMap::new())),
            calls: Arc::new(Mutex::new(Vec::new())),
            hook: None,
        }
    }

    pub fn with_hook(
        hook: impl Fn(&str, &[&str], Option<&str>) -> Option<CmdOutput> + Send + Sync + 'static,
    ) -> Self {
        Self {
            outputs: Arc::new(Mutex::new(HashMap::new())),
            calls: Arc::new(Mutex::new(Vec::new())),
            hook: Some(Arc::new(hook)),
        }
    }

    pub fn set(&self, program: &str, stdout: &str) -> &Self {
        self.outputs
            .lock()
            .unwrap()
            .insert(program.to_string(), CmdOutput::success(stdout.to_string()));
        self
    }

    pub fn set_args(&self, program: &str, args: &[&str], stdout: &str) -> &Self {
        let key = format!("{} {}", program, args.join(" "));
        self.outputs
            .lock()
            .unwrap()
            .insert(key, CmdOutput::success(stdout.to_string()));
        self
    }

    pub fn set_output(&self, program: &str, output: CmdOutput) -> &Self {
        self.outputs
            .lock()
            .unwrap()
            .insert(program.to_string(), output);
        self
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    pub fn called(&self, program: &str, args: &[&str]) -> bool {
        self.calls().iter().any(|call| {
            call.program == program
                && call.args.len() == args.len()
                && call
                    .args
                    .iter()
                    .zip(args.iter())
                    .all(|(left, right)| left == right)
        })
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        input: Option<&str>,
        _timeout: Duration,
    ) -> CmdOutput {
        self.calls.lock().unwrap().push(Call {
            program: program.to_string(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            input: input.map(str::to_string),
        });
        if let Some(hook) = &self.hook {
            if let Some(output) = hook(program, args, input) {
                return output;
            }
        }
        let key = format!("{} {}", program, args.join(" "));
        let outputs = self.outputs.lock().unwrap();
        if let Some(output) = outputs.get(&key) {
            return output.clone();
        }
        if let Some(output) = outputs.get(program) {
            return output.clone();
        }
        CmdOutput::failed("not found")
    }
}

type WriteHook = Arc<dyn Fn(&Path, &str) -> Result<(), String> + Send + Sync>;
type RunHook = Arc<dyn Fn(&Path, &[&str], bool) -> CmdOutput + Send + Sync>;
type RunRecord = (PathBuf, Vec<String>, bool);

#[derive(Clone)]
pub struct FakePrivileged {
    writes: Arc<Mutex<Vec<(PathBuf, String)>>>,
    runs: Arc<Mutex<Vec<RunRecord>>>,
    write_hook: Option<WriteHook>,
    run_hook: Option<RunHook>,
}

impl FakePrivileged {
    /// Simulates `pkexec tee`: writes the value to the target path.
    pub fn echo() -> Self {
        Self::with_write_hook(|path, value| {
            fs::write(path, value).map_err(|error| error.to_string())
        })
    }

    pub fn deny() -> Self {
        Self::with_write_hook(|_, _| Err("未获授权或写入失败。".to_string()))
    }

    pub fn with_write_hook(
        hook: impl Fn(&Path, &str) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            writes: Arc::new(Mutex::new(Vec::new())),
            runs: Arc::new(Mutex::new(Vec::new())),
            write_hook: Some(Arc::new(hook)),
            run_hook: None,
        }
    }

    pub fn with_run_hook(
        mut self,
        hook: impl Fn(&Path, &[&str], bool) -> CmdOutput + Send + Sync + 'static,
    ) -> Self {
        self.run_hook = Some(Arc::new(hook));
        self
    }

    pub fn writes(&self) -> Vec<(PathBuf, String)> {
        self.writes.lock().unwrap().clone()
    }

    pub fn runs(&self) -> Vec<(PathBuf, Vec<String>, bool)> {
        self.runs.lock().unwrap().clone()
    }
}

impl Privileged for FakePrivileged {
    fn write(&self, path: &Path, value: &str) -> Result<(), String> {
        self.writes
            .lock()
            .unwrap()
            .push((path.to_path_buf(), value.to_string()));
        match &self.write_hook {
            Some(hook) => hook(path, value),
            None => Err("未获授权或写入失败。".to_string()),
        }
    }

    fn run(&self, program: &Path, args: &[&str], disable_internal_agent: bool) -> CmdOutput {
        self.runs.lock().unwrap().push((
            program.to_path_buf(),
            args.iter().map(|arg| arg.to_string()).collect(),
            disable_internal_agent,
        ));
        match &self.run_hook {
            Some(hook) => hook(program, args, disable_internal_agent),
            None => CmdOutput::failed("not configured"),
        }
    }
}

pub fn tools_for(fx: &Fixture) -> Tools {
    Tools {
        mux_helper: fx.path("missing-helper"),
        pipewire: fx.path("missing-tools/pipewire"),
        systemd_run: fx.path("missing-tools/systemd-run"),
        pactl: fx.path("missing-tools/pactl"),
        ..Tools::default()
    }
}

pub fn controller_with(
    fx: &Fixture,
    tools: Tools,
    runner: FakeRunner,
    privileged: FakePrivileged,
) -> Controller {
    Controller::new(
        fx.paths(),
        tools,
        Environment::default(),
        Arc::new(runner),
        Arc::new(privileged),
        fx.path("helper"),
    )
}

pub fn controller(fx: &Fixture, runner: FakeRunner, privileged: FakePrivileged) -> Controller {
    controller_with(fx, tools_for(fx), runner, privileged)
}

pub fn default_runner() -> FakeRunner {
    let runner = FakeRunner::new();
    runner.set("powerprofilesctl", "balanced\n");
    runner
}
