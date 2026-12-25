# Out-of-tree trial build of the MediaTek WMT/STP core (frank-w/BPI-Router-Linux 6.18-mt6625l), mt6735 platform layer (wmt/mt6735, from mt7623 + vendor MT6735 sequence)
P := mt6735
B := /opt/work/wifi/port/btif
ccflags-y += -DDEBUG -I$(src)/linux/include -I$(src)/linux/pri/include -I$(src)/core/include -I$(src)/include \
	-I$(src)/common_detect -I$(B)/inc -I$(B)/mt-plat -I$(src)/$(P)/include \
	-DCONFIG_MTK_WCN_ARM64 -DMTK_WCN_REMOVE_KERNEL_MODULE -DMTK_WCN_WMT_STP_EXP_SYMBOL_ABSTRACT \
	-DWMT_CREATE_NODE_DYNAMIC=1 -DMTK_BT_HCI=1 -DCFG_TC1_FEATURE=0 -DWMT_IDC_SUPPORT=0 \
	-DCONFIG_MTK_COMBO_CHIP_CONSYS_7623 -DCONFIG_MTK_COMBO -DCONFIG_MTK_BTIF
obj-m += mtk_stp_wmt_soc.o
mtk_stp_wmt_soc-objs := core/wmt_core.o core/wmt_ctrl.o core/wmt_func.o core/wmt_ic_soc.o core/wmt_lib.o core/wmt_conf.o \
	core/btm_core.o core/dbg_core.o core/psm_core.o core/stp_core.o core/wmt_stp_exp.o core/mtk_wcn_stub_alps.o \
	linux/pri/stp_btif.o linux/pri/stp_dbg.o linux/pri/stp_exp.o linux/pri/wmt_dev.o linux/pri/wmt_exp.o \
	linux/pub/osal.o linux/pub/bgw_desense.o linux/pub/wmt_idc.o \
	$(P)/wmt_plat_alps.o $(P)/mtk_wcn_consys_hw.o
