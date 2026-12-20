# Proposal: Polish network layer and terminal UI

## Why

- The default flow (`make-agy`) fetches the release page twice and builds the HTTP client and async runtime up to three times per run.
- HTTP requests have no timeouts, so a stalled connection hangs the CLI forever.
- The download progress bar shows raw byte counts with an unknown total, instead of human-readable sizes and ETA.
- Download verification re-reads the whole tarball from disk after writing it.
- `service.rs`, `cli/mod.rs` and `cli/ui.rs` repeat the same blocks (desktop entry refresh, prompt error mapping, per-level output `match`), and pass 7-9 positional arguments through the transaction code.

## What Changes

- Look up the latest release at most once per run and reuse one HTTP client and runtime.
- Apply connect and read timeouts to every HTTP request.
- Show download progress as `size/total (ETA)` in binary units, with the total taken from response headers.
- Hash the tarball while it streams instead of re-reading it (resumed downloads hash only the existing prefix from disk).
- Internal refactor: `Context` struct for shared command inputs, `http::Http` owning the async runtime, deduplicated desktop/UI helpers, buffered archive I/O, trimmed async runtime features.

## Scope

- No CLI flags, JSON schemas, exit codes or on-disk formats change.
