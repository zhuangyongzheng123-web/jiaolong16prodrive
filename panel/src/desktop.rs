use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::DesktopApp;

/// Split a command line like Python's `shlex.split`: whitespace separates tokens,
/// single and double quotes group text, and backslash escapes the next character.
pub fn parse_command_line(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else if ch == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    } else {
                        return Err("命令末尾有不完整的转义。".to_string());
                    }
                } else {
                    current.push(ch);
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    has_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                        has_token = true;
                    } else {
                        return Err("命令末尾有不完整的转义。".to_string());
                    }
                }
                c if c.is_whitespace() => {
                    if has_token {
                        args.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                c => {
                    current.push(c);
                    has_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("命令中存在未闭合的引号。".to_string());
    }
    if has_token {
        args.push(current);
    }
    Ok(args)
}

fn expand_field_codes(token: &str, name: &str, path: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('c') => out.push_str(name),
            Some('k') => out.push_str(path),
            Some('i') => {
                // The icon argument is optional and omitted; keep surrounding text intact.
            }
            Some('f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm') => {}
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Parse a desktop entry's `Exec=` value into argv, expanding field codes.
pub fn parse_exec_line(exec: &str, name: &str, path: &str) -> Result<Vec<String>, String> {
    let tokens = parse_command_line(exec)?;
    let mut args = Vec::new();
    for token in tokens {
        let expanded = expand_field_codes(&token, name, path);
        if !expanded.is_empty() {
            args.push(expanded);
        }
    }
    if args.is_empty() {
        return Err("桌面应用缺少启动命令。".to_string());
    }
    Ok(args)
}

fn find_in_path(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| dir.join(name).is_file())
}

fn applications_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(home) = data_home {
        dirs.push(home.join("applications"));
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    for dir in data_dirs.split(':') {
        if !dir.trim().is_empty() {
            dirs.push(PathBuf::from(dir).join("applications"));
        }
    }
    dirs
}

fn collect_desktop_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_desktop_files(&path, depth + 1, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("desktop") {
            out.push(path);
        }
    }
}

fn parse_desktop_entry(text: &str) -> Option<BTreeMap<String, String>> {
    let mut in_entry = false;
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        values.insert(key.trim().to_string(), value.trim().to_string());
    }
    Some(values)
}

fn allowed_for_desktop(values: &BTreeMap<String, String>, current_desktops: &[String]) -> bool {
    let matches = |list: &str| {
        list.split(';')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .any(|item| {
                current_desktops
                    .iter()
                    .any(|current| current.eq_ignore_ascii_case(item))
            })
    };
    if let Some(only) = values.get("OnlyShowIn") {
        if !only.is_empty() && !matches(only) {
            return false;
        }
    }
    if let Some(not) = values.get("NotShowIn") {
        if !not.is_empty() && matches(not) {
            return false;
        }
    }
    true
}

pub fn scan_desktop_apps(current_desktops: &[String]) -> Vec<DesktopApp> {
    let roots = applications_dirs();
    let mut files = Vec::new();
    for dir in &roots {
        collect_desktop_files(dir, 0, &mut files);
    }
    let mut seen = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for file in files {
        let Some(rel) = roots
            .iter()
            .find_map(|root| file.strip_prefix(root).ok().map(Path::to_path_buf))
        else {
            continue;
        };
        let id = rel.to_string_lossy().replace('/', "-");
        if !seen.insert(id.clone()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let Some(values) = parse_desktop_entry(&text) else {
            continue;
        };
        if values.get("Type").map(String::as_str) != Some("Application") {
            continue;
        }
        if ["NoDisplay", "Hidden", "Terminal", "DBusActivatable"]
            .iter()
            .any(|flag| values.get(*flag).map(String::as_str) == Some("true"))
        {
            continue;
        }
        if !allowed_for_desktop(&values, current_desktops) {
            continue;
        }
        if let Some(try_exec) = values.get("TryExec") {
            if !try_exec.is_empty() && !find_in_path(try_exec) {
                continue;
            }
        }
        let Some(name) = values.get("Name").filter(|name| !name.is_empty()) else {
            continue;
        };
        let Some(exec) = values.get("Exec").filter(|exec| !exec.is_empty()) else {
            continue;
        };
        apps.push(DesktopApp {
            id,
            name: name.clone(),
            exec: exec.clone(),
        });
    }
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_command_lines() {
        assert_eq!(
            parse_command_line("game --safe 'two words' \"three words\"").unwrap(),
            vec!["game", "--safe", "two words", "three words"]
        );
        assert_eq!(parse_command_line("  ").unwrap(), Vec::<String>::new());
        assert!(parse_command_line("game 'unterminated").is_err());
    }

    #[test]
    fn expands_desktop_exec_field_codes() {
        assert_eq!(
            parse_exec_line(
                "firefox %u",
                "Firefox",
                "/usr/share/applications/firefox.desktop"
            )
            .unwrap(),
            vec!["firefox"]
        );
        assert_eq!(
            parse_exec_line(
                "env FOO=1 /usr/bin/app --name=%c %% %f",
                "My App",
                "/tmp/app.desktop"
            )
            .unwrap(),
            vec!["env", "FOO=1", "/usr/bin/app", "--name=My App", "%"]
        );
    }
}
