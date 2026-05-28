use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::decode::{self, Record, SessionId};
use crate::ScanFormat;

const DEFAULT_SKIP_PREFIXES: &[&str] = &[
    "/proc", "/tmp", "/sys", "/dev", "/run",
];

const DEFAULT_SKIP_DIR_NAMES: &[&str] = &[
    ".git", "target", "node_modules",
];

pub struct Args {
    pub dir: PathBuf,
    pub since: Option<String>,
    pub session: Option<String>,
    pub tool: Option<String>,
    pub recursive: bool,
    pub null: bool,
    pub include_skipped: bool,
    pub format: ScanFormat,
}

pub fn run(args: Args) -> ExitCode {
    if !args.dir.exists() {
        eprintln!("provq: not found: {}", args.dir.display());
        return ExitCode::from(1);
    }
    let cutoff_ns = match args.since.as_deref() {
        None => None,
        Some(s) => match humantime::parse_duration(s) {
            Ok(d) => match boot_offset_for_cutoff(d) {
                Ok(ns) => Some(ns),
                Err(e) => {
                    eprintln!("provq: clock read failed: {}", e);
                    return ExitCode::from(1);
                }
            },
            Err(e) => {
                eprintln!("provq: invalid --since '{}': {}", s, e);
                return ExitCode::from(1);
            }
        },
    };

    let max_depth = if args.recursive { usize::MAX } else { 1 };
    let walk = WalkDir::new(&args.dir).max_depth(max_depth).follow_links(false);
    let mut matched = Vec::new();
    let mut json_records: Vec<serde_json::Value> = Vec::new();

    for entry in walk.into_iter().filter_entry(|e| args.include_skipped || !is_skipped(e.path())) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let record = match decode::read_all(entry.path()) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if !decode::has_any_provfs_xattrs(&record) {
            continue;
        }
        if !match_filters(&record, cutoff_ns, args.session.as_deref(), args.tool.as_deref()) {
            continue;
        }
        match args.format {
            ScanFormat::Json => json_records.push(record_to_json(entry.path(), &record)),
            _ => matched.push((entry.path().to_path_buf(), record)),
        }
    }

    match args.format {
        ScanFormat::Json => {
            let v = serde_json::Value::Array(json_records);
            println!("{}", serde_json::to_string(&v).unwrap());
        }
        ScanFormat::Paths => {
            let mut out = std::io::stdout().lock();
            for (p, _) in &matched {
                if args.null {
                    out.write_all(p.as_os_str().as_encoded_bytes()).ok();
                    out.write_all(b"\0").ok();
                } else {
                    out.write_all(p.as_os_str().as_encoded_bytes()).ok();
                    out.write_all(b"\n").ok();
                }
            }
        }
        ScanFormat::Table => {
            println!("{:50}  {:16}  {:32}  tool", "path", "ts_iso", "session");
            for (p, r) in &matched {
                println!(
                    "{:50}  {:16}  {:32}  {}",
                    truncate(&p.display().to_string(), 50),
                    r.ts_iso.as_deref().unwrap_or("-"),
                    truncate(&session_short(r.session.as_ref()), 32),
                    r.tool.as_deref().unwrap_or("-"),
                );
            }
        }
    }
    ExitCode::from(0)
}

fn is_skipped(path: &Path) -> bool {
    let s = path.to_string_lossy();
    for prefix in DEFAULT_SKIP_PREFIXES {
        if s.starts_with(prefix) {
            return true;
        }
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if DEFAULT_SKIP_DIR_NAMES.contains(&name) {
            return true;
        }
    }
    false
}

fn match_filters(
    r: &Record,
    cutoff_ns: Option<u64>,
    session_filter: Option<&str>,
    tool_filter: Option<&str>,
) -> bool {
    if let Some(cutoff) = cutoff_ns {
        let Some(ts) = r.ts_ns_boot else { return false };
        if ts < cutoff {
            return false;
        }
    }
    if let Some(want) = session_filter {
        let Some(s) = &r.session else { return false };
        if !session_matches(s, want) {
            return false;
        }
    }
    if let Some(want) = tool_filter {
        let Some(t) = &r.tool else { return false };
        if !t.contains(want) {
            return false;
        }
    }
    true
}

fn session_matches(s: &SessionId, want: &str) -> bool {
    match s {
        SessionId::Hex { hex } => hex.eq_ignore_ascii_case(want),
        SessionId::Comm { comm, pid, uid } => {
            want == format!("comm:{}:pid:{}:uid:{}", comm, pid, uid).as_str()
        }
        SessionId::Raw { bytes_hex } => bytes_hex.eq_ignore_ascii_case(want),
    }
}

fn record_to_json(path: &Path, r: &Record) -> serde_json::Value {
    serde_json::json!({
        "path": path.display().to_string(),
        "session": r.session,
        "ts_ns_boot": r.ts_ns_boot,
        "ts_iso": r.ts_iso,
        "tool": r.tool,
        "other": r.other,
    })
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n { s.to_string() } else { format!("{}…", &s[..n.saturating_sub(1)]) }
}

fn session_short(s: Option<&SessionId>) -> String {
    match s {
        None => "-".into(),
        Some(SessionId::Hex { hex }) => hex.chars().take(16).collect(),
        Some(SessionId::Comm { comm, pid, uid }) => format!("comm:{}:{}:{}", comm, pid, uid),
        Some(SessionId::Raw { bytes_hex }) => format!("raw:{}", bytes_hex.chars().take(12).collect::<String>()),
    }
}

/// Compute the ns-since-boot cutoff corresponding to (now - duration).
fn boot_offset_for_cutoff(window: Duration) -> std::io::Result<u64> {
    let btime = read_btime_sec()?;
    let now_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let cutoff_epoch = now_epoch.saturating_sub(window);
    let cutoff_offset_sec = cutoff_epoch.as_secs().saturating_sub(btime);
    Ok(cutoff_offset_sec.saturating_mul(1_000_000_000))
}

fn read_btime_sec() -> std::io::Result<u64> {
    let stat = std::fs::read_to_string("/proc/stat")?;
    for line in stat.lines() {
        if let Some(rest) = line.strip_prefix("btime ") {
            if let Ok(n) = rest.trim().parse::<u64>() {
                return Ok(n);
            }
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::NotFound, "btime missing"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn skipped_by_prefix() {
        assert!(is_skipped(&PathBuf::from("/tmp/anything")));
        assert!(is_skipped(&PathBuf::from("/proc/1/status")));
        assert!(!is_skipped(&PathBuf::from("/home/jsy/code")));
    }

    #[test]
    fn skipped_by_dir_name() {
        assert!(is_skipped(&PathBuf::from("/home/jsy/proj/target")));
        assert!(is_skipped(&PathBuf::from("/home/jsy/proj/.git")));
        assert!(is_skipped(&PathBuf::from("/home/jsy/proj/node_modules")));
        assert!(!is_skipped(&PathBuf::from("/home/jsy/proj/src")));
    }

    #[test]
    fn session_match_hex_case_insensitive() {
        let s = SessionId::Hex { hex: "deadbeef".into() };
        assert!(session_matches(&s, "DEADBEEF"));
        assert!(!session_matches(&s, "cafebabe"));
    }
}
