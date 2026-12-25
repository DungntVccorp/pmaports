#!/bin/sh
# udhcpc script for wlan0. /etc/resolv.conf gets the DNS servers of the network, if it names any
# (the settings page of statusd can connect to networks other than the home LAN).
# wlan0 gets its normal address with the LAN subnet route, so the phone is reachable over wifi
# at its DHCP address whether the USB cable is in or not (the user connects over wifi, 12-24).
# Side effect while the cable is in: the phone is also on usb0 with a LAN address in the same subnet
# (/etc/local.d/lotus-usbnet.start) and the kernel has no policy routing, so replies of sessions
# to that address and DNS leave over wifi while wifi is associated. ignore_routes_with_linkdown makes
# them fall back to usb0 when wlan0 loses its carrier. Rescue path that never depends on wifi:
# ssh to 172.16.43.1 from the USB host.
# The wifi default route (metric 600) is preferred over the usb0 one (metric 700, set in
# lotus-usbnet.start): usb0 keeps carrier=1 with the cable out (verified 12-24), so its route can
# never be allowed to win. With ignore_routes_with_linkdown on wlan0, usb0 takes over when wifi drops.

case "$1" in
deconfig) ip addr flush dev $interface; ip link set $interface up ;;
bound|renew)
	ev=$1; set -- $router; gw=$1
	echo 1 > /proc/sys/net/ipv4/conf/$interface/ignore_routes_with_linkdown 2>/dev/null
	ip addr flush dev $interface
	ip addr add $ip/${mask:-24} dev $interface
	[ -n "$gw" ] && ip route add default via $gw dev $interface metric 600
	[ -n "$dns" ] && for d in $dns; do echo "nameserver $d"; done > /etc/resolv.conf
	echo "$(date +%T) $ev ip=$ip/${mask} gw=$gw lease=$lease" > /run/wlan0.dhcp ;;
esac
exit 0
