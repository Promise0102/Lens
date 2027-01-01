//! The desktop and the offscreen preview share projection, blur and pane
//! rasterization. The host supplies local WIC images and retains WidgetBitmaps.
//! Screen coordinates are physical pixels. Pixel memory is premultiplied BGRA.
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

const LEVELS: usize = 6;
const DISPLAYS: usize = 8;
const ATLAS: u32 = 512;
const PREVIEW: u32 = 1024;
const PANE: u32 = 384;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
impl Rect {
    fn width(self) -> f64 {
        self.right as f64 - self.left as f64
    }
    fn height(self) -> f64 {
        self.bottom as f64 - self.top as f64
    }
    fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }
    fn contains(self, x: f64, y: f64) -> bool {
        x >= self.left as f64
            && x < self.right as f64
            && y >= self.top as f64
            && y < self.bottom as f64
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Settings {
    color: u32,
    opacity: u32,
    blur: u32,
    grain: u32,
}
impl Settings {
    fn bounded(self) -> Self {
        Self {
            color: self.color & 0xffffff,
            opacity: self.opacity.min(100),
            blur: self.blur.min(100),
            grain: self.grain.min(100),
        }
    }
}
#[repr(C)]
pub struct Image {
    pixels: *const u32,
    count: usize,
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
}
impl Image {
    fn data(&self) -> Option<&[u32]> {
        if self.width == 0
            || self.height == 0
            || self.width > PREVIEW
            || self.height > PREVIEW
            || self.pixels.is_null()
            || self.count != (self.width * self.height) as usize
        {
            return None;
        }
        // Both image entry points borrow the host vector for this call only.
        Some(unsafe { std::slice::from_raw_parts(self.pixels, self.count) })
    }
}

#[inline]
fn channel(p: u32, shift: u32) -> i32 {
    ((p >> shift) & 255) as i32
}
#[inline]
fn pack(r: i32, g: i32, b: i32, a: i32) -> u32 {
    (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

fn pixels(count: usize, color: u32) -> Option<Vec<u32>> {
    let mut values = Vec::new();
    values.try_reserve_exact(count).ok()?;
    values.resize(count, color);
    Some(values)
}

// Replicate edge samples. Divide after each pass, exactly as the desktop
// shader preview does, including when a one-pixel line is blurred.
fn blur(
    source: &[u32],
    output: &mut [u32],
    width: usize,
    height: usize,
    r: usize,
    horizontal: bool,
) {
    let (lines, length, stride) = if horizontal {
        (height, width, 1)
    } else {
        (width, height, width)
    };
    let divisor = (2 * r + 1) as i32;
    for line in 0..lines {
        let base = if horizontal { line * width } else { line };
        let pixel = |i: usize| source[base + stride * i];
        let mut sum = [0i32; 3];
        let add = |s: &mut [i32; 3], p: u32, direction: i32| {
            s[0] += channel(p, 0) * direction;
            s[1] += channel(p, 8) * direction;
            s[2] += channel(p, 16) * direction;
        };
        add(&mut sum, pixel(0), (r + 1) as i32);
        for i in 1..=r {
            add(&mut sum, pixel(i.min(length - 1)), 1);
        }
        for i in 0..length {
            output[base + stride * i] =
                pack(sum[2] / divisor, sum[1] / divisor, sum[0] / divisor, 255);
            add(&mut sum, pixel(i.saturating_sub(r)), -1);
            add(&mut sum, pixel((i + r + 1).min(length - 1)), 1);
        }
    }
}

pub struct Atlas {
    area: Rect,
    width: usize,
    height: usize,
    layers: [Vec<u32>; LEVELS],
}

fn reduce(width: f64, height: f64, limit: u32) -> (usize, usize, f64) {
    let factor = (limit as f64 / width.max(height)).min(1.);
    (
        ((width * factor).round() as usize).max(1),
        ((height * factor).round() as usize).max(1),
        factor,
    )
}
impl Atlas {
    fn build(area: Rect, width: usize, height: usize, base: Vec<u32>) -> Option<Self> {
        let mut temporary = pixels(base.len(), 0)?;
        let mut layers: [Vec<u32>; LEVELS] = Default::default();
        for (i, layer) in layers.iter_mut().enumerate().skip(1) {
            *layer = pixels(base.len(), 0)?;
            let radius = (width.min(height) * i / 90).max(1);
            blur(&base, &mut temporary, width, height, radius, true);
            blur(&temporary, layer, width, height, radius, false);
            blur(layer, &mut temporary, width, height, radius, true);
            blur(&temporary, layer, width, height, radius, false);
        }
        layers[0] = base;
        Some(Self {
            area,
            width,
            height,
            layers,
        })
    }
    fn preview(src: &Image) -> Option<Self> {
        Self::preview_image(src.data()?, src.width, src.height)
    }
    pub fn preview_image(original: &[u32], width: u32, height: u32) -> Option<Self> {
        if !(1..=PREVIEW).contains(&width)
            || !(1..=PREVIEW).contains(&height)
            || original.len() != (width * height) as usize
        {
            return None;
        }
        let mut base = pixels(original.len(), 0)?;
        base.copy_from_slice(original);
        Self::build(
            Rect {
                right: width as i32,
                bottom: height as i32,
                ..Rect::default()
            },
            width as usize,
            height as usize,
            base,
        )
    }
    fn wallpaper(src: &Image, monitor: Rect, screen: Rect, mode: u32, color: u32) -> Option<Self> {
        let source = src.data()?;
        if !monitor.valid() || src.source_width == 0 || src.source_height == 0 {
            return None;
        }
        // DESKTOP_WALLPAPER_POSITION, in Windows SDK order.
        const TILE: u32 = 1;
        const STRETCH: u32 = 2;
        const FIT: u32 = 3;
        const FILL: u32 = 4;
        const SPAN: u32 = 5;
        let projection = if mode == SPAN && screen.valid() {
            screen
        } else {
            monitor
        };
        let (mut cw, mut ch) = (projection.width(), projection.height());
        if mode != STRETCH {
            let sx = cw / src.source_width as f64;
            let sy = ch / src.source_height as f64;
            let scale = match mode {
                FIT => sx.min(sy),
                FILL | SPAN => sx.max(sy),
                _ => 1.,
            };
            cw = scale * src.source_width as f64;
            ch = scale * src.source_height as f64;
        }
        let tile = mode == TILE;
        let left = projection.left as f64
            + if tile {
                0.
            } else {
                (projection.width() - cw) / 2.
            };
        let top = projection.top as f64
            + if tile {
                0.
            } else {
                (projection.height() - ch) / 2.
            };
        let (w, h, _) = reduce(monitor.width(), monitor.height(), ATLAS);
        let mut image = pixels(
            w * h,
            pack(
                channel(color, 0),
                channel(color, 8),
                channel(color, 16),
                255,
            ),
        )?;
        let sample = |mut v: f64, n: u32| {
            if tile {
                v -= v.floor();
            }
            (0.0..1.)
                .contains(&v)
                .then(|| ((v * n as f64) as u32).min(n - 1) as usize)
        };
        let column = |x: usize| {
            let sx = monitor.left as f64 + (x as f64 + 0.5) * monitor.width() / w as f64;
            sample((sx - left) / cw, src.width)
        };
        let columns: Vec<_> = (0..w).map(column).collect();
        for (y, dest) in image.chunks_exact_mut(w).enumerate() {
            let sy = monitor.top as f64 + (y as f64 + 0.5) * monitor.height() / h as f64;
            let Some(row) = sample((sy - top) / ch, src.height) else {
                continue;
            };
            for (p, x) in dest.iter_mut().zip(&columns) {
                if let Some(x) = *x {
                    *p = source[row * src.width as usize + x];
                }
            }
        }
        Self::build(monitor, w, h, image)
    }
    fn index(&self, x: f64, y: f64) -> usize {
        let column = (((x - self.area.left as f64) * self.width as f64 / self.area.width())
            as usize)
            .min(self.width - 1);
        let row = (((y - self.area.top as f64) * self.height as f64 / self.area.height()) as usize)
            .min(self.height - 1);
        row * self.width + column
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_atlas(
    image: &Image,
    monitor: Rect,
    screen: Rect,
    mode: u32,
    color: u32,
) -> *mut Atlas {
    Atlas::wallpaper(image, monitor, screen, mode, color)
        .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_backdrop(image: &Image) -> *mut Atlas {
    Atlas::preview(image).map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_acrylic_release(atlas: *mut Atlas) {
    if !atlas.is_null() {
        drop(unsafe { Box::from_raw(atlas) });
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f32,
    inner: f32,
    dpi: u32,
    limit: u32,
    settings: Settings,
    generation: u64,
}

struct Display<'a> {
    area: Rect,
    atlas: Option<&'a Atlas>,
}
impl Key {
    fn draw(self, displays: &[Display], width: usize, scale: f64, dest: &mut [u32]) {
        let settings = self.settings;
        let tint = settings.color;
        let strength = settings.opacity as i32;
        let alpha_min = (strength * 255 / 100).max(1);
        let shift = settings.blur as f64 * (LEVELS - 1) as f64 / 100.;
        let low = shift as usize;
        let high = (low + 1).min(LEVELS - 1);
        let blend = ((shift - low as f64) * 100.).round() as i32;
        let half_w = self.width / 2.;
        let half_h = self.height / 2.;
        let radius = ((self.radius * self.dpi as f32) as f64 / 96.).clamp(0., half_w.min(half_h));
        let hole = ((self.inner * self.dpi as f32) as f64 / 96.).clamp(0., radius);
        let height = dest.len() / width;
        for (y, row) in dest.chunks_exact_mut(width).enumerate() {
            let ly = (y as f64 + 0.5) * self.height / height as f64;
            let dy = (ly - half_h).abs() - (half_h - radius);
            let sy = self.y + ly;
            let rim = (15. * (1. - ly / self.height)).round() as i32;
            for (x, pixel) in row.iter_mut().enumerate() {
                let lx = (x as f64 + 0.5) * self.width / width as f64;
                let dx = (lx - half_w).abs() - (half_w - radius);
                let mut distance = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
                if hole > 0. {
                    distance = distance.max(hole - (lx - half_w).hypot(ly - half_h));
                }
                let coverage = (0.5 - distance * scale).clamp(0., 1.);
                if coverage <= 0. {
                    *pixel = 0;
                    continue;
                }
                let sx = self.x + lx;
                let atlas = displays
                    .iter()
                    .find(|d| d.area.contains(sx, sy))
                    .and_then(|d| d.atlas);
                let (first, second, opacity) = if let Some(a) = atlas {
                    let idx = a.index(sx, sy);
                    let p = a.layers[low][idx];
                    (p, if blend != 0 { a.layers[high][idx] } else { p }, 255)
                } else {
                    (tint, tint, alpha_min)
                };
                // Stable local grain avoids movement when dragging a pane.
                let seed = (x as u32 + 23).wrapping_mul(0x45d9f3b)
                    ^ (y as u32 + 57).wrapping_mul(0x9e3779b9);
                let seed = (seed ^ (seed >> 16)).wrapping_mul(0x45d9f3b);
                let grain = ((seed >> 25) as i32 - 64) * settings.grain as i32 / 320;
                let highlight = if distance >= -1.5 && settings.opacity > 0 {
                    rim
                } else {
                    0
                };
                let alpha = (coverage * opacity as f64).round() as i32;
                let color = |bit| {
                    let background =
                        (channel(first, bit) * (100 - blend) + channel(second, bit) * blend) / 100;
                    let value =
                        (background * (100 - strength) + channel(tint, bit) * strength) / 100;
                    ((value + grain + highlight).clamp(0, 255) * alpha + 127) / 255
                };
                *pixel = pack(color(16), color(8), color(0), alpha);
            }
        }
    }
}

// WidgetBitmap and its shared_ptr stay on the C++ side. A Frame owns exactly
// one opaque lease; the canvas takes a shared reference on publication.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
    monitors: extern "C" fn(Rect, *mut Rect, usize) -> usize,
    repaint: extern "C" fn(usize),
    enter: extern "C" fn() -> bool,
    leave: extern "C" fn(),
    load: extern "C" fn(Rect, u32) -> *mut Atlas,
    allocate: extern "C" fn(u32, u32, *mut *mut u32) -> usize,
    retain: extern "C" fn(usize, usize),
    release: extern "C" fn(usize),
}
struct Frame {
    handle: usize,
    release: extern "C" fn(usize),
}
impl Drop for Frame {
    fn drop(&mut self) {
        (self.release)(self.handle);
    }
}

fn raster(host: &Host, key: Key, displays: &[Display]) -> Option<Frame> {
    let (w, h, factor) = reduce(key.width, key.height, key.limit);
    // WidgetCanvas::ImageFrame rejects larger buffers. Avoid allocating one
    // only to throw it away in the solid fallback.
    if w * h > 16_777_216 {
        return None;
    }
    let mut ptr = std::ptr::null_mut();
    let handle = (host.allocate)(w as u32, h as u32, &mut ptr);
    if handle == 0 {
        return None;
    }
    let frame = Frame {
        handle,
        release: host.release,
    };
    if ptr.is_null() {
        return None;
    }
    // allocate lends a newly initialized, exclusive vector until retain().
    key.draw(displays, w, factor, unsafe {
        std::slice::from_raw_parts_mut(ptr, w * h)
    });
    Some(frame)
}

#[repr(C)]
pub struct Request {
    origin: [i32; 2],
    dpi: u32,
    limit: u32,
    bounds: [f32; 4],
    radius: f32,
    inner: f32,
}
impl Request {
    fn layout(&self) -> Option<(Key, Rect)> {
        let [left, top, width, height] = self.bounds;
        if !self.bounds.iter().all(|x| x.is_finite())
            || !self.radius.is_finite()
            || !self.inner.is_finite()
            || width <= 0.
            || height <= 0.
        {
            return None;
        }
        let dpi = if self.dpi == 0 { 96 } else { self.dpi };
        let scale = dpi as f64 / 96.;
        let x = self.origin[0] as f64 + left as f64 * scale;
        let y = self.origin[1] as f64 + top as f64 * scale;
        let width = width as f64 * scale;
        let height = height as f64 * scale;
        let clip = Rect {
            left: x.floor() as i32,
            top: y.floor() as i32,
            right: (x + width).ceil() as i32,
            bottom: (y + height).ceil() as i32,
        };
        let limit = if self.limit == 0 {
            PANE
        } else {
            self.limit.min(8192)
        };
        Some((
            Key {
                x,
                y,
                width,
                height,
                radius: self.radius,
                inner: self.inner,
                dpi,
                limit,
                settings: Settings::default(),
                generation: 0,
            },
            clip,
        ))
    }
}

struct Source {
    ticket: u64,
    begun: bool,
    image: Option<Arc<Atlas>>,
}
#[derive(Default)]
struct Window {
    scope: u32,
    kind: u32,
    frame: Option<(Key, Arc<Frame>)>,
}
#[derive(Default)]
struct State {
    windows: BTreeMap<usize, Window>,
    sources: BTreeMap<Rect, Source>,
    settings: BTreeMap<u32, Settings>,
    generation: u64,
    ticket: u64,
    invalidated: u64,
    stop: bool,
}
impl State {
    fn resolve(&self, scope: u32, kind: u32, defaults: Settings) -> Settings {
        self.settings
            .get(&scope)
            .or_else(|| self.settings.get(&kind))
            .copied()
            .unwrap_or(defaults)
    }
    fn schedule(&mut self, area: Rect) {
        self.ticket = self.ticket.wrapping_add(1);
        self.sources.insert(
            area,
            Source {
                ticket: self.ticket,
                begun: false,
                image: None,
            },
        );
    }
    fn complete(&mut self, area: Rect, ticket: u64, image: Option<Arc<Atlas>>) -> bool {
        let Some(entry) = self.sources.get_mut(&area) else {
            return false;
        };
        // A desktop refresh or the final window closing invalidates every
        // outstanding ticket, even when the next monitor has the same bounds.
        if entry.ticket != ticket || image.is_none() {
            return false;
        }
        entry.image = image;
        self.generation = self.generation.wrapping_add(1);
        true
    }
}
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn work(&self, host: Host) {
        let apartment = (host.enter)();
        let mut state = self.lock();
        while !state.stop {
            let Some((&area, source)) = state.sources.iter_mut().find(|(_, s)| !s.begun) else {
                state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            source.begun = true;
            let ticket = source.ticket;
            drop(state);
            let image = if apartment {
                let ptr = (host.load)(area, ATLAS);
                // The loader hands back ownership from lens_acrylic_atlas.
                (!ptr.is_null()).then(|| Arc::from(unsafe { Box::from_raw(ptr) }))
            } else {
                None
            };
            state = self.lock();
            if !state.stop && state.complete(area, ticket, image) {
                for &window in state.windows.keys() {
                    (host.repaint)(window);
                }
            }
        }
        drop(state);
        if apartment {
            (host.leave)();
        }
    }
}
pub struct Runtime {
    host: Host,
    defaults: Settings,
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_one();
        if let Some(worker) = self
            .worker
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = worker.join();
        }
    }
}
impl Runtime {
    fn start(&self) -> bool {
        let mut worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if worker.is_none() {
            let host = self.host;
            let shared = self.shared.clone();
            *worker = std::thread::Builder::new()
                .spawn(move || shared.work(host))
                .ok();
        }
        worker.is_some()
    }
    fn paint(
        &self,
        window: usize,
        scope: u32,
        kind: u32,
        request: &Request,
        out: usize,
    ) -> Option<Settings> {
        let (mut key, clip) = request.layout()?;
        let mut areas = [Rect::default(); DISPLAYS];
        let count = (self.host.monitors)(clip, areas.as_mut_ptr(), areas.len()).min(areas.len());
        let mut images: [Option<Arc<Atlas>>; DISPLAYS] = Default::default();
        let mut state = self.shared.lock();
        key.settings = state.resolve(scope, kind, self.defaults);
        key.generation = state.generation;
        if key.settings.blur != 0 {
            for (i, area) in areas.iter().copied().take(count).enumerate() {
                if let Some(source) = state.sources.get(&area) {
                    images[i] = source.image.clone();
                } else if area.valid() && state.sources.len() < DISPLAYS && self.start() {
                    state.schedule(area);
                    self.shared.wake.notify_one();
                }
            }
        }
        // Without wallpaper samples, a drag need not invalidate local grain.
        if images.iter().all(Option::is_none) {
            key.x = 0.;
            key.y = 0.;
        }
        let entry = state.windows.entry(window).or_default();
        entry.scope = scope;
        entry.kind = kind;
        let hit = entry
            .frame
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, f)| f.clone());
        drop(state);
        let frame = hit.or_else(|| {
            let views: [Display; DISPLAYS] = std::array::from_fn(|i| Display {
                area: areas[i],
                atlas: images[i].as_deref(),
            });
            let result = Arc::new(raster(&self.host, key, &views[..count])?);
            if let Some(entry) = self.shared.lock().windows.get_mut(&window) {
                entry.frame = Some((key, result.clone()));
            }
            Some(result)
        });
        if let Some(f) = frame {
            (self.host.retain)(out, f.handle);
        }
        Some(key.settings)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_new(host: Host, defaults: Settings) -> *mut Runtime {
    Box::into_raw(Box::new(Runtime {
        host,
        defaults: defaults.bounded(),
        shared: Arc::default(),
        worker: Mutex::default(),
    }))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_acrylic_free(runtime: *mut Runtime) {
    if !runtime.is_null() {
        drop(unsafe { Box::from_raw(runtime) });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_set(r: &Runtime, scope: u32, value: Option<&Settings>) {
    if scope == 0 {
        return;
    }
    let mut state = r.shared.lock();
    let next = value.copied().map(Settings::bounded);
    if state.settings.get(&scope).copied() == next {
        return;
    }
    if let Some(next) = next {
        state.settings.insert(scope, next);
    } else {
        state.settings.remove(&scope);
    }
    for (&hwnd, entry) in &state.windows {
        if scope == entry.scope || scope == entry.kind {
            (r.host.repaint)(hwnd);
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_settings(r: &Runtime, scope: u32, kind: u32) -> Settings {
    r.shared.lock().resolve(scope, kind, r.defaults)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_forget(r: &Runtime, window: usize) {
    let mut state = r.shared.lock();
    state.windows.remove(&window);
    if state.windows.is_empty() {
        state.sources.clear();
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_invalidate(r: &Runtime, now: u64) {
    let mut state = r.shared.lock();
    if state.invalidated != 0 && now.wrapping_sub(state.invalidated) < 250 {
        return;
    }
    state.invalidated = now;
    state.generation = state.generation.wrapping_add(1);
    state.sources.clear();
    for &window in state.windows.keys() {
        (r.host.repaint)(window);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_paint(
    r: &Runtime,
    window: usize,
    scope: u32,
    kind: u32,
    request: &Request,
    out: usize,
    settings: &mut Settings,
) -> bool {
    if window == 0 || out == 0 {
        return false;
    }
    let Some(value) = r.paint(window, scope, kind, request, out) else {
        return false;
    };
    *settings = value;
    true
}
impl Atlas {
    fn preview_key(&self, bounds: Rect, radius: f32, settings: Settings) -> Option<Key> {
        if !bounds.valid()
            || bounds.left < 0
            || bounds.top < 0
            || bounds.right > self.area.right
            || bounds.bottom > self.area.bottom
            || !radius.is_finite()
        {
            return None;
        }
        Some(Key {
            x: bounds.left as f64,
            y: bounds.top as f64,
            width: bounds.width(),
            height: bounds.height(),
            radius,
            inner: 0.,
            dpi: 96,
            limit: PREVIEW,
            settings,
            generation: 0,
        })
    }
    pub fn preview_pane(
        &self,
        bounds: [i32; 4],
        radius: f32,
        settings: Settings,
    ) -> Option<Vec<u32>> {
        let [left, top, right, bottom] = bounds;
        let key = self.preview_key(
            Rect {
                left,
                top,
                right,
                bottom,
            },
            radius,
            settings.bounded(),
        )?;
        let (w, h, factor) = reduce(key.width, key.height, key.limit);
        let mut out = pixels(w * h, 0)?;
        key.draw(
            &[Display {
                area: self.area,
                atlas: Some(self),
            }],
            w,
            factor,
            &mut out,
        );
        Some(out)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_acrylic_preview(
    r: &Runtime,
    atlas: &Atlas,
    scope: u32,
    kind: u32,
    bounds: Rect,
    radius: f32,
    out: usize,
) {
    if out == 0 {
        return;
    }
    let Some(key) = atlas.preview_key(bounds, radius, lens_acrylic_settings(r, scope, kind)) else {
        return;
    };
    let views = [Display {
        area: atlas.area,
        atlas: Some(atlas),
    }];
    if let Some(frame) = raster(&r.host, key, &views) {
        (r.host.retain)(out, frame.handle);
    }
}
const _: () =
    assert!(size_of::<Settings>() == 16 && size_of::<Rect>() == 16 && size_of::<Request>() == 40);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Host>() == 64 && size_of::<Image>() == 32);
#[cfg(test)]
mod tests {
    use super::*;
    const A: Rect = Rect {
        left: -4,
        top: 0,
        right: 0,
        bottom: 4,
    };
    fn image(p: &[u32]) -> Image {
        Image {
            pixels: p.as_ptr(),
            count: p.len(),
            width: 2,
            height: 1,
            source_width: 2,
            source_height: 1,
        }
    }
    #[test]
    fn center_tile_and_stretch_keep_display_origin() {
        let data = [0xff000011, 0xff220000];
        let src = image(&data);
        let atlas = |mode| Atlas::wallpaper(&src, A, A, mode, 0x00123456).unwrap();
        assert_eq!(atlas(0).layers[0][0], 0xff563412);
        assert_eq!(
            atlas(1).layers[0][..4],
            [data[0], data[1], data[0], data[1]]
        );
        assert_eq!(
            atlas(2).layers[0][..4],
            [data[0], data[0], data[1], data[1]]
        );
        let mut bad = image(&data);
        bad.count = 1;
        assert!(Atlas::preview(&bad).is_none());
    }
    #[test]
    fn stale_worker_cannot_replace_a_new_session() {
        let mut state = State::default();
        state.schedule(A);
        let old = state.ticket;
        state.sources.clear();
        state.schedule(A);
        let atlas = Arc::new(Atlas::preview(&image(&[0xff00ff00, 0xff00ff00])).unwrap());
        assert!(!state.complete(A, old, Some(atlas.clone())));
        assert!(state.complete(A, state.ticket, Some(atlas)));
        assert_eq!(state.generation, 1);
    }
    #[test]
    fn local_grain_and_annular_transparency() {
        let mut key = Key {
            x: 0.,
            y: 0.,
            width: 64.,
            height: 64.,
            radius: 32.,
            inner: 0.,
            dpi: 96,
            limit: 64,
            settings: Settings {
                color: 0x406080,
                opacity: 50,
                blur: 0,
                grain: 0,
            },
            generation: 0,
        };
        let mut frame = vec![0; 64 * 64];
        key.draw(&[], 64, 1., &mut frame);
        assert_eq!(frame[32 * 64 + 32], 0x7f203040);
        assert_eq!(frame[0], 0);
        key.inner = 16.;
        key.settings.grain = 100;
        key.draw(&[], 64, 1., &mut frame);
        assert_eq!(frame[32 * 64 + 32], 0);
        let first = frame.clone();
        key.x = 380.;
        key.y = -32.;
        key.draw(&[], 64, 1., &mut frame);
        assert_eq!(first, frame);
    }
}
