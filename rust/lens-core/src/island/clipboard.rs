//! Island clipboard policy. All UTF-16 paths, bitmaps and rows are borrowed
//! for one synchronous call. A plan refers to original row positions, never
//! copies image bytes and never needs to decrypt a file to compare two clips.
mod codec;
use super::{Text, c_void};
use std::collections::HashSet;

const MAX_ROWS: usize = 1000;
const BUDGET: usize = 96 * 1024 * 1024;
const MAX_PATH: usize = 32760;
#[unsafe(export_name = "lens_clip_max_image")]
static MAX_IMAGE: usize = 64 * 1024 * 1024;
#[unsafe(export_name = "lens_clip_disk_limit")]
static DISK_LIMIT: usize = 128 * 1024 * 1024;
#[unsafe(export_name = "lens_clip_max_files")]
static MAX_FILES: usize = 200;
#[unsafe(export_name = "lens_clip_max_path")]
static PATH_LIMIT: usize = MAX_PATH;
#[unsafe(export_name = "lens_clip_schema")]
static SCHEMA: u32 = 1;
#[unsafe(export_name = "lens_clip_max_rows")]
static ROW_LIMIT: usize = MAX_ROWS;
#[unsafe(export_name = "lens_clip_stash_limit")]
static STASH_LIMIT: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Bytes {
    ptr: *const u8,
    len: usize,
}
impl Bytes {
    fn view(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // The C++ owner guarantees a live buffer for each nonempty span.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Paths {
    ctx: *const c_void,
    len: usize,
    read: Option<extern "C" fn(*const c_void, usize) -> Text>,
}
impl Paths {
    fn get(&self, i: usize) -> Text {
        self.read.map_or(Text::default(), |read| read(self.ctx, i))
    }
    fn same(&self, other: &Self) -> bool {
        self.len == other.len && (0..self.len).all(|i| self.get(i).view() == other.get(i).view())
    }
}
fn valid_path(p: Text) -> bool {
    (1..=MAX_PATH).contains(&p.size) && !p.view().contains(&0)
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_files_valid(paths: Paths) -> bool {
    (1..=MAX_FILES).contains(&paths.len) && (0..paths.len).all(|i| valid_path(paths.get(i)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_stash(paths: Paths, candidate: Text) -> bool {
    paths.len < STASH_LIMIT
        && valid_path(candidate)
        && (0..paths.len).all(|i| paths.get(i).view() != candidate.view())
}

// Retain the schema-1 identity of a sidecar after its bytes leave memory.
#[unsafe(no_mangle)]
extern "C" fn lens_clip_hash(image: Bytes) -> u64 {
    let mut hash = 0x9e3779b97f4a7c15 ^ image.len as u64;
    let mut words = image.view().chunks_exact(8);
    for block in &mut words {
        hash =
            (hash ^ u64::from_le_bytes(block.try_into().unwrap())).wrapping_mul(0xff51afd7ed558ccd);
        hash ^= hash >> 32;
    }
    for &b in words.remainder() {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    hash ^ (hash >> 29)
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Clip {
    id: u64,
    text: Text,
    files: Paths,
    image: Bytes,
    stored_size: usize,
    hash: u64,
    kind: u32,
    effect: u32,
    image_type: u32,
    external: bool,
    thumbnail: bool,
}
impl Clip {
    fn size(&self) -> usize {
        if self.image.len == 0 {
            self.stored_size
        } else {
            self.image.len
        }
    }
    fn identity(&self) -> u64 {
        if self.image.len == 0 || self.stored_size == self.image.len {
            self.hash
        } else {
            lens_clip_hash(self.image)
        }
    }
    fn weight(&self) -> usize {
        let mut units = self.text.size;
        for i in 0..self.files.len {
            units = units.saturating_add(self.files.get(i).size);
        }
        self.image
            .len
            .max(self.stored_size)
            .saturating_add(units.saturating_mul(2))
    }
    fn same(&self, b: &Self) -> bool {
        self.kind == b.kind
            && self.effect == b.effect
            && self.image_type == b.image_type
            && self.size() == b.size()
            && self.text.view() == b.text.view()
            && self.files.same(&b.files)
            && if self.image.len != 0 && b.image.len != 0 {
                self.image.view() == b.image.view()
            } else {
                self.identity() == b.identity()
            }
    }
    fn stored(&self) -> bool {
        self.kind == 2 && self.image.len == 0 && self.external
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_same(a: &Clip, b: &Clip) -> bool {
    a.same(b)
}

const _: () = assert!(std::mem::size_of::<Clip>() == 96);

#[repr(C)]
struct History {
    ctx: *const c_void,
    len: usize,
    read: extern "C" fn(*const c_void, usize) -> Clip,
}
impl History {
    fn rows(&self) -> impl Iterator<Item = Clip> + '_ {
        (0..self.len).map(|i| (self.read)(self.ctx, i))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_find(rows: &History, id: u64) -> usize {
    if id == 0 {
        return rows.len;
    }
    rows.rows().position(|r| r.id == id).unwrap_or(rows.len)
}

fn allocate(next: &mut u64, mut used: impl FnMut(u64) -> bool) -> u64 {
    loop {
        let id = *next;
        *next = next.wrapping_add(1);
        if id != 0 && !used(id) {
            return id;
        }
    }
}

// Reserve every original ID before repairing old entries. In particular,
// wrapping at u64::MAX must not alias a later, valid image sidecar.
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clip_migrate(rows: &History, ids: *mut u64) -> u64 {
    if rows.len == 0 || ids.is_null() {
        return 1;
    }
    let ids = unsafe { std::slice::from_raw_parts_mut(ids, rows.len) };
    let mut occupied = HashSet::with_capacity(rows.len);
    let mut next = 1;
    for (slot, row) in ids.iter_mut().zip(rows.rows()) {
        if row.id >= next {
            next = row.id.wrapping_add(1);
        }
        *slot = if row.id != 0 && occupied.insert(row.id) {
            row.id
        } else {
            0
        };
    }
    for slot in ids.iter_mut().filter(|slot| **slot == 0) {
        *slot = allocate(&mut next, |id| occupied.contains(&id));
        occupied.insert(*slot);
    }
    next
}

#[repr(C)]
#[derive(Debug, PartialEq)]
struct Plan {
    id: u64,
    keep: usize,
    capture: bool,
    admitted: bool,
    externalize: bool,
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_clip_remember(
    rows: &History,
    candidate: &Clip,
    enabled: bool,
    limit: usize,
    next: &mut u64,
    keep: *mut usize,
) -> Plan {
    let unchanged = Plan {
        id: 0,
        keep: rows.len,
        capture: false,
        admitted: false,
        externalize: false,
    };
    if !enabled || (rows.len > 0 && keep.is_null()) {
        return unchanged;
    }
    let mut duplicate = None;
    let mut count = 0;
    let mut bytes = candidate.weight();
    let admitted = limit != 0 && bytes <= BUDGET;
    let mut full = !admitted;
    for (i, row) in rows.rows().enumerate() {
        if row.same(candidate) {
            if i == 0 {
                return unchanged;
            }
            duplicate.get_or_insert(row.id);
            continue;
        }
        // Once an older entry exceeds the budget, discard the entire tail.
        // Continue searching for a stable ID even outside the retained prefix.
        if full {
            continue;
        }
        bytes = bytes.saturating_add(row.weight());
        if count + 1 >= limit || bytes > BUDGET {
            full = true;
            continue;
        }
        // The host provides one slot per original row.
        unsafe { keep.add(count).write(i) };
        count += 1;
    }
    let id = duplicate.unwrap_or_else(|| allocate(next, |id| lens_clip_find(rows, id) != rows.len));
    Plan {
        id,
        keep: count,
        capture: true,
        admitted,
        externalize: admitted && candidate.kind == 2 && candidate.image.len != 0,
    }
}

#[repr(C)]
struct Preferences {
    limit: usize,
    keep: usize,
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_preferences(
    rows: &History,
    was: bool,
    enabled: bool,
    old: usize,
    requested: usize,
) -> Preferences {
    let limit = requested.clamp(1, MAX_ROWS);
    // Disabling capture, corrupt settings and renewed consent preserve the
    // saved history until an explicit limit change or the next capture.
    let keep = if was && enabled && old != limit {
        let mut budget = BUDGET;
        rows.rows()
            .take(limit)
            .take_while(|r| {
                let Some(left) = budget.checked_sub(r.weight()) else {
                    return false;
                };
                budget = left;
                true
            })
            .count()
    } else {
        rows.len
    };
    Preferences { limit, keep }
}

#[repr(C)]
#[derive(Default)]
struct Metadata {
    width: u32,
    height: u32,
    thumb_width: u32,
    thumb_height: u32,
    thumb_bytes: usize,
}
#[repr(u32)]
#[derive(Debug, PartialEq, Clone, Copy)]
enum Restore {
    Skip,
    Stop,
    Inline,
    Decode,
    Sidecar,
}
#[repr(C)]
struct Decision {
    action: Restore,
    effect: u32,
    bytes: usize,
    fits: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_restore(c: &Clip, m: &Metadata, count: usize, used: usize) -> Decision {
    let effect = if c.effect == 2 { 2 } else { 1 };
    let skip = Decision {
        action: Restore::Skip,
        effect,
        bytes: used,
        fits: false,
    };
    let stop = Decision {
        action: Restore::Stop,
        effect,
        bytes: used,
        fits: false,
    };
    if count >= MAX_ROWS {
        return stop;
    }
    if c.image_type > 2 || c.text.size > crate::paste::TEXT_LIMIT {
        return skip;
    }
    let action = match c.kind {
        0 if c.text.size != 0 => Restore::Inline,
        1 if lens_clip_files_valid(c.files) => Restore::Inline,
        2 if (1..=MAX_IMAGE).contains(&c.image.len) => Restore::Decode,
        2 if c.id != 0
            && c.image.len == 0
            && (1..=MAX_IMAGE).contains(&c.stored_size)
            && m.width > 0
            && m.height > 0
            && (1..=64).contains(&m.thumb_width)
            && (1..=64).contains(&m.thumb_height)
            && m.thumb_bytes == (m.thumb_width * m.thumb_height * 4) as usize =>
        {
            Restore::Sidecar
        }
        _ => return skip,
    };
    let bytes = used.saturating_add(c.weight());
    // The host must skip corrupt WIC images before enforcing the budget.
    Decision {
        action,
        effect,
        bytes,
        fits: bytes <= BUDGET,
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_clip_pending(retained: usize, size: usize) -> bool {
    retained
        .checked_add(size)
        .is_some_and(|total| total <= BUDGET)
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
enum File {
    Other,
    Temporary,
    Image,
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_file(name: Text, id: &mut u64) -> File {
    let text = name.view();
    let digits = text
        .iter()
        .take_while(|&&ch| (48..=57).contains(&ch))
        .count();
    if !(1..=20).contains(&digits) {
        return File::Other;
    }
    let tail = &text[digits..];
    if tail.len() > 8
        && tail[..5].iter().copied().eq(".bin.".encode_utf16())
        && tail[tail.len() - 4..]
            .iter()
            .copied()
            .eq(".tmp".encode_utf16())
    {
        return File::Temporary;
    }
    if !tail.iter().copied().eq(".bin".encode_utf16()) {
        return File::Other;
    }
    *id = text[..digits].iter().fold(0u64, |n, &c| {
        n.saturating_mul(10).saturating_add(u64::from(c - 48))
    });
    File::Image
}

#[repr(C)]
struct Save {
    image: bool,
    stored: bool,
    metadata: bool,
    migrate: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_clip_save(c: &Clip) -> Save {
    Save {
        image: c.kind == 2,
        stored: c.stored(),
        metadata: c.stored() && c.thumbnail,
        migrate: c.kind == 2 && c.image.len != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(rows: &[Clip]) -> History {
        extern "C" fn read(ctx: *const c_void, i: usize) -> Clip {
            unsafe { *ctx.cast::<Clip>().add(i) }
        }
        History {
            ctx: rows.as_ptr().cast(),
            len: rows.len(),
            read,
        }
    }
    fn text(value: &[u16]) -> Text {
        Text {
            ptr: value.as_ptr(),
            size: value.len(),
        }
    }
    fn row(id: u64, units: &[u16]) -> Clip {
        Clip {
            id,
            text: text(units),
            effect: 1,
            ..Clip::default()
        }
    }
    #[test]
    fn repeated_copy_moves_the_existing_id_even_past_a_new_limit() {
        let rows = [
            row(40, &[97]),
            row(42, &[98]),
            row(43, &[99]),
            row(44, &[98]),
        ];
        let list = source(&rows);
        let mut keep = [0; 4];
        let mut next = 45;
        let mut capture = |index, enabled, limit| unsafe {
            lens_clip_remember(
                &list,
                &rows[index],
                enabled,
                limit,
                &mut next,
                keep.as_mut_ptr(),
            )
        };
        assert!(!capture(0, true, 4).capture);
        assert!(!capture(1, false, 4).capture);
        let p = capture(1, true, 1);
        assert_eq!((p.id, p.keep), (42, 0));
        let p = capture(1, true, 4);
        assert_eq!((p.id, p.keep, next), (42, 2, 45));
        assert_eq!(keep[..2], [0, 2]);
    }
    #[test]
    fn legacy_ids_repaired_once_and_zero_never_reused() {
        let rows = [0, 7, 7, u64::MAX, 1].map(|id| row(id, &[65]));
        let mut ids = [0; 5];
        let next = unsafe { lens_clip_migrate(&source(&rows), ids.as_mut_ptr()) };
        assert_eq!(ids, [2, 7, 3, u64::MAX, 1]);
        assert_eq!(next, 4);
        let repaired = ids.map(|id| row(id, &[65]));
        let mut second = [0; 5];
        unsafe { lens_clip_migrate(&source(&repaired), second.as_mut_ptr()) };
        assert_eq!(second, ids);
        assert_eq!(lens_clip_find(&source(&rows), 0), 5);
    }
    #[test]
    fn consent_and_history_budget_are_independent() {
        let rows = [
            Clip {
                stored_size: BUDGET - 2,
                ..row(2, &[])
            },
            row(3, &[65]),
            row(4, &[66]),
        ];
        let h = source(&rows);
        assert_eq!(lens_clip_preferences(&h, true, false, 1000, 1).keep, 3);
        assert_eq!(lens_clip_preferences(&h, false, true, 1, 2).keep, 3);
        assert_eq!(lens_clip_preferences(&h, true, true, 1, 3).keep, 2);
        assert_eq!(lens_clip_preferences(&h, true, true, 3, 0).keep, 1);
        assert!(lens_clip_pending(BUDGET - 2, 2));
        assert!(!lens_clip_pending(BUDGET - 2, 3));
        assert!(!lens_clip_pending(usize::MAX, 1));
    }
    #[test]
    fn sidecar_identity_and_schema_validation() {
        let data = b"0123456789abcdefghij";
        let image = Bytes {
            ptr: data.as_ptr(),
            len: data.len(),
        };
        let c = Clip {
            kind: 2,
            id: 5,
            image,
            ..Clip::default()
        };
        let stored = Clip {
            image: Bytes::default(),
            hash: lens_clip_hash(image),
            stored_size: data.len(),
            external: true,
            thumbnail: true,
            ..c
        };
        assert!(c.same(&stored));
        assert!(!c.same(&Clip { hash: 0, ..stored }));
        assert!(!c.same(&Clip {
            effect: 2,
            ..stored
        }));
        assert!(!c.same(&Clip {
            image_type: 2,
            ..stored
        }));
        let m = Metadata {
            width: 3,
            height: 4,
            thumb_width: 64,
            thumb_height: 64,
            thumb_bytes: 16384,
        };
        assert_eq!(
            lens_clip_restore(&stored, &m, 0, 0).action,
            Restore::Sidecar
        );
        assert_eq!(lens_clip_restore(&c, &m, 0, 0).action, Restore::Decode);
        assert_eq!(
            lens_clip_restore(&stored, &m, 1000, 0).action,
            Restore::Stop
        );
        assert!(!lens_clip_restore(&stored, &m, 0, BUDGET - 19).fits);
        assert_eq!(
            lens_clip_restore(
                &stored,
                &Metadata {
                    thumb_bytes: 16383,
                    ..m
                },
                0,
                0
            )
            .action,
            Restore::Skip
        );
        assert!(lens_clip_save(&stored).metadata);
        assert!(lens_clip_save(&c).migrate);
    }
    #[test]
    fn housekeeping_leaves_unrelated_files_untouched() {
        let mut id = 0;
        for (name, expected) in [
            ("21.bin", File::Image),
            ("21.bin.300.tmp", File::Temporary),
            ("21.bin.new", File::Other),
            ("garbage.bin", File::Other),
            ("21.BIN", File::Other),
        ] {
            let units: Vec<_> = name.encode_utf16().collect();
            assert_eq!(lens_clip_file(text(&units), &mut id), expected);
        }
        assert_eq!(id, 21);
        assert!(!lens_clip_stash(Paths::default(), text(&[65, 0, 66])));
    }
}
