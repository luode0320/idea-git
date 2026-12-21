//! Shell integration (Settings › Tools › Terminal › Shell integration): the
//! shell reports its working directory (OSC 7) at every prompt, so links and
//! new splits resolve against the directory the user `cd`-ed into, and marks
//! where a command starts and ends (OSC 133 C / D), so the tab shows the
//! running program's title only while one runs. The end mark carries the
//! command's exit status (`OSC 133;D;<status>`), so a finished long-running
//! command can be reported as finished or failed. The prompt's end (OSC 133 B)
//! tells the terminal where the typed command starts, for running recognised
//! commands with the IDE.
//!
//! zsh starts with `ZDOTDIR` pointing at generated startup files that source
//! the user's own ones first; bash gets an `--init-file` that replays the
//! login sequence; fish gets an `--init-command`. The generated `.zshrc` hands
//! `ZDOTDIR` (and, if a startup file resolved it against the generated
//! directory, `HISTFILE`) back to the user for login shells too, so history
//! lands in `~/.zsh_history` despite the `zsh -l` start.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ZSHENV: &str = r#"# GitIDEA shell integration (generated)
_gitidea_dir=$ZDOTDIR
ZDOTDIR=${GITIDEA_USER_ZDOTDIR:-$HOME}
[[ -f $ZDOTDIR/.zshenv ]] && . $ZDOTDIR/.zshenv
GITIDEA_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$_gitidea_dir
"#;

const ZPROFILE: &str = r#"# GitIDEA shell integration (generated)
ZDOTDIR=$GITIDEA_USER_ZDOTDIR
[[ -f $ZDOTDIR/.zprofile ]] && . $ZDOTDIR/.zprofile
GITIDEA_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$_gitidea_dir
"#;

const ZSHRC: &str = r#"# GitIDEA shell integration (generated)
ZDOTDIR=$GITIDEA_USER_ZDOTDIR
[[ -f $ZDOTDIR/.zshrc ]] && . $ZDOTDIR/.zshrc
GITIDEA_USER_ZDOTDIR=$ZDOTDIR
ZDOTDIR=$_gitidea_dir
# $PWD as a URL path in _gitidea_url: every byte outside [/._~A-Za-z0-9-] percent-encoded, so
# `#`, `?` and `%` in a folder's name stay part of the path.
_gitidea_url_path() {
  emulate -L zsh
  local LC_ALL=C i c
  _gitidea_url=
  for (( i = 1; i <= ${#PWD}; ++i )); do
    c=$PWD[i]
    if [[ $c == [/._~A-Za-z0-9-] ]]; then _gitidea_url+=$c
    else printf -v c '%%%02X' "'$c"; _gitidea_url+=$c; fi
  done
}
_gitidea_osc7() { local _gitidea_status=$?; _gitidea_url_path; printf '\e]133;D;%s\a\e]7;file://%s%s\a\e]133;GitIDEA;Env;VIRTUAL_ENV=%s\a\e]133;GitIDEA;Env;CONDA_PREFIX=%s\a\e]133;GitIDEA;Env;PATH=%s\a' "$_gitidea_status" "${HOST}" "${_gitidea_url}" "${VIRTUAL_ENV-}" "${CONDA_PREFIX-}" "${PATH}" }
_gitidea_preexec() { printf '\e]133;C\a' }
# First, so the command counts as finished before other hooks set the prompt's title.
precmd_functions=(_gitidea_osc7 ${precmd_functions:#_gitidea_osc7})
preexec_functions+=(_gitidea_preexec)
# The line editor starts once the prompt is drawn: the typed command begins here.
_gitidea_prompt_end() { printf '\e]133;B\a' }
zle -N _gitidea_prompt_end
autoload -Uz add-zle-hook-widget 2>/dev/null && add-zle-hook-widget line-init _gitidea_prompt_end
# Run Highlighted Command empties the line with this key, in emacs and vi modes alike.
_gitidea_clear_line() { BUFFER= }
zle -N _gitidea_clear_line
for _gitidea_map in emacs viins vicmd; do bindkey -M $_gitidea_map '\e[9999~' _gitidea_clear_line; done
unset _gitidea_map
# Startup files that ran before this one (e.g. /etc/zshrc's
# HISTFILE=${ZDOTDIR:-$HOME}/.zsh_history) resolved HISTFILE against this
# generated directory, since GitIDEA starts zsh as a login shell (-l) and the
# restore below used to be gated on non-login. Hand both back to the user: a
# HISTFILE they configured themselves is never under $_gitidea_dir and is kept.
if [[ $HISTFILE == "$_gitidea_dir"/* ]]; then
  HISTFILE=${GITIDEA_USER_ZDOTDIR:-$HOME}/.zsh_history
fi
ZDOTDIR=${GITIDEA_USER_ZDOTDIR:-$HOME}
unset GITIDEA_USER_ZDOTDIR _gitidea_dir
"#;

const ZLOGIN: &str = r#"# GitIDEA shell integration (generated)
ZDOTDIR=${GITIDEA_USER_ZDOTDIR:-$HOME}
[[ -f $ZDOTDIR/.zlogin ]] && . $ZDOTDIR/.zlogin
unset GITIDEA_USER_ZDOTDIR _gitidea_dir
"#;

const BASHRC: &str = r#"# GitIDEA shell integration (generated)
if [ "${GITIDEA_LOGIN:-}" = 1 ]; then
  unset GITIDEA_LOGIN
  [ -f /etc/profile ] && . /etc/profile
  if [ -f ~/.bash_profile ]; then . ~/.bash_profile
  elif [ -f ~/.bash_login ]; then . ~/.bash_login
  elif [ -f ~/.profile ]; then . ~/.profile
  fi
else
  [ -f ~/.bashrc ] && . ~/.bashrc
fi
# Git Bash / MSYS2 (`pwd -W`): report the Windows directory, `/C:/dir` (no subshell for
# drive paths). Their `PATH` is in MSYS form, which Windows programs can't use: not reported.
if __gitidea_root=$(builtin pwd -W 2>/dev/null) && [ -n "$__gitidea_root" ]; then
  __gitidea_where() {
    if [[ $PWD =~ ^/([a-zA-Z])(/.*)?$ ]]; then __gitidea_dir="/${BASH_REMATCH[1]^^}:${BASH_REMATCH[2]:-/}"
    else __gitidea_dir="/$(builtin pwd -W)"; fi
    __gitidea_path=
  }
else
  __gitidea_where() { __gitidea_dir=$PWD; __gitidea_path=$PATH; }
fi
unset __gitidea_root
# __gitidea_dir as a URL path in __gitidea_url: every byte outside [/._~A-Za-z0-9-] percent-encoded,
# so `#`, `?` and `%` in a folder's name stay part of the path. In the C locale a character is a
# byte; bash 3.2 reads one above 127 as a negative number, hence the `& 255`.
__gitidea_url_path() {
  local LC_ALL=C i c
  __gitidea_url=
  for (( i = 0; i < ${#__gitidea_dir}; i++ )); do
    c=${__gitidea_dir:i:1}
    case $c in
      [/._~A-Za-z0-9-]) __gitidea_url+=$c ;;
      *) printf -v c '%d' "'$c"; printf -v c '%%%02X' $((c & 255)); __gitidea_url+=$c ;;
    esac
  done
}
__gitidea_osc7() { local __gitidea_status=$?; __gitidea_where; __gitidea_url_path; printf '\e]133;D;%s\a\e]7;file://%s%s\a\e]133;GitIDEA;Env;VIRTUAL_ENV=%s\a\e]133;GitIDEA;Env;CONDA_PREFIX=%s\a\e]133;GitIDEA;Env;PATH=%s\a' "$__gitidea_status" "${HOSTNAME}" "${__gitidea_url}" "${VIRTUAL_ENV-}" "${CONDA_PREFIX-}" "${__gitidea_path}"; }
case ";${PROMPT_COMMAND:-};" in
  *";__gitidea_osc7;"*) ;;
  *) PROMPT_COMMAND="__gitidea_osc7${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
esac
# PS0 (bash 4.4+) prints before each command runs.
case "${PS0:-}" in
  *'133;C'*) ;;
  *) PS0="${PS0:-}\e]133;C\a" ;;
esac
# Last in PROMPT_COMMAND, after anything that rebuilds PS1 (starship…): the prompt's end.
__gitidea_prompt_end() {
  case "$PS1" in
    *'133;B'*) ;;
    *) PS1="${PS1}\[\e]133;B\a\]" ;;
  esac
}
# Drop trailing ";" and spaces first: "a; ;b" is a syntax error in PROMPT_COMMAND.
__gitidea_pc="${PROMPT_COMMAND:-}"
while :; do
  case "$__gitidea_pc" in
    *\;|*[[:space:]]) __gitidea_pc="${__gitidea_pc%?}" ;;
    *) break ;;
  esac
done
PROMPT_COMMAND="${__gitidea_pc:+$__gitidea_pc;}__gitidea_prompt_end"
unset __gitidea_pc
# Run Highlighted Command empties the line with this key, in emacs and vi modes alike.
if [ -n "${BLE_VERSION-}" ]; then
  # ble.sh decodes CSI sequences itself, so a readline bind of this one never fires
  # (and vi_nmap has no kill-whole-line). Map it to F20 and bind that in ble.sh's keymaps.
  ble-bind --csi '9999~' f20
  ble-bind -m emacs -f f20 kill-line
  ble-bind -m vi_imap -f f20 kill-line
  ble-bind -m vi_nmap -f f20 vi_nmap/kill-current-line
else
  for __gitidea_map in emacs vi-insert vi-command; do bind -m "$__gitidea_map" '"\e[9999~": kill-whole-line'; done
  unset __gitidea_map
fi
"#;

const FISH_INIT: &str = concat!(
    r#"function __gitidea_osc7 --on-event fish_prompt; printf '\e]133;D;%s\a\e]7;file://%s%s\a\e]133;GitIDEA;Env;VIRTUAL_ENV=%s\a\e]133;GitIDEA;Env;CONDA_PREFIX=%s\a\e]133;GitIDEA;Env;PATH=%s\a' "$status" "$hostname" (string escape --style=url -- $PWD) "$VIRTUAL_ENV" "$CONDA_PREFIX" (string join : $PATH); end; "#,
    r#"function __gitidea_preexec --on-event fish_preexec; printf '\e]133;C\a'; end; "#,
    r#"if functions -q fish_prompt; functions -c fish_prompt __gitidea_fish_prompt; "#,
    r#"function fish_prompt; __gitidea_fish_prompt; printf '\e]133;B\a'; end; end; "#,
    r#"bind \e\[9999\~ 'commandline ""' 2>/dev/null; bind -M insert \e\[9999\~ 'commandline ""' 2>/dev/null"#,
);

/// Wraps `Clear-Host` (and `cls`) to also clear the scrollback. Read through the function
/// drive and redefined as a plain function: `Get-Command` and `.GetNewClosure()` made
/// every Windows PowerShell 5.1 terminal reach its prompt ~90 ms later.
const POWERSHELL_INIT: &str = r#"$global:__gitideaClearHost = ${function:Clear-Host}; function global:Clear-Host { & $global:__gitideaClearHost @args; [Console]::Write([char]27 + ']133;GitIDEA;ClearScrollback' + [char]7) }"#;

const POWERSHELL_ARGS: [&str; 5] = ["-ExecutionPolicy", "Bypass", "-NoExit", "-Command", POWERSHELL_INIT];

/// Directory holding the generated startup files (written on demand). Keyed by the scripts'
/// content as well as the version, so builds with different scripts (a dev build next to a
/// release, two checkouts on one machine) never rewrite each other's files under a starting shell.
fn scripts_dir() -> std::io::Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (ZSHENV, ZPROFILE, ZSHRC, ZLOGIN, BASHRC).hash(&mut hasher);
    ide_core::private_temp::dir(&format!("shell-integration-{}-{:016x}", env!("CARGO_PKG_VERSION"), hasher.finish()))
}

/// Writes through a temporary file and a rename, so a shell (or another process doing the
/// same) never reads a half-written script.
fn write_if_changed(path: &Path, content: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|c| c == content) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Adjusts how `shell` is started so it reports its cwd. `args` are the
/// resolved arguments; returns `false` (leaving everything untouched) for
/// shells without integration or when the scripts cannot be written.
pub(crate) fn apply(shell_name: &str, args: &mut Vec<String>, env: &mut BTreeMap<String, String>) -> bool {
    if cfg!(windows) && (shell_name.eq_ignore_ascii_case("pwsh") || shell_name.eq_ignore_ascii_case("powershell")) {
        if !args.is_empty() {
            return false;
        }
        // Process-scope Bypass, so npm.ps1 and other script shims run under the default
        // Restricted policy; a Group Policy setting still takes precedence.
        args.extend(POWERSHELL_ARGS.map(Into::into));
        return true;
    }
    // Windows: Git Bash and MSYS2's bash read the same script. Its process tree can't tell
    // whether a command runs (MSYS breaks the Windows parent chain): its marks do.
    let windows_bash = cfg!(windows) && shell_name.eq_ignore_ascii_case("bash");
    if !cfg!(unix) && !windows_bash {
        return false;
    }
    let shell_name = if windows_bash { "bash" } else { shell_name };
    let result = match shell_name {
        "zsh" => (|| -> std::io::Result<()> {
            let zdir = scripts_dir()?.join("zsh");
            write_if_changed(&zdir.join(".zshenv"), ZSHENV)?;
            write_if_changed(&zdir.join(".zprofile"), ZPROFILE)?;
            write_if_changed(&zdir.join(".zshrc"), ZSHRC)?;
            write_if_changed(&zdir.join(".zlogin"), ZLOGIN)?;
            let user = env.get("ZDOTDIR").cloned().or_else(|| std::env::var("ZDOTDIR").ok()).filter(|v| !v.is_empty());
            if let Some(user) = user {
                env.insert("GITIDEA_USER_ZDOTDIR".into(), user);
            }
            env.insert("ZDOTDIR".into(), zdir.to_string_lossy().into_owned());
            Ok(())
        })(),
        "bash" => {
            // Only plain interactive starts (`bash` / `bash -l`); explicit scripts keep their arguments.
            if args.iter().any(|a| a != "-l" && a != "--login" && a != "-i") {
                return false;
            }
            (|| -> std::io::Result<()> {
                let rc = scripts_dir()?.join("bash").join("gitidea.bashrc");
                write_if_changed(&rc, BASHRC)?;
                if args.iter().any(|a| a == "-l" || a == "--login") {
                    env.insert("GITIDEA_LOGIN".into(), "1".into());
                }
                // MSYS bash reads `C:/dir/file`; backslashes would be escapes to it.
                let rc = if cfg!(windows) {
                    rc.to_string_lossy().replace('\\', "/")
                } else {
                    rc.to_string_lossy().into_owned()
                };
                *args = vec!["--init-file".into(), rc, "-i".into()];
                Ok(())
            })()
        }
        "fish" => {
            args.push("--init-command".into());
            args.push(FISH_INIT.into());
            Ok(())
        }
        _ => return false,
    };
    match result {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("shell integration unavailable: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_end_reports_the_exit_status() {
        // The D mark carries the shell's exit status (`OSC 133;D;<status>`), so
        // a finished long-running command can be told from a failed one.
        // zsh and bash read `$?`, fish `$status`, each at hook entry before any
        // other command runs.
        assert!(ZSHRC.contains(r"\e]133;D;%s\a") && ZSHRC.contains("_gitidea_osc7() { local _gitidea_status=$?;"));
        assert!(BASHRC.contains(r"\e]133;D;%s\a") && BASHRC.contains("__gitidea_osc7() { local __gitidea_status=$?;"));
        assert!(FISH_INIT.contains(r"\e]133;D;%s\a") && FISH_INIT.contains("\"$status\""));
    }

    #[test]
    fn prompt_end_is_marked() {
        // OSC 133 B after the prompt: where the typed command starts (run in real shells in lib.rs).
        assert!(ZSHRC.contains(r"printf '\e]133;B\a'") && ZSHRC.contains("add-zle-hook-widget line-init"));
        assert!(BASHRC.contains(r#"PS1="${PS1}\[\e]133;B\a\]""#));
        assert!(FISH_INIT.contains(r"__gitidea_fish_prompt; printf '\e]133;B\a'"));
        // The Python environment and the line-clearing key, in every shell.
        for script in [ZSHRC, BASHRC, FISH_INIT] {
            assert!(script.contains(r"\e]133;GitIDEA;Env;VIRTUAL_ENV=%s\a\e]133;GitIDEA;Env;CONDA_PREFIX=%s\a"));
            assert!(script.contains("9999"));
        }
    }

    #[test]
    fn fish_percent_encodes_the_directory() {
        // zsh and bash run with `cd` into such folders in lib.rs; fish encodes with its own escape.
        assert!(FISH_INIT.contains(r"\e]7;file://%s%s\a") && FISH_INIT.contains("(string escape --style=url -- $PWD)"));
    }

    #[test]
    fn powershell_clear_integration_only_changes_plain_windows_starts() {
        for shell in ["pwsh", "powershell", "PwSh"] {
            let mut args = Vec::new();
            let mut env = BTreeMap::new();
            assert_eq!(apply(shell, &mut args, &mut env), cfg!(windows));
            if cfg!(windows) {
                assert_eq!(args, ["-ExecutionPolicy", "Bypass", "-NoExit", "-Command", POWERSHELL_INIT]);
            } else {
                assert!(args.is_empty());
            }
            let mut explicit = vec!["-NoProfile".into()];
            assert!(!apply(shell, &mut explicit, &mut env));
            assert_eq!(explicit, ["-NoProfile"]);
        }
    }

    #[test]
    fn bash_gets_init_file_and_login_flag() {
        // Windows too: Git Bash and MSYS2 (`Bash.exe` names it as well).
        for shell in ["bash", if cfg!(windows) { "Bash" } else { "bash" }] {
            let mut args = vec!["-l".to_owned()];
            let mut env = BTreeMap::new();
            assert!(apply(shell, &mut args, &mut env));
            assert_eq!(args[0], "--init-file");
            assert!(Path::new(&args[1]).is_file());
            // MSYS bash would read backslashes as escapes.
            assert!(!args[1].contains('\\'), "{}", args[1]);
            assert_eq!(env.get("GITIDEA_LOGIN").map(String::as_str), Some("1"));
        }
    }

    #[test]
    fn scripts_are_left_alone() {
        let mut args = vec!["-c".to_owned(), "echo hi".to_owned()];
        let mut env = BTreeMap::new();
        assert!(!apply("bash", &mut args, &mut env));
        assert_eq!(args, vec!["-c", "echo hi"]);
        assert!(!apply("tcsh", &mut args, &mut env));
    }

    #[test]
    fn zsh_points_zdotdir_at_generated_files() {
        if cfg!(windows) {
            return; // Unix paths and shells
        }
        let mut args = vec!["-l".to_owned()];
        let mut env = BTreeMap::from([("ZDOTDIR".to_owned(), "/home/me/zsh".to_owned())]);
        assert!(apply("zsh", &mut args, &mut env));
        let dir = PathBuf::from(&env["ZDOTDIR"]);
        assert!(dir.join(".zshrc").is_file());
        assert_eq!(env["GITIDEA_USER_ZDOTDIR"], "/home/me/zsh");
        assert_eq!(args, vec!["-l"]);
    }

    #[test]
    fn zsh_restores_zdotdir_and_histfile_for_login_shells() {
        // GitIDEA starts zsh as a login shell (`zsh -l`), so the restore at the
        // end of the generated .zshrc must not be gated on non-login shells,
        // and HISTFILE resolved against the generated directory (e.g. by
        // /etc/zshrc's `HISTFILE=${ZDOTDIR:-$HOME}/.zsh_history`) must be
        // re-pointed at the user's directory.
        assert!(!ZSHRC.contains("[[ ! -o login ]]"));
        assert!(ZSHRC.contains("HISTFILE=${GITIDEA_USER_ZDOTDIR:-$HOME}/.zsh_history"));
        assert!(ZSHRC.contains("ZDOTDIR=${GITIDEA_USER_ZDOTDIR:-$HOME}"));
        assert!(ZSHRC.contains("unset GITIDEA_USER_ZDOTDIR _gitidea_dir"));
        // Login shells that never read .zshrc (non-interactive ones) restore via .zlogin.
        assert!(ZLOGIN.contains("ZDOTDIR=${GITIDEA_USER_ZDOTDIR:-$HOME}"));
        assert!(ZLOGIN.contains("unset GITIDEA_USER_ZDOTDIR _gitidea_dir"));
        if cfg!(windows) {
            return; // apply() only integrates on Unix
        }
        let mut args = vec!["-l".to_owned()];
        let mut env = BTreeMap::from([("ZDOTDIR".to_owned(), "/home/me/zsh".to_owned())]);
        assert!(apply("zsh", &mut args, &mut env));
        let zshrc = std::fs::read_to_string(PathBuf::from(&env["ZDOTDIR"]).join(".zshrc")).unwrap();
        assert!(zshrc.contains("HISTFILE=${GITIDEA_USER_ZDOTDIR:-$HOME}/.zsh_history"));
    }
}
