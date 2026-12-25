# Internal wifi of the VNPT Lotus S3 (MT6753 CONSYS + MT6625L)

Out-of-tree drivers for the r22 kernel of `linux-postmarketos-mediatek-mt6735`
(patches 0010 and 0011 there add the kernel options and device tree nodes).
Not a package: there is no APKBUILD, the modules are built and loaded by hand.

| Directory | Module | Purpose |
|---|---|---|
| `btif` | `btif.ko` | serial link to the connectivity core |
| `wmt` | `mtk_stp_wmt_soc.ko` | power-on, ROM patch download; `wmt/mt6735` is the new platform layer |
| `wlan` | `wlan_gen2.ko` | cfg80211 wifi driver |
| `wmtup` | `wmt_up.ko` | bring-up step, powers the core on before wlan is loaded |
| `probe` | `consys_probe.ko` | debug: reads the chip ID only |
| `modfix` | `modfix.ko` | debug: frees a module whose init oopsed |

The sources come from frank-w/BPI-Router-Linux, branch `6.18-mt6625l` (GPL-2.0,
see `COPYING`).

## Paths

Makefiles and scripts use fixed paths: this directory must be
`/opt/work/wifi/port`, the prepared kernel tree `/opt/work/kernel-src/k2`
(configured with the running kernel's `/proc/config.gz`), logs go to
`/opt/work/logs`.

## Not included

- Firmware, from the stock system partition, in `/lib/firmware/mediatek/mt6735/`:
  `ROMv2_lm_patch_1_0_hdr.bin`, `ROMv2_lm_patch_1_1_hdr.bin`,
  `WIFI_RAM_CODE_6735`, `WMT_SOC.cfg`
- NVRAM (MAC address, tx power), from the device's own nvdata partition, in
  `/etc/firmware/nvram/WIFI`
- `/etc/wpa_supplicant/wpa_supplicant.conf`

## Build and start

    sh build-mod.sh btif wmt wmtup wlan   # in this order
    sh wifi-up.sh all                     # load everything, wlan0 up
    sh wifi-up.sh connect                 # wpa_supplicant + DHCP

For autostart, install `lotus-wifi.start` in `/etc/local.d/` and write the
output of `uname -v` to `kernel.ok` once the modules work on that kernel.
`touch /etc/lotus-wifi.disable` turns autostart off.

## Status (2026-12-25)

Works on r22: scan, WPA2, DHCP, about 28 Mbit/s on 2.4 GHz, autostart at boot,
11 hours on one association without errors.

5 GHz does not work on the phone: next to a 5 GHz access point it is received at
-93 dBm or not at all, although the chip and the stock NVRAM report support. No
antenna or a wrong RF setup; not resolved.

Not tested: suspend, unloading the modules, Bluetooth, GPS, FM.
