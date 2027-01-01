// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MECHREVO XxHP45xx-B2 adaptation of Linux v7.0
 * drivers/platform/x86/uniwill/uniwill-acpi.c
 * Copyright (C) 2025 Armin Wolf <W_Armin@gmx.de>
 * Local adaptation adds telemetry and separately gated controls.
 */
#include <linux/acpi.h>
#include <linux/delay.h>
#include <linux/dmi.h>
#include <linux/hwmon.h>
#include <linux/jiffies.h>
#include <linux/leds.h>
#include <linux/module.h>
#include <linux/power_supply.h>
#include <linux/mutex.h>
#include <linux/platform_device.h>
#include <linux/wmi.h>
#include <linux/workqueue.h>
#include "decode.h"

static bool charge_control;
module_param(charge_control, bool, 0444);
MODULE_PARM_DESC(charge_control, "Enable the experimental charge threshold control");

static bool profile_control;
module_param(profile_control, bool, 0444);
MODULE_PARM_DESC(profile_control, "Enable experimental firmware profile bits");
static bool wmi_monitor;
module_param(wmi_monitor, bool, 0444);
MODULE_PARM_DESC(wmi_monitor, "Enable passive OEM WMI event monitoring");
static bool fan_test;
module_param(fan_test, bool, 0444);
MODULE_PARM_DESC(fan_test, "Enable bounded fan boost diagnostics");
static bool keyboard_control;
module_param(keyboard_control, bool, 0444);
MODULE_PARM_DESC(keyboard_control, "Enable keyboard backlight brightness control");
static bool rgb_control;
module_param(rgb_control, bool, 0444);
MODULE_PARM_DESC(rgb_control, "Enable static keyboard color control");
static bool rgb_effect_control;
module_param(rgb_effect_control, bool, 0444);
MODULE_PARM_DESC(rgb_effect_control, "Enable verified single-zone keyboard effects");
static bool camera_control;
module_param(camera_control, bool, 0444);
MODULE_PARM_DESC(camera_control, "Enable this board's ACPI webcam power switch");
static bool fn_lock_control;
module_param(fn_lock_control, bool, 0444);
MODULE_PARM_DESC(fn_lock_control, "Enable experimental Fn Lock control on the matched board");
static bool jl_wmi_registered;

#define JL_FN_LOCK_REG 0x74e

#define JL_EC_PATH "\\_SB.PCI0.SBRG.EC0"
#define JL_WEBC JL_EC_PATH ".WEBC"
#define JL_CAMERA_OFF JL_EC_PATH "._Q91"
#define JL_CAMERA_ON JL_EC_PATH "._Q92"

static const char * const jl_modes[] = {"office", "balanced", "turbo", "custom"};

enum jl_item { CPU_TEMP, GPU_TEMP, FAN1, FAN2, MODE, LIMIT, NITEM };
struct jl_data {
	acpi_handle handle;
	struct mutex lock;
	struct led_classdev kbd_led;
	struct delayed_work kbd_event_work;
	bool valid[NITEM];
	unsigned long stamp[NITEM];
	int values[NITEM];
	int fan_base[2], fan_peak[2];
	bool fan_test_done, fan_bit_restored;
	int effect_mode, effect_color[3];
};

static bool jl_matches(void)
{
	return dmi_match(DMI_SYS_VENDOR, "MECHREVO") &&
	       dmi_match(DMI_PRODUCT_NAME, "JIAOLONG Series") &&
	       dmi_match(DMI_PRODUCT_FAMILY, "HPT_FP8") &&
	       dmi_match(DMI_BOARD_NAME, "JIAOLONG Series-XxHP45xx-B2") &&
	       dmi_match(DMI_BIOS_VERSION, "N.1.10MRO17") &&
	       dmi_match(DMI_EC_FIRMWARE_RELEASE, "1.33");
}

/*
 * Uniwill 10.48.11.331 targets INOU0000 and calls ECRR with one integer.
 * Use the firmware's byte result only when it passes local validation.
 */
static int jl_byte(struct jl_data *data, unsigned int reg)
{
	union acpi_object arg = { .integer = { .type = ACPI_TYPE_INTEGER, .value = reg } };
	struct acpi_object_list args = { .count = 1, .pointer = &arg };
	unsigned long long result;
	acpi_status status;

	if (!jl_readable_register(reg))
		return -EINVAL;
	status = acpi_evaluate_integer(data->handle, "ECRR", &args, &result);
	usleep_range(6000, 12000);
	if (ACPI_FAILURE(status))
		return -EIO;
	if (!jl_valid_ec_byte(result))
		return -ENODATA;
	return result;
}

static int jl_sample(struct jl_data *d, enum jl_item item)
{
	int a, b, c;
	unsigned int reg;

	switch (item) {
	case CPU_TEMP:
	case GPU_TEMP:
		a = jl_byte(d, item == CPU_TEMP ? 0x43e : 0x44f);
		return a > 0 && a <= 120 ? a * 1000 : -ENODATA;
	case FAN1:
	case FAN2:
		reg = item == FAN1 ? 0x464 : 0x46c;
		a = jl_byte(d, reg);
		if (a < 0 || a > 46)
			return -ENODATA;
		b = jl_byte(d, reg + 1);
		if (b < 0)
			return -ENODATA;
		c = jl_byte(d, reg);
		return jl_rpm(a, b, c);
	case MODE:
		a = jl_byte(d, 0x727);
		if (a < 0)
			return -ENODATA;
		b = jl_byte(d, 0x751);
		return jl_mode(a, b);
	case LIMIT:
		return jl_limit(jl_byte(d, 0x7b9));
	default:
		return -EINVAL;
	}
}

static int jl_get(struct device *dev, enum jl_item item)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int result;
	unsigned long ttl = item == MODE ? msecs_to_jiffies(250) : 2 * HZ;

	if (item >= NITEM)
		return -EINVAL;
	mutex_lock(&d->lock);
	if (!d->valid[item] || time_after_eq(jiffies, d->stamp[item] + ttl)) {
		d->values[item] = jl_sample(d, item);
		d->valid[item] = true;
		d->stamp[item] = jiffies;
	}
	result = d->values[item];
	mutex_unlock(&d->lock);
	return result < 0 ? -ENODATA : result;
}

static ssize_t charge_limit_hint_show(struct device *dev,
				      struct device_attribute *attr, char *buf)
{
	int n = jl_get(dev, LIMIT);

	return n < 0 ? n : sysfs_emit(buf, "%d\n", n);
}
static DEVICE_ATTR_RO(charge_limit_hint);

/*
 * CGLM (bits 6:0) is checked by BAT0._BST on this board.
 * Keep the override isolated from telemetry and preserve bit 7.
 */
static int jl_write(struct jl_data *data, unsigned int reg, unsigned int value)
{
	union acpi_object objects[] = {
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = reg } },
		{ .integer = { .type = ACPI_TYPE_INTEGER, .value = value } },
	};
	struct acpi_object_list args = { .count = ARRAY_SIZE(objects), .pointer = objects };
	acpi_status status;

	if ((reg != JL_FN_LOCK_REG || !fn_lock_control) &&
	    reg != 0x7b9 && reg != 0x751 && (reg != 0x78c || !keyboard_control) &&
	    (!keyboard_control || !rgb_control ||
	     (reg != 0x767 && (reg < 0x769 || reg > 0x76b) &&
	      (reg != 0x7c5 || !rgb_effect_control))))
		return -EINVAL;
	status = acpi_evaluate_object(data->handle, "ECRW", &args, NULL);
	usleep_range(6000, 12000);
	return ACPI_FAILURE(status) ? -EIO : 0;
}

static ssize_t charge_threshold_show(struct device *dev,
				     struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int value;

	mutex_lock(&d->lock);
	value = jl_byte(d, 0x7b9);
	mutex_unlock(&d->lock);
	if (value < 0)
		return value;
	value &= 0x7f;
	return value <= 100 ? sysfs_emit(buf, "%d\n", value) : -ENODATA;
}

static ssize_t charge_threshold_store(struct device *dev,
				      struct device_attribute *attr,
				      const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	unsigned int target;
	int initial, result, current_value;

	if (!charge_control)
		return -EOPNOTSUPP;
	if (kstrtouint(buf, 10, &target) || target > 100 || (target && target < 50))
		return -EINVAL;

	mutex_lock(&d->lock);
	initial = jl_byte(d, 0x7b9);
	result = initial < 0 ? initial : 0;
	if (result)
		goto out;
	if ((initial & 0x7f) > 100 || ((initial & 0x7f) && (initial & 0x7f) < 50)) {
		result = -ENODATA;
		goto out;
	}
	if ((initial & 0x7f) == target)
		goto out;

	result = jl_write(d, 0x7b9, (initial & 0x80) | target);
	current_value = jl_byte(d, 0x7b9);
	if (result || current_value < 0 || (current_value & 0x7f) != target) {
		if (current_value < 0 || (current_value & 0x7f) != (initial & 0x7f)) {
			int restore = jl_write(d, 0x7b9, current_value < 0 ? initial :
						     (current_value & 0x80) | (initial & 0x7f));
			int restored = jl_byte(d, 0x7b9);

			if (restore || restored < 0 || (restored & 0x7f) != (initial & 0x7f))
				dev_err(dev, "could not confirm charge threshold restoration\n");
		}
		result = -EIO;
	}
	d->valid[LIMIT] = false;
out:
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(charge_threshold);

static ssize_t firmware_mode_show(struct device *dev,
				 struct device_attribute *attr, char *buf)
{
	int n = jl_get(dev, MODE);

	if (n < 0 || n >= ARRAY_SIZE(jl_modes))
		return -ENODATA;
	return sysfs_emit(buf, "%s\n", jl_modes[n]);
}
static ssize_t firmware_mode_store(struct device *dev,
				   struct device_attribute *attr,
				   const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int requested, custom, initial, target, actual, custom_after, restore, restored;
	int result = 0;

	if (!profile_control)
		return -EOPNOTSUPP;
	requested = sysfs_match_string(jl_modes, buf);
	if (requested < 0 || requested > 2)
		return -EINVAL;

	mutex_lock(&d->lock);
	custom = jl_byte(d, 0x727);
	initial = jl_byte(d, 0x751);
	target = jl_mode_target(custom, initial, requested);
	if (target < 0) {
		result = -ENODATA;
		goto out;
	}
	if (target == initial)
		goto out;

	result = jl_write(d, 0x751, target);
	actual = jl_byte(d, 0x751);
	custom_after = jl_byte(d, 0x727);
	if (!result && actual >= 0 && jl_mode(custom_after, actual) == requested)
		goto out;

	result = -EIO;
	/*
	 * Restore only our bits, and only if their value is still the one
	 * we requested. Do not fight a concurrent firmware mode change.
	 */
	if (actual >= 0 && (actual & 0x90) == (target & 0x90)) {
		restore = (actual & ~0x90) | (initial & 0x90);
		if (!jl_valid_ec_byte(restore) || jl_write(d, 0x751, restore))
			dev_warn(dev, "firmware mode restore write failed\n");
	}
	restored = jl_byte(d, 0x751);
	if (restored < 0 || (restored & 0x90) != (initial & 0x90))
		dev_err(dev, "could not confirm firmware mode restoration\n");
out:
	d->valid[MODE] = false;
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(firmware_mode);

/* Same status bit used by the upstream Uniwill Fn Lock control. */
static ssize_t fn_lock_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int value;

	mutex_lock(&d->lock);
	value = jl_byte(d, JL_FN_LOCK_REG);
	mutex_unlock(&d->lock);
	return value < 0 ? value : sysfs_emit(buf, "%d\n", !!(value & JL_FN_LOCK_MASK));
}

static ssize_t fn_lock_store(struct device *dev, struct device_attribute *attr,
			     const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	unsigned int requested;
	int initial, target, actual, restore, result = 0;

	if (!fn_lock_control)
		return -EOPNOTSUPP;
	if (kstrtouint(buf, 10, &requested) || requested > 1)
		return -EINVAL;

	mutex_lock(&d->lock);
	initial = jl_byte(d, JL_FN_LOCK_REG);
	target = jl_fn_lock_target(initial, requested);
	if (target < 0) {
		result = initial < 0 ? initial : -ENODATA;
		goto out;
	}
	if (target == initial)
		goto out;

	result = jl_write(d, JL_FN_LOCK_REG, target);
	actual = jl_byte(d, JL_FN_LOCK_REG);
	if (actual < 0)
		actual = jl_byte(d, JL_FN_LOCK_REG);
	if (!result && actual >= 0 && !((actual ^ target) & JL_FN_LOCK_MASK))
		goto out;

	result = -EIO;
	if (actual >= 0 && !((actual ^ target) & JL_FN_LOCK_MASK)) {
		restore = jl_fn_lock_target(actual, !!(initial & JL_FN_LOCK_MASK));
		if (restore >= 0)
			jl_write(d, JL_FN_LOCK_REG, restore);
	}
	actual = jl_byte(d, JL_FN_LOCK_REG);
	if (actual < 0 || ((actual ^ initial) & JL_FN_LOCK_MASK))
		dev_err(dev, "could not confirm Fn Lock restoration\n");
out:
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(fn_lock);

static ssize_t oem_registers_show(struct device *dev,
				  struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	const unsigned int regs[] = {
		0x727, 0x74e, 0x751, 0x765, 0x766, 0x767, 0x768, 0x769, 0x76a, 0x76b, 0x78c,
		0x7ab, 0x7c5, 0x1801, 0x1802, 0x1803, 0x1805, 0x1808,
	};
	int values[ARRAY_SIZE(regs)];
	size_t offset = 0;
	int i;

	mutex_lock(&d->lock);
	for (i = 0; i < ARRAY_SIZE(regs); i++)
		values[i] = jl_byte(d, regs[i]);
	mutex_unlock(&d->lock);
	for (i = 0; i < ARRAY_SIZE(regs); i++) {
		if (values[i] < 0)
			offset += sysfs_emit_at(buf, offset, "%04x unavailable\n", regs[i]);
		else
			offset += sysfs_emit_at(buf, offset, "%04x %02x\n", regs[i], values[i]);
	}
	return offset;
}
static DEVICE_ATTR_RO(oem_registers);

static int jl_rgb_read(struct jl_data *d, int rgb[3])
{
	const unsigned int output[] = { 0x1803, 0x1805, 0x1808 };
	int level = jl_kbd_level(jl_byte(d, 0x78c));
	int flags = jl_byte(d, 0x767);
	int effect = jl_byte(d, 0x7c5);
	int i;

	if (level <= 0 || flags < 0 || (flags & 0xa0) || effect < 0 || (effect & 7))
		return -ENODATA;
	for (i = 0; i < ARRAY_SIZE(output); i++) {
		rgb[i] = jl_rgb_channel(jl_byte(d, output[i]), level);
		if (rgb[i] < 0)
			return -ENODATA;
	}
	return (rgb[0] || rgb[1] || rgb[2]) ? 0 : -ENODATA;
}

static bool jl_rgb_wait(struct jl_data *d, const int rgb[3])
{
	int actual[3], i;

	for (i = 0; i < 8; i++) {
		msleep(125);
		if (!jl_rgb_read(d, actual) && !memcmp(rgb, actual, sizeof(actual)))
			return true;
	}
	return false;
}

static int jl_rgb_apply(struct jl_data *d, const int rgb[3])
{
	int flags, brightness, i, err;
	bool matched;

	for (i = 0; i < 3; i++) {
		err = jl_write(d, 0x769 + i, rgb[i]);
		if (err)
			return err;
	}
	flags = jl_byte(d, 0x767);
	if (flags < 0 || flags & 0xa0)
		return -EIO;
	err = jl_write(d, 0x767, flags | 0x20);
	if (err)
		return err;
	matched = jl_rgb_wait(d, rgb);
	flags = jl_byte(d, 0x767);
	if (flags >= 0 && (flags & 0xa0) == 0x20) {
		err = jl_write(d, 0x767, flags & ~0x20);
		if (err)
			return err;
	}
	if (matched)
		return 0;

	/* Some EC cycles apply the new color on a brightness refresh. */
	brightness = jl_byte(d, 0x78c);
	if (flags < 0 || flags & 0x80 || jl_kbd_level(brightness) <= 0)
		return -EIO;
	err = jl_write(d, 0x78c, brightness | 0x10);
	if (err)
		return err;
	return jl_rgb_wait(d, rgb) ? 0 : -EIO;
}

static ssize_t keyboard_rgb_show(struct device *dev, struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int rgb[3], result;

	mutex_lock(&d->lock);
	result = jl_rgb_read(d, rgb);
	mutex_unlock(&d->lock);
	return result ? result : sysfs_emit(buf, "%d %d %d\n", rgb[0], rgb[1], rgb[2]);
}

static ssize_t keyboard_rgb_store(struct device *dev, struct device_attribute *attr,
				  const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int previous[3], request[3], actual[3], i, result;
	char extra;

	if (!rgb_control || !keyboard_control)
		return -EOPNOTSUPP;
	if (sscanf(buf, "%d %d %d %c", &request[0], &request[1], &request[2], &extra) != 3)
		return -EINVAL;
	for (i = 0; i < 3; i++) {
		if (request[i] < 0 || request[i] > 50)
			return -EINVAL;
	}
	if (!(request[0] || request[1] || request[2]))
		return -EINVAL;

	mutex_lock(&d->lock);
	result = jl_byte(d, 0x766);
	if (d->effect_mode || result < 0 || !(result & 4)) {
		result = -ENODATA;
		goto out;
	}
	result = jl_rgb_read(d, previous);
	if (result || !memcmp(request, previous, sizeof(previous)))
		goto out;
	result = jl_rgb_apply(d, request);
	if (!result && !jl_rgb_read(d, actual) && !memcmp(request, actual, sizeof(actual)))
		goto out;

	dev_warn_ratelimited(dev, "RGB mismatch: requested %d %d %d firmware %d %d %d pwm %d %d %d brightness %d latch %d\n",
		 request[0], request[1], request[2], jl_byte(d, 0x769), jl_byte(d, 0x76a), jl_byte(d, 0x76b),
		 jl_byte(d, 0x1803), jl_byte(d, 0x1805), jl_byte(d, 0x1808),
		 jl_kbd_level(jl_byte(d, 0x78c)), jl_byte(d, 0x767));
	if (jl_rgb_apply(d, previous) || jl_rgb_read(d, actual) ||
	    memcmp(previous, actual, sizeof(actual)))
		dev_warn(dev, "could not confirm keyboard color restoration\n");
	result = -EIO;
out:
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(keyboard_rgb);

enum { JL_STATIC, JL_RAINBOW, JL_BREATHING };
static const char * const jl_effect_names[] = { "static", "rainbow", "breathing" };

static int jl_effect_read(struct jl_data *d)
{
	int flags = jl_byte(d, 0x767);
	int preset = jl_byte(d, 0x7c5);

	if (flags < 0 || preset < 0 || (flags & 0x20))
		return -ENODATA;
	preset &= 7;
	if (flags & 0x80)
		return preset ? -ENODATA : JL_RAINBOW;
	if (preset == 1)
		return JL_BREATHING;
	return preset ? -ENODATA : JL_STATIC;
}

/* Preserve all neighboring EC fields. The RGB staging values stay intact. */
static int jl_effect_start(struct jl_data *d, int mode)
{
	int flags, result;

	if (mode == JL_RAINBOW) {
		flags = jl_byte(d, 0x767);
		if (flags < 0 || flags & 0xa0)
			return -EIO;
		result = jl_write(d, 0x767, flags | 0xa0);
		msleep(50);
		flags = jl_byte(d, 0x767);
		if (result || flags < 0 || !(flags & 0x80))
			return -EIO;
		if ((flags & 0x20) && jl_write(d, 0x767, flags & ~0x20))
			return -EIO;
	} else {
		flags = jl_byte(d, 0x7c5);
		if (flags < 0 || (flags & 7) || jl_write(d, 0x7c5, flags | 1))
			return -EIO;
	}
	return jl_effect_read(d) == mode ? 0 : -EIO;
}

static int jl_effect_restore(struct jl_data *d)
{
	int flags, level, actual[3], i;

	if (d->effect_mode == JL_STATIC)
		return jl_effect_read(d) == JL_STATIC ? 0 : -ENODATA;
	if (d->effect_mode == JL_RAINBOW) {
		flags = jl_byte(d, 0x767);
		if (flags < 0 || ((flags & 0xa0) && jl_write(d, 0x767, flags & ~0xa0)))
			return -EIO;
	} else {
		flags = jl_byte(d, 0x7c5);
		if (flags < 0 || ((flags & 7) != 0 && (flags & 7) != 1) ||
		    ((flags & 7) && jl_write(d, 0x7c5, flags & ~7)))
			return -EIO;
	}
	if (jl_effect_read(d) != JL_STATIC)
		return -EIO;

	level = jl_kbd_level(jl_byte(d, 0x78c));
	if (level < 0)
		return -ENODATA;
	if (!level) {
		for (i = 0; i < ARRAY_SIZE(d->effect_color); i++) {
			if (jl_byte(d, 0x769 + i) != d->effect_color[i])
				return -EIO;
		}
	} else {
		if (jl_rgb_apply(d, d->effect_color))
			return -EIO;
		for (i = 0; i < 4; i++) {
			msleep(150);
			if (jl_rgb_read(d, actual) || memcmp(actual, d->effect_color, sizeof(actual)))
				return -EIO;
		}
	}
	d->effect_mode = JL_STATIC;
	return 0;
}

static ssize_t keyboard_effect_show(struct device *dev,
				    struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int mode;

	mutex_lock(&d->lock);
	mode = jl_effect_read(d);
	mutex_unlock(&d->lock);
	return mode < 0 ? mode : sysfs_emit(buf, "%s\n", jl_effect_names[mode]);
}

static ssize_t keyboard_effect_store(struct device *dev, struct device_attribute *attr,
				     const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int mode, active, cap, err = 0;

	if (!rgb_effect_control || !rgb_control || !keyboard_control)
		return -EOPNOTSUPP;
	for (mode = 0; mode < ARRAY_SIZE(jl_effect_names); mode++)
		if (sysfs_streq(buf, jl_effect_names[mode]))
			break;
	if (mode >= ARRAY_SIZE(jl_effect_names))
		return -EINVAL;

	mutex_lock(&d->lock);
	active = jl_effect_read(d);
	if (active == mode && mode == d->effect_mode)
		goto out;
	err = jl_effect_restore(d);
	if (err || mode == JL_STATIC)
		goto out;
	cap = jl_byte(d, 0x766);
	err = -ENODATA;
	if (cap < 0 || !(cap & 4) || jl_rgb_read(d, d->effect_color))
		goto out;
	d->effect_mode = mode;
	err = jl_effect_start(d, mode);
	if (err && jl_effect_restore(d))
		dev_err(dev, "could not confirm keyboard color restoration\n");
out:
	mutex_unlock(&d->lock);
	return err ? (ssize_t)err : (ssize_t)count;
}
static DEVICE_ATTR_RW(keyboard_effect);

static void jl_effect_cleanup(void *state)
{
	struct jl_data *d = state;

	mutex_lock(&d->lock);
	if (d->effect_mode != JL_STATIC && jl_effect_restore(d))
		pr_err("jiaolong_ro: could not restore static keyboard lighting\n");
	mutex_unlock(&d->lock);
}

/* On this BIOS _Q91 and _Q92 operate only the webcam GPIO and WEBC. */
static int jl_camera_state(struct jl_data *d)
{
	unsigned long long value;
	acpi_status status;

	status = acpi_evaluate_integer(d->handle, JL_WEBC, NULL, &value);
	return ACPI_FAILURE(status) || value > 1 ? -ENODATA : value;
}

static ssize_t webcam_power_show(struct device *dev,
				 struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int state;

	mutex_lock(&d->lock);
	state = jl_camera_state(d);
	mutex_unlock(&d->lock);
	return state < 0 ? state : sysfs_emit(buf, "%d\n", state);
}

static ssize_t webcam_power_store(struct device *dev,
				  struct device_attribute *attr, const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int requested, previous, result;

	if (!camera_control)
		return -EOPNOTSUPP;
	if (sysfs_streq(buf, "1"))
		requested = 1;
	else if (sysfs_streq(buf, "0"))
		requested = 0;
	else
		return -EINVAL;
	mutex_lock(&d->lock);
	previous = jl_camera_state(d);
	if (previous < 0) {
		result = previous;
	} else if (previous == requested) {
		result = 0;
	} else {
		result = ACPI_FAILURE(acpi_evaluate_object(d->handle,
				requested ? JL_CAMERA_ON : JL_CAMERA_OFF, NULL, NULL)) ||
				jl_camera_state(d) != requested ? -EIO : 0;
	}
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(webcam_power);

/* Fixed read-only snapshot for examining the controller's advertised curve support. */
static ssize_t cooling_registers_show(struct device *dev,
				      struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	const unsigned int regs[] = { 0x75b, 0x75c, 0x783, 0x784, 0x785, 0x78e, 0x7c5, 0x7c6 };
	int i, j, value, capability = -ENODATA;
	size_t offset = 0;

	mutex_lock(&d->lock);
	for (i = 0; i < ARRAY_SIZE(regs); i++) {
		value = jl_byte(d, regs[i]);
		if (regs[i] == 0x78e)
			capability = value;
		if (value < 0)
			offset += sysfs_emit_at(buf, offset, "%04x unavailable\n", regs[i]);
		else
			offset += sysfs_emit_at(buf, offset, "%04x %02x\n", regs[i], value);
	}
	if (capability >= 0 && (capability & 0x40)) {
		for (i = 0xf00; i < 0xf60; i += 16) {
			offset += sysfs_emit_at(buf, offset, "%04x", i);
			for (j = 0; j < 16; j++) {
				value = jl_byte(d, i + j);
				if (value < 0)
					offset += sysfs_emit_at(buf, offset, " --");
				else
					offset += sysfs_emit_at(buf, offset, " %02x", value);
			}
			offset += sysfs_emit_at(buf, offset, "\n");
		}
	}
	mutex_unlock(&d->lock);
	return offset;
}
static DEVICE_ATTR_RO(cooling_registers);

static ssize_t fan_boost_test_show(struct device *dev,
				  struct device_attribute *attr, char *buf)
{
	struct jl_data *d = dev_get_drvdata(dev);
	ssize_t len;

	mutex_lock(&d->lock);
	if (!d->fan_test_done)
		len = sysfs_emit(buf, "not run\n");
	else
		len = sysfs_emit(buf, "baseline %d %d peak %d %d boost-bit-reset %u\n",
				 d->fan_base[0], d->fan_base[1], d->fan_peak[0], d->fan_peak[1],
				 d->fan_bit_restored);
	mutex_unlock(&d->lock);
	return len;
}

/*
 * Timed diagnostic. Never program PWM or curves. Use the same bounded
 * ECRW path as the verified profile selector, and verify the reset.
 */
static ssize_t fan_boost_test_store(struct device *dev,
				   struct device_attribute *attr,
				   const char *buf, size_t count)
{
	struct jl_data *d = dev_get_drvdata(dev);
	int mode, support, status, actual, temp1, temp2, cume, i, j, sample;
	int duration;
	int result = -ENODATA;

	if (!fan_test)
		return -EOPNOTSUPP;
	if (sysfs_streq(buf, "1"))
		duration = 8;
	else if (sysfs_streq(buf, "30"))
		duration = 30;
	else
		return -EINVAL;
	if (power_supply_is_system_supplied() <= 0)
		return -EPERM;
	mutex_lock(&d->lock);
	if (d->fan_test_done && !d->fan_bit_restored) {
		result = -EBUSY;
		goto out;
	}
	mode = jl_byte(d, 0x751);
	cume = jl_byte(d, 0x727);
	support = jl_byte(d, 0x765);
	status = jl_byte(d, 0x768);
	temp1 = jl_sample(d, CPU_TEMP);
	temp2 = jl_sample(d, GPU_TEMP);
	if (mode < 0 || cume < 0 || jl_mode(cume, mode) != 1 || (mode & 0x40) ||
	    support < 0 || !(support & 0x80) || status < 0 || (status & 0x04) ||
	    temp1 < 0 || temp1 >= 65000 || temp2 < 0 || temp2 >= 65000 ||
	    !jl_valid_ec_byte(mode | 0x40))
		goto out;
	for (j = 0; j < 2; j++) {
		d->fan_base[j] = jl_sample(d, FAN1 + j);
		if (d->fan_base[j] < 0)
			goto out;
		d->fan_peak[j] = d->fan_base[j];
	}
	d->fan_test_done = true;
	result = jl_write(d, 0x751, mode | 0x40);
	for (i = 0; !result && i < duration; i++) {
		if (msleep_interruptible(1000) || power_supply_is_system_supplied() <= 0) {
			result = -ECANCELED;
			break;
		}
		actual = jl_byte(d, 0x751);
		if (actual < 0 || actual != (mode | 0x40)) {
			result = -EIO;
			break;
		}
		for (j = 0; j < 2; j++) {
			sample = jl_sample(d, FAN1 + j);
			if (sample >= 0 && sample > d->fan_peak[j])
				d->fan_peak[j] = sample;
		}
	}
	actual = jl_byte(d, 0x751);
	/* Keep every other live bit intact. A retry only touches the boost bit. */
	for (i = 0; i < 3 && actual >= 0 && (actual & 0x40); i++) {
		jl_write(d, 0x751, actual & ~0x40);
		actual = jl_byte(d, 0x751);
	}
	d->fan_bit_restored = actual >= 0 && !(actual & 0x40);
	if (!d->fan_bit_restored) {
		dev_err(dev, "could not confirm fan boost reset\n");
		result = -EIO;
	}
	d->valid[MODE] = d->valid[FAN1] = d->valid[FAN2] = false;
out:
	mutex_unlock(&d->lock);
	return result ? (ssize_t)result : (ssize_t)count;
}
static DEVICE_ATTR_RW(fan_boost_test);


static DEFINE_SPINLOCK(jl_event_lock);
static struct jl_data *jl_kbd_active;
static u64 jl_event_count;
static u32 jl_event_value;

static ssize_t oem_event_show(struct device *dev,
			     struct device_attribute *attr, char *buf)
{
	u64 count;
	u32 value;

	spin_lock(&jl_event_lock);
	count = jl_event_count;
	value = jl_event_value;
	spin_unlock(&jl_event_lock);
	return sysfs_emit(buf, "%llu 0x%08x\n", count, value);
}
static DEVICE_ATTR_RO(oem_event);

/* Integer callback follows Linux Uniwill. No input events are synthesized. */
static void jl_wmi_notify(struct wmi_device *wdev, union acpi_object *obj)
{
	if (!obj || obj->type != ACPI_TYPE_INTEGER || obj->integer.value > U32_MAX)
		return;
	spin_lock(&jl_event_lock);
	jl_event_count++;
	jl_event_value = obj->integer.value;
	/*
	 * Observed OEM absolute-level events (0x3b through 0x3f).
	 * The EC already changes brightness. Notify after its update settles.
	 */
	if (jl_kbd_active && jl_event_value >= 0x3b && jl_event_value <= 0x3f)
		mod_delayed_work(system_wq, &jl_kbd_active->kbd_event_work, msecs_to_jiffies(80));
	spin_unlock(&jl_event_lock);
}

static int jl_wmi_probe(struct wmi_device *wdev, const void *context)
{
	struct device *parent;
	struct acpi_device *adev;
	acpi_handle expected;

	if (ACPI_FAILURE(acpi_get_handle(NULL, "\\_SB_.AMW0", &expected)))
		return -ENODEV;
	for (parent = wdev->dev.parent; parent; parent = parent->parent) {
		adev = ACPI_COMPANION(parent);
		if (adev && adev->handle == expected)
			return 0;
	}
	return -ENODEV;
}

static const struct wmi_device_id jl_wmi_ids[] = {
	{ "ABBC0F72-8EA1-11D1-00A0-C90629100000", NULL },
	{ }
};
static struct wmi_driver jl_wmi_driver = {
	.driver = { .name = "jiaolong-events", .suppress_bind_attrs = true },
	.id_table = jl_wmi_ids,
	.no_singleton = true,
	.probe = jl_wmi_probe,
	.notify = jl_wmi_notify,
};

static struct attribute *jl_attrs[] = {
	&dev_attr_charge_limit_hint.attr,
	&dev_attr_charge_threshold.attr,
	&dev_attr_firmware_mode.attr,
	&dev_attr_oem_registers.attr,
	&dev_attr_fn_lock.attr,
	&dev_attr_keyboard_rgb.attr,
	&dev_attr_keyboard_effect.attr,
	&dev_attr_webcam_power.attr,
	&dev_attr_fan_boost_test.attr,
	&dev_attr_cooling_registers.attr,
	&dev_attr_oem_event.attr,
	NULL
};

static umode_t jl_attr_visible(struct kobject *kobj, struct attribute *attr, int index)
{
	if (attr == &dev_attr_charge_threshold.attr && !charge_control)
		return 0444;
	if (attr == &dev_attr_fn_lock.attr && !fn_lock_control)
		return 0444;
	if (attr == &dev_attr_firmware_mode.attr && !profile_control)
		return 0444;
	if (attr == &dev_attr_keyboard_rgb.attr && (!rgb_control || !keyboard_control))
		return 0;
	if (attr == &dev_attr_keyboard_effect.attr &&
	    (!rgb_effect_control || !rgb_control || !keyboard_control))
		return 0;
	if (attr == &dev_attr_webcam_power.attr && !camera_control)
		return 0;
	if (attr == &dev_attr_fan_boost_test.attr && !fan_test)
		return 0;
	if (attr == &dev_attr_oem_event.attr && !jl_wmi_registered)
		return 0;
	return attr->mode;
}

static const struct attribute_group jl_group = {
	.attrs = jl_attrs,
	.is_visible = jl_attr_visible,
};

static const struct attribute_group *jl_groups[] = { &jl_group, NULL };

static umode_t jl_visible(const void *drvdata, enum hwmon_sensor_types type,
			  u32 attr, int channel)
{
	if ((type == hwmon_fan && attr == hwmon_fan_input) ||
	    (type == hwmon_temp && attr == hwmon_temp_input))
		return 0444;
	return 0;
}

static int jl_read(struct device *dev, enum hwmon_sensor_types type,
		   u32 attr, int channel, long *val)
{
	int n;

	if (channel < 0 || channel > 1 || !jl_visible(NULL, type, attr, channel))
		return -EOPNOTSUPP;
	n = jl_get(dev, (type == hwmon_fan ? FAN1 : CPU_TEMP) + channel);
	if (n < 0)
		return n;
	*val = n;
	return 0;
}

static const struct hwmon_ops jl_ops = { .is_visible = jl_visible, .read = jl_read };
static const struct hwmon_channel_info * const jl_info[] = {
	HWMON_CHANNEL_INFO(temp, HWMON_T_INPUT, HWMON_T_INPUT),
	HWMON_CHANNEL_INFO(fan, HWMON_F_INPUT, HWMON_F_INPUT),
	NULL
};
static const struct hwmon_chip_info jl_chip = { .ops = &jl_ops, .info = jl_info };

/*
 * The brightness request follows TUXEDO's Uniwill protocol. Only change
 * the brightness and apply bits. RGB values and other EC fields are untouched.
 */
static enum led_brightness jl_kbd_get(struct led_classdev *led)
{
	struct jl_data *d = container_of(led, struct jl_data, kbd_led);
	int level;

	mutex_lock(&d->lock);
	level = jl_kbd_level(jl_byte(d, 0x78c));
	mutex_unlock(&d->lock);
	return level < 0 ? -ENODATA : level;
}

static int jl_kbd_set(struct led_classdev *led, enum led_brightness brightness)
{
	struct jl_data *d = container_of(led, struct jl_data, kbd_led);
	int before, target, first, after, restore, result;

	mutex_lock(&d->lock);
	before = jl_byte(d, 0x78c);
	first = jl_kbd_level(before);
	target = jl_kbd_target(before, brightness);
	result = -ENODATA;
	if (target < 0)
		goto out;
	result = 0;
	if (first == brightness)
		goto out;

	result = jl_write(d, 0x78c, target);
	msleep(80);
	after = jl_byte(d, 0x78c);
	if (!result && jl_kbd_level(after) == brightness &&
	    (after & 0x0f) == (before & 0x0f))
		goto out;

	/* Restore only when this request still owns the brightness bits. */
	if (jl_kbd_level(after) == brightness) {
		restore = jl_kbd_target(after, first);
		if (restore >= 0)
			jl_write(d, 0x78c, restore);
	}
	if (jl_kbd_level(jl_byte(d, 0x78c)) != first)
		dev_warn(led->dev, "could not confirm keyboard brightness restoration\n");
	result = -EIO;
out:
	mutex_unlock(&d->lock);
	return result;
}

static void jl_kbd_event(struct work_struct *work)
{
	struct jl_data *d = container_of(to_delayed_work(work), struct jl_data, kbd_event_work);
	int level = jl_kbd_get(&d->kbd_led);

	if (level >= 0)
		led_classdev_notify_brightness_hw_changed(&d->kbd_led, level);
}

static void jl_kbd_unpublish(void *data)
{
	struct jl_data *d = data;

	spin_lock(&jl_event_lock);
	jl_kbd_active = NULL;
	spin_unlock(&jl_event_lock);
	cancel_delayed_work_sync(&d->kbd_event_work);
}

static int jl_kbd_register(struct device *dev, struct jl_data *d)
{
	int caps = jl_byte(d, 0x766);
	int flags = jl_byte(d, 0x78c);
	int level = jl_kbd_level(flags);
	int ret;

	if (level < 0 || caps < 0 || (!(caps & 4) && !(flags & 1))) {
		dev_warn(dev, "keyboard backlight capability not confirmed\n");
		return -ENODATA;
	}
	d->kbd_led = (struct led_classdev) {
		.name = "jiaolong::kbd_backlight",
		.max_brightness = 4,
		.brightness = level,
		.brightness_get = jl_kbd_get,
		.brightness_set_blocking = jl_kbd_set,
		.flags = LED_RETAIN_AT_SHUTDOWN | LED_BRIGHT_HW_CHANGED,
	};
	ret = devm_led_classdev_register(dev, &d->kbd_led);
	if (ret || !wmi_monitor)
		return ret;
	INIT_DELAYED_WORK(&d->kbd_event_work, jl_kbd_event);
	spin_lock(&jl_event_lock);
	jl_kbd_active = d;
	spin_unlock(&jl_event_lock);
	return devm_add_action_or_reset(dev, jl_kbd_unpublish, d);
}

static int __init jl_probe(struct platform_device *pdev)
{
	struct device *dev = &pdev->dev, *hwmon;
	struct jl_data *data;
	acpi_handle handle = ACPI_HANDLE(dev), expected;
	int ret;

	if (!jl_matches() || !handle ||
	    !acpi_match_device(dev->driver->acpi_match_table, dev) ||
	    ACPI_FAILURE(acpi_get_handle(NULL, "\\_SB_.INOU", &expected)) ||
	    handle != expected || !acpi_has_method(handle, "ECRR") ||
	    ((charge_control || profile_control || fan_test || keyboard_control) && !acpi_has_method(handle, "ECRW")))
		return -ENODEV;
	data = devm_kzalloc(dev, sizeof(*data), GFP_KERNEL);
	if (!data)
		return -ENOMEM;
	data->handle = handle;
	if (camera_control &&
	    (!acpi_has_method(handle, JL_CAMERA_OFF) ||
	     !acpi_has_method(handle, JL_CAMERA_ON) || jl_camera_state(data) < 0))
		return -ENODEV;
	ret = devm_mutex_init(dev, &data->lock);
	if (ret)
		return ret;
	hwmon = devm_hwmon_device_register_with_info(dev, "jiaolong_ro", data,
						      &jl_chip, jl_groups);
	if (IS_ERR(hwmon))
		return PTR_ERR(hwmon);
	if (keyboard_control) {
		ret = jl_kbd_register(dev, data);
		if (ret)
			return ret;
	}
	if (keyboard_control && rgb_control && rgb_effect_control)
		return devm_add_action_or_reset(dev, jl_effect_cleanup, data);
	return 0;
}

static const struct acpi_device_id jl_ids[] = { { "INOU0000" }, {} };
static struct platform_driver jl_driver = {
	.driver = {
		.name = "jiaolong_ro",
		.acpi_match_table = jl_ids,
		.suppress_bind_attrs = true,
	},
};
static int __init jl_start(void)
{
	int ret;

	if (!jl_matches())
		return -ENODEV;
	if (wmi_monitor) {
		ret = wmi_driver_register(&jl_wmi_driver);
		if (ret)
			return ret;
		jl_wmi_registered = true;
	}
	ret = platform_driver_probe(&jl_driver, jl_probe);
	if (ret && jl_wmi_registered)
		wmi_driver_unregister(&jl_wmi_driver);
	return ret;
}
static void __exit jl_stop(void)
{
	platform_driver_unregister(&jl_driver);
	if (jl_wmi_registered)
		wmi_driver_unregister(&jl_wmi_driver);
}
module_init(jl_start);
module_exit(jl_stop);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Jiaolong XxHP45xx-B2 firmware telemetry and optional controls");
MODULE_VERSION("0.13");
