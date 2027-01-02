#!/bin/bash
set -eu
cd "$(dirname "$0")"
if ! command -v cargo >/dev/null 2>&1; then
    if [ -f "$HOME/dev-tools/rust/cargo/env" ]; then
        . "$HOME/dev-tools/rust/cargo/env"
    else
        echo "未找到 cargo。请先安装 Rust 工具链或启用 ~/dev-tools/rust/cargo/env。" >&2
        exit 1
    fi
fi
exec cargo run --release -- "$@"
