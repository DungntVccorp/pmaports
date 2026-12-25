// SPDX-License-Identifier: GPL-2.0
/*
 * Bring-up probe for the MT6753 CONSYS (wifi/bt/gps/fm core + MT6625L RF) on the VNPT Lotus S3.
 * Follows the vendor power-on order (mtk_wcn_consys_hw_reg_ctrl, mt6735.c): VCN18, VCN28, MCU reset
 * asserted, conn power domain on, read the chip id at 0x18070008, release the MCU reset and watch
 * the MCU program counter. cycle=1 also powers the conn domain off and on again first.
 * Nothing is kept across a reboot; rmmod turns the two regulators off again.
 */
#include <linux/delay.h>
#include <linux/err.h>
#include <linux/io.h>
#include <linux/module.h>
#include <linux/regulator/consumer.h>

static bool cycle;
module_param(cycle, bool, 0444);
static bool hold;		/* leave the MCU in reset at the end */
module_param(hold, bool, 0444);
static bool noreg;		/* do not touch the regulators */
module_param(noreg, bool, 0444);

#define SPM_CONN_PWR_CON	0x280
#define SPM_PWR_STATUS		0x60c
#define SPM_PWR_STATUS_2ND	0x610
#define INFRA_PROT_EN		0x220
#define INFRA_PROT_STA1		0x228
#define PROT_MASK		(BIT(2) | BIT(8))
#define RGU_SWSYSRST		0x18
#define RGU_KEY			(0x88U << 24)
#define RGU_CONN_MCU		BIT(12)

static void __iomem *spm, *infra, *rgu, *conn;
static struct regulator *vcn18, *vcn28;

static int wait_bits(void __iomem *reg, u32 mask, u32 want, const char *what)
{
	int i;

	for (i = 0; i < 2000; i++) {
		if ((readl(reg) & mask) == want)
			return 0;
		udelay(10);
	}
	pr_err("consys: timeout waiting for %s (reg=%08x)\n", what, readl(reg));
	return -ETIMEDOUT;
}

static void mcu_reset(bool assert)
{
	u32 v = readl(rgu + RGU_SWSYSRST) & 0x00ffffff;

	v = assert ? (v | RGU_CONN_MCU) : (v & ~RGU_CONN_MCU);
	writel(v | RGU_KEY, rgu + RGU_SWSYSRST);
	pr_info("consys: mcu reset %s, SWSYSRST=%08x\n", assert ? "asserted" : "released",
		readl(rgu + RGU_SWSYSRST));
}

static int conn_power(bool on)
{
	void __iomem *c = spm + SPM_CONN_PWR_CON;
	int ret;

	if (!on) {
		writel(readl(infra + INFRA_PROT_EN) | PROT_MASK, infra + INFRA_PROT_EN);
		wait_bits(infra + INFRA_PROT_STA1, PROT_MASK, PROT_MASK, "bus protect on");
		writel(readl(c) | BIT(1), c);		/* iso */
		writel(readl(c) & ~BIT(0), c);		/* reset */
		writel(readl(c) | BIT(4), c);		/* clock off */
		udelay(1);
		writel(readl(c) & ~(BIT(2) | BIT(3)), c);	/* power off */
		pr_info("consys: conn off, PWR_CON=%08x STA=%08x\n", readl(c), readl(spm + SPM_PWR_STATUS));
		return 0;
	}
	writel(readl(c) | BIT(2), c);
	ret = wait_bits(spm + SPM_PWR_STATUS, BIT(1), BIT(1), "pwr ack");
	if (ret)
		return ret;
	writel(readl(c) | BIT(3), c);
	writel(readl(c) & ~BIT(4), c);
	udelay(1);
	ret = wait_bits(spm + SPM_PWR_STATUS_2ND, BIT(1), BIT(1), "pwr ack 2nd");
	if (ret)
		return ret;
	writel(readl(c) & ~BIT(1), c);
	writel(readl(c) | BIT(0), c);
	writel(readl(infra + INFRA_PROT_EN) & ~PROT_MASK, infra + INFRA_PROT_EN);
	ret = wait_bits(infra + INFRA_PROT_STA1, PROT_MASK, 0, "bus protect off");
	pr_info("consys: conn on, PWR_CON=%08x STA=%08x PROT=%08x\n", readl(c),
		readl(spm + SPM_PWR_STATUS), readl(infra + INFRA_PROT_STA1));
	return ret;
}

static int reg_on(struct regulator **r, const char *name, int uv)
{
	int ret;

	*r = regulator_get(NULL, name);
	if (IS_ERR(*r)) {
		ret = PTR_ERR(*r);
		*r = NULL;
		pr_err("consys: no regulator %s: %d\n", name, ret);
		return ret;
	}
	ret = regulator_set_voltage(*r, uv, uv);
	ret = ret ?: regulator_enable(*r);
	pr_info("consys: %s on ret=%d, %d uV\n", name, ret, regulator_get_voltage(*r));
	if (ret) {
		regulator_put(*r);
		*r = NULL;
	}
	return ret;
}

static void reg_off(struct regulator **r)
{
	if (*r) {
		regulator_disable(*r);
		regulator_put(*r);
		*r = NULL;
	}
}

static int __init consys_probe_init(void)
{
	u32 id = 0;
	int i, ret = -ENOMEM;

	spm = ioremap(0x10006000, 0x1000);
	infra = ioremap(0x10000000, 0x1000);
	rgu = ioremap(0x10212000, 0x100);
	conn = ioremap(0x18070000, 0x200);
	if (!spm || !infra || !rgu || !conn)
		goto unmap;

	pr_info("consys: start cycle=%d hold=%d noreg=%d PWR_CON=%08x STA=%08x PROT_EN=%08x SWSYSRST=%08x id=%08x\n",
		cycle, hold, noreg, readl(spm + SPM_CONN_PWR_CON), readl(spm + SPM_PWR_STATUS),
		readl(infra + INFRA_PROT_EN), readl(rgu + RGU_SWSYSRST), readl(conn + 8));

	if (!noreg) {
		ret = reg_on(&vcn18, "vcn18", 1800000);
		if (ret)
			goto unmap;
		udelay(150);
		ret = reg_on(&vcn28, "vcn28", 2800000);
		if (ret)
			goto regs;
	}
	mcu_reset(true);
	if (cycle) {
		pr_info("consys: power cycle\n");
		conn_power(false);
		msleep(10);
		ret = conn_power(true);
		if (ret)
			goto regs;
	}
	udelay(10);
	for (i = 0; i < 10; i++) {
		id = readl(conn + 8);
		pr_info("consys: chip id read %d = %08x\n", i, id);
		if (id == 0x321 || id == 0x335 || id == 0x337)
			break;
		msleep(20);
	}
	pr_info("consys: regs 000=%08x 004=%08x 008=%08x 00c=%08x 110=%08x 114=%08x 160=%08x\n",
		readl(conn), readl(conn + 4), readl(conn + 8), readl(conn + 0xc),
		readl(conn + 0x110), readl(conn + 0x114), readl(conn + 0x160));
	if (!hold) {
		mcu_reset(false);
		for (i = 0; i < 6; i++) {
			msleep(20);
			pr_info("consys: mcu pc %d = %08x\n", i, readl(conn + 0x160));
		}
	}
	pr_info("consys: done, chip id %08x\n", id);
	return 0;

regs:
	reg_off(&vcn28);
	reg_off(&vcn18);
unmap:
	if (conn) iounmap(conn);
	if (rgu) iounmap(rgu);
	if (infra) iounmap(infra);
	if (spm) iounmap(spm);
	return ret;
}

static void __exit consys_probe_exit(void)
{
	pr_info("consys: exit, id=%08x pc=%08x\n", readl(conn + 8), readl(conn + 0x160));
	reg_off(&vcn28);
	reg_off(&vcn18);
	iounmap(conn); iounmap(rgu); iounmap(infra); iounmap(spm);
}

module_init(consys_probe_init);
module_exit(consys_probe_exit);
MODULE_DESCRIPTION("VNPT Lotus S3 CONSYS power-on probe");
MODULE_LICENSE("GPL");
