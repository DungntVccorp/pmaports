#!/bin/sh
# usage: build-mod.sh DIR...  : build port/DIR against the r22 tree k2, detached-safe; marker port/DIR-k2.done
P=/opt/work/wifi/port
cd /opt/work/kernel-src/k2 || exit 1
for m in "$@"; do
  rm -f $P/$m-k2.done
  make -k -j4 ARCH=arm64 LLVM=1 HOSTLDFLAGS=-fuse-ld=lld KBUILD_MODPOST_WARN=1 M=$(case $m in /*) echo $m;; *) echo $P/$m;; esac) modules > $P/$m-k2-build.log 2>&1
  echo "exit=$? errors=$(grep -c 'error:' $P/$m-k2-build.log)" > $P/$m-k2.done
done
sync
