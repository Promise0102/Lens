//! SMTC and Storage are used exclusively from the private MTA. A live
//! selection owns both its playback-change token and the matching artwork.
use super::{
    super::wait,
    Shared, now,
    source::{self, Kind},
    state::{Action, Record, Request, Target, Timeline},
};
use std::sync::Arc;
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
            GlobalSystemMediaTransportControlsSessionPlaybackInfo as Info,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackAutoRepeatMode, MediaPlaybackType,
    },
    Storage::Streams::DataReader,
};
use windows_core::{HSTRING, Interface, Result};
use windows_future::IAsyncOperation;
use windows_sys::Win32::{
    Foundation::FILETIME, System::SystemInformation::GetSystemTimeAsFileTime,
};

struct Candidate {
    session: Session,
    properties: Properties,
    row: Record,
    rank: i32,
}
fn units(s: &HSTRING) -> &[u16] {
    s.split(|&u| u == 0).next().unwrap_or_default()
}
fn text(s: HSTRING) -> String {
    String::from_utf16_lossy(units(&s))
}
fn read(
    session: &Session,
    current: bool,
    held: bool,
    passive: bool,
    accept_paused: bool,
) -> Result<Option<Candidate>> {
    let Ok(app) = String::from_utf16(units(&session.SourceAppUserModelId()?)) else {
        return Ok(None);
    };
    if source::reject_source(&app) || passive && !source::netease(&app) {
        return Ok(None);
    }
    let info = session.GetPlaybackInfo()?;
    let playing = match info.PlaybackStatus()? {
        Status::Playing => true,
        Status::Paused if accept_paused => false,
        _ => return Ok(None),
    };
    let properties = wait(
        session.TryGetMediaPropertiesAsync()?,
        if passive { 300 } else { 350 },
    )?;
    let title = properties.Title()?;
    let artist = properties.Artist()?;
    let (title, artist) = (units(&title), units(&artist));
    if title.is_empty() || title.len() > 512 || artist.len() > 512 {
        return Ok(None);
    }
    let label = String::from_utf16_lossy(title);
    if !passive && source::trim(&label).is_empty() {
        return Ok(None);
    }
    let kind = if passive {
        Kind::Music
    } else {
        match properties
            .PlaybackType()
            .or_else(|_| info.PlaybackType())
            .and_then(|ty| ty.Value())
            .ok()
        {
            Some(MediaPlaybackType::Music) => Kind::Music,
            Some(MediaPlaybackType::Video) => Kind::Video,
            Some(MediaPlaybackType::Image) => Kind::Image,
            _ => Kind::Unknown,
        }
    };
    if source::filtered(
        &app,
        &label,
        [
            &String::from_utf16_lossy(artist),
            &text(properties.AlbumTitle()?),
            &text(properties.Subtitle()?),
            &text(properties.AlbumArtist()?),
        ],
        kind,
    ) {
        return Ok(None);
    }
    let rank = source::rank(&app, kind, playing, current, held);
    if rank < 0 {
        return Ok(None);
    }
    let mut row = Record {
        title: title.into(),
        artist: artist.into(),
        app: app.into(),
        playing,
        rate: 1.,
        ..Record::default()
    };
    if passive {
        let (duration, position, age, present) = timeline(session)?;
        if playing {
            row.rate = rate(&info).unwrap_or(1.);
        }
        let Some(t) = passive_timeline(duration, position, age, present, playing, row.rate) else {
            return Ok(None);
        };
        row.timeline = t;
        row.at = now();
        identify(&mut row, None);
    }
    Ok(Some(Candidate {
        session: session.clone(),
        properties,
        row,
        rank,
    }))
}
fn identify(row: &mut Record, serial: Option<u64>) {
    let hash = source::track_hash(
        row.title
            .iter()
            .copied()
            .chain([10])
            .chain(row.artist.iter().copied()),
    );
    row.target = if let Some(serial) = serial {
        Target {
            session: serial,
            id: format!("system:{serial}:{hash}").into(),
        }
    } else {
        Target {
            session: source::track_hash(row.app.encode_utf16()),
            id: format!("netease:{hash}").into(),
        }
    };
}
fn rate(info: &Info) -> Option<f64> {
    info.PlaybackRate().and_then(|r| r.Value()).ok()
}
fn timeline(session: &Session) -> Result<(f64, f64, f64, bool)> {
    let t = session.GetTimelineProperties()?;
    let stamp = t.LastUpdatedTime()?.UniversalTime;
    let mut time = FILETIME::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    let utc = ((time.dwHighDateTime as i64) << 32) | time.dwLowDateTime as i64;
    let seconds = |end: i64, start: i64| (i128::from(end) - i128::from(start)) as f64 / 10_000_000.;
    let start = t.StartTime()?.Duration;
    Ok((
        seconds(t.EndTime()?.Duration, start),
        seconds(t.Position()?.Duration, start),
        seconds(utc, stamp),
        stamp > 0,
    ))
}
fn passive_timeline(
    duration: f64,
    position: f64,
    age: f64,
    present: bool,
    playing: bool,
    rate: f64,
) -> Option<Timeline> {
    if !present
        || !age.is_finite()
        || age < -1.
        || !(duration > 0. && duration <= 86400.)
        || !(0.0..=duration + 0.25).contains(&position)
    {
        return None;
    }
    if playing && (!(rate > 0. && rate <= 8.) || position + age * rate > duration + 1.) {
        return None;
    }
    Some(Timeline {
        duration,
        position: (position + if playing { age.max(0.) * rate } else { 0. }).min(duration),
        known: true,
    })
}
fn fill(row: &mut Record, session: &Session) -> Result<()> {
    let info = session.GetPlaybackInfo()?;
    row.rate = rate(&info)
        .filter(|v| (0.0..=8.0).contains(v))
        .unwrap_or(1.);
    if let Ok((duration, pos, age, present)) = timeline(session) {
        row.timeline = Timeline::read(
            duration,
            pos,
            if age > 0. { age * row.rate } else { age },
            present,
            row.playing,
        );
    }
    if let Ok(c) = info.Controls() {
        let f = &mut row.caps;
        f.play = c.IsPlayEnabled().unwrap_or(false);
        f.pause = c.IsPauseEnabled().unwrap_or(false);
        f.toggle = c.IsPlayPauseToggleEnabled().unwrap_or(false);
        f.previous = c.IsPreviousEnabled().unwrap_or(false);
        f.next = c.IsNextEnabled().unwrap_or(false);
        f.seek = row.timeline.known
            && row.timeline.duration > 0.
            && c.IsPlaybackPositionEnabled().unwrap_or(false);
        if let Ok(mode) = info.AutoRepeatMode().and_then(|m| m.Value()) {
            if (0..=2).contains(&mode.0) {
                f.repeat_mode = mode.0;
                f.repeat = c.IsRepeatEnabled().unwrap_or(false);
            }
        }
    }
    Ok(())
}

const LIMIT: usize = 2 * 1024 * 1024;
fn thumbnail(properties: &Properties) -> Option<Arc<str>> {
    let stream = wait(properties.Thumbnail().ok()?.OpenReadAsync().ok()?, 350).ok()?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let mut bytes = Vec::new();
    loop {
        // Some players report Size=0 for valid streams.
        let load = reader
            .LoadAsync(64 * 1024)
            .ok()?
            .cast::<IAsyncOperation<u32>>()
            .ok()?;
        let count = wait(load, 350).ok()? as usize;
        if count == 0 {
            break;
        }
        let start = bytes.len();
        if count > LIMIT - start {
            return None;
        }
        bytes.resize(start + count, 0);
        reader.ReadBytes(&mut bytes[start..]).ok()?;
    }
    encode(&bytes)
}
fn encode(bytes: &[u8]) -> Option<Arc<str>> {
    if !(8..=LIMIT).contains(&bytes.len()) {
        return None;
    }
    crate::preview::data_url(bytes, !bytes.starts_with(b"\x89P")).map(Into::into)
}

pub(super) fn manager() -> Result<Manager> {
    wait(Manager::RequestAsync()?, 1200)
}
pub(super) fn passive(manager: &Manager) -> Result<Option<Record>> {
    let mut paused = None;
    for s in manager.GetSessions()? {
        if let Ok(Some(c)) = read(&s, false, false, true, paused.is_none()) {
            if c.row.playing {
                return Ok(Some(c.row));
            }
            if paused.is_none() {
                paused = Some(c.row);
            }
        }
    }
    Ok(paused)
}
pub(super) struct Selection {
    session: Session,
    token: Option<i64>,
    key: Arc<str>,
    artwork: Arc<str>,
}
impl Drop for Selection {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
    }
}
pub(super) fn select(
    manager: &Manager,
    selected: &mut Option<Selection>,
    serial: &mut u64,
    state: &Arc<Shared>,
) -> Result<Option<Record>> {
    let current = manager.GetCurrentSession().ok();
    let mut best: Option<Candidate> = None;
    for session in manager.GetSessions()? {
        let held = selected.as_ref().is_some_and(|s| s.session == session);
        if let Ok(Some(candidate)) = read(
            &session,
            current.as_ref() == Some(&session),
            held,
            false,
            true,
        ) {
            if best.as_ref().is_none_or(|prev| candidate.rank > prev.rank) {
                best = Some(candidate);
            }
        }
    }
    let Some(mut candidate) = best else {
        *selected = None;
        return Ok(None);
    };
    let row = &mut candidate.row;
    fill(row, &candidate.session)?;
    if selected
        .as_ref()
        .is_none_or(|s| s.session != candidate.session)
    {
        *selected = None;
        *serial = serial.wrapping_add(1).max(1);
        let weak = Arc::downgrade(state);
        let token = candidate
            .session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                if let Some(shared) = weak.upgrade() {
                    shared.playback_changed();
                }
                Ok(())
            }))
            .ok();
        *selected = Some(Selection {
            session: candidate.session,
            token,
            key: Arc::default(),
            artwork: Arc::default(),
        });
    }
    identify(row, Some(*serial));
    if let Some(s) = selected.as_mut() {
        if s.key != row.target.id || s.artwork.is_empty() {
            s.key = row.target.id.clone();
            s.artwork = thumbnail(&candidate.properties).unwrap_or_default();
        }
        row.artwork = s.artwork.clone();
    }
    Ok(Some(candidate.row))
}

pub(super) fn allowed(request: u64, serial: u64, listed: bool) -> bool {
    serial != 0 && request == serial && listed
}
pub(super) fn dispatch(
    manager: &Manager,
    selection: &Selection,
    serial: u64,
    request: &Request,
    state: &Shared,
) -> Result<()> {
    let s = &selection.session;
    if !allowed(
        request.target.session,
        serial,
        manager.GetSessions()?.into_iter().any(|m| m == *s),
    ) {
        return Ok(());
    }
    // The same browser tab can change tracks or navigate to a filtered site.
    let Some(mut c) = read(s, false, true, false, true)? else {
        return Ok(());
    };
    let row = &mut c.row;
    identify(row, Some(serial));
    fill(row, s)?;
    // The provider may have closed during its asynchronous metadata read.
    if !manager.GetSessions()?.into_iter().any(|m| m == *s) {
        return Ok(());
    }
    let at = now();
    if !request.matches(row, at) || !state.lock().current(request, at) {
        return Ok(());
    }
    let op = match request.action {
        Action::Playing(play) if play == row.playing => return Ok(()),
        Action::Playing(true) if row.caps.play => s.TryPlayAsync()?,
        Action::Playing(false) if row.caps.pause => s.TryPauseAsync()?,
        Action::Playing(_) => s.TryTogglePlayPauseAsync()?,
        Action::Previous => s.TrySkipPreviousAsync()?,
        Action::Next => s.TrySkipNextAsync()?,
        Action::Repeat(mode) if (0..=2).contains(&mode) => {
            s.TryChangeAutoRepeatModeAsync(MediaPlaybackAutoRepeatMode(mode))?
        }
        Action::Repeat(_) => return Ok(()),
        Action::Seek(seconds) => {
            let t = s.GetTimelineProperties()?;
            let Some(ticks) = Timeline::seek(
                seconds,
                t.StartTime()?.Duration,
                t.EndTime()?.Duration,
                t.MinSeekTime()?.Duration,
                t.MaxSeekTime()?.Duration,
            ) else {
                return Ok(());
            };
            s.TryChangePlaybackPositionAsync(ticks)?
        }
    };
    let _ = wait(op, 800)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_encoded_artwork_and_passive_measurements() {
        assert!(encode(&[0; 7]).is_none());
        assert!(encode(&vec![0; LIMIT + 1]).is_none());
        assert_eq!(
            &*encode(b"\x89PNG\r\n\x1a\n").unwrap(),
            "data:image/png;base64,iVBORw0KGgo="
        );
        assert_eq!(
            &*encode(&[0; 9]).unwrap(),
            "data:image/jpeg;base64,AAAAAAAAAAAA"
        );
        assert!(passive_timeline(180., 0., 0., false, true, 1.).is_none());
        assert!(passive_timeline(180., 179., 1.5, true, true, 2.).is_none());
        assert!(passive_timeline(180., 35., 1., true, true, 0.).is_none());
        assert_eq!(
            passive_timeline(180., 35., 1., true, false, 0.)
                .unwrap()
                .position,
            35.
        );
        assert_eq!(
            passive_timeline(180., 35., 1., true, true, 2.)
                .unwrap()
                .position,
            37.
        );
    }
}
