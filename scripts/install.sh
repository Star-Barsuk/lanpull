#!/bin/sh
# Copyright (c) 2026 Star-Barsuk
# SPDX-License-Identifier: MIT
#
# Install the lanpull binary, the systemd unit, and the staged client bundle.
# Build the binary first (`make build`); this script performs only the
# file-system and systemd steps and escalates them as needed.

set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# shellcheck source=lib.sh
. "$script_dir/lib.sh"

binary=""
bin_dir=""
unit_src=""
unit_dest=""
state_dir=""
operator=""
group=""
conf_dir=""
client_dir=""
share_parent=""
polkit_src=""
polkit_dest=""
journal_group=""
dry_run=0

while [ "$#" -gt 0 ]; do
    case "$1" in
        --binary) binary=$2; shift 2 ;;
        --bin-dir) bin_dir=$2; shift 2 ;;
        --unit-src) unit_src=$2; shift 2 ;;
        --unit-dest) unit_dest=$2; shift 2 ;;
        --state-dir) state_dir=$2; shift 2 ;;
        --operator) operator=$2; shift 2 ;;
        --group) group=$2; shift 2 ;;
        --conf-dir) conf_dir=$2; shift 2 ;;
        --client-dir) client_dir=$2; shift 2 ;;
        --share-parent) share_parent=$2; shift 2 ;;
        --polkit-src) polkit_src=$2; shift 2 ;;
        --polkit-dest) polkit_dest=$2; shift 2 ;;
        --journal-group) journal_group=$2; shift 2 ;;
        --dry-run) dry_run=1; shift ;;
        *) die "install: unknown argument: $1" ;;
    esac
done

[ -n "$binary" ] || die "install: --binary is required"
[ -f "$binary" ] || die "install: binary not found: $binary (run 'make build')"
[ -n "$bin_dir" ] || die "install: --bin-dir is required"
[ -n "$unit_src" ] || die "install: --unit-src is required"
[ -n "$unit_dest" ] || die "install: --unit-dest is required"
[ -n "$state_dir" ] || die "install: --state-dir is required"
[ -n "$operator" ] || die "install: --operator is required"
[ -n "$group" ] || die "install: --group is required"
[ -n "$conf_dir" ] || die "install: --conf-dir is required"
[ -n "$client_dir" ] || die "install: --client-dir is required"
[ "$operator" != "root" ] \
    || die "install: refusing to run the service as root; run 'make install' as the operator"
if [ -n "$share_parent" ]; then
    require_safe_path "$share_parent" SHARE_PARENT
fi
if [ -n "$polkit_src" ] || [ -n "$polkit_dest" ]; then
    [ -n "$polkit_src" ] || die "install: --polkit-src is required with --polkit-dest"
    [ -n "$polkit_dest" ] || die "install: --polkit-dest is required with --polkit-src"
    [ -f "$polkit_src" ] || die "install: polkit source not found: $polkit_src"
fi
require_safe_path "$state_dir" STATE_DIR
require_safe_path "$conf_dir" CONFIG_DIR

if [ "$dry_run" = 1 ]; then
    printf 'would install: %s\n' "$bin_dir/lanpull"
    printf 'would install: %s\n' "$unit_dest"
    printf 'would create:  %s (operator %s)\n' "$state_dir" "$operator"
    printf 'would create:  %s (operator %s)\n' "$conf_dir" "$operator"
    if [ -n "$share_parent" ]; then
        printf 'would create:  %s (operator %s)\n' "$share_parent" "$operator"
    fi
    if [ -n "$polkit_dest" ]; then
        printf 'would install: %s\n' "$polkit_dest"
    fi
    if [ -n "$journal_group" ]; then
        printf 'would add %s to group: %s\n' "$operator" "$journal_group"
    fi
    printf 'would stage:   %s/client\n' "$state_dir"
    exit 0
fi

# 1. State directory, owned by the operator.
run_root install -d -m700 -o "$operator" -g "$group" "$state_dir"

# 2. Configuration directory, owned by the operator. The service runs as that
#    user, so root ownership adds no boundary and would force `sudo` for every
#    configuration edit. The operator also owns the parent of the default share
#    so `lanpull init` can create it without root.
run_root install -d -m750 -o "$operator" -g "$group" "$conf_dir"
if [ -n "$share_parent" ]; then
    run_root install -d -m755 -o "$operator" -g "$group" "$share_parent"
fi
if [ -f "$conf_dir/lanpull.conf" ]; then
    run_root chown "$operator:$group" "$conf_dir/lanpull.conf"
    run_root chmod 640 "$conf_dir/lanpull.conf"
    echo "kept:      $conf_dir/lanpull.conf"
fi
for file in lanpull.clients lanpull.access.json lanpull.networks.json; do
    if [ -f "$conf_dir/$file" ]; then
        run_root chown "$operator:$group" "$conf_dir/$file"
        run_root chmod 600 "$conf_dir/$file"
        echo "kept:      $conf_dir/$file"
    fi
done

# 3. Binary.
run_root install -Dm755 "$binary" "$bin_dir/lanpull"

# 4. systemd unit with the placeholders substituted. The unit always reads the
#    canonical configuration, never the development path.
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
sed -e "s|__LANPULL_BIN__|$bin_dir/lanpull|g" \
    -e "s|__LANPULL_USER__|$operator|g" \
    -e "s|__LANPULL_GROUP__|$group|g" \
    -e "s|__LANPULL_CONF__|$conf_dir/lanpull.conf|g" \
    -e "s|__LANPULL_STATE_DIR__|$state_dir|g" "$unit_src" >"$tmp"
run_root install -Dm644 "$tmp" "$unit_dest"
rm -f "$tmp"
trap - EXIT

# The unit is generated from a template; verify the substituted result when
# systemd's checker is available. A failure is a warning here because the
# checker and the running systemd are not always the same version.
if command -v systemd-analyze >/dev/null 2>&1; then
    if ! systemd-analyze verify "$unit_dest" >/dev/null 2>&1; then
        printf 'install: warning: systemd-analyze verify failed for %s\n' "$unit_dest" >&2
    fi
fi

# 5. Give the operator ownership of the state directory, install the polkit
#    rule that lets the operator manage this one unit, and grant journal read
#    access without sudo. The polkit daemon reloads rules from the directory on
#    its own; a missing polkit or journal group is not fatal.
run_root chown -R "$operator:$group" "$state_dir"
if [ -n "$polkit_dest" ]; then
    polkit_tmp=$(mktemp)
    trap 'rm -f "$polkit_tmp"' EXIT
    sed "s|__LANPULL_USER__|$operator|g" "$polkit_src" >"$polkit_tmp"
    run_root install -Dm644 "$polkit_tmp" "$polkit_dest"
    rm -f "$polkit_tmp"
    trap - EXIT
    echo "installed: $polkit_dest"
fi
if [ -n "$journal_group" ] && getent group "$journal_group" >/dev/null 2>&1; then
    if command -v usermod >/dev/null 2>&1; then
        run_root usermod -aG "$journal_group" "$operator"
        echo "group:     $operator added to $journal_group"
    else
        echo "install: warning: usermod is missing; add $operator to $journal_group manually" >&2
    fi
fi
run_root systemctl daemon-reload

# 6. Stage the client bundle (the state directory is operator-owned now).
install -Dm755 "$client_dir/pull.py" "$state_dir/client/pull.py"
install -Dm644 "$client_dir/VERSION" "$state_dir/client/VERSION"

echo "installed: $bin_dir/lanpull"
echo "installed: $unit_dest"
echo "staged:    $state_dir/client"
