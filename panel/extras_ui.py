"""Settings dialog for optional Jiaolong desktop automation."""
import os
from pathlib import Path
import subprocess
import sys

import extras


def start_monitor():
    subprocess.Popen((sys.executable, str(Path(extras.__file__).resolve())),
                     stdin=subprocess.DEVNULL, start_new_session=True)


def show(parent, Gtk, callbacks):
    dialog = Gtk.Dialog(title='原厂附加功能', transient_for=parent, modal=True)
    dialog.add_button('取消', Gtk.ResponseType.CANCEL)
    dialog.add_button('保存', Gtk.ResponseType.APPLY)
    dialog.set_default_size(550, 420)
    box = dialog.get_content_area()
    box.set_border_width(14)
    box.set_spacing(8)

    def line(text):
        label = Gtk.Label(label=text, xalign=0, wrap=True)
        box.add(label)
        return label

    rules, level = extras.load_settings()
    line('应用性能档位')
    line('前台应用匹配时临时使用 Linux 电源档位。切走、锁屏或退出会释放该档位。'
         '固件的办公、均衡和狂暴档保持独立。')
    list_model = Gtk.ListStore(str, str)
    view = Gtk.TreeView(model=list_model)
    for title, field in (('应用窗口类别', 0), ('档位', 1)):
        view.append_column(Gtk.TreeViewColumn(title, Gtk.CellRendererText(), text=field))

    def populate():
        list_model.clear()
        for name, mode in sorted(rules.items()):
            list_model.append((name, extras.PROFILES[mode]))

    populate()
    scroll = Gtk.ScrolledWindow(min_content_height=100)
    scroll.add(view)
    box.pack_start(scroll, True, True, 0)
    windows = Gtk.ComboBoxText()
    windows.set_hexpand(True)
    entry = Gtk.Entry(placeholder_text='或输入窗口类别（WM_CLASS）', max_length=128)

    def load_windows(*_):
        windows.remove_all()
        windows.append('', '选择已打开的应用窗口')
        for xid, title in extras.open_windows():
            windows.append(xid, title[:100])
        windows.set_active(0)

    windows.connect('changed', lambda combo: entry.set_text(extras.read_class(combo.get_active_id()))
                    if combo.get_active_id() else None)
    row = Gtk.Box(spacing=6)
    reload_button = Gtk.Button(label='刷新窗口列表')
    reload_button.connect('clicked', load_windows)
    row.add(windows)
    row.add(reload_button)
    box.add(row)
    row = Gtk.Box(spacing=6)
    row.pack_start(entry, True, True, 0)
    modes = Gtk.ComboBoxText()
    for mode, text in extras.PROFILES.items():
        modes.append(mode, text)
    modes.set_active_id('performance')
    row.add(modes)
    add = Gtk.Button(label='添加或更新')
    remove = Gtk.Button(label='删除选中')
    row.add(add)
    row.add(remove)
    box.add(row)
    feedback = line('')

    def add_rule(*_):
        name = extras.window_class(entry.get_text())
        if not name:
            feedback.set_text('请选择具有窗口类别的应用，或输入有效的类别。')
            return
        rules[name] = modes.get_active_id()
        populate()
        feedback.set_text('保存后生效。')

    def remove_rule(*_):
        model, selected = view.get_selection().get_selected()
        if selected:
            del rules[model[selected][0]]
            populate()
            feedback.set_text('保存后移除规则。')

    add.connect('clicked', add_rule)
    entry.connect('activate', add_rule)
    remove.connect('clicked', remove_rule)
    x11 = os.getenv('XDG_SESSION_TYPE') == 'x11'
    if x11:
        load_windows()
    else:
        feedback.set_text('应用联动需要 Cinnamon X11 会话。')
        for control in (add, windows, reload_button, entry, modes):
            control.set_sensitive(False)
    box.add(Gtk.Separator())
    row = Gtk.Box(spacing=8)
    row.add(Gtk.Label(label='登录后的键盘亮度'))
    levels = Gtk.ComboBoxText()
    levels.append('unchanged', '保持系统设置')
    for item in range(5):
        levels.append(str(item), '0（关灯）' if item == 0 else str(item))
    levels.set_active_id('unchanged' if level is None else str(level))
    row.add(levels)
    color = Gtk.Button(label='系统色彩管理')
    color.connect('clicked', lambda _: callbacks('color') or
                  feedback.set_text('无法打开系统色彩管理。'))
    row.pack_end(color, False, False, 0)
    box.add(row)
    line('亮度在登录桌面时应用到单区键盘，保留固件灯效和颜色。')
    dialog.show_all()
    while dialog.run() == Gtk.ResponseType.APPLY:
        selected = levels.get_active_id()
        try:
            extras.save_settings(rules, None if selected == 'unchanged' else int(selected))
            if x11 and rules:
                start_monitor()
        except OSError as error:
            feedback.set_text(f'无法启用设置：{error}')
        else:
            break
    dialog.destroy()
