//! Styled inline output with plain/JSON fallback.

use std::io::{self, IsTerminal};

use cliclack::ProgressBar;
use console::Style;
use serde::Serialize;

use crate::core::domain::Arch;
use crate::core::error::{AppError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Styled,
    Plain,
    Json,
}

/// Terminal output facade that automatically degrades when piped, `NO_COLOR`, or `--json`.
#[derive(Debug, Clone, Copy)]
pub struct Ui {
    mode: OutputMode,
    interactive: bool,
}

impl Ui {
    #[must_use]
    pub fn detect(json: bool, yes: bool) -> Self {
        if json {
            return Self {
                mode: OutputMode::Json,
                interactive: false,
            };
        }
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let is_tty = io::stdout().is_terminal() && io::stdin().is_terminal();
        if is_tty && !no_color {
            Self {
                mode: OutputMode::Styled,
                interactive: !yes,
            }
        } else {
            Self {
                mode: OutputMode::Plain,
                interactive: false,
            }
        }
    }

    #[must_use]
    pub const fn mode(self) -> OutputMode {
        self.mode
    }

    #[must_use]
    pub fn is_json(self) -> bool {
        self.mode == OutputMode::Json
    }

    #[must_use]
    pub const fn is_interactive(self) -> bool {
        self.interactive
    }

    /// Route `message` to the styled renderer or the plain-text fallback; silent in JSON mode.
    fn emit(
        self,
        message: &str,
        styled: impl FnOnce(&str) -> io::Result<()>,
        plain: impl FnOnce(&str),
    ) {
        match self.mode {
            // A failed terminal write is not worth aborting the command over.
            OutputMode::Styled => drop(styled(message)),
            OutputMode::Plain => plain(message),
            OutputMode::Json => {}
        }
    }

    pub fn intro(self, title: &str) {
        self.emit(title, |m| cliclack::intro(m), |m| println!("{m}"));
    }

    pub fn outro(self, message: &str) {
        self.emit(message, |m| cliclack::outro(m), |m| println!("{m}"));
    }

    pub fn info(self, message: &str) {
        self.emit(message, |m| cliclack::log::info(m), |m| println!("{m}"));
    }

    pub fn success(self, message: &str) {
        self.emit(
            message,
            |m| cliclack::log::success(m),
            |m| println!("ok: {m}"),
        );
    }

    pub fn warn(self, message: &str) {
        self.emit(
            message,
            |m| cliclack::log::warning(m),
            |m| eprintln!("warning: {m}"),
        );
    }

    /// Unlike the other levels, errors are also reported in JSON mode (on stderr).
    pub fn error(self, message: &str) {
        match self.mode {
            OutputMode::Styled => drop(cliclack::log::error(message)),
            OutputMode::Plain | OutputMode::Json => eprintln!("error: {message}"),
        }
    }

    pub fn status_card(
        self,
        installed: Option<&str>,
        latest: Option<&str>,
        update_available: bool,
        arch: Arch,
    ) {
        if self.mode == OutputMode::Json {
            return;
        }
        let state = if update_available {
            "update available"
        } else {
            "up to date"
        };
        // (label, value, highlighted)
        let rows = [
            ("arch:", arch.url_segment(), false),
            ("installed:", installed.unwrap_or("not installed"), false),
            ("latest:", latest.unwrap_or("unknown"), true),
            ("status:", state, false),
        ];

        if self.mode == OutputMode::Styled {
            let accent = Style::new().cyan().bold();
            let dim = Style::new().dim();
            let body = rows
                .iter()
                .map(|&(label, value, highlighted)| {
                    let value = if highlighted {
                        accent.apply_to(value).to_string()
                    } else {
                        value.to_string()
                    };
                    format!("{} {value}", dim.apply_to(format!("{label:<10}")))
                })
                .collect::<Vec<_>>()
                .join("\n");
            drop(cliclack::note("Antigravity Desktop", body));
        } else {
            for (label, value, _) in rows {
                println!("{label:<11}{value}");
            }
        }
    }

    pub fn print_json<T: Serialize>(self, value: &T) -> Result<()> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|err| AppError::State(format!("serialize json: {err}")))?;
        println!("{text}");
        Ok(())
    }

    pub fn confirm(self, prompt: &str, default: bool) -> Result<bool> {
        if !self.interactive {
            return Ok(default);
        }
        cliclack::confirm(prompt)
            .initial_value(default)
            .interact()
            .map_err(prompt_error("prompt"))
    }

    pub fn select<T: Clone + Eq>(self, prompt: &str, items: &[(T, &str, &str)]) -> Result<T> {
        if !self.interactive {
            return Err(AppError::State(
                "interactive selection required; rerun with an explicit flag".to_string(),
            ));
        }
        let mut selector = cliclack::select(prompt);
        for (value, label, hint) in items {
            selector = selector.item(value.clone(), *label, *hint);
        }
        selector.interact().map_err(prompt_error("selection"))
    }

    #[must_use]
    pub fn spinner(self, message: &str) -> SpinnerGuard {
        if self.mode == OutputMode::Styled {
            let spinner = cliclack::spinner();
            spinner.start(message);
            SpinnerGuard {
                inner: Some(spinner),
            }
        } else {
            SpinnerGuard { inner: None }
        }
    }

    /// Run `work` under a spinner, finishing it with `done(&value)` or `failed` on error.
    pub fn with_spinner<T>(
        self,
        start: &str,
        done: impl FnOnce(&T) -> String,
        failed: &str,
        work: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let spinner = self.spinner(start);
        match work() {
            Ok(value) => {
                spinner.stop(&done(&value));
                Ok(value)
            }
            Err(err) => {
                spinner.error(failed);
                Err(err)
            }
        }
    }

    /// Start a download progress bar; uses a bar with ETA when `total` is known, or a simple
    /// elapsed/bytes display when the server omits `Content-Length`.
    #[must_use]
    pub fn progress(self, total: Option<u64>, message: &str) -> ProgressGuard {
        if self.mode == OutputMode::Styled {
            let bar = match total {
                Some(len) => cliclack::progress_bar(len).with_download_template(),
                None => {
                    cliclack::progress_bar(0).with_template("{msg} [{elapsed_precise}] {bytes}")
                }
            };
            bar.start(message);
            ProgressGuard {
                inner: Some(bar),
                total,
            }
        } else {
            ProgressGuard { inner: None, total }
        }
    }
}

/// Map a prompt I/O failure: Ctrl+C becomes [`AppError::Interrupted`], anything else a state error.
fn prompt_error(what: &'static str) -> impl FnOnce(io::Error) -> AppError {
    move |err| {
        if err.kind() == io::ErrorKind::Interrupted {
            AppError::Interrupted
        } else {
            AppError::State(format!("{what} failed: {err}"))
        }
    }
}

/// Thin wrapper around `cliclack`'s spinner (`indicatif` clears it on finish).
pub struct SpinnerGuard {
    inner: Option<ProgressBar>,
}

impl SpinnerGuard {
    pub fn stop(&self, message: &str) {
        if let Some(ref s) = self.inner {
            s.stop(message);
        }
    }

    pub fn error(&self, message: &str) {
        if let Some(ref s) = self.inner {
            s.error(message);
        }
    }
}

/// Wrapper around `cliclack::ProgressBar`.
pub struct ProgressGuard {
    inner: Option<ProgressBar>,
    total: Option<u64>,
}

impl ProgressGuard {
    /// Sets the expected total byte length once known (e.g. from HTTP headers).
    pub fn set_length(&mut self, total: u64) {
        if self.total == Some(total) {
            return;
        }
        self.total = Some(total);
        if let Some(ref bar) = self.inner {
            bar.set_length(total);
        }
    }

    pub fn set_position(&mut self, done: u64) {
        if let Some(ref bar) = self.inner {
            bar.set_position(done);
        }
    }

    pub fn stop(&self, message: &str) {
        if let Some(ref bar) = self.inner {
            bar.stop(message);
        }
    }

    pub fn error(&self, message: &str) {
        if let Some(ref bar) = self.inner {
            bar.error(message);
        }
    }
}
