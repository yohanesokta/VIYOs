#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Build Bootable Live ISO (SquashFS + GRUB)
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "Error: jalankan script ini sebagai root (contoh: sudo ./scripts/build-iso.sh)" >&2
    echo "       Root dibutuhkan agar mksquashfs bisa membaca file root-only (seperti /usr/bin/runitrsd, /etc/shadow)." >&2
    exit 1
fi

CONF_FILE="${PROJECT_ROOT}/config/distro.conf"
if [[ ! -f "$CONF_FILE" ]]; then
    echo "Error: ${CONF_FILE} tidak ditemukan. Jalankan ./setup.sh terlebih dahulu." >&2
    exit 1
fi
# shellcheck source=/dev/null
source "$CONF_FILE"

ROOTFS_DIR="${PROJECT_ROOT}/work/rootfs"
ISO_DIR="${PROJECT_ROOT}/work/iso"
OUT_ISO="${PROJECT_ROOT}/output/${DISTRO_ID}-${DISTRO_VERSION}-${DEBIAN_ARCH}.iso"

if [[ ! -d "${ROOTFS_DIR}/bin" ]]; then
    echo "Error: RootFS belum dibangun. Jalankan sudo ./scripts/build-rootfs.sh terlebih dahulu." >&2
    exit 1
fi

mkdir -p "${ISO_DIR}/live" "${ISO_DIR}/boot/grub" "${PROJECT_ROOT}/output"

# 1. Copy kernel and initrd from rootfs
VMLINUZ="$(ls -1 "${ROOTFS_DIR}"/boot/vmlinuz-* 2>/dev/null | sort -V | tail -n1 || true)"
INITRD="$(ls -1 "${ROOTFS_DIR}"/boot/initrd.img-* 2>/dev/null | sort -V | tail -n1 || true)"

if [[ -z "$VMLINUZ" || -z "$INITRD" ]]; then
    echo "Error: Kernel (vmlinuz) atau initrd.img tidak ditemukan di ${ROOTFS_DIR}/boot/." >&2
    exit 1
fi

echo "[INFO] Menyalin kernel & initrd..."
cp "$VMLINUZ" "${ISO_DIR}/live/vmlinuz"
cp "$INITRD"  "${ISO_DIR}/live/initrd.img"

# 2. Compress rootfs into filesystem.squashfs
SQUASHFS_COMP="${SQUASHFS_COMP:-zstd}"
if [[ "$SQUASHFS_COMP" == "xz" ]]; then
    COMP_ARGS=(-comp xz -Xbcj x86 -b 1M)
else
    COMP_ARGS=(-comp zstd -Xcompression-level "${ZSTD_LEVEL:-19}" -b 1M)
fi

echo "[INFO] Membuat filesystem.squashfs (${SQUASHFS_COMP}, butuh beberapa saat)..."
rm -f "${ISO_DIR}/live/filesystem.squashfs"
mksquashfs "${ROOTFS_DIR}" "${ISO_DIR}/live/filesystem.squashfs" \
    "${COMP_ARGS[@]}"

# 3. Create GRUB configuration
echo "[INFO] Membuat konfigurasi GRUB..."
cat > "${ISO_DIR}/boot/grub/grub.cfg" <<EOF
insmod all_video
set default=0
set timeout=3

menuentry "${DISTRO_NAME} ${DISTRO_VERSION} Live (runitrs)" {
    linux /live/vmlinuz boot=live components console=ttyS0,115200 console=tty0
    initrd /live/initrd.img
}

menuentry "${DISTRO_NAME} ${DISTRO_VERSION} Live (safe graphics)" {
    linux /live/vmlinuz boot=live components nomodeset console=ttyS0,115200 console=tty0
    initrd /live/initrd.img
}

menuentry "${DISTRO_NAME} ${DISTRO_VERSION} Live (verbose)" {
    linux /live/vmlinuz boot=live components debug console=ttyS0,115200 console=tty0
    initrd /live/initrd.img
}
EOF

# 4. Build ISO image
echo "[INFO] Membangun ISO: ${OUT_ISO}..."
grub-mkrescue -o "$OUT_ISO" "$ISO_DIR"

echo "[OK] ISO selesai dibuat: ${OUT_ISO}"
