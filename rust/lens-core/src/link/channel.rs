//! One pipe reader, one writer and one UI consumer. Do not retain or invoke
//! foreign callbacks while holding the queue lock. A drain may destroy its host.
use super::{Frame, Text, protocol};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const STARTUP: Duration = Duration::from_secs(45);
const QUEUE_CAPACITY: usize = 4;

#[derive(Default)]
struct State {
    commands: VecDeque<String>,
    latest: Option<Frame>,
    partial: Vec<u8>,
    first: bool,
    stopping: bool,
    failed: bool,
}

#[derive(Default)]
struct Channel {
    state: Mutex<State>,
    wake: Condvar,
}

#[repr(i32)]
#[derive(Debug, PartialEq)]
enum Read {
    End,
    Buffered,
    Notify,
}

impl Channel {
    fn enqueue(&self, line: &str) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.stopping
            || s.failed
            || s.commands.len() >= QUEUE_CAPACITY
            || line.len() > protocol::MAX_LINE
        {
            return false;
        }
        let mut message = line.to_owned();
        message.push('\n');
        s.commands.push_back(message);
        self.wake.notify_one();
        true
    }
    fn read(&self, chunk: &[u8]) -> Read {
        let mut s = self.state.lock().unwrap();
        if s.stopping || s.failed {
            return Read::End;
        }
        let mut result = Read::Buffered;
        for &byte in chunk {
            if byte != b'\n' {
                if s.partial.len() >= protocol::MAX_FRAME {
                    return Read::End;
                }
                s.partial.push(byte);
                continue;
            }
            let Some(value) = std::str::from_utf8(&s.partial)
                .ok()
                .and_then(protocol::frame)
            else {
                return Read::End;
            };
            s.partial.clear();
            if s.latest.replace(value).is_none() {
                result = Read::Notify;
            }
            s.first = true;
            self.wake.notify_one();
        }
        result
    }
    // A command may arrive before the first device frame. This must not
    // restart the startup timeout, nor make an idle connected channel expire.
    fn next(&self, start: Instant, timeout: Duration) -> Option<(String, bool)> {
        let mut s = self.state.lock().unwrap();
        loop {
            if s.failed {
                return None;
            }
            if s.stopping {
                return Some(("{\"action\":\"stop\"}\n".into(), true));
            }
            if let Some(line) = s.commands.pop_front() {
                return Some((line, false));
            }
            s = if s.first {
                self.wake.wait(s).unwrap()
            } else {
                let left = timeout.checked_sub(start.elapsed())?;
                if left.is_zero() {
                    return None;
                }
                self.wake.wait_timeout(s, left).unwrap().0
            };
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_new() -> *mut Channel {
    Box::into_raw(Box::<Channel>::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_channel_free(channel: *mut Channel) {
    // The owner joins both pipe workers before releasing this handle.
    drop(unsafe { Box::from_raw(channel) });
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_stop(channel: &Channel) -> bool {
    let mut s = channel.state.lock().unwrap();
    if s.stopping {
        return false;
    }
    s.stopping = true;
    s.commands.clear();
    channel.wake.notify_all();
    true
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_fail(channel: &Channel) -> bool {
    let mut s = channel.state.lock().unwrap();
    if s.stopping || s.failed {
        return false;
    }
    s.failed = true;
    channel.wake.notify_all();
    true
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_take(channel: &Channel, failed: &mut bool) -> *mut Frame {
    let mut s = channel.state.lock().unwrap();
    *failed = s.failed;
    s.latest
        .take()
        .map_or(std::ptr::null_mut(), |f| Box::into_raw(Box::new(f)))
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_send(channel: &Channel, line: Text) -> bool {
    line.read(protocol::MAX_LINE)
        .is_some_and(|line| channel.enqueue(line))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_channel_read(
    channel: &Channel,
    ptr: *const u8,
    size: usize,
) -> Read {
    if ptr.is_null() || !(1..=4096).contains(&size) {
        return Read::End;
    }
    // ReadFile bytes may end in the middle of a UTF-8 code point.
    channel.read(unsafe { std::slice::from_raw_parts(ptr, size) })
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_channel_write(
    channel: &Channel,
    ctx: *mut c_void,
    write: extern "C" fn(*mut c_void, Text) -> bool,
) -> bool {
    let start = Instant::now();
    while let Some((line, last)) = channel.next(start, STARTUP) {
        if !write(ctx, line.as_str().into()) {
            return false;
        }
        if last {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_is_bounded_and_stop_discards_unsent_lines() {
        let q = Channel::default();
        for line in ["a", "b", "c", "d"] {
            assert!(q.enqueue(line));
        }
        assert!(!q.enqueue("e"));
        assert_eq!(
            q.next(Instant::now(), Duration::ZERO),
            Some(("a\n".into(), false))
        );
        assert!(!q.enqueue(&"x".repeat(protocol::MAX_LINE + 1)));
        assert!(lens_link_channel_stop(&q));
        assert!(!lens_link_channel_stop(&q));
        assert!(!lens_link_channel_fail(&q));
        assert!(!q.enqueue("late"));
        assert_eq!(
            q.next(Instant::now(), Duration::ZERO),
            Some(("{\"action\":\"stop\"}\n".into(), true))
        );
    }

    #[test]
    fn startup_timeout_failure_and_reader_wakeup() {
        let q = Channel::default();
        assert!(q.next(Instant::now(), Duration::ZERO).is_none());
        assert_eq!(q.read(b"{\"type\":\"waiting\"}\r\n"), Read::Notify);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| q.next(Instant::now(), Duration::ZERO));
            assert!(lens_link_channel_fail(&q));
            assert!(writer.join().unwrap().is_none());
        });
        assert!(!lens_link_channel_fail(&q));
        assert!(!q.enqueue("late"));
        assert!(lens_link_channel_stop(&q));
        assert!(q.next(Instant::now(), Duration::ZERO).is_none());
    }

    #[test]
    fn split_utf8_and_coalesced_frames_preserve_only_the_latest() {
        let q = Channel::default();
        let raw = "{\"type\":\"devices\",\"phones\":[{\"id\":\"0123456789abcdef0123456789abcdef\",\"name\":\"模拟\",\"online\":true}]}\n";
        for b in raw.as_bytes().split_last().unwrap().1 {
            assert_eq!(q.read(&[*b]), Read::Buffered);
        }
        assert_eq!(q.read(b"\n"), Read::Notify);
        assert_eq!(
            q.read(b"{\"type\":\"devices\",\"phones\":[]}\n{\"type\":\"waiting\"}\n"),
            Read::Buffered
        );
        assert!(matches!(
            q.state.lock().unwrap().latest.take(),
            Some(Frame::Waiting)
        ));
        assert_eq!(q.read(&vec![b' '; protocol::MAX_FRAME]), Read::Buffered);
        assert_eq!(q.read(b" "), Read::End);
        assert_eq!(Channel::default().read(b"\xff\n"), Read::End);
    }
}
