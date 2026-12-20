//! Visual preview of `make-agy` terminal UI components without touching the network or disk.
//!
//! Run in an interactive terminal to see styled output:
//! `cargo run --example preview_ui`

use std::thread;
use std::time::Duration;

use make_agy::cli::ui::{OutputMode, Ui};
use make_agy::core::domain::Arch;

fn pause(ui: Ui, millis: u64) {
    if ui.mode() == OutputMode::Styled {
        thread::sleep(Duration::from_millis(millis));
    }
}

fn main() {
    let ui = Ui::detect(false, false);

    ui.intro("make-agy UI preview");

    ui.status_card(Some("1.0.0"), Some("1.2.3"), true, Arch::X64);

    ui.info("Informational message");
    ui.success("Success message");
    ui.warn("Warning message");
    ui.error("Error message");

    let spinner = ui.spinner("Checking latest release...");
    pause(ui, 1200);
    spinner.stop("Found release 1.2.3");

    let failing_spinner = ui.spinner("Simulating failed step...");
    pause(ui, 800);
    failing_spinner.error("Step failed (preview)");

    let total: u64 = 100_000_000;
    let steps: u64 = 20;

    // Known total (matches `service.rs`, which constructs the bar on the first header callback).
    let mut determinate = ui.progress(Some(total), "Downloading 1.2.3 (known total)");
    for step in 1..=steps {
        pause(ui, 80);
        determinate.set_position((total / steps) * step);
    }
    determinate.stop("Downloaded 1.2.3 (known total)");

    // Fallback when server sends no Content-Length.
    let mut unknown = ui.progress(None, "Downloading 1.2.3 (unknown total)");
    for step in 1..=steps {
        pause(ui, 80);
        unknown.set_position((total / steps) * step);
    }
    unknown.stop("Downloaded 1.2.3 (unknown total)");

    ui.outro("Preview complete");
}
