#!/usr/bin/python3
# SPDX-License-Identifier: MIT
# Adapted from ss12wzh/mechrevo-linux-control 1668efc488,
# mrvmodel.py (cpu_model) and mrvd.py (CPU frequencies, PCI and GPU stats).
import sys
import os
import re
import time
import threading
import subprocess
from pathlib import Path

SYS = Path('/sys/class')
CPUFREQ = Path('/sys/devices/system/cpu/cpufreq')
MODULE_VERSION = Path('/sys/module/jiaolong_ro/version')
USB = Path('/sys/bus/usb/devices')
PROFILES = {'power-saver':'节能', 'balanced':'均衡', 'performance':'性能'}
NA = '暂无数据'
FIRMWARE_MODES = {'office': '办公', 'balanced': '均衡', 'turbo': '狂暴', 'custom': '自定义'}
PROFILE_CHOICES = {key: value for key, value in FIRMWARE_MODES.items() if key != 'custom'}
KEYBOARD_EFFECTS = {'static': '常亮', 'rainbow': '彩虹', 'breathing': '呼吸'}
INOU = Path('/sys/bus/platform/devices/INOU0000:00')
VOICE_UNIT = 'jiaolong-voice-filter.service'
VOICE_SINK = 'jiaolong_voice_eq'
VOICE_CONF = Path(__file__).with_name('voice-filter.conf')
CINNAMON_PANELS = {'display': '显示与刷新率', 'mouse': '鼠标与触控板',
                   'keyboard': '键盘与快捷键', 'sound': '声音', 'power': '电源管理',
                   'color': '色彩管理'}


def read(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return ''


EFI_VARS = Path('/sys/firmware/efi/efivars')
DMI = Path('/sys/class/dmi/id')
OEM_MODE_GUID = '9f33f85c-13ca-4fd1-9c4a-96217722c593'
GPU_VENDOR = {'0x1002': 'AMD 核显', '0x10de': 'NVIDIA 独显'}
MUX_HELPER = Path('/usr/local/sbin/jiaolong-gpu-mode')
MUX_MODES = {'hybrid': (0, '混合模式'), 'discrete': (1, '独显直连')}
APP_GPUS = {'amd': 'AMD Radeon 780M', 'nvidia': 'NVIDIA RTX 5060'}
GPU_ENV = frozenset(('DRI_PRIME', '__GLX_VENDOR_LIBRARY_NAME', '__NV_PRIME_RENDER_OFFLOAD',
                     '__NV_PRIME_RENDER_OFFLOAD_PROVIDER', '__VK_LAYER_NV_optimus',
                     'VK_LOADER_DRIVERS_SELECT', 'VK_ICD_FILENAMES', 'VK_DRIVER_FILES'))



def gpu_mux_hint():
    expected = {'sys_vendor': 'MECHREVO', 'product_name': 'JIAOLONG Series',
                'product_family': 'HPT_FP8', 'board_name': 'JIAOLONG Series-XxHP45xx-B2',
                'bios_version': 'N.1.10MRO17', 'ec_firmware_release': '1.33'}
    if any(read(DMI/key) != value for key, value in expected.items()):
        return None
    try:
        mode = (EFI_VARS/f'OemMagicVariable-{OEM_MODE_GUID}').read_bytes()
        door = (EFI_VARS/f'OemMagicDoor-{OEM_MODE_GUID}').read_bytes()
    except OSError:
        return None
    if len(mode) != 184 or mode[:4] != b'\x07\x00\x00\x00' or door != b'\x07\x00\x00\x00\x01':
        return None
    return mode[102]


def internal_gpu_connectors():
    result = []
    drm = SYS/'drm'
    for connector in sorted(drm.glob('card*-eDP-*')):
        match = re.fullmatch(r'(card[0-9]+)-eDP-[0-9]+', connector.name)
        if match and read(connector/'status') == 'connected':
            vendor = read(drm/match[1]/'device/vendor')
            result.append((connector.name, GPU_VENDOR.get(vendor, '未知显卡')))
    return result


def gpu_mux_report():
    code = gpu_mux_hint()
    value = {0: '混合模式', 1: '独显直连', 2: '纯核显（未在本机验收）'}.get(
        code, '无可靠读数' if code is None else f'未知值 {code}')
    connectors = internal_gpu_connectors()
    links = '、'.join(f'{gpu}（{connector}）' for connector, gpu in connectors)
    wiring = f'本机内屏接在 {links}' if links else '未检测到已连接的内屏接口'
    active = {'AMD 核显': 0, 'NVIDIA 独显': 1}.get(connectors[0][1]) if len(connectors) == 1 else None
    pending = '（与当前内屏连接不同，重启后再核对）' if active is not None and code in (0, 1) and code != active else ''
    return f'{wiring}\n固件保存的显示模式 {value}{pending}'


def mux_plan(mode):
    """Read current/target codes and the exact saved value to approve."""
    if mode not in MUX_MODES or not MUX_HELPER.is_file():
        return None, '显卡控制组件未安装。可在 BIOS 中切换。'
    try:
        result = subprocess.run((str(MUX_HELPER), 'plan', mode), check=False, text=True,
                                capture_output=True, timeout=15)
    except (OSError, subprocess.SubprocessError):
        return None, '无法读取显卡控制组件。'
    if result.returncode:
        return None, result.stderr.strip() or '固件条件与本机已验证的基线不符。'
    parsed = re.fullmatch(r'([01]) ([01]) ([0-9a-f]{64})', result.stdout.strip())
    if not parsed or int(parsed[2]) != MUX_MODES[mode][0]:
        return None, '未能校验显卡控制组件的返回值。'
    return (int(parsed[1]), int(parsed[2]), parsed[3]), ''


def stage_gpu_mode(mode, expected):
    if mode not in MUX_MODES or not re.fullmatch(r'[0-9a-f]{64}', expected):
        return False, '无效的预览。请重新打开显卡控制。'
    try:
        proc = subprocess.run(('/usr/bin/pkexec', '--disable-internal-agent', str(MUX_HELPER),
                               'set', mode, '--expect', expected),
                              check=False, text=True, capture_output=True)
    except OSError as exc:
        return False, str(exc)
    if proc.returncode:
        message = proc.stderr.strip() or '未获授权或保存失败。'
        return False, '\n'.join(filter(None, (message, proc.stdout.strip())))
    return True, proc.stdout.strip()


GPU_BIOS_STEPS = ('保存工作后，手动重启进入 BIOS Setup。若有 Display Mode 或 Graphics Mode，'
                  '请先记下当前选项，再选 Hybrid 或 MSHybrid。保存并启动 Linux 后重新查看内屏连接。'
                  '如需恢复，回 BIOS 选回原来的独显模式。若菜单没有这个选项，请退出且不保存。')


def run(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, check=True,
                              timeout=4).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None


def display_modes(report):
    """Return active output names, physical resolutions and refresh rates."""
    output = None
    modes = []
    for line in (report or '').splitlines():
        if not line[:1].isspace():
            match = re.match(r'^(\S+) connected(?: |$)', line)
            output = match[1] if match else None
        elif output:
            mode = re.match(r'^\s+(\d+x\d+(?:i)?)\s+(.*)$', line)
            rate = re.search(r'(?<!\S)([0-9]+(?:\.[0-9]+)?)\*\+?(?!\S)', mode[2]) if mode else None
            if rate:
                modes.append((output, mode[1], float(rate[1])))
    return modes


def open_cinnamon_settings(page):
    if page not in CINNAMON_PANELS:
        return False
    try:
        subprocess.Popen(('/usr/bin/cinnamon-settings', page),
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
    except OSError:
        return False
    return True


def voice_filter_active():
    return run('systemctl', '--user', 'is-active', VOICE_UNIT) == 'active'


def voice_filter_ready():
    for path in ('/usr/bin/pipewire', '/usr/bin/systemd-run', '/usr/bin/pactl'):
        if not os.path.isfile(path):
            return False
    return VOICE_CONF.is_file()


def set_voice_filter(enabled):
    if not voice_filter_ready():
        return False
    if not enabled:
        return (not voice_filter_active() or
                run('systemctl', '--user', 'stop', VOICE_UNIT) is not None)
    if not voice_filter_active():
        if run('systemd-run', '--user', '--collect', f'--unit={VOICE_UNIT}', '--',
               '/usr/bin/pipewire', '-c', str(VOICE_CONF)) is None:
            return False
    for _ in range(15):
        sinks = run('pactl', 'list', 'short', 'sinks') or ''
        if any(line.split()[1:2] == [VOICE_SINK] for line in sinks.splitlines()):
            return True
        time.sleep(.2)
    run('systemctl', '--user', 'stop', VOICE_UNIT)
    return False


def switcheroo_targets(report):
    """Return unambiguous GPU indices and their approved environment variables."""
    devices = {'amd': [], 'nvidia': []}
    for block in re.split(r'(?m)^Device:[ \t]+', report or '')[1:]:
        header = re.match(r'(\d+)[ \t]*\n', block)
        value = re.search(r'(?m)^\s*Environment:[ \t]*(.+)$', block)
        if not header or not value:
            continue
        env = {}
        ambiguous = False
        for item in value[1].split():
            key, _, val = item.partition('=')
            if key in GPU_ENV and re.fullmatch(r'[A-Za-z0-9_.*:,-]+', val):
                if key in env:
                    ambiguous = True
                env[key] = val
        if ambiguous:
            continue
        selector = env.get('VK_LOADER_DRIVERS_SELECT')
        prime = env.get('DRI_PRIME', '')
        if selector == '*radeon*' and re.fullmatch(r'pci-[0-9a-f_]+', prime):
            devices['amd'].append((header[1], env))
        elif selector == '*nvidia*' and env.get('__NV_PRIME_RENDER_OFFLOAD') == '1':
            devices['nvidia'].append((header[1], env))
    return {key: choices[0] for key, choices in devices.items() if len(choices) == 1}


def switcheroo_devices(report):
    return {key: index for key, (index, _) in switcheroo_targets(report).items()}


def gpu_app_context(context, environment):
    for key in GPU_ENV:
        context.unsetenv(key)
    for key, value in environment.items():
        if key in GPU_ENV:
            context.setenv(key, value)
    return context


def vulkan_gpu_check():
    available = switcheroo_devices(run('switcherooctl', 'list'))
    found = {}
    for gpu, idx in available.items():
        report = run('switcherooctl', 'launch', '-g', idx, 'vulkaninfo', '--summary') or ''
        names = re.findall(r'(?m)^\s*deviceName\s*=\s*([^\n]+)', report)
        expected = {'amd': '780M', 'nvidia': 'RTX 5060'}[gpu]
        if len(names) == 1 and expected in names[0]:
            found[gpu] = names[0].strip()
    return found


def opengl_gpu_check():
    available = switcheroo_devices(run('switcherooctl', 'list'))
    found = {}
    for gpu, idx in available.items():
        report = run('switcherooctl', 'launch', '-g', idx, 'glxinfo', '-B') or ''
        match = re.search(r'(?m)^OpenGL renderer string:\s*(.+)$', report)
        expected = {'amd': '780M', 'nvidia': 'RTX 5060'}[gpu]
        if match and expected in match[1]:
            found[gpu] = match[1].strip()
    return found


def gpu_render_report():
    return {'OpenGL': opengl_gpu_check(), 'Vulkan': vulkan_gpu_check()}


def launch_on_gpu(gpu, command):
    selected = switcheroo_devices(run('switcherooctl', 'list')).get(gpu)
    if selected is None or not command or command[0].startswith('-'):
        print('未找到可用显卡或缺少应用命令。', file=sys.stderr)
        return 2
    try:
        return subprocess.run(('switcherooctl', 'launch', '-g', selected, *command)).returncode
    except OSError as exc:
        print(str(exc), file=sys.stderr)
        return 1


def cpu_model():
    for line in read('/proc/cpuinfo').splitlines():
        if line.startswith('model name'):
            return line.split(':', 1)[1].strip().split(' W/ ')[0].replace(' with Radeon Graphics','')
    return 'CPU'


def num(path):
    v = read(path)
    return int(v) if v.isdecimal() else None


def backlight():
    lights = sorted((SYS/'backlight').glob('*'))
    if len(lights) == 1:
        return lights[0]
    connected = internal_gpu_connectors()
    if len(connected) != 1:
        return None
    name = connected[0][0]
    connector = SYS/'drm'/name
    gpu = SYS/'drm'/name.split('-eDP-', 1)[0]/'device'
    try:
        panel_path = connector.resolve(strict=True)
        gpu_path = gpu.resolve(strict=True)
        candidates = {light: light.resolve(strict=True) for light in lights}
    except OSError:
        return None
    for parent in (panel_path, gpu_path):
        matches = [light for light, target in candidates.items() if parent in target.parents]
        if matches:
            return matches[0] if len(matches) == 1 else None
    return None


def logind_brightness(light, subsystem, raw):
    session_id = os.environ.get('XDG_SESSION_ID')
    if not session_id:
        return False
    service = 'org.freedesktop.login1'
    session = run('busctl', '--system', 'call', service, '/org/freedesktop/login1',
                  service+'.Manager', 'GetSession', 's', session_id)
    match = re.fullmatch(r'o "(/org/freedesktop/login1/session/\w+)"', session or '')
    if not match:
        return False
    return (run('busctl', '--system', 'call', service, match[1], service+'.Session',
                'SetBrightness', 'ssu', subsystem, light.name, str(raw)) is not None
            and num(light/'brightness') == raw)


def set_brightness(percent):
    light = backlight()
    maximum = num(light/'max_brightness') if light else None
    if not maximum or not 10 <= percent <= 100:
        return False
    return logind_brightness(light, 'backlight', max(1, round(percent * maximum / 100)))


def keyboard_backlight():
    light = SYS/'leds/jiaolong::kbd_backlight'
    return light if num(light/'max_brightness') == 4 else None


def set_keyboard_level(level):
    light = keyboard_backlight()
    if light is None or not 0 <= level <= 4:
        return False
    if logind_brightness(light, 'leds', level):
        return True
    control = light/'brightness'
    return (authorized_command('/usr/bin/tee', str(control.resolve()), value=f'{level}\n')
            and num(control) == level)


def read_keyboard_color(control):
    fields = read(control).split()
    if len(fields) != 3 or any(not field.isascii() or not field.isdecimal() or len(field) > 2 for field in fields):
        return None
    rgb = tuple(map(int, fields))
    if not any(rgb) or any(value > 50 for value in rgb):
        return None
    return rgb


def keyboard_color_hex(rgb):
    return '#' + ''.join(f'{round(value * 255 / 50):02X}' for value in rgb)


def set_keyboard_color(rgb):
    folder = firmware_path()
    control = folder/'keyboard_rgb' if folder else None
    if (not isinstance(rgb, tuple) or len(rgb) != 3 or
            any(type(c) is not int or not 0 <= c <= 50 for c in rgb) or not any(rgb)
            or not attribute_writable(control) or read_keyboard_color(control) is None):
        return False
    value = ' '.join(map(str, rgb)) + '\n'
    return (authorized_command('/usr/bin/tee', str(control.resolve()), value=value)
            and read_keyboard_color(control) == rgb)


def set_keyboard_effect(mode):
    folder = firmware_path()
    control = folder/'keyboard_effect' if folder else None
    if mode not in KEYBOARD_EFFECTS or not attribute_writable(control):
        return False
    if mode != 'static':
        light = keyboard_backlight()
        if light is None or not num(light/'brightness'):
            return False
    return (authorized_command('/usr/bin/tee', str(control.resolve()), value=mode + '\n')
            and read(control) == mode)


def firmware_path():
    for path in (INOU/'hwmon').glob('hwmon*'):
        if read(path/'name') == 'jiaolong_ro':
            return path
    return None


def attribute_writable(path):
    try:
        return bool(path and path.stat().st_mode & 0o200)
    except OSError:
        return False


def authorized_command(*args, value=None):
    try:
        subprocess.run(('/usr/bin/pkexec', *args), input=value if value is not None else '',
                       capture_output=True, text=True, check=True, timeout=90)
    except (OSError, subprocess.SubprocessError):
        return False
    return True


def set_charge_threshold(value):
    path = firmware_path()
    if path is None or (value != 0 and not 50 <= value <= 100):
        return False
    threshold = path/'charge_threshold'
    if not attribute_writable(threshold):
        return False
    return (authorized_command('/usr/bin/tee', str(threshold.resolve()), value=f'{value}\n')
            and num(threshold) == value)


def set_firmware_mode(mode):
    path = firmware_path()
    if path is None or mode not in PROFILE_CHOICES:
        return False
    control = path/'firmware_mode'
    if not attribute_writable(control) or read(control) not in PROFILE_CHOICES:
        return False
    return (authorized_command('/usr/bin/tee', str(control.resolve()), value=f'{mode}\n')
            and read(control) == mode)


def cpu_boost_state():
    boost = CPUFREQ/'boost'
    state = num(boost)
    policies = list(CPUFREQ.glob('policy[0-9]*'))
    if (state not in (0, 1) or not attribute_writable(boost) or not policies or
            any(read(p/'scaling_driver') != 'amd-pstate-epp' or num(p/'boost') != state
                for p in policies)):
        return None
    return state


def set_cpu_boost(state):
    if type(state) is not int or state not in (0, 1) or cpu_boost_state() is None:
        return False
    return (authorized_command('/usr/bin/tee', str((CPUFREQ/'boost').resolve()), value=f'{state}\n')
            and cpu_boost_state() == state)


def set_cpu_limit(value):
    if not re.fullmatch(r'default|[0-9]{1,8}', value):
        return False
    script = Path(__file__).with_name('cpu_limit.py').read_text()
    return authorized_command('/usr/bin/python3', '-I', '-c', script, value)


def run_fan_test(duration=8):
    path = firmware_path()
    if (duration not in (8, 30) or (duration == 30 and read(MODULE_VERSION) not in ('0.11', '0.12', '0.13'))
            or path is None or read(path/'firmware_mode') != 'balanced'
            or read(SYS/'power_supply/AC0/online') != '1'):
        return False
    control = path/'fan_boost_test'
    if not attribute_writable(control):
        return False
    request = '30\n' if duration == 30 else '1\n'
    if not authorized_command('/usr/bin/tee', str(control.resolve()), value=request):
        return False
    record = re.fullmatch(r'baseline (\d+) (\d+) peak (\d+) (\d+) boost-bit-reset 1', read(control))
    if not record:
        return False
    first, second, peak1, peak2 = map(int, record.groups())
    return peak1 >= first + 500 and peak2 >= second + 500


def cpu_ticks():
    vals = list(map(int, read('/proc/stat').splitlines()[0].split()[1:9]))
    return sum(vals), sum(vals[3:5])


def cpu_info(old):
    total, idle = cpu_ticks()
    freq = [v for p in Path('/sys/devices/system/cpu').glob('cpu*/cpufreq/scaling_cur_freq')
            if (v := num(p)) is not None]
    parts = [cpu_model()]
    if freq:
        parts.append(f'平均 {sum(freq)/len(freq)/1e6:.2f} GHz')
    if total > old[0]:
        usage = 100*(1-(idle-old[1])/(total-old[0]))
        if 0 <= usage <= 100:
            parts.append(f'负载 {usage:.0f}%')
    return parts


def gpu_info(p):
    state = read(p/'power/runtime_status')
    if state != 'active':
        return ['已休眠，暂停查询' if state == 'suspended' else '未确认唤醒状态，暂停查询']
    csv = run('nvidia-smi', '-i', p.resolve().name,
              '--query-gpu=name,temperature.gpu,utilization.gpu,power.draw,memory.used,memory.total,enforced.power.limit',
              '--format=csv,noheader,nounits')
    f = [x.strip() for x in (csv or '').split(',')]
    if len(f) != 7:
        return [NA]
    parts = [f[0].replace('NVIDIA GeForce ', '').replace(' Laptop GPU','')]
    for val, unit in zip(f[1:4], [' °C','%',' W']):
        if val.replace('.', '', 1).isdecimal():
            parts.append(val+unit)
    if f[6].replace('.', '', 1).isdecimal() and float(f[6]) > 0:
        parts.append(f'当前功率上限 {float(f[6]):g} W')
    if f[4].isdigit() and f[5].isdigit():
        parts.append(f'显存 {f[4]} / {f[5]} MiB')
    return parts


def temperature(hw, name):
    v = num(hw[name]/'temp1_input') if name in hw else None
    return [f'{v/1000:.1f} °C'] if v and v <= 120000 else []


def battery(b):
    parts = []
    capacity = num(b/'capacity')
    if capacity is not None:
        parts.append(f'{capacity}%')
    status = read(b/'status')
    parts.append({'Charging':'正在充电','Not charging':'未充电','Full':'已充满',
                  'Discharging':'放电中'}.get(status,NA))
    if status in ('Charging', 'Discharging'):
        power = num(b/'power_now')
        if power is None:
            volts, amps = num(b/'voltage_now'), num(b/'current_now')
            if volts is not None and amps is not None:
                power = volts * amps / 1e6
        if power is not None:
            parts.append(f'{power / 1e6:.1f} W')
    for prefix in ['charge','energy']:
        full, design = num(b/(prefix+'_full')), num(b/(prefix+'_full_design'))
        if full and design:
            parts.append(f'满充 / 设计容量 {100*full/design:.1f}%')
            break
    return parts


def oem_event(path):
    match = re.fullmatch(r'(0|[1-9][0-9]*) (0x[0-9a-f]{8})', read(path/'oem_event'))
    if not match:
        return None
    return '尚未记录事件' if match[1] == '0' else f'{match[1]} 次，最近事件 {match[2]}'


def camera_presence():
    for dev in USB.iterdir() if USB.is_dir() else ():
        if (read(dev/'idVendor'), read(dev/'idProduct')) != ('2b7e', 'b651'):
            continue
        camera = dev.resolve()
        if any(camera in node.resolve().parents for node in (SYS/'video4linux').glob('video*')):
            return 'video'
        return 'usb'
    return 'absent'


def camera_status():
    state = camera_presence()
    if state == 'video':
        return '已识别，可由应用调用'
    if state == 'usb':
        return 'USB 已识别，暂无视频设备'
    return '当前未检测到内置摄像头'


def set_camera_power(state):
    folder = firmware_path()
    control = folder/'webcam_power' if folder else None
    if type(state) is not int or state not in (0, 1) or not attribute_writable(control):
        return False
    if not authorized_command('/usr/bin/tee', str(control.resolve()), value=f'{state}\n'):
        return False
    target = 'video' if state else 'absent'
    for _ in range(24):
        if num(control) == state and camera_presence() == target:
            return True
        time.sleep(.25)
    return False


def fn_lock_state():
    folder = firmware_path()
    state = num(folder/'fn_lock') if folder else None
    return state if state in (0, 1) else None


def set_fn_lock(state):
    folder = firmware_path()
    control = folder/'fn_lock' if folder else None
    if type(state) is not int or state not in (0, 1) or not attribute_writable(control):
        return False
    return (authorized_command('/usr/bin/tee', str(control.resolve()), value=f'{state}\n')
            and num(control) == state)


class ChargeSession:
    """Assess a single uninterrupted charging attempt from sampled power_supply state."""
    def __init__(self, limit):
        self.limit = limit
        self.started = False
        self.stopped_at = None
        self.last_sample = None

    def observe(self, now, online, limit, capacity, status, current):
        if self.last_sample is not None and now - self.last_sample > 35:
            self.started = False
            self.stopped_at = None
        self.last_sample = now
        if limit != self.limit:
            return 'limit-changed'
        if online != 1 or capacity is None:
            self.started = False
            self.stopped_at = None
            return 'waiting'
        if capacity < self.limit and status == 'Charging' and current is not None and current > 0:
            self.started = True
        if not self.started:
            return 'waiting'
        if capacity > self.limit + 1:
            return 'above-limit'
        if (abs(capacity - self.limit) <= 1 and status in ('Not charging', 'Full')
                and current == 0):
            if self.stopped_at is None:
                self.stopped_at = now
            return 'stopped' if now - self.stopped_at >= 120 else 'observing-stop'
        self.stopped_at = None
        return 'charging'


def watch_charge(minutes):
    folder = firmware_path()
    threshold = folder/'charge_threshold' if folder else None
    limit = num(threshold) if threshold else None
    if limit is None or not 50 <= limit <= 99:
        print('请先设定 50% 到 99% 的限充值。此命令只读取状态。', file=sys.stderr)
        return 2
    power = SYS/'power_supply'
    session = ChargeSession(limit)
    print(f'限充设为 {limit}%。请从低于该值的电量开始充电。最长观察 {minutes} 分钟。',
          file=sys.stderr)
    print('time,ac,limit_percent,capacity_percent,status,current_uA,result', flush=True)
    end = time.monotonic() + 60 * minutes
    try:
        while True:
            online = num(power/'AC0/online')
            capacity = num(power/'BAT0/capacity')
            status = read(power/'BAT0/status')
            current = num(power/'BAT0/current_now')
            current_limit = num(threshold)
            result = session.observe(time.monotonic(), online, current_limit, capacity, status, current)
            print(','.join('' if value is None else str(value) for value in
                           (time.strftime('%FT%T%z'), online, current_limit, capacity, status,
                            current, result)), flush=True)
            if result in ('stopped', 'above-limit', 'limit-changed'):
                return 0 if result == 'stopped' else 1
            if time.monotonic() >= end:
                return 1
            time.sleep(min(15, max(0, end - time.monotonic())))
    except KeyboardInterrupt:
        return 130


def watch_fn(duration=45):
    """Observe firmware state only. Do not grab input devices or change settings."""
    folder = firmware_path()
    if folder is None or not read(folder/'oem_event'):
        print('请先在控制面板连接固件。', file=sys.stderr)
        return False
    print(f'{duration} 秒内逐个按背光 Fn、机身模式键或摄像头键，每次间隔至少两秒。Ctrl+C 可退出。', flush=True)
    last = None
    end = time.monotonic() + duration
    try:
        while time.monotonic() < end:
            light = keyboard_backlight()
            level = num(light/'brightness') if light else None
            notified = num(light/'brightness_hw_changed') if light else None
            event = oem_event(folder)
            if event is None:
                print('固件连接已断开。', file=sys.stderr)
                return False
            mode = FIRMWARE_MODES.get(read(folder/'firmware_mode'), NA)
            camera = camera_status()
            current = (event, mode, level, notified, camera)
            if current != last:
                print(time.strftime('%H:%M:%S'), event, mode, '背光', level,
                      'LED 通知', notified if notified is not None else '无', camera, flush=True)
                last = current
            time.sleep(.25)
    except KeyboardInterrupt:
        pass
    return True


def snapshot(old):
    hw = {read(p/'name'):p for p in (SYS/'hwmon').glob('hwmon*')}
    rows = {'处理器':cpu_info(old)+temperature(hw,'k10temp')}
    displays = []
    for card in (SYS/'drm').glob('card[0-9]*'):
        if '-' in card.name:
            continue
        p = card/'device'
        vendor = read(p/'vendor')
        if vendor == '0x10de':
            rows['独立显卡'] = gpu_info(p)
        if read(p/'power/runtime_status') == 'suspended':
            continue
        if vendor == '0x1002':
            busy = num(p/'gpu_busy_percent')
            rows['集成显卡'] = ['AMD Radeon 780M' if '780M' in read('/proc/cpuinfo') else 'AMD Radeon']+temperature(hw,'amdgpu')
            if busy is not None:
                rows['集成显卡'].append(f'负载 {busy}%')
        for c in card.parent.glob(card.name+'-*'):
            if read(c/'status') == 'connected':
                name = c.name.split('-',1)[1]
                displays.append(('内屏' if name.startswith('eDP') else name)+' → '+
                                {'0x10de':'NVIDIA','0x1002':'AMD'}.get(vendor,card.name))
    rows['屏幕连接'] = displays
    if os.environ.get('XDG_SESSION_TYPE') == 'x11' and os.environ.get('DISPLAY'):
        modes = display_modes(run('xrandr', '--current'))
        if modes:
            rows['当前显示模式'] = [f'{name}  {mode}  {rate:g} Hz' for name, mode, rate in modes]
    jl = hw.get('jiaolong_ro')
    camera_power = num(jl/'webcam_power') if jl else None
    rows['内置摄像头'] = [camera_status()]
    if camera_power in (0, 1):
        rows['内置摄像头'].append('固件供电已开启' if camera_power else '固件供电已关闭')
    light = backlight()
    if light:
        current, maximum = num(light/'brightness'), num(light/'max_brightness')
        if current is not None and maximum:
            rows['内屏亮度'] = [f'{100*current/maximum:.0f}%']
    keylight = keyboard_backlight()
    if keylight:
        level = num(keylight/'brightness')
        if level is not None and 0 <= level <= 4:
            rows['键盘背光'] = ['已关闭' if level == 0 else f'{level} / 4 档']
    power = SYS/'power_supply'
    rows['电源与电池'] = [{'1':'外接电源','0':'电池供电'}.get(read(power/'AC0/online'),NA)]+battery(power/'BAT0')
    if jl:
        fans = [num(jl/f'fan{i}_input') for i in (1,2)]
        rows['双风扇'] = [f'{x} RPM' if x is not None else NA for x in fans]
        limit = num(jl/'charge_threshold')
        if limit is None:
            limit = num(jl/'charge_limit_hint')
        limit_text = ('未设置限充' if limit in (0, 100) else
                      f'充电上限 {limit}%' if limit is not None else '限充字段未知')
        rows['原厂固件状态'] = [FIRMWARE_MODES.get(read(jl/'firmware_mode'),NA), limit_text]
        event = oem_event(jl)
        if event is not None:
            rows['固件事件诊断'] = [event]
    else:
        rows['固件与风扇'] = ['模块未连接，暂无转速、固件档位和限充值']
    return {k:'   ·   '.join(v) or NA for k,v in rows.items()}, run('powerprofilesctl','get')


def gui():
    import gi
    gi.require_version('Gtk','3.0')
    gi.require_version('Gdk','3.0')
    from gi.repository import Gtk, GLib, Gdk, Gio
    try:
        gi.require_version('GioUnix', '2.0')
        from gi.repository import GioUnix
        desktop_app_type = GioUnix.DesktopAppInfo
    except (ImportError, ValueError):
        desktop_app_type = Gio.DesktopAppInfo
    win = Gtk.Window(title='蛟龙控制面板')
    win.set_default_size(710, 520)
    win.set_border_width(22)
    win.connect('destroy', Gtk.main_quit)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
    win.add(box)
    def label(s):
        return Gtk.Label(label=s, xalign=0, selectable=False)
    title = label('')
    title.set_markup('<span size="x-large" weight="bold">蛟龙</span>    '+GLib.markup_escape_text(read(SYS/'dmi/id/board_name')))
    box.add(title)
    bar = Gtk.Box(spacing=8)
    status = label('读取系统档位…')
    bar.pack_start(status,True,True,0)
    buttons = {}
    for key, name in PROFILES.items():
        button = Gtk.Button(label=name)
        button.connect('clicked',lambda _, k=key: refresh(k))
        buttons[key] = button
        button.set_sensitive(False)
        bar.add(button)
    box.add(bar)
    oem_bar = Gtk.Box(spacing=8)
    oem_status = label('读取原厂固件档位…')
    oem_bar.pack_start(oem_status, True, True, 0)
    oem_buttons = {}
    for key, name in PROFILE_CHOICES.items():
        button = Gtk.Button(label=name)
        button.connect('clicked', lambda _, k=key: refresh(action=set_firmware_mode, value=k))
        button.set_sensitive(False)
        oem_buttons[key] = button
        oem_bar.add(button)
    box.add(oem_bar)
    box.add(Gtk.Separator())
    grid = Gtk.Grid(row_spacing=15, column_spacing=24)
    box.pack_start(grid,True,True,0)
    footer = label('正在读取传感器…')
    box.add(Gtk.Separator())
    controls = Gtk.Box(spacing=10)
    light_entry = Gtk.SpinButton.new_with_range(10, 100, 1)
    light_entry.set_value(50)
    light_button = Gtk.Button(label='设置亮度')
    light_button.connect('clicked',lambda _: refresh(action=set_brightness, value=light_entry.get_value_as_int()))
    limit_entry = Gtk.SpinButton.new_with_range(50, 99, 1)
    limit_entry.set_value(80)
    limit_button = Gtk.Button(label='设置限充')
    limit_button.connect('clicked',lambda _: refresh(action=set_charge_threshold, value=limit_entry.get_value_as_int()))
    clear_button = Gtk.Button(label='解除限充')
    clear_button.connect('clicked',lambda _: refresh(action=set_charge_threshold, value=0))
    module_button = Gtk.Button(label='连接固件')
    module_button.connect('clicked',lambda _: refresh(action=toggle_firmware))
    fan_button = Gtk.Button(label='风扇测试 8 秒')
    fan_button.set_sensitive(False)
    fan_button.set_tooltip_text('固件均衡档、CPU 和 GPU 低于 65 °C 时可用。测试后恢复自动调速。')
    fan_button.connect('clicked', lambda _: refresh(action=run_fan_test))
    for widget in (light_entry, light_button, limit_entry, limit_button, clear_button, module_button, fan_button):
        controls.add(widget)
    tuning = Gtk.Box(spacing=8)
    fan_30_button = Gtk.Button(label='强冷 30 秒')
    fan_30_button.set_sensitive(False)
    fan_30_button.set_tooltip_text('接电、固件均衡档和温度低于 65 °C 时可启动，结束后恢复自动调速。')
    fan_30_button.connect('clicked', lambda _: refresh(action=run_fan_test, value=30))
    tuning.add(fan_30_button)
    boost_button = Gtk.Button(label='CPU 加速')
    boost_button.set_sensitive(False)
    boost_button.set_tooltip_text('允许或关闭 Linux 的 CPU 加速频率，保持原厂档位和功耗字段。')
    def toggle_cpu_boost(_):
        state = cpu_boost_state()
        if state is not None:
            refresh(action=set_cpu_boost, value=1-state)
    boost_button.connect('clicked', toggle_cpu_boost)
    tuning.add(boost_button)
    cpu_limit_button = Gtk.Button(label='CPU 频率上限')

    def show_cpu_limit(_):
        if busy:
            return
        import cpu_limit
        try:
            states = list(cpu_limit.policies().values())
        except (OSError, ValueError) as error:
            gpu_message('无法读取 CPU 调频范围', str(error), Gtk.MessageType.WARNING)
            return
        low = max(state[0] for state in states)
        high = min(state[1] for state in states)
        current = [state[2] for state in states]
        dialog = Gtk.Dialog(title='CPU 频率上限', transient_for=win, modal=True)
        dialog.add_button('取消', Gtk.ResponseType.CANCEL)
        dialog.add_button('恢复硬件上限', Gtk.ResponseType.REJECT)
        if low <= high:
            dialog.add_button('应用', Gtk.ResponseType.APPLY)
        content = dialog.get_content_area()
        content.set_border_width(14)
        content.set_spacing(8)
        reading = f'{min(current)/1000:g}'
        if min(current) != max(current):
            reading += f'–{max(current)/1000:g}'
        content.add(label(f'当前上限 {reading} MHz'))
        content.add(label('此设置限制 CPU 最高频率，单位为 MHz。'))
        if low <= high:
            row = Gtk.Box(spacing=8)
            row.add(label('最高频率（MHz）'))
            spin = Gtk.SpinButton.new_with_range(low / 1000, high / 1000, 100)
            spin.set_digits(3)
            spin.set_value(min(current) / 1000)
            row.add(spin)
            content.add(row)
        dialog.show_all()
        response = dialog.run()
        value = 'default'
        if response == Gtk.ResponseType.APPLY:
            spin.update()
            value = str(round(spin.get_value() * 1000))
        dialog.destroy()
        if response in (Gtk.ResponseType.APPLY, Gtk.ResponseType.REJECT):
            refresh(action=set_cpu_limit, value=value)

    cpu_limit_button.connect('clicked', show_cpu_limit)
    tuning.add(cpu_limit_button)
    box.add(controls)
    box.add(tuning)
    kbd_row = Gtk.Box(spacing=10)
    kbd_row.add(label('键盘背光'))
    kbd_entry = Gtk.SpinButton.new_with_range(0, 4, 1)
    kbd_button = Gtk.Button(label='设置背光')
    kbd_button.connect('clicked', lambda _: refresh(action=set_keyboard_level,
                                                    value=kbd_entry.get_value_as_int()))
    for widget in (kbd_entry, kbd_button):
        widget.set_sensitive(False)
        kbd_row.add(widget)
    kbd_row.add(label('0 关灯，1–4 档'))
    picker = Gtk.ColorButton()
    picker.set_title('选择键盘背光颜色')
    color_button = Gtk.Button(label='应用颜色')
    def apply_color(_):
        color = picker.get_rgba()
        rgb = tuple(round(channel * 50) for channel in (color.red, color.green, color.blue))
        if not any(rgb):
            footer.set_text('黑色请用背光 0 档关灯。')
            return
        refresh(action=set_keyboard_color, value=rgb)
    color_button.connect('clicked', apply_color)
    for control in (picker, color_button):
        control.set_sensitive(False)
        kbd_row.add(control)
    color_status = label('')
    kbd_row.add(color_status)
    box.add(kbd_row)
    effect_row = Gtk.Box(spacing=8)
    effect_status = label('灯效')
    effect_row.add(effect_status)
    effect_buttons = {}
    for mode, name in KEYBOARD_EFFECTS.items():
        button = Gtk.Button(label=name)
        button.set_sensitive(False)
        button.connect('clicked', lambda _, selected=mode: refresh(action=set_keyboard_effect,
                                                                    value=selected))
        effect_buttons[mode] = button
        effect_row.add(button)
    fn_button = Gtk.Button(label='Fn 锁')
    fn_button.set_no_show_all(True)
    fn_button.set_tooltip_text('切换固件的 Fn 锁状态。实际功能键行为请用实体键确认。')
    def toggle_fn(_):
        state = fn_lock_state()
        if state is not None:
            refresh(action=set_fn_lock, value=1-state)
    fn_button.connect('clicked', toggle_fn)
    effect_row.add(fn_button)
    extras_button = Gtk.Button(label='原厂附加功能')
    def show_extras(_):
        from extras_ui import show
        show(win, Gtk, open_cinnamon_settings)
    extras_button.connect('clicked', show_extras)
    effect_row.pack_end(extras_button, False, False, 0)
    box.add(effect_row)
    camera_button = Gtk.Button(label='摄像头供电')
    camera_button.set_no_show_all(True)
    def toggle_camera(_):
        path = firmware_path()
        state = num(path/'webcam_power') if path else None
        if state in (0, 1):
            refresh(action=set_camera_power, value=1-state)
    camera_button.connect('clicked', toggle_camera)
    effect_row.add(camera_button)
    if os.path.isfile('/usr/bin/cinnamon-settings'):
        settings = Gtk.Box(spacing=6)
        settings.add(label('系统设置'))
        for page, name in CINNAMON_PANELS.items():
            if page == 'color':
                continue
            button = Gtk.Button(label=name)
            def open_panel(_, selected=page):
                if not open_cinnamon_settings(selected):
                    footer.set_text('无法打开系统设置。')
            button.connect('clicked', open_panel)
            settings.add(button)
        if voice_filter_ready():
            voice_button = Gtk.Button(label='人声均衡')
            voice_button.set_tooltip_text('启用后，在声音设置中选择 Jiaolong Voice EQ 输出。')
            voice_button.connect('clicked', lambda _: refresh(action=set_voice_filter,
                                                                value=not voice_enabled))
            settings.add(voice_button)
        else:
            voice_button = None
        box.add(settings)
    else:
        voice_button = None
    gpu_row = Gtk.Box(spacing=8)
    mux_button = Gtk.Button(label='整机显卡模式')

    def gpu_message(text, secondary='', kind=Gtk.MessageType.INFO):
        popup = Gtk.MessageDialog(transient_for=win, modal=True, message_type=kind,
                                  buttons=Gtk.ButtonsType.CLOSE, text=text)
        if secondary:
            popup.format_secondary_text(secondary)
        popup.run()
        popup.destroy()

    def show_mux(_):
        plans = {mode: mux_plan(mode) for mode in MUX_MODES}
        dialog = Gtk.MessageDialog(transient_for=win, modal=True,
                                   message_type=Gtk.MessageType.INFO,
                                   buttons=Gtk.ButtonsType.CLOSE, text=gpu_mux_report())
        message = '接电时可设置下次启动模式。保存选项后，请自行选择何时重启。'
        reasons = list(dict.fromkeys(reason for _, reason in plans.values() if reason))
        if reasons:
            message += '\n' + '\n'.join(reasons)
        dialog.format_secondary_text(f'{message}\n\n{GPU_BIOS_STEPS}')
        selections = {}
        for number, (mode, (_, name)) in enumerate(MUX_MODES.items(), 100):
            plan, _ = plans[mode]
            if plan and plan[0] != plan[1]:
                selections[number] = mode
                dialog.add_button(f'下次启动用{name}', number)
        response = dialog.run()
        dialog.destroy()
        mode = selections.get(response)
        if mode is None:
            return
        plan, _ = plans[mode]
        prompt = Gtk.MessageDialog(transient_for=win, modal=True,
                                   message_type=Gtk.MessageType.WARNING,
                                   buttons=Gtk.ButtonsType.CANCEL,
                                   text=f'下次启动使用{MUX_MODES[mode][1]}？')
        prompt.format_secondary_text('这会写入本机 EFI 中的显示模式字段。当前显示连接保持原样。'
                                     '本机已通过 BIOS 菜单验证这两档，Linux 写入路径尚未做本机重启验收。'
                                     '如果需要恢复，请从 BIOS 选回原模式。')
        prompt.add_button('保存下次启动模式', Gtk.ResponseType.OK)
        response = prompt.run()
        prompt.destroy()
        if response != Gtk.ResponseType.OK:
            return
        mux_button.set_sensitive(False)
        footer.set_text('正在等待管理员认证并核对固件回读…')
        def finish(ok, detail):
            mux_button.set_sensitive(True)
            title = '已保存，下次重启生效' if ok else '未确认保存成功'
            gpu_message(title, detail, Gtk.MessageType.INFO if ok else Gtk.MessageType.ERROR)
            footer.set_text(title)
            return False
        def worker():
            GLib.idle_add(finish, *stage_gpu_mode(mode, plan[2]))
        threading.Thread(target=worker, daemon=True).start()

    def choose_gpu_app(_):
        targets = switcheroo_targets(run('switcherooctl', 'list'))
        if not targets:
            gpu_message('当前没有可用的应用选卡设备。')
            return
        dialog = Gtk.Dialog(title='指定显卡启动应用', transient_for=win, modal=True)
        dialog.add_buttons('取消', Gtk.ResponseType.CANCEL, '启动', Gtk.ResponseType.OK)
        dialog.set_default_size(460, 180)
        contents = dialog.get_content_area()
        contents.set_border_width(15)
        contents.set_spacing(10)
        text = label('请先完全退出目标应用。已运行的进程会保留原来的显卡。')
        text.set_line_wrap(True)
        contents.add(text)
        device = Gtk.ComboBoxText()
        for key, name in APP_GPUS.items():
            if key in targets:
                device.append(key, name)
        device.set_active_id('nvidia' if 'nvidia' in targets else 'amd')
        contents.add(device)
        app_picker = Gtk.ComboBoxText()
        apps = {}
        for app in sorted(Gio.AppInfo.get_all(), key=lambda a: a.get_display_name().casefold()):
            ident = app.get_id()
            if (ident and app.should_show() and isinstance(app, desktop_app_type)
                    and not app.get_boolean('DBusActivatable') and not app.get_boolean('Terminal')):
                apps[ident] = app
                app_picker.append(ident, app.get_display_name())
        contents.add(app_picker)
        entry = Gtk.Entry(placeholder_text='或输入可执行程序和参数，例如 glxgears')
        contents.add(entry)
        dialog.show_all()
        response = dialog.run()
        selection, name, supplied = device.get_active_id(), app_picker.get_active_id(), entry.get_text().strip()
        dialog.destroy()
        if response != Gtk.ResponseType.OK or selection not in targets:
            return
        index, environment = targets[selection]
        try:
            if supplied:
                import shlex
                args = shlex.split(supplied)
                if not args or args[0].startswith('-'):
                    raise ValueError('请输入有效的程序名。')
                subprocess.Popen(('/usr/bin/switcherooctl', 'launch', '-g', index, *args),
                                 stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, start_new_session=True)
            elif name in apps:
                launch_context = gpu_app_context(Gdk.Display.get_default().get_app_launch_context(), environment)
                if not apps[name].launch([], launch_context):
                    raise RuntimeError('应用未启动。')
            else:
                raise ValueError('请选择应用或输入程序名。')
        except (OSError, ValueError, RuntimeError, GLib.Error) as exc:
            gpu_message('无法启动应用', str(exc), Gtk.MessageType.ERROR)
        else:
            footer.set_text(f'已请求使用 {APP_GPUS[selection]} 启动应用。')

    mux_button.connect('clicked', show_mux)
    gpu_row.add(mux_button)
    box.add(gpu_row)
    if os.path.isfile('/usr/bin/switcherooctl'):
        app_gpu_button = Gtk.Button(label='指定显卡启动应用')
        app_gpu_button.connect('clicked', choose_gpu_app)
        gpu_row.add(app_gpu_button)
        gpu_button = Gtk.Button(label='检查两张显卡')
        gpu_button.set_halign(Gtk.Align.START)
        gpu_button.set_tooltip_text('分别检查两张显卡的 OpenGL 和 Vulkan。')
        gpu_button.connect('clicked', lambda _: refresh(action=gpu_render_report))
        gpu_row.add(gpu_button)
    else:
        gpu_button = None
    box.add(label('原厂档位和 Linux 电源模式独立设置。风扇由固件自动调速。'))
    box.add(footer)
    busy = False
    voice_enabled = False
    previous = cpu_ticks()
    light_initialized = False
    limit_initialized = False
    kbd_last = None
    color_last = None
    driver_available = bool(run('/usr/sbin/modinfo', '-F', 'filename', 'jiaolong_ro'))

    def toggle_firmware():
        if firmware_path() is not None:
            return (authorized_command('/usr/sbin/modprobe', '-r', 'jiaolong_ro')
                    and firmware_path() is None)
        if not driver_available:
            return False
        version = run('/usr/sbin/modinfo', '-F', 'version', 'jiaolong_ro')
        options = ['charge_control=1']
        if version in ('0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '0.10', '0.11', '0.12', '0.13'):
            options.append('profile_control=1')
        if version in ('0.5', '0.6', '0.7', '0.8', '0.9', '0.10', '0.11', '0.12', '0.13'):
            options.append('fan_test=1')
        if version in ('0.6', '0.7', '0.8', '0.9', '0.10', '0.11', '0.12', '0.13'):
            options.extend(('keyboard_control=1', 'wmi_monitor=1'))
        if version in ('0.7', '0.8', '0.9', '0.10', '0.11', '0.12', '0.13'):
            options.append('rgb_control=1')
        if version in ('0.9', '0.10', '0.11', '0.12', '0.13'):
            options.append('rgb_effect_control=1')
        if version in ('0.10', '0.11', '0.12', '0.13'):
            options.append('camera_control=1')
        if version in ('0.12', '0.13'):
            options.append('fn_lock_control=1')
        return (authorized_command('/usr/sbin/modprobe', 'jiaolong_ro', *options)
                and firmware_path() is not None)

    def update(rows, current, error, voice_active=False):
        nonlocal busy, light_initialized, limit_initialized, kbd_last, color_last, voice_enabled
        busy = False
        voice_enabled = voice_active
        if voice_button:
            voice_button.set_label('关闭人声均衡' if voice_enabled else '启用人声均衡')
            voice_button.set_sensitive(True)
        if gpu_button:
            gpu_button.set_sensitive(True)
        for child in grid.get_children():
            grid.remove(child)
        for i,(key,value) in enumerate(rows.items()):
            heading = label(key)
            heading.get_style_context().add_class('dim-label')
            grid.attach(heading,0,i,1,1)
            grid.attach(label(value),1,i,1,1)
        grid.show_all()
        status.set_text('系统电源模式    '+PROFILES.get(current,NA))
        for key, button in buttons.items():
            button.set_sensitive(current in PROFILES and key != current)
        jl = firmware_path()
        camera = jl/'webcam_power' if jl else None
        camera_power = num(camera) if attribute_writable(camera) else None
        camera_button.set_visible(camera_power in (0, 1))
        camera_button.set_sensitive(camera_power in (0, 1))
        camera_button.set_label('关闭摄像头供电' if camera_power else '开启摄像头供电')
        fn_control = jl/'fn_lock' if jl else None
        fn_state = fn_lock_state() if attribute_writable(fn_control) else None
        fn_button.set_visible(fn_state is not None)
        fn_button.set_sensitive(fn_state is not None)
        fn_button.set_label('关闭 Fn 锁' if fn_state else '开启 Fn 锁')
        threshold = jl/'charge_threshold' if jl else None
        charge_available = attribute_writable(threshold)
        oem_control = jl/'firmware_mode' if jl else None
        oem_mode = read(oem_control) if oem_control else ''
        oem_writable = attribute_writable(oem_control)
        fan_available = (jl and attribute_writable(jl/'fan_boost_test') and oem_mode == 'balanced'
                         and read(SYS/'power_supply/AC0/online') == '1')
        fan_button.set_sensitive(bool(fan_available))
        fan_30_button.set_sensitive(bool(fan_available) and read(MODULE_VERSION) in ('0.11', '0.12', '0.13'))
        state = cpu_boost_state()
        boost_button.set_sensitive(state is not None)
        boost_button.set_label('关闭 CPU 加速' if state else '开启 CPU 加速')
        oem_status.set_text('原厂固件档位    '+FIRMWARE_MODES.get(oem_mode,NA)
                            +('（只读）' if oem_mode and not oem_writable else ''))
        for key, button in oem_buttons.items():
            button.set_sensitive(oem_writable and oem_mode in PROFILE_CHOICES and key != oem_mode)
        keylight = keyboard_backlight()
        kbd_button.set_sensitive(keylight is not None)
        kbd_entry.set_sensitive(keylight is not None)
        level = num(keylight/'brightness') if keylight else None
        if level != kbd_last and level is not None and 0 <= level <= 4:
            kbd_entry.set_value(level)
        kbd_last = level
        effect_control = jl/'keyboard_effect' if jl else None
        effect = read(effect_control) if attribute_writable(effect_control) else ''
        effect_status.set_text('灯效　' + KEYBOARD_EFFECTS.get(effect, '未启用'))
        for mode, button in effect_buttons.items():
            button.set_sensitive(effect in KEYBOARD_EFFECTS and effect != mode
                                 and (mode == 'static' or bool(level)))
        rgb_control = jl/'keyboard_rgb' if jl else None
        rgb = read_keyboard_color(rgb_control) if attribute_writable(rgb_control) else None
        picker.set_sensitive(rgb is not None)
        color_button.set_sensitive(rgb is not None)
        if rgb is not None and rgb != color_last:
            color = Gdk.RGBA()
            color.parse(keyboard_color_hex(rgb))
            picker.set_rgba(color)
        color_status.set_text(keyboard_color_hex(rgb) if rgb is not None else '')
        color_last = rgb
        light = backlight()
        light_button.set_sensitive(light is not None)
        light_entry.set_sensitive(light is not None)
        if light and not light_initialized:
            raw, maximum = num(light/'brightness'), num(light/'max_brightness')
            if raw is not None and maximum:
                light_entry.set_value(100*raw/maximum)
                light_initialized = True
        if charge_available and not limit_initialized:
            threshold_value = num(threshold)
            if threshold_value and 50 <= threshold_value <= 99:
                limit_entry.set_value(threshold_value)
            limit_initialized = True
        for widget in (limit_entry, limit_button, clear_button):
            widget.set_sensitive(charge_available)
        module_button.set_label('断开固件' if jl else '连接固件')
        module_button.set_sensitive(jl is not None or driver_available)
        footer.set_text(error or time.strftime('最近更新  %H:%M:%S    ·    每 5 秒刷新'))
        if '--preview-test' in sys.argv:
            GLib.timeout_add(350, preview)
        return False
    def preview():
        w = win.get_window()
        Gdk.pixbuf_get_from_window(w,0,0,w.get_width(),w.get_height()).savev('preview.png','png',[],[])
        win.destroy()
        return False
    def refresh(target=None, action=None, value=None):
        nonlocal busy
        if busy:
            return True
        busy = True
        if target or action:
            for b in (*buttons.values(), *oem_buttons.values(), *effect_buttons.values()):
                b.set_sensitive(False)
            for b in (light_button, limit_button, clear_button, module_button, fan_button, fan_30_button, boost_button, kbd_button, picker, color_button, camera_button, fn_button):
                b.set_sensitive(False)
            if voice_button:
                voice_button.set_sensitive(False)
            if gpu_button:
                gpu_button.set_sensitive(False)
            if action is gpu_render_report:
                footer.set_text('正在分别检查核显和独显的 OpenGL 和 Vulkan…')
            if action is run_fan_test:
                footer.set_text(f'强冷 {value or 8} 秒，完成后将恢复自动调速。')
        def worker():
            nonlocal previous
            try:
                action_ok = (action() if value is None else action(value)) if action else True
                if target in PROFILES:
                    run('powerprofilesctl','set',target)
                if not grid_ready[0]:
                    time.sleep(.25)
                    grid_ready[0] = True
                rows, current = snapshot(previous)
                previous = cpu_ticks()
                if action is gpu_render_report:
                    names = {'amd': 'Radeon 780M', 'nvidia': 'RTX 5060'}
                    error = ' · '.join(api+' '+('、'.join(names[key] for key in names if key in results)
                                                 or '暂无通过的设备') for api, results in action_ok.items())
                elif action and not action_ok:
                    error = '操作未确认，请检查授权和设备状态。'
                elif action is set_fn_lock:
                    error = 'Fn 锁固件状态已回读，请用实体功能键确认翻转。'
                elif action is run_fan_test:
                    error = '两路转速均有上升，已确认退出强冷。'
                elif target and current != target:
                    error = '模式切换未确认，请检查系统电源设置。'
                else:
                    error = '操作已确认。' if action else ''
                voice_active = voice_filter_active() if voice_button else False
                GLib.idle_add(update,rows,current,error,voice_active)
            except Exception as exc:
                GLib.idle_add(update,{},None,'采样失败，稍后重试  '+str(exc))
        threading.Thread(target=worker,daemon=True).start()
        return True
    grid_ready = [False]
    win.show_all()
    refresh()
    GLib.timeout_add_seconds(5,refresh)
    Gtk.main()


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == '--brightness':
        raise SystemExit(0 if set_brightness(int(sys.argv[2])) else 1)
    elif sys.argv[1:2] == ['--keyboard']:
        if len(sys.argv) != 3 or sys.argv[2] not in ('0', '1', '2', '3', '4'):
            print('键盘背光档位必须是 0 到 4。', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(0 if set_keyboard_level(int(sys.argv[2])) else 1)
    elif sys.argv[1:2] == ['--keyboard-color']:
        if len(sys.argv) != 3 or not re.fullmatch(r'#[0-9a-fA-F]{6}', sys.argv[2]):
            print('请使用 #RRGGBB 格式。', file=sys.stderr)
            raise SystemExit(2)
        rgb = tuple(round(int(sys.argv[2][i:i+2], 16) * 50 / 255) for i in (1, 3, 5))
        if not any(rgb):
            print('关灯请使用 --keyboard 0。', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(0 if set_keyboard_color(rgb) else 1)
    elif sys.argv[1:2] == ['--keyboard-effect']:
        if len(sys.argv) != 3 or sys.argv[2] not in KEYBOARD_EFFECTS:
            print('灯效请使用 static、rainbow 或 breathing。', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(0 if set_keyboard_effect(sys.argv[2]) else 1)
    elif sys.argv[1:] == ['--gpu-mode-status']:
        print(gpu_mux_report())
        print(GPU_BIOS_STEPS)
    elif sys.argv[1:2] == ['--fn-lock']:
        if len(sys.argv) == 2:
            state = fn_lock_state()
            print({1: 'Fn 锁固件位已开启', 0: 'Fn 锁固件位已关闭'}.get(state, 'Fn 锁接口未启用'))
            raise SystemExit(1 if state is None else 0)
        if len(sys.argv) != 3 or sys.argv[2] not in ('on', 'off'):
            raise SystemExit(2)
        raise SystemExit(0 if set_fn_lock(int(sys.argv[2] == 'on')) else 1)
    elif sys.argv[1:2] == ['--cpu-boost']:
        if len(sys.argv) == 2:
            state = cpu_boost_state()
            print({1: 'CPU 加速已开启', 0: 'CPU 加速已关闭'}.get(state, 'CPU 加速状态不可用'))
            raise SystemExit(1 if state is None else 0)
        if len(sys.argv) != 3 or sys.argv[2] not in ('on', 'off'):
            raise SystemExit(2)
        raise SystemExit(0 if set_cpu_boost(int(sys.argv[2] == 'on')) else 1)
    elif sys.argv[1:] == ['--check-vulkan-gpus']:
        devices = vulkan_gpu_check()
        for gpu in ('amd', 'nvidia'):
            print(gpu, devices.get(gpu, '未通过 Vulkan 选择验证'))
        raise SystemExit(0 if len(devices) == 2 else 1)
    elif sys.argv[1:] == ['--check-gpus']:
        devices = gpu_render_report()
        for api, results in devices.items():
            for gpu in APP_GPUS:
                print(api, gpu, results.get(gpu, '未通过'))
        raise SystemExit(0 if all(len(found) == 2 for found in devices.values()) else 1)
    elif sys.argv[1:2] in (['--launch-vulkan'], ['--launch-gpu']):
        if len(sys.argv) < 5 or sys.argv[2] not in ('amd', 'nvidia') or sys.argv[3] != '--':
            print('用法：--launch-gpu amd|nvidia -- 应用命令 [参数]', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(launch_on_gpu(sys.argv[2], sys.argv[4:]))
    elif sys.argv[1:2] == ['--voice-eq']:
        if len(sys.argv) != 3 or sys.argv[2] not in ('on', 'off'):
            print('请使用 --voice-eq on 或 --voice-eq off。', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(0 if set_voice_filter(sys.argv[2] == 'on') else 1)
    elif sys.argv[1:2] == ['--watch-charge']:
        arg = sys.argv[2] if len(sys.argv) == 3 else '120' if len(sys.argv) == 2 else ''
        if not re.fullmatch(r'[0-9]{1,3}', arg) or not 1 <= int(arg) <= 360:
            print('观察时长必须为 1–360 分钟。', file=sys.stderr)
            raise SystemExit(2)
        raise SystemExit(watch_charge(int(arg)))
    elif sys.argv[1:] == ['--watch-fn']:
        raise SystemExit(0 if watch_fn() else 1)
    elif sys.argv[1:] == ['--oem-status']:
        jl = firmware_path()
        if jl is None:
            print('固件模块未连接。')
            raise SystemExit(1)
        print('固件档位', FIRMWARE_MODES.get(read(jl/'firmware_mode'), NA))
        print('固件诊断寄存器')
        print(read(jl/'oem_registers') or '当前模块未提供')
        print('WMI 事件', oem_event(jl) or '未启用监听')
        keylight = keyboard_backlight()
        if keylight:
            level = num(keylight/'brightness')
            changed = num(keylight/'brightness_hw_changed')
            print('键盘当前亮度', level if level is not None else NA)
            effect = read(jl/'keyboard_effect')
            if effect in KEYBOARD_EFFECTS:
                print('键盘灯效', KEYBOARD_EFFECTS[effect])
            rgb = read_keyboard_color(jl/'keyboard_rgb')
            if rgb is not None:
                print('键盘当前颜色', keyboard_color_hex(rgb))
            print('最近一次 Fn 亮度通知', changed if changed is not None else '本次连接后尚未捕获')
    elif '--status' in sys.argv:
        old = cpu_ticks()
        time.sleep(.35)
        rows, profile = snapshot(old)
        print('系统模式',PROFILES.get(profile,NA))
        for k,v in rows.items():
            print(k,v)
    else:
        gui()
