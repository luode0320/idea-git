//! `~/.ssh/config` lookup that resolves SSH git remote hosts for forge detection.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod remote_url;
pub use remote_url::{resolve_ssh_remote_url, resolve_ssh_remote_url_with};

const MATCH_EXEC_TIMEOUT: Duration = Duration::from_secs(10);

/// The user's OpenSSH files.
#[derive(Debug, Clone)]
pub struct SshFiles {
    pub known_hosts: PathBuf,
    /// `~/.ssh/config` (used with [`SshAuth::OpenSsh`]).
    pub config: Option<PathBuf>,
}

impl Default for SshFiles {
    fn default() -> Self {
        let dir = home().unwrap_or_default().join(".ssh");
        Self { known_hosts: dir.join("known_hosts"), config: Some(dir.join("config")) }
    }
}

pub(crate) fn home() -> Option<PathBuf> {
    dirs::home_dir()
}

/// `~/x` → `$HOME/x`.
pub fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), home()) {
        (Some(rest), Some(h)) => h.join(rest),
        _ => PathBuf::from(path),
    }
}

fn local_user() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default()
}

#[derive(Default)]
struct RawConfig {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
}

/// Splits an `ssh_config` line into `(keyword, rest)`, supporting both whitespace and `=` separators.
fn split_directive(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_ascii_whitespace() || c == '=')?;
    let key = &line[..end];
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix('=').map_or(rest, str::trim_start);
    Some((key, rest))
}

/// Splits whitespace-delimited arguments while respecting single and double quotes.
fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                in_token = true;
            }
            None if ch.is_ascii_whitespace() => {
                if in_token {
                    args.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            None => {
                cur.push(ch);
                in_token = true;
            }
        }
    }
    if in_token {
        args.push(cur);
    }
    args
}

/// Matches `text` against a glob `pattern` with `*` and `?` wildcards.
pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star_pi, mut star_ti) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi].eq_ignore_ascii_case(&t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// OpenSSH pattern-list matching: any matching `!pattern` rejects, else any matching pattern accepts.
fn pattern_list_matches<'a>(patterns: impl IntoIterator<Item = &'a str>, candidate: &str) -> bool {
    let mut matched = false;
    for raw in patterns {
        if raw.is_empty() {
            continue;
        }
        if let Some(neg) = raw.strip_prefix('!') {
            if glob_match(neg, candidate) {
                return false;
            }
        } else if glob_match(raw, candidate) {
            matched = true;
        }
    }
    matched
}

/// Expands OpenSSH percent tokens (`%h`, `%H`, `%n`, `%p`, `%r`, `%u`, `%d`, `%%`).
fn expand_tokens(template: &str, alias: &str, host: &str, port: u16, remote_user: &str, local_user: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars();
    let home_dir = home().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('h' | 'H') => out.push_str(host),
            Some('n') => out.push_str(alias),
            Some('p') => out.push_str(&port.to_string()),
            Some('r') => out.push_str(remote_user),
            Some('u') => out.push_str(local_user),
            Some('d') => out.push_str(&home_dir),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// Runs a `Match exec` command; one that does not finish in time counts as not matching.
fn eval_match_exec(command: &str) -> bool {
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(command);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(command);
        c
    };
    ide_core::process::prepare(&mut cmd);
    ide_core::process::own_group(&mut cmd);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return false };
    let deadline = Instant::now() + MATCH_EXEC_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                ide_core::process::kill_tree(&mut child);
                return false;
            }
        }
    }
}

fn eval_match(
    value: &str,
    alias: &str,
    port_override: Option<u16>,
    user_override: Option<&str>,
    out: &RawConfig,
    allow_exec: bool,
) -> bool {
    let tokens = split_args(value);
    if tokens.is_empty() {
        return false;
    }
    let local = local_user();
    let host = out.hostname.as_deref().unwrap_or(alias);
    let port = port_override.or(out.port).unwrap_or(22);
    let user = user_override.map(str::trim).filter(|s| !s.is_empty()).or(out.user.as_deref()).unwrap_or(&local);

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        let (raw_key, inline_val) = match tok.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (tok, None),
        };
        let (negated, key) = match raw_key.strip_prefix('!') {
            Some(k) => (true, k.to_ascii_lowercase()),
            None => (false, raw_key.to_ascii_lowercase()),
        };
        match key.as_str() {
            "all" | "canonical" | "final" => {
                if negated {
                    return false;
                }
                i += 1;
            }
            "host" | "originalhost" | "user" | "localuser" | "exec" => {
                let arg = match inline_val {
                    Some(v) => {
                        i += 1;
                        v
                    }
                    None => {
                        let Some(next) = tokens.get(i + 1) else { return false };
                        i += 2;
                        next.as_str()
                    }
                };
                let ok = match key.as_str() {
                    "host" => pattern_list_matches(arg.split(','), host),
                    "originalhost" => pattern_list_matches(arg.split(','), alias),
                    "user" => pattern_list_matches(arg.split(','), user),
                    "localuser" => pattern_list_matches(arg.split(','), &local),
                    "exec" => {
                        if !allow_exec {
                            return false;
                        }
                        let cmd = expand_tokens(arg, alias, host, port, user, &local);
                        eval_match_exec(&cmd)
                    }
                    _ => false,
                };
                if ok == negated {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Expands a path pattern that may contain `*` or `?` in its path segments.
fn expand_include_glob(pattern: &Path) -> Vec<PathBuf> {
    use std::path::Component;
    let mut paths = vec![PathBuf::new()];
    for comp in pattern.components() {
        match comp {
            Component::Normal(os) => {
                let s = os.to_string_lossy();
                if s.contains('*') || s.contains('?') {
                    let mut next = Vec::new();
                    for base in &paths {
                        let dir = if base.as_os_str().is_empty() { Path::new(".") } else { base.as_path() };
                        let Ok(entries) = std::fs::read_dir(dir) else { continue };
                        let mut matched: Vec<PathBuf> = entries
                            .filter_map(Result::ok)
                            .filter(|e| glob_match(&s, &e.file_name().to_string_lossy()))
                            .map(|e| e.path())
                            .collect();
                        matched.sort();
                        next.extend(matched);
                    }
                    paths = next;
                } else {
                    for p in &mut paths {
                        p.push(os);
                    }
                }
            }
            other => {
                for p in &mut paths {
                    p.push(other.as_os_str());
                }
            }
        }
    }
    paths.into_iter().filter(|p| p.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_ssh_remote_urls_from_ssh_config() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        std::fs::write(
            &config,
            "Host github-personal\n  HostName github.com\n  User git\n  IdentityFile ~/.ssh/id_ecdsa\n  IdentitiesOnly yes\n\n\
             Host gh-443\n  HostName ssh.github.com\n  Port 443\n\n\
             Host gl-work\n  HostName altssh.gitlab.com\n\n\
             Host *\n  HostName fallback.example.com\n",
        )
        .unwrap();

        assert_eq!(
            resolve_ssh_remote_url_with("git@github-personal:dengliu/openidea.git", Some(&config)),
            "git@github.com:dengliu/openidea.git"
        );
        assert_eq!(
            resolve_ssh_remote_url_with("git@github-personal:l0ng-ai/openidea.git", Some(&config)),
            "git@github.com:l0ng-ai/openidea.git"
        );
        assert_eq!(
            resolve_ssh_remote_url_with("ssh://git@github-personal:22/l0ng-ai/openidea.git", Some(&config)),
            "ssh://git@github.com:22/l0ng-ai/openidea.git"
        );
        assert_eq!(
            resolve_ssh_remote_url_with("git@gh-443:org/repo.git", Some(&config)),
            "git@github.com:org/repo.git"
        );
        assert_eq!(
            resolve_ssh_remote_url_with("git@gl-work:group/repo.git", Some(&config)),
            "git@gitlab.com:group/repo.git"
        );
        // Non-SSH URLs are untouched even with a `Host *` wildcard in ~/.ssh/config.
        assert_eq!(
            resolve_ssh_remote_url_with("https://github.com/l0ng-ai/openidea.git", Some(&config)),
            "https://github.com/l0ng-ai/openidea.git"
        );
    }

    #[test]
    fn remote_urls_cover_scp_paths_and_leave_local_urls_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        std::fs::write(&config, "Host *\n  HostName github.com\n").unwrap();
        for (url, expected) in [
            ("git@alias:/org/repo.git", "git@github.com:/org/repo.git"),
            ("a:org/repo.git", "github.com:org/repo.git"),
            ("ssh://alice@alias:443/org/repo.git", "ssh://alice@github.com:443/org/repo.git"),
            ("https://alias/org/repo.git", "https://alias/org/repo.git"),
            ("file:///alias/org/repo.git", "file:///alias/org/repo.git"),
            ("./alias:repo.git", "./alias:repo.git"),
            ("/alias:repo.git", "/alias:repo.git"),
            ("C:\\repo.git", "C:\\repo.git"),
            ("C:/repo.git", "C:/repo.git"),
            ("ssh://alias:bad/org/repo.git", "ssh://alias:bad/org/repo.git"),
        ] {
            assert_eq!(resolve_ssh_remote_url_with(url, Some(&config)), expected, "{url}");
        }
    }

    #[test]
    fn remote_config_include_keeps_host_context_and_first_option() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        std::fs::create_dir(tmp.path().join("parts")).unwrap();
        std::fs::write(tmp.path().join("parts/hosts"), "Include more\nHost other\n  User other\n").unwrap();
        std::fs::write(tmp.path().join("more"), "Host included\n  HostName github.com\n").unwrap();
        std::fs::write(&config, "Include parts/hosts\n  HostName wrong.example\nHost g? !gl\n  HostName github.com # forge\nHost *\n  HostName fallback.example\n").unwrap();
        for (alias, host) in [("gh", "github.com"), ("gl", "fallback.example"), ("included", "github.com")] {
            assert_eq!(
                resolve_ssh_remote_url_with(&format!("git@{alias}:o/r"), Some(&config)),
                format!("git@{host}:o/r")
            );
        }
    }

    #[test]
    fn remote_config_malformed_or_unreadable_hosts_fall_back() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        let url = "git@alias:o/r";
        assert_eq!(resolve_ssh_remote_url_with(url, Some(&config)), url);
        for value in ["\"\"", "\"github.com", "github.com extra", "bad/host", ""] {
            std::fs::write(&config, format!("Host alias\n  HostName {value}\n")).unwrap();
            assert_eq!(resolve_ssh_remote_url_with(url, Some(&config)), url, "{value:?}");
        }
    }
}
