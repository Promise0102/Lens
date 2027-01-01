//! Schema 1 uses the definite-length CBOR maps emitted by nlohmann::json.
//! Decode only while Windows owns the decrypted buffer. No borrowed image,
//! path or thumbnail may escape the synchronous native callbacks.
use super::*;
#[cfg(test)]
mod tests;
use minicbor::{Decoder, Encoder, encode::Write};

#[repr(C)]
struct Record {
    clip: Clip,
    metadata: Metadata,
    thumbnail: Bytes,
}
#[repr(C)]
struct Archive {
    ctx: *const c_void,
    count: usize,
    read: extern "C" fn(*const c_void, usize) -> Record,
}
#[repr(C)]
struct Target {
    ctx: *mut c_void,
    // Windows verifies that a sidecar exists or that WIC can decode the old
    // embedded bitmap. A bad image must not exhaust the remaining budget.
    admit: extern "C" fn(*mut c_void, &Record, Restore, bool) -> bool,
    stash: extern "C" fn(*mut c_void, Text) -> bool,
}
const _: () = assert!(std::mem::size_of::<Record>() == 136);

// Measure before writing. This both bounds the allocation and avoids leaving
// copies of the cleartext history in successive, reallocated Vec buffers.
struct Measure(usize);
impl Write for Measure {
    type Error = ();
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|&n| n <= DISK_LIMIT)
            .ok_or(())?;
        Ok(())
    }
}
fn wipe(buf: &mut [u8]) {
    buf.fill(0);
    std::hint::black_box(buf);
}

fn string<W: Write>(out: &mut Encoder<W>, value: Text, limit: usize) -> Option<()> {
    if value.size > limit {
        return None;
    }
    let text = String::from_utf16(value.view()).ok()?;
    let ok = out.str(&text).is_ok();
    wipe(&mut text.into_bytes());
    ok.then_some(())
}
fn paths<W: Write>(out: &mut Encoder<W>, list: Paths, limit: usize) -> Option<()> {
    if list.len > limit {
        return None;
    }
    out.array(list.len as u64).ok()?;
    for i in 0..list.len {
        string(out, list.get(i), MAX_PATH)?;
    }
    Some(())
}
fn encode<W: Write>(writer: W, rows: &Archive, files: Paths) -> Option<()> {
    if rows.count > MAX_ROWS {
        return None;
    }
    let mut e = Encoder::new(writer);
    e.map(3).ok()?.str("files").ok()?;
    paths(&mut e, files, STASH_LIMIT)?;
    e.str("history").ok()?.array(rows.count as u64).ok()?;
    for i in 0..rows.count {
        let row = (rows.read)(rows.ctx, i);
        let c = &row.clip;
        let m = &row.metadata;
        let extra = lens_clip_save(c).metadata;
        if c.image.len > MAX_IMAGE
            || (extra && (row.thumbnail.len > 64 * 64 * 4 || row.thumbnail.len != m.thumb_bytes))
        {
            return None;
        }
        // Preserve the old writer's lexicographic map order for fixtures
        // and for applications rolling back to a pre-migration build.
        e.map(if extra { 14 } else { 7 }).ok()?;
        e.str("effect").ok()?.u32(c.effect).ok()?;
        e.str("files").ok()?;
        paths(&mut e, c.files, MAX_FILES)?;
        e.str("id").ok()?.u64(c.id).ok()?;
        e.str("image").ok()?.bytes(c.image.view()).ok()?;
        if extra {
            e.str("imageBytes").ok()?.u64(c.stored_size as u64).ok()?;
            e.str("imageHash").ok()?.u64(c.hash).ok()?;
            e.str("imageHeight").ok()?.u32(m.height).ok()?;
        }
        e.str("imageType").ok()?.u32(c.image_type).ok()?;
        if extra {
            e.str("imageWidth").ok()?.u32(m.width).ok()?;
        }
        e.str("kind").ok()?.u32(c.kind).ok()?;
        e.str("text").ok()?;
        string(&mut e, c.text, crate::paste::TEXT_LIMIT)?;
        if extra {
            e.str("thumb").ok()?.bytes(row.thumbnail.view()).ok()?;
            e.str("thumbHeight").ok()?.u32(m.thumb_height).ok()?;
            e.str("thumbWidth").ok()?.u32(m.thumb_width).ok()?;
        }
    }
    e.str("schema").ok()?.u32(SCHEMA).ok()?;
    Some(())
}
fn bytes(b: &[u8]) -> Bytes {
    Bytes {
        ptr: b.as_ptr(),
        len: b.len(),
    }
}
fn text(s: &[u16]) -> Text {
    Text {
        ptr: s.as_ptr(),
        size: s.len(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_clip_encode(
    rows: &Archive,
    files: Paths,
    ctx: *const c_void,
    protect: extern "C" fn(*const c_void, Bytes) -> bool,
) -> bool {
    let mut size = Measure(0);
    if encode(&mut size, rows, files).is_none() {
        return false;
    }
    let mut buf = Vec::new();
    if buf.try_reserve_exact(size.0).is_err() {
        return false;
    }
    buf.resize(size.0, 0);
    let mut writer = &mut buf[..];
    let result = encode(&mut writer, rows, files).is_some()
        && writer.is_empty()
        && protect(ctx, bytes(&buf));
    wipe(&mut buf);
    result
}

// Bound framing before invoking any host callback. A malformed envelope or
// truncated last row must never publish a partial snapshot. Within a sound
// envelope, a semantically invalid row is skipped independently.
fn item<'a>(d: &mut Decoder<'a>, depth: u8) -> Option<&'a [u8]> {
    let start = d.position();
    let lead = *d.input().get(start)?;
    if depth > 5 || lead & 31 == 31 {
        return None;
    }
    match lead >> 5 {
        4 => {
            let n = d.array().ok()??;
            if n > 4096 {
                return None;
            }
            for _ in 0..n {
                item(d, depth + 1)?;
            }
        }
        5 => {
            let n = d.map().ok()??;
            if n > 64 {
                return None;
            }
            for _ in 0..n {
                item(d, depth + 1)?;
                item(d, depth + 1)?;
            }
        }
        6 => return None,
        _ => d.skip().ok()?,
    }
    d.input().get(start..d.position())
}

fn fields<'a, const N: usize>(data: &'a [u8], keys: [&str; N]) -> Option<[Option<&'a [u8]>; N]> {
    let mut d = Decoder::new(data);
    let len = d.map().ok()??;
    if len > 64 {
        return None;
    }
    let mut fields = [None; N];
    for _ in 0..len {
        let key = d.str().ok()?;
        let value = item(&mut d, 1)?;
        if let Some(i) = keys.iter().position(|&k| k == key)
            && fields[i].replace(value).is_some()
        {
            return None;
        }
    }
    (d.position() == data.len()).then_some(fields)
}
fn unsigned<T: TryFrom<u64>>(data: Option<&[u8]>, default: u64) -> Option<T> {
    let n = match data {
        Some(raw) => Decoder::new(raw).u64().ok()?,
        None => default,
    };
    n.try_into().ok()
}
fn wide(s: &str, limit: usize) -> Option<Vec<u16>> {
    if s.len() > limit * 3 || s.as_bytes().contains(&0) {
        return None;
    }
    let value: Vec<_> = s.encode_utf16().collect();
    (value.len() <= limit).then_some(value)
}
extern "C" fn path(ctx: *const c_void, i: usize) -> Text {
    // The callback only runs for indices < files.len() on a live row.
    text(unsafe { &*ctx.cast::<Vec<u16>>().add(i) })
}
fn decode_row(data: &[u8], count: usize, used: usize, target: &Target) -> Option<Decision> {
    let [
        id,
        kind,
        label,
        effect,
        image_type,
        files,
        image,
        size,
        hash,
        w,
        h,
        tw,
        th,
        thumb,
    ] = fields(
        data,
        [
            "id",
            "kind",
            "text",
            "effect",
            "imageType",
            "files",
            "image",
            "imageBytes",
            "imageHash",
            "imageWidth",
            "imageHeight",
            "thumbWidth",
            "thumbHeight",
            "thumb",
        ],
    )?;
    let kind: u32 = unsigned(kind, u64::MAX)?;
    let image_type: u32 = unsigned(image_type, u64::MAX)?;
    if kind > 2 || image_type > 2 {
        return None;
    }
    let units = wide(Decoder::new(label?).str().ok()?, crate::paste::TEXT_LIMIT)?;
    let mut f = Decoder::new(files?);
    let num = usize::try_from(f.array().ok()??).ok()?.min(MAX_FILES);
    let paths = (0..num)
        .map(|_| wide(f.str().ok()?, MAX_PATH))
        .collect::<Option<Vec<_>>>()?;
    let image = Decoder::new(image?).bytes().ok()?;
    if image.len() > MAX_IMAGE || (kind != 2 && !image.is_empty()) {
        return None;
    }
    let sidecar = kind == 2 && image.is_empty();
    let mut rec = Record {
        clip: Clip {
            id: unsigned(id, 0)?,
            kind,
            text: text(&units),
            effect: unsigned(effect, 1)?,
            image_type,
            files: Paths {
                ctx: paths.as_ptr().cast(),
                len: paths.len(),
                read: Some(path),
            },
            image: bytes(image),
            ..Clip::default()
        },
        metadata: Metadata::default(),
        thumbnail: Bytes::default(),
    };
    if sidecar {
        let bitmap = Decoder::new(thumb?).bytes().ok()?;
        rec.clip.stored_size = unsigned(size, 0)?;
        rec.clip.hash = unsigned(hash, 0)?;
        rec.clip.external = true;
        rec.clip.thumbnail = true;
        rec.thumbnail = bytes(bitmap);
        rec.metadata = Metadata {
            width: unsigned(w, 0)?,
            height: unsigned(h, 0)?,
            thumb_width: unsigned(tw, 0)?,
            thumb_height: unsigned(th, 0)?,
            thumb_bytes: bitmap.len(),
        };
    }
    let plan = lens_clip_restore(&rec.clip, &rec.metadata, count, used);
    if plan.action == Restore::Skip || plan.action == Restore::Stop {
        return None;
    }
    rec.clip.effect = plan.effect;
    (target.admit)(target.ctx, &rec, plan.action, plan.fits).then_some(plan)
}

fn decode(data: &[u8], target: &Target) -> Option<()> {
    let [schema, history, files] = fields(data, ["schema", "history", "files"])?;
    if unsigned::<u32>(schema, 0)? != SCHEMA {
        return None;
    }
    let mut rows = Decoder::new(history?);
    let mut stash = Decoder::new(files?);
    let len = rows.array().ok()??;
    let paths = stash.array().ok()??;
    let (mut count, mut used) = (0, 0);
    for _ in 0..len {
        if count >= MAX_ROWS {
            break;
        }
        if let Some(plan) = decode_row(item(&mut rows, 1)?, count, used, target) {
            if !plan.fits {
                break;
            }
            used = plan.bytes;
            count += 1;
        }
    }
    let mut accepted = 0;
    for _ in 0..paths {
        if accepted == STASH_LIMIT {
            break;
        }
        if let Ok(value) = Decoder::new(item(&mut stash, 1)?).str()
            && let Some(units) = wide(value, MAX_PATH)
            && !units.is_empty()
            && (target.stash)(target.ctx, text(&units))
        {
            accepted += 1;
        }
    }
    Some(())
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_decode(data: Bytes, target: &Target) -> bool {
    data.len > 0
        && data.len <= DISK_LIMIT
        && !data.ptr.is_null()
        && decode(data.view(), target).is_some()
}
