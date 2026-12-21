# Contributing

`make-agy` is a Rust CLI to install, update, and roll back Antigravity Desktop on Linux and manage `agy`. Notes: `docs/PLAN.md`. Specs: `openspec/specs/`.

## OpenSpec
- `openspec/specs/` holds current behavior; active changes live under `openspec/changes/<name>/`.
- When changing behavior, update the delta spec first, run `openspec validate <change>`, and archive once merged.

## Rust conventions
- Edition 2024. Modules under `src/`: `core/` (`domain.rs`, `error.rs`, `config.rs`), `install/` (`http.rs`, `archive.rs`, `fs_ops.rs`), `system/` (`process.rs`, `desktop.rs`, `agy.rs`), `cli/` (`mod.rs`, `ui.rs`), plus `service.rs`, `lib.rs`, `main.rs`.
- Errors use `AppError` (`thiserror`) and `Result` from `src/core/error.rs`. No `anyhow`, and no `unwrap`/`expect`/`panic!` outside tests.
- Prefer borrowing (`&str`, `&Path`, `&[T]`) over cloning. Use `#[expect(lint)]` with a reason instead of `#[allow]`.
- Keep pure logic separate from I/O and pass filesystem roots/paths as arguments so tests can use `tempfile`. Stay sync except in `src/install/http.rs`.
- Add `///` docs on public items and keep comments focused on *why*.

## Testing
Use `rstest`, `mockall`, `wiremock`, `tempfile`, `assert_cmd`, and `predicates`. Unit tests live next to the code in `#[cfg(test)]`; end-to-end CLI tests go in `tests/`. Never touch real user install or `~/.local` directories in tests.

## Checks
Run Cargo inside Docker (`infra/Dockerfile.dev`, `compose.yaml`):
```bash
docker compose run --rm dev cargo fmt --all --check
docker compose run --rm dev cargo clippy --all-targets --all-features -- -D warnings
docker compose run --rm dev cargo test --all-targets
```

## CI
- **CircleCI** (`.circleci/config.yml`) runs:
  - `ci` workflow (`fmt`, `clippy`, `test` in parallel) on every branch push, using `cimg/rust` with a Cargo cache keyed on `Cargo.lock`.
  - `release` workflow on `v*` tags: builds `linux-x64` (`large`) and `linux-arm64` (`arm.large`), generates `SHA256SUMS`, and publishes the GitHub Release via `gh release create` (requires `GITHUB_TOKEN` in CircleCI Project Settings → Environment Variables).
- The CI toolchain is pinned to the latest stable (currently `cimg/rust:1.100.1`). The MSRV stays `rust-version = "1.85"` in `Cargo.toml`.
- When a new Rust stable ships, bump the image tag **and** the `cargo-<minor>-` cache key prefix in `.circleci/config.yml`.
- Validate config changes with `circleci config validate .circleci/config.yml`.
- **GitHub Actions** (`.github/workflows/release.yml`) is kept as a manual `workflow_dispatch` fallback.

## Safety
Don't run `make-agy` against the real install directory, kill real processes, or write outside the repo/`/tmp` without asking first. Never commit secrets or `.env`.
