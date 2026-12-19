//! `file:` 统一资源标识与本地路径的双向转换。
//!
//! 语言服务器只认统一资源标识，本地文件要落回路径。转换按 RFC 8089 的 `file:`
//! 形式：路径分隔符统一为正斜杠，盘符后只留一个斜杠。

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use std::path::{Path, PathBuf};

/// 路径中需要转义的字符；正斜杠与盘符冒号保持字面量。
const PATH_LITERALS: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// 统一资源标识的协议前缀。
pub const FILE_SCHEME: &str = "file://";

/// 本地路径转 `file:` 统一资源标识。
///
/// 盘符路径 `F:/a/b` 得到 `file:///F:/a/b`：盘符后只有一个斜杠，写成两个斜杠
/// 的语言服务器会解析不出包信息。
pub fn path_to_uri(path: &Path) -> String {
    let text = path_text(path);
    if let Some(rest) = text.strip_prefix("//") {
        // 共享名：`//server/share/p` 变成 `file://server/share/p`。
        return format!("{}{}", FILE_SCHEME, rest);
    }
    let mut out = String::from(FILE_SCHEME);
    if !text.starts_with('/') {
        out.push('/');
    }
    out.push_str(&utf8_percent_encode(&text, PATH_LITERALS).to_string());
    out
}

/// `file:` 统一资源标识转本地路径；其它协议返回 `None`。
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix(FILE_SCHEME)?;
    // `file:///…` 的主机段为空，`file://host/…` 的主机段是共享名。
    let (host, path) = match rest.find('/') {
        Some(0) => ("", rest),
        Some(index) => (&rest[..index], &rest[index..]),
        None => return None,
    };
    let decoded = percent_decode_str(path).decode_utf8().ok()?;
    let text = decoded.as_ref();
    if !host.is_empty() {
        // 共享名只有 Windows 上有对应写法。
        #[cfg(windows)]
        {
            return Some(PathBuf::from(format!(r"\{host}{text}")));
        }
        #[cfg(not(windows))]
        {
            let _ = host;
            return None;
        }
    }
    #[cfg(windows)]
    {
        // `file:///F:/a` 里第三个斜杠属于主机段，不是路径的一部分。
        if let Some(rest) = text.strip_prefix('/')
            && rest.as_bytes().get(1) == Some(&b':')
        {
            return Some(PathBuf::from(rest));
        }
    }
    Some(PathBuf::from(text))
}

/// 本地路径的统一文本形式：正斜杠分隔，去掉 Windows 的扩展长度前缀。
#[cfg(windows)]
fn path_text(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let raw = raw.as_ref();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return format!("//{}", rest.replace('\\', "/"));
    }
    match raw.strip_prefix(r"\\?\") {
        Some(rest) => rest.replace('\\', "/"),
        None => raw.replace('\\', "/"),
    }
}

/// 本地路径的统一文本形式：正斜杠分隔。
#[cfg(not(windows))]
fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod uri_tests {
    use super::*;

    /// 盘符路径的资源标识里，盘符后只有一个斜杠。
    #[cfg(windows)]
    #[test]
    fn windows_drive_paths_keep_one_slash_after_the_colon() {
        let uri = path_to_uri(Path::new("F:/binance-wangge-go/main.go"));
        assert_eq!(uri, "file:///F:/binance-wangge-go/main.go");
        assert!(!uri.contains("F://"), "盘符后不能有两个斜杠: {uri}");
    }

    /// 盘符路径与资源标识往返后仍是同一个路径。
    #[cfg(windows)]
    #[test]
    fn round_trips_a_windows_drive_path() {
        let path = Path::new("F:/binance-wangge-go/main.go");
        assert_eq!(uri_to_path(&path_to_uri(path)).as_deref(), Some(path));
    }

    /// 空格与百分号按 RFC 8089 转义，往返后还原。
    #[test]
    fn escapes_and_restores_spaces_and_percent_signs() {
        let path = Path::new("/tmp/a b%c.go");
        let uri = path_to_uri(path);
        assert_eq!(uri, "file:///tmp/a%20b%25c.go");
        assert_eq!(uri_to_path(&uri).as_deref(), Some(path));
    }

    /// 其它协议不是本地路径。
    #[test]
    fn rejects_other_schemes() {
        assert_eq!(uri_to_path("jdt://contents/Foo.class"), None);
    }
}
