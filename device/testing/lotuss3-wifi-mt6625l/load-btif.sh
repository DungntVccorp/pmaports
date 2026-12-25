#!/bin/sh
# Bind the BTIF port to the out-of-tree btif driver: mainline 8250 of_serial also matches
# "mediatek,mtk-btif" and takes the device at boot.
D=1100c000.btif
P=/sys/bus/platform
echo mtk_btif > $P/devices/$D/driver_override
if [ -e $P/drivers/of_serial/$D ]; then echo $D > $P/drivers/of_serial/unbind; fi
insmod /opt/work/wifi/port/btif/btif.ko
rc=$?
echo "insmod btif rc=$rc; driver: $(basename "$(readlink $P/devices/$D/driver 2>/dev/null)")"
[ "$(basename "$(readlink $P/devices/$D/driver 2>/dev/null)")" = mtk_btif ] || rc=2
exit $rc
