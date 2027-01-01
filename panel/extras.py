"""Cinnamon X11 equivalents for selected ControlCenter extras."""
import fcntl
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
from tempfile import NamedTemporaryFile

APP_ID = 'io.github.jiaolonglab.AppProfiles'
SERVICE = 'org.freedesktop.UPower.PowerProfiles'
OBJECT = '/org/freedesktop/UPower/PowerProfiles'
PROFILES = {'power-saver': '节能', 'performance': '性能'}
CLASS_LINE = re.compile(r'^WM_CLASS\(STRING\) = "(?:[^"\\]|\\.)*", "([^"\\]+)"$')


def config_path():
    return Path(os.getenv('XDG_CONFIG_HOME') or Path.home()/'.config')/'jiaolong-lab/extras.json'


def window_class(value):
    if isinstance(value, str) and 0 < len(value.strip()) <= 128 and value.isprintable():
        return value.strip().casefold()
    return ''


def load_settings():
    try:
        data = json.loads(config_path().read_text())
    except (OSError, ValueError):
        data = {}
    if not isinstance(data, dict):
        data = {}
    rules = data.get('rules')
    rules = ({window_class(key): value for key, value in rules.items()
              if window_class(key) and isinstance(value, str) and value in PROFILES}
             if isinstance(rules, dict) else {})
    level = data.get('login_brightness')
    return rules, level if type(level) is int and 0 <= level <= 4 else None


def save_settings(rules, level):
    path = config_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(mode='w', dir=path.parent, delete=False) as stream:
        stage = Path(stream.name)
        try:
            json.dump({'rules': rules, 'login_brightness': level}, stream,
                      ensure_ascii=False, indent=2, sort_keys=True)
            stream.write('\n')
            stream.flush()
            stage.replace(path)
        finally:
            stage.unlink(missing_ok=True)


def command(program, *args):
    try:
        return subprocess.run((program, *args), check=True, capture_output=True,
                              text=True, errors='replace', timeout=1).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ''


def read_class(xid):
    if not re.fullmatch(r'0x[0-9a-fA-F]{1,8}', xid) or int(xid, 16) == 0:
        return ''
    result = CLASS_LINE.fullmatch(command('/usr/bin/xprop', '-id', xid, 'WM_CLASS'))
    return window_class(result[1]) if result else ''


def active_class():
    result = re.fullmatch(r'_NET_ACTIVE_WINDOW\(WINDOW\): window id # (0x[0-9a-fA-F]+)',
                          command('/usr/bin/xprop', '-root', '_NET_ACTIVE_WINDOW'))
    return read_class(result[1]) if result else ''


def open_windows():
    windows = []
    for line in command('/usr/bin/wmctrl', '-l').splitlines():
        fields = line.split(None, 3)
        if len(fields) == 4 and fields[1] != '-1':
            windows.append((fields[0], fields[3]))
    return windows


class FocusProfiles:
    """Hold a profile after two matching polls. Hand control back on exit."""

    def __init__(self, hold, release):
        self.hold, self.release = hold, release
        self.pending = self.current = None
        self.cookie = None

    def released(self, cookie):
        if cookie == self.cookie:
            self.cookie = None

    def clear(self):
        cookie = self.cookie
        if cookie is not None:
            self.release(cookie)
            self.cookie = None
        self.current = self.pending = None

    def update(self, application, rules):
        mode = rules.get(application)
        target = (application, mode) if mode else None
        if not rules:
            self.clear()
        elif target != self.pending:
            self.pending = target
        elif target != self.current:
            self.clear()
            self.current = self.pending = target
            if target:
                self.cookie = self.hold(*target)


def daemon(login=False):
    from gi.repository import Gio, GLib, GLibUnix

    runtime = os.getenv('XDG_RUNTIME_DIR')
    if not runtime:
        return 1
    # A separate lock for each X11 desktop allows the panel and autostart to coexist.
    display = os.getenv('DISPLAY', '')
    key = re.sub(r'[^a-zA-Z0-9_.-]', '_', re.sub(r'\.0$', '', display))
    with (Path(runtime)/f'jiaolong-extras-{key}.lock').open('a') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return 0
        rules, level = load_settings()
        if login and level is not None:
            from jiaolong import keyboard_backlight, logind_brightness
            light = keyboard_backlight()
            if light is not None:
                if not logind_brightness(light, 'leds', level):
                    print('无法恢复登录背光亮度。', file=sys.stderr)
        if not rules or not display or os.getenv('XDG_SESSION_TYPE') != 'x11':
            return 0
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)
        session_bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        saver = 'org.cinnamon.ScreenSaver'
        loop = GLib.MainLoop()
        def call(method, parameters, reply=None):
            return bus.call_sync(SERVICE, OBJECT, SERVICE, method, parameters,
                                 GLib.VariantType.new(reply) if reply else None,
                                 Gio.DBusCallFlags.NONE, 1500, None)

        def hold(application, mode):
            try:
                return call('HoldProfile', GLib.Variant('(sss)',
                            (mode, f'Foreground application {application}', APP_ID)), '(u)').unpack()[0]
            except GLib.Error as err:
                print(str(err), file=sys.stderr)
                return None

        def release(cookie):
            try:
                call('ReleaseProfile', GLib.Variant('(u)', (cookie,)))
            except GLib.Error as err:
                # A concurrent manual switch or a daemon restart may have already removed it.
                if not (Gio.DBusError.is_remote_error(err)):
                    raise

        profiles = FocusProfiles(hold, release)
        bus.signal_subscribe(SERVICE, SERVICE, 'ProfileReleased', OBJECT, None,
                             Gio.DBusSignalFlags.NONE,
                             lambda *event: profiles.released(event[5].unpack()[0]))

        def screen_unlocked():
            try:
                active, = session_bus.call_sync(
                    saver, '/org/cinnamon/ScreenSaver', saver, 'GetActive', None,
                    GLib.VariantType.new('(b)'), Gio.DBusCallFlags.NO_AUTO_START,
                    750, None).unpack()
                return not active
            except GLib.Error:
                return False

        failed_x11 = 0

        def tick():
            nonlocal failed_x11
            try:
                rules, _ = load_settings()
                focused = active_class() if rules and screen_unlocked() else ''
                if not focused and not command('/usr/bin/xprop', '-root', '_NET_SUPPORTING_WM_CHECK'):
                    failed_x11 += 1
                    if failed_x11 >= 5:
                        loop.quit()
                        return False
                else:
                    failed_x11 = 0
                profiles.update(focused, rules)
            except GLib.Error as err:
                print(str(err), file=sys.stderr)
                loop.quit()
            return True

        def stop():
            loop.quit()
            return False

        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, sig, stop)
        GLib.timeout_add_seconds(1, tick)
        try:
            loop.run()
        finally:
            profiles.clear()
    return 0


if __name__ == '__main__':
    raise SystemExit(daemon(login=sys.argv[1:] == ['--login']))
