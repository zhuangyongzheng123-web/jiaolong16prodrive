"""Validated amd-pstate frequency ceilings with readback and rollback."""
import fcntl
from pathlib import Path
import re
import sys

CPUFREQ = Path('/sys/devices/system/cpu/cpufreq')


def policies():
    result = {}
    for path in sorted(CPUFREQ.glob('policy[0-9]*')):
        if not re.fullmatch(r'policy[0-9]+', path.name):
            continue
        if (path/'scaling_driver').read_text().strip() != 'amd-pstate-epp':
            raise ValueError('CPU 调频驱动与面板不兼容。')
        low = int((path/'scaling_min_freq').read_text())
        high = int((path/'cpuinfo_max_freq').read_text())
        ceiling = path/'scaling_max_freq'
        current = int(ceiling.read_text())
        if not 0 < low <= current <= high:
            raise ValueError('CPU 调频范围异常。')
        result[ceiling] = (low, high, current)
    if not result:
        raise ValueError('未找到 CPU 调频策略。')
    return result


def apply(value):
    # Serialize operations from separate panel windows. The directory belongs to root.
    with Path('/run').joinpath('jiaolong-cpu-limit.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        return apply_locked(value)


def apply_locked(value):
    before = policies()
    targets = {path: high if value == 'default' else int(value)
               for path, (_, high, _) in before.items()}
    if any(not before[path][0] <= limit <= before[path][1] for path, limit in targets.items()):
        raise ValueError('所选频率超出当前调频范围。')
    attempted = []
    try:
        for path, target in targets.items():
            if target != before[path][2]:
                attempted.append(path)
                path.write_text(f'{target}\n')
        after = policies()
        if {path: state[2] for path, state in after.items()} != targets:
            raise ValueError('CPU 频率上限未通过回读。')
    except (OSError, ValueError) as operation_error:
        failed = []
        for path in reversed(attempted):
            old = before[path][2]
            try:
                if int(path.read_text()) == targets[path]:
                    path.write_text(f'{old}\n')
                if int(path.read_text()) != old:
                    failed.append(path.parent.name)
            except (OSError, ValueError):
                failed.append(path.parent.name)
        if failed:
            raise ValueError(f'请检查频率上限，未确认恢复 {", ".join(failed)}。') from operation_error
        raise
    return len(targets)


if __name__ == '__main__':
    try:
        if len(sys.argv) != 2 or not re.fullmatch(r'default|[0-9]{1,8}', sys.argv[1]):
            raise ValueError('请输入 kHz 上限，或用 default 恢复硬件上限。')
        total = apply(sys.argv[1])
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        raise SystemExit(1)
    print(f'已确认 {total} 组 CPU 调频策略。')
