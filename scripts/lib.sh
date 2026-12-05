#!/bin/sh
# Copyright (c) 2026 Star-Barsuk
# SPDX-License-Identifier: MIT
#
# Shared helpers for the lanpull server scripts. Sourced, not executed.

# Print an error and exit.
die() {
    echo "lanpull: $*" >&2
    exit 1
}

# Run a privileged command. Inside a terminal, sudo may prompt for a password;
# without one, `sudo -n` fails fast instead of hanging on a prompt.
run_root() {
    if [ "$(id -u)" = "0" ]; then
        "$@"
    elif [ -t 0 ]; then
        sudo "$@"
    else
        sudo -n "$@"
    fi
}

# Normalize a path lexically, including components that do not exist yet.
# coreutils `realpath -m` is the reliable form; fall back to the input when it
# is unavailable so the caller still sees the original value.
normalize_path() {
    if command -v realpath >/dev/null 2>&1; then
        realpath -m -- "$1" 2>/dev/null || printf '%s\n' "$1"
    elif command -v readlink >/dev/null 2>&1; then
        readlink -f -- "$1" 2>/dev/null || printf '%s\n' "$1"
    else
        printf '%s\n' "$1"
    fi
}

# Refuse a path that is empty, "/", a system root, or the invoking user's home,
# so a destructive command cannot escalate by a misconfigured variable. The
# path is normalized first: "/etc/" and "/etc/.." must not slip past the exact
# matches below.
require_safe_path() {
    value=$1
    label=$2
    [ -n "$value" ] || die "refusing to touch empty $label"
    normalized=$(normalize_path "$value")
    case "$normalized" in
        /|/bin|/boot|/dev|/etc|/home|/lib|/lib64|/opt|/proc|/root|/run|/sbin|/srv|/sys|/tmp|/usr|/var)
            die "refusing to touch system path $label=$value"
            ;;
    esac
    if [ -n "${HOME:-}" ] && [ "$normalized" = "$(normalize_path "$HOME")" ]; then
        die "refusing to touch $label=\$HOME"
    fi
}
