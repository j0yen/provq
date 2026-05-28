# Changelog

## v0.1.0 — 2026-05-28

Initial release. File → session provenance query CLI.

- `provq show <path>` decodes `user.prov.session`, `user.prov.ts`,
  `user.prov.tool` xattrs into JSON, table, or raw output.
- `provq scan <dir>` walks a directory tree and filters by
  `--since <duration>`, `--session <id>`, `--tool <name>`.
- Default skip-prefixes mirror the provfs LSM (`/proc`, `/tmp`,
  `/sys`, `/dev`, `/run`, `.git`, `target`, `node_modules`);
  `--include-skipped` opts in.
- `-z/--null` emits NUL-terminated paths for `xargs -0` pipelines.
- Decodes 16-byte agentns session ids, the `comm:<name>:pid:<n>:uid:<n>`
  fallback shape, and unknown forms as `raw:<hex>`.
- Exit codes: `0` ok; `1` missing file; `2` no provfs xattrs;
  `3` xattr read denied.

ACs 1, 3, 8, 9 verified by `cargo test` (18 tests green).
AC2 verified against fixture xattrs written by the `xattr` crate
(FUSE-overlay analogue). ACs 4–7 are boot-gated; they verify under
`linux-wintermute` once the provfs LSM is stamping live xattrs.
