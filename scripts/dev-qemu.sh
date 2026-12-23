#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Fast Dev Boot in QEMU directly from work/rootfs (no ISO/SquashFS)
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

CONF_FILE="${PROJECT_ROOT}/config/distro.conf"
if [[ -f "$CONF_FILE" ]]; then
    # shellcheck source=/dev/null
    source "$CONF_FILE"
fi

ROOTFS_DIR="${PROJECT_ROOT}/work/rootfs"
IMG_FILE="${PROJECT_ROOT}/work/dev-rootfs.img"
IMG_SIZE="${DEV_IMG_SIZE:-10G}"

NO_SYNC=false
if [[ "${1:-}" == "--no-sync" ]]; then
    NO_SYNC=true
fi

if [[ ! -d "${ROOTFS_DIR}/bin" ]]; then
    echo "Error: RootFS belum dibangun. Jalankan sudo ./scripts/build-rootfs.sh terlebih dahulu." >&2
    exit 1
fi

VMLINUZ="$(ls -1 "${ROOTFS_DIR}"/boot/vmlinuz-* 2>/dev/null | sort -V | tail -n1 || true)"
INITRD="$(ls -1 "${ROOTFS_DIR}"/boot/initrd.img-* 2>/dev/null | sort -V | tail -n1 || true)"

if [[ -z "$VMLINUZ" || -z "$INITRD" ]]; then
    echo "Error: Kernel atau initrd tidak ditemukan di ${ROOTFS_DIR}/boot/." >&2
    exit 1
fi

if [[ "$NO_SYNC" == false ]]; then
    if [[ "$(id -u)" -ne 0 ]]; then
        echo "Error: jalankan sebagai root untuk sync work/rootfs ke image (contoh: sudo ./scripts/dev-qemu.sh)" >&2
        echo "       Atau pakai --no-sync jika ${IMG_FILE} sudah ada dan tidak ada perubahan rootfs." >&2
        exit 1
    fi

    echo "[INFO] Membuat ext4 dev image (${IMG_SIZE} sparse) dari ${ROOTFS_DIR}..."
    rm -f "$IMG_FILE"
    truncate -s "$IMG_SIZE" "$IMG_FILE"
    mkfs.ext4 -q -F -d "$ROOTFS_DIR" "$IMG_FILE"
fi

if [[ ! -f "$IMG_FILE" ]]; then
    echo "Error: ${IMG_FILE} tidak ditemukan. Jalankan tanpa --no-sync terlebih dahulu." >&2
    exit 1
fi

KVM_ARGS=()
if [[ -r /dev/kvm && -w /dev/kvm ]]; then
    KVM_ARGS=(-enable-kvm -cpu host)
else
    echo "[WARN] /dev/kvm tidak dapat diakses, menjalankan QEMU tanpa KVM."
fi

DISPLAY_ARGS=(-device virtio-vga-gl -display gtk,gl=on)
AUDIO_ARGS=(-audiodev "${QEMU_AUDIO:-pa},id=snd0" -device intel-hda -device hda-duplex,audiodev=snd0)
if [[ "${NOGUI:-0}" == "1" ]]; then
    DISPLAY_ARGS=(-nographic)
    AUDIO_ARGS=()
fi

echo "[INFO] Booting langsung dari ${IMG_FILE} (tanpa build ISO)..."
QEMU_CMD=(
    qemu-system-x86_64
    "${KVM_ARGS[@]}"
    -m "${QEMU_RAM:-2048}"
    -smp "${QEMU_SMP:-4}"
    -kernel "$VMLINUZ"
    -initrd "$INITRD"
    -drive "file=${IMG_FILE},format=raw,if=virtio,cache=writeback"
    -append "root=/dev/vda rw console=ttyS0,115200 console=tty0"
    "${DISPLAY_ARGS[@]}"
    "${AUDIO_ARGS[@]}"
)

if [[ "$(id -u)" -eq 0 && -n "${SUDO_USER:-}" ]]; then
    chown "${SUDO_USER}" "$IMG_FILE"
    TARGET_UID="$(id -u "$SUDO_USER")"
    RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/${TARGET_UID}}"
    ENV_ARGS=()
    if [[ -d "$RUNTIME_DIR" ]]; then
        ENV_ARGS+=("XDG_RUNTIME_DIR=${RUNTIME_DIR}")
        if [[ -S "${RUNTIME_DIR}/pulse/native" ]]; then
            ENV_ARGS+=("PULSE_SERVER=unix:${RUNTIME_DIR}/pulse/native")
        fi
    fi
    exec sudo -E -u "$SUDO_USER" env "${ENV_ARGS[@]}" "${QEMU_CMD[@]}"
else
    exec "${QEMU_CMD[@]}"
fi
