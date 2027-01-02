#!/bin/bash
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
root="$PWD"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' panel/Cargo.toml | head -n 1)"
if [ -z "$version" ]; then
    echo "无法从 panel/Cargo.toml 读取版本号。" >&2
    exit 1
fi
arch="amd64"
if [ "$(uname -m)" != x86_64 ]; then
    echo "此脚本只构建 Linux x86_64 安装包。" >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    if [ -f "$HOME/dev-tools/rust/cargo/env" ]; then
        # shellcheck disable=SC1091
        . "$HOME/dev-tools/rust/cargo/env"
    else
        echo "未找到 cargo。请先安装 Rust 工具链后重试。" >&2
        exit 1
    fi
fi

target="${CARGO_TARGET_DIR:-$root/panel/target}"
# Keep local checkout and dependency-cache paths out of the published binary.
remap_flags="--remap-path-prefix=$HOME=/build/home"$'\x1f'"--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/build/cargo"$'\x1f'"--remap-path-prefix=$root=/build/project"
if [ -z "${CARGO_ENCODED_RUSTFLAGS:-}" ] && [ -n "${RUSTFLAGS:-}" ]; then
    read -r -a rustflags <<< "$RUSTFLAGS"
    printf -v CARGO_ENCODED_RUSTFLAGS '%s\x1f' "${rustflags[@]}"
    CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%$'\x1f'}"
fi
CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$'\x1f'}$remap_flags" \
    cargo build --release --locked --manifest-path panel/Cargo.toml --target-dir "$target"
bin="$target/release/jiaolong-panel"
if [ ! -x "$bin" ]; then
    echo "未找到编译产物：$bin" >&2
    exit 1
fi

out="$root/dist"
mkdir -p "$out"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

# ---- .deb ----
debroot="$stage/deb"
mkdir -p \
    "$debroot/DEBIAN" \
    "$debroot/usr/bin" \
    "$debroot/usr/lib/systemd/user" \
    "$debroot/etc/systemd/user/graphical-session.target.wants" \
    "$debroot/etc/xdg/autostart" \
    "$debroot/usr/share/applications" \
    "$debroot/usr/share/icons/hicolor/256x256/apps" \
    "$debroot/usr/share/doc/jiaolong-panel"

install -m 755 "$bin" "$debroot/usr/bin/jiaolong-panel"
install -m 644 packaging/jiaolong-panel.png "$debroot/usr/share/icons/hicolor/256x256/apps/jiaolong-panel.png"
install -m 644 packaging/jiaolong-lab.desktop "$debroot/usr/share/applications/jiaolong-lab.desktop"
install -m 644 packaging/jiaolong-extras.desktop "$debroot/etc/xdg/autostart/jiaolong-extras.desktop"
install -m 644 packaging/jiaolong-mode-osd.service "$debroot/usr/lib/systemd/user/jiaolong-mode-osd.service"
ln -s /usr/lib/systemd/user/jiaolong-mode-osd.service \
    "$debroot/etc/systemd/user/graphical-session.target.wants/jiaolong-mode-osd.service"
install -m 644 panel/README.md "$debroot/usr/share/doc/jiaolong-panel/README.md"
install -m 644 panel/LICENSE "$debroot/usr/share/doc/jiaolong-panel/LICENSE"
install -m 644 packaging/copyright "$debroot/usr/share/doc/jiaolong-panel/copyright"

installed_size="$(du -sk "$debroot/usr" "$debroot/etc" | awk '{sum += $1} END {print sum}')"
cat > "$debroot/DEBIAN/control" <<EOF
Package: jiaolong-panel
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: zhuangyongzheng123-web <342306741+zhuangyongzheng123-web@users.noreply.github.com>
Installed-Size: $installed_size
Depends: libc6 (>= 2.39), libgcc-s1 (>= 4.2), pkexec, systemd, x11-xserver-utils
Recommends: power-profiles-daemon, wmctrl, switcheroo-control, mesa-utils, vulkan-tools, pulseaudio-utils, desktop-file-utils
Description: Rust control panel for MECHREVO Jiaolong 16 Pro laptops
 Full-featured control panel for the Jiaolong 16 Pro on Linux:
 performance and fan monitoring, firmware and Linux power modes,
 CPU frequency limit, keyboard lighting, battery charge limit,
 camera and Fn lock, GPU MUX and launcher, renderer checks,
 desktop automation, PipeWire voice filter and Cinnamon mode OSD.
EOF
chmod 644 "$debroot/DEBIAN/control"
(
    cd "$debroot"
    find usr etc -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums
)
chmod 644 "$debroot/DEBIAN/md5sums"
dpkg-deb --root-owner-group --build "$debroot" "$out/jiaolong-panel_${version}_${arch}.deb"

# ---- AppImage ----
appdir="$stage/JiaolongPanel.AppDir"
mkdir -p \
    "$appdir/usr/bin" \
    "$appdir/usr/share/applications" \
    "$appdir/usr/share/icons/hicolor/256x256/apps" \
    "$appdir/usr/share/doc/jiaolong-panel"

install -m 755 "$bin" "$appdir/usr/bin/jiaolong-panel"
install -m 644 packaging/jiaolong-panel.png "$appdir/jiaolong-panel.png"
install -m 644 packaging/jiaolong-panel.png "$appdir/.DirIcon"
install -m 644 packaging/jiaolong-panel.png "$appdir/usr/share/icons/hicolor/256x256/apps/jiaolong-panel.png"
sed 's|^Exec=.*|Exec=jiaolong-panel|' packaging/jiaolong-lab.desktop > "$appdir/jiaolong-lab.desktop"
sed -i "/^Exec=/a X-AppImage-Version=$version" "$appdir/jiaolong-lab.desktop"
install -m 644 "$appdir/jiaolong-lab.desktop" "$appdir/usr/share/applications/jiaolong-lab.desktop"
install -m 644 panel/README.md "$appdir/usr/share/doc/jiaolong-panel/README.md"
install -m 644 panel/LICENSE "$appdir/usr/share/doc/jiaolong-panel/LICENSE"
install -m 644 packaging/copyright "$appdir/usr/share/doc/jiaolong-panel/copyright"

cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
set -eu
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/jiaolong-panel" "$@"
EOF
chmod 755 "$appdir/AppRun"

appimagetool="${APPIMAGETOOL:-}"
if [ -z "$appimagetool" ]; then
    if command -v appimagetool >/dev/null 2>&1; then
        appimagetool="$(command -v appimagetool)"
    else
        cache="${XDG_CACHE_HOME:-$HOME/.cache}/jiaolong-panel/appimagetool-x86_64.AppImage"
        mkdir -p "$(dirname "$cache")"
        if [ ! -x "$cache" ]; then
            curl -L --fail --silent --show-error -o "$cache" \
                "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
            chmod +x "$cache"
        fi
        appimagetool="$cache"
    fi
fi
APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}" \
    ARCH=x86_64 VERSION="$version" \
    "$appimagetool" "$appdir" "$out/jiaolong-panel-${version}-x86_64.AppImage"

(
    cd "$out"
    sha256sum "jiaolong-panel_${version}_${arch}.deb" "jiaolong-panel-${version}-x86_64.AppImage" > SHA256SUMS
)
echo "已生成发布包："
ls -lh "$out"
