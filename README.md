# provq

Ask a file which agent session wrote it, and answer it across a whole tree.

The provfs LSM stamps three xattrs on every file closed after a write —
`user.prov.session`, `user.prov.ts`, `user.prov.tool` — skipping `/proc`,
`/tmp`, `.git`, `target`, and `node_modules`. The data is already on disk;
the problem is reading it. `getfattr -d <file>` will dump the raw bytes, but
it has no session filter, no `--since` window, no graceful decode of the
`comm:` fallback, and no recursive shape. So "which files did my last
`/build` session touch" is a question the data can answer and the tooling
can't.

`provq` is the read side: one binary, two subcommands.

- `provq show <path>` decodes the xattrs on one file into JSON, a table, or raw bytes.
- `provq scan <dir> --since 1h --session <id>` walks a tree and keeps only
  the files that match the predicate.

## Install

```
cargo install --path .
```

Lands `provq` in `~/.cargo/bin/`.

## Usage

### Point query

```sh
$ provq show ~/wintermute/recall/Cargo.toml
{"path":"...","session":{"kind":"hex","hex":"…"},"ts_iso":"2026-05-28T10:14:06Z","tool":"cargo","other":[]}

$ provq show ~/wintermute/recall/Cargo.toml --format table
path     : /home/jsy/wintermute/recall/Cargo.toml
session  : abababab…
ts_iso   : 2026-05-28T10:14:06Z
tool     : cargo
```

`--format raw` dumps the undecoded xattr bytes when you need to debug the
stamp itself rather than read it.

Exit codes: `0` on read; `1` on missing file; `2` on file present but
no `user.prov.*` xattrs; `3` on permission denied.

### Predicate sweep

```sh
$ provq scan ~/wintermute --since 1h --format paths
/home/jsy/wintermute/recall/Cargo.toml
/home/jsy/wintermute/recall/src/main.rs

$ provq scan ~ --since 1h --format paths -z | xargs -0 ls -la

$ provq scan ~/wintermute --session abababab…ababab --tool cargo --format json
[{"path":"…","session":{"kind":"hex","hex":"…"},…}, …]
```

Flags:

| flag                | meaning                                                            |
|---------------------|--------------------------------------------------------------------|
| `--since <dur>`     | `1h`, `5m`, `7d`. Files with `user.prov.ts` in the window.         |
| `--session <id>`    | Hex session_id, or `comm:<name>:pid:<n>:uid:<n>` fallback form.    |
| `--tool <name>`     | Substring match on `user.prov.tool`.                               |
| `-r/--recursive`    | Default true. `--no-recursive` for one-level only.                 |
| `-z/--null`         | NUL-terminated paths, suitable for `xargs -0`.                     |
| `--include-skipped` | Walk into `/tmp`, `target/`, `.git/`, `node_modules/`.             |
| `--format`          | `json` (default), `table`, `paths`.                                |

Default skip-prefixes mirror the LSM: `/proc`, `/tmp`, `/sys`, `/dev`,
`/run`, plus the dir-name skips `.git`, `target`, `node_modules`.

## What this does NOT do

- Write xattrs. (The provfs LSM and FUSE overlay do that.)
- Maintain a database. The provfs xattrs ARE the database.
- Join across sessions or aggregate counters.
  (`session-postmortem` does that join.)

## Schema

`provq` consumes the schema written by the provfs FUSE overlay
(`~/wintermute/provfs/`) and the in-kernel provfs LSM
(`~/wintermute/provfs/lsm/`):

- `user.prov.session` — 16 raw bytes (agentns session_id) or ASCII
  `comm:<name>:pid:<n>:uid:<n>` fallback when the writer ran outside
  an agent namespace.
- `user.prov.ts` — 8 bytes little-endian u64 ns-since-boot, or ASCII
  digits. Rendered as ISO timestamp via `/proc/stat`'s `btime`.
- `user.prov.tool` — UTF-8 tool name.

## License

Dual-licensed under MIT or Apache-2.0; pick whichever fits.
