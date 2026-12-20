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

    pub fn intro(self, title: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::intro(title);
            }
            OutputMode::Plain => println!("{title}"),
            OutputMode::Json => {}
        }
    }

    pub fn outro(self, message: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::outro(message);
            }
            OutputMode::Plain => println!("{message}"),
            OutputMode::Json => {}
        }
    }

    pub fn info(self, message: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::log::info(message);
            }
            OutputMode::Plain => println!("{message}"),
            OutputMode::Json => {}
        }
    }

    pub fn success(self, message: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::log::success(message);
            }
            OutputMode::Plain => println!("ok: {message}"),
            OutputMode::Json => {}
        }
    }

    pub fn warn(self, message: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::log::warning(message);
            }
            OutputMode::Plain => eprintln!("warning: {message}"),
            OutputMode::Json => {}
        }
    }

    pub fn error(self, message: &str) {
        match self.mode {
            OutputMode::Styled => {
                let _ = cliclack::log::error(message);
            }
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
        let installed_str = installed.unwrap_or("not installed");
        let latest_str = latest.unwrap_or("unknown");
        let state = if update_available {
            "update available"
        } else {
            "up to date"
        };

        if self.mode == OutputMode::Styled {
            let accent = Style::new().cyan().bold();
            let dim = Style::new().dim();
            let body = format!(
                "{} {}\n{} {}\n{} {}\n{} {}",
                dim.apply_to("arch:     "),
                arch.url_segment(),
                dim.apply_to("installed:"),
                installed_str,
                dim.apply_to("latest:   "),
                accent.apply_to(latest_str),
                dim.apply_to("status:   "),
                state
            );
            let _ = cliclack::note("Antigravity Desktop", body);
        } else {
            println!("arch:      {}", arch.url_segment());
            println!("installed: {installed_str}");
            println!("latest:    {latest_str}");
            println!("status:    {state}");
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
            .map_err(|err| {
                if err.kind() == io::ErrorKind::Interrupted {
                    AppError::Interrupted
                } else {
                    AppError::State(format!("prompt failed: {err}"))
                }
            })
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
        selector.interact().map_err(|err| {
            if err.kind() == io::ErrorKind::Interrupted {
                AppError::Interrupted
            } else {
                AppError::State(format!("selection failed: {err}"))
            }
        })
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

    #[must_use]
    pub fn progress(self, total: Option<u64>, message: &str) -> ProgressGuard {
        if self.mode == OutputMode::Styled {
            let bar = cliclack::progress_bar(total.unwrap_or(0)).with_download_template();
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

/// Drop-safe wrapper around `cliclack::Spinner`.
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
}
