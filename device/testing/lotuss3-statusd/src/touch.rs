//! Finger events from the first multi-touch evdev device, in panel pixels. From playerd, without the turning.
use std::io::Read;
use std::os::fd::AsRawFd;
use std::time::Duration;
use std::{fs, io, thread};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
}

const EV_SYN: u16 = 0;
const EV_ABS: u16 = 3;
const MT_SLOT: u16 = 0x2f;
const MT_X: u16 = 0x35;
const MT_Y: u16 = 0x36;
const MT_ID: u16 = 0x39;

/// The first finger (slot 0) of the type B multi-touch protocol.
#[derive(Default)]
pub struct Finger {
    slot: i32,
    x: i32,
    y: i32,
    now: bool,
    was: bool,
}

impl Finger {
    /// max: the largest raw x and y; size: the panel in pixels.
    pub fn event(&mut self, ty: u16, code: u16, v: i32, max: (i32, i32), size: (usize, usize)) -> Option<Touch> {
        if ty == EV_ABS && code == MT_SLOT {
            self.slot = v;
        } else if ty == EV_ABS && self.slot == 0 {
            match code {
                MT_X => self.x = v,
                MT_Y => self.y = v,
                MT_ID => self.now = v >= 0,
                _ => {}
            }
        } else if ty == EV_SYN && code == 0 {
            let x = self.x as f32 * size.0 as f32 / (max.0 + 1) as f32;
            let y = self.y as f32 * size.1 as f32 / (max.1 + 1) as f32;
            let was = std::mem::replace(&mut self.was, self.now);
            return match (was, self.now) {
                (false, true) => Some(Touch::Down(x, y)),
                (true, true) => Some(Touch::Move(x, y)),
                (true, false) => Some(Touch::Up(x, y)),
                _ => None,
            };
        }
        None
    }
}

fn abs_max(f: &fs::File, code: u16) -> Option<i32> {
    let mut info = [0i32; 6]; // struct input_absinfo
    let r = unsafe { crate::ioctl(f.as_raw_fd(), 0x8018_4540 + code as u64, info.as_mut_ptr()) }; // EVIOCGABS(code)
    (r >= 0 && info[2] > 0).then_some(info[2])
}

fn find() -> Option<(fs::File, (i32, i32))> {
    fs::read_dir("/dev/input").ok()?.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .find_map(|e| {
            let f = fs::File::open(e.path()).ok()?;
            let max = (abs_max(&f, MT_X)?, abs_max(&f, MT_Y)?);
            eprintln!("touch: {} {}x{}", e.path().display(), max.0 + 1, max.1 + 1);
            Some((f, max))
        })
}

/// Watch for a touch screen in the background; it may appear later. `send` returns false to stop.
pub fn spawn(size: (usize, usize), send: impl Fn(Touch) -> bool + Send + 'static) {
    thread::spawn(move || loop {
        if let Some((mut f, max)) = find() {
            let mut finger = Finger::default();
            let mut b = [0u8; 24]; // struct input_event on 64 bit
            let e: io::Error = loop {
                if let Err(e) = f.read_exact(&mut b) {
                    break e;
                }
                let (ty, code) = (u16::from_ne_bytes([b[16], b[17]]), u16::from_ne_bytes([b[18], b[19]]));
                let v = i32::from_ne_bytes([b[20], b[21], b[22], b[23]]);
                if finger.event(ty, code, v, max, size).is_some_and(|t| !send(t)) {
                    return;
                }
            };
            eprintln!("touch: {e}");
        }
        thread::sleep(Duration::from_secs(3));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_finger() {
        let mut f = Finger::default();
        let mut e = |ty, code, v| f.event(ty, code, v, (1439, 2559), (720, 1280));
        assert_eq!((e(3, MT_ID, 5), e(3, MT_X, 200), e(3, MT_Y, 400)), (None, None, None));
        assert_eq!(e(0, 0, 0), Some(Touch::Down(100.0, 200.0)));
        e(3, MT_SLOT, 1); // a second finger is ignored
        e(3, MT_X, 700);
        assert_eq!(e(0, 0, 0), Some(Touch::Move(100.0, 200.0)));
        e(3, MT_SLOT, 0);
        e(3, MT_ID, -1);
        assert_eq!(e(0, 0, 0), Some(Touch::Up(100.0, 200.0)));
    }
}
