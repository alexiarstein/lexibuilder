#!/bin/bash
# Instalador de consola generado por lexibuilder. Copia el sistema live al disco que
# elijas y lo deja booteando en UEFI y en BIOS (GPT con partición EFI y BIOS boot).
set -Eeuo pipefail

. /usr/lib/lexibuilder/installer.conf

MEDIUM=/run/live/medium
SQUASHFS=$MEDIUM/live/filesystem.squashfs
TARGET=/mnt/$DISTRO_ID-install
SETUP=/usr/lib/lexibuilder/target-setup

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
    C=$'\e['"${BRAND_COLOR}m" B=$'\e[1m' D=$'\e[2m' RED=$'\e[1;31m' GRN=$'\e[1;32m' YEL=$'\e[1;33m' R=$'\e[0m'
else
    C='' B='' D='' RED='' GRN='' YEL='' R=''
fi

step() { printf '\n%s━━%s %s%s%s\n' "$C" "$R" "$B" "$*" "$R"; }
ok() { printf '   %s✓%s %s\n' "$GRN" "$R" "$*"; }
warn() { printf '   %s!%s %s\n' "$YEL" "$R" "$*" >&2; }
die() {
    printf '\n%s✗ %s%s\n\n' "$RED" "$*" "$R" >&2
    exit 1
}
trim() { sed 's/^[[:space:]]*//; s/[[:space:]]*$//'; }

if [ "$(id -u)" -ne 0 ]; then
    if command -v sudo >/dev/null; then exec sudo -- "$0" "$@"; fi
    die "Hace falta root: su -c $INSTALL_CMD"
fi

cleanup() {
    if mountpoint -q "$TARGET" 2>/dev/null; then
        sync
        umount -R "$TARGET" 2>/dev/null || umount -lR "$TARGET" 2>/dev/null || true
    fi
}
trap cleanup EXIT
trap 'die "Falló un paso (línea $LINENO). Si ya se había particionado, el disco quedó a medio instalar."' ERR

printf '\n%s%s  Instalar %s%s\n' "$C" "$B" "$DISTRO_TITLE" "$R"
printf '%s  Copia el sistema que estás usando a un disco, para arrancarlo sin el USB.%s\n' "$D" "$R"
printf '%s  Ctrl-C cancela en cualquier momento antes de confirmar.%s\n' "$D" "$R"

[ -f "$SQUASHFS" ] || die "No encontré $SQUASHFS: este instalador funciona desde la sesión live de la ISO."
if [ -d /sys/firmware/efi ]; then FIRMWARE=UEFI; else FIRMWARE=BIOS; fi

# ─── disco ────────────────────────────────────────────────────────────────────
# el disco desde el que arrancó la ISO no se ofrece
live_disk=""
src=$(findmnt -nro SOURCE "$MEDIUM" 2>/dev/null || true)
if [ -n "$src" ] && [ -b "$src" ]; then
    parent=$(lsblk -nro PKNAME "$src" 2>/dev/null | head -n 1 || true)
    if [ -n "$parent" ]; then live_disk=/dev/$parent; else live_disk=$src; fi
fi

DISKS=()
while read -r name type ro; do
    [ "$type" = disk ] && [ "$ro" = 0 ] || continue
    [ "$name" != "$live_disk" ] || continue
    case "$name" in /dev/zram* | /dev/loop*) continue ;; esac
    DISKS+=("$name")
done < <(lsblk -dpnro NAME,TYPE,RO)
[ ${#DISKS[@]} -gt 0 ] || die "No hay ningún disco donde instalar (el de la ISO no cuenta)."

step "¿En qué disco?"
for i in "${!DISKS[@]}"; do
    d=${DISKS[$i]}
    printf '   %s%2d)%s %-14s %8s  %s\n' "$C" $((i + 1)) "$R" "$d" "$(lsblk -dno SIZE "$d" | trim)" "$(lsblk -dno MODEL "$d" | trim)"
    parts=$(lsblk -lno NAME,FSTYPE,LABEL "$d" | tail -n +2 | awk '{ $1 = $1; print }' | paste -sd ',' - | sed 's/,/ · /g')
    [ -z "$parts" ] || printf '       %s%s%s\n' "$D" "$parts" "$R"
done
while :; do
    read -r -p "   Número: " n
    if [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -ge 1 ] && [ "$n" -le ${#DISKS[@]} ]; then
        DISK=${DISKS[$((n - 1))]}
        break
    fi
    warn "Elegí un número de la lista."
done

need=$(($(stat -c %s "$SQUASHFS") * 4 + 2 * 1024 * 1024 * 1024))
have=$(lsblk -bdno SIZE "$DISK" | trim)
[ "$have" -ge "$need" ] || die "$DISK es muy chico: hacen falta al menos $((need / 1024 / 1024 / 1024 + 1)) GB."

# ─── usuario ──────────────────────────────────────────────────────────────────
step "Tu sistema"
default_host=$(cat /etc/hostname 2>/dev/null || echo "$DISTRO_ID")
while :; do
    read -r -p "   Nombre del equipo [$default_host]: " HOST
    HOST=${HOST:-$default_host}
    if [[ "$HOST" =~ ^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$ ]]; then break; fi
    warn "Letras, números y '-' (sin '-' en las puntas)."
done
while :; do
    read -r -p "   Tu usuario: " USERNAME
    if [[ "$USERNAME" =~ ^[a-z_][a-z0-9_-]{0,31}$ ]] && [ "$USERNAME" != root ]; then break; fi
    warn "Minúsculas, números, '_' o '-', empezando con una letra."
done

# deja la contraseña en PW; con $2 = vacia se acepta vacía
read_password() {
    local a b
    while :; do
        read -r -s -p "   $1: " a
        echo
        if [ -z "$a" ]; then
            if [ "${2:-}" = vacia ]; then
                PW=''
                return
            fi
            warn "No puede quedar vacía."
            continue
        fi
        case "$a" in *:*)
            warn "No puede tener ':'."
            continue
            ;;
        esac
        read -r -s -p "   Repetila: " b
        echo
        if [ "$a" = "$b" ]; then
            PW=$a
            return
        fi
        warn "No coinciden, probá de nuevo."
    done
}
read_password "Contraseña de $USERNAME"
USER_PW=$PW
printf '   %sroot: vacía = bloqueado, se administra con sudo (recomendado).%s\n' "$D" "$R"
read_password "Contraseña de root" vacia
ROOT_PW=$PW

# ─── confirmación ─────────────────────────────────────────────────────────────
step "Resumen"
printf '   Disco     %s  %s %s\n' "$DISK" "$(lsblk -dno SIZE "$DISK" | trim)" "$(lsblk -dno MODEL "$DISK" | trim)"
printf '   Arranque  UEFI y BIOS (ahora arrancaste en %s)\n' "$FIRMWARE"
printf '   Equipo    %s\n' "$HOST"
printf '   Usuario   %s (puede usar sudo)\n' "$USERNAME"
if [ -n "$ROOT_PW" ]; then printf '   root      con contraseña\n'; else printf '   root      bloqueado\n'; fi
printf '\n   %sSe va a BORRAR TODO lo que hay en %s.%s\n' "$RED" "$DISK" "$R"
read -r -p "   Escribí BORRAR para seguir: " confirm
[ "$confirm" = BORRAR ] || die "Cancelado: no se tocó nada."

# ─── particiones ──────────────────────────────────────────────────────────────
step "Particionando $DISK"
for p in $(lsblk -lnpo NAME "$DISK" | tail -n +2); do
    umount "$p" 2>/dev/null || true
    swapoff "$p" 2>/dev/null || true
done
wipefs -aq "$DISK"
sfdisk -q --wipe always --wipe-partitions always "$DISK" >/dev/null <<PARTS
label: gpt
size=1MiB, type=21686148-6449-6E6F-744E-656564454649, name="bios"
size=512MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="EFI"
type=4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709, name="$DISTRO_ID"
PARTS
udevadm settle 2>/dev/null || true
part() { case "$DISK" in *[0-9]) printf '%sp%s' "$DISK" "$1" ;; *) printf '%s%s' "$DISK" "$1" ;; esac }
ESP=$(part 2)
ROOT=$(part 3)
for _ in 1 2 3 4 5 6 7 8 9 10; do
    if [ -b "$ROOT" ]; then break; fi
    sleep 1
done
[ -b "$ROOT" ] || die "No apareció la partición $ROOT."
mkfs.vfat -F 32 -n EFI "$ESP" >/dev/null
mkfs.ext4 -q -F -L "${DISTRO_ID:0:16}" "$ROOT"
ok "GPT: BIOS boot 1 MB · EFI 512 MB · sistema $(lsblk -dno SIZE "$ROOT" | trim) en ext4"

# ─── copia ────────────────────────────────────────────────────────────────────
step "Copiando el sistema (tarda unos minutos)"
mkdir -p "$TARGET"
mount "$ROOT" "$TARGET"
unsquashfs -f -d "$TARGET" "$SQUASHFS"
if ! compgen -G "$TARGET/boot/vmlinuz-*" >/dev/null; then
    cp "$MEDIUM/live/vmlinuz" "$TARGET/boot/vmlinuz-$(uname -r)"
fi
mkdir -p "$TARGET/boot/efi"
mount "$ESP" "$TARGET/boot/efi"
cat >"$TARGET/etc/fstab" <<FSTAB
# /etc/fstab: lo generó el instalador de $DISTRO_NAME
UUID=$(blkid -s UUID -o value "$ROOT")  /          ext4  errors=remount-ro  0  1
UUID=$(blkid -s UUID -o value "$ESP")   /boot/efi  vfat  umask=0077         0  1
FSTAB
ok "sistema copiado"

mount -t proc proc "$TARGET/proc"
mount --rbind /sys "$TARGET/sys"
mount --make-rslave "$TARGET/sys"
mount --rbind /dev "$TARGET/dev"
mount --make-rslave "$TARGET/dev"
mount -t tmpfs tmpfs "$TARGET/run"
in_target() {
    chroot "$TARGET" /usr/bin/env -i PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
        LANG=C.UTF-8 HOME=/root DEBIAN_FRONTEND=noninteractive "$@"
}

# ─── configuración ────────────────────────────────────────────────────────────
step "Configurando"
printf '%s\n' "$HOST" >"$TARGET/etc/hostname"
if grep -q '^127\.0\.1\.1' "$TARGET/etc/hosts"; then
    sed -i "s/^127\.0\.1\.1.*/127.0.1.1   $HOST/" "$TARGET/etc/hosts"
else
    printf '127.0.1.1   %s\n' "$HOST" >>"$TARGET/etc/hosts"
fi
rm -f "$TARGET/etc/machine-id"
in_target systemd-machine-id-setup >/dev/null
in_target "$SETUP" prepare
groups=""
for g in sudo users audio video plugdev netdev cdrom dip bluetooth lpadmin scanner; do
    if in_target getent group "$g" >/dev/null; then groups="${groups:+$groups,}$g"; fi
done
in_target useradd -m -s /bin/bash ${groups:+-G "$groups"} "$USERNAME"
printf '%s:%s\n' "$USERNAME" "$USER_PW" | in_target chpasswd
if [ -n "$ROOT_PW" ]; then printf 'root:%s\n' "$ROOT_PW" | in_target chpasswd; fi
ok "equipo $HOST, usuario $USERNAME"

step "Preparando el arranque"
if compgen -G "$TARGET/boot/initrd.img-*" >/dev/null; then
    in_target update-initramfs -u -k all
else
    in_target update-initramfs -c -k all
fi
in_target "$SETUP" grub-package "$DISK"
booted=0
if in_target grub-install --target=i386-pc "$DISK"; then booted=1; else warn "No se pudo instalar GRUB para BIOS."; fi
if [ "$FIRMWARE" = UEFI ]; then
    in_target grub-install --target=x86_64-efi --efi-directory=/boot/efi --bootloader-id="$DISTRO_ID" ||
        warn "No se pudo crear la entrada UEFI: queda la de respaldo."
fi
# ruta de respaldo (EFI/BOOT/BOOTX64.EFI): arranca aunque el firmware no tenga la entrada
if in_target grub-install --target=x86_64-efi --efi-directory=/boot/efi --removable --no-nvram; then
    booted=1
else
    warn "No se pudo instalar GRUB para UEFI."
fi
[ "$booted" = 1 ] || die "No se pudo instalar GRUB: el disco no va a arrancar."
in_target update-grub
in_target "$SETUP" finish
ok "GRUB para UEFI y BIOS"

cleanup
trap - EXIT ERR
step "¡Listo!"
printf '   %s quedó instalado en %s.\n' "$DISTRO_TITLE" "$DISK"
printf '   Sacá el USB (o la ISO), reiniciá y entrá con %s%s%s.\n\n' "$B" "$USERNAME" "$R"
read -r -p "   ¿Reiniciar ahora? [s/N] " again || true
case "${again:-}" in s | S | si | sí | y | Y) systemctl reboot ;; esac
