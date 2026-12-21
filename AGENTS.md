# AGENTS.md

`make-agy`: Rust CLI to install / update / roll back Antigravity Desktop (Linux) and manage `agy`. Plan: `docs/PLAN.md`. Active work: `openspec/changes/`.

## Workflow (OpenSpec)
- Source of truth: `openspec/specs/` (behavior) and `openspec/changes/<name>/{proposal,specs,design,tasks}.md`.
- Before coding: `openspec list`, read the change's `design.md` + `tasks.md`. Do only the tasks you own; tick `- [x]` in `tasks.md` when done.
- Behavior change ⇒ update the delta spec first. Validate: `openspec validate <change>`. Archive when done.

## Rust rules
- Read `.agents/skills/rust-best-practices/SKILL.md` before writing code.
- Edition 2024. Structured modules in `src/`: `core/` (`domain.rs`, `error.rs`, `config.rs`), `install/` (`http.rs`, `archive.rs`, `fs_ops.rs`), `system/` (`process.rs`, `desktop.rs`, `agy.rs`), `cli/` (`mod.rs`, `ui.rs`), plus `service.rs`, `lib.rs`, `main.rs`.
- Errors: `AppError` (`thiserror`) + `Result` from `src/core/error.rs`. No `unwrap`/`expect`/`panic!` outside tests. No `anyhow`.
- Borrow over clone; `&str`/`&Path`/`&[T]` params; `#[expect(lint)]` with reason instead of `#[allow]`.
- Pure logic separated from I/O; pass paths/roots as args (testable with `tempfile`). Sync by default; async only in `src/install/http.rs`.
- Comments explain *why*; public items have `///` docs.

## Tests
`rstest` (+ `mockall`, `wiremock`, `tempfile`, `assert_cmd`/`predicates`). Descriptive names (`fn rejects_path_traversal_entry()`), unit tests in-file `#[cfg(test)]`, e2e in `tests/`. Never touch the real `~/AI-Workspace/Antigravity` or `~/.local` in tests.

## Gates (must pass before finishing)
All cargo commands run in Docker (host has no deps installed): prefix with `docker compose run --rm -e CARGO_TARGET_DIR=/cache/target-<agent> dev`.
```
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```
Docker needs the sandbox bypassed (`~/.docker` is read-only inside it). Use your own `CARGO_TARGET_DIR` to avoid lock contention. Dev image: `infra/Dockerfile.dev`, compose: `compose.yaml`.

## Parallel work
- One owner per file (see `tasks.md`). Don't edit files you don't own; need a signature change ⇒ message the lead.
- Keep public signatures from the stubs. Don't commit; the lead commits.

## Safety
Never run make-agy against the real install dir, kill real processes, or write outside the repo/`/tmp` without explicit user approval. Secrets/`.env` are never committed.
