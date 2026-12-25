# Out-of-tree build of the MediaTek BTIF driver (from frank-w/BPI-Router-Linux 6.18-mt6625l) for the Lotus S3
ccflags-y += -I$(src)/inc -I$(src)/plat_inc -I$(src)/mt-plat -DCONFIG_MTK_BTIF
obj-m += btif.o
btif-objs := mtk_btif.o mtk_btif_exp.o btif_dma_plat.o btif_plat.o
