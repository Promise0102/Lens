//! The countdown resource is ordinary little-endian PCM. Its RIFF metadata is
//! untrusted input. Keep the original frame offsets for the output device.
use std::{fs::File, io::Read};

const MAX_BYTES: usize = 4 * 1024 * 1024;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wave {
    pub channels: u16,
    pub bits: u16,
    pub align: u16,
    pub rate: u32,
    pub bytes_per_second: u32,
    pub offset: usize,
    pub len: usize,
}

pub fn load() -> Option<(Wave, Vec<u8>)> {
    let exe = std::env::current_exe().ok()?;
    let path = exe
        .parent()?
        .join("ui/assets/notifications/off-work-countdown.wav");
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    Some((Wave::decode(&data)?, data))
}

fn word(data: &[u8]) -> u16 {
    u16::from_le_bytes([data[0], data[1]])
}
fn dword(data: &[u8]) -> u32 {
    u32::from_le_bytes([data[0], data[1], data[2], data[3]])
}
impl Wave {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if !(44..=MAX_BYTES).contains(&data.len())
            || &data[..4] != b"RIFF"
            || &data[8..12] != b"WAVE"
            || dword(&data[4..]) as usize != data.len() - 8
        {
            return None;
        }
        let mut wave = Self::default();
        let mut at = 12;
        while at < data.len() {
            let header = data.get(at..at + 8)?;
            at += 8;
            let len = dword(&header[4..]) as usize;
            if len > data.len() - at || len + (len & 1) > data.len() - at {
                return None;
            }
            let body = &data[at..at + len];
            match &header[..4] {
                b"fmt " => {
                    if wave.align != 0
                        || !matches!(len, 16 | 18)
                        || word(body) != 1
                        || (len == 18 && word(&body[16..]) != 0)
                    {
                        return None;
                    }
                    wave.channels = word(&body[2..]);
                    wave.rate = dword(&body[4..]);
                    wave.bytes_per_second = dword(&body[8..]);
                    wave.align = word(&body[12..]);
                    wave.bits = word(&body[14..]);
                    if !matches!(wave.channels, 1 | 2)
                        || !(8000..=192000).contains(&wave.rate)
                        || !matches!(wave.bits, 8 | 16 | 24 | 32)
                        || wave.align != wave.channels * (wave.bits / 8)
                        || wave.bytes_per_second != wave.rate * u32::from(wave.align)
                    {
                        return None;
                    }
                }
                b"data" => {
                    if wave.align == 0
                        || wave.len != 0
                        || len == 0
                        || len % usize::from(wave.align) != 0
                    {
                        return None;
                    }
                    wave.offset = at;
                    wave.len = len;
                }
                _ => {} // e.g. LIST or JUNK, possibly padded to even length
            }
            at += len + (len & 1);
        }
        (wave.len != 0).then_some(wave)
    }

    // Root mean square over 30 ms from a reported device position. Treat
    // each channel as a separate sample, including anti-phase stereo.
    pub fn level(self, data: &[u8], position: usize) -> f32 {
        if position >= self.len {
            return 0.;
        }
        let start = position - position % self.align as usize;
        let end = self
            .len
            .min(start + self.rate as usize * 30 / 1000 * self.align as usize);
        let step = (self.bits / 8) as usize;
        let samples = data[self.offset + start..self.offset + end].chunks_exact(step);
        let count = samples.len();
        let energy = samples
            .map(|s| {
                let value = match step {
                    1 => (s[0] as f64 - 128.) / 128.,
                    2 => word(s) as i16 as f64 / 32768.,
                    3 => i32::from_le_bytes([0, s[0], s[1], s[2]]) as f64 / 2147483648.,
                    _ => dword(s) as i32 as f64 / 2147483648.,
                };
                value * value
            })
            .sum::<f64>();
        (energy / count as f64).sqrt().clamp(0., 1.) as f32
    }
}

// The native packaging test checks the delivered WAV and malformed fixtures
// against this exact decoder without constructing a device or a UI session.
unsafe fn bytes<'a>(ptr: *const u8, size: usize) -> Option<&'a [u8]> {
    if ptr.is_null() || !(44..=MAX_BYTES).contains(&size) {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(ptr, size) })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_pcm_decode(ptr: *const u8, size: usize, out: &mut Wave) -> bool {
    let Some(wave) = unsafe { bytes(ptr, size) }.and_then(Wave::decode) else {
        return false;
    };
    *out = wave;
    true
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_pcm_level(ptr: *const u8, size: usize, position: usize) -> f32 {
    let Some(data) = (unsafe { bytes(ptr, size) }) else {
        return 0.;
    };
    Wave::decode(data).map_or(0., |w| w.level(data, position))
}
