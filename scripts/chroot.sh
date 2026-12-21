#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Enter interactive chroot into work/rootfs
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
ROOTFS_DIR="${PROJECT_ROOT}/work/rootfs"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "Error: jalankan script ini sebagai root (contoh: sudo ./scripts/chroot.sh)" >&2
    exit 1
fi

if [[ ! -x "${ROOTFS_DIR}/bin/bash" ]]; then
    echo "Error: RootFS belum ada di ${ROOTFS_DIR}. Jalankan sudo ./scripts/build-rootfs.sh terlebih dahulu." >&2
    exit 1
fi

cleanup() {
    set +e
    for mp in "${ROOTFS_DIR}/dev/pts" "${ROOTFS_DIR}/dev" "${ROOTFS_DIR}/proc" "${ROOTFS_DIR}/sys"; do
        if mountpoint -q "$mp" 2>/dev/null; then
            umount -lf "$mp" 2>/dev/null || true
        fi
    done
}
trap cleanup EXIT

mountpoint -q "${ROOTFS_DIR}/dev"     || mount --bind /dev "${ROOTFS_DIR}/dev"
mountpoint -q "${ROOTFS_DIR}/dev/pts" || mount --bind /dev/pts "${ROOTFS_DIR}/dev/pts"
mountpoint -q "${ROOTFS_DIR}/proc"    || mount -t proc proc "${ROOTFS_DIR}/proc"
mountpoint -q "${ROOTFS_DIR}/sys"     || mount -t sysfs sysfs "${ROOTFS_DIR}/sys"

cp /etc/resolv.conf "${ROOTFS_DIR}/etc/resolv.conf" 2>/dev/null || true

export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
export DEBIAN_FRONTEND=noninteractive
export PS1="(viyos-chroot) \u@\h:\w# "

if [[ $# -gt 0 ]]; then
    chroot "${ROOTFS_DIR}" /bin/bash -c "$*"
else
    echo "[INFO] Masuk ke chroot ${ROOTFS_DIR} (ketik 'exit' untuk keluar)..."
    chroot "${ROOTFS_DIR}" /bin/bash -i
fi
