use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use jiaolong_panel::system::{CmdOutput, CommandRunner, Paths, Sampler};

#[derive(Clone)]
struct FakeRunner {
    outputs: HashMap<String, String>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakeRunner {
    fn new(outputs: &[(&str, &str)]) -> Self {
        Self {
            outputs: outputs
                .iter()
                .map(|(program, output)| (program.to_string(), output.to_string()))
                .collect(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &str,
        _args: &[&str],
        _input: Option<&str>,
        _timeout: std::time::Duration,
    ) -> CmdOutput {
        self.calls.lock().unwrap().push(program.to_string());
        match self.outputs.get(program) {
            Some(text) => CmdOutput::success(text.clone()),
            None => CmdOutput::failed("not found"),
        }
    }
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jiaolong-panel-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn remove(&self, rel: &str) {
        let path = self.root.join(rel);
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    fn paths(&self) -> Paths {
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

    fn sampler(&self, runner: &FakeRunner) -> Sampler {
        Sampler::new(self.paths(), Box::new(runner.clone()))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const NVIDIA_CSV: &str = "NVIDIA GeForce RTX 5060 Laptop GPU, 47.2, 0, 12.5, 18, 8151, 75.00\n";

fn base_fixture(tag: &str) -> Fixture {
    let fx = Fixture::new(tag);
    fx.write("hwmon/hwmon0/name", "k10temp\n");
    fx.write("hwmon/hwmon0/temp1_input", "51250\n");
    fx.write("hwmon/hwmon1/name", "amdgpu\n");
    fx.write("hwmon/hwmon1/temp1_input", "47000\n");
    fx.write("hwmon/hwmon2/name", "jiaolong_ro\n");
    fx.write("hwmon/hwmon2/fan1_input", "2020\n");
    fx.write("hwmon/hwmon2/fan2_input", "1820\n");
    fx.write("hwmon/hwmon2/firmware_mode", "balanced\n");
    fx.write("version", "0.13\n");
    fx.write(
        "cpuinfo",
        "model name\t: AMD Ryzen 7 H 255 W/ Radeon 780M\n",
    );
    fx.write("stat", "cpu  100 0 50 850 0 0 0 0 0 0\n");
    fx.write("cpu/cpu0/cpufreq/scaling_cur_freq", "3800000\n");
    fx.write("cpu/cpu1/cpufreq/scaling_cur_freq", "4000000\n");
    fx.write("drm/card1/device/vendor", "0x1002\n");
    fx.write("drm/card1/device/gpu_busy_percent", "7\n");
    fx.write("drm/card1/device/power/runtime_status", "active\n");
    fx.write("drm/card2/device/vendor", "0x10de\n");
    fx.write("drm/card2/device/power/runtime_status", "active\n");
    fx
}

fn standard_runner() -> FakeRunner {
    FakeRunner::new(&[
        ("powerprofilesctl", "balanced\n"),
        ("nvidia-smi", NVIDIA_CSV),
    ])
}

#[test]
fn normal_snapshot_reads_sensors_modes_and_history() {
    let fx = base_fixture("normal");
    let runner = standard_runner();
    let mut sampler = fx.sampler(&runner);

    let first = sampler.snapshot();
    assert_eq!(first.seq, 1);
    assert_eq!(first.state, "normal");
    assert_eq!(first.note, "固件档位与 Linux 电源模式独立生效。");
    assert!(first.firmware.connected);
    assert_eq!(first.firmware.version.as_deref(), Some("0.13"));
    assert_eq!(first.firmware.mode.as_deref(), Some("balanced"));
    assert!(first.linux_power.available);
    assert_eq!(first.linux_power.mode.as_deref(), Some("balanced"));

    let cpu = &first.cards[0];
    assert_eq!(cpu.id, "cpu_temp");
    assert_eq!(cpu.value.as_deref(), Some("51"));
    assert_eq!(cpu.unit, "°C");
    assert_eq!(cpu.meta.as_deref(), Some("3.90 GHz"));
    assert_eq!(cpu.series, vec![51.25]);

    let gpu = &first.cards[1];
    assert_eq!(gpu.value.as_deref(), Some("47"));
    assert_eq!(gpu.meta.as_deref(), Some("RTX 5060 · 0% · 12.5W"));
    assert_eq!(gpu.series, vec![47.2]);

    assert_eq!(first.cards[2].label, "风扇 1");
    assert_eq!(first.cards[2].value.as_deref(), Some("2,020"));
    assert_eq!(first.cards[2].unit, "RPM");
    assert_eq!(first.cards[3].value.as_deref(), Some("1,820"));

    let firmware_keys: Vec<&str> = first
        .firmware_modes
        .iter()
        .map(|mode| mode.key.as_str())
        .collect();
    assert_eq!(firmware_keys, vec!["office", "balanced", "turbo"]);
    assert_eq!(first.linux_modes.len(), 3);
    assert!(runner.calls().contains(&"nvidia-smi".to_string()));
    assert!(runner.calls().contains(&"powerprofilesctl".to_string()));

    fx.write("stat", "cpu  200 0 100 1700 0 0 0 0 0 0\n");
    fx.write("hwmon/hwmon0/temp1_input", "53400\n");
    fx.write("hwmon/hwmon2/fan1_input", "2180\n");

    let second = sampler.snapshot();
    assert_eq!(second.seq, 2);
    assert_eq!(second.state, "normal");
    let cpu = &second.cards[0];
    assert_eq!(cpu.value.as_deref(), Some("53"));
    assert_eq!(cpu.meta.as_deref(), Some("负载 15% · 3.90 GHz"));
    assert_eq!(cpu.series, vec![51.25, 53.4]);
    assert!(cpu.domain[0] <= 51.25 && cpu.domain[1] >= 53.4);
    assert_eq!(second.cards[2].value.as_deref(), Some("2,180"));
    assert_eq!(second.cards[2].series, vec![2020.0, 2180.0]);
}

#[test]
fn firmware_offline_keeps_other_readings() {
    let fx = base_fixture("offline");
    fx.remove("hwmon/hwmon2");
    fx.remove("drm/card2");
    let runner = FakeRunner::new(&[("powerprofilesctl", "balanced\n")]);
    let mut sampler = fx.sampler(&runner);

    let snapshot = sampler.snapshot();
    assert_eq!(snapshot.state, "offline");
    assert_eq!(
        snapshot.note,
        "固件未连接，暂时无法读取风扇转速和固件档位。"
    );
    assert!(!snapshot.firmware.connected);
    assert_eq!(snapshot.firmware.mode, None);
    assert!(snapshot.linux_power.available);
    assert_eq!(snapshot.cards[0].value.as_deref(), Some("51"));
    assert_eq!(snapshot.cards[1].value.as_deref(), Some("47"));
    assert_eq!(snapshot.cards[1].meta.as_deref(), Some("Radeon 780M · 7%"));
    assert_eq!(snapshot.cards[2].value, None);
    assert_eq!(snapshot.cards[3].value, None);
    assert!(snapshot.cards[2].series.is_empty());
}

#[test]
fn suspended_nvidia_is_not_queried() {
    let fx = base_fixture("suspended");
    fx.write("drm/card2/device/power/runtime_status", "suspended\n");
    let runner = standard_runner();
    let mut sampler = fx.sampler(&runner);

    let snapshot = sampler.snapshot();
    assert_eq!(snapshot.cards[1].value.as_deref(), Some("47"));
    assert_eq!(snapshot.cards[1].meta.as_deref(), Some("Radeon 780M · 7%"));
    assert!(!runner.calls().contains(&"nvidia-smi".to_string()));
}

#[test]
fn nvidia_missing_temperature_falls_back_to_igpu() {
    let fx = base_fixture("na-temp");
    let runner = FakeRunner::new(&[
        ("powerprofilesctl", "performance\n"),
        (
            "nvidia-smi",
            "NVIDIA GeForce RTX 5060 Laptop GPU, [N/A], [N/A], [N/A], 0, 8151, [N/A]\n",
        ),
    ]);
    let mut sampler = fx.sampler(&runner);

    let snapshot = sampler.snapshot();
    assert_eq!(snapshot.state, "normal");
    assert_eq!(snapshot.linux_power.mode.as_deref(), Some("performance"));
    assert_eq!(snapshot.cards[1].value.as_deref(), Some("47"));
    assert_eq!(snapshot.cards[1].meta.as_deref(), Some("Radeon 780M · 7%"));
    assert!(runner.calls().contains(&"nvidia-smi".to_string()));
}

#[test]
fn partial_readings_are_reported() {
    let fx = base_fixture("partial");
    fx.remove("hwmon/hwmon0");
    fx.remove("drm/card2");
    let runner = FakeRunner::new(&[]);
    let mut sampler = fx.sampler(&runner);

    let snapshot = sampler.snapshot();
    assert_eq!(snapshot.state, "partial");
    assert!(snapshot.note.contains("CPU 温度"));
    assert!(snapshot.note.contains("Linux 电源模式"));
    assert_eq!(snapshot.cards[0].value, None);
    assert!(!snapshot.linux_power.available);
    assert_eq!(snapshot.linux_power.mode, None);
    assert_eq!(snapshot.cards[1].value.as_deref(), Some("47"));
}

#[test]
fn custom_firmware_mode_adds_choice() {
    let fx = base_fixture("custom");
    fx.write("hwmon/hwmon2/firmware_mode", "custom\n");
    let runner = standard_runner();
    let mut sampler = fx.sampler(&runner);

    let snapshot = sampler.snapshot();
    assert_eq!(snapshot.state, "normal");
    assert_eq!(snapshot.firmware.mode.as_deref(), Some("custom"));
    let custom = snapshot
        .firmware_modes
        .iter()
        .find(|mode| mode.key == "custom")
        .expect("custom choice");
    assert_eq!(custom.label, "自定义");
}

#[test]
fn history_is_capped() {
    let fx = base_fixture("history");
    let runner = standard_runner();
    let mut sampler = fx.sampler(&runner);
    for index in 0..30 {
        fx.write(
            "hwmon/hwmon0/temp1_input",
            &format!("{}\n", 40000 + index * 500),
        );
        sampler.snapshot();
    }
    let snapshot = sampler.snapshot();
    let cpu = &snapshot.cards[0];
    assert_eq!(cpu.series.len(), 24);
    assert_eq!(cpu.series.first(), Some(&43.5));
    assert_eq!(cpu.series.last(), Some(&54.5));
}
