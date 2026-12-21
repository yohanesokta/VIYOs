#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Test Bootable ISO in QEMU
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

CONF_FILE="${PROJECT_ROOT}/config/distro.conf"
if [[ -f "$CONF_FILE" ]]; then
    # shellcheck source=/dev/null
    source "$CONF_FILE"
fi

ISO_FILE="${1:-${PROJECT_ROOT}/output/${DISTRO_ID:-viyos}-${DISTRO_VERSION:-0.1.0}-${DEBIAN_ARCH:-amd64}.iso}"

if [[ ! -f "$ISO_FILE" ]]; then
    echo "Error: ISO tidak ditemukan di ${ISO_FILE}. Jalankan ./scripts/build-iso.sh terlebih dahulu." >&2
    exit 1
fi

KVM_ARGS=()
if [[ -r /dev/kvm && -w /dev/kvm ]]; then
    KVM_ARGS=(-enable-kvm -cpu host)
else
    echo "[WARN] /dev/kvm tidak dapat diakses, menjalankan QEMU tanpa KVM (lebih lambat)."
fi

DISPLAY_ARGS=(-device virtio-vga-gl -display gtk,gl=on)
if [[ "${NOGUI:-0}" == "1" ]]; then
    DISPLAY_ARGS=(-nographic)
fi

echo "[INFO] Menjalankan QEMU dengan ISO: ${ISO_FILE}..."
exec qemu-system-x86_64 \
    "${KVM_ARGS[@]}" \
    -m "${QEMU_RAM:-2048}" \
    -smp "${QEMU_SMP:-4}" \
    -cdrom "$ISO_FILE" \
    -boot d \
    "${DISPLAY_ARGS[@]}"
