from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'panel'))
import extras

with TemporaryDirectory() as tmp, patch.dict('os.environ', {'XDG_CONFIG_HOME': tmp}):
    assert extras.load_settings() == ({}, None)
    extras.save_settings({'FireFox': 'performance', 'nemo': 'power-saver',
                          'bad': [], 'invalid': 'balanced', '': 'performance'}, 0)
    assert extras.load_settings() == ({'firefox': 'performance', 'nemo': 'power-saver'}, 0)
    extras.config_path().write_text('{"rules": [], "login_brightness": true}')
    assert extras.load_settings() == ({}, None)
    extras.config_path().write_text('{')
    assert extras.load_settings() == ({}, None)

with patch.object(extras, 'command') as call:
    call.side_effect = ['_NET_ACTIVE_WINDOW(WINDOW): window id # 0x31',
                        'WM_CLASS(STRING) = "my-instance", "Firefox"']
    assert extras.active_class() == 'firefox'
    call.reset_mock(side_effect=True)
    call.return_value = '_NET_ACTIVE_WINDOW(WINDOW): window id # 0x0'
    assert extras.active_class() == ''
    assert call.call_count == 1
    assert extras.read_class('--help') == ''

events = []
def hold(app, mode):
    events.append(('hold', app, mode))
    return len(events)

def release(cookie):
    events.append(('release', cookie))

focus = extras.FocusProfiles(hold, release)
rules = {'browser': 'power-saver', 'game': 'performance'}
focus.update('game', rules)
focus.update('desktop', rules)
assert not events
for _ in range(3):
    focus.update('game', rules)
assert events == [('hold', 'game', 'performance')]
for _ in range(2):
    focus.update('browser', rules)
assert events[-2:] == [('release', 1), ('hold', 'browser', 'power-saver')]
focus.released(3)
for _ in range(3):
    focus.update('browser', rules)
assert len(events) == 3  # Manual override is respected until a stable focus change.
for _ in range(2):
    focus.update('', rules)
for _ in range(2):
    focus.update('browser', rules)
assert events[-1] == ('hold', 'browser', 'power-saver')
focus.update('browser', {})
assert events[-1] == ('release', 4)
print('Extras configuration, window matching, debounce, override and release checks OK')
