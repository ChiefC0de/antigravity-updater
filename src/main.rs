use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};

use make_agy::cli::{Cli, run};
use make_agy::core::domain::Cancel;

fn main() -> ExitCode {
    let cancel: Cancel = Arc::new(AtomicBool::new(false));
    spawn_signal_watcher(Arc::clone(&cancel));

    let cli = Cli::parse();
    let code = run(cli, &cancel);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Flip `cancel` on the first Ctrl+C / SIGTERM so long operations can stop cleanly.
fn spawn_signal_watcher(cancel: Cancel) {
    // Detached on purpose: the watcher lives as long as the process.
    drop(std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async {
            wait_for_shutdown_signal().await;
            cancel.store(true, Ordering::Relaxed);
        });
    }));
}

/// Resolves on SIGINT or SIGTERM.
async fn wait_for_shutdown_signal() {
    let mut terminate = signal(SignalKind::terminate()).ok();
    let terminated = async {
        match terminate.as_mut() {
            Some(stream) => {
                stream.recv().await;
            }
            None => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminated => {}
    }
}
