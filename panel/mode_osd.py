#!/usr/bin/python3
"""Show the firmware profile in Cinnamon's native on-screen display."""
import re
import time

from jiaolong import MODULE_VERSION, firmware_path, read

MODES = {
    'office': ('节能模式', 'power-profile-power-saver-symbolic'),
    'balanced': ('平衡模式', 'power-profile-balanced-symbolic'),
    'turbo': ('性能模式', 'power-profile-performance-symbolic'),
    'custom': ('自定义模式', 'preferences-system-symbolic'),
}


def read_live_mode(folder):
    # firmware_mode is cached for two seconds. The diagnostic is uncached.
    registers = dict(re.findall(r'^(0727|0751) ([0-9a-f]{2})$',
                                read(folder/'oem_registers'), re.MULTILINE))
    if len(registers) != 2:
        return None
    if int(registers['0727'], 16) & 0x40:
        return 'custom'
    return {0x80: 'office', 0: 'balanced', 0x10: 'turbo'}.get(
        int(registers['0751'], 16) & 0x90)


class ModeMonitor:
    def __init__(self):
        self.folder = self.sequence = self.mode = self.pending = None
        self.ignore_cached_until = 0

    def update(self, folder, now, fast=False):
        if folder != self.folder or folder is None:
            self.folder = folder
            self.sequence = self.mode = self.pending = None
            self.ignore_cached_until = 0
        if folder is None:
            return None

        event = re.fullmatch(r'([0-9]+) 0x([0-9a-f]{8})', read(folder/'oem_event'))
        if event:
            sequence, code = int(event[1]), int(event[2], 16)
            if self.sequence is not None and sequence < self.sequence:
                self.mode = self.pending = None
            elif self.sequence is not None and sequence > self.sequence and code == 0xb0:
                self.pending = now + (0.4 if fast else 0.1)
            self.sequence = sequence
        elif self.sequence is not None:
            self.sequence = self.mode = self.pending = None
            self.ignore_cached_until = 0

        mode = read(folder/'firmware_mode')
        if mode == self.mode:
            self.ignore_cached_until = 0
        if mode in MODES and self.mode is not None and mode != self.mode and now >= self.ignore_cached_until:
            self.mode = mode
            self.pending = None
            return mode
        if self.pending is not None and now >= self.pending:
            live = mode if fast else read_live_mode(folder)
            if live in MODES:
                self.pending = None
                if not fast and live != mode:
                    self.ignore_cached_until = now + 2
                self.mode = live
                return live
            if now >= self.pending + 1:
                self.pending = None
        if self.mode is None and mode in MODES:
            self.mode = mode
        return None


def show_osd(bus, mode):
    from gi.repository import Gio, GLib

    label, icon = MODES[mode]
    params = {'icon': GLib.Variant('s', icon), 'label': GLib.Variant('s', label),
              'timeout': GLib.Variant('i', 1500)}
    bus.call_sync('org.Cinnamon', '/org/Cinnamon', 'org.Cinnamon', 'ShowOSD',
                  GLib.Variant('(a{sv})', (params,)), None,
                  Gio.DBusCallFlags.NO_AUTO_START, 1000, None)


def main():
    from gi.repository import Gio, GLib

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    monitor = ModeMonitor()

    def tick():
        mode = monitor.update(firmware_path(), time.monotonic(),
                              fast=read(MODULE_VERSION) == "0.13")
        if mode:
            try:
                show_osd(bus, mode)
            except GLib.Error as error:
                print(error.message, flush=True)
        return GLib.SOURCE_CONTINUE

    tick()
    GLib.timeout_add(125, tick)
    GLib.MainLoop().run()


if __name__ == '__main__':
    main()
