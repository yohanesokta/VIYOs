#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Build Debian RootFS without systemd (using runitrs as PID 1)
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "Error: jalankan script ini sebagai root (contoh: sudo ./scripts/build-rootfs.sh)" >&2
    exit 1
fi

# Load configuration
CONF_FILE="${PROJECT_ROOT}/config/distro.conf"
if [[ ! -f "$CONF_FILE" ]]; then
    echo "Error: ${CONF_FILE} tidak ditemukan. Jalankan ./setup.sh terlebih dahulu." >&2
    exit 1
fi
# shellcheck source=/dev/null
source "$CONF_FILE"

ROOTFS_DIR="${PROJECT_ROOT}/work/rootfs"
OVERLAY_DIR="${PROJECT_ROOT}/rootfs-overlay"
RUNITRS_SRC_MANIFEST="${PROJECT_ROOT}/runit-rs/Cargo.toml"
RUNITRS_BUILD_CLI="${PROJECT_ROOT}/runit-rs/target/release/runitrs"
RUNITRS_BUILD_DAEMON="${PROJECT_ROOT}/runit-rs/target/release/runitrsd"
RUNITRS_CLI="${PROJECT_ROOT}/init/runitrs"
RUNITRS_DAEMON="${PROJECT_ROOT}/init/runitrsd"

# Build runitrs & runitrsd from local runit-rs submodule when available
if [[ -f "$RUNITRS_SRC_MANIFEST" ]]; then
    if [[ -n "${SUDO_USER:-}" ]] && sudo -u "$SUDO_USER" bash -lc 'export PATH="$HOME/.cargo/bin:$PATH"; command -v cargo >/dev/null 2>&1'; then
        echo "[INFO] Mem-build binary runitrs & runitrsd dari runit-rs..."
        sudo -u "$SUDO_USER" bash -lc "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo build --release --manifest-path '${RUNITRS_SRC_MANIFEST}'"
    elif PATH="${HOME}/.cargo/bin:${PATH}" command -v cargo >/dev/null 2>&1; then
        echo "[INFO] Mem-build binary runitrs & runitrsd dari runit-rs..."
        PATH="${HOME}/.cargo/bin:${PATH}" cargo build --release --manifest-path "$RUNITRS_SRC_MANIFEST"
    fi
    if [[ -x "$RUNITRS_BUILD_CLI" && -x "$RUNITRS_BUILD_DAEMON" ]]; then
        mkdir -p "${PROJECT_ROOT}/init"
        cp "$RUNITRS_BUILD_CLI" "$RUNITRS_CLI"
        cp "$RUNITRS_BUILD_DAEMON" "$RUNITRS_DAEMON"
        if [[ -n "${SUDO_USER:-}" ]]; then
            chown "${SUDO_USER}" "$RUNITRS_CLI" "$RUNITRS_DAEMON"
        fi
    fi
fi

if [[ ! -x "$RUNITRS_CLI" || ! -x "$RUNITRS_DAEMON" ]]; then
    echo "Error: init/runitrs atau init/runitrsd tidak ditemukan. Jalankan ./setup.sh terlebih dahulu." >&2
    exit 1
fi

CLEAN_BUILD=false
if [[ "${1:-}" == "--clean" ]]; then
    CLEAN_BUILD=true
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

if [[ "$CLEAN_BUILD" == true && -d "$ROOTFS_DIR" ]]; then
    echo "[INFO] Membersihkan ${ROOTFS_DIR}..."
    rm -rf "$ROOTFS_DIR"
fi
mkdir -p "$ROOTFS_DIR"

# 1. Bootstrap Debian base (without systemd)
if [[ ! -x "${ROOTFS_DIR}/usr/bin/apt-get" ]]; then
    echo "[INFO] Bootstrapping Debian (${DEBIAN_SUITE} / ${DEBIAN_ARCH}) ke ${ROOTFS_DIR}..."

    # Workaround for CachyOS where `pacman-conf Architecture` outputs multiple lines
    # (x86_64, x86_64_v2, x86_64_v3, x86_64_v4) and confuses debootstrap.
    if ! command -v dpkg >/dev/null 2>&1 && [[ ! -e /usr/share/debootstrap/arch ]]; then
        CUSTOM_DEBOOTSTRAP_DIR="${PROJECT_ROOT}/work/debootstrap"
        rm -rf "$CUSTOM_DEBOOTSTRAP_DIR"
        mkdir -p "$CUSTOM_DEBOOTSTRAP_DIR"
        ln -s /usr/share/debootstrap/* "$CUSTOM_DEBOOTSTRAP_DIR/"
        echo "${DEBIAN_ARCH}" > "${CUSTOM_DEBOOTSTRAP_DIR}/arch"
        export DEBOOTSTRAP_DIR="$CUSTOM_DEBOOTSTRAP_DIR"
    fi

    debootstrap \
        --arch="${DEBIAN_ARCH}" \
        --variant=minbase \
        --exclude=systemd,systemd-sysv \
        "${DEBIAN_SUITE}" \
        "${ROOTFS_DIR}" \
        "${DEBIAN_MIRROR}"
else
    echo "[INFO] RootFS sudah ada di ${ROOTFS_DIR}, melewati debootstrap (pakai --clean untuk ulang)."
fi

# 2. Apply rootfs-overlay (includes /etc/apt/preferences.d/no-systemd, /usr/sbin/init & /usr/sbin/policy-rc.d)
echo "[INFO] Menyalin rootfs-overlay..."
cp -a --no-preserve=ownership "${OVERLAY_DIR}/." "${ROOTFS_DIR}/"
chmod 0755 "${ROOTFS_DIR}/usr/sbin/init"
if [[ -f "${ROOTFS_DIR}/usr/sbin/policy-rc.d" ]]; then
    chmod 0755 "${ROOTFS_DIR}/usr/sbin/policy-rc.d"
fi

# 3. Install runitrs, runitrsd, and vi (sysvi) binaries (Debian usrmerge: /bin -> /usr/bin)
echo "[INFO] Memasang binary runitrs & runitrsd ke /usr/bin/..."
install -m 0750 "$RUNITRS_CLI" "${ROOTFS_DIR}/usr/bin/runitrs"
install -m 0750 "$RUNITRS_DAEMON" "${ROOTFS_DIR}/usr/bin/runitrsd"

VI_BIN="${PROJECT_ROOT}/sysvi/target/release/vi"
if [[ -f "${PROJECT_ROOT}/sysvi/Cargo.toml" ]]; then
    if [[ -n "${SUDO_USER:-}" ]] && sudo -u "$SUDO_USER" bash -lc 'export PATH="$HOME/.cargo/bin:$PATH"; command -v cargo >/dev/null 2>&1'; then
        echo "[INFO] Mem-build binary vi (sysvi)..."
        sudo -u "$SUDO_USER" bash -lc "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo build --release --manifest-path '${PROJECT_ROOT}/sysvi/Cargo.toml'"
    elif PATH="${HOME}/.cargo/bin:${PATH}" command -v cargo >/dev/null 2>&1; then
        echo "[INFO] Mem-build binary vi (sysvi)..."
        PATH="${HOME}/.cargo/bin:${PATH}" cargo build --release --manifest-path "${PROJECT_ROOT}/sysvi/Cargo.toml"
    fi
fi
if [[ -x "$VI_BIN" ]]; then
    echo "[INFO] Memasang binary vi ke /usr/bin/vi..."
    install -m 0755 "$VI_BIN" "${ROOTFS_DIR}/usr/bin/vi"
else
    echo "[WARN] Binary vi tidak ditemukan di ${VI_BIN}, dilewati."
fi

GREETING_BIN="${PROJECT_ROOT}/greeting/target/release/viyos-greeting"
if [[ -f "${PROJECT_ROOT}/greeting/Cargo.toml" ]]; then
    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists gtk4 glib-2.0 2>/dev/null; then
        if [[ -n "${SUDO_USER:-}" ]] && sudo -u "$SUDO_USER" bash -lc 'export PATH="$HOME/.cargo/bin:$PATH"; command -v cargo >/dev/null 2>&1'; then
            echo "[INFO] Mem-build binary viyos-greeting..."
            sudo -u "$SUDO_USER" bash -lc "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo build --release --manifest-path '${PROJECT_ROOT}/greeting/Cargo.toml'"
        elif PATH="${HOME}/.cargo/bin:${PATH}" command -v cargo >/dev/null 2>&1; then
            echo "[INFO] Mem-build binary viyos-greeting..."
            PATH="${HOME}/.cargo/bin:${PATH}" cargo build --release --manifest-path "${PROJECT_ROOT}/greeting/Cargo.toml"
        fi
    else
        echo "[WARN] pkg-config/gtk4/glib-2.0 dev tidak ditemukan di host; melewati build viyos-greeting."
        echo "       Install dependensi host (Debian/Ubuntu: sudo apt-get install -y pkg-config libgtk-4-dev libglib2.0-dev) atau jalankan ./setup.sh."
    fi
fi
if [[ -x "$GREETING_BIN" ]]; then
    echo "[INFO] Memasang binary viyos-greeting ke /usr/bin/viyos-greeting..."
    install -m 0755 "$GREETING_BIN" "${ROOTFS_DIR}/usr/bin/viyos-greeting"
else
    echo "[WARN] Binary viyos-greeting tidak ditemukan di ${GREETING_BIN}, dilewati."
fi

# 4. Configure basic system files
echo "${HOSTNAME:-viyos}" > "${ROOTFS_DIR}/etc/hostname"

cat > "${ROOTFS_DIR}/etc/hosts" <<EOF
127.0.0.1   localhost
127.0.1.1   ${HOSTNAME:-viyos}
EOF

cat > "${ROOTFS_DIR}/etc/apt/sources.list" <<EOF
deb ${DEBIAN_MIRROR} ${DEBIAN_SUITE} main contrib non-free-firmware
deb ${DEBIAN_MIRROR}-security ${DEBIAN_SUITE}-security main contrib non-free-firmware
deb ${DEBIAN_MIRROR} ${DEBIAN_SUITE}-updates main contrib non-free-firmware
EOF

cat > "${ROOTFS_DIR}/etc/os-release" <<EOF
PRETTY_NAME="${DISTRO_NAME} ${DISTRO_VERSION} (${DEBIAN_SUITE})"
NAME="${DISTRO_NAME}"
VERSION_ID="${DISTRO_VERSION}"
VERSION="${DISTRO_VERSION}"
ID=${DISTRO_ID}
ID_LIKE=debian
LOGO=viyos
EOF

# 5. Mount virtual filesystems & configure inside chroot
echo "[INFO] Mounting chroot virtual filesystems..."
mount --bind /dev "${ROOTFS_DIR}/dev"
mount --bind /dev/pts "${ROOTFS_DIR}/dev/pts"
mount -t proc proc "${ROOTFS_DIR}/proc"
mount -t sysfs sysfs "${ROOTFS_DIR}/sys"

cp /etc/resolv.conf "${ROOTFS_DIR}/etc/resolv.conf" 2>/dev/null || true

echo "[INFO] Menginstal kernel, live-boot, dan paket dasar di dalam chroot (tanpa systemd)..."
chroot "${ROOTFS_DIR}" /bin/bash -euo pipefail -c '
export DEBIAN_FRONTEND=noninteractive
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

apt-get update
apt-get install -y --no-install-recommends \
    passwd \
    linux-image-amd64 \
    live-boot \
    udev \
    kmod \
    procps \
    iproute2 \
    ifupdown \
    util-linux \
    nano \
    curl \
    ca-certificates \
    dhcpcd \
    iputils-ping \
    network-manager \
    network-manager-gnome \
    wpasupplicant \
    iw \
    rfkill \
    wireless-regdb \
    rsync \
    sudo \
    dbus \
    dbus-x11 \
    polkitd \
    elogind \
    libpam-elogind \
    xserver-xorg \
    xserver-xorg-video-all \
    xserver-xorg-input-all \
    xinit \
    x11-xserver-utils \
    xfce4 \
    xfce4-goodies \
    xfce4-whiskermenu-plugin \
    xfce4-clipman \
    xfce4-clipman-plugin \
    xfce4-panel-profiles \
    xfce4-docklike-plugin \
    pavucontrol \
    pulseaudio \
    pulseaudio-utils \
    pulseaudio-module-bluetooth \
    alsa-utils \
    alsa-ucm-conf \
    bluez \
    xfce4-pulseaudio-plugin \
    gnome-disk-utility \
    libgtk-4-1 \
    gtk2-engines-murrine \
    libgtk-4-1 \
    fastfetch \
    lightdm \
    lightdm-gtk-greeter \
    accountsservice \
    fonts-dejavu-core \
    fonts-jetbrains-mono \
    fonts-roboto \
    librsvg2-common \
    picom \
    rofi \
    calamares \
    grub-pc-bin \
    grub-efi-amd64-bin \
    grub2-common \
    dosfstools \
    e2fsprogs \
    btrfs-progs \
    xfsprogs \
    ntfs-3g \
    exfatprogs \
    gdisk \
    os-prober \
    squashfs-tools \
    parted \
    efibootmgr

# Instal VirtualBox Guest Additions X11 (aman untuk QEMU/bare-metal: VBoxClient hanya aktif jika /dev/vboxguest ada)
if apt-cache show virtualbox-guest-x11 >/dev/null 2>&1; then
    apt-get install -y --no-install-recommends virtualbox-guest-x11 || true
fi

# Instal firmware WiFi, audio (SOF/Intel), akselerasi video/GPU, dan perangkat keras umum
for fw_pkg in \
    firmware-linux-free \
    firmware-sof-signed \
    firmware-intel-sound \
    alsa-topology-conf \
    mesa-va-drivers \
    intel-media-va-driver \
    mesa-vulkan-drivers \
    firmware-amd-graphics \
    firmware-iwlwifi \
    firmware-realtek \
    firmware-atheros \
    firmware-mediatek \
    firmware-brcm80211 \
    firmware-misc-nonfree; do
    if apt-cache show "$fw_pkg" >/dev/null 2>&1; then
        apt-get install -y --no-install-recommends "$fw_pkg" || true
    fi
done

# Tambahkan repository resmi Brave Browser dan instal brave-browser
curl -fsSLo /usr/share/keyrings/brave-browser-archive-keyring.gpg \
    https://brave-browser-apt-release.s3.brave.com/brave-browser-archive-keyring.gpg
echo "deb [signed-by=/usr/share/keyrings/brave-browser-archive-keyring.gpg] https://brave-browser-apt-release.s3.brave.com/ stable main" \
    > /etc/apt/sources.list.d/brave-browser-release.list
apt-get update
apt-get install -y --no-install-recommends brave-browser

# Set Brave Browser sebagai default browser sistem
if [ -x /usr/bin/brave-browser-stable ]; then
    update-alternatives --set x-www-browser /usr/bin/brave-browser-stable 2>/dev/null || true
    update-alternatives --set gnome-www-browser /usr/bin/brave-browser-stable 2>/dev/null || true
fi

# Pastikan systemd tidak terpasang
if dpkg -l systemd 2>/dev/null | grep -q "^ii"; then
    echo "ERROR: systemd terdeteksi terpasang!" >&2
    exit 1
fi

# Pastikan group runitrs ada dan permission sesuai
if ! getent group runitrs >/dev/null 2>&1; then
    groupadd --system runitrs
fi
chown root:runitrs /usr/bin/runitrs /usr/bin/runitrsd
chmod 0750 /usr/bin/runitrs /usr/bin/runitrsd
mkdir -p /etc/runitrs/services /var/log/runitrs
chown -R root:runitrs /etc/runitrs /var/log/runitrs
chmod 0750 /etc/runitrs /etc/runitrs/services /var/log/runitrs

# Set password root default: viyos
echo "root:viyos" | chpasswd

# Buat user live default (viyos:viyos) untuk login LightDM / XFCE
groupadd -f autologin
if ! id -u viyos >/dev/null 2>&1; then
    useradd -m -s /bin/bash -G sudo,runitrs,autologin,video,audio,plugdev viyos || \
        useradd -m -s /bin/bash -G sudo,runitrs,autologin viyos
else
    usermod -aG autologin viyos 2>/dev/null || true
fi
echo "viyos:viyos" | chpasswd

# Pastikan sudoers Calamares berizin 0440 dan shortcut Desktop tersedia
if [ -d /etc/sudoers.d ]; then
    chown root:root /etc/sudoers.d
    chmod 0750 /etc/sudoers.d
fi
if [ -f /etc/sudoers.d/viyos-calamares ]; then
    chown root:root /etc/sudoers.d/viyos-calamares
    chmod 0440 /etc/sudoers.d/viyos-calamares
fi
if [ -f /usr/share/applications/install-viyos.desktop ]; then
    mkdir -p /home/viyos/Desktop
    cp /usr/share/applications/install-viyos.desktop /home/viyos/Desktop/install-viyos.desktop
    chown -R viyos:viyos /home/viyos/Desktop
    chmod 0755 /home/viyos/Desktop/install-viyos.desktop
fi

apt-get clean
rm -rf /var/lib/apt/lists/*
'

if [[ "${ENABLE_RICING:-true}" == "true" && -x "${SCRIPT_DIR}/apply-ricing.sh" ]]; then
    "${SCRIPT_DIR}/apply-ricing.sh"
fi

echo "[OK] RootFS ${DISTRO_NAME} selesai dibangun di ${ROOTFS_DIR} (tanpa systemd, init=/sbin/init -> runitrsd)."
echo "     Login default: user=root, password=viyos"
