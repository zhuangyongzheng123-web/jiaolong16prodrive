"""Exercise the privileged helper without accessing real efivarfs."""
import importlib.machinery
import importlib.util
from pathlib import Path
import tempfile
from unittest.mock import patch

source = Path(__file__).resolve().parents[1]/'gpu/jiaolong-gpu-mode'
loader = importlib.machinery.SourceFileLoader('mode', str(source))
spec = importlib.util.spec_from_loader(loader.name, loader)
m = importlib.util.module_from_spec(spec)
loader.exec_module(m)

before = m.ATTR + bytes(180)
door = m.ATTR + b'\x01'
after = m.changed(before, 1)
assert len(after) == len(before) == 184
assert [i for i, (a, b) in enumerate(zip(before, after)) if a != b] == [102]


def fails(callback, exc=m.ModeError):
    try:
        callback()
    except exc:
        return
    raise AssertionError('expected refusal')


with patch.object(m, 'BASELINE', m.digest(before)):
    assert m.validate(before, door) == 0
    assert m.validate(after, door) == 1
    for bad in (before[1:], b'\x06'+before[1:], m.changed(before, 2),
                before[:150]+b'\x01'+before[151:]):
        fails(lambda: m.validate(bad, door))
    fails(lambda: m.validate(before, door[:-1]+b'\0'))

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    var, gate = root/'var', root/'door'
    var.write_bytes(before)
    gate.write_bytes(door)
    on = [True]

    def immutable(path):
        assert path == var
        return on[0]

    def change_flag(path, target):
        assert path == var
        on[0] = target

    def write_blob(data):
        assert not on[0]
        var.write_bytes(data)

    with (patch.object(m, 'VAR', var), patch.object(m, 'DOOR', gate),
          patch.object(m, 'STORE', root), patch.object(m, 'immutable', immutable),
          patch.object(m, 'set_immutable', change_flag), patch.object(m, 'write_blob', write_blob)):
        backup = m.backup(before, door)
        assert (backup/'variable.bin').read_bytes() == before
        assert (backup/'door.bin').read_bytes() == door
        assert backup.stat().st_mode & 0o777 == 0o700
        m.apply(before, door, after)
        assert var.read_bytes() == after and gate.read_bytes() == door and on[0]
        m.apply(after, door, before)
        assert var.read_bytes() == before and on[0]
        fails(lambda: m.apply(after, door, before))  # stale value
        assert var.read_bytes() == before and on[0]
        with patch.object(m, 'write_blob', side_effect=OSError('write rejected')):
            fails(lambda: m.apply(before, door, after))
            assert var.read_bytes() == before and on[0]

        def write_then_error(data):
            write_blob(data)
            if data == after:
                raise OSError('write committed with error')

        with patch.object(m, 'write_blob', side_effect=write_then_error):
            fails(lambda: m.apply(before, door, after))
            assert var.read_bytes() == before and on[0]
        with (patch.object(m, 'lock'), patch.object(m, 'preflight', return_value=(before, door, 0)),
              patch.object(m.os, 'geteuid', return_value=0), patch.object(m, 'apply') as apply):
            fails(lambda: m.main(['set', 'discrete', '--expect', 'stale']))
            assert m.main(['set', 'hybrid', '--expect', m.digest(before)]) == 0
            apply.assert_not_called()

print('GPU firmware offline tests OK')
