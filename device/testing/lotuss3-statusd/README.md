# statusd: status page and wifi settings on the Lotus S3 screen

Draws into fb0: time, network, CPU, RAM, disk, battery. The gear at the top right
opens Settings > Wi-Fi: scan, type a password on the on-screen keyboard, connect.
If a network does not work, it returns to the previous one; a new network is saved
only after it worked, with the password stored as a hash.

Port of Orchard's `examples/n61-home-server/statusd` (commit 55753d6,
GPL-2.0-or-later). `src/ui.rs` has the pages, `src/wifi.rs` talks to
wpa_supplicant, `src/touch.rs` reads the touch screen.

Not a package. Build on the phone and install by hand:

    cargo build --release
    install -m755 target/release/statusd /usr/local/sbin/statusd
    install -m755 statusd.initd /etc/init.d/statusd

It needs the Inter font (`/usr/share/fonts/inter/InterVariable.ttf`; without it
there is no gear), the scripts of `../lotuss3-wifi-mt6625l` in
`/opt/work/wifi/port`, and `/usr/local/bin/display` (`on|off` for the backlight,
not included here).

From a shell: `statusd --connect SSID`, with the password on stdin.

Not supported: hidden networks, WPA3-only, enterprise, removing a network.
Tested with injected touches and one network; not yet with a second one.
