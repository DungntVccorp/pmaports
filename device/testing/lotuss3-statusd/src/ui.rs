//! The pages behind the gear button: settings, the wifi list and the password keyboard. Portrait, 720 wide.
use crate::touch::Touch;
use crate::wifi::{good_secret, Fail, Job, Net, Sec, View};
use crate::{Rgb, Screen, BG, BLUE, GREEN, GREY, RED, TRACK, WHITE};
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};

const FONT: &str = "/usr/share/fonts/inter/InterVariable.ttf";
const W: f32 = 720.0;
const H: f32 = 1280.0;
const PANEL: Rgb = (30, 30, 38);
const PRESSED: Rgb = (75, 75, 92);
const LIST_Y: f32 = 230.0;
const ROW: f32 = 104.0;
const KEYS_Y: f32 = 760.0;
const KEY_H: f32 = 120.0;
const TAP: f32 = 24.0; // a finger that moves further than this scrolls

#[derive(Clone, Copy, PartialEq, Debug)]
enum Layer {
    Letters,
    Digits,
    Symbols,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shift {
    Off,
    Once,
    Lock,
}

#[derive(Clone, PartialEq, Debug)]
enum Page {
    Status,
    Settings,
    Wifi,
    Password { ssid: Vec<u8>, text: String },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Gear,
    Back,
    WifiRow,
    Rescan,
    Net(usize),
    Key(char),
    Shift,
    Delete,
    Layer(Layer),
    Eye,
    Connect,
    Nothing,
}

type Rect = (f32, f32, f32, f32);
const GEAR: Rect = (570.0, 0.0, 150.0, 140.0);
const BACK: Rect = (0.0, 0.0, 150.0, 140.0);
const WIFI_ROW: Rect = (24.0, 160.0, 672.0, 110.0);
const RESCAN: Rect = (510.0, 20.0, 190.0, 100.0);
const FIELD: Rect = (24.0, 230.0, 672.0, 110.0);
const EYE: Rect = (546.0, 230.0, 150.0, 110.0);
const CONNECT: Rect = (24.0, 380.0, 672.0, 110.0);

fn inside(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

pub struct Ui {
    font: Option<FontVec>,
    page: Page,
    pub view: View,
    note: Option<(String, bool)>, // the message on the wifi pages; true: an error
    layer: Layer,
    shift: Shift,
    show: bool,
    scroll: f32,
    held: Target,
    from: Option<(f32, f32, f32)>, // where the finger went down, and the scroll position then
}

fn name(ssid: &[u8]) -> String {
    String::from_utf8_lossy(ssid).chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

impl Ui {
    pub fn new() -> Ui {
        let font = std::fs::read(FONT).ok().and_then(|b| FontVec::try_from_vec(b).ok());
        if font.is_none() {
            eprintln!("statusd: no {FONT}, so no settings");
        }
        Ui { font, page: Page::Status, view: View::default(), note: None, layer: Layer::Letters, shift: Shift::Off,
            show: false, scroll: 0.0, held: Target::Nothing, from: None }
    }

    pub fn on_status(&self) -> bool {
        self.page == Page::Status
    }

    /// Back to the status page; forgets a typed password.
    pub fn reset(&mut self) {
        self.open(Page::Status);
        self.note = None;
        self.held = Target::Nothing;
        self.from = None;
    }

    fn open(&mut self, p: Page) {
        self.page = p;
        self.layer = Layer::Letters;
        self.shift = Shift::Off;
        self.show = false;
    }

    pub fn set_view(&mut self, v: View) {
        self.view = v;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    /// A connection attempt ended.
    pub fn done(&mut self, ssid: Vec<u8>, r: Result<(), Fail>) {
        let Err(e) = r else {
            self.note = Some((format!("Đã kết nối {}", name(&ssid)), false));
            return;
        };
        let back = self.view.current.as_ref().map(|c| format!(", đã quay lại {}", name(c))).unwrap_or_default();
        self.note = Some((format!("{}{back}", e.text()), true));
        if e == Fail::WrongKey && self.page == Page::Wifi {
            self.open(Page::Password { ssid, text: String::new() });
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.view.nets.len() as f32 * ROW - (H - LIST_Y)).max(0.0)
    }

    fn target(&self, x: f32, y: f32) -> Target {
        let t = |r, t| inside(r, x, y).then_some(t);
        match &self.page {
            Page::Status => t(GEAR, Target::Gear),
            Page::Settings => t(BACK, Target::Back).or(t(WIFI_ROW, Target::WifiRow)),
            Page::Wifi => t(BACK, Target::Back).or(t(RESCAN, Target::Rescan)).or_else(|| {
                let i = ((y - LIST_Y + self.scroll) / ROW) as usize;
                (y >= LIST_Y && i < self.view.nets.len()).then_some(Target::Net(i))
            }),
            Page::Password { .. } => t(BACK, Target::Back).or(t(EYE, Target::Eye)).or(t(CONNECT, Target::Connect))
                .or_else(|| keys(self.layer, self.shift).into_iter().find(|k| inside(k.2, x, y)).map(|k| k.0)),
        }.unwrap_or(Target::Nothing)
    }

    pub fn touch(&mut self, t: Touch) -> Option<Job> {
        self.font.as_ref()?;
        match t {
            Touch::Down(x, y) => {
                self.held = self.target(x, y);
                self.from = Some((x, y, self.scroll));
            }
            Touch::Move(x, y) => {
                let (fx, fy, s) = self.from?;
                if (x - fx).hypot(y - fy) > TAP && matches!(self.held, Target::Net(_) | Target::Nothing) {
                    self.held = Target::Nothing;
                }
                if self.page == Page::Wifi && self.held == Target::Nothing {
                    self.scroll = (s + fy - y).clamp(0.0, self.max_scroll());
                }
            }
            Touch::Up(x, y) => {
                let held = std::mem::replace(&mut self.held, Target::Nothing);
                self.from.take()?;
                if held != Target::Nothing && held == self.target(x, y) {
                    return self.press(held);
                }
            }
        }
        None
    }

    fn press(&mut self, t: Target) -> Option<Job> {
        match t {
            Target::Gear => self.open(Page::Settings),
            Target::Back => {
                let p = match self.page {
                    Page::Password { .. } => Page::Wifi,
                    Page::Wifi => Page::Settings,
                    _ => Page::Status,
                };
                self.note = None;
                self.open(p);
            }
            Target::WifiRow => {
                self.open(Page::Wifi);
                self.scroll = 0.0;
                return Some(Job::Scan);
            }
            Target::Rescan if !self.view.scanning && self.view.connecting.is_none() => {
                self.note = None;
                return Some(Job::Scan);
            }
            Target::Net(i) if self.view.connecting.is_none() => return self.choose(self.view.nets.get(i)?.clone()),
            Target::Eye => self.show = !self.show,
            Target::Layer(l) => self.layer = l,
            Target::Shift => self.shift = match self.shift { Shift::Off => Shift::Once, Shift::Once => Shift::Lock, Shift::Lock => Shift::Off },
            Target::Key(c) => {
                if let Page::Password { text, .. } = &mut self.page {
                    if text.len() < 64 {
                        text.push(c);
                    }
                }
                if self.shift == Shift::Once {
                    self.shift = Shift::Off;
                }
            }
            Target::Delete => {
                if let Page::Password { text, .. } = &mut self.page {
                    text.pop();
                }
            }
            Target::Connect => {
                let Page::Password { ssid, text } = &self.page else { return None };
                if !good_secret(text) || self.view.connecting.is_some() {
                    return None;
                }
                let job = Job::Connect { ssid: ssid.clone(), sec: Sec::Psk, secret: Some(text.clone()) };
                self.note = None;
                self.open(Page::Wifi);
                return Some(job);
            }
            _ => {}
        }
        None
    }

    fn choose(&mut self, n: Net) -> Option<Job> {
        self.note = None;
        if self.view.current.as_ref() == Some(&n.ssid) {
            self.note = Some((format!("Đang dùng {}", name(&n.ssid)), false));
        } else if n.sec == Sec::Unsupported {
            self.note = Some(("Kiểu bảo mật này chưa được hỗ trợ".into(), true));
        } else if n.sec == Sec::Open || self.view.saved.contains(&n.ssid) {
            return Some(Job::Connect { ssid: n.ssid, sec: n.sec, secret: None });
        } else {
            self.open(Page::Password { ssid: n.ssid, text: String::new() });
        }
        None
    }

    /// The gear on the status page.
    pub fn draw_gear(&self, sc: &mut Screen) {
        if self.font.is_some() {
            gear(sc, 645.0, 68.0, 32.0, if self.held == Target::Gear { WHITE } else { GREY });
        }
    }

    pub fn draw(&self, sc: &mut Screen) {
        let Some(f) = &self.font else { return };
        sc.clear();
        let bg = |t: Target| if self.held == t { PRESSED } else { PANEL };
        if let Page::Wifi = self.page {
            self.draw_list(sc, f);
        }
        let title = match &self.page {
            Page::Status => return,
            Page::Settings => "Cài đặt".into(),
            Page::Wifi => "Wi-Fi".into(),
            Page::Password { ssid, .. } => name(ssid),
        };
        text(sc, f, 34.0, 92.0, 72.0, "‹", if self.held == Target::Back { WHITE } else { BLUE });
        let room = if self.page == Page::Wifi { 380.0 } else { 580.0 };
        text(sc, f, 100.0, 88.0, 48.0, &fit(f, 48.0, &title, room), WHITE);
        if matches!(self.page, Page::Wifi | Page::Password { .. }) {
            let (t, c) = if let Some(s) = &self.view.connecting {
                (format!("Đang kết nối {}…", name(s)), BLUE)
            } else if let Some((t, bad)) = &self.note {
                (t.clone(), if *bad { RED } else { GREEN })
            } else if !self.view.ready {
                ("Wi-Fi chưa sẵn sàng".into(), RED)
            } else if self.view.scanning {
                ("Đang dò mạng…".into(), GREY)
            } else if self.view.nets.is_empty() {
                ("Không thấy mạng nào".into(), GREY)
            } else {
                (String::new(), GREY)
            };
            text(sc, f, 34.0, 188.0, 30.0, &fit(f, 30.0, &t, 652.0), c);
        }
        match &self.page {
            Page::Settings => {
                round(sc, WIFI_ROW, 20.0, bg(Target::WifiRow));
                text(sc, f, 54.0, 229.0, 40.0, "Wi-Fi", WHITE);
                let v = self.view.current.as_ref().map_or("Chưa kết nối".into(), |c| name(c));
                let v = fit(f, 34.0, &v, 380.0);
                text(sc, f, 630.0 - width(f, 34.0, &v), 227.0, 34.0, &v, GREY);
                text(sc, f, 648.0, 230.0, 48.0, "›", GREY);
            }
            Page::Wifi => {
                round(sc, (530.0, 36.0, 166.0, 72.0), 20.0, bg(Target::Rescan));
                let on = !self.view.scanning && self.view.connecting.is_none();
                centered(sc, f, 613.0, 83.0, 32.0, "Dò lại", if on { WHITE } else { GREY });
            }
            Page::Password { text: pw, .. } => {
                round(sc, FIELD, 20.0, PANEL);
                if pw.is_empty() {
                    text(sc, f, 50.0, 298.0, 36.0, "Mật khẩu", GREY);
                } else {
                    let mut s = if self.show { pw.clone() } else { "•".repeat(pw.len()) };
                    while width(f, 38.0, &s) > 480.0 {
                        s.remove(0); // the end stays visible while typing
                    }
                    text(sc, f, 50.0, 298.0, 38.0, &s, WHITE);
                }
                centered(sc, f, 621.0, 297.0, 32.0, if self.show { "Ẩn" } else { "Hiện" }, BLUE);
                let ok = good_secret(pw);
                round(sc, CONNECT, 20.0, if !ok { TRACK } else if self.held == Target::Connect { PRESSED } else { (40, 100, 210) });
                centered(sc, f, 360.0, 449.0, 40.0, "Kết nối", if ok { WHITE } else { GREY });
                if !ok {
                    centered(sc, f, 360.0, 540.0, 28.0, "Mật khẩu cần ít nhất 8 ký tự", GREY);
                }
                for (t, label, r) in keys(self.layer, self.shift) {
                    let lit = t == Target::Shift && self.shift != Shift::Off;
                    let r = (r.0 + 4.0, r.1 + 5.0, r.2 - 8.0, r.3 - 10.0);
                    round(sc, r, 12.0, if lit { (40, 100, 210) } else { bg(t) });
                    let px = if label.chars().count() > 1 { 30.0 } else { 42.0 };
                    centered(sc, f, r.0 + r.2 / 2.0, r.1 + r.3 / 2.0 + px * 0.34, px, &label, WHITE);
                    if t == Target::Shift && self.shift == Shift::Lock {
                        round(sc, (r.0 + r.2 / 2.0 - 16.0, r.1 + r.3 - 18.0, 32.0, 5.0), 2.0, WHITE);
                    }
                }
            }
            Page::Status => {}
        }
    }

    fn draw_list(&self, sc: &mut Screen, f: &FontVec) {
        for (i, n) in self.view.nets.iter().enumerate() {
            let y = LIST_Y + i as f32 * ROW - self.scroll;
            if y + ROW < LIST_Y || y > H {
                continue;
            }
            let used = self.view.current.as_ref() == Some(&n.ssid);
            round(sc, (24.0, y + 4.0, 672.0, ROW - 8.0), 18.0, if self.held == Target::Net(i) { PRESSED } else { PANEL });
            if used {
                line(sc, (46.0, y + 54.0), (56.0, y + 64.0), 5.0, GREEN);
                line(sc, (56.0, y + 64.0), (76.0, y + 40.0), 5.0, GREEN);
            }
            let saved = !used && self.view.saved.contains(&n.ssid);
            let c = if used { GREEN } else if n.sec == Sec::Unsupported { GREY } else { WHITE };
            text(sc, f, 94.0, y + 64.0, 36.0, &fit(f, 36.0, &name(&n.ssid), if saved { 350.0 } else { 450.0 }), c);
            if saved {
                text(sc, f, 470.0, y + 62.0, 26.0, "Đã lưu", GREY);
            }
            if n.sec != Sec::Open {
                lock(sc, 590.0, y + 52.0);
            }
            let bars = match n.signal { s if s >= -55 => 4, s if s >= -67 => 3, s if s >= -78 => 2, _ => 1 };
            for b in 0..4 {
                let h = 10.0 + 9.0 * b as f32;
                round(sc, (624.0 + 13.0 * b as f32, y + 70.0 - h, 9.0, h), 2.0, if b < bars { WHITE } else { TRACK });
            }
        }
        sc.rect(0, 0, W as usize, LIST_Y as usize, BG); // rows scroll under the header
    }
}

/// The keyboard: what a key does, its label and its cell. Cells touch, so there are no dead gaps.
fn keys(layer: Layer, shift: Shift) -> Vec<(Target, String, Rect)> {
    let rows = match layer {
        Layer::Letters => ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
        Layer::Digits => ["1234567890", "-/:;()$&@\"", ".,?!'"],
        Layer::Symbols => ["[]{}#%^*+=", "_\\|~<>`", ".,?!'"],
    };
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let y = KEYS_Y + i as f32 * KEY_H;
        let side = if i == 2 { 108.0 } else { 0.0 };
        let w = if i == 2 { (W - 2.0 * side) / r.len() as f32 } else { W / 10.0 };
        let x0 = (W - w * r.len() as f32) / 2.0;
        for (k, c) in r.chars().enumerate() {
            let c = if shift == Shift::Off { c } else { c.to_ascii_uppercase() };
            out.push((Target::Key(c), c.to_string(), (x0 + k as f32 * w, y, w, KEY_H)));
        }
    }
    let y = KEYS_Y + 2.0 * KEY_H;
    out.push(match layer {
        Layer::Letters => (Target::Shift, "⇧".into(), (0.0, y, 108.0, KEY_H)),
        Layer::Digits => (Target::Layer(Layer::Symbols), "#+=".into(), (0.0, y, 108.0, KEY_H)),
        Layer::Symbols => (Target::Layer(Layer::Digits), "123".into(), (0.0, y, 108.0, KEY_H)),
    });
    out.push((Target::Delete, "Xóa".into(), (W - 108.0, y, 108.0, KEY_H)));
    let y = y + KEY_H;
    let (l, t) = if layer == Layer::Letters { (Layer::Digits, "123") } else { (Layer::Letters, "ABC") };
    out.push((Target::Layer(l), t.into(), (0.0, y, 180.0, KEY_H)));
    out.push((Target::Key(' '), "Dấu cách".into(), (180.0, y, W - 180.0, KEY_H)));
    out
}

fn scale(f: &FontVec, px: f32) -> PxScale {
    PxScale::from(px * f.height_unscaled() / f.units_per_em().unwrap_or(2048.0)) // px is the em size
}

fn width(f: &FontVec, px: f32, s: &str) -> f32 {
    let sf = f.as_scaled(scale(f, px));
    s.chars().map(|c| sf.h_advance(sf.glyph_id(c))).sum()
}

fn fit(f: &FontVec, px: f32, s: &str, max: f32) -> String {
    if width(f, px, s) <= max {
        return s.into();
    }
    let mut c: Vec<char> = s.chars().collect();
    while c.pop().is_some() {
        let t = format!("{}…", c.iter().collect::<String>().trim_end());
        if width(f, px, &t) <= max {
            return t;
        }
    }
    String::new()
}

fn blend(sc: &mut Screen, x: i32, y: i32, c: Rgb, a: f32) {
    if x < 0 || y < 0 || x as usize >= sc.w || y as usize >= sc.h || a <= 0.0 {
        return;
    }
    let i = y as usize * sc.stride + x as usize * 4;
    let a = (a.min(1.0) * 256.0) as i32;
    for (k, v) in [c.2, c.1, c.0].into_iter().enumerate() {
        let d = sc.buf[i + k] as i32;
        sc.buf[i + k] = (d + ((v as i32 - d) * a >> 8)) as u8;
    }
}

/// y is the baseline.
fn text(sc: &mut Screen, f: &FontVec, mut x: f32, y: f32, px: f32, s: &str, c: Rgb) {
    let sf = f.as_scaled(scale(f, px));
    for ch in s.chars() {
        let id = sf.glyph_id(ch);
        if let Some(o) = f.outline_glyph(id.with_scale_and_position(sf.scale(), point(x, y))) {
            let b = o.px_bounds();
            o.draw(|gx, gy, v| blend(sc, b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c, v));
        }
        x += sf.h_advance(id);
    }
}

fn centered(sc: &mut Screen, f: &FontVec, cx: f32, y: f32, px: f32, s: &str, c: Rgb) {
    text(sc, f, cx - width(f, px, s) / 2.0, y, px, s, c);
}

/// Every pixel in a box, with how much of it the shape covers; d is the distance to its edge, negative inside.
fn shape(sc: &mut Screen, r: Rect, c: Rgb, d: impl Fn(f32, f32) -> f32) {
    for y in r.1.floor() as i32..(r.1 + r.3).ceil() as i32 {
        for x in r.0.floor() as i32..(r.0 + r.2).ceil() as i32 {
            blend(sc, x, y, c, (0.5 - d(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0));
        }
    }
}

fn round(sc: &mut Screen, r: Rect, rad: f32, c: Rgb) {
    let (cx, cy) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    shape(sc, r, c, |x, y| {
        let (qx, qy) = ((x - cx).abs() - r.2 / 2.0 + rad, (y - cy).abs() - r.3 / 2.0 + rad);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
    });
}

fn line(sc: &mut Screen, a: (f32, f32), b: (f32, f32), w: f32, c: Rgb) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let r = (a.0.min(b.0) - w, a.1.min(b.1) - w, dx.abs() + 2.0 * w, dy.abs() + 2.0 * w);
    shape(sc, r, c, |x, y| {
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (x - a.0 - t * dx).hypot(y - a.1 - t * dy) - w / 2.0
    });
}

fn gear(sc: &mut Screen, cx: f32, cy: f32, r: f32, c: Rgb) {
    shape(sc, (cx - r - 1.0, cy - r - 1.0, 2.0 * r + 2.0, 2.0 * r + 2.0), c, |x, y| {
        let (d, a) = ((x - cx).hypot(y - cy), (y - cy).atan2(x - cx));
        let edge = r * (0.86 + 0.14 * ((a * 8.0).cos() * 3.0).clamp(-1.0, 1.0));
        (d - edge).max(r * 0.38 - d)
    });
}

fn lock(sc: &mut Screen, cx: f32, cy: f32) {
    shape(sc, (cx - 9.0, cy - 17.0, 18.0, 16.0), GREY, |x, y| ((x - cx).hypot((y - cy + 6.0).min(0.0)) - 7.0).abs() - 1.6);
    round(sc, (cx - 11.0, cy - 3.0, 22.0, 18.0), 4.0, GREY);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ui(nets: Vec<Net>, current: Option<&[u8]>, saved: &[&[u8]]) -> Ui {
        let mut u = Ui::new();
        u.view = View { ready: true, nets, current: current.map(|c| c.to_vec()), saved: saved.iter().map(|s| s.to_vec()).collect(), ..View::default() };
        u
    }
    fn net(s: &str, sec: Sec) -> Net {
        Net { ssid: s.into(), signal: -50, sec }
    }
    fn tap(u: &mut Ui, x: f32, y: f32) -> Option<Job> {
        assert!(u.touch(Touch::Down(x, y)).is_none());
        u.touch(Touch::Up(x, y))
    }
    fn press_key(u: &mut Ui, t: Target) {
        let r = keys(u.layer, u.shift).into_iter().find(|k| k.0 == t).unwrap_or_else(|| panic!("{t:?}")).2;
        assert!(tap(u, r.0 + r.2 / 2.0, r.1 + r.3 / 2.0).is_none());
    }
    #[test]
    fn every_password_character_can_be_typed() {
        for c in ' '..='~' {
            let mut u = ui(vec![], None, &[]);
            u.open(Page::Password { ssid: b"x".to_vec(), text: String::new() });
            if c.is_ascii_uppercase() {
                press_key(&mut u, Target::Shift);
            } else if !c.is_ascii_lowercase() {
                press_key(&mut u, Target::Layer(Layer::Digits));
                if !keys(u.layer, u.shift).iter().any(|k| k.0 == Target::Key(c)) {
                    press_key(&mut u, Target::Layer(Layer::Symbols));
                }
            }
            press_key(&mut u, Target::Key(c));
            assert_eq!(u.page, Page::Password { ssid: b"x".to_vec(), text: c.to_string() });
        }
    }
    #[test]
    fn labels_are_in_the_font() {
        let f = Ui::new().font.unwrap();
        let mut s = "‹›…•Cài đặt Chưa kết nối Dò lại Mật khẩu Hiện Ẩn Đang dò mạng Không thấy sẵn sàng đã quay".to_string();
        for l in [Layer::Letters, Layer::Digits, Layer::Symbols] {
            s.extend(keys(l, Shift::Off).into_iter().map(|k| k.1));
        }
        assert_eq!(s.chars().filter(|c| f.glyph_id(*c).0 == 0).collect::<String>(), "");
    }
    #[test]
    fn choosing_a_network() {
        let nets = vec![net("Home", Sec::Psk), net("old", Sec::Psk), net("new", Sec::Psk), net("cafe", Sec::Open), net("w3", Sec::Unsupported)];
        let mut u = ui(nets, Some(b"Home"), &[b"Home", b"old"]);
        let row = |i: usize| LIST_Y + ROW * (i as f32 + 0.5);
        assert!(tap(&mut u, 645.0, 68.0).is_none());
        assert!(matches!(tap(&mut u, 300.0, 200.0), Some(Job::Scan)));
        assert!(tap(&mut u, 300.0, row(0)).is_none() && u.page == Page::Wifi);
        assert!(matches!(tap(&mut u, 300.0, row(1)), Some(Job::Connect { secret: None, .. })));
        assert!(matches!(tap(&mut u, 300.0, row(3)), Some(Job::Connect { secret: None, sec: Sec::Open, .. })));
        assert!(tap(&mut u, 300.0, row(4)).is_none() && u.page == Page::Wifi);
        assert!(tap(&mut u, 300.0, row(2)).is_none());
        for c in "passwor".chars() {
            press_key(&mut u, Target::Key(c));
        }
        assert!(tap(&mut u, 300.0, 430.0).is_none()); // seven characters: too short
        press_key(&mut u, Target::Key('d'));
        let Some(Job::Connect { ssid, secret, .. }) = tap(&mut u, 300.0, 430.0) else { panic!() };
        assert_eq!((ssid.as_slice(), secret.as_deref()), (&b"new"[..], Some("password")));
        u.view.connecting = Some(b"new".to_vec());
        assert!(tap(&mut u, 300.0, row(1)).is_none()); // one attempt at a time
        u.view.connecting = None;
        u.done(b"new".to_vec(), Err(Fail::WrongKey));
        assert_eq!(u.page, Page::Password { ssid: b"new".to_vec(), text: String::new() });
        assert_eq!(u.note, Some(("Sai mật khẩu, đã quay lại Home".into(), true)));
        u.reset();
        assert!(u.on_status() && u.note.is_none());
    }
    #[test]
    fn scrolling_is_not_a_tap() {
        let mut u = ui((0..30).map(|i| net(&format!("n{i}"), Sec::Psk)).collect(), None, &[]);
        u.open(Page::Wifi);
        u.touch(Touch::Down(300.0, 900.0));
        u.touch(Touch::Move(300.0, 500.0));
        assert!(u.touch(Touch::Up(300.0, 500.0)).is_none());
        assert_eq!((u.scroll, &u.page), (400.0, &Page::Wifi));
        assert_eq!(u.target(300.0, LIST_Y + 1.0), Target::Net(3));
        u.set_view(View::default());
        assert_eq!(u.scroll, 0.0);
    }
}
