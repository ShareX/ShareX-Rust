//! SIGINT, SIGTERM and SIGHUP (`kill`, a logout, a shutdown, a closed terminal). Without a handler the process dies
//! at once: settings changed since the last save are lost, and the global hotkeys stay bound in the compositor.

use async_signal::{Signal, Signals};
use futures_lite::StreamExt;

/// Receives once on the first stop signal. A second one ends the process at once, for when quitting hangs. `None`
/// when the signals cannot be watched, which leaves their default (ending the process).
pub fn watch() -> Option<async_channel::Receiver<()>> {
    let mut signals = match Signals::new([Signal::Int, Signal::Term, Signal::Hup]) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("stop signals are not watched: {e}");
            return None;
        }
    };
    let (send, receive) = async_channel::bounded(1);
    // A thread of its own, so a second signal is seen while the main thread is busy.
    std::thread::Builder::new()
        .name("quit-signals".into())
        .spawn(move || {
            futures_lite::future::block_on(async {
                let mut received = 0;
                while let Some(signal) = signals.next().await {
                    let Ok(signal) = signal else { continue };
                    received += 1;
                    if received > 1 {
                        std::process::exit(128 + signal as i32);
                    }
                    log::info!("stop signal {signal:?} received, quitting");
                    let _ = send.try_send(());
                }
            })
        })
        .ok()?;
    Some(receive)
}
