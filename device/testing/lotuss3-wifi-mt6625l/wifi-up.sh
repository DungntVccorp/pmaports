#!/bin/sh
# Bring-up stages for the Lotus S3 internal wifi on kernel r22. One stage per call, each marked in
# /dev/kmsg ("LOAD wifi ...") and /opt/work/logs/load.log so a hang can be located after a reset.
# Every stage exits non-zero when it failed.
#   wifi-up.sh btif   bind + load the BTIF driver
#   wifi-up.sh wmt    load the WMT/STP core (exports only, nothing runs)
#   wifi-up.sh init   WMT init only (platform probe, EMI map), no chip power
#   wifi-up.sh pwr    BTIF transport + loopback function on: chip power on + ROM patch download
#   wifi-up.sh wlan   cfg80211 + wlan_gen2, wifi function on, wlan0
#   wifi-up.sh all    the stages above in order, stopping at the first failure, then wlan0 up.
#                     The stages were verified one by one on r22 (2026-12-24); "all" itself has
#                     not been run yet.
#   wifi-up.sh connect  wpa_supplicant (/etc/wpa_supplicant/wpa_supplicant.conf) + DHCP (udhcpc-wlan.sh);
#                     the commands were run by hand on 2026-12-24, the stage itself not yet
#   wifi-up.sh log    show the kernel log since the last stage marker
P=/opt/work/wifi/port
L=/opt/work/logs/load.log
mark() { echo "$(date +%T) wifi $1" >> $L; echo "LOAD wifi $1" > /dev/kmsg; sync; }
r=0
case "$1" in
btif) mark "btif"; sh $P/load-btif.sh; r=$? ;;
wmt)  mark "wmt insmod"; insmod $P/wmt/mtk_stp_wmt_soc.ko; r=$? ;;
init) mark "init (wmt_up func_on=0)"; insmod $P/wmtup/wmt_up.ko func_on=0 deinit=0; r=$?
      [ $r = 0 ] && rmmod wmt_up
      [ $r = 0 ] && [ ! -e /dev/stpwmt ] && r=2 ;;
pwr)  mark "pwr (wmt_up: hif + LPBK on)"; insmod $P/wmtup/wmt_up.ko deinit=0; r=$?
      # the module loads even when the function-on failed: look at its last message
      [ $r = 0 ] && ! dmesg | grep "wmt_up: func on LPBK" | tail -1 | grep -q "LPBK OK" && r=2 ;;
wlan) mark "wlan"; modprobe cfg80211; insmod $P/wlan/wlan_gen2.ko; r=$?
      [ $r = 0 ] && [ ! -e /sys/class/net/wlan0 ] && r=2 ;;
all)  for s in btif wmt init pwr wlan; do
          sh $0 $s || { echo "stage $s FAILED, stopping"; exit 1; }
          sleep 1
      done
      ip link set wlan0 up; r=$?; ip link show wlan0 | head -1 ;;
connect) mark "connect (wpa_supplicant + dhcp)"
      pgrep -x wpa_supplicant >/dev/null || (setsid nohup wpa_supplicant -t -i wlan0 -D nl80211 -c /etc/wpa_supplicant/wpa_supplicant.conf -P /run/wpa_supplicant.pid > /run/wpa_supplicant.log 2>&1 &)
      i=0; until wpa_cli -p /run/wpa_supplicant -i wlan0 status 2>/dev/null | grep -q "wpa_state=COMPLETED" || [ $i -ge 30 ]; do sleep 1; i=$((i+1)); done
      # the DHCP client is started in any case: wpa_supplicant keeps trying and may associate later
          [ -f /run/udhcpc.wlan0.pid ] && kill $(cat /run/udhcpc.wlan0.pid) 2>/dev/null
          udhcpc -i wlan0 -s $P/udhcpc-wlan.sh -p /run/udhcpc.wlan0.pid -b -t 5 -T 3; r=$?; cat /run/wlan0.dhcp 2>/dev/null
      [ $i -ge 30 ] && { echo "not associated after 30 s (wpa_supplicant keeps trying)"; r=2; } ;;
log)  dmesg | awk '/LOAD wifi/{buf=""} {buf=buf $0 "\n"} END{printf "%s", buf}' | cut -c1-220; exit 0 ;;
*) echo "usage: $0 btif|wmt|init|pwr|wlan|all|connect|log"; exit 1 ;;
esac
echo "$1 rc=$r"
echo "$(date +%T) wifi $1 returned rc=$r" >> $L; sync
exit $r
