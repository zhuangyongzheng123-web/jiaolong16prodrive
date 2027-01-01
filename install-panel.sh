#!/bin/bash
set -eu
cd "$(dirname "$0")"
dir="$HOME/.local/share/jiaolong-lab"
menu="$HOME/.local/share/applications"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
mkdir -p "$dir" "$menu" "$autostart"
install -m 755 panel/jiaolong.py "$dir/"
install -m 644 panel/extras.py panel/extras_ui.py panel/cpu_limit.py panel/mode_osd.py "$dir/"
install -m 644 panel/LICENSE panel/voice-filter.conf "$dir/"
cat > "$menu/jiaolong-lab.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=蛟龙控制面板
Comment=管理蛟龙的性能、键盘灯、屏幕和电池设置
Exec=/usr/bin/python3 "$dir/jiaolong.py"
Icon=utilities-system-monitor
Terminal=false
Categories=System;Monitor;
Keywords=MECHREVO;Jiaolong;机械革命;蛟龙;
EOF
desktop-file-validate "$menu/jiaolong-lab.desktop"

cat > "$autostart/jiaolong-extras.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=蛟龙桌面联动
Exec=/usr/bin/python3 "$dir/extras.py" --login
Terminal=false
OnlyShowIn=X-Cinnamon;
EOF
desktop-file-validate "$autostart/jiaolong-extras.desktop"

units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
install -D -m 644 panel/jiaolong-mode-osd.service "$units/jiaolong-mode-osd.service"
if systemctl --user daemon-reload; then
    systemctl --user enable jiaolong-mode-osd.service
    if systemctl --user is-active --quiet graphical-session.target; then
        systemctl --user restart jiaolong-mode-osd.service
    fi
fi
