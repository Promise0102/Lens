//! Windows Link session. Only the native island can submit files. The host
//! owns handles, hooks and blocking pipe I/O. No transfer credentials,
//! clipboard text, phone identifiers or file lists are part of the UI state.
mod channel;
mod progress;
mod protocol;
mod receive;
#[cfg(test)]
mod tests;

use progress::Progress;
pub(crate) use protocol::Look;
#[cfg(windows)]
pub(crate) use receive::local as local_path;
use protocol::{Command, Frame, Phone};
use serde_json::json;
use std::ffi::c_void;

#[derive(Default)]
struct Session {
    verification: bool,
    phones: Vec<Phone>,
    codex: bool,
    ready: bool,
    waiting: bool,
    first_config: bool,
    folder: String,
    pending: String,
    error: String,
    look: Look,
    limit: i32,
}

impl Session {
    fn new(verification: bool) -> Self {
        Self {
            verification,
            limit: crate::paste::DEFAULT_LIMIT,
            ..Self::default()
        }
    }
    fn restore(&mut self, h: &Host, data: &str) {
        if self.verification {
            return;
        }
        let Some(p) = protocol::preferences(data) else {
            return;
        };
        if let Some(look) = p.look {
            self.look = look;
            h.configure(&look);
        }
        if let Some(count) = p.limit {
            self.limit = count
        }
        h.set_limit(self.limit);
        self.pending = p.pending;
        if p.enabled && !h.do_op(Op::PasteEnable) {
            self.error = "pasteUnavailable".into()
        }
    }

    fn save(&self, h: &Host, enabled: bool, pending: &str, limit: i32, look: &Look) -> bool {
        if self.verification {
            return false;
        }
        let data = json!({"version":1,"pasteHistory":enabled,"pasteLimit":limit,"pasteAppearance":look,"pendingFolder":pending});
        h.text(Op::Save, &data.to_string())
    }
    fn set_paste(&self, h: &Host, enable: bool) -> bool {
        if self.verification {
            return false;
        }
        let changed = enable != h.do_op(Op::PasteEnabled);
        if changed && enable && !h.do_op(Op::PasteEnable) {
            return false;
        }
        let saved = self.save(h, enable, &self.pending, self.limit, &self.look);
        // Undo a failed opt-in. A successful opt-out can now release the hook.
        if changed && ((enable && !saved) || (!enable && saved)) {
            h.do_op(Op::PasteDisable);
        }
        saved
    }
    fn set_pending(&mut self, h: &Host, next: &str) -> bool {
        if self.pending == next {
            return true;
        }
        if !self.save(h, h.do_op(Op::PasteEnabled), next, self.limit, &self.look) {
            return false;
        }
        self.pending = next.into();
        true
    }
    fn commit(&mut self, h: &Host) -> bool {
        if self.pending.is_empty() {
            return true;
        }
        if !h.do_op(Op::OrdinaryDirectory) || !h.text(Op::ValidFolder, &self.pending) {
            return false;
        }
        if h.do_op(Op::MissingConfig) {
            return true;
        }
        if h.do_op(Op::Active)
            || h.do_op(Op::OtherInstance)
            || !h.text(Op::SetFolder, &self.pending)
        {
            return false;
        }
        self.folder = h.read(Query::Folder);
        self.folder == self.pending && self.set_pending(h, "")
    }
    fn choose(&mut self, h: &Host, pick: &str) -> bool {
        if self.verification || !h.text(Op::ValidFolder, pick) {
            return false;
        }
        let current = h.read(Query::Folder);
        let previous = self.pending.clone();
        if !self.set_pending(h, if pick == current { "" } else { pick }) {
            return false;
        }
        self.folder = current;
        self.first_config = false;
        if !h.do_op(Op::Active) && !self.commit(h) {
            self.set_pending(h, &previous);
            return false;
        }
        true
    }
    fn path(&self) -> &str {
        if self.pending.is_empty() {
            &self.folder
        } else {
            &self.pending
        }
    }
    fn codex(&mut self, h: &Host, enabled: bool) -> bool {
        if !h.text(
            Op::Enqueue,
            &json!({"action":"codex","enabled":enabled}).to_string(),
        ) {
            return false;
        }
        self.codex = enabled;
        true
    }
    fn begin(&mut self, h: &Host, resume: bool) {
        if h.do_op(Op::Active) {
            return;
        }
        let folder_error = !self.verification && !self.commit(h);
        self.first_config = !folder_error && !self.pending.is_empty() && h.do_op(Op::MissingConfig);
        self.error = if self.verification {
            "start".into()
        } else {
            h.read(Query::Start)
        };
        if !self.error.is_empty() {
            self.stop(h);
            return;
        }
        if folder_error {
            self.error = "receiveConfig".into()
        }
        if !h.do_op(Op::Active) {
            return;
        }
        h.do_op(Op::StartDrop);
        h.do_op(Op::RefreshAddresses);
        if resume && h.do_op(Op::HasDrop) {
            self.codex(h, true);
        }
        self.folder = h.read(Query::Folder);
    }
    fn stop(&mut self, h: &Host) {
        h.do_op(Op::Stop);
        self.phones.clear();
        self.codex = false;
        self.ready = false;
        self.waiting = false;
        self.first_config = false;
    }
    fn restart(&mut self, h: &Host) {
        let resume = self.codex;
        self.stop(h);
        self.begin(h, resume);
    }
    fn reap(&mut self, h: &Host) -> bool {
        let code = h.call(Op::ExitStatus);
        if code < 0 {
            return false;
        }
        self.stop(h);
        self.error = if code == 0 { "" } else { "stopped" }.into();
        true
    }
    fn drain(&mut self, h: &Host, failed: bool, frame: Option<Frame>) -> bool {
        if self.reap(h) {
            return true;
        }
        if failed || matches!(frame, Some(Frame::Waiting)) {
            self.waiting = !failed;
            self.ready = false;
            for phone in &mut self.phones {
                phone.online = false
            }
            if failed {
                h.do_op(Op::DropFailed);
                self.codex = false;
            }
            return true;
        }
        let Some(Frame::Devices(rows)) = frame else {
            return false;
        };
        self.waiting = false;
        self.ready = true;
        self.phones = rows;
        self.folder = h.read(Query::Folder);
        // The process owns first-run config creation. Apply a staged folder
        // only before the first pairing, never while a peer could be using it.
        if std::mem::take(&mut self.first_config)
            && !self.pending.is_empty()
            && self.phones.is_empty()
        {
            self.restart(h)
        }
        true
    }
    fn receive(&mut self, h: &Host, cmd: Command) -> Dialog {
        use Command::*;
        self.reap(h);
        match cmd {
            Disable => {
                self.stop(h);
                h.do_op(Op::ClearAddresses);
                self.error.clear()
            }
            Paste(flag) => {
                self.error = if self.set_paste(h, flag) {
                    ""
                } else {
                    "pasteUnavailable"
                }
                .into()
            }
            Clear => {
                h.do_op(Op::PasteClear);
                self.error.clear()
            }
            Limit(n) => {
                // Save first. A failed preference write must not trim the list.
                if self.save(h, h.do_op(Op::PasteEnabled), &self.pending, n, &self.look) {
                    self.limit = n;
                    h.set_limit(n);
                    self.error.clear()
                } else {
                    self.error = "pasteSettings".into()
                }
            }
            Appearance(look) => {
                if self.save(
                    h,
                    h.do_op(Op::PasteEnabled),
                    &self.pending,
                    self.limit,
                    &look,
                ) {
                    self.look = look;
                    h.configure(&look);
                    self.error.clear()
                } else {
                    self.error = "pasteSettings".into()
                }
            }
            Choose | Open | Apk => {
                if !self.verification {
                    return match cmd {
                        Choose => Dialog::Pick,
                        Open => Dialog::Open,
                        _ => Dialog::Apk,
                    };
                }
                self.error = if cmd == Apk {
                    "folder"
                } else {
                    "receiveConfig"
                }
                .into()
            }
            Restart => {
                if !self.verification && h.do_op(Op::Active) && !self.pending.is_empty() {
                    if h.text(Op::ValidFolder, &self.pending) {
                        self.restart(h)
                    } else {
                        self.error = "receiveConfig".into()
                    }
                }
            }
            Enable => {
                if h.do_op(Op::Active) {
                    h.do_op(Op::StartDrop);
                    h.do_op(Op::RefreshAddresses);
                } else {
                    self.begin(h, false)
                }
            }
            Stop => {
                h.do_op(Op::ProgressStop);
            }
            Scan | Watch(_) | Codex(_) => {
                if self.verification || !h.ready() {
                    self.error = "start".into()
                } else {
                    self.error.clear();
                    match cmd {
                        Scan => {
                            h.do_op(Op::Scan);
                        }
                        Watch(id) => {
                            h.text(Op::Watch, &id);
                        }
                        Codex(flag) if !self.codex(h, flag) => self.error = "busy".into(),
                        _ => {}
                    }
                }
            }
            Refresh | Snapshot => {
                if !self.verification {
                    if cmd == Refresh {
                        h.do_op(Op::StartDrop);
                    }
                    self.folder = h.read(Query::Folder);
                    h.do_op(Op::RefreshAddresses);
                    self.error.clear();
                }
            }
        }
        Dialog::Handled
    }
    fn state(&self, h: &Host, p: &Progress, addresses: &[Address]) -> String {
        let active = h.do_op(Op::Active);
        let channel = if !active {
            "off"
        } else if !h.do_op(Op::HasDrop) || self.waiting {
            "unavailable"
        } else if self.ready {
            "ready"
        } else {
            "starting"
        };
        let peers: Vec<_> = self
            .phones
            .iter()
            .filter(|_| active)
            .map(|phone| json!({"name":phone.name,"online":self.ready&&phone.online}))
            .collect();
        let addresses: Vec<_> = addresses
            .iter()
            .filter_map(|a| Some(json!({"ip":a.ip.read(16)?,"name":a.name.read(640)?})))
            .collect();
        json!({"version":1,"type":"link-state","enabled":active,
            "receiveFolder":self.path(),"receivePending":!self.pending.is_empty(),
            "phones":peers,"channel":channel,"pasteHistory":h.do_op(Op::PasteEnabled),
            "pasteAppearance":self.look,"pasteLimit":self.limit,"pasteCount":h.call(Op::PasteCount),
            "codex":self.codex,"progress":p.rows(),"watching":p.watching,"progressStatus":p.status,
            "error":self.error,"addresses":addresses,"port":PORT})
        .to_string()
    }
}

mod ffi;
use ffi::*;
