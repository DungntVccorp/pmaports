//! statusd: draws a status page (time, IP, Wi-Fi, CPU, RAM, disk, battery) on the VNPT Lotus S3 screen.
//!
//! Port of Orchard's examples/n61-home-server/statusd (commit 55753d6, GPL-2.0-or-later) to the Lotus S3
//! (MT6753, simpledrm framebuffer left by LK, 720x1280 XRGB8888). The text console (fbcon) is unbound by the
//! service, so text goes straight into /dev/fb0 with a built-in 5x7 font.
//! It redraws every EVERY seconds, and only while the backlight is on (display on/off, Power key),
//! and turns the screen off OFF_AFTER (60) seconds after it came on or was last touched: statusd --off-after N, 0 never.
//! Runs as the statusd service: rc-service statusd stop|start. Upper case only.
//! Build natively on the phone (Alpine, musl): cargo build --release.
//!
//! The gear (top right) opens the settings: ui.rs has the pages, wifi.rs talks to wpa_supplicant.
//! statusd --connect SSID does the same from a shell, with the password (or 64 digit key) on stdin.

mod touch;
mod ui;
mod wifi;

use std::fs;
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use touch::Touch;

const EVERY: u64 = 5;
const OFF_AFTER: u64 = 60; // seconds the screen stays on, unless --off-after says otherwise
const FB: &str = "/dev/fb0";
const S: &str = "/sys/class/graphics/fb0/";
const BAT: &str = "/sys/class/power_supply/battery/";

// 5x7 font, one byte per column, bit 0 at the top. Characters 0x20 (space) to 0x5A (Z).
const FONT: [u8; 59 * 5] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5f, 0x00, 0x00, 0x00, 0x07, 0x00, 0x07, 0x00,
    0x14, 0x7f, 0x14, 0x7f, 0x14, 0x24, 0x2a, 0x7f, 0x2a, 0x12, 0x23, 0x13, 0x08, 0x64, 0x62,
    0x36, 0x49, 0x56, 0x20, 0x50, 0x00, 0x08, 0x07, 0x03, 0x00, 0x00, 0x1c, 0x22, 0x41, 0x00,
    0x00, 0x41, 0x22, 0x1c, 0x00, 0x2a, 0x1c, 0x7f, 0x1c, 0x2a, 0x08, 0x08, 0x3e, 0x08, 0x08,
    0x00, 0x80, 0x70, 0x30, 0x00, 0x08, 0x08, 0x08, 0x08, 0x08, 0x00, 0x00, 0x60, 0x60, 0x00,
    0x20, 0x10, 0x08, 0x04, 0x02, 0x3e, 0x51, 0x49, 0x45, 0x3e, 0x00, 0x42, 0x7f, 0x40, 0x00,
    0x72, 0x49, 0x49, 0x49, 0x46, 0x21, 0x41, 0x49, 0x4d, 0x33, 0x18, 0x14, 0x12, 0x7f, 0x10,
    0x27, 0x45, 0x45, 0x45, 0x39, 0x3c, 0x4a, 0x49, 0x49, 0x31, 0x41, 0x21, 0x11, 0x09, 0x07,
    0x36, 0x49, 0x49, 0x49, 0x36, 0x46, 0x49, 0x49, 0x29, 0x1e, 0x00, 0x00, 0x14, 0x00, 0x00,
    0x00, 0x40, 0x34, 0x00, 0x00, 0x00, 0x08, 0x14, 0x22, 0x41, 0x14, 0x14, 0x14, 0x14, 0x14,
    0x00, 0x41, 0x22, 0x14, 0x08, 0x02, 0x01, 0x59, 0x09, 0x06, 0x3e, 0x41, 0x5d, 0x59, 0x4e,
    0x7c, 0x12, 0x11, 0x12, 0x7c, 0x7f, 0x49, 0x49, 0x49, 0x36, 0x3e, 0x41, 0x41, 0x41, 0x22,
    0x7f, 0x41, 0x41, 0x41, 0x3e, 0x7f, 0x49, 0x49, 0x49, 0x41, 0x7f, 0x09, 0x09, 0x09, 0x01,
    0x3e, 0x41, 0x41, 0x51, 0x73, 0x7f, 0x08, 0x08, 0x08, 0x7f, 0x00, 0x41, 0x7f, 0x41, 0x00,
    0x20, 0x40, 0x41, 0x3f, 0x01, 0x7f, 0x08, 0x14, 0x22, 0x41, 0x7f, 0x40, 0x40, 0x40, 0x40,
    0x7f, 0x02, 0x1c, 0x02, 0x7f, 0x7f, 0x04, 0x08, 0x10, 0x7f, 0x3e, 0x41, 0x41, 0x41, 0x3e,
    0x7f, 0x09, 0x09, 0x09, 0x06, 0x3e, 0x41, 0x51, 0x21, 0x5e, 0x7f, 0x09, 0x19, 0x29, 0x46,
    0x26, 0x49, 0x49, 0x49, 0x32, 0x03, 0x01, 0x7f, 0x01, 0x03, 0x3f, 0x40, 0x40, 0x40, 0x3f,
    0x1f, 0x20, 0x40, 0x20, 0x1f, 0x3f, 0x40, 0x38, 0x40, 0x3f, 0x63, 0x14, 0x08, 0x14, 0x63,
    0x03, 0x04, 0x78, 0x04, 0x03, 0x61, 0x59, 0x49, 0x4d, 0x43,
];

type Rgb = (u8, u8, u8);
const WHITE: Rgb = (235, 235, 235);
const GREY: Rgb = (140, 140, 140);
const GREEN: Rgb = (90, 220, 120);
const YELLOW: Rgb = (240, 200, 80);
const RED: Rgb = (240, 90, 80);
const BLUE: Rgb = (110, 170, 255);
const BG: Rgb = (12, 12, 16);
const TRACK: Rgb = (50, 50, 60);

fn rd(path: &str) -> String {
    fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn num(path: &str) -> i64 {
    rd(path).parse().unwrap_or(0)
}

fn px(c: Rgb) -> [u8; 4] {
    [c.2, c.1, c.0, 255] // XRGB8888, little endian
}

struct Screen {
    w: usize,
    h: usize,
    stride: usize,
    buf: Vec<u8>,
}

impl Screen {
    fn new() -> Screen {
        let size = rd(&format!("{S}virtual_size"));
        let mut it = size.split(',').map(|v| v.parse().unwrap_or(0));
        let w = it.next().filter(|&v| v > 0).unwrap_or(720);
        let h = it.next().filter(|&v| v > 0).unwrap_or(1280);
        let stride = rd(&format!("{S}stride")).parse().unwrap_or(w * 4);
        Screen { w, h, stride, buf: vec![0; stride * h] }
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb) {
        let p = px(c);
        for yy in y..(y + h).min(self.h) {
            let row = yy * self.stride;
            for xx in x..(x + w).min(self.w) {
                self.buf[row + xx * 4..row + xx * 4 + 4].copy_from_slice(&p);
            }
        }
    }

    fn clear(&mut self) {
        let (w, h) = (self.stride / 4, self.h);
        self.rect(0, 0, w, h, BG);
    }

    fn text(&mut self, mut x: usize, y: usize, s: &str, c: Rgb, scale: usize) {
        for ch in s.to_uppercase().chars() {
            let o = ch as usize;
            if (0x20..=0x5a).contains(&o) {
                for col in 0..5 {
                    let bits = FONT[(o - 0x20) * 5 + col];
                    for row in 0..7 {
                        if bits >> row & 1 == 1 {
                            self.rect(x + col * scale, y + row * scale, scale, scale, c);
                        }
                    }
                }
            }
            x += 6 * scale;
        }
    }

    fn bar(&mut self, x: usize, y: usize, w: usize, h: usize, frac: f64, c: Rgb) {
        self.rect(x, y, w, h, TRACK);
        self.rect(x, y, (w as f64 * frac.clamp(0.0, 1.0)) as usize, h, c);
    }

    fn show(&self) -> std::io::Result<()> {
        fs::OpenOptions::new().write(true).open(FB)?.write_all_at(&self.buf, 0)
    }
}

// The few libc calls std does not wrap: the interface address and the disk size.
#[repr(C)]
struct Statvfs {
    f_bsize: u64, f_frsize: u64, f_blocks: u64, f_bfree: u64, f_bavail: u64,
    f_files: u64, f_ffree: u64, f_favail: u64, f_fsid: u64, f_flag: u64, f_namemax: u64,
    spare: [i32; 6],
}
extern "C" {
    fn socket(domain: i32, ty: i32, proto: i32) -> i32;
    fn ioctl(fd: i32, req: u64, ...) -> i32;
    fn close(fd: i32) -> i32;
    fn statvfs(path: *const u8, buf: *mut Statvfs) -> i32;
    fn gethostname(name: *mut u8, len: usize) -> i32;
}

fn ip_of(ifname: &str) -> String {
    let mut req = [0u8; 40]; // struct ifreq: name[16], then struct sockaddr_in
    req[..ifname.len()].copy_from_slice(ifname.as_bytes());
    unsafe {
        let fd = socket(2, 2, 0); // AF_INET, SOCK_DGRAM
        if fd < 0 {
            return "-".into();
        }
        let r = ioctl(fd, 0x8915, req.as_mut_ptr()); // SIOCGIFADDR
        close(fd);
        if r < 0 {
            return "-".into();
        }
    }
    format!("{}.{}.{}.{}", req[20], req[21], req[22], req[23])
}

/// The LAN address on an interface: the /32 one usbnet adds (192.168.1.x), not the USB link address.
fn lan_ip(ifname: &str) -> String {
    let out = Command::new("/sbin/ip").args(["-4", "addr", "show", ifname]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().filter_map(|l| l.trim().strip_prefix("inet "))
        .filter_map(|l| l.split_whitespace().next())
        .find(|a| a.ends_with("/32")).map(|a| a.trim_end_matches("/32").to_string())
        .unwrap_or_else(|| "-".into())
}

/// The USB link address: the /30 one (172.16.43.1); the phone also keeps 172.16.42.1/16 from the initramfs.
fn usb_ip(ifname: &str) -> String {
    let out = Command::new("/sbin/ip").args(["-4", "addr", "show", ifname]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().filter_map(|l| l.trim().strip_prefix("inet "))
        .filter_map(|l| l.split_whitespace().next())
        .find(|a| a.ends_with("/30")).map(|a| a.trim_end_matches("/30").to_string())
        .unwrap_or_else(|| ip_of(ifname))
}

fn disk_gb() -> (f64, f64) {
    let mut st: Statvfs = unsafe { std::mem::zeroed() };
    if unsafe { statvfs(b"/\0".as_ptr(), &mut st) } != 0 {
        return (0.0, 0.0);
    }
    let gb = |n: u64| (n * st.f_frsize) as f64 / (1u64 << 30) as f64;
    (gb(st.f_blocks), gb(st.f_bavail))
}

fn hostname() -> String {
    let mut b = [0u8; 64];
    unsafe { gethostname(b.as_mut_ptr(), b.len()) };
    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]).into_owned()
}

fn wifi_link() -> (String, String) {
    let out = Command::new("/usr/sbin/iw").args(["dev", "wlan0", "link"]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let (mut ssid, mut sig) = (String::new(), String::new());
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("SSID:") {
            ssid = v.trim().into();
        } else if let Some(v) = l.strip_prefix("signal:") {
            sig = format!("{} DBM", v.split_whitespace().next().unwrap_or(""));
        }
    }
    (if ssid.is_empty() { "NOT CONNECTED".into() } else { ssid }, sig)
}

fn localtime() -> String {
    // date(1) knows the time zone; a call every few seconds is cheap.
    Command::new("date").arg("+%H:%M:%S  %d/%m/%Y").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

struct Cpu { idle: u64, total: u64 }

impl Cpu {
    fn busy(&mut self) -> f64 {
        let stat = rd("/proc/stat");
        let v: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1)
            .filter_map(|x| x.parse().ok()).collect();
        if v.len() < 5 {
            return 0.0;
        }
        let (idle, total) = (v[3] + v[4], v.iter().sum::<u64>());
        let busy = if self.total > 0 && total > self.total {
            1.0 - (idle - self.idle) as f64 / (total - self.total) as f64
        } else { 0.0 };
        self.idle = idle;
        self.total = total;
        busy
    }
}

fn meminfo() -> (i64, i64) {
    let (mut total, mut avail) = (0, 0);
    for l in rd("/proc/meminfo").lines() {
        let v = || l.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0) / 1024;
        if l.starts_with("MemTotal:") { total = v() }
        if l.starts_with("MemAvailable:") { avail = v() }
    }
    (total, avail)
}

fn backlight() -> String {
    fs::read_dir("/sys/class/backlight").ok()
        .and_then(|mut d| d.next()).and_then(|e| e.ok())
        .map(|e| e.path().to_string_lossy().into_owned()).unwrap_or_default()
}

fn screen_on(bl: &str) -> bool {
    rd(&format!("{bl}/bl_power")) == "0" && rd(&format!("{bl}/brightness")) != "0"
}

const X: usize = 30;
const VX: usize = X + 6 * 4 * 9; // value column
const L: usize = 46; // line height

fn draw(sc: &mut Screen, cpu: &mut Cpu, ui: &ui::Ui) -> std::io::Result<()> {
    sc.clear();
    ui.draw_gear(sc);
    let mut y = 40;
    let line = |sc: &mut Screen, y: &mut usize, label: &str, value: &str, c: Rgb| {
        sc.text(X, *y, label, GREY, 4);
        sc.text(VX, *y, value, c, 4);
        *y += L;
    };

    let host: String = hostname().chars().take(14).collect();
    sc.text(X, y, &host, BLUE, 6);
    y += 64;
    sc.text(X, y, &localtime(), WHITE, 4);
    y += L;
    let up = rd("/proc/uptime").split('.').next().unwrap_or("0").parse::<u64>().unwrap_or(0);
    line(sc, &mut y, "UP", &format!("{}D {:02}H {:02}M", up / 86400, up % 86400 / 3600, up % 3600 / 60), WHITE);
    y += 14;

    sc.text(X, y, "NETWORK", BLUE, 4);
    y += L;
    let usb_up = rd("/sys/class/net/usb0/carrier") == "1";
    line(sc, &mut y, "LINK", if usb_up { "USB VIA HOST" } else { "USB DOWN" },
        if usb_up { GREEN } else { RED });
    line(sc, &mut y, "LAN IP", &lan_ip("usb0"), WHITE);
    line(sc, &mut y, "USB IP", &usb_ip("usb0"), GREY);
    if fs::metadata("/sys/class/net/wlan0").is_ok() {
        let (ssid, sig) = wifi_link();
        let ssid: String = ssid.chars().take(17).collect();
        line(sc, &mut y, "WIFI", &ssid, if sig.is_empty() { GREY } else { GREEN });
        if !sig.is_empty() {
            line(sc, &mut y, "SIGNAL", &sig, WHITE);
            line(sc, &mut y, "WIFI IP", &ip_of("wlan0"), WHITE);
        }
    }
    y += 14;

    sc.text(X, y, "SYSTEM", BLUE, 4);
    y += L;
    let busy = cpu.busy();
    let mhz = num("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq") / 1000;
    let hot = if busy > 0.7 { YELLOW } else { GREEN };
    // /sys/devices/system/cpu/online is a list like "0" or "0-3,5": count the cores in it
    let cores: usize = rd("/sys/devices/system/cpu/online").split(',').filter(|r| !r.is_empty())
        .map(|r| match r.split_once('-') {
            Some((x, y)) => y.parse::<usize>().unwrap_or(0) + 1 - x.parse::<usize>().unwrap_or(0),
            None => 1,
        }).sum();
    let freq = if mhz > 0 { format!("  {mhz} MHZ") } else { String::new() };
    line(sc, &mut y, "CPU", &format!("{:3.0}%  CORES {cores}{freq}", busy * 100.0), WHITE);
    sc.bar(X, y - 6, 690, 10, busy, hot);
    y += 18;
    let load: Vec<String> = rd("/proc/loadavg").split_whitespace().take(3).map(String::from).collect();
    line(sc, &mut y, "LOAD", &load.join(" "), WHITE);
    let (total, avail) = meminfo();
    line(sc, &mut y, "RAM", &format!("{} / {} MB", total - avail, total), WHITE);
    sc.bar(X, y - 6, 690, 10, (total - avail) as f64 / total.max(1) as f64, GREEN);
    y += 18;
    let (dt, df) = disk_gb();
    line(sc, &mut y, "DISK", &format!("{:.1} / {:.1} GB", dt - df, dt), WHITE);
    y += 14;

    sc.text(X, y, "BATTERY", BLUE, 4);
    y += L;
    if fs::metadata(BAT).is_err() {
        line(sc, &mut y, "STATE", "NO DRIVER YET", YELLOW);
        return sc.show();
    }
    let cap = num(&format!("{BAT}capacity"));
    let c = if cap <= 20 { RED } else if cap <= 40 { YELLOW } else { GREEN };
    line(sc, &mut y, "LEVEL", &format!("{}%  {}", cap, rd(&format!("{BAT}status"))), c);
    sc.bar(X, y - 6, 690, 14, cap as f64 / 100.0, c);
    y += 22;
    let temp = num(&format!("{BAT}temp")) as f64 / 10.0;
    let tc = if temp >= 45.0 { RED } else if temp >= 40.0 { YELLOW } else { WHITE };
    line(sc, &mut y, "TEMP", &format!("{temp:.1} C"), tc);
    line(sc, &mut y, "VOLT", &format!("{:.2} V", num(&format!("{BAT}voltage_now")) as f64 / 1e6), WHITE);
    if fs::metadata(format!("{BAT}current_now")).is_ok() {
        line(sc, &mut y, "CURRENT", &format!("{} MA", num(&format!("{BAT}current_now")) / 1000), WHITE);
    }
    line(sc, &mut y, "HEALTH", &rd(&format!("{BAT}health")), WHITE);
    let (lo, hi) = (rd(&format!("{BAT}charge_control_start_threshold")),
        rd(&format!("{BAT}charge_control_end_threshold")));
    if !lo.is_empty() {
        line(sc, &mut y, "KEEP", &format!("{lo}% - {hi}%"), WHITE); // the charger driver's band
    }
    sc.show()
}

enum Msg {
    Touch(Touch),
    Wifi(wifi::Event),
}

fn display(s: &str) {
    let _ = Command::new("/usr/local/bin/display").arg(s).output();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1));
    if let Some(ssid) = opt("--connect") {
        let mut s = String::new();
        let _ = std::io::stdin().read_to_string(&mut s);
        let s = s.trim_end_matches(['\r', '\n']);
        let (sec, secret) = if s.is_empty() { (wifi::Sec::Open, None) } else { (wifi::Sec::Psk, Some(s)) };
        match wifi::connect(ssid.as_bytes(), sec, secret) {
            Ok(()) => println!("connected, {}", ip_of("wlan0")),
            Err(e) => {
                println!("{}", e.text());
                std::process::exit(1);
            }
        }
        return;
    }
    let mut sc = Screen::new();
    let mut cpu = Cpu { idle: 0, total: 0 };
    let mut ui = ui::Ui::new();
    let bl = backlight();
    if args.iter().any(|a| a == "--once") {
        if let Err(e) = draw(&mut sc, &mut cpu, &ui) {
            eprintln!("statusd: {e}");
        }
        return;
    }
    // --off-after N: turn the screen off N seconds after it came on (Power key, touch, boot) or was last touched; 0 never.
    let off_after = Duration::from_secs(opt("--off-after").and_then(|v| v.parse().ok()).unwrap_or(OFF_AFTER));
    let (tx, rx) = mpsc::channel();
    let t = tx.clone();
    touch::spawn((sc.w, sc.h), move |e| t.send(Msg::Touch(e)).is_ok());
    let jobs = wifi::spawn(move |e| tx.send(Msg::Wifi(e)).is_ok());

    let every = Duration::from_secs(EVERY);
    let mut used = Instant::now(); // when the screen came on or was last touched
    let mut drawn = Instant::now(); // the last status page, or the last CPU sample while dark
    let (mut was_on, mut waking) = (false, false);
    loop {
        let mut dirty = false;
        let first = rx.recv_timeout(Duration::from_secs(1)).ok();
        for m in first.into_iter().chain(rx.try_iter()) {
            match m {
                Msg::Touch(t) => {
                    used = Instant::now();
                    if matches!(t, Touch::Down(..)) && !screen_on(&bl) {
                        display("on");
                        waking = true; // this touch only wakes the screen
                    }
                    if !waking {
                        dirty = true;
                        if let Some(j) = ui.touch(t) {
                            let _ = jobs.send(j);
                        }
                    }
                    if matches!(t, Touch::Up(..)) {
                        waking = false;
                    }
                }
                Msg::Wifi(wifi::Event::View(v)) => {
                    ui.set_view(v);
                    dirty |= !ui.on_status();
                }
                Msg::Wifi(wifi::Event::Done(ssid, r)) => {
                    ui.done(ssid, r);
                    used = Instant::now(); // time to read the result
                    dirty |= !ui.on_status();
                }
            }
        }
        let on = screen_on(&bl);
        if on && !was_on {
            used = Instant::now();
            dirty = true;
        } else if !on && was_on {
            ui.reset(); // also drops a half typed password
        }
        was_on = on;
        let due = drawn.elapsed() >= every;
        if !on {
            if due {
                cpu.busy();
                drawn = Instant::now();
            }
            continue;
        }
        if ui.on_status() {
            if dirty || due {
                drawn = Instant::now();
                if let Err(e) = draw(&mut sc, &mut cpu, &ui) {
                    eprintln!("statusd: {e}");
                }
            }
        } else if dirty {
            ui.draw(&mut sc);
            if let Err(e) = sc.show() {
                eprintln!("statusd: {e}");
            }
        }
        if !off_after.is_zero() && used.elapsed() >= off_after && ui.view.connecting.is_none() {
            display("off");
        }
    }
}
