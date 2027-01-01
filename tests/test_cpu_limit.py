from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'panel'))
import cpu_limit

with TemporaryDirectory() as tmp, patch.object(cpu_limit, 'CPUFREQ', Path(tmp)):
    for idx, maximum in enumerate((4966640, 4800000)):
        policy = Path(tmp)/f'policy{idx}'
        policy.mkdir()
        for name, value in {'scaling_driver': 'amd-pstate-epp', 'scaling_min_freq': 1100000,
                            'cpuinfo_max_freq': maximum, 'scaling_max_freq': maximum}.items():
            (policy/name).write_text(str(value))
    initial = cpu_limit.policies()
    assert cpu_limit.apply_locked('3500000') == 2
    assert all(current == 3500000 for _, _, current in cpu_limit.policies().values())
    assert cpu_limit.apply_locked('default') == 2
    assert cpu_limit.policies() == initial

    try:
        cpu_limit.apply_locked('4900000')
    except ValueError:
        assert cpu_limit.policies() == initial
    else:
        raise AssertionError('out-of-range target accepted')

    second = Path(tmp)/'policy1/scaling_max_freq'
    original = Path.write_text

    def refuse_second(path, value):
        if path == second:
            raise PermissionError('simulated refusal')
        return original(path, value)

    with patch.object(Path, 'write_text', refuse_second):
        try:
            cpu_limit.apply_locked('3500000')
        except PermissionError:
            assert cpu_limit.policies() == initial
        else:
            raise AssertionError('partial write accepted')

print('CPU frequency limits, hardware reset, range rejection and partial-write rollback OK')
