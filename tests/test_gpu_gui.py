"""Exercise the tuning and GPU dialogs on an existing GTK display without accepting changes."""
from pathlib import Path
import sys

import gi
gi.require_version('Gtk','3.0')
from gi.repository import Gtk, GLib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'panel'))
import jiaolong as j

checks = []


def descendants(widget):
    yield widget
    if isinstance(widget, Gtk.Container):
        for child in widget.get_children():
            yield from descendants(child)


def dismiss(which):
    dialogs = [w for w in Gtk.Window.list_toplevels() if isinstance(w, Gtk.Dialog) and w.is_visible()]
    if dialogs:
        dialog = dialogs[0]
        if which == '模式':
            buttons = [w.get_label() for w in descendants(dialog) if isinstance(w, Gtk.Button)]
            checks.append('下次启动用独显直连' in buttons or '下次启动用混合模式' in buttons)
        elif which == 'CPU':
            checks.append(any(isinstance(w, Gtk.SpinButton) for w in descendants(dialog)))
        else:
            choices = [w.get_active_id() for w in descendants(dialog) if isinstance(w, Gtk.ComboBoxText)]
            checks.append('nvidia' in choices)
        dialog.response(Gtk.ResponseType.CANCEL)
    return False


def open_dialog(caption, which):
    for win in Gtk.Window.list_toplevels():
        if win.get_title() != '蛟龙控制面板':
            continue
        for button in descendants(win):
            if isinstance(button, Gtk.Button) and button.get_label() == caption:
                GLib.timeout_add(80, dismiss, which)
                button.clicked()
                return False
    return False


def finish():
    Gtk.main_quit()
    return False


GLib.timeout_add(160, open_dialog, '整机显卡模式', '模式')
GLib.timeout_add(430, open_dialog, '指定显卡启动应用', '应用')
GLib.timeout_add(680, open_dialog, 'CPU 频率上限', 'CPU')
GLib.timeout_add(1100, finish)
j.gui()
assert checks == [True, True, True], checks
print('GPU and CPU tuning dialogs opened and canceled safely')
