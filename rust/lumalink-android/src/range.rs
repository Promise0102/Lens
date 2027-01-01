//! Direct and relayed WindSend share a positioned range pump. Each side
//! keeps its reusable JVM buffer. Cancellation and provider exceptions cross
//! the native call unchanged. Never publish progress for an incomplete write.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JValue},
    sys::{jboolean, jbyteArray, jint, jlong},
};
use std::ptr;
use zeroize::Zeroizing;

trait Port {
    fn read(&mut self, position: i64, count: i32) -> Option<i32>;
    fn write(&mut self, position: i64, offset: i32, count: i32) -> Option<i32>;
    fn progress(&mut self, count: i32) -> Option<()>;
}

fn copy(port: &mut impl Port, start: i64, length: i64, capacity: i32) -> Option<()> {
    if start < 0 || length < 0 || capacity <= 0 {
        return None;
    }
    let end = start.checked_add(length)?;
    let mut cursor = start;
    while cursor < end {
        let count = (end - cursor).min(i64::from(capacity)) as i32;
        let read = port.read(cursor, count)?;
        if !(0..=count).contains(&read) {
            return None;
        }
        if read == 0 {
            continue;
        }
        let mut offset = 0;
        while offset < read {
            let left = read - offset;
            let n = port.write(cursor, offset, left)?;
            if !(1..=left).contains(&n) {
                return None;
            }
            cursor += i64::from(n);
            offset += n;
        }
        port.progress(read)?;
    }
    Some(())
}

struct JvmPort<'a> {
    env: JNIEnv<'a>,
    io: JObject<'a>,
}
impl Port for JvmPort<'_> {
    fn read(&mut self, position: i64, count: i32) -> Option<i32> {
        self.env
            .call_method(
                &self.io,
                "read",
                "(JI)I",
                &[JValue::Long(position), JValue::Int(count)],
            )
            .ok()?
            .i()
            .ok()
    }
    fn write(&mut self, position: i64, offset: i32, count: i32) -> Option<i32> {
        self.env
            .call_method(
                &self.io,
                "write",
                "(JII)I",
                &[
                    JValue::Long(position),
                    JValue::Int(offset),
                    JValue::Int(count),
                ],
            )
            .ok()?
            .i()
            .ok()
    }
    fn progress(&mut self, count: i32) -> Option<()> {
        self.env
            .call_method(&self.io, "progress", "(I)V", &[JValue::Int(count)])
            .ok()?
            .v()
            .ok()
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_transfer<'a>(
    env: JNIEnv<'a>,
    _: JObject,
    io: JObject<'a>,
    start: jlong,
    length: jlong,
    capacity: jint,
) -> jboolean {
    copy(&mut JvmPort { env, io }, start, length, capacity)
        .is_some()
        .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_prefixed(
    env: JNIEnv,
    _: JObject,
    body: JByteArray,
    limit: jint,
) -> jbyteArray {
    (|| {
        let size = env.get_array_length(&body).ok()?;
        if !(1..=limit).contains(&size) {
            return None;
        }
        let buffer = env.new_byte_array(size.checked_add(4)?).ok()?;
        let mut bytes = Zeroizing::new(vec![0i8; size as usize]);
        env.get_byte_array_region(body, 0, &mut bytes).ok()?;
        env.set_byte_array_region(&buffer, 0, &size.to_le_bytes().map(|v| v as i8))
            .ok()?;
        env.set_byte_array_region(&buffer, 4, &bytes).ok()?;
        Some(buffer.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_headerLength(
    env: JNIEnv,
    _: JObject,
    prefix: JByteArray,
    limit: jint,
) -> jint {
    let mut bytes = [0; 4];
    if env.get_byte_array_region(prefix, 0, &mut bytes).is_err() {
        return 0;
    }
    let size = i32::from_le_bytes(bytes.map(|v| v as u8));
    if (1..=limit).contains(&size) { size } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Memory {
        positions: Vec<(i64, i32)>,
        progress: Vec<i32>,
        fail: bool,
    }
    impl Port for Memory {
        fn read(&mut self, _: i64, count: i32) -> Option<i32> {
            Some(count.min(3))
        }
        fn write(&mut self, p: i64, offset: i32, _: i32) -> Option<i32> {
            self.positions.push((p, offset));
            Some(if self.fail && offset > 0 { 0 } else { 1 })
        }
        fn progress(&mut self, n: i32) -> Option<()> {
            self.progress.push(n);
            Some(())
        }
    }
    #[test]
    fn partial_writes_advance_byte_offsets_and_report_only_complete_buffers() {
        let mut io = Memory::default();
        assert!(copy(&mut io, 9, 5, 4).is_some());
        assert_eq!(io.positions, [(9, 0), (10, 1), (11, 2), (12, 0), (13, 1)]);
        assert_eq!(io.progress, [3, 2]);
        io.fail = true;
        assert!(copy(&mut io, 9, 5, 4).is_none());
        assert!(copy(&mut io, i64::MAX, 1, 4).is_none());
        assert_eq!(io.progress, [3, 2]);
    }
}
