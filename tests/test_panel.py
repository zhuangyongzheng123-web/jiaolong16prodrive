from pathlib import Path
from unittest.mock import patch
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'panel'))
import jiaolong as j

with patch.object(j,'run') as cmd:
    for v in ('','suspended','suspending','unsupported'):
        with patch.object(j,'read',return_value=v):
            j.gpu_info(Path('/dummy'))
    cmd.assert_not_called()
    cmd.return_value='RTX 5060, 44, 0, [N/A], 0, 8151, 80'
    with patch.object(j,'read',return_value='active'):
        assert j.gpu_info(Path('/dummy'))==['RTX 5060','44 °C','0%','当前功率上限 80 W','显存 0 / 8151 MiB']
    cmd.reset_mock()
    cmd.return_value=None
    rows,_=j.snapshot(j.cpu_ticks())
    assert all('set' not in c.args for c in cmd.call_args_list)
    assert '暂无转速' in rows.get('固件与风扇','') or '双风扇' in rows
with patch.object(j,'read') as mock_read:
    for value in ('', 'bad', '2 garbage', '-1 0x00000001'):
        mock_read.return_value = value
        assert j.oem_event(Path('/fake')) is None
    mock_read.return_value = '0 0x00000000'
    assert j.oem_event(Path('/fake')) == '尚未记录事件'
    mock_read.return_value = '3 0x000000b0'
    assert j.oem_event(Path('/fake')) == '3 次，最近事件 0x000000b0'

from tempfile import TemporaryDirectory
with TemporaryDirectory() as temp:
    root = Path(temp)
    mode = root/'firmware_mode'
    mode.write_text('balanced\n')
    with patch.object(j,'firmware_path',return_value=root), patch.object(j,'authorized_command') as auth:
        def simulate_write(*args, value):
            assert args == ('/usr/bin/tee', str(mode))
            mode.write_text(value)
            return True
        auth.side_effect = simulate_write
        assert not j.set_firmware_mode('custom')
        auth.assert_not_called()
        assert j.set_firmware_mode('office')
        assert mode.read_text() == 'office\n'
        mode.chmod(0o444)
        auth.reset_mock()
        assert not j.set_firmware_mode('turbo')
        auth.assert_not_called()

with TemporaryDirectory() as temp:
    root = Path(temp)
    (root/'power_supply/AC0').mkdir(parents=True)
    (root/'power_supply/AC0/online').write_text('1\n')
    (root/'firmware_mode').write_text('balanced\n')
    control = root/'fan_boost_test'
    control.write_text('baseline 0 0 peak 5615 5085 boost-bit-reset 1\n')
    with patch.object(j,'SYS',root), patch.object(j,'firmware_path',return_value=root), patch.object(j,'authorized_command',return_value=True) as auth:
        assert j.run_fan_test()
        auth.assert_called_once_with('/usr/bin/tee',str(control),value='1\n')
        control.write_text('baseline 0 0 peak 600 5000 boost-bit-reset 0\n')
        assert not j.run_fan_test()
        control.write_text('baseline 0 0 peak 600 100 boost-bit-reset 1\n')
        assert not j.run_fan_test()

with TemporaryDirectory() as temp:
    root = Path(temp)
    light = root/'leds/jiaolong::kbd_backlight'
    light.mkdir(parents=True)
    (light/'max_brightness').write_text('4\n')
    control = light/'brightness'
    control.write_text('2\n')
    with patch.object(j,'SYS',root), patch.object(j,'logind_brightness',return_value=True) as set_light, patch.object(j,'authorized_command') as auth:
        assert j.keyboard_backlight() == light
        assert not j.set_keyboard_level(5)
        assert not j.set_keyboard_level(-1)
        assert j.set_keyboard_level(0)
        set_light.assert_called_once_with(light,'leds',0)
        auth.assert_not_called()
        set_light.return_value = False
        auth.return_value = True
        assert j.set_keyboard_level(2)
        auth.assert_called_once_with('/usr/bin/tee',str(control),value='2\n')
        auth.reset_mock()
        assert not j.set_keyboard_level(3)

with TemporaryDirectory() as temp:
    root = Path(temp)
    rgb = root/'keyboard_rgb'
    rgb.write_text('0 50 50\n')
    with patch.object(j,'firmware_path',return_value=root), patch.object(j,'authorized_command') as auth:
        def apply_color(*args, value):
            assert args == ('/usr/bin/tee', str(rgb))
            rgb.write_text(value)
            return True
        auth.side_effect = apply_color
        assert j.read_keyboard_color(rgb) == (0,50,50)
        assert j.keyboard_color_hex((0,50,50)) == '#00FFFF'
        assert not j.set_keyboard_color((0,0,0))
        assert not j.set_keyboard_color((51,0,0))
        auth.assert_not_called()
        assert j.set_keyboard_color((50,0,0))
        assert j.read_keyboard_color(rgb) == (50,0,0)
        rgb.write_text('50 x 0\n')
        assert j.read_keyboard_color(rgb) is None
print('Panel checks OK')

assert j.display_modes(None) == []
assert j.display_modes('''Screen 0: minimum 8 x 8, current 4096 x 2560
DP-0 connected primary 4096x2560+0+0
   2560x1600     60.00 + 180.00*
DP-1 disconnected
   1920x1080     75.00*
HDMI-0 connected 1920x1080+0+0
   1920x1080     59.94*+  60.00
''') == [('DP-0', '2560x1600', 180.0), ('HDMI-0', '1920x1080', 59.94)]
with patch.object(j.subprocess, 'Popen') as spawn:
    assert not j.open_cinnamon_settings('anything')
    spawn.assert_not_called()
    for page in j.CINNAMON_PANELS:
        assert j.open_cinnamon_settings(page)
        assert spawn.call_args.args[0] == ('/usr/bin/cinnamon-settings', page)
print('Display and Cinnamon settings checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    mode = root/'keyboard_effect'
    mode.write_text('static\n')
    with patch.object(j, 'firmware_path', return_value=root), patch.object(j, 'keyboard_backlight', return_value=root), patch.object(j, 'authorized_command') as auth:
        def apply_effect(*args, value):
            assert args == ('/usr/bin/tee', str(mode))
            mode.write_text(value)
            return True
        auth.side_effect = apply_effect
        (root/'brightness').write_text('0\n')
        assert not j.set_keyboard_effect('wave')
        assert not j.set_keyboard_effect('rainbow')
        auth.assert_not_called()
        (root/'brightness').write_text('2\n')
        assert j.set_keyboard_effect('rainbow')
        assert j.set_keyboard_effect('breathing')
        (root/'brightness').write_text('0\n')
        assert j.set_keyboard_effect('static')
print('Keyboard effect control checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    usb = root/'usb'
    source = usb/'1-2'
    source.mkdir(parents=True)
    videos = root/'video4linux'
    videos.mkdir()
    with patch.object(j, 'USB', usb), patch.object(j, 'SYS', root):
        assert '未检测到' in j.camera_status()
        (source/'idVendor').write_text('2b7e\n')
        (source/'idProduct').write_text('b651\n')
        assert '暂无视频设备' in j.camera_status()
        (source/'video0').mkdir()
        (videos/'video0').symlink_to(source/'video0')
        assert '可由应用调用' in j.camera_status()
print('Internal webcam detection checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    cam = root/'webcam_power'
    cam.write_text('0\n')
    with patch.object(j, 'firmware_path', return_value=root), patch.object(j, 'authorized_command') as auth, patch.object(j, 'camera_presence', return_value='video'):
        def apply_power(*args, value):
            assert args == ('/usr/bin/tee', str(cam))
            cam.write_text(value)
            return True
        auth.side_effect = apply_power
        assert not j.set_camera_power('1')
        auth.assert_not_called()
        assert j.set_camera_power(1)

session = j.ChargeSession(80)
for now in (0, 120, 240):
    assert session.observe(now, 1, 80, 100, 'Full', 0) == 'waiting'
assert session.observe(300, 1, 80, 78, 'Charging', 1750000) == 'charging'
assert session.observe(315, 1, 80, 80, 'Not charging', 0) == 'observing-stop'
for now in range(330, 435, 15):
    assert session.observe(now, 1, 80, 80, 'Not charging', 0) == 'observing-stop'
assert session.observe(435, 1, 80, 80, 'Not charging', 0) == 'stopped'
assert session.observe(475, 1, 80, 80, 'Not charging', 0) == 'waiting'
assert session.observe(490, 0, 80, 80, 'Discharging', 1000000) == 'waiting'
assert session.observe(505, 1, 80, 78, 'Charging', 1750000) == 'charging'
assert session.observe(520, 1, 80, 82, 'Charging', 1750000) == 'above-limit'
assert session.observe(535, 1, 85, 80, 'Not charging', 0) == 'limit-changed'
print('Webcam power and battery charging observation checks OK')

with patch.object(j, 'voice_filter_ready', return_value=True), patch.object(j, 'voice_filter_active', return_value=False), patch.object(j, 'run') as command:
    command.side_effect = ['', '77\tjiaolong_voice_eq\tPipeWire\tfloat32le']
    assert j.set_voice_filter(True)
    assert command.call_args_list[0].args[:3] == ('systemd-run', '--user', '--collect')
    command.reset_mock()
    assert j.set_voice_filter(False)
    command.assert_not_called()
print('PipeWire voice preset checks OK')

gpu_report = '''Device: 0
  Environment: __NV_PRIME_RENDER_OFFLOAD=1 VK_LOADER_DRIVERS_SELECT=*nvidia*

Device: 3
  Environment: DRI_PRIME=pci-0000_65_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*
'''
assert j.switcheroo_devices(gpu_report) == {'nvidia': '0', 'amd': '3'}
assert j.switcheroo_devices(gpu_report + gpu_report) == {}
assert j.switcheroo_devices('') == {}
with patch.object(j, 'run', return_value=gpu_report), patch.object(j.subprocess, 'run') as start:
    start.return_value.returncode = 12
    assert j.launch_on_gpu('amd', ['game', '--safe']) == 12
    start.assert_called_once_with(('switcherooctl', 'launch', '-g', '3', 'game', '--safe'))
print('Vulkan GPU selection checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    (root/'boost').write_text('1\n')
    for name in ('policy0', 'policy1'):
        p = root/name
        p.mkdir()
        (p/'boost').write_text('1\n')
        (p/'scaling_driver').write_text('amd-pstate-epp\n')
    with patch.object(j, 'CPUFREQ', root), patch.object(j, 'authorized_command') as auth:
        def write_boost(*args, value):
            assert args == ('/usr/bin/tee', str(root/'boost'))
            for f in (root/'boost', *root.glob('policy*/boost')):
                f.write_text(value)
            return True
        auth.side_effect = write_boost
        assert j.cpu_boost_state() == 1
        assert not j.set_cpu_boost(2)
        auth.assert_not_called()
        assert j.set_cpu_boost(0)
        assert j.cpu_boost_state() == 0
        (root/'policy0/boost').write_text('1\n')
        assert j.cpu_boost_state() is None
        auth.reset_mock()
        assert not j.set_cpu_boost(1)
        auth.assert_not_called()

with TemporaryDirectory() as temp:
    root = Path(temp)
    (root/'power_supply/AC0').mkdir(parents=True)
    (root/'power_supply/AC0/online').write_text('1\n')
    (root/'firmware_mode').write_text('balanced\n')
    control = root/'fan_boost_test'
    control.write_text('baseline 1800 1700 peak 5600 5000 boost-bit-reset 1\n')
    version = root/'version'
    with patch.object(j, 'SYS', root), patch.object(j, 'firmware_path', return_value=root), patch.object(j, 'MODULE_VERSION', version), patch.object(j, 'authorized_command', return_value=True) as auth:
        version.write_text('0.10\n')
        assert not j.run_fan_test(30)
        auth.assert_not_called()
        version.write_text('0.11\n')
        assert j.run_fan_test(30)
        auth.assert_called_once_with('/usr/bin/tee', str(control), value='30\n')
print('CPU boost and 30-second cooling checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    control = root/'fn_lock'
    control.write_text('0\n')
    with patch.object(j, 'firmware_path', return_value=root), patch.object(j, 'authorized_command') as auth:
        assert j.fn_lock_state() == 0
        assert not j.set_fn_lock(True)
        assert not j.set_fn_lock(2)
        auth.assert_not_called()
        auth.return_value = True
        assert not j.set_fn_lock(1)  # Authorization by itself is insufficient.
        def simulate_fn(*args, value):
            assert args == ('/usr/bin/tee', str(control))
            control.write_text(value)
            return True
        auth.side_effect = simulate_fn
        assert j.set_fn_lock(1) and j.fn_lock_state() == 1
        control.chmod(0o444)
        auth.reset_mock()
        assert not j.set_fn_lock(0)
        auth.assert_not_called()

with TemporaryDirectory() as temp:
    root = Path(temp)
    dmi = root/'dmi'
    dmi.mkdir()
    for key, value in {
        'sys_vendor': 'MECHREVO', 'product_name': 'JIAOLONG Series',
        'product_family': 'HPT_FP8', 'board_name': 'JIAOLONG Series-XxHP45xx-B2',
        'bios_version': 'N.1.10MRO17', 'ec_firmware_release': '1.33',
    }.items():
        (dmi/key).write_text(value)
    door = root/f'OemMagicDoor-{j.OEM_MODE_GUID}'
    var = root/f'OemMagicVariable-{j.OEM_MODE_GUID}'
    attributes = b'\x07\x00\x00\x00'
    door.write_bytes(attributes + b'\x01')
    with patch.object(j, 'DMI', dmi), patch.object(j, 'EFI_VARS', root):
        assert j.gpu_mux_hint() is None
        for code in (0, 1, 2, 255):
            var.write_bytes(attributes + bytes(98) + bytes([code]) + bytes(81))
            assert j.gpu_mux_hint() == code
        var.write_bytes(attributes + bytes(181))
        assert j.gpu_mux_hint() is None
        var.write_bytes(attributes + bytes(180))
        door.write_bytes(attributes + b'\x00')
        assert j.gpu_mux_hint() is None
        door.write_bytes(attributes + b'\x01')
        (dmi/'board_name').write_text('YILONG Series-XxHP45xx-B2')
        assert j.gpu_mux_hint() is None
    with patch.object(j, 'SYS', root), patch.object(j, 'gpu_mux_hint', return_value=1):
        for card, vendor, status in (('card1', '0x1002', 'disconnected'), ('card2', '0x10de', 'connected')):
            connector = root/'drm'/f'{card}-eDP-1'
            connector.mkdir(parents=True)
            (connector/'status').write_text(status)
            device = root/'drm'/card/'device'
            device.mkdir(parents=True)
            (device/'vendor').write_text(vendor)
        assert j.internal_gpu_connectors() == [('card2-eDP-1', 'NVIDIA 独显')]
        assert '本机内屏接在 NVIDIA 独显' in j.gpu_mux_report()
        (root/'drm/card1-eDP-1/status').write_text('connected')
        (root/'drm/card2-eDP-1/status').write_text('disconnected')
        assert j.internal_gpu_connectors() == [('card1-eDP-1', 'AMD 核显')]
        assert '本机内屏接在 AMD 核显' in j.gpu_mux_report()
print('Fn Lock and firmware GPU mode checks OK')

with TemporaryDirectory() as temp:
    root = Path(temp)
    drm = root/'drm'
    drm.mkdir()
    lights = root/'backlight'
    lights.mkdir()
    for card, vendor, status, light_name in (
        ('card1', '0x10de', 'disconnected', 'nvidia_0'),
        ('card2', '0x1002', 'connected', 'amdgpu_bl2'),
    ):
        device = root/'devices'/card
        device.mkdir(parents=True)
        connector = device/'panel'
        connector.mkdir()
        (connector/'status').write_text(status)
        (device/'vendor').write_text(vendor)
        light = (connector if card == 'card2' else device)/light_name
        light.mkdir()
        (lights/light_name).symlink_to(light)
        (drm/card).mkdir()
        (drm/card/'device').symlink_to(device)
        (drm/f'{card}-eDP-1').symlink_to(connector)
    with patch.object(j, 'SYS', root):
        assert j.backlight() == lights/'amdgpu_bl2'
        (drm/'card1-eDP-1'/'status').write_text('connected')
        assert j.backlight() is None
        (drm/'card2-eDP-1'/'status').write_text('disconnected')
        assert j.backlight() == lights/'nvidia_0'
print('Hybrid-mode panel backlight selection OK')

with TemporaryDirectory() as temp:
    helper = Path(temp)/'helper'
    helper.touch()
    expected = 'a'*64
    from subprocess import CompletedProcess
    with patch.object(j,'MUX_HELPER',helper), patch.object(j.subprocess,'run') as execute:
        execute.return_value = CompletedProcess([],0,f'0 1 {expected}\n','')
        assert j.mux_plan('discrete') == ((0,1,expected),'')
        assert execute.call_args.args[0] == (str(helper),'plan','discrete')
        assert j.mux_plan('hybrid')[0] is None
        execute.return_value = CompletedProcess([],1,'','请接电')
        assert j.mux_plan('discrete') == (None,'请接电')
        execute.reset_mock()
        assert not j.stage_gpu_mode('discrete','stale')[0]
        execute.assert_not_called()
        execute.return_value = CompletedProcess([],0,'写后回读成功','')
        assert j.stage_gpu_mode('discrete',expected) == (True,'写后回读成功')
        assert execute.call_args.args[0] == ('/usr/bin/pkexec','--disable-internal-agent',
                                            str(helper),'set','discrete','--expect',expected)
with patch.object(j,'gpu_mux_hint',return_value=1), patch.object(j,'internal_gpu_connectors',
    return_value=[('card2-eDP-1','AMD 核显')]):
    assert '重启后再核对' in j.gpu_mux_report()

from unittest.mock import Mock
ctx = Mock()
assert j.gpu_app_context(ctx, {'DRI_PRIME':'pci-0000_65_00_0','PATH':'/not-used'}) is ctx
ctx.setenv.assert_called_once_with('DRI_PRIME','pci-0000_65_00_0')
ctx.unsetenv.assert_any_call('__NV_PRIME_RENDER_OFFLOAD')

with patch.object(j,'run') as cmd:
    cmd.side_effect = [
        'Device: 0\n  Environment: DRI_PRIME=pci-0000_65_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*\n'
        'Device: 1\n  Environment: __NV_PRIME_RENDER_OFFLOAD=1 VK_LOADER_DRIVERS_SELECT=*nvidia*\n',
        'OpenGL renderer string: AMD Radeon 780M Graphics',
        'OpenGL renderer string: NVIDIA GeForce RTX 5060 Laptop GPU',
    ]
    assert set(j.opengl_gpu_check()) == {'amd','nvidia'}
assert j.switcheroo_devices('Device: 2\n Environment: DRI_PRIME=pci-0000_65_00_0 '
                            'DRI_PRIME=pci-0000_01_00_0 VK_LOADER_DRIVERS_SELECT=*radeon*\n') == {}
print('GPU mode previews, authorization and renderer checks OK')
