from pathlib import Path
from tempfile import TemporaryDirectory
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'panel'))
from mode_osd import ModeMonitor

with TemporaryDirectory() as tmp:
    hwmon = Path(tmp)
    event = hwmon / 'oem_event'
    cached = hwmon / 'firmware_mode'
    registers = hwmon / 'oem_registers'
    event.write_text('1 0x000000b0')
    cached.write_text('balanced')
    registers.write_text('0727 00\n0751 20\n')
    monitor = ModeMonitor()
    assert monitor.update(hwmon, 1) is None  # No replay on startup.
    event.write_text('2 0x0000003b')
    assert monitor.update(hwmon, 2) is None
    event.write_text('3 0x000000b0')
    assert monitor.update(hwmon, 3) is None
    registers.write_text('0727 00\n0751 30\n')
    assert monitor.update(hwmon, 3.25) == 'turbo'  # Cached sysfs value is still balanced.
    assert monitor.update(hwmon, 3.5) is None
    cached.write_text('turbo')
    assert monitor.update(hwmon, 3.75) is None
    cached.write_text('office')
    registers.write_text('0727 00\n0751 a0\n')
    assert monitor.update(hwmon, 4) == 'office'  # Firmware transition without a key event.
    cached.write_text('invalid')
    registers.write_text('0727 unavailable\n0751 30\n')
    assert monitor.update(hwmon, 5, fast=True) is None
    cached.write_text('turbo')
    assert monitor.update(hwmon, 5.125, fast=True) == 'turbo'
    assert monitor.update(None, 6) is None
    event.write_text('0 0x00000000')
    registers.write_text('0727 00\n0751 30\n')
    assert monitor.update(hwmon, 7) is None

print('OSD passes startup, key filtering, fresh mode, deduplication and reconnect checks')
