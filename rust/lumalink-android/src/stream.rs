//! One verified TLS stream on the caller's IO thread. Only small headers cross
//! into Rust. A reusable JVM array carries file bytes directly between streams.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JValue},
    sys::jboolean,
};
use zeroize::Zeroizing;

const CHUNK: i32 = 64 * 1024;

struct Session<'a> {
    env: JNIEnv<'a>,
    io: JObject<'a>,
    files_only: bool,
    online: bool,
    pending: bool,
}

impl Session<'_> {
    fn event(&mut self, name: &str) -> Option<()> {
        self.env
            .call_method(&self.io, name, "()V", &[])
            .ok()?
            .v()
            .ok()
    }

    fn bytes(&mut self, name: &str, data: &[u8]) -> Option<()> {
        let buf = self
            .env
            .auto_local(self.env.byte_array_from_slice(data).ok()?);
        self.env
            .call_method(&self.io, name, "([B)V", &[JValue::Object(&buf)])
            .ok()?
            .v()
            .ok()
    }

    fn publish(&mut self, candidate: &[u8]) -> Option<bool> {
        let buf = self
            .env
            .auto_local(self.env.byte_array_from_slice(candidate).ok()?);
        self.env
            .call_method(&self.io, "publish", "([B)Z", &[JValue::Object(&buf)])
            .ok()?
            .z()
            .ok()
    }

    fn read_exact(&mut self, buffer: &JByteArray<'_>, count: i32) -> Option<()> {
        let mut offset = 0;
        while offset < count {
            let left = count - offset;
            let n = self
                .env
                .call_method(
                    &self.io,
                    "read",
                    "([BII)I",
                    &[
                        JValue::Object(buffer),
                        JValue::Int(offset),
                        JValue::Int(left),
                    ],
                )
                .ok()?
                .i()
                .ok()?;
            if !(1..=left).contains(&n) {
                return None;
            }
            offset += n;
        }
        Some(())
    }

    fn read(&mut self, count: i32) -> Option<Vec<u8>> {
        let buffer = self.env.auto_local(self.env.new_byte_array(count).ok()?);
        self.read_exact(&buffer, count)?;
        self.env.convert_byte_array(&*buffer).ok()
    }

    fn authenticate(
        &mut self,
        key: JByteArray,
        install: JByteArray,
        model: JByteArray,
    ) -> Option<()> {
        self.event("active")?;
        let challenge = self.read(32)?;
        let key_hex = Zeroizing::new(self.env.convert_byte_array(&key).ok()?);
        if key_hex.len() != 64 {
            return None;
        }
        // Wipe the short-lived Java copy now rather than at socket shutdown.
        self.env.set_byte_array_region(&key, 0, &[0; 64]).ok()?;
        let install = self.env.convert_byte_array(install).ok()?;
        let model = self.env.convert_byte_array(model).ok()?;
        let reply = super::login(
            self.files_only,
            &key_hex,
            &challenge,
            &install,
            str::from_utf8(&model).ok()?,
        )?;
        drop(key_hex);
        self.event("active")?;
        self.bytes("send", &reply)?;
        if self.read(1)? != [1] {
            return None;
        }
        self.event("active")?;
        self.online = true;
        self.event("connected")
    }

    fn file(&mut self, original: &[u8], metadata: &[u8], mut left: i64) -> Option<()> {
        // A failed begin may already have allocated a pending MediaStore row.
        self.pending = true;
        self.bytes("begin", metadata)?;
        let buffer = self.env.auto_local(self.env.new_byte_array(CHUNK).ok()?);
        while left > 0 {
            let count = left.min(i64::from(CHUNK)) as i32;
            self.read_exact(&buffer, count)?;
            self.event("active")?;
            self.env
                .call_method(
                    &self.io,
                    "write",
                    "([BI)V",
                    &[JValue::Object(&buffer), JValue::Int(count)],
                )
                .ok()?
                .v()
                .ok()?;
            left -= i64::from(count);
        }
        self.event("sync")?;
        let mut candidate = original.to_vec();
        let mut index = 0;
        loop {
            self.event("active")?;
            if self.publish(&candidate)? {
                self.pending = false;
                return Some(());
            }
            index += 1;
            candidate = super::storage::collision_name(str::from_utf8(original).ok()?, index)?;
        }
    }

    fn frames(&mut self) -> Option<()> {
        loop {
            let kind = *self.read(1)?.first()?;
            self.event("active")?;
            let limit = super::header_limit(self.files_only, kind.into());
            if limit < 0 {
                return None;
            }
            if limit > 0 {
                let size = i32::from(u16::from_be_bytes(self.read(2)?.try_into().ok()?));
                if !(1..=limit).contains(&size) {
                    return None;
                }
                let body = self.read(size)?;
                let length = if kind == 1 {
                    i64::from_be_bytes(self.read(8)?.try_into().ok()?)
                } else {
                    0
                };
                let payload = super::decode(self.files_only, kind.into(), &body, length)?;
                self.event("active")?;
                if kind == 1 {
                    self.file(&body, &payload, length)?;
                } else {
                    self.bytes("notice", &payload)?;
                }
            }
            // Including heartbeat (0). Never acknowledge an unpublished file.
            self.bytes("send", &[kind])?;
            if kind == 1 {
                self.event("received")?;
            }
        }
    }

    fn finish(&mut self) {
        // An IOException or coroutine cancellation may be pending. JNI forbids
        // normal calls until it is cleared. Run rollback first, then propagate
        // the original exception rather than hiding it behind a cleanup error.
        let original = self.env.exception_occurred().ok().filter(|e| !e.is_null());
        if original.is_some() && self.env.exception_clear().is_err() {
            return;
        }
        let _ = self.env.call_method(
            &self.io,
            "finish",
            "(ZZ)V",
            &[
                JValue::Bool(self.pending.into()),
                JValue::Bool(self.online.into()),
            ],
        );
        if let Some(error) = original {
            let _ = self.env.exception_clear();
            let _ = self.env.throw(error);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_receive<'a>(
    env: JNIEnv<'a>,
    _: JObject,
    files_only: jboolean,
    key: JByteArray,
    install: JByteArray,
    model: JByteArray,
    io: JObject<'a>,
) {
    let mut session = Session {
        env,
        io,
        files_only: files_only != 0,
        pending: false,
        online: false,
    };
    if session.authenticate(key, install, model).is_some() {
        let _ = session.frames();
    }
    session.finish();
}
