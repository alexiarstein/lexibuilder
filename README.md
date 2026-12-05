# lexibuilder

Armá tu propia distro **basada en Debian** desde una TUI. Elegís base, perfil de paquetes, escritorio, idioma y usuarios; lexibuilder hace el `debootstrap`, configura el sistema en un chroot y genera una ISO booteable en **UEFI y BIOS**: se prueba en vivo desde un USB y, si querés, trae un **instalador** (de consola o gráfico, con Calamares) para dejarla en el disco. Con el modo **para compartir** la ISO no lleva contraseñas ni datos tuyos, así la podés distribuir.

## Requisitos

Se recomienda correrlo en **GoldenDog Linux 2** o **Debian 13 (trixie)**, en una PC `amd64`. Sirve cualquier derivada de Debian que tenga Rust 1.85 o más nuevo en sus repositorios. Hace falta `sudo`: el build monta y arma el sistema como root.

### Para compilar lexibuilder

```bash
sudo apt install -y cargo rustc
```

El paquete `rustc` ya trae `gcc` y `binutils` (el linker). No hace falta `rustup`: el `rustc` 1.85 de trixie alcanza.

### Para construir la ISO

```bash
sudo apt install -y debootstrap squashfs-tools xorriso grub-common mtools grub-efi-amd64-bin grub-pc-bin
```

| paquete | para qué |
|---|---|
| `debootstrap` | crear el sistema base Debian |
| `squashfs-tools` | comprimir el rootfs (`mksquashfs`) |
| `xorriso` | armar la ISO |
| `grub-common` | hacer la ISO booteable (`grub-mkrescue`) |
| `mtools` | crear la partición EFI de la ISO |
| `grub-efi-amd64-bin` | arranque UEFI |
| `grub-pc-bin` | arranque BIOS legacy (opcional, pero sin él la ISO solo arranca en UEFI) |

### Para probar la ISO en una VM (opcional)

```bash
sudo apt install -y qemu-system-x86 ovmf
sudo adduser "$USER" kvm   # cerrá sesión y volvé a entrar para que tome el grupo
```

- `qemu-system-x86`: la máquina virtual.
- `ovmf`: firmware UEFI para QEMU. Sin él, la VM arranca en modo BIOS.
- grupo `kvm`: acelera la VM con KVM. Sin él anda igual, pero muy lento. La virtualización (VT-x/AMD-V) tiene que estar activada en el BIOS.

## Instalación

```bash
cargo install --path .
lexibuilder check   # revisa que estén todas las herramientas y dice qué falta instalar
```

`cargo install` deja el binario en `~/.cargo/bin`: si `lexibuilder` no se encuentra, agregá esa carpeta al `PATH`.

## Uso

```bash
lexibuilder
```

- **`d` Diseñar**: asistente de 10 pasos (Identidad, Marca, Base Debian, Perfil, Escritorio, Paquetes, Idioma y región, Usuarios, Imagen, Resumen). Valida cada campo y marca en la barra lateral lo que falta corregir. En Usuarios se decide si la ISO es *para compartir*; en Imagen, si trae instalador.
- **`c` Construir**: muestra en vivo cada etapa, con barras de progreso reales (debootstrap, apt, mksquashfs, xorriso) y el registro completo. Si no sos root, guarda la configuración y se relanza con `sudo`.
- **`t` Retocar a mano**: abre una shell dentro del rootfs del último build (con red y APT) y al salir ofrece regenerar *solo la ISO*, sin rehacer el rootfs.
- **`p` Probar**: arranca la ISO en QEMU con UEFI (si hay OVMF), KVM y la RAM adecuada.
- **`n` Empezar de cero**: aparta tu diseño como `config/lexibuilder.toml.bak` y abre una distro nueva con los valores por defecto. No toca `build/`: la base en caché se reusa y tus ISOs quedan. Las copias `.bak` tienen contraseñas, por eso están en `.gitignore`.

En el asistente: `↑↓` campo (en el borde pasa al paso de al lado) · `Tab`/`Shift-Tab` paso · `1`…`0` ir directo a un paso · `←→` opciones · `Espacio` marcar · `Ctrl-S` guardar · `Ctrl-B` construir · `F1` ayuda.

## Tu marca, no la de Debian

El paso **Marca** define cómo se presenta la distro: nombre visible ("LexiDeb"), color, sitio web y mensaje de bienvenida. Con eso lexibuilder genera:

- `/usr/lib/os-release` (`PRETTY_NAME`, `NAME`, `ID`, `ANSI_COLOR`, `HOME_URL`), con `ID_LIKE=debian` y `VERSION_CODENAME` para que los scripts de terceros sigan reconociéndola. Se protege con `dpkg-divert`, así una actualización de `base-files` no lo pisa.
- `/etc/issue` y `/etc/issue.net` (lo que se ve antes del login), el menú de GRUB y el "Welcome to …" de systemd: solo tu nombre.
- `/etc/motd` con tu mensaje (si `overlay/etc/motd` existe, gana ese).

## Instalar en un disco

En el paso **Imagen** elegís si la ISO trae instalador:

| Instalador | Qué hace |
|---|---|
| `ninguno` | solo live: se prueba, pero no se instala |
| `consola` | `sudo <distro>-install` en la sesión live (se avisa al iniciar sesión) |
| `grafico` | Calamares, con un ícono "Instalar …" en el escritorio; trae también el de consola. Solo con escritorio |

El de consola pregunta disco, nombre del equipo, usuario y contraseña (la de root es opcional: vacía = bloqueado, se usa sudo), pide escribir `BORRAR` para confirmar y después:

- particiona en GPT con BIOS boot (1 MB), EFI (512 MB) y el sistema en ext4, así el disco **arranca en UEFI y en BIOS**;
- copia el sistema de la ISO (`unsquashfs`), arma el `fstab` por UUID y un `machine-id` nuevo;
- saca lo que solo sirve en vivo: el usuario de la sesión live, el inicio automático, el sudo sin contraseña, `live-boot` y el propio instalador;
- instala GRUB para los dos firmwares, con tu marca en el menú.

Calamares hace lo mismo con ventanas, usando la marca del paso Marca (nombre, versión, sitio y un logo con tu color). Si querés tu propio logo, poné un PNG en `overlay/etc/calamares/branding/<id>/logo.png`.

## ISO para compartir

En **Usuarios**, *Para compartir* (viene activado en distros nuevas) deja la ISO lista para distribuir:

- la sesión live entra con un usuario sin contraseña (`live` por defecto) que usa sudo sin contraseña;
- root queda bloqueado: no hay ninguna contraseña adentro de la ISO;
- al instalar, ese usuario se reemplaza por el de quien instala.

Sin *Para compartir* usás tus propias contraseñas (la de root puede quedar vacía: root bloqueado) y el resumen avisa que la ISO no es para compartir.

En los dos modos, lexibuilder limpia lo que no tiene que viajar en la ISO: el historial de comandos (también el de *Retocar a mano*), los logs del build (APT anotaría quién construyó), la semilla aleatoria, el `machine-id` y las claves de host SSH, que se generan en cada máquina al arrancar.

## Arranque

El menú de GRUB de la ISO tiene: normal, modo texto + consola serie, todo en RAM y **con persistencia**. Para guardar cambios entre arranques, creá en el USB una partición ext4 con etiqueta `persistence` y adentro un archivo `persistence.conf` con la línea `/ union`.

## Retoques: a mano, overlay y hooks

| Querés… | Usá |
|---|---|
| probar algo o hacer un cambio puntual para esta ISO | **Retocar a mano** (`t`) o la opción *Pausar para retocar a mano* del Resumen (`build --shell`) |
| que un archivo quede siempre igual | `overlay/` (se copia tal cual al rootfs) |
| que un comando corra en cada build | `hooks/*.sh` (corren dentro del chroot, en orden; ver `hooks/10-prompt.sh.example`) |

Ojo: un build completo rehace el rootfs desde cero, así que los retoques a mano se pierden. Lo permanente va en `overlay/` o `hooks/`.

### Sin interfaz

```bash
lexibuilder show                 # configuración y paquetes resultantes
lexibuilder profiles             # perfiles, grupos y escritorios disponibles
sudo lexibuilder build           # check → bootstrap → configure → iso
sudo lexibuilder build --force-bootstrap
sudo lexibuilder build --shell   # pausa con una shell en el chroot antes de la ISO
sudo lexibuilder shell           # shell en el rootfs del último build…
sudo lexibuilder iso             # …y empaquetar los retoques sin rehacer nada
lexibuilder run [--uefi|--bios] [--nographic] [--ram 2048]
sudo lexibuilder clean [--all]
```

Las etapas sueltas siguen estando: `bootstrap [--force]`, `configure`, `iso`. Con `--dir` (o `LEXIBUILDER_DIR`) se usa otro directorio de proyecto.

## Proyecto

```text
.
├── config/lexibuilder.toml   # tu distro (se edita desde la TUI o a mano; permisos 600)
├── overlay/                  # archivos que se copian tal cual al rootfs (ej. etc/motd)
├── hooks/                    # scripts *.sh que corren dentro del chroot en cada build
└── build/                    # generado
    ├── base/                 # resultado de debootstrap, en caché
    ├── rootfs/               # copia de trabajo, se rehace en cada build
    ├── cache/apt/            # .deb descargados, reutilizados entre builds
    ├── lexibuilder.log       # registro del último build
    └── <nombre>-<versión>-<arch>.iso
```

## Cómo construye

- **Base en caché**: `debootstrap --variant=minbase` corre una sola vez; se rehace sola si cambiás release, arquitectura o mirror.
- **Builds limpios**: cada build parte de una copia nueva de la base, así sacar un escritorio o un paquete realmente lo saca.
- **Seguro**: los paquetes se pasan como argumentos (sin `bash -c`), las contraseñas van por stdin a `chpasswd`, los comandos del chroot corren sin el entorno del host, el chroot se desmonta aunque falle o canceles, y nunca se borra un directorio con algo montado adentro.
- **Cancelable**: `q` en la TUI o `Ctrl-C` cortan todo el grupo de procesos (apt, dpkg…) y desmontan.
- **GRUB por consola serie**: el menú también sale por `ttyS0`, así `run --nographic` funciona.
- Repositorios en formato deb822, con `-updates` y `-security` (menos en sid, que no los tiene).

## Pendiente

- [ ] Soporte en inglés: la TUI, los mensajes de la CLI y el README están solo en español.

## Licencia

© 2026 Alexia Michelle. Software libre bajo la [GNU AGPL v3.0 o posterior](LICENSE): podés usarlo, estudiarlo, modificarlo y compartirlo; si distribuís una versión modificada (o la ofrecés como servicio), tiene que ser con la misma licencia y con su código fuente.

Las ISOs que genera llevan software de Debian con sus propias licencias (GPL y otras): si las distribuís, tenés que poder ofrecer el código fuente de esos paquetes.
