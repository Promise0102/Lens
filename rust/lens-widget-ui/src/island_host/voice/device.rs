//! One waveOut stream per shared countdown. WinMM retains both pointers
//! between prepare and unprepare. Neither allocation may move during that time.
use super::pcm::{self, Wave};
use std::{
    cell::UnsafeCell,
    mem::ManuallyDrop,
    ptr::{null, null_mut},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    Media::{Audio::*, MMSYSERR_NOERROR, MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES},
    System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject},
};

const SIZE: u32 = size_of::<WAVEHDR>() as u32;

#[repr(C, align(8))]
struct Header(UnsafeCell<WAVEHDR>);
struct Driver {
    handle: HWAVEOUT,
    event: HANDLE,
    header: Box<Header>,
    prepared: bool,
    data: Vec<u8>,
    wave: Wave,
}
// Only ownership is transferable, and only on a failed shutdown. WinMM
// receives an event handle, never a pointer to the UI, Rust or C++ callbacks.
unsafe impl Send for Driver {}

trait Shutdown {
    fn release(&mut self) -> bool;
}
impl Shutdown for Driver {
    fn release(&mut self) -> bool {
        unsafe {
            if !self.handle.is_null() {
                if self.prepared {
                    waveOutReset(self.handle);
                    if waveOutUnprepareHeader(self.handle, self.header.0.get(), SIZE)
                        != MMSYSERR_NOERROR
                    {
                        return false;
                    }
                    self.prepared = false;
                }
                if waveOutClose(self.handle) != MMSYSERR_NOERROR {
                    return false;
                }
                self.handle = null_mut();
            }
            if !self.event.is_null() {
                CloseHandle(self.event);
                self.event = null_mut();
            }
        }
        true
    }
}

fn release<T: Shutdown + Send + 'static>(driver: T) -> Option<thread::JoinHandle<()>> {
    let mut driver = ManuallyDrop::new(driver);
    if driver.release() {
        drop(ManuallyDrop::into_inner(driver));
        return None;
    }
    // Never block the UI if the driver still owns the header. If creating a
    // worker fails or the device never gives it back, retaining the buffer
    // for process teardown is safer than freeing memory still held by WinMM.
    thread::Builder::new()
        .name("lens-wave-close".into())
        .spawn(move || {
            for _ in 0..120 {
                thread::sleep(Duration::from_millis(100));
                if driver.release() {
                    drop(ManuallyDrop::into_inner(driver));
                    return;
                }
            }
        })
        .ok()
}

pub struct Output(Option<Driver>);
impl Drop for Output {
    fn drop(&mut self) {
        if let Some(driver) = self.0.take() {
            let _ = release(driver);
        }
    }
}

fn position(wave: Wave, sample: MMTIME) -> Option<usize> {
    let bytes = unsafe {
        match sample.wType {
            TIME_SAMPLES => u64::from(sample.u.sample) * u64::from(wave.align),
            TIME_BYTES => u64::from(sample.u.cb),
            TIME_MS => u64::from(sample.u.ms) * u64::from(wave.bytes_per_second) / 1000,
            _ => return None,
        }
    };
    Some(bytes.min(wave.len as u64) as usize)
}
impl Output {
    pub fn play() -> Option<Self> {
        let (wave, mut data) = pcm::load()?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: wave.channels,
            nSamplesPerSec: wave.rate,
            nAvgBytesPerSec: wave.bytes_per_second,
            nBlockAlign: wave.align,
            wBitsPerSample: wave.bits,
            cbSize: 0,
        };
        let header = Box::new(Header(UnsafeCell::new(WAVEHDR {
            lpData: data[wave.offset..].as_mut_ptr(),
            dwBufferLength: wave.len as u32,
            ..Default::default()
        })));
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return None;
        }
        let mut output = Self(Some(Driver {
            handle: null_mut(),
            event,
            header,
            prepared: false,
            data,
            wave,
        }));
        let device = output.0.as_mut()?;
        unsafe {
            let mut handle = null_mut();
            if waveOutOpen(
                &mut handle,
                WAVE_MAPPER,
                &format,
                event as usize,
                0,
                CALLBACK_EVENT,
            ) != MMSYSERR_NOERROR
            {
                return None;
            }
            device.handle = handle;
            let header = device.header.0.get();
            if waveOutPrepareHeader(handle, header, SIZE) != MMSYSERR_NOERROR {
                return None;
            }
            device.prepared = true;
            if ResetEvent(event) == 0 || waveOutWrite(handle, header, SIZE) != MMSYSERR_NOERROR {
                return None;
            }
        }
        Some(output)
    }
    pub fn playing(&self) -> bool {
        let Some(driver) = &self.0 else { return false };
        unsafe {
            // Open and close can signal the same manual-reset event. The
            // aligned flags distinguish completion from these notifications.
            if WaitForSingleObject(driver.event, 0) != WAIT_OBJECT_0 {
                return true;
            }
            let state = &raw const (*driver.header.0.get()).dwFlags;
            state.read_volatile() & WHDR_DONE == 0
        }
    }
    fn offset(&self) -> Option<usize> {
        let driver = self.0.as_ref()?;
        if !self.playing() {
            return Some(driver.wave.len);
        }
        let mut time = MMTIME {
            wType: TIME_SAMPLES,
            ..Default::default()
        };
        if unsafe { waveOutGetPosition(driver.handle, &mut time, size_of::<MMTIME>() as u32) }
            != MMSYSERR_NOERROR
        {
            return None;
        }
        position(driver.wave, time)
    }
    pub fn milliseconds(&self) -> Option<u32> {
        Some((self.offset()? as u64 * 1000 / self.0.as_ref()?.wave.bytes_per_second as u64) as u32)
    }
    pub fn level(&self) -> f32 {
        match (&self.0, self.offset()) {
            (Some(d), Some(at)) => d.wave.level(&d.data, at),
            _ => 0.,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    };
    #[test]
    fn reported_units_clamp_and_preserve_unknown_positions() {
        let wave = Wave {
            align: 4,
            bytes_per_second: 32000,
            len: 64000,
            ..Default::default()
        };
        for (unit, n, want) in [
            (TIME_BYTES, 0, Some(0)),
            (TIME_BYTES, 17, Some(17)),
            (TIME_SAMPLES, 10, Some(40)),
            (TIME_MS, 1500, Some(48000)),
            (TIME_MS, u32::MAX, Some(64000)),
            (TIME_SAMPLES, u32::MAX, Some(64000)),
            (0, 10, None),
        ] {
            let mut time = MMTIME {
                wType: unit,
                ..Default::default()
            };
            time.u.cb = n;
            assert_eq!(position(wave, time), want);
        }
        assert_eq!(
            std::mem::offset_of!(WAVEHDR, dwFlags) % align_of::<u32>(),
            0
        );
        assert!(align_of::<Header>() >= align_of::<u32>());
    }
    #[test]
    fn busy_device_keeps_storage_until_unprepared_once() {
        struct Busy(Arc<AtomicUsize>, usize);
        impl Shutdown for Busy {
            fn release(&mut self) -> bool {
                self.0.fetch_add(1, SeqCst) == self.1
            }
        }
        impl Drop for Busy {
            fn drop(&mut self) {
                assert_eq!(self.0.fetch_add(1, SeqCst), self.1 + 1);
            }
        }
        for busy in [0, 1] {
            let counter = Arc::new(AtomicUsize::new(0));
            let worker = release(Busy(counter.clone(), busy));
            assert_eq!(worker.is_some(), busy != 0);
            if let Some(worker) = worker {
                worker.join().unwrap();
            }
            assert_eq!(counter.load(SeqCst), busy + 2);
        }
    }
}
