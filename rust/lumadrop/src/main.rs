//! Private, paired Windows-to-phone transfers. See LumaDrop/PROTOCOL.md.
mod credentials;
mod files;
mod hub;
mod network;
#[cfg(test)]
mod tests;
mod watcher;
mod wire;

use crossbeam_channel::{RecvTimeoutError, bounded};
use hub::{Event, Hub};
use std::{
    io::{self, Write},
    thread,
};

fn run() -> io::Result<()> {
    let home = std::env::current_dir()?;
    let (tx, rx) = bounded(64);
    let mut hub = Hub::new(&home, tx.clone());
    thread::spawn(move || hub::input(io::stdin().lock(), tx));
    let mut net = network::Network::new();
    let mut out = io::stdout().lock();
    let mut previous = None;
    let mut saved = Vec::new();
    let mut watch = None;
    let mut changed = true;
    loop {
        if changed {
            let state = hub.state();
            if previous.as_ref() != Some(&state) {
                if !hub.waiting && saved != hub.history && files::save(&home, &hub.history).is_ok()
                {
                    saved.clone_from(&hub.history);
                }
                writeln!(out, "{state}")?;
                out.flush()?;
                previous = Some(state);
            }
            if let Some(epoch) = hub.subscription() {
                if watch.is_none() {
                    watch = watcher::start(epoch, hub.tx.clone());
                }
            } else if watch.take().is_some() {
                hub.revoke();
            }
        }
        changed = match rx.recv_timeout(net.wait()) {
            Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(event) => hub.handle(event),
            Err(RecvTimeoutError::Timeout) => false,
        };
        changed |= net.poll(&home, &mut hub);
    }
}

fn main() {
    if std::env::args_os().skip(1).eq(["--stdio"]) {
        let _ = run();
    }
}
