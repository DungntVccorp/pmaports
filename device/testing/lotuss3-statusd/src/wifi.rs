//! Wifi through wpa_supplicant's control socket: scan, connect, and go back when a network does not work.
//! wpa_supplicant and udhcpc are started at boot by /opt/work/wifi/port/wifi-up.sh connect.
use std::ffi::OsStr;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixDatagram;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use std::{fs, thread};

const IF: &str = "wlan0";
const SERVER: &str = "/run/wpa_supplicant/wlan0";
const CONF: &str = "/etc/wpa_supplicant/wpa_supplicant.conf";
const DHCP_PID: &str = "/run/udhcpc.wlan0.pid";
const DHCP_SCRIPT: &str = "/opt/work/wifi/port/udhcpc-wlan.sh";
const JOIN: Duration = Duration::from_secs(30); // one silent access point alone costs 10 s
const SCAN: Duration = Duration::from_secs(12);
const IDLE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sec {
    Open,
    Psk,
    Unsupported, // WEP, WPA3 only, enterprise
}

#[derive(Clone, PartialEq, Debug)]
pub struct Net {
    pub ssid: Vec<u8>,
    pub signal: i32,
    pub sec: Sec,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Fail {
    WrongKey,
    Timeout,
    NoIp,
    Service(String),
}

impl Fail {
    pub fn text(&self) -> String {
        match self {
            Fail::WrongKey => "Sai mật khẩu".into(),
            Fail::Timeout => "Không kết nối được".into(),
            Fail::NoIp => "Mạng không cấp địa chỉ IP".into(),
            Fail::Service(e) => format!("Lỗi Wi-Fi: {e}"),
        }
    }
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Fail {
        Fail::Service(e.to_string())
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct View {
    pub ready: bool, // wpa_supplicant answers
    pub current: Option<Vec<u8>>,
    pub saved: Vec<Vec<u8>>,
    pub nets: Vec<Net>,
    pub scanning: bool,
    pub connecting: Option<Vec<u8>>,
}

pub enum Event {
    View(View),
    Done(Vec<u8>, Result<(), Fail>),
}

pub enum Job {
    Scan,
    /// secret: None for a saved or an open network
    Connect { ssid: Vec<u8>, sec: Sec, secret: Option<String> },
}

/// Undo wpa_supplicant's printf_encode.
pub fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        i += 2;
        match b[i - 1] {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'e' => out.push(0x1b),
            b'x' => {
                if let Some(v) = b.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 2;
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn security(flags: &str) -> Sec {
    if flags.contains("PSK") {
        Sec::Psk
    } else if ["WPA", "RSN", "WEP", "SAE", "EAP", "OWE", "OSEN"].iter().any(|k| flags.contains(k)) {
        Sec::Unsupported
    } else {
        Sec::Open
    }
}

/// SCAN_RESULTS: one entry per name and security, strongest first, without hidden networks.
pub fn parse_scan(s: &str) -> Vec<Net> {
    let mut all: Vec<Net> = s.lines().skip(1).filter_map(|l| {
        let f: Vec<&str> = l.splitn(5, '\t').collect();
        let ssid = unescape(f.get(4)?);
        if ssid.iter().all(|b| *b == 0) {
            return None;
        }
        Some(Net { ssid, signal: f[2].parse().ok()?, sec: security(f[3]) })
    }).collect();
    all.sort_by_key(|n| -n.signal);
    let mut out: Vec<Net> = Vec::new();
    for n in all {
        if !out.iter().any(|o| o.ssid == n.ssid && o.sec == n.sec) {
            out.push(n);
        }
    }
    out
}

fn field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

fn conf_ssid(line: &str) -> Option<Vec<u8>> {
    let v = line.trim().strip_prefix("ssid=")?;
    if let Some(q) = v.strip_prefix("P\"") {
        return Some(unescape(q.strip_suffix('"')?));
    }
    if let Some(q) = v.strip_prefix('"') {
        return Some(q[..q.rfind('"')?].as_bytes().to_vec());
    }
    (0..v.len()).step_by(2).map(|i| u8::from_str_radix(v.get(i..i + 2)?, 16).ok()).collect()
}

/// The configuration with this network added, or replaced if it was there. psk: 64 hex digits, None for open.
pub fn put_network(conf: &str, ssid: &[u8], psk: Option<&str>) -> String {
    let plain = ssid.iter().all(|b| (0x20..0x7f).contains(b) && *b != b'"' && *b != b'\\');
    let name = if plain { format!("\"{}\"", String::from_utf8_lossy(ssid)) } else { hex(ssid) };
    let key = psk.map_or("key_mgmt=NONE".into(), |p| format!("psk={p}"));
    let new = format!("network={{\n\tssid={name}\n\t{key}\n}}\n");
    let (mut out, mut block, mut done) = (String::new(), None::<String>, false);
    for l in conf.lines() {
        if block.is_none() && l.trim().starts_with("network={") {
            block = Some(String::new());
        }
        let Some(b) = &mut block else {
            out += l;
            out.push('\n');
            continue;
        };
        *b += l;
        b.push('\n');
        if l.trim() == "}" {
            let b = block.take().unwrap();
            if b.lines().find_map(conf_ssid).as_deref() != Some(ssid) {
                out += &b;
            } else if !done {
                out += &new;
                done = true;
            }
        }
    }
    out += &block.unwrap_or_default();
    if !done {
        out += &new;
    }
    out
}

fn save(ssid: &[u8], psk: Option<&str>) -> io::Result<()> {
    let text = put_network(&fs::read_to_string(CONF)?, ssid, psk);
    let tmp = format!("{CONF}.new");
    let _ = fs::remove_file(&tmp);
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    fs::rename(&tmp, CONF)
}

pub fn good_secret(s: &str) -> bool {
    (8..=63).contains(&s.len()) || (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The 64 digit key of a password; wpa_passphrase reads the password from stdin, so ps never shows it.
fn psk_of(ssid: &[u8], secret: &str) -> Result<String, Fail> {
    if !good_secret(secret) {
        return Err(Fail::WrongKey);
    }
    if secret.len() == 64 {
        return Ok(secret.into());
    }
    let mut c = Command::new("/usr/sbin/wpa_passphrase").arg(OsStr::from_bytes(ssid))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    c.stdin.take().unwrap().write_all(format!("{secret}\n").as_bytes())?;
    let out = c.wait_with_output()?;
    String::from_utf8_lossy(&out.stdout).lines()
        .find_map(|l| l.trim().strip_prefix("psk=").map(str::to_string)) // not the "#psk=" line with the password
        .filter(|p| p.len() == 64).ok_or_else(|| Fail::Service("wpa_passphrase".into()))
}

/// One client socket. Replies and events must not share one, so events use a second, attached Ctrl.
struct Ctrl {
    s: UnixDatagram,
    path: String,
    attached: bool,
}

impl Ctrl {
    fn open() -> io::Result<Ctrl> {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = format!("/run/statusd-wpa-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let _ = fs::remove_file(&path);
        let c = Ctrl { s: UnixDatagram::bind(&path)?, path, attached: false };
        c.s.connect(SERVER)?;
        c.s.set_read_timeout(Some(Duration::from_secs(5)))?;
        Ok(c)
    }
    fn events() -> io::Result<Ctrl> {
        let mut c = Ctrl::open()?;
        c.ok("ATTACH")?;
        c.attached = true;
        c.s.set_read_timeout(Some(Duration::from_millis(300)))?;
        Ok(c)
    }
    fn recv(&self) -> io::Result<String> {
        let mut b = vec![0u8; 16384];
        let n = self.s.recv(&mut b)?;
        Ok(String::from_utf8_lossy(&b[..n]).into_owned())
    }
    fn ask(&self, cmd: &str) -> io::Result<String> {
        self.s.send(cmd.as_bytes())?;
        self.recv()
    }
    fn ok(&self, cmd: &str) -> io::Result<()> {
        let r = self.ask(cmd)?;
        let verb = cmd.split(' ').next().unwrap_or(""); // never the arguments: they can hold the key
        if r.trim() == "OK" { Ok(()) } else { Err(io::Error::other(format!("{verb}: {}", r.trim()))) }
    }
    /// The network id and name while connected.
    fn current(&self) -> io::Result<Option<(String, Vec<u8>)>> {
        let s = self.ask("STATUS")?;
        if field(&s, "wpa_state") != Some("COMPLETED") {
            return Ok(None);
        }
        Ok(field(&s, "id").zip(field(&s, "ssid")).map(|(i, n)| (i.into(), unescape(n))))
    }
    fn networks(&self) -> io::Result<Vec<(String, Vec<u8>)>> {
        Ok(self.ask("LIST_NETWORKS")?.lines().skip(1).filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?.to_string(), unescape(f.next()?)))
        }).collect())
    }
}

impl Drop for Ctrl {
    fn drop(&mut self) {
        if self.attached {
            let _ = self.s.send(b"DETACH");
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Wait until network `id` is up. Events only make a wrong password show sooner; the time limit decides.
fn wait_for(c: &Ctrl, ev: &Ctrl, id: &str) -> Result<(), Fail> {
    let start = Instant::now();
    let mut wrong = false;
    while start.elapsed() < JOIN {
        if c.current()?.is_some_and(|(i, _)| i == id) {
            return Ok(());
        }
        if let Ok(e) = ev.recv() {
            if e.contains(&format!("SSID-TEMP-DISABLED id={id} ")) && e.contains("WRONG_KEY") {
                return Err(Fail::WrongKey);
            }
            wrong |= e.contains("pre-shared key may be incorrect");
        }
    }
    Err(if wrong { Fail::WrongKey } else { Fail::Timeout })
}

/// Restart the DHCP client the way wifi-up.sh does; true when wlan0 has an address.
fn dhcp() -> bool {
    let pid = crate::rd(DHCP_PID);
    if !pid.is_empty() && crate::rd(&format!("/proc/{pid}/comm")) == "udhcpc" {
        let _ = Command::new("kill").arg(&pid).status();
        thread::sleep(Duration::from_millis(300));
    }
    // It stays in the background, so it must not hold a pipe of ours.
    let _ = Command::new("udhcpc").args(["-i", IF, "-s", DHCP_SCRIPT, "-p", DHCP_PID, "-b", "-t", "5", "-T", "3"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    crate::ip_of(IF) != "-"
}

/// Connect; if it fails, go back to the network that was in use. Saves a new network only when it worked.
pub fn connect(ssid: &[u8], sec: Sec, secret: Option<&str>) -> Result<(), Fail> {
    let psk = secret.map(|s| psk_of(ssid, s)).transpose()?;
    let (c, ev) = (Ctrl::open()?, Ctrl::events()?);
    let before = c.current()?;
    let old = c.networks()?.into_iter().find(|n| n.1 == ssid).map(|n| n.0);
    let temp = psk.is_some() || old.is_none();
    if temp && psk.is_none() && sec != Sec::Open {
        return Err(Fail::WrongKey);
    }
    let mut added = None;
    let mut readdress = false;
    let mut attempt = || -> Result<(), Fail> {
        let id = if temp {
            let id = c.ask("ADD_NETWORK")?.trim().to_string();
            if id.parse::<u32>().is_err() {
                return Err(Fail::Service(format!("ADD_NETWORK: {id}")));
            }
            added = Some(id.clone());
            c.ok(&format!("SET_NETWORK {id} ssid {}", hex(ssid)))?;
            match &psk {
                Some(p) => c.ok(&format!("SET_NETWORK {id} psk {p}"))?,
                None => c.ok(&format!("SET_NETWORK {id} key_mgmt NONE"))?,
            }
            id
        } else {
            old.clone().unwrap()
        };
        c.ok(&format!("SELECT_NETWORK {id}"))?;
        wait_for(&c, &ev, &id)?;
        readdress = true;
        if dhcp() { Ok(()) } else { Err(Fail::NoIp) }
    };
    let r = attempt();
    if r.is_ok() {
        c.ok("ENABLE_NETWORK all")?; // SELECT_NETWORK disabled the others
        if temp {
            if let Some(o) = &old {
                c.ok(&format!("REMOVE_NETWORK {o}"))?;
            }
            save(ssid, psk.as_deref())?;
        }
        return Ok(());
    }
    if let Some(id) = &added {
        let _ = c.ok(&format!("REMOVE_NETWORK {id}"));
    }
    if let Some((id, _)) = &before {
        let _ = c.ok(&format!("SELECT_NETWORK {id}"));
        let back = wait_for(&c, &ev, id).is_ok();
        let _ = c.ok("ENABLE_NETWORK all");
        if back && readdress {
            dhcp();
        }
    } else {
        let _ = c.ok("ENABLE_NETWORK all");
        let _ = c.ok("REASSOCIATE");
    }
    r
}

fn scan() -> io::Result<Vec<Net>> {
    let (c, ev) = (Ctrl::open()?, Ctrl::events()?);
    let r = c.ask("SCAN")?;
    let start = Instant::now();
    if r.trim() == "OK" || r.trim() == "FAIL-BUSY" {
        while start.elapsed() < SCAN {
            match ev.recv() {
                Ok(e) if e.contains("CTRL-EVENT-SCAN-RESULTS") || e.contains("CTRL-EVENT-SCAN-FAILED") => break,
                _ => {}
            }
        }
    }
    Ok(parse_scan(&c.ask("SCAN_RESULTS")?))
}

fn refresh(v: &mut View) {
    let r = Ctrl::open().and_then(|c| Ok((c.current()?, c.networks()?)));
    v.ready = r.is_ok();
    let (cur, saved) = r.unwrap_or_default();
    v.current = cur.map(|c| c.1);
    v.saved = saved.into_iter().map(|n| n.1).collect();
}

/// The worker. `send` returns false when nobody listens any more.
pub fn spawn(send: impl Fn(Event) -> bool + Send + 'static) -> Sender<Job> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut v = View::default();
        let mut leased: Option<Vec<u8>> = None; // the network our address belongs to
        loop {
            let old = v.clone();
            refresh(&mut v);
            if let Some(cur) = v.current.clone() {
                // wpa_supplicant moved to another saved network by itself: the address is not valid there
                if leased.as_ref().is_some_and(|l| *l != cur) {
                    dhcp();
                }
                leased = Some(cur);
            }
            if v != old && !send(Event::View(v.clone())) {
                return;
            }
            match rx.recv_timeout(IDLE) {
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(Job::Scan) => {
                    v.scanning = true;
                    send(Event::View(v.clone()));
                    match scan() {
                        Ok(n) => v.nets = n,
                        Err(e) => eprintln!("wifi scan: {e}"),
                    }
                    v.scanning = false;
                    refresh(&mut v);
                    send(Event::View(v.clone()));
                }
                Ok(Job::Connect { ssid, sec, secret }) => {
                    v.connecting = Some(ssid.clone());
                    send(Event::View(v.clone()));
                    let r = connect(&ssid, sec, secret.as_deref());
                    v.connecting = None;
                    refresh(&mut v);
                    if r.is_ok() {
                        leased = Some(ssid.clone());
                    }
                    send(Event::View(v.clone()));
                    send(Event::Done(ssid, r));
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_lines() {
        let s = "bssid / frequency / signal level / flags / ssid\n\
            a\t2412\t-70\t[WPA2-PSK-CCMP][ESS]\tNh\\xc3\\xa0 \\\"A\\\"\n\
            b\t2412\t-40\t[WPA2-PSK-CCMP][ESS]\tHome\nc\t5180\t-60\t[WPA2-PSK-CCMP][ESS]\tHome\n\
            d\t2412\t-50\t[WPS][ESS]\tCafe\ne\t2412\t-30\t[ESS]\t\nf\t2412\t-31\t[ESS]\t\\x00\\x00\n\
            g\t2412\t-55\t[WPA2-SAE-CCMP][ESS]\tw3\nh\t2412\t-56\t[WEP][ESS]\twep\ni\t2412\t-57\t[WPA2-EAP-CCMP][ESS]\teap\n\
            j\t2412\t-58\t[WPA2-PSK+SAE-CCMP][ESS]\tmix\n";
        let n = parse_scan(s);
        let got: Vec<(String, i32, Sec)> = n.into_iter().map(|n| (String::from_utf8(n.ssid).unwrap(), n.signal, n.sec)).collect();
        let e = |s: &str, d, x| (s.to_string(), d, x);
        assert_eq!(got, [e("Home", -40, Sec::Psk), e("Cafe", -50, Sec::Open), e("w3", -55, Sec::Unsupported),
            e("wep", -56, Sec::Unsupported), e("eap", -57, Sec::Unsupported), e("mix", -58, Sec::Psk), e("Nhà \"A\"", -70, Sec::Psk)]);
        assert_eq!(unescape("a\\\\b\\"), b"a\\b\\");
    }
    #[test]
    fn configuration() {
        let c = "ctrl_interface=/run/wpa_supplicant\nupdate_config=0\nnetwork={\n\tssid=\"Home\"\n\tpsk=aa\n}\n";
        let two = put_network(c, b"Cafe", None);
        assert_eq!(two, format!("{c}network={{\n\tssid=\"Cafe\"\n\tkey_mgmt=NONE\n}}\n"));
        assert_eq!(put_network(&two, b"Home", Some("bb")), two.replace("psk=aa", "psk=bb"));
        let odd = put_network(c, "Nhà\"".as_bytes(), Some("cc")); // not plain ASCII: written as hex
        assert!(odd.contains("\tssid=4e68c3a022\n"));
        assert_eq!(put_network(&odd, "Nhà\"".as_bytes(), Some("dd")), odd.replace("psk=cc", "psk=dd"));
    }
    #[test]
    fn keys() {
        // the example of IEEE 802.11i, annex H.4
        assert_eq!(psk_of(b"IEEE", "password").unwrap(), "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e");
        assert_eq!(psk_of(b"x", "short"), Err(Fail::WrongKey));
        assert!(good_secret(&"a".repeat(63)) && good_secret(&"a".repeat(64)) && !good_secret(&"z".repeat(64)));
    }
}
