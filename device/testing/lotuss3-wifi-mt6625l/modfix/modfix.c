// SPDX-License-Identifier: GPL-2.0
/*
 * Recover from an oops inside another module's init function without a reboot. Such a module
 * stays in state "coming" for ever: it cannot be removed and its name and exports block a
 * fixed build. This marks it live with a no-op exit function and drops the init reference, so
 * a plain rmmod frees it. Optionally unregisters a platform driver its init had registered.
 * Usage: insmod modfix.ko name=btif head=0x<addr of "modules" in kallsyms> [drv=0x<platform_driver>]
 *        rmmod <name>; rmmod modfix
 */
#include <linux/module.h>
#include <linux/platform_device.h>
#include <linux/rculist.h>

static char *name = "";
module_param(name, charp, 0444);
static unsigned long head;
module_param(head, ulong, 0444);
static unsigned long drv;
module_param(drv, ulong, 0444);

static void modfix_noop_exit(void)
{
	pr_info("modfix: stand-in exit called\n");
}

static int __init modfix_init(void)
{
	struct module *m, *found = NULL;

	if (!head || !name[0])
		return -EINVAL;
	rcu_read_lock();
	list_for_each_entry_rcu(m, &THIS_MODULE->list, list) {
		if (&m->list == (struct list_head *)head)
			continue;	/* the list head itself, not a module */
		if (!strcmp(m->name, name)) {
			found = m;
			break;
		}
	}
	rcu_read_unlock();
	if (!found) {
		pr_err("modfix: module %s not found\n", name);
		return -ENOENT;
	}
	pr_info("modfix: %s state=%d refcnt=%d\n", found->name, found->state, module_refcount(found));
	if (found->state != MODULE_STATE_COMING) {
		pr_err("modfix: %s is not stuck in its init\n", name);
		return -EINVAL;
	}
	if (drv) {
		platform_driver_unregister((struct platform_driver *)drv);
		pr_info("modfix: platform driver unregistered\n");
	}
	found->exit = modfix_noop_exit;
	found->state = MODULE_STATE_LIVE;
	module_put(found);
	pr_info("modfix: %s marked live, refcnt=%d; rmmod it now, then rmmod modfix\n", found->name,
		module_refcount(found));
	return 0;
}

static void __exit modfix_exit(void)
{
}

module_init(modfix_init);
module_exit(modfix_exit);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Free a module whose init function oopsed");
