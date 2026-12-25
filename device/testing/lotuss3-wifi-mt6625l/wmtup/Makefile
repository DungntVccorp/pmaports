W := /opt/work/wifi/port/wmt
ccflags-y += -I/opt/work/wifi/port/btif/mt-plat -I$(W)/linux/include -I$(W)/include -I$(W)/core/include -DCONFIG_MTK_WCN_ARM64 \
	-DMTK_WCN_REMOVE_KERNEL_MODULE -DMTK_WCN_WMT_STP_EXP_SYMBOL_ABSTRACT
obj-m += wmt_up.o
