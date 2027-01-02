use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::controls::{ActionError, Controller};
use crate::model::{ActionRequest, ActionResult};

pub const INDEX_HTML: &str = include_str!("../assets/index.html");
pub const STYLES_CSS: &str = include_str!("../assets/styles.css");
pub const APP_JS: &str = include_str!("../assets/app.js");

const TOKEN_PLACEHOLDER: &str = "__JIAOLONG_TOKEN__";
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub struct Shared {
    pub controller: Arc<Controller>,
    pub token: String,
    pub last_request: Mutex<Instant>,
    pub bye_at: Mutex<Option<Instant>>,
    pub saw_client: AtomicBool,
}

impl Shared {
    pub fn new(controller: Arc<Controller>, token: String) -> Self {
        Self {
            controller,
            token,
            last_request: Mutex::new(Instant::now()),
            bye_at: Mutex::new(None),
            saw_client: AtomicBool::new(false),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShutdownPolicy {
    /// Exit shortly after the page sends `/api/bye` (when the app window closes).
    pub honor_bye: bool,
    pub bye_grace: Duration,
    /// Exit when no request has arrived for this long after the first client.
    pub idle_timeout: Option<Duration>,
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    fn text(status: u16, content_type: &'static str, body: &str) -> Self {
        Self {
            status,
            content_type,
            body: body.as_bytes().to_vec(),
            headers: Vec::new(),
        }
    }

    fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
            headers: Vec::new(),
        }
    }

    fn json<T: Serialize>(status: u16, value: &T) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self {
                status,
                content_type: "application/json; charset=utf-8",
                body,
                headers: Vec::new(),
            },
            Err(_) => Self::text(500, "text/plain; charset=utf-8", "serialization error\n"),
        }
    }

    fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or(&self.target)
    }

    fn query(&self) -> HashMap<String, String> {
        let Some(query) = self.target.split_once('?').map(|(_, query)| query) else {
            return HashMap::new();
        };
        let mut values = HashMap::new();
        for item in query.split('&') {
            if item.is_empty() {
                continue;
            }
            let (key, value) = item.split_once('=').unwrap_or((item, ""));
            values.insert(percent_decode(key), percent_decode(value));
        }
        values
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &text[index + 1..index + 3];
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let a = left.as_bytes();
    let b = right.as_bytes();
    let mut diff = a.len() ^ b.len();
    let length = a.len().max(b.len());
    for index in 0..length {
        let x = a.get(index).copied().unwrap_or(0);
        let y = b.get(index).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

fn allowed_host(host: &str) -> bool {
    let host = host.trim();
    if host.is_empty() {
        return false;
    }
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    if !matches!(name, "127.0.0.1" | "localhost") {
        return false;
    }
    match port {
        Some(port) => port.chars().all(|ch| ch.is_ascii_digit()) && port.parse::<u16>().is_ok(),
        None => true,
    }
}

fn allowed_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };
    allowed_host(rest)
}

fn token_from_request(request: &Request, shared: &Shared) -> bool {
    if let Some(header) = request.header("x-jiaolong-token") {
        if constant_time_eq(header.trim(), &shared.token) {
            return true;
        }
    }
    if let Some(query) = request.query().get("token") {
        if constant_time_eq(query, &shared.token) {
            return true;
        }
    }
    false
}

fn forbidden() -> Response {
    Response::text(403, "text/plain; charset=utf-8", "forbidden\n")
}

fn method_not_allowed() -> Response {
    Response::text(405, "text/plain; charset=utf-8", "method not allowed\n")
}

fn not_found() -> Response {
    Response::text(404, "text/plain; charset=utf-8", "not found\n")
}

fn action_error(error: ActionError) -> Response {
    Response::json(error.status(), &ActionResult::fail(error.message()))
}

fn parse_action(body: &[u8]) -> Result<ActionRequest, Response> {
    serde_json::from_slice::<ActionRequest>(body)
        .map_err(|_| Response::json(400, &ActionResult::fail("请求格式无效。")))
}

fn check_security(request: &Request) -> Result<(), Response> {
    let Some(host) = request.header("host") else {
        return Err(forbidden());
    };
    if !allowed_host(host) {
        return Err(forbidden());
    }
    if let Some(origin) = request.header("origin") {
        if !allowed_origin(origin) {
            return Err(forbidden());
        }
    }
    Ok(())
}

fn check_content_type(request: &Request) -> Result<(), Response> {
    if request.body.is_empty() {
        return Ok(());
    }
    match request.header("content-type") {
        Some(value)
            if value
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("application/json") =>
        {
            Ok(())
        }
        Some(_) => Err(Response::text(
            415,
            "text/plain; charset=utf-8",
            "unsupported media type\n",
        )),
        None => Err(Response::text(
            415,
            "text/plain; charset=utf-8",
            "unsupported media type\n",
        )),
    }
}

pub fn route(request: &Request, shared: &Shared) -> Response {
    if let Err(response) = check_security(request) {
        return response;
    }
    let method = request.method.as_str();
    let path = request.path();

    if path == "/api/bye" {
        if method != "POST" && method != "GET" {
            return method_not_allowed();
        }
        if !token_from_request(request, shared) {
            return forbidden();
        }
        *shared.bye_at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        return Response::empty(204);
    }

    *shared
        .last_request
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Instant::now();
    *shared.bye_at.lock().unwrap_or_else(|e| e.into_inner()) = None;

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            let html = INDEX_HTML.replace(TOKEN_PLACEHOLDER, &shared.token);
            Response::text(200, "text/html; charset=utf-8", &html)
                .with_header("Content-Security-Policy", CSP)
                .with_header("X-Frame-Options", "DENY")
        }
        ("GET", "/styles.css") => Response::text(200, "text/css; charset=utf-8", STYLES_CSS),
        ("GET", "/app.js") => Response::text(200, "text/javascript; charset=utf-8", APP_JS),
        ("GET", "/favicon.ico") => Response::empty(204),
        ("GET", "/api/health") => Response::text(200, "text/plain; charset=utf-8", "ok\n"),
        ("GET", "/api/state") | ("GET", "/api/snapshot") => {
            let state = shared.controller.state();
            Response::json(200, &state)
        }
        ("GET", "/api/gpu/mux") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            Response::json(200, &shared.controller.gpu_mux_info())
        }
        ("GET", "/api/gpu/apps") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            Response::json(200, &shared.controller.gpu_apps())
        }
        ("GET", "/api/gpu/check") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            Response::json(200, &shared.controller.gpu_check())
        }
        ("GET", "/api/extras/windows") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            Response::json(200, &shared.controller.extras_windows())
        }
        ("POST", "/api/action") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            if let Err(response) = check_content_type(request) {
                return response;
            }
            let action = match parse_action(&request.body) {
                Ok(action) => action,
                Err(response) => return response,
            };
            match shared.controller.handle_action(&action) {
                Ok(result) => Response::json(200, &result),
                Err(error) => action_error(error),
            }
        }
        ("POST", "/api/gpu/mux") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            if let Err(response) = check_content_type(request) {
                return response;
            }
            let value: serde_json::Value = match serde_json::from_slice(&request.body) {
                Ok(value) => value,
                Err(_) => return Response::json(400, &ActionResult::fail("请求格式无效。")),
            };
            let mode = value
                .get("mode")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let expected = value
                .get("expect")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            match shared.controller.stage_gpu_mode(mode, expected) {
                Ok(result) => Response::json(200, &result),
                Err(error) => action_error(error),
            }
        }
        ("POST", "/api/gpu/apps") => {
            if !token_from_request(request, shared) {
                return forbidden();
            }
            if let Err(response) = check_content_type(request) {
                return response;
            }
            let value: serde_json::Value = match serde_json::from_slice(&request.body) {
                Ok(value) => value,
                Err(_) => return Response::json(400, &ActionResult::fail("请求格式无效。")),
            };
            let gpu = value
                .get("gpu")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let app_id = value.get("app_id").and_then(|item| item.as_str());
            let command = value.get("command").and_then(|item| item.as_str());
            match shared.controller.launch_gpu_app(gpu, app_id, command) {
                Ok(result) => Response::json(200, &result),
                Err(error) => action_error(error),
            }
        }
        (_, "/")
        | (_, "/index.html")
        | (_, "/styles.css")
        | (_, "/app.js")
        | (_, "/favicon.ico")
        | (_, "/api/health")
        | (_, "/api/state")
        | (_, "/api/snapshot")
        | (_, "/api/gpu/mux")
        | (_, "/api/gpu/apps")
        | (_, "/api/gpu/check")
        | (_, "/api/extras/windows")
        | (_, "/api/action") => method_not_allowed(),
        _ => not_found(),
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        if buffer.len() > MAX_HEADER_BYTES {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    header_end = position + 4;
                    break;
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return None;
    }
    let mut body = buffer[header_end..].to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    body.truncate(length);
    Some(Request {
        method,
        target,
        headers,
        body,
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

fn write_response(stream: &mut TcpStream, response: &Response) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&response.body);
    let _ = stream.flush();
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let response = route(&request, &shared);
    write_response(&mut stream, &response);
}

/// Serve until the shutdown policy asks us to stop. Blocks the calling thread.
pub fn serve(listener: TcpListener, shared: Arc<Shared>, policy: ShutdownPolicy) {
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                shared.saw_client.store(true, Ordering::Relaxed);
                let shared = Arc::clone(&shared);
                thread::spawn(move || handle_connection(stream, shared));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }

        if policy.honor_bye {
            let bye = *shared.bye_at.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(at) = bye {
                if at.elapsed() >= policy.bye_grace {
                    break;
                }
            }
        }
        if let Some(timeout) = policy.idle_timeout {
            if shared.saw_client.load(Ordering::Relaxed) {
                let last = *shared
                    .last_request
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if last.elapsed() >= timeout {
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
}

/// Random 32-byte hex token for request authorization.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    let filled = File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let seed = format!("{}-{}-{}", nanos, std::process::id(), bytes.len());
        let mut state = seed.bytes().fold(0xcbf29ce484222325u64, |acc, byte| {
            (acc ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
        for chunk in bytes.chunks_mut(8) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let value = state.to_le_bytes();
            chunk.copy_from_slice(&value[..chunk.len()]);
        }
    }
    let mut token = String::with_capacity(64);
    for byte in bytes {
        token.push_str(&format!("{byte:02x}"));
    }
    token
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::Controller;
    use crate::privileged::Privileged;
    use crate::system::{CmdOutput, CommandRunner, Environment, Paths, Sampler, Tools};
    use std::fs;
    use std::path::PathBuf;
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
        ) -> CmdOutput {
            match self.outputs.get(program) {
                Some(text) => CmdOutput::success(text.clone()),
                None => CmdOutput::failed("not found"),
            }
        }
    }

    struct FakePrivileged;

    impl Privileged for FakePrivileged {
        fn write(&self, _path: &std::path::Path, _value: &str) -> Result<(), String> {
            Ok(())
        }

        fn run(&self, _program: &std::path::Path, _args: &[&str], _disable: bool) -> CmdOutput {
            CmdOutput::failed("not used")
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
                "jiaolong-panel-server-{}-{}-{}",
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
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn fixture() -> Fixture {
        let fx = Fixture::new("route");
        fx.write("hwmon/hwmon0/name", "k10temp\n");
        fx.write("hwmon/hwmon0/temp1_input", "50000\n");
        fx.write("hwmon/hwmon1/name", "amdgpu\n");
        fx.write("hwmon/hwmon1/temp1_input", "47000\n");
        fx.write("hwmon/hwmon2/name", "jiaolong_ro\n");
        fx.write("hwmon/hwmon2/fan1_input", "2000\n");
        fx.write("hwmon/hwmon2/fan2_input", "1800\n");
        fx.write("hwmon/hwmon2/firmware_mode", "balanced\n");
        fx.write("version", "0.13\n");
        fx.write("cpuinfo", "model name : AMD Ryzen 7 H 255 W/ Radeon 780M\n");
        fx.write("stat", "cpu  100 0 50 850 0 0 0 0 0 0\n");
        fs::create_dir_all(fx.root.join("drm")).unwrap();
        fx
    }

    fn shared(fx: &Fixture) -> Shared {
        let mut outputs = HashMap::new();
        outputs.insert("powerprofilesctl".to_string(), "balanced\n".to_string());
        let runner: Arc<dyn CommandRunner> = Arc::new(FakeRunner { outputs });
        let paths = fx.paths();
        let sampler = Sampler::new(paths.clone(), Box::new(Arc::clone(&runner)));
        let controller = Arc::new(Controller::new(
            paths,
            Tools::default(),
            Environment::default(),
            runner,
            Arc::new(FakePrivileged),
            PathBuf::from("/bin/true"),
        ));
        let _ = sampler;
        Shared::new(controller, "test-token".to_string())
    }

    fn request(method: &str, target: &str) -> Request {
        let mut headers = HashMap::new();
        headers.insert("host".to_string(), "127.0.0.1:1234".to_string());
        Request {
            method: method.to_string(),
            target: target.to_string(),
            headers,
            body: Vec::new(),
        }
    }

    fn authed(mut request: Request, token: &str) -> Request {
        request
            .headers
            .insert("x-jiaolong-token".to_string(), token.to_string());
        request
    }

    #[test]
    fn serves_assets_and_state_with_token() {
        let fx = fixture();
        let shared = shared(&fx);

        let index = route(&request("GET", "/"), &shared);
        assert_eq!(index.status, 200);
        let html = String::from_utf8(index.body.clone()).unwrap();
        assert!(html.contains("蛟龙 16 Pro"));
        assert!(html.contains("test-token"));
        assert!(!html.contains(TOKEN_PLACEHOLDER));
        assert!(index
            .headers
            .iter()
            .any(|(name, _)| *name == "Content-Security-Policy"));

        let js = route(&request("GET", "/app.js"), &shared);
        assert_eq!(js.status, 200);

        let state = route(&request("GET", "/api/state"), &shared);
        assert_eq!(state.status, 200);
        let json: serde_json::Value = serde_json::from_slice(&state.body).unwrap();
        assert_eq!(json["state"], "normal");
        assert_eq!(json["firmware"]["connected"], true);
        assert_eq!(json["firmware"]["mode"], "balanced");
        assert_eq!(json["linux_power"]["mode"], "balanced");
        assert_eq!(json["cards"][0]["value"], "50");
        assert_eq!(json["cards"][2]["value"], "2,000");
        assert!(json["controls"].is_object());
        assert!(json["gpu"]["mux"].is_object());

        assert_eq!(route(&request("POST", "/api/state"), &shared).status, 405);
        assert_eq!(route(&request("GET", "/nope"), &shared).status, 404);
    }

    #[test]
    fn enforces_host_origin_and_token() {
        let fx = fixture();
        let shared = shared(&fx);

        let mut bad_host = request("GET", "/api/health");
        bad_host
            .headers
            .insert("host".to_string(), "evil.example".to_string());
        assert_eq!(route(&bad_host, &shared).status, 403);

        let mut bad_origin = request("GET", "/api/health");
        bad_origin
            .headers
            .insert("origin".to_string(), "http://evil.example".to_string());
        assert_eq!(route(&bad_origin, &shared).status, 403);

        let mut ok_origin = request("GET", "/api/health");
        ok_origin
            .headers
            .insert("origin".to_string(), "http://localhost:1234".to_string());
        assert_eq!(route(&ok_origin, &shared).status, 200);

        assert_eq!(route(&request("GET", "/api/gpu/apps"), &shared).status, 403);
        assert_eq!(
            route(
                &authed(request("GET", "/api/gpu/apps"), "test-token"),
                &shared
            )
            .status,
            200
        );

        assert_eq!(route(&request("POST", "/api/bye"), &shared).status, 403);
        assert_eq!(
            route(&request("POST", "/api/bye?token=test-token"), &shared).status,
            204
        );
    }

    #[test]
    fn validates_action_json_and_busy_mapping() {
        let fx = fixture();
        let shared = shared(&fx);

        let mut bad = authed(request("POST", "/api/action"), "test-token");
        bad.body = b"{".to_vec();
        bad.headers
            .insert("content-type".to_string(), "application/json".to_string());
        assert_eq!(route(&bad, &shared).status, 400);

        let mut unknown = authed(request("POST", "/api/action"), "test-token");
        unknown.body = br#"{"action":"nope"}"#.to_vec();
        unknown
            .headers
            .insert("content-type".to_string(), "application/json".to_string());
        assert_eq!(route(&unknown, &shared).status, 400);

        let mut bad_range = authed(request("POST", "/api/action"), "test-token");
        bad_range.body = br#"{"action":"set_brightness","value":5}"#.to_vec();
        bad_range
            .headers
            .insert("content-type".to_string(), "application/json".to_string());
        let response = route(&bad_range, &shared);
        assert_eq!(response.status, 400);
        let json: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
        assert_eq!(json["ok"], false);

        let mut wrong_type = authed(request("POST", "/api/action"), "test-token");
        wrong_type.body = br#"{"action":"set_brightness","value":50}"#.to_vec();
        wrong_type
            .headers
            .insert("content-type".to_string(), "text/plain".to_string());
        assert_eq!(route(&wrong_type, &shared).status, 415);
    }

    #[test]
    fn bye_sets_shutdown_and_next_request_clears_it() {
        let fx = fixture();
        let shared = shared(&fx);
        assert!(shared.bye_at.lock().unwrap().is_none());

        let bye = route(&authed(request("POST", "/api/bye"), "test-token"), &shared);
        assert_eq!(bye.status, 204);
        assert!(shared.bye_at.lock().unwrap().is_some());

        assert_eq!(route(&request("GET", "/api/health"), &shared).status, 200);
        assert!(shared.bye_at.lock().unwrap().is_none());
    }

    #[test]
    fn accepts_real_http_connection() {
        let fx = fixture();
        let shared = Arc::new(shared(&fx));
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server_shared = Arc::clone(&shared);
        let handle = thread::spawn(move || {
            serve(
                listener,
                server_shared,
                ShutdownPolicy {
                    honor_bye: true,
                    bye_grace: Duration::from_millis(60),
                    idle_timeout: None,
                },
            );
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.ends_with("ok\n"));

        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(
                b"POST /api/bye?token=test-token HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
            )
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 204 No Content"));
        handle.join().unwrap();
    }

    #[test]
    fn token_generation_is_hex() {
        let token = generate_token();
        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_ne!(token, generate_token());
    }
}
