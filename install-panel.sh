#!/bin/bash
set -eu
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null 2>&1; then
    if [ -f "$HOME/dev-tools/rust/cargo/env" ]; then
        # shellcheck disable=SC1091
        . "$HOME/dev-tools/rust/cargo/env"
    else
        echo "未找到 cargo。请先安装 Rust 工具链（例如 rustup）后重试。" >&2
        exit 1
    fi
fi

cargo build --release --locked --manifest-path panel/Cargo.toml

dir="$HOME/.local/share/jiaolong-lab"
menu="$HOME/.local/share/applications"
autostart="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$dir" "$menu" "$autostart" "$units"

install -m 755 panel/target/release/jiaolong-panel "$dir/jiaolong-panel"
install -m 644 panel/LICENSE "$dir/LICENSE"
rm -rf "$dir/__pycache__"
rm -f "$dir"/{jiaolong.py,extras.py,extras_ui.py,cpu_limit.py,mode_osd.py,voice-filter.conf}

cat > "$menu/jiaolong-lab.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=蛟龙控制面板
Comment=管理蛟龙的性能、键盘灯、屏幕和电池设置
Exec="$dir/jiaolong-panel"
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
Exec="$dir/jiaolong-panel" --extras-daemon --login
Terminal=false
OnlyShowIn=X-Cinnamon;
EOF
desktop-file-validate "$autostart/jiaolong-extras.desktop"

install -m 644 panel/jiaolong-mode-osd.service "$units/jiaolong-mode-osd.service"
if systemctl --user daemon-reload; then
    systemctl --user enable jiaolong-mode-osd.service
    if systemctl --user is-active --quiet graphical-session.target; then
        systemctl --user restart jiaolong-mode-osd.service
    fi
fi

echo "已安装到 $dir/jiaolong-panel"
