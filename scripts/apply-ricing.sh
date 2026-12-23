#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# VIYOs - Apply Windows 11 Dark XFCE Ricing to work/rootfs
# Themes: vinceliuice/Fluent-gtk-theme (Dark) + yeyushengfan258/Win11-icon-theme
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
ROOTFS_DIR="${PROJECT_ROOT}/work/rootfs"
RICING_CACHE="${PROJECT_ROOT}/work/ricing"

FLUENT_REPO="https://github.com/vinceliuice/Fluent-gtk-theme.git"
WIN11_ICON_REPO="https://github.com/yeyushengfan258/Win11-icon-theme.git"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "Error: jalankan script ini sebagai root (contoh: sudo ./scripts/apply-ricing.sh)" >&2
    exit 1
fi

if [[ ! -d "${ROOTFS_DIR}/home/viyos" ]]; then
    echo "Error: ${ROOTFS_DIR}/home/viyos belum ada. Jalankan sudo ./scripts/build-rootfs.sh terlebih dahulu." >&2
    exit 1
fi

mkdir -p "$RICING_CACHE"

# 1. Clone or reuse cached repositories
if [[ ! -f "${RICING_CACHE}/Fluent-gtk-theme/install.sh" ]]; then
    echo "[INFO] Mengunduh Fluent-gtk-theme..."
    rm -rf "${RICING_CACHE}/Fluent-gtk-theme"
    git clone --depth=1 "$FLUENT_REPO" "${RICING_CACHE}/Fluent-gtk-theme"
else
    echo "[INFO] Menggunakan cache Fluent-gtk-theme."
fi

if [[ ! -f "${RICING_CACHE}/Win11-icon-theme/install.sh" ]]; then
    echo "[INFO] Mengunduh Win11-icon-theme..."
    rm -rf "${RICING_CACHE}/Win11-icon-theme"
    git clone --depth=1 "$WIN11_ICON_REPO" "${RICING_CACHE}/Win11-icon-theme"
else
    echo "[INFO] Menggunakan cache Win11-icon-theme."
fi

# 2. Install GTK / XFWM4 theme (Fluent Dark), Win11 Icon theme & VIYOs main OS logo
echo "[INFO] Memasang Fluent-gtk-theme (Dark) & logo utama VIYOs..."
mkdir -p "${ROOTFS_DIR}/usr/share/themes" \
         "${ROOTFS_DIR}/usr/share/icons/hicolor/scalable/apps" \
         "${ROOTFS_DIR}/usr/share/pixmaps" \
         "${ROOTFS_DIR}/usr/share/backgrounds"

if [[ -f "${PROJECT_ROOT}/brands/viyos.svg" ]]; then
    cp -a "${PROJECT_ROOT}/brands/viyos.svg" "${ROOTFS_DIR}/usr/share/icons/hicolor/scalable/apps/viyos-logo.svg"
    cp -a "${PROJECT_ROOT}/brands/viyos.svg" "${ROOTFS_DIR}/usr/share/pixmaps/viyos.svg"
fi

# Remove previous Miserable_Xfce theme remnants if present
rm -rf "${ROOTFS_DIR}/usr/share/themes/Lavanda-Dark-Compact-Tokyonight" \
       "${ROOTFS_DIR}/usr/share/themes/cirkles" \
       "${ROOTFS_DIR}/usr/share/backgrounds/miserable-xfce"

(
    cd "${RICING_CACHE}/Fluent-gtk-theme"
    ./install.sh -d "${ROOTFS_DIR}/usr/share/themes" -c dark -t default --tweaks round || \
        ./install.sh -d "${ROOTFS_DIR}/usr/share/themes" -c dark -t default
)

THEME_NAME="Fluent-Dark"
if [[ -d "${ROOTFS_DIR}/usr/share/themes/Fluent-round-Dark" ]]; then
    THEME_NAME="Fluent-round-Dark"
fi
echo "[INFO] Menggunakan GTK/XFWM4 theme: ${THEME_NAME}"

echo "[INFO] Memasang Win11-icon-theme..."
(
    cd "${RICING_CACHE}/Win11-icon-theme"
    ./install.sh -d "${ROOTFS_DIR}/usr/share/icons"
)

ICON_THEME="Win11-dark"
if [[ ! -d "${ROOTFS_DIR}/usr/share/icons/Win11-dark" ]]; then
    ICON_THEME="Win11"
fi

# 3. Create clean Windows 11 Bloom-inspired Dark SVG Wallpaper (scales to any resolution)
WALLPAPER_PATH="/usr/share/backgrounds/viyos-win11-dark.svg"
cat > "${ROOTFS_DIR}${WALLPAPER_PATH}" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
  <defs>
    <radialGradient id="bg" cx="50%" cy="52%" r="75%">
      <stop offset="0%" stop-color="#0f294a"/>
      <stop offset="55%" stop-color="#081426"/>
      <stop offset="100%" stop-color="#040812"/>
    </radialGradient>
    <linearGradient id="petal1" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#60cdff" stop-opacity="0.92"/>
      <stop offset="100%" stop-color="#005fb8" stop-opacity="0.75"/>
    </linearGradient>
    <linearGradient id="petal2" x1="100%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#3a96dd" stop-opacity="0.88"/>
      <stop offset="100%" stop-color="#0b2c5c" stop-opacity="0.78"/>
    </linearGradient>
    <linearGradient id="petal3" x1="0%" y1="100%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="#0078d4" stop-opacity="0.85"/>
      <stop offset="100%" stop-color="#4cc2ff" stop-opacity="0.65"/>
    </linearGradient>
  </defs>
  <rect width="1920" height="1080" fill="url(#bg)"/>
  <g transform="translate(960,520)">
    <path d="M-20,-260 C160,-280 340,-140 310,40 C280,190 90,260 -70,210 C-220,160 -290,-20 -180,-170 C-130,-235 -80,-255 -20,-260 Z" fill="url(#petal2)"/>
    <path d="M40,-210 C220,-190 360,-30 290,130 C220,270 10,290 -130,190 C-250,100 -240,-90 -100,-180 C-50,-212 -5,-215 40,-210 Z" fill="url(#petal1)" opacity="0.85"/>
    <path d="M-120,-140 C40,-220 240,-140 230,40 C220,200 40,290 -120,220 C-260,160 -280,-30 -160,-120 Z" fill="url(#petal3)" opacity="0.7"/>
  </g>
</svg>
EOF

# 4. Configure XFCE, Panel, WhiskerMenu, Picom, Terminal for /etc/skel and /home/viyos
echo "[INFO] Mengatur layout Windows 11 Dark di /home/viyos dan /etc/skel..."
for target_home in "${ROOTFS_DIR}/etc/skel" "${ROOTFS_DIR}/home/viyos"; do
    # Clean old ricing leftovers
    rm -rf "${target_home}/.config/xfce4" \
           "${target_home}/.config/eww" \
           "${target_home}/.config/findex" \
           "${target_home}/.config/skippy-xd" \
           "${target_home}/.config/Kvantum" \
           "${target_home}/.assets"

    mkdir -p "${target_home}/.config/xfce4/xfconf/xfce-perchannel-xml" \
             "${target_home}/.config/xfce4/panel" \
             "${target_home}/.config/xfce4/terminal" \
             "${target_home}/.config/gtk-3.0" \
             "${target_home}/.config/fastfetch" \
             "${target_home}/.config/cava" \
             "${target_home}/.config/autostart"

    cat > "${target_home}/.config/cava/config" <<'EOF'
[input]
method = pulse
source = auto
EOF

    if [[ -f "${ROOTFS_DIR}/etc/fastfetch/config.jsonc" ]]; then
        cp -a "${ROOTFS_DIR}/etc/fastfetch/config.jsonc" "${target_home}/.config/fastfetch/config.jsonc"
    fi

    # Set Brave Browser as default browser for XFCE & xdg-open
    cat > "${target_home}/.config/xfce4/helpers.rc" <<'EOF'
WebBrowser=brave-browser
EOF
    cat > "${target_home}/.config/mimeapps.list" <<'EOF'
[Default Applications]
x-scheme-handler/http=brave-browser.desktop
x-scheme-handler/https=brave-browser.desktop
text/html=brave-browser.desktop
application/xhtml+xml=brave-browser.desktop
EOF

    # Remove blue oval pill behind WhiskerMenu Start button
    cat > "${target_home}/.config/gtk-3.0/gtk.css" <<'EOF'
#whiskermenu-button {
    background-color: transparent;
    background-image: none;
    border: none;
    border-radius: 6px;
    padding: 4px 8px;
    margin: 2px;
    box-shadow: none;
}
#whiskermenu-button:hover,
#whiskermenu-button:checked {
    background-color: rgba(255, 255, 255, 0.10);
}
EOF

    # Appearance (Fluent Dark + Win11-dark icons + Roboto font)
    cat > "${target_home}/.config/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xsettings" version="1.0">
  <property name="Net" type="empty">
    <property name="ThemeName" type="string" value="${THEME_NAME}"/>
    <property name="IconThemeName" type="string" value="${ICON_THEME}"/>
  </property>
  <property name="Gtk" type="empty">
    <property name="FontName" type="string" value="Roboto 10"/>
    <property name="CursorThemeName" type="string" value="Adwaita"/>
  </property>
  <property name="Xft" type="empty">
    <property name="Antialias" type="int" value="1"/>
    <property name="Hinting" type="int" value="1"/>
    <property name="HintStyle" type="string" value="hintslight"/>
    <property name="RGBA" type="string" value="rgb"/>
  </property>
</channel>
EOF

    # Window Manager (Fluent Dark, Win11 button layout, picom handles compositing)
    cat > "${target_home}/.config/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfwm4" version="1.0">
  <property name="general" type="empty">
    <property name="theme" type="string" value="${THEME_NAME}"/>
    <property name="button_layout" type="string" value="O|HMC"/>
    <property name="title_alignment" type="string" value="left"/>
    <property name="use_compositing" type="bool" value="false"/>
    <property name="raise_on_focus" type="bool" value="false"/>
    <property name="snap_to_border" type="bool" value="true"/>
    <property name="snap_to_windows" type="bool" value="true"/>
    <property name="tile_on_move" type="bool" value="true"/>
  </property>
</channel>
EOF

    # Desktop Wallpaper & clean desktop icons (cover QEMU, VirtualBox, and bare-metal monitor names)
    cat > "${target_home}/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-desktop" version="1.0">
  <property name="backdrop" type="empty">
    <property name="screen0" type="empty">
      <property name="monitorVirtual-1" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitorVirtual1" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitorVGA-1" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitorVGA-0" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitoreDP-1" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitorHDMI-1" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
      <property name="monitor0" type="empty">
        <property name="workspace0" type="empty">
          <property name="color-style" type="int" value="0"/>
          <property name="image-style" type="int" value="5"/>
          <property name="last-image" type="string" value="${WALLPAPER_PATH}"/>
        </property>
      </property>
    </property>
  </property>
  <property name="desktop-icons" type="empty">
    <property name="file-icons" type="empty">
      <property name="show-filesystem" type="bool" value="false"/>
      <property name="show-removable" type="bool" value="true"/>
    </property>
  </property>
</channel>
EOF

    # Windows 11 centered bottom taskbar (full-width dark bar, centered Start + Docklike, right tray + clock)
    cat > "${target_home}/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-panel" version="1.0">
  <property name="configver" type="int" value="2"/>
  <property name="panels" type="array">
    <value type="int" value="1"/>
    <property name="dark-mode" type="bool" value="true"/>
    <property name="panel-1" type="empty">
      <property name="position" type="string" value="p=8;x=0;y=0"/>
      <property name="length" type="double" value="100"/>
      <property name="length-adjust" type="bool" value="true"/>
      <property name="position-locked" type="bool" value="true"/>
      <property name="size" type="uint" value="46"/>
      <property name="icon-size" type="uint" value="24"/>
      <property name="background-style" type="uint" value="1"/>
      <property name="background-rgba" type="array">
        <value type="double" value="0.11"/>
        <value type="double" value="0.11"/>
        <value type="double" value="0.12"/>
        <value type="double" value="0.94"/>
      </property>
      <property name="mode" type="uint" value="0"/>
      <property name="nrows" type="uint" value="1"/>
      <property name="enable-struts" type="bool" value="true"/>
      <property name="plugin-ids" type="array">
        <value type="int" value="1"/>
        <value type="int" value="2"/>
        <value type="int" value="3"/>
        <value type="int" value="4"/>
        <value type="int" value="5"/>
        <value type="int" value="6"/>
        <value type="int" value="7"/>
        <value type="int" value="8"/>
      </property>
    </property>
  </property>
  <property name="plugins" type="empty">
    <property name="plugin-1" type="string" value="separator">
      <property name="expand" type="bool" value="true"/>
      <property name="style" type="uint" value="0"/>
    </property>
    <property name="plugin-2" type="string" value="whiskermenu"/>
    <property name="plugin-3" type="string" value="docklike"/>
    <property name="plugin-4" type="string" value="separator">
      <property name="expand" type="bool" value="true"/>
      <property name="style" type="uint" value="0"/>
    </property>
    <property name="plugin-5" type="string" value="systray">
      <property name="square-icons" type="bool" value="true"/>
      <property name="icon-size" type="int" value="20"/>
    </property>
    <property name="plugin-6" type="string" value="pulseaudio">
      <property name="enable-keyboard-shortcuts" type="bool" value="true"/>
    </property>
    <property name="plugin-7" type="string" value="clock">
      <property name="mode" type="uint" value="2"/>
      <property name="digital-layout" type="uint" value="3"/>
      <property name="digital-time-font" type="string" value="Roboto 9"/>
      <property name="digital-time-format" type="string" value="%H:%M%n%d/%m/%Y"/>
    </property>
    <property name="plugin-8" type="string" value="showdesktop"/>
  </property>
</channel>
EOF

    # Whisker Menu config (VIYOs main logo as Start Menu button)
    cat > "${target_home}/.config/xfce4/panel/whiskermenu-2.rc" <<'EOF'
button-icon=viyos-logo
show-button-title=false
show-button-icon=true
view-mode=1
menu-width=540
menu-height=580
position-search-alternate=true
position-commands-alternate=true
position-categories-alternate=true
command-shutdown=/usr/sbin/poweroff
command-restart=/usr/sbin/reboot
EOF

    # Docklike pinned apps (Brave, Terminal, Folder/Thunar — without .desktop suffix)
    cat > "${target_home}/.config/xfce4/panel/docklike-3.rc" <<'EOF'
[user]
pinned=brave-browser;xfce4-terminal;thunar;
showPreviews=false
indicatorStyle=0
EOF

    # Clean dark Terminal config
    cat > "${target_home}/.config/xfce4/terminal/terminalrc" <<'EOF'
[Configuration]
FontName=JetBrains Mono 11
ColorForeground=#e6edf3
ColorBackground=#111318
ColorCursor=#60cdff
BackgroundMode=TERMINAL_BACKGROUND_SOLID
MiscMenubarDefault=FALSE
MiscDefaultGeometry=95x26
EOF

    # Lightweight Picom config (xrender avoids slow software GLX/llvmpipe in VirtualBox)
    cat > "${target_home}/.config/picom.conf" <<'EOF'
backend = "xrender";
vsync = false;
corner-radius = 8;
rounded-corners-exclude = [
  "window_type = 'dock'",
  "window_type = 'desktop'"
];
shadow = false;
fading = false;
EOF

    cat > "${target_home}/.config/autostart/picom.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Picom Compositor
Exec=sh -c "picom --config $HOME/.config/picom.conf -b || picom --backend xrender --config $HOME/.config/picom.conf -b"
OnlyShowIn=XFCE;
X-XFCE-Autostart-Override=true
EOF

    cat > "${target_home}/.config/autostart/viyos-wallpaper.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=VIYOs Wallpaper
Exec=sh -c 'for m in \$(xrandr --query | awk "/ connected/{print \\\$1}"); do xfconf-query -c xfce4-desktop -p "/backdrop/screen0/monitor\${m}/workspace0/last-image" -n -t string -s "${WALLPAPER_PATH}"; xfconf-query -c xfce4-desktop -p "/backdrop/screen0/monitor\${m}/workspace0/image-style" -n -t int -s 5; done'
OnlyShowIn=XFCE;
X-XFCE-Autostart-Override=true
EOF

    cat > "${target_home}/.config/autostart/viyos-greeting.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=VIYOs Greeting
Comment=Panduan cepat VIYOs
Exec=/usr/bin/viyos-greeting
Icon=viyos-logo
Terminal=false
X-GNOME-Autostart-enabled=true
Hidden=false
EOF
done

# 5. Configure LightDM GTK Greeter to match Windows 11 Dark
GREETER_CONF="${ROOTFS_DIR}/etc/lightdm/lightdm-gtk-greeter.conf"
if [[ -f "$GREETER_CONF" ]]; then
    sed -i \
        -e "s|^#\?theme-name=.*|theme-name=${THEME_NAME}|" \
        -e "s|^#\?icon-theme-name=.*|icon-theme-name=${ICON_THEME}|" \
        -e "s|^#\?font-name=.*|font-name=Roboto 10|" \
        -e "s|^#\?background=.*|background=${WALLPAPER_PATH}|" \
        "$GREETER_CONF"
fi

# 6. Refresh icon/font cache & fix ownership inside chroot
echo "[INFO] Memperbarui icon/font cache & ownership /home/viyos..."
chroot "${ROOTFS_DIR}" /bin/bash -euo pipefail -c "
export PATH=\"/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\"
chown -R viyos:viyos /home/viyos
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f /usr/share/icons/${ICON_THEME} 2>/dev/null || true
    gtk-update-icon-cache -f /usr/share/icons/hicolor 2>/dev/null || true
fi
if command -v fc-cache >/dev/null 2>&1; then
    fc-cache -f
fi
"

echo "[OK] Windows 11 Dark ricing (${THEME_NAME} + ${ICON_THEME}) berhasil diterapkan!"
