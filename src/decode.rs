//! Decode raw provfs xattr bytes into typed records.
//!
//! The provfs LSM stamps three keys:
//! - `user.prov.session`: 16-byte session id (agentns), or ASCII `comm:<name>:pid:<n>:uid:<n>` fallback.
//! - `user.prov.ts`: nanoseconds since boot (little-endian u64).
//! - `user.prov.tool`: utf-8 tool name.

use serde::Serialize;
use std::fs;
use std::path::Path;

pub const KEY_SESSION: &str = "user.prov.session";
pub const KEY_TS: &str = "user.prov.ts";
pub const KEY_TOOL: &str = "user.prov.tool";

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionId {
    Hex { hex: String },
    Comm { comm: String, pid: u32, uid: u32 },
    Raw { bytes_hex: String },
}

#[derive(Debug, Serialize)]
pub struct Record {
    pub session: Option<SessionId>,
    pub ts_ns_boot: Option<u64>,
    pub ts_iso: Option<String>,
    pub tool: Option<String>,
    pub other: Vec<(String, String)>,
}

pub fn decode_session(bytes: &[u8]) -> SessionId {
    if bytes.len() == 16 {
        return SessionId::Hex { hex: hex_encode(bytes) };
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        if let Some(parsed) = parse_comm_fallback(s) {
            return parsed;
        }
    }
    SessionId::Raw { bytes_hex: hex_encode(bytes) }
}

fn parse_comm_fallback(s: &str) -> Option<SessionId> {
    let rest = s.strip_prefix("comm:")?;
    let (comm, rest) = rest.split_once(":pid:")?;
    let (pid_s, rest) = rest.split_once(":uid:")?;
    let pid: u32 = pid_s.parse().ok()?;
    let uid: u32 = rest.parse().ok()?;
    Some(SessionId::Comm { comm: comm.to_string(), pid, uid })
}

pub fn decode_ts_ns(bytes: &[u8]) -> Option<u64> {
    if bytes.len() == 8 {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(bytes);
        return Some(u64::from_le_bytes(buf));
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        if let Ok(n) = s.trim().parse::<u64>() {
            return Some(n);
        }
    }
    None
}

pub fn read_all(path: &Path) -> std::io::Result<Record> {
    let mut session = None;
    let mut ts_ns = None;
    let mut tool = None;
    let mut other = Vec::new();

    for name in xattr::list(path)? {
        let key = name.to_string_lossy().into_owned();
        if !key.starts_with("user.prov.") {
            continue;
        }
        let value = xattr::get(path, &name)?.unwrap_or_default();
        match key.as_str() {
            KEY_SESSION => session = Some(decode_session(&value)),
            KEY_TS => ts_ns = decode_ts_ns(&value),
            KEY_TOOL => tool = Some(String::from_utf8_lossy(&value).into_owned()),
            _ => other.push((key, String::from_utf8_lossy(&value).into_owned())),
        }
    }

    let ts_iso = ts_ns.and_then(|ns| boot_relative_to_iso(ns).ok());

    Ok(Record { session, ts_ns_boot: ts_ns, ts_iso, tool, other })
}

pub fn has_any_provfs_xattrs(record: &Record) -> bool {
    record.session.is_some() || record.ts_ns_boot.is_some() || record.tool.is_some() || !record.other.is_empty()
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn boot_relative_to_iso(ns_since_boot: u64) -> std::io::Result<String> {
    let boot_epoch_sec = read_boot_epoch_sec()?;
    let abs_secs = boot_epoch_sec.saturating_add((ns_since_boot / 1_000_000_000) as i64);
    let sub_ns = (ns_since_boot % 1_000_000_000) as u32;
    Ok(format_unix_iso(abs_secs, sub_ns))
}

fn read_boot_epoch_sec() -> std::io::Result<i64> {
    let stat = fs::read_to_string("/proc/stat")?;
    for line in stat.lines() {
        if let Some(rest) = line.strip_prefix("btime ") {
            if let Ok(n) = rest.trim().parse::<i64>() {
                return Ok(n);
            }
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::NotFound, "btime missing"))
}

fn format_unix_iso(secs: i64, ns: u32) -> String {
    let (y, mo, d, h, mi, s) = civil_from_unix(secs);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:09}Z", y, mo, d, h, mi, s, ns)
}

fn civil_from_unix(secs: i64) -> (i32, u32, u32, u32, u32, u32) {
    // days since 1970-01-01
    let days = secs.div_euclid(86400);
    let mut sod = secs.rem_euclid(86400) as u32;
    let h = sod / 3600;
    sod %= 3600;
    let mi = sod / 60;
    let s = sod % 60;
    let (y, mo, d) = civil_from_days(days);
    (y, mo, d, h, mi, s)
}

// Howard Hinnant's date algorithm.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i32) + (era as i32) * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_session_hex_16b() {
        let id = decode_session(&[0xde, 0xad, 0xbe, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let SessionId::Hex { hex } = id else { panic!("expected hex") };
        assert!(hex.starts_with("deadbeef"));
    }

    #[test]
    fn decode_session_comm_fallback() {
        let id = decode_session(b"comm:claude:pid:1234:uid:1000");
        assert_eq!(
            id,
            SessionId::Comm { comm: "claude".into(), pid: 1234, uid: 1000 }
        );
    }

    #[test]
    fn decode_session_raw_for_unknown() {
        let id = decode_session(b"weird");
        let SessionId::Raw { bytes_hex } = id else { panic!("expected raw") };
        assert_eq!(bytes_hex, "7765697264");
    }

    #[test]
    fn decode_ts_le_u64() {
        let bytes = 123u64.to_le_bytes();
        assert_eq!(decode_ts_ns(&bytes), Some(123));
    }

    #[test]
    fn decode_ts_ascii() {
        assert_eq!(decode_ts_ns(b"4567"), Some(4567));
    }

    #[test]
    fn civil_round_trip_known_dates() {
        let (y, m, d, _, _, _) = civil_from_unix(0);
        assert_eq!((y, m, d), (1970, 1, 1));
        let (y, m, d, h, mi, s) = civil_from_unix(1_700_000_000);
        assert_eq!((y, m, d, h, mi, s), (2023, 11, 14, 22, 13, 20));
    }
}
