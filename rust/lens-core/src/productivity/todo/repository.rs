//! All mutations are serialized by the host repository lock. A failed
//! primary replace never publishes the new tasks, outbox or logical clock.
use super::super::storage::{Failure, Files};
use super::{
    codec::{self, State},
    *,
};
#[repr(i32)]
#[derive(Copy, Clone, Default)]
pub(super) enum Warning {
    #[default]
    None,
    Recovered,
    BackupWrite,
    BackupReplace,
    Cleanup,
}
#[repr(i32)]
#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub(super) enum Source {
    Fresh,
    Primary,
    Backup,
    #[default]
    Unavailable,
}

#[derive(Default)]
pub(super) struct Repository {
    pub base: String,
    pub sync: bool,
    pub key: String,
    pub generation: u64,
    pub writable: bool,
    pub warning: Warning,
    pub state: State,
    path: String,
    last: i64,
}
pub(super) fn account(key: &str) -> bool {
    key == "local" || (key.len() == 64 && key.bytes().all(|b| matches!(b,b'a'..=b'f'|b'0'..=b'9')))
}
fn isolate(files: &Files, path: &str) -> Result<(), Error> {
    for i in 0..10_000 {
        let name = if i == 0 {
            format!("{path}.corrupt")
        } else {
            format!("{path}.corrupt.{i}")
        };
        if !files.exists(&name).ok_or(Error::Isolation)? {
            return files
                .rename(path, &name)
                .then_some(())
                .ok_or(Error::Isolation);
        }
    }
    Err(Error::Isolation)
}
fn load(files: &mut Files, path: &str, port: Port) -> Result<State, Error> {
    State::decode(files.read(path, usize::MAX).ok_or(Error::Read)?, port)
}
fn new_id(state: &State, generate: &mut impl FnMut() -> Option<String>) -> Result<String, Error> {
    let id = generate().ok_or(Error::Id)?;
    if id.is_empty()
        || !valid(&id, 500)
        || state.tasks.iter().any(|t| t.id == id)
        || state.operations.iter().any(|op| op["id"] == id)
    {
        return Err(Error::Id);
    }
    Ok(id)
}
pub(super) struct Command<'a> {
    pub key: &'a str,
    pub generation: u64,
    pub kind: i32,
    pub id: &'a str,
    pub patch: Result<Patch, Error>,
}
impl Repository {
    pub fn new(base: String, sync: bool) -> Self {
        Self {
            base,
            sync,
            ..Self::default()
        }
    }
    pub fn switch(
        &mut self,
        key: &str,
        files: &mut Files,
        port: Port,
        source: &mut Source,
    ) -> Result<(), Error> {
        *source = Source::Unavailable;
        if !account(key) || self.base.is_empty() {
            return Err(Error::Account);
        }
        self.generation = self.generation.checked_add(1).ok_or(Error::Limit)?;
        self.key = key.into();
        self.writable = false;
        self.warning = Warning::None;
        self.state = State::default();
        self.last = i64::MIN;
        let separator = if self.base.ends_with(['/', '\\']) {
            ""
        } else {
            "/"
        };
        let dir = format!("{}{separator}{key}/", self.base);
        self.path = format!("{dir}todo-data.json");
        let backup_path = format!("{}.bak", self.path);
        let primary = files.exists(&self.path).ok_or(Error::Read)?;
        let backup = files.exists(&backup_path).ok_or(Error::Read)?;
        let mut error = Error::None;
        if primary {
            match load(files, &self.path, port) {
                Ok(s) => {
                    self.state = s;
                    *source = Source::Primary
                }
                Err(Error::Version) => return Err(Error::Version),
                Err(e) => {
                    error = e;
                    if e != Error::Read {
                        isolate(files, &self.path)?
                    }
                }
            }
        }
        if *source == Source::Unavailable && backup {
            self.state = load(files, &backup_path, port)?;
            self.warning = Warning::Recovered;
            *source = Source::Backup;
        }
        if !primary
            && !backup
            && !files
                .exists(&format!("{}.corrupt", self.path))
                .ok_or(Error::Read)?
        {
            *source = Source::Fresh;
        }
        if *source == Source::Unavailable {
            return Err(if error == Error::None {
                Error::Json
            } else {
                error
            });
        }
        if !self.state.inline {
            let path = format!("{dir}todo-outbox.json");
            if files.exists(&path).ok_or(Error::Read)? {
                self.state.operations =
                    codec::sidecar(files.read(&path, usize::MAX).ok_or(Error::Read)?)?;
            }
        }
        self.last = self
            .state
            .tasks
            .iter()
            .map(|t| t.updated)
            .max()
            .unwrap_or(i64::MIN);
        // Read failure may hide a newer primary. Unlike isolated bad data it
        // can never be overwritten by edits to the recovered backup.
        self.writable = error != Error::Read;
        if error != Error::None {
            return Err(error);
        }
        Ok(())
    }
    pub fn dispatch(
        &mut self,
        c: Command<'_>,
        now: i64,
        port: Port,
        files: &Files,
        mut generate: impl FnMut() -> Option<String>,
    ) -> Result<bool, Error> {
        if self.generation == 0 {
            return Err(Error::NotLoaded);
        }
        if self.generation != c.generation || self.key != c.key {
            return Err(Error::Stale);
        }
        if !self.writable {
            return Err(Error::ReadOnly);
        }
        if !(0..=4).contains(&c.kind) {
            return Err(Error::Task);
        }
        let index = if c.kind == 0 {
            self.state.tasks.len()
        } else {
            let i = self
                .state
                .tasks
                .iter()
                .position(|t| t.id == c.id)
                .ok_or(Error::NotFound)?;
            let t = &self.state.tasks[i];
            if t.deleted_at.is_some() {
                return Err(Error::Deleted);
            }
            if (c.kind == 2 && t.completed) || (c.kind == 3 && !t.completed) {
                return Ok(false);
            }
            i
        };
        let timestamp = now.max(self.last.checked_add(1).ok_or(Error::Time)?);
        if port.local(now).is_none() || port.local(timestamp).is_none() {
            return Err(Error::Time);
        }
        let mut candidate = self.state.clone();
        let mut changed = vec![index];
        match c.kind {
            0 => {
                let mut task = Task {
                    id: new_id(&candidate, &mut generate)?,
                    created: timestamp,
                    updated: timestamp,
                    sort_key: timestamp as f64,
                    ..Task::default()
                };
                task.edit(c.patch?, true, port)?;
                candidate.tasks.push(task);
            }
            1 => {
                let task = &mut candidate.tasks[index];
                task.edit(c.patch?, false, port)?;
                task.updated = timestamp;
            }
            2 => {
                let task = &candidate.tasks[index];
                let next_id = if task.repeat.is_some() && task.time.has_due {
                    new_id(&candidate, &mut generate)?
                } else {
                    String::new()
                };
                if let Some(next) = candidate.tasks[index].complete(timestamp, next_id, port)? {
                    changed.push(candidate.tasks.len());
                    candidate.tasks.push(next);
                }
            }
            3 => {
                let task = &mut candidate.tasks[index];
                task.completed = false;
                task.completed_at = None;
                task.updated = timestamp;
            }
            _ => {
                let task = &mut candidate.tasks[index];
                task.deleted_at = Some(timestamp);
                task.updated = timestamp;
                task.refresh(port);
            }
        }
        if self.sync {
            for i in changed {
                let id = new_id(&candidate, &mut generate)?;
                let op = codec::operation(&candidate.tasks[i], &id, c.kind == 4, timestamp);
                codec::dump(&op)?;
                candidate.operations.push(op);
            }
        }
        candidate.inline = true;
        let encoded = candidate.encode()?;
        if let Err((failure, cleaned)) = files.replace(&self.path, &encoded) {
            if !cleaned {
                self.warning = Warning::Cleanup
            }
            return Err(match failure {
                Failure::Write => Error::Write,
                Failure::Replace => Error::Replace,
            });
        }
        self.state = candidate;
        self.last = timestamp;
        self.warning = match files.replace(&format!("{}.bak", self.path), &encoded) {
            Ok(()) => Warning::None,
            Err((Failure::Write, _)) => Warning::BackupWrite,
            Err((Failure::Replace, _)) => Warning::BackupReplace,
        };
        Ok(true)
    }
}
