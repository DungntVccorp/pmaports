#!/bin/sh
# Start the internal wifi at boot (called detached from /etc/local.d/lotus-wifi.start).
# The drivers are out-of-tree test builds, so this is guarded against boot loops:
#   - /etc/lotus-wifi.disable            : exists -> do nothing (kill switch)
#   - kernel.ok                          : "uname -v" of the kernel the modules were verified on;
#                                          another kernel build -> do nothing
#   - /var/lib/lotus-wifi/attempts       : starts that did not reach "stable" (a reset during or
#                                          within $STABLE s after the bring-up). 2 in a row ->
#                                          do nothing until the file is removed.
#   - $DELAY s wait before the first module, so sshd is up and the kill switch can still be set.
P=/opt/work/wifi/port
LOG=/opt/work/logs/wifi-autostart.log
ST=/var/lib/lotus-wifi
DELAY=${DELAY:-25}
STABLE=${STABLE:-180}
say() { echo "$(date '+%F %T') up=$(cut -d. -f1 /proc/uptime)s $*" >> $LOG; }
[ -e /etc/lotus-wifi.disable ] && { say "skip: /etc/lotus-wifi.disable"; exit 0; }
[ "$(uname -v)" = "$(cat $P/kernel.ok 2>/dev/null)" ] || { say "skip: kernel '$(uname -v)' is not the verified build (see $P/kernel.ok)"; exit 0; }
mkdir -p $ST
n=$(cat $ST/attempts 2>/dev/null); n=${n:-0}
[ "$n" -ge 2 ] && { say "skip: $n starts in a row did not survive; rm $ST/attempts to re-enable"; exit 0; }
echo $((n+1)) > $ST/attempts; sync
# a clean shutdown/reboot during the run is not a failed start
trap 'echo $n > $ST/attempts; sync; say "terminated by shutdown, attempt not counted"; exit 0' TERM INT
say "start (attempt $((n+1))), waiting ${DELAY}s"
sleep $DELAY & wait $!
[ -e /etc/lotus-wifi.disable ] && { say "skip: /etc/lotus-wifi.disable (set during the wait)"; echo $n > $ST/attempts; sync; exit 0; }
# harmless, but not enough: usb0 keeps its carrier with the cable out (verified 12-24); what makes
# wifi usable without the cable is the metric 700 on the usb0 default route (lotus-usbnet.start)
echo 1 > /proc/sys/net/ipv4/conf/usb0/ignore_routes_with_linkdown 2>/dev/null
if [ -e /sys/class/net/wlan0 ]; then
	say "wlan0 already there, modules not loaded again"; r=0
else
	sh $P/wifi-up.sh all >> $LOG 2>&1; r=$?
fi
say "modules rc=$r"
if [ $r = 0 ]; then
	sh $P/wifi-up.sh connect >> $LOG 2>&1; r=$?
	say "connect rc=$r $(cat /run/wlan0.dhcp 2>/dev/null)"
fi
sleep $STABLE & wait $!
echo 0 > $ST/attempts; sync
say "stable after ${STABLE}s, attempts reset (rc=$r)"
