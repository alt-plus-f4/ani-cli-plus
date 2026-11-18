//! Small helpers shared by everything: cache freshness, atomic files, text and number formatting.

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// true when the file exists, is not empty and is younger than `minutes`
pub fn fresh(path: &Path, minutes: u64) -> bool {
    match fs::metadata(path) {
        Ok(m) if m.len() > 0 => m
            .modified()
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|age| age < Duration::from_secs(minutes * 60))
            .unwrap_or(true),
        _ => false,
    }
}

/// POSIX `cksum` (CRC-32/CKSUM): cache file names are the same as the shell version's, so both share one cache
pub fn cksum(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 };
            }
            *e = c;
        }
        t
    });
    let mut crc: u32 = 0;
    for &b in data {
        crc = (crc << 8) ^ t[(((crc >> 24) as u8) ^ b) as usize];
    }
    let mut len = data.len();
    while len > 0 {
        crc = (crc << 8) ^ t[(((crc >> 24) as u8) ^ (len as u8)) as usize];
        len >>= 8;
    }
    !crc
}

pub fn hash_of(s: &str) -> String {
    cksum(s.as_bytes()).to_string()
}

pub fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// lines of a file (none when it does not exist)
pub fn lines(path: &Path) -> Vec<String> {
    read(path).map(|s| s.lines().map(str::to_string).collect()).unwrap_or_default()
}

/// writes through a temp file + rename, so another ani running at the same time never reads half a file
pub fn write_atomic(path: &Path, data: &str) -> bool {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    match fs::File::create(&tmp).and_then(|mut f| f.write_all(data.as_bytes())) {
        Ok(()) => fs::rename(&tmp, path).is_ok(),
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            false
        }
    }
}

pub fn append(path: &Path, line: &str) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// jq's @uri: everything but A-Z a-z 0-9 - _ . ~ is percent-encoded
pub fn uri(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// lower case with everything but a-z 0-9 removed: how titles are compared
pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

pub fn unescape_html(s: &str) -> String {
    s.replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub fn strip_tags(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => o.push(c),
            _ => {}
        }
    }
    o
}

/// tabs and newlines become spaces (fields of the tab-separated cache files)
pub fn flat(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c }).collect()
}

pub fn after<'a>(s: &'a str, m: &str) -> &'a str {
    s.find(m).map(|i| &s[i + m.len()..]).unwrap_or("")
}

pub fn upto<'a>(s: &'a str, m: &str) -> &'a str {
    s.find(m).map(|i| &s[..i]).unwrap_or(s)
}

/// the text between a and b ("" when a is missing, the rest when b is)
pub fn between<'a>(s: &'a str, a: &str, b: &str) -> &'a str {
    let t = after(s, a);
    if t.is_empty() {
        ""
    } else {
        upto(t, b)
    }
}

/// a json value as text the way jq's string interpolation prints it ("" for null)
pub fn vstr(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 {
                    return format!("{}", f as i64);
                }
            }
            n.to_string()
        }
        other => other.to_string(),
    }
}

/// `a // b` in jq: the first value that is not null or false
pub fn alt<'a>(vals: &[&'a Value]) -> &'a Value {
    for v in vals {
        if !matches!(v, Value::Null | Value::Bool(false)) {
            return v;
        }
    }
    &Value::Null
}

/// "4.5" -> 4.5, "4" -> 4, anything else -> null (jq's tonumber? // null)
pub fn num(s: &str) -> Value {
    let s = s.trim();
    if let Ok(i) = s.parse::<i64>() {
        return Value::from(i);
    }
    match s.parse::<f64>() {
        Ok(f) if f.is_finite() => serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

pub fn fnum(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

/// awk-style equality: numbers compare as numbers ("5" == "5.0"), anything else as text
pub fn same_ep(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// seconds -> "3:46"
pub fn mmss(secs: f64) -> String {
    let s = secs.max(0.0);
    format!("{}:{:02}", (s / 60.0) as i64, (s % 60.0) as i64)
}

/// "2024-05-01T12:00:00" (UTC) -> epoch seconds
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 10 {
        return None;
    }
    let p = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p(0..4)?, p(5..7)?, p(8..10)?);
    let (hh, mm, ss) = if b.len() >= 19 { (p(11..13)?, p(14..16)?, p(17..19)?) } else { (0, 0, 0) };
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

/// "2026-11-18 16:02:03" in UTC (for logs)
pub fn stamp() -> String {
    let t = now() as i64;
    let (days, rem) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let Some(v) = val(c) else { continue };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

/// url-safe base64 without padding
pub fn b64_url(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..=ch.len() {
            o.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

/// is `cmd` on PATH (or an existing path)? returns the full path
pub fn which(cmd: &str) -> Option<String> {
    let p = Path::new(cmd);
    if p.components().count() > 1 {
        return if p.exists() { Some(cmd.to_string()) } else { None };
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into()).split(';').map(|e| e.to_lowercase()).chain([String::new()]).collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
        for e in &exts {
            let f = dir.join(format!("{cmd}{e}"));
            if f.is_file() {
                return Some(f.to_string_lossy().to_string());
            }
        }
    }
    None
}

pub fn have(cmd: &str) -> bool {
    which(cmd).is_some()
}

pub fn random_string(n: usize, alphabet: &[u8]) -> String {
    let mut buf = vec![0u8; n];
    if getrandom::getrandom(&mut buf).is_err() {
        let seed = now() ^ std::process::id() as u64;
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (seed.wrapping_mul(6364136223846793005).wrapping_add(i as u64 * 1442695040888963407) >> 33) as u8;
        }
    }
    buf.iter().map(|b| alphabet[*b as usize % alphabet.len()] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cksum_matches_posix() {
        assert_eq!(cksum(b"foo"), 2470157969);
        assert_eq!(cksum(b""), 4294967295);
        assert_eq!(cksum(b"frieren"), 3668927085);
    }
    #[test]
    fn helpers() {
        assert_eq!(uri("a b’"), "a%20b%E2%80%99");
        assert_eq!(norm("Frieren: Beyond!"), "frierenbeyond");
        assert_eq!(mmss(226.5), "3:46");
        assert_eq!(parse_iso("1970-01-02T00:00:01"), Some(86401));
        assert_eq!(b64_url(b"ab"), "YWI");
        assert_eq!(b64_decode("aGVsbG8="), b"hello");
        assert!(same_ep("5", "5.0"));
    }
}
