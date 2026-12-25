// SPDX-License-Identifier: GPL-2.0
/*
 * Bring-up step for the MT6735 connectivity core, before the wlan driver is involved:
 * init WMT, select the BTIF transport and switch the WMT loopback function on. That powers
 * the core on, downloads the ROM patches over BTIF and starts the STP link.
 * func_on=0 stops after the WMT init (platform probe, EMI map). rmmod switches the function off.
 */
#include <linux/module.h>
#include <linux/kernel.h>
#include "osal_typedef.h"
#include "wmt_exp.h"

extern INT32 mtk_wcn_wmt_set_btif_hif(void);
extern void mtk_wcn_soc_common_drv_exit(void);

static bool func_on = true;
module_param(func_on, bool, 0444);
static bool is_on;
/* undo the WMT init on rmmod, so that mtk_stp_wmt_soc can be unloaded */
static bool deinit = true;
module_param(deinit, bool, 0644);

static int __init wmt_up_init(void)
{
	int ret;

	pr_info("wmt_up: common drv init\n");
	ret = mtk_wcn_soc_common_drv_init();
	pr_info("wmt_up: common drv init ret=%d\n", ret);
	if (ret || !func_on)
		return ret;
	ret = mtk_wcn_wmt_set_btif_hif();
	pr_info("wmt_up: set btif hif ret=%d\n", ret);
	if (ret)
		return ret;
	pr_info("wmt_up: func on LPBK\n");
	is_on = mtk_wcn_wmt_func_on(WMTDRV_TYPE_LPBK) != MTK_WCN_BOOL_FALSE;
	pr_info("wmt_up: func on LPBK %s\n", is_on ? "OK" : "FAILED");
	return 0;
}

static void __exit wmt_up_exit(void)
{
	if (is_on)
		pr_info("wmt_up: func off LPBK ret=%d\n", mtk_wcn_wmt_func_off(WMTDRV_TYPE_LPBK));
	if (deinit) {
		mtk_wcn_soc_common_drv_exit();
		pr_info("wmt_up: WMT deinitialised\n");
	}
}

module_init(wmt_up_init);
module_exit(wmt_up_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("MT6735 connectivity bring-up step: WMT init + loopback function on");
