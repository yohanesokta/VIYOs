#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Debian-based Distro Setup Script (No systemd, using custom runitrs)
# ==============================================================================

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DISTRO_NAME="VIYOs"
RUNITRS_BIN=https://github.com/yohanesokta/runit-rs/releases/download/v1.0.1/runitrs-v1.0.1-x86_64-unknown-linux-gnu.tar.gz
RUNITRS_BIN_SHA=sha256:7df1d11680b307493489cef868af89627e23a634e4f0a370278b375dd6d51728

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

log_info()  { echo -e "${BLUE}[INFO]${NC} $*"; }
log_ok()    { echo -e "${GREEN}[OK]${NC} $*"; }
log_warn()  { echo -e "${YELLOW}[WARN]${NC} $*"; }
log_err()   { echo -e "${RED}[ERROR]${NC} $*" >&2; }

# ------------------------------------------------------------------------------
# 1. Detect Host OS & Install Required Build Dependencies
# ------------------------------------------------------------------------------
detect_host_and_install_deps() {
    log_info "Checking host OS and build dependencies..."

    if [[ -f /etc/os-release ]]; then
        # shellcheck source=/dev/null
        source /etc/os-release
        log_info "Detected host OS: ${PRETTY_NAME:-$ID}"
    else
        log_err "Cannot detect host OS (/etc/os-release missing)."
        exit 1
    fi

    local missing_pkgs=()

    # Check required binaries
    command -v debootstrap >/dev/null 2>&1 || missing_pkgs+=("debootstrap")
    command -v mksquashfs >/dev/null 2>&1  || missing_pkgs+=("squashfs-tools")
    command -v xorriso >/dev/null 2>&1     || missing_pkgs+=("xorriso")
    command -v grub-mkrescue >/dev/null 2>&1 || missing_pkgs+=("grub")
    command -v mkfs.fat >/dev/null 2>&1    || missing_pkgs+=("dosfstools")
    command -v mcopy >/dev/null 2>&1       || missing_pkgs+=("mtools")
    command -v qemu-system-x86_64 >/dev/null 2>&1 || missing_pkgs+=("qemu")
    command -v pkg-config >/dev/null 2>&1  || missing_pkgs+=("pkg-config")
    if ! command -v pkg-config >/dev/null 2>&1 || ! pkg-config --exists gtk4 glib-2.0 2>/dev/null; then
        missing_pkgs+=("gtk4-dev")
    fi

    if [[ "${ID:-}" == "cachyos" || "${ID:-}" == "arch" || "${ID_LIKE:-}" == *"arch"* ]]; then
        # Arch/CachyOS specific package names
        local arch_pkgs=()
        for pkg in "${missing_pkgs[@]}"; do
            case "$pkg" in
                qemu)       arch_pkgs+=("qemu-desktop") ;;
                pkg-config) arch_pkgs+=("pkgconf") ;;
                gtk4-dev)   arch_pkgs+=("gtk4") ;;
                *)          arch_pkgs+=("$pkg") ;;
            esac
        done

        # debian-archive-keyring is needed for debootstrap GPG verification on Arch
        if [[ ! -f /usr/share/keyrings/debian-archive-keyring.gpg ]]; then
            arch_pkgs+=("debian-archive-keyring")
        fi

        if [[ ${#arch_pkgs[@]} -gt 0 ]]; then
            log_warn "Missing packages on Arch/CachyOS: ${arch_pkgs[*]}"
            read -rp "Install missing packages via sudo pacman? [Y/n] " ans
            if [[ "${ans:-Y}" =~ ^[Yy]$ ]]; then
                sudo pacman -S --needed --noconfirm "${arch_pkgs[@]}"
            else
                log_err "Cannot proceed without required build tools."
                exit 1
            fi
        fi
    elif [[ "${ID:-}" == "debian" || "${ID:-}" == "ubuntu" || "${ID_LIKE:-}" == *"debian"* ]]; then
        local deb_pkgs=()
        for pkg in "${missing_pkgs[@]}"; do
            case "$pkg" in
                grub)     deb_pkgs+=("grub-pc-bin" "grub-efi-amd64-bin" "grub-common") ;;
                qemu)     deb_pkgs+=("qemu-system-x86") ;;
                gtk4-dev) deb_pkgs+=("libgtk-4-dev" "libglib2.0-dev") ;;
                *)        deb_pkgs+=("$pkg") ;;
            esac
        done

        if [[ ${#deb_pkgs[@]} -gt 0 ]]; then
            log_warn "Missing packages on Debian/Ubuntu: ${deb_pkgs[*]}"
            read -rp "Install missing packages via sudo apt-get? [Y/n] " ans
            if [[ "${ans:-Y}" =~ ^[Yy]$ ]]; then
                sudo apt-get update
                sudo apt-get install -y "${deb_pkgs[@]}"
            else
                log_err "Cannot proceed without required build tools."
                exit 1
            fi
        fi
    else
        if [[ ${#missing_pkgs[@]} -gt 0 ]]; then
            log_warn "Unsupported distro for auto-install. Please install manually: ${missing_pkgs[*]}"
        fi
    fi

    log_ok "All required host tools are available."
}

# ------------------------------------------------------------------------------
# 2. Create Project Directory Structure
# ------------------------------------------------------------------------------
create_directories() {
    log_info "Creating VIYOs project directory structure..."

    mkdir -p \
        "${PROJECT_ROOT}/config" \
        "${PROJECT_ROOT}/init/services" \
        "${PROJECT_ROOT}/rootfs-overlay/usr/bin" \
        "${PROJECT_ROOT}/rootfs-overlay/usr/sbin" \
        "${PROJECT_ROOT}/rootfs-overlay/etc/apt/preferences.d" \
        "${PROJECT_ROOT}/rootfs-overlay/etc/runitrs/services" \
        "${PROJECT_ROOT}/rootfs-overlay/var/log/runitrs" \
        "${PROJECT_ROOT}/scripts" \
        "${PROJECT_ROOT}/work/rootfs" \
        "${PROJECT_ROOT}/work/iso/live" \
        "${PROJECT_ROOT}/work/iso/boot/grub" \
        "${PROJECT_ROOT}/output"

    log_ok "Directory structure created."
}

# ------------------------------------------------------------------------------
# 3. Generate Default Configuration & Anti-Systemd Overlay
# ------------------------------------------------------------------------------
create_configs() {
    local conf_file="${PROJECT_ROOT}/config/distro.conf"
    if [[ ! -f "$conf_file" ]]; then
        log_info "Generating ${conf_file}..."
        cat > "$conf_file" <<'EOF'
# VIYOs Distribution Configuration
DISTRO_NAME="VIYOs"
DISTRO_ID="viyos"
DISTRO_VERSION="0.1.0"
HOSTNAME="viyos"

# Debian Base Settings
DEBIAN_SUITE="bookworm"
DEBIAN_ARCH="amd64"
DEBIAN_MIRROR="http://deb.debian.org/debian"

# Custom Init System (runitrs - No systemd)
INIT_SYSTEM="runitrs"
# Path to your compiled runitrs binary (will be installed as /sbin/init in rootfs)
RUNITRS_BIN="${PROJECT_ROOT}/init/runitrs"
EOF
        log_ok "Created config/distro.conf"
    else
        log_info "config/distro.conf already exists, skipping."
    fi

    # Pin systemd & systemd-sysv to -1 so apt never installs systemd
    local pin_file="${PROJECT_ROOT}/rootfs-overlay/etc/apt/preferences.d/no-systemd"
    if [[ ! -f "$pin_file" ]]; then
        log_info "Generating anti-systemd apt pin (${pin_file})..."
        cat > "$pin_file" <<'EOF'
# Prevent systemd from ever being installed on VIYOs
Package: systemd systemd-sysv systemd-timesyncd systemd-resolved
Pin: release *
Pin-Priority: -1
EOF
        log_ok "Created anti-systemd apt preferences."
    fi

    # Basic .gitignore
    local gitignore="${PROJECT_ROOT}/.gitignore"
    if [[ ! -f "$gitignore" ]]; then
        cat > "$gitignore" <<'EOF'
# Build artifacts & intermediate files
work/
output/
*.iso
*.img
*.squashfs
*.log
*.tar.gz

# Downloaded runitrs release artifacts (fetched by setup.sh)
init/runitrs
init/runitrsd
init/.runitrs.sha256
init/install.sh
init/LICENSE
init/README.md
init/nginx.yaml

# Editor / OS junk
.DS_Store
*.swp
*.swo
*~
EOF
        log_ok "Created .gitignore"
    fi
}

# ------------------------------------------------------------------------------
# 4. Download, Verify & Extract runitrs Binary
# ------------------------------------------------------------------------------
check_runitrs() {
    log_info "Setting up custom init binary (runitrs)..."
    local init_dir="${PROJECT_ROOT}/init"
    local target_cli="${init_dir}/runitrs"
    local target_daemon="${init_dir}/runitrsd"
    local sha_stamp="${init_dir}/.runitrs.sha256"
    local expected_sha="${RUNITRS_BIN_SHA#sha256:}"

    if [[ -f "$target_cli" && -x "$target_cli" && -f "$target_daemon" && -x "$target_daemon" && -f "$sha_stamp" ]] && [[ "$(cat "$sha_stamp")" == "$expected_sha" ]]; then
        log_ok "runitrs & runitrsd already present and verified (sha256: ${expected_sha:0:12}...). Skipping download."
        return 0
    fi

    if [[ -z "${RUNITRS_BIN:-}" ]]; then
        log_warn "RUNITRS_BIN is not set and ${target_bin} not found."
        return 1
    fi

    local tmp_dir
    tmp_dir="$(mktemp -d)"
    local archive="${tmp_dir}/runitrs.tar.gz"

    log_info "Downloading runitrs from ${RUNITRS_BIN}..."
    if command -v curl >/dev/null 2>&1; then
        curl -fSL "$RUNITRS_BIN" -o "$archive"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$archive" "$RUNITRS_BIN"
    else
        rm -rf "$tmp_dir"
        log_err "Neither curl nor wget is installed. Cannot download runitrs."
        exit 1
    fi

    if [[ -n "$expected_sha" ]]; then
        log_info "Verifying SHA256 checksum..."
        local actual_sha
        actual_sha="$(sha256sum "$archive" | awk '{print $1}')"
        if [[ "$actual_sha" != "$expected_sha" ]]; then
            rm -rf "$tmp_dir"
            log_err "SHA256 mismatch!"
            log_err "  Expected: ${expected_sha}"
            log_err "  Actual:   ${actual_sha}"
            exit 1
        fi
        log_ok "SHA256 checksum verified."
    fi

    log_info "Extracting runitrs archive..."
    local extract_dir="${tmp_dir}/extracted"
    mkdir -p "$extract_dir"
    tar -xzf "$archive" -C "$extract_dir"

    # Copy extracted binaries into init/
    local found_bins=()
    while IFS= read -r -d '' bin_file; do
        chmod +x "$bin_file"
        cp "$bin_file" "${init_dir}/$(basename "$bin_file")"
        found_bins+=("$(basename "$bin_file")")
    done < <(find "$extract_dir" -type f -print0)

    rm -rf "$tmp_dir"

    if [[ ! -x "$target_cli" || ! -x "$target_daemon" ]]; then
        log_err "Expected both 'runitrs' and 'runitrsd' inside ${RUNITRS_BIN} (found: ${found_bins[*]:-none})."
        exit 1
    fi

    echo "$expected_sha" > "$sha_stamp"
    log_ok "Installed runitrs binaries into ${init_dir}/: ${found_bins[*]}"
}

# ------------------------------------------------------------------------------
# Main
# ------------------------------------------------------------------------------
main() {
    echo "========================================"
    echo "  ${DISTRO_NAME} Build Environment Setup"
    echo "  Base: Debian | Init: runitrs (no systemd)"
    echo "========================================"
    echo ""

    detect_host_and_install_deps
    create_directories
    create_configs
    check_runitrs

    echo ""
    log_ok "Setup complete!"
    echo ""
    echo "Next steps:"
    echo "  1. Review/edit config/distro.conf"
    echo "  2. Put your compiled 'runitrs' binary into init/runitrs"
    echo "  3. Add your runitrs stage/service scripts into rootfs-overlay/etc/runitrs/ (or init/services/)"
    echo "  4. Proceed to build the Debian rootfs (without systemd) and pack the ISO."
}

main "$@"
