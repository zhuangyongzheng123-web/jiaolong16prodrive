use std::collections::BTreeMap;
use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::desktop;
use crate::model::{
    Connector, GpuApps, GpuCheck, GpuMuxState, GpuTarget, MuxInfo, MuxModeInfo, MuxPlan,
};
use crate::privileged::Privileged;
use crate::system::{read_bytes, read_trim, CommandRunner, Environment, Paths, Tools, CMD_TIMEOUT};

pub const OEM_MODE_GUID: &str = "9f33f85c-13ca-4fd1-9c4a-96217722c593";
pub const MUX_HELPER: &str = "/usr/local/sbin/jiaolong-gpu-mode";
pub const GPU_BIOS_STEPS: &str = "保存工作后，手动重启进入 BIOS Setup。若有 Display Mode 或 Graphics Mode，请先记下当前选项，再选 Hybrid 或 MSHybrid。保存并启动 Linux 后重新查看内屏连接。如需恢复，回 BIOS 选回原来的独显模式。若菜单没有这个选项，请退出且不保存。";

pub const GPU_ENV: [&str; 8] = [
    "DRI_PRIME",
    "__GLX_VENDOR_LIBRARY_NAME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__NV_PRIME_RENDER_OFFLOAD_PROVIDER",
    "__VK_LAYER_NV_optimus",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_ICD_FILENAMES",
    "VK_DRIVER_FILES",
];

pub const APP_GPUS: [(&str, &str); 2] = [("amd", "AMD Radeon 780M"), ("nvidia", "NVIDIA RTX 5060")];

const DMI_EXPECTED: [(&str, &str); 6] = [
    ("sys_vendor", "MECHREVO"),
    ("product_name", "JIAOLONG Series"),
    ("product_family", "HPT_FP8"),
    ("board_name", "JIAOLONG Series-XxHP45xx-B2"),
    ("bios_version", "N.1.10MRO17"),
    ("ec_firmware_release", "1.33"),
];

pub fn mux_modes() -> [(&'static str, &'static str, u8); 2] {
    [("hybrid", "混合模式", 0), ("discrete", "独显直连", 1)]
}

pub fn mode_target(mode: &str) -> Option<u8> {
    mux_modes()
        .into_iter()
        .find(|(key, _, _)| *key == mode)
        .map(|(_, _, target)| target)
}

pub fn mode_label(mode: &str) -> Option<&'static str> {
    mux_modes()
        .into_iter()
        .find(|(key, _, _)| *key == mode)
        .map(|(_, label, _)| label)
}

pub fn gpu_mux_hint(paths: &Paths) -> Option<u8> {
    for (key, expected) in DMI_EXPECTED {
        if read_trim(&paths.dmi.join(key)).as_deref() != Some(expected) {
            return None;
        }
    }
    let var = paths
        .efi_vars
        .join(format!("OemMagicVariable-{OEM_MODE_GUID}"));
    let door = paths.efi_vars.join(format!("OemMagicDoor-{OEM_MODE_GUID}"));
    let mode = read_bytes(&var)?;
    let door = read_bytes(&door)?;
    if mode.len() != 184 || mode.get(..4) != Some(&[0x07, 0x00, 0x00, 0x00][..]) {
        return None;
    }
    if door != [0x07, 0x00, 0x00, 0x00, 0x01] {
        return None;
    }
    mode.get(102).copied()
}

fn parse_card_connector(name: &str) -> Option<String> {
    let rest = name.strip_prefix("card")?;
    let (digits, tail) = rest.split_once('-')?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let tail = tail.strip_prefix("eDP-")?;
    if tail.is_empty() || !tail.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("card{digits}"))
}

pub fn internal_gpu_connectors(paths: &Paths) -> Vec<Connector> {
    let mut result = Vec::new();
    let Ok(entries) = fs::read_dir(&paths.drm) else {
        return result;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let Some(card) = parse_card_connector(&name) else {
            continue;
        };
        let connector = paths.drm.join(&name);
        if read_trim(&connector.join("status")).as_deref() != Some("connected") {
            continue;
        }
        let vendor = read_trim(&paths.drm.join(card).join("device/vendor"));
        let gpu = match vendor.as_deref() {
            Some("0x1002") => "AMD 核显",
            Some("0x10de") => "NVIDIA 独显",
            _ => "未知显卡",
        };
        result.push(Connector {
            name,
            gpu: gpu.to_string(),
        });
    }
    result
}

pub fn code_label(code: Option<u8>) -> String {
    match code {
        Some(0) => "混合模式".to_string(),
        Some(1) => "独显直连".to_string(),
        Some(2) => "纯核显（未在本机验收）".to_string(),
        None => "无可靠读数".to_string(),
        Some(other) => format!("未知值 {other}"),
    }
}

pub fn mux_report_parts(paths: &Paths) -> (String, bool) {
    let code = gpu_mux_hint(paths);
    let connectors = internal_gpu_connectors(paths);
    let links = connectors
        .iter()
        .map(|connector| format!("{}（{}）", connector.gpu, connector.name))
        .collect::<Vec<_>>()
        .join("、");
    let wiring = if links.is_empty() {
        "未检测到已连接的内屏接口".to_string()
    } else {
        format!("本机内屏接在 {links}")
    };
    let active = if connectors.len() == 1 {
        match connectors[0].gpu.as_str() {
            "AMD 核显" => Some(0u8),
            "NVIDIA 独显" => Some(1u8),
            _ => None,
        }
    } else {
        None
    };
    let pending = active.is_some() && matches!(code, Some(0) | Some(1)) && code != active;
    let pending_text = if pending {
        "（与当前内屏连接不同，重启后再核对）"
    } else {
        ""
    };
    let report = format!(
        "{wiring}\n固件保存的显示模式 {}{pending_text}",
        code_label(code)
    );
    (report, pending)
}

pub fn mux_state(paths: &Paths, tools: &Tools) -> GpuMuxState {
    let (report, pending) = mux_report_parts(paths);
    let hint = gpu_mux_hint(paths);
    GpuMuxState {
        helper_available: tools.mux_helper.is_file(),
        hint,
        code_label: code_label(hint),
        report,
        connectors: internal_gpu_connectors(paths),
        pending,
        bios_steps: GPU_BIOS_STEPS,
    }
}

fn parse_plan_output(stdout: &str, mode: &str) -> Result<MuxPlan, String> {
    let target_expected =
        mode_target(mode).ok_or_else(|| "无效的预览。请重新打开显卡控制。".to_string())?;
    let tokens: Vec<&str> = stdout.split_whitespace().collect();
    if tokens.len() != 3 {
        return Err("未能校验显卡控制组件的返回值。".to_string());
    }
    let current = tokens[0]
        .parse::<u8>()
        .map_err(|_| "未能校验显卡控制组件的返回值。".to_string())?;
    let target = tokens[1]
        .parse::<u8>()
        .map_err(|_| "未能校验显卡控制组件的返回值。".to_string())?;
    if !matches!(current, 0 | 1)
        || !matches!(target, 0 | 1)
        || target != target_expected
        || tokens[2].len() != 64
        || !tokens[2]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err("未能校验显卡控制组件的返回值。".to_string());
    }
    Ok(MuxPlan {
        current,
        target,
        expect: tokens[2].to_string(),
    })
}

pub fn mux_plan(
    runner: &dyn CommandRunner,
    tools: &Tools,
    mode: &str,
) -> (Option<MuxPlan>, String) {
    if mode_target(mode).is_none() || !tools.mux_helper.is_file() {
        return (None, "显卡控制组件未安装。可在 BIOS 中切换。".to_string());
    }
    let helper = tools.mux_helper.to_string_lossy().into_owned();
    let output = runner.run(&helper, &["plan", mode], None, Duration::from_secs(15));
    if output.code.is_none() {
        return (None, "无法读取显卡控制组件。".to_string());
    }
    if !output.ok {
        let reason = output.stderr.trim();
        return (
            None,
            if reason.is_empty() {
                "固件条件与本机已验证的基线不符。".to_string()
            } else {
                reason.to_string()
            },
        );
    }
    match parse_plan_output(&output.stdout, mode) {
        Ok(plan) => (Some(plan), String::new()),
        Err(reason) => (None, reason),
    }
}

pub fn mux_info(paths: &Paths, tools: &Tools, runner: &dyn CommandRunner) -> MuxInfo {
    let (report, pending) = mux_report_parts(paths);
    let modes = mux_modes()
        .into_iter()
        .map(|(key, label, target)| {
            let (plan, reason) = mux_plan(runner, tools, key);
            MuxModeInfo {
                key,
                label,
                target,
                plan,
                reason,
            }
        })
        .collect();
    MuxInfo {
        helper_available: tools.mux_helper.is_file(),
        hint: gpu_mux_hint(paths),
        code_label: code_label(gpu_mux_hint(paths)),
        report,
        connectors: internal_gpu_connectors(paths),
        pending,
        bios_steps: GPU_BIOS_STEPS,
        modes,
    }
}

pub fn stage_gpu_mode(
    privileged: &dyn Privileged,
    tools: &Tools,
    mode: &str,
    expected: &str,
) -> (bool, String) {
    if mode_target(mode).is_none()
        || expected.len() != 64
        || !expected
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return (false, "无效的预览。请重新打开显卡控制。".to_string());
    }
    let output = privileged.run(
        &tools.mux_helper,
        &["set", mode, "--expect", expected],
        true,
    );
    if output.ok {
        return (true, output.stdout.trim().to_string());
    }
    let stderr = output.stderr.trim();
    let stdout = output.stdout.trim();
    let message = if stderr.is_empty() {
        "未获授权或保存失败。"
    } else {
        stderr
    };
    let detail = if stdout.is_empty() {
        message.to_string()
    } else if stderr.is_empty() {
        stdout.to_string()
    } else {
        format!("{message}\n{stdout}")
    };
    (false, detail)
}

fn valid_env_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '*' | ':' | ',' | '-'))
}

fn valid_prime(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("pci-") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase() || c == '_')
}

type SwitcherooEnv = (String, BTreeMap<String, String>);
type SwitcherooChoices = Vec<SwitcherooEnv>;

pub fn switcheroo_targets(report: &str) -> BTreeMap<String, (String, BTreeMap<String, String>)> {
    // Split on lines that start with `Device:` followed by at least one space/tab,
    // matching the Python `re.split(r'(?m)^Device:[ \t]+', report)`.
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in report.lines() {
        if let Some(rest) = line.strip_prefix("Device:") {
            if rest.starts_with(' ') || rest.starts_with('\t') {
                blocks.push(vec![line]);
                continue;
            }
        }
        if let Some(last) = blocks.last_mut() {
            last.push(line);
        }
    }

    let mut devices: BTreeMap<&str, SwitcherooChoices> = BTreeMap::new();
    devices.insert("amd", Vec::new());
    devices.insert("nvidia", Vec::new());
    for block in blocks {
        let Some(first) = block.first() else {
            continue;
        };
        let Some(header_rest) = first.strip_prefix("Device:") else {
            continue;
        };
        let index = header_rest.trim_start_matches([' ', '\t']);
        if index.is_empty() || !index.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Some(env_line) = block.iter().skip(1).find_map(|line| {
            line.trim_start()
                .strip_prefix("Environment:")
                .map(|rest| rest.trim_start_matches([' ', '\t']).trim_end())
        }) else {
            continue;
        };
        let mut env: BTreeMap<String, String> = BTreeMap::new();
        let mut ambiguous = false;
        for item in env_line.split_whitespace() {
            let Some((key, val)) = item.split_once('=') else {
                continue;
            };
            if !GPU_ENV.contains(&key) || !valid_env_value(val) {
                continue;
            }
            if env.contains_key(key) {
                ambiguous = true;
            }
            env.insert(key.to_string(), val.to_string());
        }
        if ambiguous {
            continue;
        }
        let selector = env.get("VK_LOADER_DRIVERS_SELECT").map(String::as_str);
        let prime = env.get("DRI_PRIME").map(String::as_str).unwrap_or("");
        if selector == Some("*radeon*") && valid_prime(prime) {
            devices
                .get_mut("amd")
                .expect("amd bucket")
                .push((index.to_string(), env));
        } else if selector == Some("*nvidia*")
            && env.get("__NV_PRIME_RENDER_OFFLOAD").map(String::as_str) == Some("1")
        {
            devices
                .get_mut("nvidia")
                .expect("nvidia bucket")
                .push((index.to_string(), env));
        }
    }
    devices
        .into_iter()
        .filter(|(_, choices)| choices.len() == 1)
        .map(|(key, mut choices)| {
            let choice = choices.pop().expect("single choice");
            (key.to_string(), choice)
        })
        .collect()
}

pub fn switcheroo_devices(report: &str) -> BTreeMap<String, String> {
    switcheroo_targets(report)
        .into_iter()
        .map(|(key, (index, _))| (key, index))
        .collect()
}

fn switcheroo_list(
    runner: &dyn CommandRunner,
    tools: &Tools,
) -> BTreeMap<String, (String, BTreeMap<String, String>)> {
    let output = runner.run_ok(
        &tools.switcherooctl.to_string_lossy(),
        &["list"],
        CMD_TIMEOUT,
    );
    output
        .map(|text| switcheroo_targets(&text))
        .unwrap_or_default()
}

pub fn gpu_apps(runner: &dyn CommandRunner, tools: &Tools, env: &Environment) -> GpuApps {
    if !tools.switcherooctl.is_file() {
        return GpuApps {
            available: false,
            targets: Vec::new(),
            apps: Vec::new(),
            message: "未安装 switcherooctl，无法指定显卡启动应用。".to_string(),
        };
    }
    let targets = switcheroo_list(runner, tools);
    if targets.is_empty() {
        return GpuApps {
            available: false,
            targets: Vec::new(),
            apps: Vec::new(),
            message: "当前没有可用的应用选卡设备。".to_string(),
        };
    }
    let target_list = APP_GPUS
        .iter()
        .filter_map(|(gpu, label)| {
            targets.get(*gpu).map(|(index, _)| GpuTarget {
                gpu,
                index: index.clone(),
                label,
            })
        })
        .collect();
    let desktops: Vec<String> = env
        .xdg_current_desktop
        .as_deref()
        .map(|value| value.split(':').map(|part| part.to_string()).collect())
        .unwrap_or_default();
    let apps = desktop::scan_desktop_apps(&desktops);
    GpuApps {
        available: true,
        targets: target_list,
        apps,
        message: String::new(),
    }
}

fn parse_opengl_renderer(report: &str) -> Option<String> {
    for line in report.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("OpenGL renderer string:") {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn parse_vulkan_names(report: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in report.lines() {
        let trimmed = line.trim_start();
        if let Some((_, value)) = trimmed.split_once('=') {
            if trimmed.starts_with("deviceName") {
                let name = value.trim();
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

fn expected_name(gpu: &str) -> &'static str {
    match gpu {
        "amd" => "780M",
        _ => "RTX 5060",
    }
}

pub fn opengl_gpu_check(runner: &dyn CommandRunner, tools: &Tools) -> BTreeMap<String, String> {
    let available = switcheroo_devices(
        &runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["list"],
                CMD_TIMEOUT,
            )
            .unwrap_or_default(),
    );
    let mut found = BTreeMap::new();
    for gpu in ["amd", "nvidia"] {
        let Some(index) = available.get(gpu) else {
            continue;
        };
        let report = runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["launch", "-g", index, &tools.glxinfo, "-B"],
                Duration::from_secs(8),
            )
            .unwrap_or_default();
        if let Some(renderer) = parse_opengl_renderer(&report) {
            if renderer.contains(expected_name(gpu)) {
                found.insert(gpu.to_string(), renderer);
            }
        }
    }
    found
}

pub fn vulkan_gpu_check(runner: &dyn CommandRunner, tools: &Tools) -> BTreeMap<String, String> {
    let available = switcheroo_devices(
        &runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["list"],
                CMD_TIMEOUT,
            )
            .unwrap_or_default(),
    );
    let mut found = BTreeMap::new();
    for gpu in ["amd", "nvidia"] {
        let Some(index) = available.get(gpu) else {
            continue;
        };
        let report = runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["launch", "-g", index, &tools.vulkaninfo, "--summary"],
                Duration::from_secs(10),
            )
            .unwrap_or_default();
        let names = parse_vulkan_names(&report);
        if names.len() == 1 && names[0].contains(expected_name(gpu)) {
            found.insert(gpu.to_string(), names[0].trim().to_string());
        }
    }
    found
}

pub fn gpu_check(runner: &dyn CommandRunner, tools: &Tools) -> GpuCheck {
    let opengl = opengl_gpu_check(runner, tools);
    let vulkan = vulkan_gpu_check(runner, tools);
    let message = if opengl.len() == 2 && vulkan.len() == 2 {
        "两张显卡的 OpenGL 和 Vulkan 均已通过。".to_string()
    } else {
        "部分渲染器检查未通过，请确认驱动和工具已安装。".to_string()
    };
    GpuCheck {
        opengl,
        vulkan,
        message,
    }
}

pub fn launch_on_gpu(
    runner: &dyn CommandRunner,
    tools: &Tools,
    gpu: &str,
    argv: &[String],
) -> Result<(), String> {
    let available = switcheroo_devices(
        &runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["list"],
                CMD_TIMEOUT,
            )
            .unwrap_or_default(),
    );
    let Some(index) = available.get(gpu) else {
        return Err("未找到可用显卡或缺少应用命令。".to_string());
    };
    let Some(first) = argv.first() else {
        return Err("未找到可用显卡或缺少应用命令。".to_string());
    };
    if first.starts_with('-') {
        return Err("请输入有效的程序名。".to_string());
    }
    let mut command = Command::new(&tools.switcherooctl);
    command
        .arg("launch")
        .arg("-g")
        .arg(index)
        .args(argv)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法启动应用：{error}"))
}

pub fn launch_app_on_gpu(
    runner: &dyn CommandRunner,
    tools: &Tools,
    env: &Environment,
    gpu: &str,
    app_id: Option<&str>,
    command: Option<&str>,
) -> Result<String, String> {
    if !APP_GPUS.iter().any(|(key, _)| *key == gpu) {
        return Err("无效的显卡选择。".to_string());
    }
    let label = APP_GPUS
        .iter()
        .find(|(key, _)| *key == gpu)
        .map(|(_, label)| *label)
        .unwrap_or(gpu);
    let argv = if let Some(command) = command.filter(|text| !text.trim().is_empty()) {
        let args = desktop::parse_command_line(command.trim())?;
        if args.is_empty() {
            return Err("请输入有效的程序名。".to_string());
        }
        if args[0].starts_with('-') {
            return Err("请输入有效的程序名。".to_string());
        }
        args
    } else if let Some(app_id) = app_id.filter(|id| !id.is_empty()) {
        let apps = gpu_apps(runner, tools, env);
        let app = apps
            .apps
            .iter()
            .find(|app| app.id == app_id)
            .ok_or_else(|| "请选择应用或输入程序名。".to_string())?;
        desktop::parse_exec_line(&app.exec, &app.name, &app.id)?
    } else {
        return Err("请选择应用或输入程序名。".to_string());
    };
    launch_on_gpu(runner, tools, gpu, &argv)?;
    Ok(format!("已请求使用 {label} 启动应用。"))
}

/// Launch on a selected GPU and wait for the process to exit (CLI parity).
pub fn run_on_gpu(
    runner: &dyn CommandRunner,
    tools: &Tools,
    gpu: &str,
    argv: &[String],
) -> Result<i32, String> {
    let available = switcheroo_devices(
        &runner
            .run_ok(
                &tools.switcherooctl.to_string_lossy(),
                &["list"],
                CMD_TIMEOUT,
            )
            .unwrap_or_default(),
    );
    let Some(index) = available.get(gpu) else {
        return Err("未找到可用显卡或缺少应用命令。".to_string());
    };
    let Some(first) = argv.first() else {
        return Err("未找到可用显卡或缺少应用命令。".to_string());
    };
    if first.starts_with('-') {
        return Err("请输入有效的程序名。".to_string());
    }
    let status = Command::new(&tools.switcherooctl)
        .arg("launch")
        .arg("-g")
        .arg(index)
        .args(argv)
        .status()
        .map_err(|error| format!("无法启动应用：{error}"))?;
    Ok(status.code().unwrap_or(1))
}

pub fn open_settings(tools: &Tools, page: &str) -> bool {
    if !matches!(
        page,
        "display" | "mouse" | "keyboard" | "sound" | "power" | "color"
    ) {
        return false;
    }
    if !tools.cinnamon_settings.is_file() {
        return false;
    }
    Command::new(&tools.cinnamon_settings)
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct FakeRunner {
        outputs: HashMap<String, String>,
    }

    impl CommandRunner for FakeRunner {
        fn run(
            &self,
            program: &str,
            _args: &[&str],
            _input: Option<&str>,
            _timeout: Duration,
        ) -> crate::system::CmdOutput {
            match self.outputs.get(program) {
                Some(text) => crate::system::CmdOutput::success(text.clone()),
                None => crate::system::CmdOutput::failed("not found"),
            }
        }
    }

    #[test]
    fn parses_switcheroo_report_and_ambiguity() {
        let report = "Device: 0
  Environment: __NV_PRIME_RENDER_OFFLOAD=1 VK_LOADER_DRIVERS_SELECT=*nvidia*

Device: 3
  Environment: DRI_PRIME=pci-0000_65_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*
";
        let devices = switcheroo_devices(report);
        assert_eq!(devices.get("nvidia").map(String::as_str), Some("0"));
        assert_eq!(devices.get("amd").map(String::as_str), Some("3"));
        assert!(switcheroo_devices(&format!("{report}{report}")).is_empty());
        assert!(switcheroo_devices("").is_empty());
        let ambiguous = "Device: 2
 Environment: DRI_PRIME=pci-0000_65_00_0 DRI_PRIME=pci-0000_01_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*
";
        assert!(switcheroo_devices(ambiguous).is_empty());
    }

    #[test]
    fn parses_render_reports() {
        assert_eq!(
            parse_opengl_renderer("OpenGL renderer string: AMD Radeon 780M Graphics").as_deref(),
            Some("AMD Radeon 780M Graphics")
        );
        assert_eq!(
            parse_vulkan_names(
                "  deviceName = AMD Radeon 780M (RADV PHOENIX)\n  deviceName = Other"
            ),
            vec![
                "AMD Radeon 780M (RADV PHOENIX)".to_string(),
                "Other".to_string()
            ]
        );
    }

    #[test]
    fn parses_mux_plan_output() {
        let expect = "a".repeat(64);
        let plan = parse_plan_output(&format!("0 1 {expect}\n"), "discrete").unwrap();
        assert_eq!(plan.current, 0);
        assert_eq!(plan.target, 1);
        assert_eq!(plan.expect, expect);
        assert!(parse_plan_output(&format!("0 1 {expect}\n"), "hybrid").is_err());
        assert!(parse_plan_output("0 1 short", "discrete").is_err());
    }

    #[test]
    fn mux_hint_checks_dmi_and_efi() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("jiaolong-gpu-test-{}-{nanos}", std::process::id()));
        let dmi = root.join("dmi");
        fs::create_dir_all(&dmi).unwrap();
        for (key, value) in DMI_EXPECTED {
            fs::write(dmi.join(key), value).unwrap();
        }
        let efi = root.join("efi");
        fs::create_dir_all(&efi).unwrap();
        let door = efi.join(format!("OemMagicDoor-{OEM_MODE_GUID}"));
        let var = efi.join(format!("OemMagicVariable-{OEM_MODE_GUID}"));
        let attr = [0x07u8, 0, 0, 0];
        fs::write(&door, [attr.as_slice(), &[1]].concat()).unwrap();
        let mut paths = Paths::system();
        paths.dmi = dmi;
        paths.efi_vars = efi;
        assert_eq!(gpu_mux_hint(&paths), None);
        for code in [0u8, 1, 2, 255] {
            let mut data = vec![0u8; 184];
            data[..4].copy_from_slice(&attr);
            data[102] = code;
            fs::write(&var, data).unwrap();
            assert_eq!(gpu_mux_hint(&paths), Some(code));
        }
        fs::write(&var, vec![0u8; 181]).unwrap();
        assert_eq!(gpu_mux_hint(&paths), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn mux_report_pending_when_connector_differs() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jiaolong-gpu-report-{}-{nanos}",
            std::process::id()
        ));
        let drm = root.join("drm");
        fs::create_dir_all(&drm).unwrap();
        for (card, vendor, status) in [
            ("card1", "0x1002", "disconnected"),
            ("card2", "0x10de", "connected"),
        ] {
            let connector = drm.join(format!("{card}-eDP-1"));
            fs::create_dir_all(&connector).unwrap();
            fs::write(connector.join("status"), status).unwrap();
            let device = drm.join(card).join("device");
            fs::create_dir_all(&device).unwrap();
            fs::write(device.join("vendor"), vendor).unwrap();
        }
        let mut paths = Paths::system();
        paths.drm = drm;
        let connectors = internal_gpu_connectors(&paths);
        assert_eq!(connectors.len(), 1);
        assert_eq!(connectors[0].gpu, "NVIDIA 独显");
        let (report, _) = mux_report_parts(&paths);
        assert!(report.contains("本机内屏接在 NVIDIA 独显"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn fake_runner_parses_switcheroo_list() {
        let runner = FakeRunner {
            outputs: HashMap::from([(
                "/usr/bin/switcherooctl".to_string(),
                "Device: 0\n  Environment: DRI_PRIME=pci-0000_65_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*\n"
                    .to_string(),
            )]),
        };
        let tools = Tools::default();
        let devices = switcheroo_devices(
            &runner
                .run_ok("/usr/bin/switcherooctl", &["list"], CMD_TIMEOUT)
                .unwrap(),
        );
        assert_eq!(devices.get("amd").map(String::as_str), Some("0"));
        let _ = tools;
    }
}
