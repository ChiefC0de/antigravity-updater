# Tasks

- [x] 1.1 Download progress template + Content-Length total (`ui.rs`, `service.rs`) — already committed
- [x] 2.1 `http::Http` owns client (with timeouts) and runtime; streaming SHA-256 and `BufWriter` in download
- [x] 2.2 `service::Context` (shared inputs, lazily built `Http`, cached latest release); drop `too_many_arguments`
- [x] 2.3 Deduplicate desktop-entry refresh; `cli/mod.rs` dispatch split into per-command handlers
- [x] 2.4 `ui.rs`: shared emit/prompt-error helpers, data-driven status card
- [x] 2.5 `archive.rs`: buffered tar reader, regex-free `main.log` parsing; `fs_ops.rs`: single stat per backup
- [x] 2.6 `main.rs`: simplify signal watcher; `Cargo.toml`: trim tokio features
- [x] 3.1 Docker gates (fmt, clippy, test), `openspec validate`, archive
