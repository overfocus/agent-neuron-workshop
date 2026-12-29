//! HTTP on this computer only: one request and its answer, and the head of one that comes in.
use crate::util::Res;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// One request to 127.0.0.1. `wait` is how long it may be silent; none is as long as it takes.
pub fn call(method: &str, port: u16, path: &str, headers: &[(&str, String)], body: Option<&str>, wait: Option<Duration>) -> Res<(u16, String)> {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let e = |e: std::io::Error| e.to_string();
    let mut stream = TcpStream::connect_timeout(&at, wait.unwrap_or(Duration::from_secs(5))).map_err(e)?;
    stream.set_read_timeout(wait).map_err(e)?;
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    for (k, v) in headers {
        head += &format!("{k}: {v}\r\n");
    }
    if let Some(b) = body {
        head += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len());
    }
    stream.write_all(format!("{head}\r\n{}", body.unwrap_or("")).as_bytes()).map_err(e)?;
    let mut from = BufReader::new(stream);
    let (first, headers) = read_head(&mut from)?;
    let status = first.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("that was not an answer")?;
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    let mut out = Vec::new();
    if header("transfer-encoding").is_some_and(|v| v.contains("chunked")) {
        loop {
            let mut size = String::new();
            from.read_line(&mut size).map_err(e)?;
            let n = usize::from_str_radix(size.trim().split(';').next().unwrap_or(""), 16).map_err(|_| "a broken answer")?;
            if n == 0 {
                break;
            }
            from.by_ref().take(n as u64).read_to_end(&mut out).map_err(e)?;
            from.read_line(&mut size).map_err(e)?;
        }
    } else if let Some(n) = header("content-length").and_then(|v| v.parse::<u64>().ok()) {
        from.take(n).read_to_end(&mut out).map_err(e)?;
    } else {
        from.read_to_end(&mut out).map_err(e)?;
    }
    Ok((status, String::from_utf8_lossy(&out).into_owned()))
}

/// The first line and the headers, their names in small letters.
pub fn read_head(from: &mut impl BufRead) -> Res<(String, Vec<(String, String)>)> {
    let mut lines = Vec::new();
    let mut from = from.take(64 * 1024);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("it ended too early".into());
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        lines.push(line.to_string());
    }
    let first = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok((first, lines.iter().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect()))
}
