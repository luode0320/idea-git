//! JSON-RPC 帧的读写。
//!
//! 语言服务器用标准输入输出传 JSON-RPC 消息，每条消息由「若干头行 + 空行 + JSON 体」
//! 组成。本模块只处理这一层格式：写帧、读帧。它不关心方法名，也不负责请求与响应的配对。

use ide_core::error::ErrorKind;
use ide_core::{IdeError, IdeResult};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// 内容长度头的名字。
pub const CONTENT_LENGTH_HEADER: &str = "Content-Length";

/// 单条消息体的上限：损坏的长度头不该把内存吃光。
pub const MAX_MESSAGE_LEN: usize = 256 * 1024 * 1024;

/// 单行头的上限。
pub const MAX_HEADER_LINE: usize = 8 * 1024;

/// 写出一帧：先写内容长度头与空行，再写 JSON 体。
///
/// [参数] writer：子进程标准输入或测试夹具的写端；body：已序列化的 JSON 文本。
/// [返回] IdeResult<()>：写成功返回 Ok，写失败返回 IO 错误。
/// 最近修改时间：2026-12-18 02:58:10 新增 JSON-RPC 帧写入。
pub async fn write_message<W>(writer: &mut W, body: &str) -> IdeResult<()>
where
    W: AsyncWrite + Unpin,
{
    let bytes = body.as_bytes();
    let header = format!("{}: {}\r\n\r\n", CONTENT_LENGTH_HEADER, bytes.len());
    writer.write_all(header.as_bytes()).await?;
    writer.write_all(bytes).await?;
    writer.flush().await?;
    Ok(())
}

/// 读入一帧：逐行读头直到空行，再按内容长度读出 JSON 体。
///
/// [参数] reader：子进程标准输出或测试夹具的读端。
/// [返回] IdeResult<String>：读成功返回 JSON 体文本；缺长度头、超长或非 UTF-8 时返回协议错误。
/// 最近修改时间：2026-12-18 02:58:10 新增 JSON-RPC 帧读取。
pub async fn read_message<R>(reader: &mut R) -> IdeResult<String>
where
    R: AsyncRead + Unpin,
{
    // 1. 逐行读头，收集原始片段，出错时能说明读到了什么。
    let mut headers: Vec<String> = Vec::new();
    let mut length: Option<usize> = None;
    loop {
        let line = read_header_line(reader).await?;
        if line.is_empty() {
            break;
        }
        if let Some(value) = parse_content_length(&line) {
            length = Some(value);
        }
        headers.push(line);
    }

    // 2. 没有长度头就没有帧边界，只能报错并把读到的头原样带出。
    let Some(length) = length else {
        return Err(IdeError::new(
            ErrorKind::Protocol,
            format!("消息头缺少 {}: {}", CONTENT_LENGTH_HEADER, headers.join(" | ")),
        ));
    };
    if length > MAX_MESSAGE_LEN {
        return Err(IdeError::new(ErrorKind::Protocol, format!("消息体长度 {length} 超过上限 {MAX_MESSAGE_LEN}")));
    }

    // 3. 按长度读出消息体。
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await?;
    String::from_utf8(body).map_err(|error| IdeError::new(ErrorKind::Protocol, format!("消息体不是 UTF-8: {error}")))
}

/// 读一行头，去掉行尾的换行符；空行即消息头结束。
///
/// [参数] reader：帧的读端。
/// [返回] IdeResult<String>：读成功返回行内容（不含换行符）；行过长或读失败时返回错误。
/// 最近修改时间：2026-12-18 02:58:10 新增 JSON-RPC 头行读取。
async fn read_header_line<R>(reader: &mut R) -> IdeResult<String>
where
    R: AsyncRead + Unpin,
{
    let mut line: Vec<u8> = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte).await?;
        if byte[0] == b'\n' {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(String::from_utf8_lossy(&line).into_owned());
        }
        line.push(byte[0]);
        if line.len() > MAX_HEADER_LINE {
            return Err(IdeError::new(ErrorKind::Protocol, format!("消息头单行超过 {MAX_HEADER_LINE} 字节")));
        }
    }
}

/// 解析内容长度头的值；不是这个头则返回 None。
///
/// [参数] line：一行头文本。
/// [返回] Option<usize>：能解析出长度时返回该值，否则返回 None。
/// 最近修改时间：2026-12-18 02:58:10 新增内容长度头解析。
fn parse_content_length(line: &str) -> Option<usize> {
    let (name, value) = line.split_once(':')?;
    if !name.trim().eq_ignore_ascii_case(CONTENT_LENGTH_HEADER) {
        return None;
    }
    value.trim().parse::<usize>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 好帧能还原出原始 JSON 体。
    #[tokio::test]
    async fn reads_back_a_well_formed_frame() {
        let body = r#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let mut buffer = Vec::new();
        write_message(&mut buffer, body).await.unwrap();
        let mut reader = std::io::Cursor::new(buffer);
        assert_eq!(read_message(&mut reader).await.unwrap(), body);
    }

    /// 缺长度头的坏帧返回错误，错误信息带出读到的原始片段。
    #[tokio::test]
    async fn rejects_a_frame_without_a_content_length() {
        let raw = b"Content-Type: application/vscode-jsonrpc\r\n\r\n{}";
        let mut reader = std::io::Cursor::new(raw.to_vec());
        let error = read_message(&mut reader).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Protocol);
        assert!(error.message.contains("Content-Type"), "错误信息要带出原始片段: {}", error.message);
    }

    /// 头里给出超长长度时不分配内存，直接报错。
    #[tokio::test]
    async fn rejects_an_oversized_frame() {
        let raw = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE_LEN + 1);
        let mut reader = std::io::Cursor::new(raw.into_bytes());
        let error = read_message(&mut reader).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Protocol);
        assert!(error.message.contains("上限"), "错误信息要说明超限: {}", error.message);
    }

    /// 写出的帧以长度头开头，空行分隔头与体。
    #[tokio::test]
    async fn writes_a_content_length_header() {
        let mut buffer = Vec::new();
        write_message(&mut buffer, "{}").await.unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.starts_with("Content-Length: 2\r\n\r\n"), "实际写出: {text}");
    }
}
