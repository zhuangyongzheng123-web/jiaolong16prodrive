use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub seq: u64,
    pub updated_at_ms: u64,
    /// One of `normal`, `partial`, `offline`.
    pub state: &'static str,
    pub note: String,
    pub firmware: FirmwareInfo,
    pub linux_power: LinuxPowerInfo,
    pub cards: Vec<Card>,
    pub firmware_modes: Vec<ModeChoice>,
    pub linux_modes: Vec<ModeChoice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FirmwareInfo {
    pub connected: bool,
    pub version: Option<String>,
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinuxPowerInfo {
    pub available: bool,
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModeChoice {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Card {
    pub id: &'static str,
    pub label: &'static str,
    /// Formatted value, or `None` when the reading is unavailable.
    pub value: Option<String>,
    pub unit: &'static str,
    pub meta: Option<String>,
    pub series: Vec<f64>,
    /// Padded `[min, max]` range for the sparkline.
    pub domain: [f64; 2],
}

#[derive(Debug, Clone, Serialize)]
pub struct PanelState {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    pub controls: ControlsState,
    pub system: SystemState,
    pub gpu: GpuState,
    pub extras: ExtrasState,
    pub voice: VoiceState,
}

#[derive(Debug, Clone, Serialize)]
pub struct ControlsState {
    pub firmware_writable: bool,
    pub charge: ChargeState,
    pub brightness: BrightnessState,
    pub keyboard: KeyboardState,
    pub camera: CameraState,
    pub fn_lock: FnLockState,
    pub cpu_boost: CpuBoostState,
    pub cpu_limit: CpuLimitState,
    pub fan_test: FanTestState,
    pub module: ModuleState,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChargeState {
    pub available: bool,
    pub threshold: Option<u32>,
    pub hint: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrightnessState {
    pub available: bool,
    pub percent: Option<u32>,
    pub max: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyboardState {
    pub available: bool,
    pub level: Option<u32>,
    pub max: u32,
    pub effect: Option<String>,
    pub effect_writable: bool,
    pub rgb: Option<[u8; 3]>,
    pub color_hex: Option<String>,
    pub color_available: bool,
    pub effects: Vec<ModeChoice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CameraState {
    pub writable: bool,
    pub power: Option<u32>,
    pub presence: &'static str,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FnLockState {
    pub available: bool,
    pub state: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuBoostState {
    pub available: bool,
    pub enabled: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuLimitState {
    pub available: bool,
    pub min_khz: Option<u64>,
    pub max_khz: Option<u64>,
    pub current_khz: Vec<u64>,
    pub policy_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FanTestState {
    pub available_8: bool,
    pub available_30: bool,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleState {
    pub loaded: bool,
    pub driver_available: bool,
    pub version: Option<String>,
    pub parameters: Vec<KeyValue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyValue {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemState {
    pub vendor: String,
    pub product: String,
    pub family: String,
    pub board: String,
    pub bios: String,
    pub ec: String,
    pub kernel: String,
    pub cpu_model: String,
    pub memory: Option<String>,
    pub ac_online: Option<bool>,
    pub battery: BatteryState,
    pub displays: Vec<String>,
    pub display_modes: Vec<String>,
    pub oem_event: Option<String>,
    pub oem_registers: Option<String>,
    pub cooling_registers: Option<String>,
    pub board_temps: [Option<f64>; 2],
}

#[derive(Debug, Clone, Serialize)]
pub struct BatteryState {
    pub present: bool,
    pub capacity: Option<u32>,
    pub status: Option<String>,
    pub status_label: String,
    pub power_w: Option<f64>,
    pub health_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuState {
    pub mux: GpuMuxState,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuMuxState {
    pub helper_available: bool,
    pub hint: Option<u8>,
    pub code_label: String,
    pub report: String,
    pub connectors: Vec<Connector>,
    pub pending: bool,
    pub bios_steps: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Connector {
    pub name: String,
    pub gpu: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtrasState {
    pub config_path: String,
    pub rules: BTreeMap<String, String>,
    pub login_brightness: Option<u32>,
    pub x11: bool,
    pub display: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceState {
    pub ready: bool,
    pub active: bool,
    pub unit: &'static str,
    pub sink: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionRequest {
    pub action: String,
    #[serde(default)]
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionResult {
    pub ok: bool,
    pub message: String,
}

impl ActionResult {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
        }
    }

    pub fn fail(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MuxPlan {
    pub current: u8,
    pub target: u8,
    pub expect: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MuxModeInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub target: u8,
    pub plan: Option<MuxPlan>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MuxInfo {
    pub helper_available: bool,
    pub hint: Option<u8>,
    pub code_label: String,
    pub report: String,
    pub connectors: Vec<Connector>,
    pub pending: bool,
    pub bios_steps: &'static str,
    pub modes: Vec<MuxModeInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuTarget {
    pub gpu: &'static str,
    pub index: String,
    pub label: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct DesktopApp {
    pub id: String,
    pub name: String,
    pub exec: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuApps {
    pub available: bool,
    pub targets: Vec<GpuTarget>,
    pub apps: Vec<DesktopApp>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuCheck {
    pub opengl: BTreeMap<String, String>,
    pub vulkan: BTreeMap<String, String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub xid: String,
    pub title: String,
    pub class: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowsInfo {
    pub available: bool,
    pub x11: bool,
    pub windows: Vec<WindowInfo>,
    pub message: String,
}
