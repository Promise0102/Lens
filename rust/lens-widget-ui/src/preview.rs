//! Preview renderer for the island settings. A renderer is local to the UI
//! thread. It owns its background, shader resources and silhouette cache.
mod compact;
mod gpu;
mod icons;
mod player;
mod wic;
pub(crate) use wic::data_url;

use lens_core::{
    island::IslandMask,
    taskbar::{AcrylicPreview, AcrylicSettings},
};
use std::{
    ffi::{OsString, c_void},
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    ptr::null_mut,
    slice,
    time::SystemTime,
};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 300;
#[repr(C)]
struct Image {
    pixels: *const u32,
    count: usize,
    width: u32,
    height: u32,
}
impl Image {
    // All input buffers are borrowed for the duration of one C++ call.
    unsafe fn read(&self) -> Option<&[u32]> {
        if self.pixels.is_null()
            || !(1..=WIDTH).contains(&self.width)
            || !(1..=HEIGHT).contains(&self.height)
            || self.count != (self.width * self.height) as usize
        {
            return None;
        }
        Some(unsafe { slice::from_raw_parts(self.pixels, self.count) })
    }
}
#[repr(C)]
struct Frame {
    image: Image,
    material: u32,
    radius: f32,
    mix: f32,
    offset: f32,
    scale: f32,
    acrylic: AcrylicSettings,
}
#[repr(C)]
struct Bytes {
    ptr: *const u8,
    count: usize,
}
impl Bytes {
    unsafe fn read(&self, limit: usize) -> Option<&[u8]> {
        if self.ptr.is_null() || !(1..=limit).contains(&self.count) {
            return None;
        }
        Some(unsafe { slice::from_raw_parts(self.ptr, self.count) })
    }
}
#[repr(C)]
struct Path {
    ptr: *const u16,
    count: usize,
}
impl Path {
    unsafe fn read(&self) -> Option<&[u16]> {
        if self.count == 0 {
            return Some(&[]);
        }
        if self.ptr.is_null() || self.count > 32767 {
            return None;
        }
        let name = unsafe { slice::from_raw_parts(self.ptr, self.count) };
        (!name.contains(&0)).then_some(name)
    }
}

fn composite(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src) {
        let inv = 255 - (s >> 24);
        let mut pixel = 0xff000000;
        for shift in [0, 8, 16] {
            let channel = ((s >> shift) & 255) + (((*d >> shift) & 255) * inv + 127) / 255;
            pixel |= channel.min(255) << shift;
        }
        *d = pixel;
    }
}
fn overlay(dst: &mut [u32], src: &[u32], width: u32, left: u32, top: u32) {
    let left = left as usize;
    let rows = dst.chunks_exact_mut(WIDTH as usize).skip(top as usize);
    for (d, s) in rows.zip(src.chunks_exact(width as usize)) {
        composite(&mut d[left..left + s.len()], s);
    }
}
#[derive(Default)]
struct Renderer {
    shaders: [Vec<u8>; 3],
    device: Option<gpu::Device>,
    path: Vec<u16>,
    stamp: Option<SystemTime>,
    background: Vec<u32>,
    acrylic: Option<AcrylicPreview>,
    mask: IslandMask,
}
impl Renderer {
    fn refresh(&mut self, path: &[u16]) {
        let stamp = if path.is_empty() {
            None
        } else {
            std::fs::metadata(OsString::from_wide(path))
                .and_then(|m| m.modified())
                .ok()
        };
        if !self.background.is_empty() && self.stamp == stamp && self.path == path {
            return;
        }
        self.path = path.to_vec();
        self.stamp = stamp;
        self.background =
            wic::background(path).unwrap_or_else(|| vec![0xff242f2e; (WIDTH * HEIGHT) as usize]);
        self.acrylic = None;
        if let Some(gpu) = self.device.as_mut() {
            gpu.source = None;
        }
    }
    fn render(&mut self, fg: &Frame, src: &[u32], path: &[u16]) -> Option<Vec<u32>> {
        if ![fg.radius, fg.mix, fg.scale, fg.offset]
            .into_iter()
            .all(f32::is_finite)
            || fg.offset.round() < 0.
            || fg.offset.round() >= HEIGHT as f32
        {
            return None;
        }
        let (w, h) = (fg.image.width, fg.image.height);
        let (left, top) = ((WIDTH - w) / 2, fg.offset.round() as u32);
        self.refresh(path);
        let mut output = self.background.clone();
        match fg.material {
            0 => (),
            1 | 2 => {
                if self.device.is_none() {
                    self.device = gpu::Device::new(&self.shaders);
                }
                self.device.as_mut()?.compose(&mut output, fg, left, top)?;
            }
            3 => {
                if self.acrylic.is_none() {
                    self.acrylic = AcrylicPreview::preview_image(&self.background, WIDTH, HEIGHT);
                }
                let bounds = [left as i32, top as i32, (left + w) as i32, (top + h) as i32];
                let radius = if fg.mix > 0. { 0. } else { fg.radius };
                let mut pane = self
                    .acrylic
                    .as_ref()?
                    .preview_pane(bounds, radius, fg.acrylic)?;
                if fg.mix > 0.
                    && !self
                        .mask
                        .apply_preview(&mut pane, w, h, fg.radius, fg.mix, fg.scale)
                {
                    return None;
                }
                overlay(&mut output, &pane, w, left, top);
            }
            _ => return None,
        }
        overlay(&mut output, src, w, left, top);
        Some(output)
    }
}

type Pixels = extern "C" fn(*mut c_void, *const u32, u32, u32);
type Text = extern "C" fn(*mut c_void, *const u8, usize);
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_new(shaders: &[Bytes; 3]) -> *mut Renderer {
    let mut state = Renderer::default();
    for (slot, code) in state.shaders.iter_mut().zip(shaders) {
        let Some(bytes) = (unsafe { code.read(16 * 1024 * 1024) }) else {
            return null_mut();
        };
        *slot = bytes.to_vec();
    }
    Box::into_raw(Box::new(state))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_free(state: *mut Renderer) {
    if !state.is_null() {
        drop(unsafe { Box::from_raw(state) });
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_render(
    state: *mut Renderer,
    fg: &Frame,
    path: Path,
    out: *mut c_void,
    emit: Pixels,
) {
    let (Some(state), Some(src), Some(name)) = (
        unsafe { state.as_mut() },
        unsafe { fg.image.read() },
        unsafe { path.read() },
    ) else {
        return;
    };
    if let Some(scene) = state.render(fg, src, name) {
        emit(out, scene.as_ptr(), WIDTH, HEIGHT);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_artwork(url: Bytes, out: *mut c_void, emit: Pixels) {
    if let Some((side, pixels)) = unsafe { url.read(2_800_000) }.and_then(wic::artwork) {
        emit(out, pixels.as_ptr(), side, side);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_url(image: Image, jpeg: bool, out: *mut c_void, emit: Text) {
    let Some(src) = (unsafe { image.read() }) else {
        return;
    };
    if let Some(url) =
        wic::encode(src, image.width, image.height, jpeg).and_then(|bytes| data_url(&bytes, jpeg))
    {
        emit(out, url.as_ptr(), url.len());
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_preview_write(image: Image, path: Path) -> bool {
    let (Some(src), Some(name)) = (unsafe { image.read() }, unsafe { path.read() }) else {
        return false;
    };
    let Some(data) = wic::encode(src, image.width, image.height, false) else {
        return false;
    };
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(OsString::from_wide(name))
        .and_then(|mut file| file.write_all(&data))
        .is_ok()
}
fn cover() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let file = File::open(exe.parent()?.join("ui/assets/island-preview/cover.png")).ok()?;
    let mut bytes = vec![];
    file.take(100_000).read_to_end(&mut bytes).ok()?;
    if bytes.len() >= 100_000 {
        return None;
    }
    data_url(&bytes, false)
}
#[unsafe(no_mangle)]
extern "C" fn lens_preview_cover(out: *mut c_void, emit: Text) {
    if let Some(url) = cover() {
        emit(out, url.as_ptr(), url.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(src: &[u32]) -> Frame {
        Frame {
            image: Image {
                pixels: src.as_ptr(),
                count: src.len(),
                width: 2,
                height: 2,
            },
            material: 0,
            radius: 1.,
            mix: 0.,
            offset: 0.,
            scale: 1.,
            acrylic: AcrylicSettings::default(),
        }
    }
    #[test]
    fn centers_and_clips_premultiplied_foreground() {
        let mut state = Renderer::default();
        let src = [0xff908070, 0x80100100, 0x00000000, 0xffffffff];
        let mut fg = frame(&src);
        fg.offset = 298.75;
        let p = state.render(&fg, &src, &[]).unwrap();
        assert_eq!(p.len(), 960 * 300);
        let pos = 960 * 299 + 479;
        assert_eq!(
            &p[pos - 1..pos + 3],
            &[0xff242f2e, 0xff908070, 0xff221817, 0xff242f2e]
        );
        fg.offset = f32::NAN;
        assert!(state.render(&fg, &src, &[]).is_none());
        fg.offset = -3.;
        assert!(state.render(&fg, &src, &[]).is_none());
        fg.image.count -= 1;
        assert!(unsafe { fg.image.read() }.is_none());
    }
    #[test]
    fn acrylic_cache_retains_same_wallpaper_only() {
        let mut state = Renderer::default();
        let src = [0; 4];
        let mut fg = frame(&src);
        fg.material = 3;
        fg.mix = 0.7;
        let p = state.render(&fg, &src, &[]).unwrap();
        assert!(state.acrylic.is_some());
        assert_eq!(p, state.render(&fg, &src, &[]).unwrap());
        state.stamp = Some(SystemTime::UNIX_EPOCH);
        state.refresh(&[]);
        assert!(state.acrylic.is_none());
        fg.offset = 299.;
        assert!(state.render(&fg, &src, &[]).is_none());
    }
}
