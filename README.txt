VIYOs
=====

VIYOs is a custom, Debian-based Linux distribution engineered without systemd.
It replaces the standard Debian init system with runitrs (runitrsd as PID 1 and
runitrs as the service management CLI), providing a minimal, transparent, and
strictly controlled userland built from a clean debootstrap base.

Architecture Overview
---------------------
- Base System : Debian (configured in config/distro.conf, default: bookworm amd64)
- Init / PID 1: runitrsd (/usr/sbin/init mounts virtual filesystems and execs
                /bin/runitrsd as PID 1)
- Service Mgr : runitrs CLI communicating over /dev/shm/runitrs.sock
- Service Defs: YAML unit definitions in /etc/runitrs/services/*.yaml
- Anti-Systemd: APT pinning in rootfs-overlay/etc/apt/preferences.d/no-systemd
                blocks systemd, systemd-sysv, systemd-timesyncd, and
                systemd-resolved from being installed.
- Live Boot   : SquashFS root filesystem + GRUB2 bootable ISO via live-boot.

Repository Layout
-----------------
- setup.sh              Host dependency check, workspace initialization, and
                        verified download of the runitrs release binaries.
- config/distro.conf    Distribution metadata, Debian suite, architecture,
                        and mirror configuration.
- init/                 Staging directory for downloaded runitrs/runitrsd
                        binaries and checksum stamps.
- rootfs-overlay/       Files overlaid directly onto the target rootfs (/)
                        following Debian usrmerge conventions (/usr/bin,
                        /usr/sbin).
- scripts/
  - build-rootfs.sh     Bootstraps Debian without systemd, installs kernel,
                        live-boot, udev, and configures runitrsd as PID 1.
  - chroot.sh           Opens an interactive chroot shell inside work/rootfs
                        with virtual filesystems mounted and automatic cleanup.
  - build-iso.sh        Compresses work/rootfs into filesystem.squashfs and
                        generates a bootable GRUB ISO in output/.
  - test-qemu.sh        Boots the generated ISO in QEMU (with KVM if present).
- docs/                 Additional documentation and customization guides.

Build & Verification Workflow
-----------------------------
1. Initialize the host build environment and fetch runitrs:
     ./setup.sh

2. Build the Debian root filesystem (requires root):
     sudo ./scripts/build-rootfs.sh
   (Pass --clean to wipe work/rootfs and bootstrap from scratch.)

3. Optional: inspect or customize the rootfs interactively:
     sudo ./scripts/chroot.sh

4. Package the bootable Live ISO (requires root so restricted binaries such
   as 0750 root:runitrs executables are read properly):
     sudo ./scripts/build-iso.sh

5. Test the ISO in QEMU:
     ./scripts/test-qemu.sh
   (Use NOGUI=1 ./scripts/test-qemu.sh for serial console output.)

Default Live Credentials
------------------------
- User    : root
- Password: viyos

License
-------
Proprietary and private. See LICENSE for terms.
