//! Hann window and radix-2 transform, with thread-local scratch space.
//! No device or media access. A borrowed capture buffer is consumed immediately.
use std::{cell::RefCell, f32::consts::TAU, sync::OnceLock};
const N: usize = 8192;
type Complex = [f32; 2];
struct Plan {
    window: Vec<f32>,
    reversed: Vec<usize>,
    roots: Vec<Complex>,
}
fn product([a, b]: Complex, [c, d]: Complex) -> Complex {
    [a * c - b * d, a * d + b * c]
}
impl Plan {
    fn new() -> Self {
        let window = (0..N)
            .map(|i| 0.5 - 0.5 * (TAU * i as f32 / (N - 1) as f32).cos())
            .collect();
        let reversed = (0..N)
            .map(|i| i.reverse_bits() >> (usize::BITS - N.ilog2()))
            .collect();
        let mut roots = vec![[1., 0.]; N];
        for power in 0..N.ilog2() {
            let size = 1 << power;
            let (s, c) = (-TAU / (size * 2) as f32).sin_cos();
            for k in size + 1..2 * size {
                roots[k] = product(roots[k - 1], [c, s]);
            }
        }
        Self {
            window,
            reversed,
            roots,
        }
    }
    fn magnitudes(&self, input: impl Fn(usize) -> f32, out: &mut [f32; N / 2]) {
        thread_local! {static SCRATCH:RefCell<Vec<Complex>>=RefCell::new(vec![[0.,0.];N]);}
        SCRATCH.with_borrow_mut(|data| {
            for i in 0..N {
                let v = input(i);
                data[self.reversed[i]] = [
                    if v.is_finite() {
                        v * self.window[i]
                    } else {
                        0.
                    },
                    0.,
                ];
            }
            for power in 0..N.ilog2() {
                let half = 1 << power;
                for pair in data.chunks_exact_mut(half * 2) {
                    let (a, b) = pair.split_at_mut(half);
                    for ((l, r), &root) in a.iter_mut().zip(b).zip(&self.roots[half..]) {
                        let [x, y] = *l;
                        let [u, v] = product(*r, root);
                        *l = [x + u, y + v];
                        *r = [x - u, y - v];
                    }
                }
            }
            for (v, &[x, y]) in out.iter_mut().zip(data.iter()) {
                *v = (x * x + y * y).sqrt() * (4. / N as f32);
            }
        })
    }
}
fn plan() -> &'static Plan {
    static FFT: OnceLock<Plan> = OnceLock::new();
    FFT.get_or_init(Plan::new)
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Samples {
    data: *const f32,
    n: usize,
}
impl Samples {
    pub(super) fn slice(&self) -> &[f32] {
        if self.n == 0 {
            return &[];
        }
        // SAFETY: borrowed vector remains live through the call.
        unsafe { std::slice::from_raw_parts(self.data, self.n) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_fft(samples: Samples, out: &mut [f32; N / 2]) {
    let data = samples.slice();
    plan().magnitudes(|i| data.get(i).copied().unwrap_or_default(), out)
}

struct Capture {
    frame: Vec<[f32; 2]>,
    head: usize,
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_buffer() -> *mut Capture {
    Box::into_raw(Box::new(Capture {
        frame: vec![[0., 0.]; N],
        head: 0,
    }))
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_release(buffer: *mut Capture) {
    // SAFETY: worker releases the owned buffer once, after the last packet.
    unsafe { drop(Box::from_raw(buffer)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_clear(buffer: &mut Capture) {
    buffer.frame.fill([0., 0.]);
    buffer.head = 0;
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_packet(
    buffer: &mut Capture,
    data: *const u8,
    frames: u32,
    channels: u32,
    float: bool,
) {
    let stride = if float { 4 } else { 2 };
    let channels = channels as usize;
    if channels == 0 {
        return;
    }
    for i in 0..frames as usize {
        let sample = |channel: usize| {
            if data.is_null() {
                return 0.;
            }
            // SAFETY: WASAPI supplies frames*channels complete interleaved samples,
            // or a null pointer for silence. Packet memory may be unaligned.
            unsafe {
                let ptr = data.add((i * channels + channel) * stride);
                if float {
                    ptr.cast::<f32>().read_unaligned()
                } else {
                    ptr.cast::<i16>().read_unaligned() as f32 / 32768.
                }
            }
        };
        buffer.frame[buffer.head] = [sample(0), sample(usize::from(channels > 1))];
        buffer.head = (buffer.head + 1) % N;
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_frame(
    buffer: &Capture,
    left: &mut [f32; N / 2],
    right: &mut [f32; N / 2],
) {
    for (channel, out) in [left, right].into_iter().enumerate() {
        plan().magnitudes(|i| buffer.frame[(buffer.head + i) % N][channel], out)
    }
}

// Logarithmic bands from 50 Hz to 10 kHz. Every band gets at least one
// distinct bin until Nyquist. Two entries cover both halves of odd layouts.
#[derive(Default)]
struct Bands {
    key: (usize, u32, usize),
    items: Vec<(usize, usize, f32)>,
}
impl Bands {
    fn fill(&mut self, count: usize, rate: u32, bins: usize) {
        self.key = (count, rate, bins);
        self.items.clear();
        if count == 0 || rate == 0 || bins == 0 {
            return;
        }
        let high = 10000f32.min(rate as f32 * 0.5);
        let hz = rate as f32 / N as f32;
        let mut start = (50. / hz) as usize;
        for index in 1..=count {
            let edge = 50. * (high / 50.).powf(index as f32 / count as f32);
            let next = ((edge / hz) as usize).max(start + 1).min(bins);
            let first = start.min(bins - 1);
            let khz = first as f32 * hz / 1000.;
            self.items.push((
                first,
                next.max(first + 1),
                if khz >= 1. { khz } else { khz.powf(0.6) },
            ));
            start = next;
        }
    }
}
fn with_bands<T>(
    n: usize,
    rate: u32,
    bins: usize,
    f: impl FnOnce(&[(usize, usize, f32)]) -> T,
) -> T {
    thread_local! {static CACHE:RefCell<[Bands;2]>=RefCell::default();}
    CACHE.with_borrow_mut(|pair| {
        if pair[0].key != (n, rate, bins) {
            pair.swap(0, 1);
            if pair[0].key != (n, rate, bins) {
                pair[0].fill(n, rate, bins)
            }
        }
        f(&pair[0].items)
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_bins(
    index: usize,
    count: usize,
    rate: u32,
    bins: usize,
    out: &mut [usize; 2],
) {
    *out = if index >= count || count > 65536 {
        [0, 0]
    } else {
        with_bands(count, rate, bins, |items| {
            items.get(index).map_or([0, 0], |&(a, b, _)| [a, b - 1])
        })
    }
}
fn levels(input: &[f32], rate: u32, out: &mut [f32]) {
    if input.is_empty() || rate == 0 {
        out.fill(0.);
        return;
    }
    with_bands(out.len(), rate, input.len(), |items| {
        for (v, &(a, b, weight)) in out.iter_mut().zip(items) {
            *v = input[a..b].iter().sum::<f32>() / (b - a) as f32 * weight;
        }
    })
}
fn stereo(left: &[f32], right: &[f32], rate: u32, out: &mut [f32]) {
    let (l, r) = out.split_at_mut(out.len() / 2);
    levels(left, rate, l);
    l.reverse();
    levels(right, rate, r);
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_bands(
    left: Samples,
    right: Option<&Samples>,
    rate: u32,
    out: *mut f32,
    count: usize,
) {
    if count == 0 {
        return;
    }
    // SAFETY: C++ allocates count elements distinct from input buffers.
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    if let Some(right) = right {
        stereo(left.slice(), right.slice(), rate, out)
    } else {
        levels(left.slice(), rate, out)
    }
}

#[derive(Clone, Copy, Default)]
struct Bar {
    peak: f32,
    fall: f32,
    memory: f32,
    previous: f32,
}
#[derive(Default)]
struct Motion {
    bars: Vec<Bar>,
    sensitivity: f32,
    settling: bool,
    levels: Vec<f32>,
}
impl Motion {
    fn step(&mut self, shown: &mut [f32], seconds: f32) {
        if self.bars.len() != shown.len() {
            self.bars.clear();
            self.bars.resize(shown.len(), Bar::default());
            self.sensitivity = 1.;
            self.settling = true;
        }
        if seconds <= 0. || !seconds.is_finite() {
            return;
        }
        let frames = (seconds * 60.).clamp(0.25, 4.);
        const NOISE: f32 = 0.77;
        let keep = NOISE.powf(frames);
        let mut overshoot = false;
        let mut silent = true;
        for ((state, &band), output) in self.bars.iter_mut().zip(&self.levels).zip(shown) {
            let band = if band.is_finite() { band } else { 0. };
            silent &= band <= 0.;
            let mut value = band * self.sensitivity;
            if value < state.previous {
                value = (state.peak * (1. - state.fall * state.fall * 2.)).max(0.);
                state.fall += 0.028 * frames;
            } else {
                state.peak = value;
                state.fall = 0.;
            }
            state.previous = value;
            state.memory = state.memory * keep + value * (1. - keep) / (1. - NOISE);
            overshoot |= state.memory > 1.;
            *output = (state.memory * 1.1).clamp(0., 1.);
        }
        if overshoot {
            self.sensitivity *= 0.98f32.powf(frames);
            self.settling = false;
        } else if !silent {
            self.sensitivity *= 1.001f32.powf(frames);
            if self.settling {
                self.sensitivity *= 1.1f32.powf(frames)
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_motion() -> *mut Motion {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_free(state: *mut Motion) {
    // SAFETY: noncopyable owner releases state returned by lens_spectrum_motion.
    unsafe { drop(Box::from_raw(state)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_step(
    state: &mut Motion,
    left: Samples,
    right: Option<&Samples>,
    rate: u32,
    out: *mut f32,
    count: usize,
    seconds: f32,
) {
    state.levels.resize(count, 0.);
    if let Some(right) = right {
        if left.n == 0 {
            state.levels.fill(0.)
        } else {
            stereo(left.slice(), right.slice(), rate, &mut state.levels)
        }
    } else if left.n == count {
        state.levels.copy_from_slice(left.slice())
    } else {
        return;
    }
    // SAFETY: host supplies the resized output vector; input already copied above.
    let shown = if count == 0 {
        &mut [][..]
    } else {
        unsafe { std::slice::from_raw_parts_mut(out, count) }
    };
    state.step(shown, seconds)
}

// One display owns its clock, smoothing history and visible level buffer.
// A hide or resize starts the next frame from rest without borrowing the host.
#[derive(Default)]
struct Display {
    motion: Motion,
    shown: Vec<f32>,
    previous: Option<i64>,
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_display_new() -> *mut Display {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_display_drop(display: *mut Display) {
    // SAFETY: the host's unique_ptr holds only lens_spectrum_display_new values.
    unsafe { drop(Box::from_raw(display)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_display_clear(display: &mut Display) {
    display.previous = None;
    display.shown.fill(0.);
    display.motion.bars.clear();
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_display_frame(
    display: &mut Display,
    left: Samples,
    right: Samples,
    rate: u32,
    micros: i64,
) {
    let dt = display
        .previous
        .replace(micros)
        .map_or(0., |last| micros.saturating_sub(last) as f32 / 1_000_000.);
    let n = display.shown.len();
    lens_spectrum_step(
        &mut display.motion,
        left,
        Some(&right),
        rate,
        display.shown.as_mut_ptr(),
        n,
        dt,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_display_paint(
    display: &mut Display,
    p: &super::Preferences,
    c: &super::Canvas,
    w: f32,
    h: f32,
) {
    let bar = &p.bars[p.style as usize];
    let n = super::lens_spectrum_count(w, bar.width, bar.gap);
    if display.shown.len() != n {
        display.shown.resize(n, 0.);
        lens_spectrum_display_clear(display);
    }
    super::paint_levels(c, w, h, &display.shown, p.style, bar);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_styles_restart_from_rest() {
        use super::super::{Panel, Preferences, Style, Window, lens_spectrum_hit};
        let mut display = Display::default();
        let mut p = Preferences {
            window: Window::default(),
            style: 0,
            bars: std::array::from_fn(Style::default_for),
        };
        let panel = Panel::probe();
        let bins = [0.1; N / 2];
        let frame = || Samples {
            data: bins.as_ptr(),
            n: bins.len(),
        };
        for style in 0..=2 {
            p.style = style;
            let mut hit = [0.; 4];
            p.window.locked = false;
            lens_spectrum_hit(&p, 880., 300., &mut hit);
            assert_eq!(hit, [0., 0., 880., 300.]);
            p.window.locked = true;
            lens_spectrum_hit(&p, 880., 300., &mut hit);
            assert!(hit[3] > 0. && hit[3] <= 22.);
            lens_spectrum_display_paint(&mut display, &p, &panel, 880., 300.);
            lens_spectrum_display_frame(&mut display, frame(), frame(), 48000, 100);
            assert!(display.shown.iter().all(|&h| h == 0.));
            lens_spectrum_display_frame(&mut display, frame(), frame(), 48000, 16767);
            assert!(display.shown.iter().any(|&h| h > 0.));
            lens_spectrum_display_paint(&mut display, &p, &panel, 880., 300.);
            lens_spectrum_display_clear(&mut display);
            assert!(display.shown.iter().all(|&h| h == 0.));
        }
    }
    #[test]
    fn synthetic_frames_only() {
        let mut frame = Capture {
            frame: vec![[0., 0.]; N],
            head: N - 7,
        };
        let signal: Vec<f32> = (0..N)
            .flat_map(|i| [(TAU * 128. * i as f32 / N as f32).sin(), 0.])
            .collect();
        lens_spectrum_packet(&mut frame, signal.as_ptr().cast(), N as u32, 2, true);
        let (mut left, mut right) = ([0.; N / 2], [0.; N / 2]);
        lens_spectrum_frame(&frame, &mut left, &mut right);
        assert!((left[128] - 1.).abs() < 0.001);
        assert_eq!(right, [0.; N / 2]);
        let mut bands = [0.; 17];
        stereo(&left, &right, 48000, &mut bands);
        assert_eq!(&bands[8..], &[0.; 9]);
        assert!(bands[..8].iter().any(|&v| v > 0.));
        let mut motion = Motion {
            levels: bands.to_vec(),
            ..Motion::default()
        };
        let mut shown = [0.; 17];
        for _ in 0..200 {
            motion.step(&mut shown, 1. / 60.)
        }
        assert!(shown.iter().any(|&v| v > 0.5));
        motion.levels.fill(0.);
        for _ in 0..140 {
            motion.step(&mut shown, 1. / 60.)
        }
        assert!(shown.iter().all(|&v| v < 0.00001));
        lens_spectrum_clear(&mut frame);
        lens_spectrum_packet(&mut frame, [-16384i16].as_ptr().cast(), 1, 1, false);
        assert_eq!(frame.frame[0], [-0.5, -0.5]);
    }
}
