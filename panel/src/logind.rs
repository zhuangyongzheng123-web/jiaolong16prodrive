use std::path::Path;

use crate::system::{read_u64, CommandRunner, Environment, Tools, CMD_TIMEOUT};

/// Set a backlight/LED through logind so no root prompt is needed.
/// Mirrors the Python panel's `busctl` calls and readback.
pub fn logind_brightness(
    runner: &dyn CommandRunner,
    tools: &Tools,
    env: &Environment,
    light: &Path,
    subsystem: &str,
    raw: u64,
) -> bool {
    let Some(session_id) = env.session_id.as_deref().filter(|id| !id.is_empty()) else {
        return false;
    };
    let service = "org.freedesktop.login1";
    let busctl = tools.busctl.to_string_lossy();
    let session = runner.run_ok(
        &busctl,
        &[
            "--system",
            "call",
            service,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetSession",
            "s",
            session_id,
        ],
        CMD_TIMEOUT,
    );
    let Some(session) = session else {
        return false;
    };
    let Some(path) = parse_session_path(&session) else {
        return false;
    };
    let name = match light.file_name().and_then(|name| name.to_str()) {
        Some(name) => name,
        None => return false,
    };
    let raw_text = raw.to_string();
    let called = runner
        .run(
            &busctl,
            &[
                "--system",
                "call",
                service,
                &path,
                "org.freedesktop.login1.Session",
                "SetBrightness",
                "ssu",
                subsystem,
                name,
                &raw_text,
            ],
            None,
            CMD_TIMEOUT,
        )
        .ok;
    called && read_u64(&light.join("brightness")) == Some(raw)
}

fn parse_session_path(output: &str) -> Option<String> {
    let text = output.trim();
    let rest = text.strip_prefix("o \"")?;
    let path = rest.strip_suffix('"')?;
    if !path.starts_with("/org/freedesktop/login1/session/") {
        return None;
    }
    let tail = &path["/org/freedesktop/login1/session/".len()..];
    if tail.is_empty() || !tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_session_path() {
        assert_eq!(
            parse_session_path("o \"/org/freedesktop/login1/session/_33\"").as_deref(),
            Some("/org/freedesktop/login1/session/_33")
        );
        assert_eq!(
            parse_session_path("o \"/org/freedesktop/login1/session/c3\"").as_deref(),
            Some("/org/freedesktop/login1/session/c3")
        );
        assert_eq!(parse_session_path("o \"/tmp/evil\""), None);
        assert_eq!(parse_session_path("o \"bad path\""), None);
    }
}
