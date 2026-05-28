use std::fs;
use std::process::Command;

use assert_cmd::cargo::CommandCargoExt;
use tempfile::TempDir;

fn write_provfs_xattrs(path: &std::path::Path) -> std::io::Result<()> {
    xattr::set(path, "user.prov.session", &[0xab; 16])?;
    xattr::set(path, "user.prov.ts", &1_500_000_000_000_000_000u64.to_le_bytes())?;
    xattr::set(path, "user.prov.tool", b"cargo")?;
    Ok(())
}

/// AC2 — `show` against fixture xattrs (FUSE-overlay analogue).
#[test]
fn show_emits_valid_json_for_stamped_file() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("hello.txt");
    fs::write(&file, b"hi").unwrap();
    if write_provfs_xattrs(&file).is_err() {
        eprintln!("filesystem doesn't support user.* xattrs; skipping");
        return;
    }
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["show", file.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(parsed["tool"], serde_json::json!("cargo"));
    assert_eq!(parsed["session"]["kind"], serde_json::json!("hex"));
    assert!(parsed["ts_iso"].is_string(), "ts_iso must decode: {:?}", parsed);
}

/// AC3 — no-xattrs file exits 2.
#[test]
fn show_no_xattrs_exits_2() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("clean.txt");
    fs::write(&file, b"clean").unwrap();
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["show", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no provfs xattrs"), "stderr was: {}", stderr);
}

/// AC: missing file exits 1.
#[test]
fn show_missing_exits_1() {
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["show", "/nonexistent/path/probably"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

/// Comm-fallback decoded as structured object.
#[test]
fn show_decodes_comm_fallback() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("comm.txt");
    fs::write(&file, b"x").unwrap();
    if xattr::set(&file, "user.prov.session", b"comm:claude:pid:42:uid:1000").is_err() {
        eprintln!("xattr not supported; skipping");
        return;
    }
    xattr::set(&file, "user.prov.tool", b"sed").ok();
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["show", file.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["session"]["kind"], serde_json::json!("comm"));
    assert_eq!(parsed["session"]["comm"], serde_json::json!("claude"));
    assert_eq!(parsed["session"]["pid"], serde_json::json!(42));
}
