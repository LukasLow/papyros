//! Minimal JSON-RPC 2.0 `Content-Length` framing for LSP over stdio.

use std::io::{self, BufRead, Write};

use akku::json::{Object, Value as Json};

/// Read a single JSON-RPC message framed with `Content-Length: N\r\n\r\n`.
/// Returns `Ok(None)` cleanly on EOF.
pub fn read_message(reader: &mut impl BufRead) -> io::Result<Option<Json>> {
    let mut content_length: Option<usize> = None;
    let mut header = String::new();

    loop {
        header.clear();
        let n = reader.read_line(&mut header)?;
        if n == 0 {
            return Ok(None);
        }
        let line = header.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((name, val)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = val.trim().parse::<usize>().ok();
        }
    }

    let Some(len) = content_length else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header"));
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let text = String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let json = akku::json::parse(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    Ok(Some(json))
}

/// Write a JSON-RPC message framed with `Content-Length`.
pub fn write_message(writer: &mut impl Write, msg: &Json) -> io::Result<()> {
    let body = akku::json::to_string(msg);
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

pub fn response_ok(id: Json, result: Json) -> Json {
    let mut obj = Object::new();
    obj.insert("jsonrpc", Json::String("2.0".into()));
    obj.insert("id", id);
    obj.insert("result", result);
    Json::Object(obj)
}

pub fn response_err(id: Json, code: i64, message: &str) -> Json {
    let mut err = Object::new();
    err.insert("code", Json::from(code));
    err.insert("message", Json::String(message.to_string()));
    let mut obj = Object::new();
    obj.insert("jsonrpc", Json::String("2.0".into()));
    obj.insert("id", id);
    obj.insert("error", Json::Object(err));
    Json::Object(obj)
}

pub fn notification(method: &str, params: Json) -> Json {
    let mut obj = Object::new();
    obj.insert("jsonrpc", Json::String("2.0".into()));
    obj.insert("method", Json::String(method.to_string()));
    obj.insert("params", params);
    Json::Object(obj)
}
