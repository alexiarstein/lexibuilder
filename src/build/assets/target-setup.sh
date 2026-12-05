#!/bin/bash
# lexibuilder · deja como sistema instalado lo que se copió de la ISO al disco.
# Corre DENTRO del disco destino (chroot). Lo usan el instalador de consola y Calamares.
#
#   target-setup prepare               saca lo que solo sirve en la sesión live
#   target-setup grub-package [disco]  instala el paquete de GRUB de este firmware (UEFI o BIOS)
#   target-setup finish                borra el instalador del sistema instalado
set -u
. /usr/lib/lexibuilder/installer.conf
export DEBIAN_FRONTEND=noninteractive
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

log() { printf 'lexibuilder: %s\n' "$*"; }

installed() { dpkg-query -W -f='${Status}' "$1" 2>/dev/null | grep -q 'ok installed'; }

prepare() {
    # la sesión live: su usuario, el inicio automático y el sudo sin contraseña
    if [ -n "$LIVE_USER" ] && id -u "$LIVE_USER" >/dev/null 2>&1; then
        log "borrando el usuario de la sesión live ($LIVE_USER)"
        userdel --remove "$LIVE_USER" 2>/dev/null || userdel "$LIVE_USER" || true
    fi
    # root queda bloqueado; el instalador le pone contraseña solo si se la pidieron
    usermod -p '!' root
    rm -f /etc/sudoers.d/lexibuilder-live
    rm -f /etc/systemd/system/getty@tty1.service.d/lexibuilder-autologin.conf
    rmdir --ignore-fail-on-non-empty /etc/systemd/system/getty@tty1.service.d 2>/dev/null || true
    rm -f /etc/lightdm/lightdm.conf.d/50-lexibuilder-autologin.conf /etc/sddm.conf.d/50-lexibuilder-autologin.conf
    if [ -f /etc/gdm3/daemon.conf ]; then
        sed -i '/^# lexibuilder-live/,/^# \/lexibuilder-live/d' /etc/gdm3/daemon.conf
    fi
    rm -f /etc/profile.d/lexibuilder-install.sh /etc/xdg/autostart/lexibuilder-installer.desktop

    # paquetes que solo tienen sentido en la ISO
    pkgs=""
    for p in live-boot live-boot-initramfs-tools live-config live-config-systemd live-tools calamares; do
        if installed "$p"; then pkgs="$pkgs $p"; fi
    done
    if [ -n "$pkgs" ]; then
        log "quitando:$pkgs"
        # shellcheck disable=SC2086
        dpkg --purge $pkgs || log "no se pudo quitar alguno de:$pkgs (no impide arrancar)"
    fi
}

grub_package() {
    disk=${1:-}
    if [ -d /sys/firmware/efi ]; then pkg=grub-efi-amd64; else pkg=grub-pc; fi
    deb=$(ls /usr/share/lexibuilder/debs/"$pkg"_*.deb 2>/dev/null | head -n 1)
    if [ -z "$deb" ]; then
        log "no está $pkg en la imagen: GRUB funciona igual, sin el paquete de plataforma"
    else
        if [ "$pkg" = grub-pc ]; then
            if [ -n "$disk" ]; then
                echo "grub-pc grub-pc/install_devices multiselect $disk" | debconf-set-selections
            else
                echo "grub-pc grub-pc/install_devices_empty boolean true" | debconf-set-selections
            fi
        else
            echo "grub-efi-amd64 grub2/force_efi_extra_removable boolean true" | debconf-set-selections
        fi
        log "instalando $pkg"
        if ! dpkg -i "$deb"; then
            log "no se pudo instalar $pkg: GRUB queda instalado, pero sin el paquete de plataforma"
            dpkg --purge "$pkg" >/dev/null 2>&1 || true
        fi
    fi
    [ -f /etc/default/grub ] || cp /usr/share/grub/default/grub /etc/default/grub
    mkdir -p /etc/default/grub.d
    printf '# lexibuilder: el menú de GRUB con el nombre de la distro\nGRUB_DISTRIBUTOR="%s"\n' "$DISTRO_NAME" \
        > /etc/default/grub.d/lexibuilder.cfg
}

finish() {
    rm -f "/usr/sbin/$INSTALL_CMD" /usr/share/applications/lexibuilder-installer.desktop
    rm -rf /etc/calamares /usr/share/lexibuilder
    # este mismo script: bash ya lo tiene abierto, se puede borrar
    rm -rf /usr/lib/lexibuilder
}

case "${1:-}" in
    prepare) prepare ;;
    grub-package) grub_package "${2:-}" ;;
    finish) finish ;;
    *)
        echo "uso: $0 prepare | grub-package [disco] | finish" >&2
        exit 2
        ;;
esac
