use super::*;

#[derive(Default)]
struct Output {
    rows: Vec<(u64, String, Restore)>,
    files: Vec<String>,
}
extern "C" fn accept(ctx: *mut c_void, row: &Record, action: Restore, fits: bool) -> bool {
    let output = unsafe { &mut *ctx.cast::<Output>() };
    if fits {
        output.rows.push((
            row.clip.id,
            String::from_utf16_lossy(row.clip.text.view()),
            action,
        ));
    }
    true
}
extern "C" fn stash(ctx: *mut c_void, path: Text) -> bool {
    unsafe { &mut *ctx.cast::<Output>() }
        .files
        .push(String::from_utf16_lossy(path.view()));
    true
}
fn read(data: &[u8]) -> (bool, Output) {
    let mut out = Output::default();
    let target = Target {
        ctx: (&mut out as *mut Output).cast(),
        admit: accept,
        stash,
    };
    (lens_clip_decode(bytes(data), &target), out)
}
fn archive(n: usize) -> Vec<u8> {
    let label: Vec<_> = "跨端测试 📌".encode_utf16().collect();
    let entries: Vec<_> = (1..=n)
        .map(|i| Record {
            clip: Clip {
                id: i as u64,
                effect: 1,
                text: text(&label),
                ..Default::default()
            },
            metadata: Metadata::default(),
            thumbnail: Bytes::default(),
        })
        .collect();
    extern "C" fn get(p: *const c_void, i: usize) -> Record {
        let r = unsafe { &*p.cast::<Record>().add(i) };
        Record {
            clip: r.clip,
            metadata: Metadata::default(),
            thumbnail: Bytes::default(),
        }
    }
    let rows = Archive {
        ctx: entries.as_ptr().cast(),
        count: n,
        read: get,
    };
    let mut body = Vec::new();
    encode(&mut body, &rows, Paths::default()).unwrap();
    let mut m = Measure(0);
    encode(&mut m, &rows, Paths::default()).unwrap();
    assert_eq!(m.0, body.len());
    body
}
#[test]
fn schema_1_empty_map_and_unicode_window() {
    assert_eq!(
        archive(0),
        b"\xa3\x65files\x80\x67history\x80\x66schema\x01"
    );
    let (ok, out) = read(&archive(MAX_ROWS));
    assert!(ok);
    assert_eq!(out.rows.len(), MAX_ROWS);
    assert_eq!(out.rows[23], (24, "跨端测试 📌".into(), Restore::Inline));
}
#[test]
fn old_snapshot_bad_field_is_local_but_bad_frame_is_atomic() {
    let mut valid = archive(3);
    let second = valid
        .windows(5)
        .enumerate()
        .filter(|(_, w)| *w == b"\x64kind")
        .nth(1)
        .unwrap()
        .0;
    valid[second + 5] = 9;
    let (ok, out) = read(&valid);
    assert!(ok);
    assert_eq!(
        out.rows.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
        [1, 3]
    );
    for n in 0..valid.len() {
        let (ok, out) = read(&valid[..n]);
        assert!(!ok && out.rows.is_empty() && out.files.is_empty());
    }
    *valid.last_mut().unwrap() = 2;
    assert!(!read(&valid).0);
    valid.push(0);
    assert!(!read(&valid).0);
}
#[test]
fn rejects_malformed_or_unbounded_input_at_envelope() {
    let mut duplicate = archive(0);
    duplicate[0] = 0xa4;
    duplicate.extend_from_slice(b"\x66schema\x01");
    assert!(!read(&duplicate).0);
    let mut body = archive(0);
    body[0] = 0xa4;
    body.extend_from_slice(b"\x61x\x81\x81\x81\x81\x81\x81\x01");
    assert!(!read(&body).0);
    assert!(!read(b"\xa1\x67history\x9b\xff\xff\xff\xff\xff\xff\xff\xff").0);
    assert!(!read(b"\xbf\xff").0);
    assert!(Measure(DISK_LIMIT).write_all(&[0]).is_err());
    assert!(Measure(usize::MAX).write_all(&[0]).is_err());
}
