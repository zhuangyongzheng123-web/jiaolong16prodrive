mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use common::{base_fixture, controller_with, default_runner, tools_for, FakePrivileged, Fixture};
use jiaolong_panel::server::{serve, Shared, ShutdownPolicy, APP_JS, INDEX_HTML, STYLES_CSS};

const TOKEN: &str = "integration-token-0123456789abcdef";

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("invalid json ({error}): {}", self.body))
    }
}

fn send(
    addr: std::net::SocketAddr,
    method: &str,
    target: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("Connection: close\r\n\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("malformed response: {text:?}"));
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("bad status line: {status_line}"));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Reply {
        status,
        headers,
        body: body.to_string(),
    }
}

fn shared_for(fx: &Fixture) -> (Arc<Shared>, std::sync::Arc<common::FakeRunner>) {
    let runner = default_runner();
    let tools = tools_for(fx);
    let controller = controller_with(fx, tools, runner.clone(), FakePrivileged::echo());
    (
        Arc::new(Shared::new(Arc::new(controller), TOKEN.to_string())),
        Arc::new(runner),
    )
}

#[test]
fn http_server_serves_ui_actions_and_security() {
    let fx = base_fixture("server-http");
    let (shared, runner) = shared_for(&fx);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server_shared = Arc::clone(&shared);
    let handle = thread::spawn(move || {
        serve(
            listener,
            server_shared,
            ShutdownPolicy {
                honor_bye: true,
                bye_grace: Duration::from_millis(50),
                idle_timeout: None,
            },
        );
    });
    let host = format!("127.0.0.1:{}", addr.port());

    let index = send(addr, "GET", "/", &host, &[], "");
    assert_eq!(index.status, 200);
    assert!(index.body.contains(TOKEN));
    assert!(!index.body.contains("__JIAOLONG_TOKEN__"));
    assert!(index
        .header("content-security-policy")
        .unwrap()
        .contains("default-src 'none'"));
    assert_eq!(index.header("x-frame-options"), Some("DENY"));

    let css = send(addr, "GET", "/styles.css", &host, &[], "");
    assert_eq!(css.status, 200);
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));

    let state = send(addr, "GET", "/api/state", &host, &[], "");
    assert_eq!(state.status, 200);
    let json = state.json();
    assert_eq!(json["state"], "normal");
    assert_eq!(json["firmware"]["mode"], "balanced");
    assert_eq!(json["controls"]["keyboard"]["level"], 2);
    assert_eq!(json["system"]["vendor"], "MECHREVO");

    // Host and Origin validation.
    let evil_host = send(addr, "GET", "/api/health", "evil.example", &[], "");
    assert_eq!(evil_host.status, 403);
    let evil_origin = send(
        addr,
        "GET",
        "/api/health",
        &host,
        &[("Origin", "http://evil.example")],
        "",
    );
    assert_eq!(evil_origin.status, 403);
    let local_origin = send(
        addr,
        "GET",
        "/api/health",
        &host,
        &[("Origin", &format!("http://localhost:{}", addr.port()))],
        "",
    );
    assert_eq!(local_origin.status, 200);
    assert_eq!(local_origin.body, "ok\n");

    // Token gating for POST and expensive GETs.
    let action_body = r#"{"action":"set_linux_mode","value":"balanced"}"#;
    let unauthed = send(
        addr,
        "POST",
        "/api/action",
        &host,
        &[("Content-Type", "application/json")],
        action_body,
    );
    assert_eq!(unauthed.status, 403);

    let wrong_type = send(
        addr,
        "POST",
        "/api/action",
        &host,
        &[("X-Jiaolong-Token", TOKEN), ("Content-Type", "text/plain")],
        action_body,
    );
    assert_eq!(wrong_type.status, 415);

    let unknown = send(
        addr,
        "POST",
        "/api/action",
        &host,
        &[
            ("X-Jiaolong-Token", TOKEN),
            ("Content-Type", "application/json"),
        ],
        r#"{"action":"nope"}"#,
    );
    assert_eq!(unknown.status, 400);
    assert_eq!(unknown.json()["ok"], false);

    let bad_range = send(
        addr,
        "POST",
        "/api/action",
        &host,
        &[
            ("X-Jiaolong-Token", TOKEN),
            ("Content-Type", "application/json"),
        ],
        r#"{"action":"set_brightness","value":5}"#,
    );
    assert_eq!(bad_range.status, 400);
    assert_eq!(bad_range.json()["ok"], false);

    let action = send(
        addr,
        "POST",
        "/api/action",
        &host,
        &[
            ("X-Jiaolong-Token", TOKEN),
            ("Content-Type", "application/json"),
        ],
        action_body,
    );
    assert_eq!(action.status, 200);
    let json = action.json();
    assert_eq!(json["ok"], true);
    assert_eq!(json["message"], "Linux 电源模式已切换为均衡。");
    assert!(runner.called("powerprofilesctl", &["set", "balanced"]));

    let mux_denied = send(addr, "GET", "/api/gpu/mux", &host, &[], "");
    assert_eq!(mux_denied.status, 403);
    let mux = send(
        addr,
        "GET",
        "/api/gpu/mux",
        &host,
        &[("X-Jiaolong-Token", TOKEN)],
        "",
    );
    assert_eq!(mux.status, 200);
    let json = mux.json();
    assert_eq!(json["helper_available"], false);
    assert_eq!(json["modes"].as_array().unwrap().len(), 2);

    let windows = send(
        addr,
        "GET",
        "/api/extras/windows",
        &host,
        &[("X-Jiaolong-Token", TOKEN)],
        "",
    );
    assert_eq!(windows.status, 200);
    let json = windows.json();
    assert_eq!(json["available"], false);
    assert_eq!(json["x11"], false);

    let switcheroo = "/usr/bin/switcherooctl";
    runner.set(
        switcheroo,
        "Device: 0\n  Environment: __NV_PRIME_RENDER_OFFLOAD=1 VK_LOADER_DRIVERS_SELECT=*nvidia*\n\nDevice: 3\n  Environment: DRI_PRIME=pci-0000_65_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*\n",
    );
    let apps = send(
        addr,
        "GET",
        "/api/gpu/apps",
        &host,
        &[("X-Jiaolong-Token", TOKEN)],
        "",
    );
    assert_eq!(apps.status, 200);
    let json = apps.json();
    assert_eq!(json["available"], true);
    assert_eq!(json["targets"].as_array().unwrap().len(), 2);

    assert_eq!(send(addr, "GET", "/nope", &host, &[], "").status, 404);
    assert_eq!(
        send(addr, "DELETE", "/api/state", &host, &[], "").status,
        405
    );

    // Closing the app window posts /api/bye and the server exits after the grace period.
    let bye = send(
        addr,
        "POST",
        &format!("/api/bye?token={TOKEN}"),
        &host,
        &[],
        "",
    );
    assert_eq!(bye.status, 204);
    handle.join().unwrap();
}

#[test]
fn frontend_assets_respect_csp_and_cover_all_pages() {
    for page in ["overview", "performance", "lighting", "gpu", "advanced"] {
        assert!(INDEX_HTML.contains(&format!("data-page=\"{page}\"")));
        assert!(INDEX_HTML.contains(&format!("id=\"page-{page}\"")));
    }
    assert!(INDEX_HTML.contains("name=\"jiaolong-token\""));
    assert!(INDEX_HTML.contains("content=\"__JIAOLONG_TOKEN__\""));
    assert!(INDEX_HTML.contains("<script src=\"/app.js\"></script>"));
    assert!(INDEX_HTML.contains("href=\"/styles.css\""));
    assert!(!INDEX_HTML.contains("style=\""));
    assert!(!INDEX_HTML.contains("onclick="));
    assert!(!INDEX_HTML.contains("onchange="));

    assert!(STYLES_CSS.contains(".app[data-theme=\"dark\"]"));
    assert!(STYLES_CSS.contains(".app[data-theme=\"light\"]"));

    assert!(APP_JS.contains("meta[name=\"jiaolong-token\"]"));
    assert!(APP_JS.contains("X-Jiaolong-Token"));
    assert!(APP_JS.contains("/api/action"));
    assert!(APP_JS.contains("/api/bye?token="));
    assert!(APP_JS.contains("sendBeacon"));
    assert!(!APP_JS.contains("eval("));
    assert!(!APP_JS.contains("new Function"));
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_jiaolong-panel"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn cli_rejects_invalid_arguments_without_touching_hardware() {
    let cases: &[(&[&str], &str)] = &[
        (&["--brightness", "5"], "亮度必须在 10% 到 100% 之间。"),
        (&["--brightness", "abc"], "亮度必须在 10% 到 100% 之间。"),
        (&["--keyboard", "5"], "键盘背光档位必须是 0 到 4。"),
        (&["--keyboard", "x"], "键盘背光档位必须是 0 到 4。"),
        (
            &["--keyboard-color", "#000000"],
            "关灯请使用 --keyboard 0。",
        ),
        (&["--keyboard-color", "red"], "请使用 #RRGGBB 格式。"),
        (
            &["--keyboard-effect", "wave"],
            "灯效请使用 static、rainbow 或 breathing。",
        ),
        (
            &["--voice-eq", "maybe"],
            "请使用 --voice-eq on 或 --voice-eq off。",
        ),
        (
            &["--apply-cpu-limit", "abc"],
            "请输入 kHz 上限，或用 default 恢复硬件上限。",
        ),
        (&["--watch-charge", "0"], "观察时长必须为 1–360 分钟。"),
        (&["--watch-charge", "361"], "观察时长必须为 1–360 分钟。"),
        (&["--watch-charge", "abc"], "观察时长必须为 1–360 分钟。"),
        (
            &["--watch-charge", "30", "extra"],
            "观察时长必须为 1–360 分钟。",
        ),
        (&["--watch-fn", "extra"], "用法：--watch-fn"),
        (&["--mode-osd", "extra"], "用法：--mode-osd"),
        (&["--port", "nope"], "无效端口"),
        (&["--unknown"], "未知参数"),
    ];
    for (args, expected) in cases {
        let output = run_cli(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "args {args:?} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected),
            "args {args:?} expected {expected:?} in {stderr:?}"
        );
    }

    let help = run_cli(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("蛟龙控制面板"));

    let version = run_cli(&["--version"]);
    assert_eq!(version.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&version.stdout).starts_with("jiaolong-panel "));
}
