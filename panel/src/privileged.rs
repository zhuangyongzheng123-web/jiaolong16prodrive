use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::system::{spawn_command, CmdOutput};

/// Performs writes and privileged helpers through `pkexec`. Injectable for tests.
pub trait Privileged: Send + Sync {
    /// Write `value` to `path` as root using `pkexec /usr/bin/tee <path>`.
    fn write(&self, path: &Path, value: &str) -> Result<(), String>;
    /// Run a root helper via `pkexec`, optionally disabling the internal agent
    /// (matching the GPU mode helper invocation).
    fn run(&self, program: &Path, args: &[&str], disable_internal_agent: bool) -> CmdOutput;
}

pub struct RealPrivileged {
    pub pkexec: PathBuf,
    pub tee: PathBuf,
    pub timeout: Duration,
}

impl Default for RealPrivileged {
    fn default() -> Self {
        Self {
            pkexec: "/usr/bin/pkexec".into(),
            tee: "/usr/bin/tee".into(),
            timeout: Duration::from_secs(120),
        }
    }
}

fn pkexec_call(
    pkexec: &Path,
    program: &str,
    args: &[&str],
    input: Option<&str>,
    timeout: Duration,
) -> CmdOutput {
    let mut owned: Vec<String> = Vec::with_capacity(args.len() + 1);
    owned.push(program.to_string());
    owned.extend(args.iter().map(|arg| arg.to_string()));
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    spawn_command(&pkexec.to_string_lossy(), &refs, input, timeout)
}

impl Privileged for RealPrivileged {
    fn write(&self, path: &Path, value: &str) -> Result<(), String> {
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let resolved = resolved.to_string_lossy().into_owned();
        let output = pkexec_call(
            &self.pkexec,
            &self.tee.to_string_lossy(),
            &[resolved.as_str()],
            Some(value),
            self.timeout,
        );
        if output.ok {
            Ok(())
        } else {
            let detail = if !output.stderr.trim().is_empty() {
                output.stderr.trim().to_string()
            } else if !output.stdout.trim().is_empty() {
                output.stdout.trim().to_string()
            } else {
                "未获授权或写入失败。".to_string()
            };
            Err(detail)
        }
    }

    fn run(&self, program: &Path, args: &[&str], disable_internal_agent: bool) -> CmdOutput {
        let program_text = program.to_string_lossy().into_owned();
        if disable_internal_agent {
            let mut owned: Vec<String> = Vec::with_capacity(args.len() + 2);
            owned.push("--disable-internal-agent".to_string());
            owned.push(program_text);
            owned.extend(args.iter().map(|arg| arg.to_string()));
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            spawn_command(&self.pkexec.to_string_lossy(), &refs, None, self.timeout)
        } else {
            pkexec_call(&self.pkexec, &program_text, args, None, self.timeout)
        }
    }
}
