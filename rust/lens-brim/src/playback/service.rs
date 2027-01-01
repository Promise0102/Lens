//! Process lifetime and validation for the existing playback bridge.
use super::{
    STOPPED,
    player::{Player, uptime},
    reader::Reader,
};
use serde_json::{Value, json};
use std::sync::Mutex;

#[derive(Default)]
struct Service {
    player: Option<Player>,
    reader: Option<Reader>,
    transport: bool,
    check_at: i64,
}

static SERVICE: Mutex<Service> = Mutex::new(Service {
    player: None,
    reader: None,
    transport: false,
    check_at: 0,
});

pub fn stop() -> Option<Value> {
    *SERVICE.lock().ok()? = Service::default();
    Some(json!({}))
}

pub fn snapshot() -> Option<Value> {
    let mut service = SERVICE.lock().ok()?;
    let now = uptime();
    if now >= service.check_at {
        service.check_at = now + 1000;
        if !service.player.is_some_and(Player::alive) {
            service.reader = None;
            service.player = Player::discover();
            service.transport = service.player.and_then(Player::handler).is_some();
        }
        if service.reader.is_none() {
            service.reader = service.player.and_then(Reader::start);
        }
    }
    let player = service.player?;
    let state = service.reader.as_ref()?.state.lock().ok()?;
    Some(state.snapshot(now, player.pid, service.transport))
}

pub fn control(pid: u32, id: &str, command: &str, seconds: Option<f64>) -> Option<Value> {
    let service = SERVICE.lock().ok()?;
    let player = service.player?;
    if !service.transport || player.pid != pid {
        return None;
    }
    let track = service.reader.as_ref()?.state.lock().ok()?.track.clone()?;
    if track.state == STOPPED
        || track.item.id.is_empty()
        || id.strip_prefix("netease:") != Some(&track.item.id)
    {
        return None;
    }
    Some(json!({"sent":player.send(command,seconds.unwrap_or(-1.),&track)}))
}
