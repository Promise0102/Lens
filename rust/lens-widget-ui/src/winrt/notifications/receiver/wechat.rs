//! A single alert may arrive first as a shell flash, then as a banner, and
//! finally as an explicitly enabled unread summary. Keep the original UI key
//! across upgrades. The short-lived index stores no names or message text.
use super::{Notice, Origin, content::fingerprint};
use lens_core::island::notifications::queue;
use std::collections::VecDeque;

const WINDOW_MS: u64 = 3500;
#[derive(Default)]
pub(super) struct Updates(VecDeque<Alert>);

#[derive(Default)]
struct Alert {
    key: String,
    aliases: [String; 4],
    owner: usize,
    at: u64,
    pid: u32,
    sender: Option<usize>,
    body: usize,
    hint: bool,
    clipped: Option<(usize, usize)>,
}

impl Alert {
    fn extends(&self, body: &[u16]) -> bool {
        self.clipped
            .is_some_and(|(len, hash)| body.len() > len && fingerprint(&body[..len]) == hash)
    }
    fn system(&self, id: u32) -> bool {
        queue::matches_event(("wechat", &self.aliases[Origin::System as usize]), id)
    }
}

impl Updates {
    pub fn dismiss(&mut self, id: u32) {
        self.0.retain(|row| !row.system(id));
    }

    pub fn merge(&mut self, item: &mut Notice, origin: Origin, at: u64) -> bool {
        self.0.retain(|row| at.wrapping_sub(row.at) <= WINDOW_MS);
        let slot = origin as usize;
        let sender = (!item.title.is_empty()).then(|| fingerprint(&item.title));
        let body = fingerprint(&item.body);
        let hint = item.body.is_empty() || item.placeholder();
        let compatible = |row: &Alert| {
            (row.pid == 0 || item.pid == 0 || row.pid == item.pid)
                && (row.sender.is_none() || sender.is_none() || row.sender == sender)
        };
        let matched = if item.revision {
            // This event may never create a row or attach to an unrelated
            // banner. Require a prior emission from this account and chat.
            self.0.iter().rposition(|row| {
                matches!(origin, Origin::Summary)
                    && item.pid != 0
                    && row.pid == item.pid
                    && sender.is_some()
                    && row.sender == sender
                    && !row.aliases[slot].is_empty()
            })
        } else if let Some(index) = self.0.iter().position(|row| {
            !item.id.is_empty()
                && compatible(row)
                && (row.owner == slot
                    || row.hint
                    || hint
                    || row.body == body
                    || row.extends(&item.body))
                && (row.aliases[slot] == item.id
                    || row.hint && item.system_key.as_ref() == Some(&row.aliases[slot]))
        }) {
            Some(index)
        } else {
            // Pair each occurrence once per channel. Never use a time match
            // alone to overwrite an actual message, even in a rapid burst.
            let other = |row: &Alert| row.aliases[slot].is_empty() && compatible(row);
            let exact = self.0.iter().position(|row| {
                other(row)
                    && row.sender == sender
                    && (row.body == body || sender.is_some() && row.extends(&item.body))
            });
            exact.or_else(|| {
                let mut candidates = self
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| other(row) && (row.hint || hint));
                let (index, _) = candidates.next()?;
                candidates.next().is_none().then_some(index)
            })
        };
        let row = if let Some(index) = matched {
            let row = &mut self.0[index];
            if hint && !row.hint {
                return false;
            }
            let same_origin = row.owner == slot && row.aliases[slot] == item.id;
            row.aliases[slot].clone_from(&item.id);
            if row.pid == 0 {
                row.pid = item.pid;
            }
            if hint && (row.sender.is_some() || sender.is_none())
                || row.body == body && row.sender == sender
                || !row.hint && !same_origin && !row.extends(&item.body)
            {
                return false;
            }
            item.id.clone_from(&row.key);
            row
        } else {
            if item.revision {
                return false;
            }
            if self.0.len() == 20 {
                self.0.pop_front();
            }
            // A sender-less flash may already have been filled by a different
            // source. If its own banner later proves unrelated, keep both.
            let alias = item.id.clone();
            if self.0.iter().any(|row| row.key == alias) {
                item.id.push_str(&format!(":distinct:{at}"));
            }
            let mut row = Alert {
                key: item.id.clone(),
                pid: item.pid,
                ..Default::default()
            };
            row.aliases[slot] = alias;
            self.0.push_back(row);
            self.0.back_mut().unwrap()
        };
        row.owner = slot;
        row.sender = sender;
        row.body = body;
        row.at = at;
        row.hint = hint;
        row.clipped = item
            .body
            .strip_suffix(&[0x2026])
            .or_else(|| item.body.strip_suffix(&[46, 46, 46]))
            .filter(|prefix| !prefix.is_empty())
            .map(|prefix| (prefix.len(), fingerprint(prefix)));
        true
    }
}
