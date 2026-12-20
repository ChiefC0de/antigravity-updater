use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Parser;

use make_agy::cli::{Cli, run};
use make_agy::core::domain::Cancel;

fn main() -> ExitCode {
    let cancel: Cancel = Arc::new(AtomicBool::new(false));
    spawn_signal_watcher(Arc::clone(&cancel));

    let cli = Cli::parse();
    let code = run(cli, &cancel);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn spawn_signal_watcher(cancel: Cancel) {
    let _ = std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{SignalKind, signal};
                let mut term = signal(SignalKind::terminate()).ok();
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    () = async {
                        if let Some(ref mut s) = term {
                            s.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
                cancel.store(true, Ordering::Relaxed);
            }
        });
    });
}
