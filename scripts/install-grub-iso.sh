#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Tambahkan Loader ISO ke GRUB Host langsung dari output/ (tanpa salin)
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "Error: jalankan script ini sebagai root (contoh: sudo ./scripts/install-grub-iso.sh)" >&2
    exit 1
fi

CONF_FILE="${PROJECT_ROOT}/config/distro.conf"
if [[ ! -f "$CONF_FILE" ]]; then
    echo "Error: ${CONF_FILE} tidak ditemukan." >&2
    exit 1
fi
# shellcheck source=/dev/null
source "$CONF_FILE"

SRC_ISO="${1:-${PROJECT_ROOT}/output/${DISTRO_ID}-${DISTRO_VERSION}-${DEBIAN_ARCH}.iso}"
GRUB_ENTRY_FILE="/etc/grub.d/40_viyos"

if [[ ! -f "$SRC_ISO" ]]; then
    echo "Error: File ISO tidak ditemukan di ${SRC_ISO}." >&2
    echo "       Jalankan sudo ./scripts/build-iso.sh terlebih dahulu." >&2
    exit 1
fi

SRC_ISO="$(realpath "$SRC_ISO")"
ISO_UUID="$(findmnt -no UUID -T "$SRC_ISO")"
ISO_MNT="$(findmnt -no TARGET -T "$SRC_ISO")"

if [[ -z "$ISO_UUID" ]]; then
    echo "Error: Gagal mendeteksi UUID partisi untuk ${SRC_ISO}." >&2
    exit 1
fi

if [[ "$ISO_MNT" == "/" ]]; then
    ISO_REL_PATH="$SRC_ISO"
else
    ISO_REL_PATH="${SRC_ISO#"${ISO_MNT}"}"
fi

echo "[INFO] Menulis entri GRUB di ${GRUB_ENTRY_FILE} (UUID=${ISO_UUID}, iso=${ISO_REL_PATH})..."
cat > "$GRUB_ENTRY_FILE" <<EOF
#!/bin/sh
exec tail -n +3 \$0
menuentry "${DISTRO_NAME} ${DISTRO_VERSION} Live ISO (runitrs)" {
    insmod part_gpt
    insmod ext2
    insmod btrfs
    insmod loopback
    insmod iso9660
    search --no-floppy --fs-uuid --set=root ${ISO_UUID}
    set isofile="${ISO_REL_PATH}"
    loopback loop (\$root)\$isofile
    linux (loop)/live/vmlinuz boot=live components findiso=\$isofile console=tty0
    initrd (loop)/live/initrd.img
}
EOF
chmod 0755 "$GRUB_ENTRY_FILE"

echo "[INFO] Memperbarui konfigurasi GRUB (/boot/grub/grub.cfg)..."
grub-mkconfig -o /boot/grub/grub.cfg

echo "[OK] Entri '${DISTRO_NAME} ${DISTRO_VERSION} Live ISO (runitrs)' berhasil ditambahkan ke GRUB!"
echo "     GRUB langsung membaca ${SRC_ISO} tanpa menyalin file."
