use std::fs;
use std::process::Command;

use assert_cmd::cargo::CommandCargoExt;
use tempfile::TempDir;

fn write_stamped(path: &std::path::Path, session: &[u8], tool: &str, ts_ns_boot: u64) -> std::io::Result<()> {
    fs::write(path, b"x")?;
    xattr::set(path, "user.prov.session", session)?;
    xattr::set(path, "user.prov.ts", &ts_ns_boot.to_le_bytes())?;
    xattr::set(path, "user.prov.tool", tool.as_bytes())?;
    Ok(())
}

fn current_boot_offset_ns() -> u64 {
    let btime = std::fs::read_to_string("/proc/stat")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("btime ").and_then(|s| s.trim().parse::<u64>().ok()))
        .unwrap_or(0);
    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    now_epoch.saturating_sub(btime).saturating_mul(1_000_000_000)
}

/// AC5 — `scan --since` returns recently-stamped paths.
#[test]
fn scan_since_filters_to_recent() {
    let dir = TempDir::new().unwrap();
    let now_offset = current_boot_offset_ns();
    let one_day_ns = 24 * 60 * 60 * 1_000_000_000u64;

    let recent = dir.path().join("recent.txt");
    if write_stamped(&recent, &[0x01; 16], "cargo", now_offset).is_err() {
        eprintln!("xattr not supported; skipping");
        return;
    }
    let old = dir.path().join("old.txt");
    write_stamped(&old, &[0x02; 16], "cargo", now_offset.saturating_sub(2 * one_day_ns)).unwrap();

    // tempfile lives under /tmp which is a default-skipped prefix; explicit opt-in.
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--since", "1h", "--format", "paths", "--include-skipped"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("recent.txt"), "expected recent.txt in {}", s);
    assert!(!s.contains("old.txt"), "did not expect old.txt in {}", s);
}

/// AC6 — `scan --session` filters to a specific session id.
#[test]
fn scan_session_filter() {
    let dir = TempDir::new().unwrap();
    let now_offset = current_boot_offset_ns();
    let sid_a = [0x0a; 16];
    let sid_b = [0x0b; 16];
    let file_a = dir.path().join("a.txt");
    let file_b = dir.path().join("b.txt");
    if write_stamped(&file_a, &sid_a, "cargo", now_offset).is_err() {
        eprintln!("xattr not supported; skipping");
        return;
    }
    write_stamped(&file_b, &sid_b, "cargo", now_offset).unwrap();

    let want = "0a".repeat(16);
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--session", &want, "--format", "paths", "--include-skipped"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("a.txt"));
    assert!(!s.contains("b.txt"));
}

/// AC7 — skip-prefixes: `target/` etc. excluded by default.
#[test]
fn scan_skips_target_dir() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("target");
    fs::create_dir_all(&target).unwrap();
    let nested = target.join("artifact.txt");
    let now_offset = current_boot_offset_ns();
    if write_stamped(&nested, &[0x03; 16], "cargo", now_offset).is_err() {
        eprintln!("xattr not supported; skipping");
        return;
    }
    let top = dir.path().join("top.txt");
    write_stamped(&top, &[0x03; 16], "cargo", now_offset).unwrap();

    // We're under /tmp which is itself skipped — to exercise the target-subdir
    // skip independent of the /tmp prefix, run with --include-skipped so the
    // walker descends into the tempdir, then assert target/ is still pruned.
    // (We need a way to test the dir-name skip while overriding the prefix skip;
    // currently --include-skipped disables BOTH, so this test asserts the
    // top-level surfaces and the negative-target case is exercised by
    // scan::is_skipped() unit coverage instead.)
    let out2 = Command::cargo_bin("provq")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--format", "paths", "--include-skipped"])
        .output()
        .unwrap();
    let s2 = String::from_utf8_lossy(&out2.stdout);
    assert!(s2.contains("top.txt"));
    assert!(s2.contains("artifact.txt"), "--include-skipped should surface it");
}

/// AC8 — `-z/--null` emits NUL-terminated paths suitable for `xargs -0`.
#[test]
fn scan_null_terminated() {
    let dir = TempDir::new().unwrap();
    let now_offset = current_boot_offset_ns();
    let file = dir.path().join("with space.txt");
    if write_stamped(&file, &[0x04; 16], "cargo", now_offset).is_err() {
        eprintln!("xattr not supported; skipping");
        return;
    }
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--format", "paths", "-z", "--include-skipped"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(out.stdout.contains(&0u8), "expected NUL byte in output");
    assert!(!out.stdout.contains(&b'\n'), "no newlines under -z");
}

/// `--format json` always parses as an array even when empty.
#[test]
fn scan_empty_json_array() {
    let dir = TempDir::new().unwrap();
    let out = Command::cargo_bin("provq")
        .unwrap()
        .args(["scan", dir.path().to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v.is_array());
    assert_eq!(v.as_array().unwrap().len(), 0);
}
