//! JNI transport only. Incoming data is always raw UTF-8, never modified UTF-8.

use jni::{
    JNIEnv,
    objects::{JByteArray, JObject},
    sys::{jboolean, jbyteArray, jint, jlong},
};
use std::ptr;
use zeroize::Zeroizing;

// Kotlin rejects null results before any writes or acknowledgements. A pending
// JVM exception is deliberately preserved when an allocation fails.
fn reply(env: &JNIEnv<'_>, data: Option<Vec<u8>>) -> jbyteArray {
    data.and_then(|bytes| env.byte_array_from_slice(&bytes).ok())
        .map_or(ptr::null_mut(), JByteArray::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_pairedAddress(
    env: JNIEnv,
    _: JObject,
    ip: JByteArray,
    relay: jboolean,
    has_certificate: jboolean,
    key: JByteArray,
) -> jbyteArray {
    let data = (|| {
        let key = Zeroizing::new(env.convert_byte_array(key).ok()?);
        let ip = env.convert_byte_array(ip).ok()?;
        super::session::paired_address(&ip, relay != 0, has_certificate != 0, &key)
            .map(|octets| octets.to_vec())
    })();
    reply(&env, data)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_target(
    _: JNIEnv,
    _: JObject,
    visible: jboolean,
    service: jboolean,
    paused: jboolean,
    count: jint,
    explicit: jboolean,
    index: jint,
) -> jint {
    super::session::target(
        visible != 0,
        service != 0,
        paused != 0,
        count,
        explicit != 0,
        index,
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_serviceAction(
    _: JNIEnv,
    _: JObject,
    stop: jboolean,
    owner: jboolean,
    same_owner: jboolean,
    visible: jboolean,
    notifications: jboolean,
) -> jint {
    super::session::service_action(
        stop != 0,
        owner != 0,
        same_owner != 0,
        visible != 0,
        notifications != 0,
    ) as jint
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_recoveryMs(
    _: JNIEnv,
    _: JObject,
    running: jboolean,
    active: jboolean,
    closed: jboolean,
    recoverable: jboolean,
    previous: jlong,
) -> jlong {
    super::session::recovery_ms(
        running != 0,
        active != 0,
        closed != 0,
        recoverable != 0,
        previous,
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_clipboardAccess(
    _: JNIEnv,
    _: JObject,
    same_visit: jboolean,
    disposed: jboolean,
    paused: jboolean,
    visible: jboolean,
    focused: jboolean,
    background: jboolean,
    unlocked: jboolean,
) -> jboolean {
    super::session::clipboard_access(
        same_visit != 0,
        disposed != 0,
        paused != 0,
        visible != 0,
        focused != 0,
        background != 0,
        unlocked != 0,
    )
    .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_status(
    env: JNIEnv,
    _: JObject,
    clipboard: jboolean,
    island: jboolean,
) -> jbyteArray {
    reply(
        &env,
        Some(
            super::notice::status(clipboard != 0, island != 0)
                .as_bytes()
                .to_vec(),
        ),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_fileNotice(
    env: JNIEnv,
    _: JObject,
    name: JByteArray,
) -> jbyteArray {
    let data = env
        .convert_byte_array(name)
        .ok()
        .and_then(|raw| Some(super::notice::file(str::from_utf8(&raw).ok()?).into_bytes()));
    reply(&env, data)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_sync_DropProtocol_nextRetry(
    _: JNIEnv,
    _: JObject,
    files_only: jboolean,
    current_ms: jlong,
) -> jlong {
    super::next_retry(files_only != 0, current_ms)
}
