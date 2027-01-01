//! WindSend subscribeClipboard v1. Serde owns the wire schema. The small JNI
//! field vectors never contain an image or any other binary payload.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JObjectArray, JString},
    sys::{jbyteArray, jobjectArray},
};
use serde::{Deserialize, Serialize};
use std::ptr;
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Capabilities {
    payload_kinds: Vec<String>,
    html_mode: String,
    max_body_bytes: i32,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Replay {
    payload_kinds: Vec<String>,
    max_body_bytes: i32,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Start {
        session_id: String,
    },
    Resume {
        session_id: String,
        resume_token: String,
        resume_ack_up_to: i64,
        replay_requirements: Replay,
    },
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Accepted {
    Start {
        resume_token: String,
    },
    Resume {
        resume_token: String,
        resume_ack_up_to: i64,
    },
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Head {
    Subscribe {
        version: i32,
        request: Request,
        capabilities: Capabilities,
    },
    SubscribeAck {
        version: i32,
        session_id: String,
        accepted: Accepted,
        capabilities: Capabilities,
    },
    Event {
        event_id: i64,
        payload_kind: String,
        body_len: i32,
    },
    Ack {
        ack_up_to: i64,
    },
    Heartbeat {},
    HeartbeatAck {},
    Close {
        close_code: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        close_reason: Option<String>,
    },
}

fn kind(name: &str) -> bool {
    matches!(name, "textBundle" | "imagePng")
}

// Bit 0 denotes text, bit 1 PNG. Never split untrusted strings on delimiters.
fn mask(kinds: &[String]) -> Option<String> {
    let mut bits = 0;
    for k in kinds {
        bits |= match k.as_str() {
            "textBundle" => 1,
            "imagePng" => 2,
            _ => return None,
        };
    }
    Some(bits.to_string())
}
fn kinds(bits: &str) -> Option<Vec<String>> {
    Some(match bits {
        "0" => vec![],
        "1" => vec!["textBundle".into()],
        "2" => vec!["imagePng".into()],
        "3" => vec!["imagePng".into(), "textBundle".into()],
        _ => return None,
    })
}

impl Capabilities {
    fn fields(&self, version: i32, tag: &str, id: &str) -> Option<Vec<String>> {
        if version <= 0
            || self.max_body_bytes <= 0
            || !matches!(self.html_mode.as_str(), "full" | "plainTextFallback")
        {
            return None;
        }
        Some(vec![
            tag.into(),
            version.to_string(),
            id.into(),
            mask(&self.payload_kinds)?,
            self.html_mode.clone(),
            self.max_body_bytes.to_string(),
        ])
    }
}

impl Head {
    fn fields(self) -> Option<Vec<String>> {
        use Head::*;
        Some(match self {
            Subscribe {
                version,
                request,
                capabilities,
            } => match request {
                Request::Start { session_id } => {
                    capabilities.fields(version, "subscribe", &session_id)?
                }
                Request::Resume {
                    session_id,
                    resume_token,
                    resume_ack_up_to,
                    replay_requirements,
                } => {
                    if resume_ack_up_to < 0 || replay_requirements.max_body_bytes < 0 {
                        return None;
                    }
                    let mut fields = capabilities.fields(version, "subscribe", &session_id)?;
                    fields.extend([
                        resume_token,
                        resume_ack_up_to.to_string(),
                        mask(&replay_requirements.payload_kinds)?,
                        replay_requirements.max_body_bytes.to_string(),
                    ]);
                    fields
                }
            },
            SubscribeAck {
                version,
                session_id,
                accepted,
                capabilities,
            } => {
                let mut fields = capabilities.fields(version, "subscribeAck", &session_id)?;
                match accepted {
                    Accepted::Start { resume_token } => fields.push(resume_token),
                    Accepted::Resume {
                        resume_token,
                        resume_ack_up_to,
                    } => {
                        if resume_ack_up_to < 0 {
                            return None;
                        }
                        fields.extend([resume_token, resume_ack_up_to.to_string()]);
                    }
                }
                fields
            }
            Event {
                event_id,
                payload_kind,
                body_len,
            } if event_id > 0 && body_len >= 0 && kind(&payload_kind) => vec![
                "event".into(),
                event_id.to_string(),
                payload_kind,
                body_len.to_string(),
            ],
            Ack { ack_up_to } if ack_up_to >= 0 => vec!["ack".into(), ack_up_to.to_string()],
            Heartbeat {} => vec!["heartbeat".into()],
            HeartbeatAck {} => vec!["heartbeatAck".into()],
            Close {
                close_code,
                close_reason,
            } => {
                // SyncCloseCode.fromWire checks the existing JVM enum before dispatch.
                let mut fields = vec!["close".into(), close_code];
                fields.extend(close_reason);
                fields
            }
            _ => return None,
        })
    }

    fn from_fields(f: &[String]) -> Option<Self> {
        use Head::*;
        let field = |i: usize| f.get(i).cloned();
        match (f.first()?.as_str(), f.len()) {
            ("subscribe", 6 | 10) | ("subscribeAck", 7 | 8) => {
                let version = f[1].parse().ok()?;
                let session_id = field(2)?;
                let capabilities = Capabilities {
                    payload_kinds: kinds(&f[3])?,
                    html_mode: field(4)?,
                    max_body_bytes: f[5].parse().ok()?,
                };
                if f[0] == "subscribe" {
                    let request = if f.len() == 6 {
                        Request::Start { session_id }
                    } else {
                        Request::Resume {
                            session_id,
                            resume_token: field(6)?,
                            resume_ack_up_to: f[7].parse().ok()?,
                            replay_requirements: Replay {
                                payload_kinds: kinds(&f[8])?,
                                max_body_bytes: f[9].parse().ok()?,
                            },
                        }
                    };
                    Some(Subscribe {
                        version,
                        request,
                        capabilities,
                    })
                } else {
                    let resume_token = field(6)?;
                    let accepted = if f.len() == 7 {
                        Accepted::Start { resume_token }
                    } else {
                        Accepted::Resume {
                            resume_token,
                            resume_ack_up_to: f[7].parse().ok()?,
                        }
                    };
                    Some(SubscribeAck {
                        version,
                        session_id,
                        accepted,
                        capabilities,
                    })
                }
            }
            ("event", 4) => Some(Event {
                event_id: f[1].parse().ok()?,
                payload_kind: field(2)?,
                body_len: f[3].parse().ok()?,
            }),
            ("ack", 2) => Some(Ack {
                ack_up_to: f[1].parse().ok()?,
            }),
            ("heartbeat", 1) => Some(Heartbeat {}),
            ("heartbeatAck", 1) => Some(HeartbeatAck {}),
            ("close", 2 | 3) => Some(Close {
                close_code: field(1)?,
                close_reason: field(2),
            }),
            _ => None,
        }
    }
}

pub(super) fn strings(env: &mut JNIEnv<'_>, fields: &[String]) -> Option<jobjectArray> {
    let out = env
        .new_object_array(fields.len() as i32, "java/lang/String", JObject::null())
        .ok()?;
    for (i, field) in fields.iter().enumerate() {
        let text = env.auto_local(env.new_string(field).ok()?);
        env.set_object_array_element(&out, i as i32, &text).ok()?;
    }
    Some(out.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_decodeHeader(
    mut env: JNIEnv,
    _: JObject,
    data: JByteArray,
) -> jobjectArray {
    (|| {
        let bytes = Zeroizing::new(env.convert_byte_array(data).ok()?);
        let fields = Zeroizing::new(serde_json::from_slice::<Head>(&bytes).ok()?.fields()?);
        strings(&mut env, &fields)
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_encodeHeader(
    mut env: JNIEnv,
    _: JObject,
    fields: JObjectArray,
) -> jbyteArray {
    (|| {
        let len = env.get_array_length(&fields).ok()?;
        if !(1..=10).contains(&len) {
            return None;
        }
        let mut input = Zeroizing::new(Vec::with_capacity(len as usize));
        for i in 0..len {
            let s = JString::from(env.get_object_array_element(&fields, i).ok()?);
            input.push(String::from(env.get_string(&s).ok()?));
        }
        let data = Zeroizing::new(serde_json::to_vec(&Head::from_fields(&input)?).ok()?);
        Some(env.byte_array_from_slice(&data).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

// As in the upstream client, text accepts unknown optional fields. Keep raw
// UTF-8 for large or non-BMP text and avoid JNI modified UTF-8 transcodes.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bundle {
    plain_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    html: Option<String>,
}
impl Drop for Bundle {
    fn drop(&mut self) {
        self.plain_text.zeroize();
        self.html.zeroize();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_encodeText(
    env: JNIEnv,
    _: JObject,
    plain: JByteArray,
    html: JByteArray,
) -> jbyteArray {
    (|| {
        let decode = |data| String::from_utf8(env.convert_byte_array(data).ok()?).ok();
        let value = Bundle {
            plain_text: decode(plain)?,
            html: if html.is_null() {
                None
            } else {
                Some(decode(html)?)
            },
        };
        let data = Zeroizing::new(serde_json::to_vec(&value).ok()?);
        Some(env.byte_array_from_slice(&data).ok()?.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_protocol_RustProtocol_decodeText(
    mut env: JNIEnv,
    _: JObject,
    data: JByteArray,
) -> jobjectArray {
    (|| {
        let bytes = Zeroizing::new(env.convert_byte_array(data).ok()?);
        let bundle = serde_json::from_slice::<Bundle>(&bytes).ok()?;
        let out = env
            .new_object_array(
                if bundle.html.is_some() { 2 } else { 1 },
                "[B",
                JObject::null(),
            )
            .ok()?;
        let values = std::iter::once(&bundle.plain_text).chain(bundle.html.iter());
        for (i, field) in values.enumerate() {
            let text = env.auto_local(env.byte_array_from_slice(field.as_bytes()).ok()?);
            env.set_object_array_element(&out, i as i32, &text).ok()?;
        }
        Some(out.into_raw())
    })()
    .unwrap_or(ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_headers_and_numeric_bounds() {
        for bad in [
            r#"{"kind":"heartbeat","x":1}"#,
            r#"{"kind":"ack","ackUpTo":-1}"#,
            r#"{"kind":"ack","ackUpTo":1,"ackUpTo":2}"#,
            r#"{"kind":"event","eventId":0,"payloadKind":"imagePng","bodyLen":1}"#,
            r#"{"kind":"event","eventId":1,"payloadKind":"other","bodyLen":1}"#,
            r#"{"kind":"event","eventId":1,"payloadKind":"imagePng","bodyLen":2147483648}"#,
        ] {
            assert!(
                serde_json::from_str::<Head>(bad)
                    .ok()
                    .and_then(Head::fields)
                    .is_none(),
                "{bad}"
            );
        }
    }
    #[test]
    fn resume_preserves_wire_order_and_special_characters() {
        let raw = r#"{"kind":"subscribe","version":1,"request":{"kind":"resume","sessionId":"📂\u0000","resumeToken":"a|b","resumeAckUpTo":3,"replayRequirements":{"payloadKinds":["textBundle"],"maxBodyBytes":4096}},"capabilities":{"payloadKinds":["imagePng","textBundle"],"htmlMode":"full","maxBodyBytes":8192}}"#;
        let fields = serde_json::from_str::<Head>(raw).unwrap().fields().unwrap();
        assert_eq!(
            serde_json::to_string(&Head::from_fields(&fields).unwrap()).unwrap(),
            raw
        );
    }
}
