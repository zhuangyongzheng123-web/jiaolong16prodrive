// SPDX-License-Identifier: GPL-2.0-or-later
#ifndef JL_DECODE_H
#define JL_DECODE_H
/* RECM can return 0xe5 when the firmware's fallback read fails. */
static inline int jl_valid_ec_byte(unsigned long long value)
{
	return value <= 0xff && value != 0xe5 && value != 0xff;
}

static inline int jl_readable_register(unsigned int reg)
{
	switch (reg) {
	case 0x43e: case 0x44f: case 0x464: case 0x465: case 0x46c:
	case 0x46d: case 0x727: case 0x751: case 0x765: case 0x766:
	case 0x74e: case 0x767: case 0x768: case 0x769: case 0x76a: case 0x76b:
	case 0x75b: case 0x75c: case 0x783: case 0x784: case 0x785:
	case 0x78c: case 0x78e: case 0x7ab: case 0x7b9: case 0x7c5: case 0x7c6:
	case 0xf00 ... 0xf5f:
	case 0x1801: case 0x1802: case 0x1803: case 0x1805: case 0x1808:
		return 1;
	default:
		return 0;
	}
}

/* Negative results indicate untrusted data, never a fabricated zero. */
static inline int jl_rpm(int high, int low, int again)
{
	int rpm;
	if (high < 0 || high > 255 || high != again || low < 0 || low > 255)
		return -1;
	rpm = (high << 8) | low;
	return rpm <= 12000 ? rpm : -1;
}

static inline int jl_limit(int value)
{
	if (value < 0 || value > 255)
		return -1;
	value &= 127;
	return value > 0 && value <= 99 ? value : -1;
}

static inline int jl_mode(int custom, int flags)
{
	if (custom < 0 || flags < 0 || custom >= 255 || flags >= 255)
		return -1;
	if (custom & 0x40)
		return 3;
	switch (flags & 0x90) {
	case 0x80: return 0;
	case 0x00: return 1;
	case 0x10: return 2;
	default: return -1;
	}
}
/* Preserve unrelated bits, including the possible fan boost at bit 6. */
static inline int jl_mode_target(int custom, int flags, unsigned int mode)
{
	static const unsigned char mode_bits[] = {0x80, 0, 0x10};
	int current_mode;

	if (!jl_valid_ec_byte(custom) || !jl_valid_ec_byte(flags) || mode > 2)
		return -1;
	current_mode = jl_mode(custom, flags);
	if (current_mode < 0 || current_mode > 2)
		return -1;
	flags = (flags & ~0x90) | mode_bits[mode];
	return jl_valid_ec_byte(flags) ? flags : -1;
}
#define JL_FN_LOCK_MASK 0x10
static inline int jl_fn_lock_target(int flags, unsigned int enabled)
{
	if (!jl_valid_ec_byte(flags) || enabled > 1)
		return -1;
	flags = (flags & ~JL_FN_LOCK_MASK) | (enabled ? JL_FN_LOCK_MASK : 0);
	return jl_valid_ec_byte(flags) ? flags : -1;
}

/* Uniwill brightness lives in bits 7:5, bit 4 commits the request. */
static inline int jl_kbd_level(int flags)
{
	if (!jl_valid_ec_byte(flags) || (flags >> 5) > 4 || (flags & 2))
		return -1;
	return flags >> 5;
}

static inline int jl_kbd_target(int flags, unsigned int level)
{
	if (level > 4 || jl_kbd_level(flags) < 0)
		return -1;
	return (flags & 0x0f) | (level << 5) | 0x10;
}
static inline int jl_rgb_channel(int pwm, int level)
{
	if (level < 1 || level > 4 || pwm < 0 || pwm > level * 50 || pwm % level)
		return -1;
	return pwm / level;
}
#endif
