//! Strict v2 settings codec and recovery. All I/O is restricted to the
//! supplied settings path and its backup, staging and quarantine siblings.
use super::*;
use serde::de::{Deserializer, Error, MapAccess, Visitor, value::MapAccessDeserializer};
use std::{fmt, io, marker::PhantomData};

pub(super) const LIMIT: usize = 32 * 1024 * 1024;

// A derived struct normally accepts a sequence of positional fields too.
// Require JSON objects throughout, preserving duplicate/unknown-key checks.
struct Object<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        object(d).map(Object)
    }
}
pub(super) fn object<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    struct Map<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an organizer object")
        }
        fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(a))
        }
    }
    d.deserialize_map(Map(PhantomData))
}
pub(super) fn objects<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Object<T>>::deserialize(d)?
        .into_iter()
        .map(|v| v.0)
        .collect())
}
pub(super) fn bounds<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Bounds>, D::Error> {
    Ok(Option::<Object<Bounds>>::deserialize(d)?.map(|v| v.0))
}
pub(super) fn present_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}
pub(super) fn nonempty<'de, T: Deserialize<'de> + Default + PartialEq, D: Deserializer<'de>>(
    d: D,
) -> Result<T, D::Error> {
    let value = T::deserialize(d)?;
    if value == T::default() {
        return Err(D::Error::custom("empty organizer field"));
    }
    Ok(value)
}
pub(super) fn role<'de, D: Deserializer<'de>>(d: D) -> Result<Role, D::Error> {
    match Role::deserialize(d)? {
        Role::None => Err(D::Error::custom("invalid desktop role")),
        r => Ok(r),
    }
}

pub(super) fn decode(input: &[u8], key: Key) -> Option<State> {
    if input.is_empty() || input.len() > LIMIT {
        return None;
    }
    let bytes = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
    let Object(mut state) = serde_json::from_slice::<Object<State>>(bytes).ok()?;
    state.retired_desktop.sort_by_key(|v| *v as i32);
    if state.retired_desktop.contains(&Role::None)
        || state.retired_desktop.windows(2).any(|r| r[0] == r[1])
    {
        return None;
    }
    for c in &mut state.collections {
        if c.locked.is_some() != c.frosted.is_some() || c.icon_scale > 150 {
            return None;
        }
        c.locked.get_or_insert(false);
        c.frosted.get_or_insert(false);
        c.icon_scale = c.icon_scale.min(120);
    }
    state.valid(key).then_some(state)
}
struct Output(Vec<u8>);
impl io::Write for Output {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > LIMIT - self.0.len() {
            return Err(io::Error::other("organizer state exceeds 32 MiB"));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(super) fn encode(state: &State) -> Option<Vec<u8>> {
    if !state.valid(&str::to_owned) {
        return None;
    }
    let mut out = Output(Vec::new());
    serde_json::to_writer(&mut out, state).ok()?;
    Some(out.0)
}

pub(super) trait Files {
    fn exists(&mut self, path: &str) -> bool;
    fn read_bounded(&mut self, path: &str) -> Option<Vec<u8>>;
    fn write(&mut self, path: &str, value: &[u8]) -> bool;
    fn rename(&mut self, path: &str, to: &str) -> bool;
    fn remove(&mut self, path: &str);
}
#[repr(i32)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Load {
    Fresh,
    Loaded,
    Recovered,
    Failed,
}

pub(super) fn load(files: &mut impl Files, path: &str, key: Key) -> (Load, State) {
    if path.is_empty() {
        return (Load::Failed, State::default());
    }
    let mut outcome = Load::Fresh;
    let backup = format!("{path}.bak");
    for (name, status) in [(path, Load::Loaded), (backup.as_str(), Load::Recovered)] {
        if files.exists(name) {
            if let Some(state) = files
                .read_bounded(name)
                .and_then(|bytes| decode(&bytes, key))
            {
                return (status, state);
            }
            outcome = Load::Failed;
        }
    }
    (outcome, State::default())
}
pub(super) fn save(files: &mut impl Files, path: &str, state: &State, key: Key) -> bool {
    if path.is_empty() || !state.valid(key) {
        return false;
    }
    let Some(encoded) = encode(state) else {
        return false;
    };
    let mut prev = None;
    if files.exists(path) {
        // An unreadable or oversized primary might be valid. Never replace it.
        let Some(original) = files.read_bounded(path) else {
            return false;
        };
        if decode(&original, key).is_some() {
            prev = Some(original);
        } else {
            let Some(dest) = (0..1024)
                .map(|i| {
                    if i == 0 {
                        format!("{path}.corrupt")
                    } else {
                        format!("{path}.corrupt.{i}")
                    }
                })
                .find(|p| !files.exists(p))
            else {
                return false;
            };
            if !files.rename(path, &dest) {
                return false;
            }
        }
    }
    let temp = format!("{path}.tmp");
    let backup = format!("{path}.bak.tmp");
    let ok = files.write(&temp, &encoded)
        && prev.is_none_or(|bytes| {
            files.write(&backup, &bytes) && files.rename(&backup, &format!("{path}.bak"))
        })
        && files.rename(&temp, path);
    if !ok {
        files.remove(&temp);
        files.remove(&backup);
    }
    ok
}
