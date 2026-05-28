use std::path::Path;
use std::process::ExitCode;

use crate::decode::{self, Record};
use crate::ShowFormat;

pub fn run(path: &Path, format: ShowFormat) -> ExitCode {
    if !path.exists() {
        eprintln!("provq: not found: {}", path.display());
        return ExitCode::from(1);
    }
    if !path.is_file() {
        eprintln!("provq: not a regular file: {}", path.display());
        return ExitCode::from(1);
    }
    let record = match decode::read_all(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("provq: xattr read denied: {}", path.display());
            return ExitCode::from(3);
        }
        Err(e) => {
            eprintln!("provq: read error: {}: {}", path.display(), e);
            return ExitCode::from(1);
        }
    };
    if !decode::has_any_provfs_xattrs(&record) {
        eprintln!("provq: no provfs xattrs on {}", path.display());
        return ExitCode::from(2);
    }
    print_record(path, &record, format);
    ExitCode::from(0)
}

fn print_record(path: &Path, r: &Record, format: ShowFormat) {
    match format {
        ShowFormat::Json => {
            let v = serde_json::json!({
                "path": path.display().to_string(),
                "session": r.session,
                "ts_ns_boot": r.ts_ns_boot,
                "ts_iso": r.ts_iso,
                "tool": r.tool,
                "other": r.other,
            });
            println!("{}", serde_json::to_string(&v).unwrap());
        }
        ShowFormat::Table => {
            println!("path     : {}", path.display());
            println!("session  : {}", session_display(r));
            println!("ts_iso   : {}", r.ts_iso.as_deref().unwrap_or("-"));
            println!("ts_ns    : {}", r.ts_ns_boot.map(|n| n.to_string()).unwrap_or_else(|| "-".into()));
            println!("tool     : {}", r.tool.as_deref().unwrap_or("-"));
            for (k, v) in &r.other {
                println!("{:8} : {}", k, v);
            }
        }
        ShowFormat::Raw => {
            if let Some(s) = &r.session {
                println!("session\t{}", session_display_for(s));
            }
            if let Some(n) = r.ts_ns_boot {
                println!("ts_ns\t{}", n);
            }
            if let Some(iso) = &r.ts_iso {
                println!("ts_iso\t{}", iso);
            }
            if let Some(t) = &r.tool {
                println!("tool\t{}", t);
            }
            for (k, v) in &r.other {
                println!("{}\t{}", k, v);
            }
        }
    }
}

fn session_display(r: &Record) -> String {
    r.session.as_ref().map(session_display_for).unwrap_or_else(|| "-".into())
}

fn session_display_for(s: &decode::SessionId) -> String {
    match s {
        decode::SessionId::Hex { hex } => hex.clone(),
        decode::SessionId::Comm { comm, pid, uid } => format!("comm:{}:pid:{}:uid:{}", comm, pid, uid),
        decode::SessionId::Raw { bytes_hex } => format!("raw:{}", bytes_hex),
    }
}
