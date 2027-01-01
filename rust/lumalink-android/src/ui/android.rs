use super::Op;
use jni::{
    JNIEnv,
    objects::{JObject, JValueGen},
};

// Send one ordered list per panel or control. Coordinates and colors use
// little-endian 32-bit words. Text carries its byte count, not a terminator.
fn encode(commands: &[Op<'_>]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(commands.len() * 28);
    for command in commands {
        let (kind, tint, coords, arg, label) = match *command {
            Op::Box(super::Rect(x, y, w, h), r, c) => (1u32, c, [x, y, w, h], r.to_bits(), None),
            Op::Line(line, t, c) => (2, c, line, t.to_bits(), None),
            Op::Paragraph(super::Rect(x, y, w, h), c) => (3, c, [x, y, w, h], 0, None),
            Op::Text(label, bounds, c, style) => (4, c, bounds, style as u32, Some(label)),
        };
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(&tint.to_le_bytes());
        for value in coords {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&arg.to_le_bytes());
        if let Some(label) = label {
            bytes.extend_from_slice(&(label.len() as u32).to_le_bytes());
            bytes.extend_from_slice(label.as_bytes());
        }
    }
    bytes
}

pub(super) fn paint(
    env: &mut JNIEnv<'_>,
    surface: &JObject<'_>,
    commands: &[Op<'_>],
) -> jni::errors::Result<()> {
    use JValueGen::{Float as F, Int as I, Object};
    // A single primitive already needs just one call. Avoid allocating
    // an intermediate buffer for ordinary labels and solid surfaces.
    let cmd = match commands {
        [] => return Ok(()),
        [cmd] => cmd,
        _ => {
            let bytes = encode(commands);
            let packet = env.auto_local(env.byte_array_from_slice(&bytes)?);
            return env
                .call_method(surface, "batch", "([B)V", &[Object(&packet)])?
                .v();
        }
    };
    match *cmd {
        Op::Box(super::Rect(x, y, w, h), r, c) => env.call_method(
            surface,
            "rect",
            "(FFFFFI)V",
            &[F(x), F(y), F(w), F(h), F(r), I(c as i32)],
        )?,
        Op::Line([x, y, u, v], t, c) => env.call_method(
            surface,
            "line",
            "(FFFFFI)V",
            &[F(x), F(y), F(u), F(v), F(t), I(c as i32)],
        )?,
        Op::Paragraph(super::Rect(x, y, w, h), c) => env.call_method(
            surface,
            "paragraph",
            "(FFFFI)V",
            &[F(x), F(y), F(w), F(h), I(c as i32)],
        )?,
        Op::Text(label, [x, y, w, size], c, style) => {
            let text = env.auto_local(env.new_string(label)?);
            env.call_method(
                surface,
                "text",
                "(Ljava/lang/String;FFFFII)V",
                &[
                    Object(&text),
                    F(x),
                    F(y),
                    F(w),
                    F(size),
                    I(c as i32),
                    I(style),
                ],
            )?
        }
    }
    .v()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Rect;

    #[test]
    fn packed_canvas_preserves_utf8_nuls_colors_and_unaligned_coordinates() {
        let bytes = encode(&[
            Op::Text("图\0A", [1., 2., 3., 4.], 0xff123456, 7),
            Op::Line([-0.5, 2., 3., 4.], 1.5, 0x12000001),
            Op::Box(Rect(2., 1., 5., 4.), 2., 0x3300ff00),
            Op::Paragraph(Rect(0., 0., 20., 10.), 0xffffffff),
        ]);
        let word = |index| u32::from_le_bytes(bytes[index..index + 4].try_into().unwrap());
        assert_eq!(
            (word(0), word(4), word(24), word(28)),
            (4, 0xff123456, 7, 5)
        );
        assert_eq!(&bytes[32..37], "图\0A".as_bytes());
        assert_eq!(word(37), 2);
        assert_eq!(f32::from_bits(word(45)), -0.5);
        assert_eq!(f32::from_bits(word(61)), 1.5);
        assert_eq!((word(65), word(93)), (1, 3));
        assert_eq!(bytes.len(), 121);
    }
}
