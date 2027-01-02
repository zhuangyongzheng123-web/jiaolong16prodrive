use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

use crate::system::{read_trim, read_u64};

pub const DEFAULT_CPUFREQ: &str = "/sys/devices/system/cpu/cpufreq";
pub const DEFAULT_LOCK: &str = "/run/jiaolong-cpu-limit.lock";

/// Return `scaling_max_freq -> (scaling_min_freq, cpuinfo_max_freq, current)`.
pub fn policies(cpufreq: &Path) -> Result<BTreeMap<PathBuf, (u64, u64, u64)>, String> {
    let entries = fs::read_dir(cpufreq).map_err(|_| "未找到 CPU 调频策略。".to_string())?;
    let mut result = BTreeMap::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("policy") else {
            continue;
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let folder = entry.path();
        if read_trim(&folder.join("scaling_driver")).as_deref() != Some("amd-pstate-epp") {
            return Err("CPU 调频驱动与面板不兼容。".to_string());
        }
        let low = read_u64(&folder.join("scaling_min_freq"))
            .ok_or_else(|| "CPU 调频范围异常。".to_string())?;
        let high = read_u64(&folder.join("cpuinfo_max_freq"))
            .ok_or_else(|| "CPU 调频范围异常。".to_string())?;
        let ceiling = folder.join("scaling_max_freq");
        let current = read_u64(&ceiling).ok_or_else(|| "CPU 调频范围异常。".to_string())?;
        if !(0 < low && low <= current && current <= high) {
            return Err("CPU 调频范围异常。".to_string());
        }
        result.insert(ceiling, (low, high, current));
    }
    if result.is_empty() {
        return Err("未找到 CPU 调频策略。".to_string());
    }
    Ok(result)
}

pub fn validate_value(value: &str) -> bool {
    value == "default"
        || (!value.is_empty() && value.len() <= 8 && value.chars().all(|c| c.is_ascii_digit()))
}

fn rollback(
    before: &BTreeMap<PathBuf, (u64, u64, u64)>,
    targets: &BTreeMap<PathBuf, u64>,
    attempted: &[PathBuf],
    write: &dyn Fn(&Path, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut failed = Vec::new();
    for path in attempted.iter().rev() {
        let Some((_, _, old)) = before.get(path).copied() else {
            continue;
        };
        let target = targets.get(path).copied().unwrap_or(old);
        let restored = (|| -> Result<(), ()> {
            let current = read_u64(path).ok_or(())?;
            if current == target {
                write(path, &format!("{old}\n")).map_err(|_| ())?;
            }
            let check = read_u64(path).ok_or(())?;
            if check != old {
                return Err(());
            }
            Ok(())
        })();
        if restored.is_err() {
            let label = path
                .parent()
                .and_then(|parent| parent.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            failed.push(label);
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "请检查频率上限，未确认恢复 {}。",
            failed.join(", ")
        ))
    }
}

/// Apply a validated ceiling with readback and rollback. Runs as root in the helper.
pub fn apply_locked(
    cpufreq: &Path,
    value: &str,
    write: &dyn Fn(&Path, &str) -> Result<(), String>,
) -> Result<usize, String> {
    if !validate_value(value) {
        return Err("请输入 kHz 上限，或用 default 恢复硬件上限。".to_string());
    }
    let before = policies(cpufreq)?;
    let parsed = if value == "default" {
        None
    } else {
        Some(
            value
                .parse::<u64>()
                .map_err(|_| "请输入 kHz 上限，或用 default 恢复硬件上限。".to_string())?,
        )
    };
    let mut targets = BTreeMap::new();
    for (path, (_, high, _)) in &before {
        let target = parsed.unwrap_or(*high);
        targets.insert(path.clone(), target);
    }
    for (path, target) in &targets {
        let (low, high, _) = before[path];
        if !(low <= *target && *target <= high) {
            return Err("所选频率超出当前调频范围。".to_string());
        }
    }

    let mut attempted = Vec::new();
    let mut operation_error: Option<String> = None;
    for (path, target) in &targets {
        let (_, _, current) = before[path];
        if *target != current {
            attempted.push(path.clone());
            if let Err(error) = write(path, &format!("{target}\n")) {
                operation_error = Some(error);
                break;
            }
        }
    }

    if operation_error.is_none() {
        match policies(cpufreq) {
            Ok(after) => {
                let actual: BTreeMap<PathBuf, u64> = after
                    .into_iter()
                    .map(|(path, (_, _, current))| (path, current))
                    .collect();
                if actual != targets {
                    operation_error = Some("CPU 频率上限未通过回读。".to_string());
                }
            }
            Err(error) => operation_error = Some(error),
        }
    }

    if let Some(error) = operation_error {
        rollback(&before, &targets, &attempted, write)?;
        return Err(error);
    }
    Ok(targets.len())
}

/// Serialize separate panel windows with an exclusive lock, then apply.
pub fn apply(cpufreq: &Path, lock_path: &Path, value: &str) -> Result<usize, String> {
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .open(lock_path)
        .map_err(|error| format!("无法打开频率锁：{error}"))?;
    let result = unsafe {
        if libc::flock(lock.as_raw_fd(), libc::LOCK_EX) != 0 {
            Err("无法锁定 CPU 调频操作。".to_string())
        } else {
            let write = |path: &Path, text: &str| {
                fs::write(path, text)
                    .map_err(|error| format!("写入 {} 失败：{error}", path.display()))
            };
            apply_locked(cpufreq, value, &write)
        }
    };
    unsafe {
        libc::flock(lock.as_raw_fd(), libc::LOCK_UN);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn fixture(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "jiaolong-cpu-limit-{tag}-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        for (idx, maximum) in [4966640u64, 4800000].into_iter().enumerate() {
            let policy = root.join(format!("policy{idx}"));
            fs::create_dir_all(&policy).unwrap();
            fs::write(policy.join("scaling_driver"), "amd-pstate-epp\n").unwrap();
            fs::write(policy.join("scaling_min_freq"), "1100000\n").unwrap();
            fs::write(policy.join("cpuinfo_max_freq"), format!("{maximum}\n")).unwrap();
            fs::write(policy.join("scaling_max_freq"), format!("{maximum}\n")).unwrap();
        }
        root
    }

    fn default_write(path: &Path, value: &str) -> Result<(), String> {
        fs::write(path, value).map_err(|error| error.to_string())
    }

    #[test]
    fn applies_and_restores_hardware_limit() {
        let root = fixture("apply");
        let initial = policies(&root).unwrap();
        assert_eq!(apply_locked(&root, "3500000", &default_write), Ok(2));
        assert!(policies(&root)
            .unwrap()
            .values()
            .all(|(_, _, current)| *current == 3500000));
        assert_eq!(apply_locked(&root, "default", &default_write), Ok(2));
        assert_eq!(policies(&root).unwrap(), initial);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_out_of_range_target() {
        let root = fixture("range");
        let initial = policies(&root).unwrap();
        let error = apply_locked(&root, "4900000", &default_write).unwrap_err();
        assert!(error.contains("超出"));
        assert_eq!(policies(&root).unwrap(), initial);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rolls_back_partial_write() {
        let root = fixture("rollback");
        let initial = policies(&root).unwrap();
        let second = root.join("policy1/scaling_max_freq");
        let write = |path: &Path, value: &str| {
            if path == second {
                Err("simulated refusal".to_string())
            } else {
                fs::write(path, value).map_err(|error| error.to_string())
            }
        };
        let error = apply_locked(&root, "3500000", &write).unwrap_err();
        assert!(error.contains("simulated refusal"));
        assert_eq!(policies(&root).unwrap(), initial);
        let _ = fs::remove_dir_all(root);
    }
}
