# Kindyr Launcher

> **[English](README.md)** · Proyecto independiente. Sin relación con Mojang Studios ni Microsoft.

Kindyr es un launcher de escritorio para Minecraft: Java Edition. Gestiona cuentas de Microsoft, instancias, loaders, mods y modpacks de Modrinth y CurseForge, además de Java, memoria y skins, todo en un solo lugar y sin anuncios.

Desde la **0.3.0-beta.1**, Kindyr funciona con **Tauri 2** y un núcleo escrito en **Rust** (hasta la 0.2.x era Electron).

## Estado

- **Versión:** `0.3.0-beta.1` (beta).
- **Windows:** soportado (instalador NSIS, todavía sin firma de código).
- **Linux:** se generan AppImage y `.deb`, pero **todavía no se probaron en una máquina real**. El `.rpm` todavía no se publica, porque RPM no acepta el guion de la versión beta. Tratarlos como experimentales (ver [Linux](#linux)).

## Qué hace

- Inicio de sesión con Microsoft (Microsoft → Xbox → Minecraft) y cuentas offline.
- Instancias con vanilla, Fabric, Quilt, Forge y NeoForge.
- Detección, selección y descarga automática de Java (Adoptium Temurin).
- Mods, resource packs, shaders y data packs de Modrinth y CurseForge, con dependencias y actualizaciones.
- Modpacks (`.mrpack` y CurseForge) e importación desde Prism Launcher, CurseForge, Modrinth App, SKLauncher y el launcher oficial.
- Skins con vista previa 3D.
- Actualizaciones firmadas.
- Español, inglés, portugués y ruso.

## Estructura

| Carpeta | Contenido |
| --- | --- |
| `crates/kp-types` | Errores, eventos y cancelación |
| `crates/kp-download` | Descargas con verificación, reintentos, reanudación y caché |
| `crates/kp-java` | Detección, selección y descarga de Java |
| `crates/kp-minecraft` | Instalación de versiones, herencia, argumentos y lanzamiento |
| `crates/kp-instance` | Instancias y perfil de Fabric |
| `crates/kp-forge` | Forge y NeoForge mediante su instalador oficial |
| `crates/kp-modrinth` | Cliente de la API de Modrinth |
| `crates/kp-curseforge` | Cliente de la API de CurseForge |
| `crates/kp-content` | Mods y modpacks: instalación, dependencias, actualizaciones y `.mrpack` |
| `crates/kp-skins` | Skins: subida y biblioteca local |
| `crates/kp-auth` | Login de Microsoft → Xbox → Minecraft |
| `crates/kp-secrets` | Almacén de cuentas cifrado (DPAPI en Windows; AES-256-GCM y llavero en Linux) |
| `crates/kp-core` | Orquestación y gestor de cuentas, sin dependencia de la interfaz |
| `crates/kp-cli` | Herramienta de línea de comandos `kindyr-proto` |
| `app/src-tauri` | Aplicación Tauri 2 sobre `kp-core` (proyecto Cargo aparte) |
| `app/ui-kindyr` | Interfaz (JavaScript sin bundler). `app/ui-kindyr/adapter` expone `window.kindyrAPI` sobre los comandos de Tauri |
| `docs/legal` | Términos de Uso y Política de Privacidad (español e inglés, Markdown y PDF). La app enlaza aquí: no mover esta carpeta |
| `scripts` | Comprobaciones de la CI: traducciones, trinquete de `innerHTML` y cobertura IPC |
| `website` | Sitio web del proyecto (Astro), con despliegue propio |

## Compilar y probar

Requisitos: Rust estable, Node 24 y pnpm 12 (las mismas versiones que la CI). En Windows, WebView2 (incluido en Windows 10 y 11). En Linux, los paquetes de desarrollo de WebKitGTK 4.1 y GTK 3.

Núcleo y CLI, desde la raíz del repositorio:

```bash
cargo test --workspace
cargo build --release -p kp-cli
```

Aplicación:

```bash
cd app
pnpm install --frozen-lockfile
cd src-tauri
cargo test
cd ..
pnpm exec tauri build
```

`tauri.conf.json` activa `createUpdaterArtifacts`, así que el build completo necesita la clave privada de firma en `TAURI_SIGNING_PRIVATE_KEY` (y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` si la tiene). Para compilar en local sin instalador: `pnpm exec tauri build --no-bundle`.

`PROTO_ROOT` fija la carpeta de datos de la aplicación; sin ella usa la carpeta de datos normal.

CurseForge necesita una clave de API: la embebida al compilar (`app/src-tauri/curseforge-embedded.json`, que nunca se sube; la CI la escribe desde el secreto `CURSEFORGE_EMBEDDED_JSON`) o la variable de entorno `KINDYR_CURSEFORGE_KEY`.

## CI y releases

- `.github/workflows/ci.yml` corre en cada push y pull request: clippy y tests del workspace y de la app, `pnpm audit`, `cargo audit` de los dos `Cargo.lock`, cobertura IPC, traducciones y trinquete de `innerHTML`. Un job de Linux (Ubuntu 22.04) compila y prueba las ramas de Linux. `scripts/ci-local.ps1` ejecuta los mismos pasos en local.
- `.github/workflows/release.yml` es manual y solo corre desde `main`, en el entorno `release` (con aprobación manual). Pasa tests y `cargo audit`, compila con `--locked`, firma los paquetes y crea un **borrador** de GitHub Release con el instalador de Windows, los paquetes de Linux y `latest.json`. Nunca publica nada por sí solo.
- Al publicar el borrador (también como pre-release), `.github/workflows/publish-update.yml` copia su `latest.json` a la release fija `updater`, que es lo primero que consulta el launcher para buscar actualizaciones. El enlace "latest release" de GitHub nunca apunta a una pre-release, así que este canal es lo que permite actualizar entre betas. Comprueba que `latest.json` corresponda al tag y no deja que el canal baje de versión, salvo que se lance a mano con `force`.
- Las actualizaciones se verifican con la firma minisign de cada paquete; la clave pública está en `app/src-tauri/tauri.conf.json`.

Secretos de `release.yml`: `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (si la clave tiene contraseña) y, opcionalmente, `CURSEFORGE_EMBEDDED_JSON`.

## Linux

**Todavía no se probó en una máquina Linux real.**

| Distribución | Formato | Notas |
| --- | --- | --- |
| Ubuntu 22.04 y 24.04, Debian 12, Linux Mint, Pop!_OS | `.deb` | Necesita WebKitGTK 4.1 y GTK 3. Debian 11 no sirve (solo tiene WebKitGTK 4.0). |
| Fedora | AppImage | El `.rpm` todavía no se publica. |
| Arch, Manjaro, EndeavourOS | AppImage | |

- **AppImage** necesita FUSE 2 (`libfuse2`; `libfuse2t64` en Ubuntu 24.04; `fuse-libs` en Fedora; `fuse2` en Arch), o ejecutarlo con `--appimage-extract-and-run`.
- **Ventana en blanco al arrancar:** con drivers propietarios de NVIDIA el launcher ya pone `WEBKIT_DISABLE_DMABUF_RENDERER=1` (`KINDYR_NO_WEBKIT_WORKAROUND=1` lo desactiva). Con otras GPU, arrancarlo con esa variable.
- **Cuentas:** se cifran con AES-256-GCM y la clave se guarda en el llavero del sistema mediante `secret-tool` (`libsecret-tools` en Debian y Ubuntu, `libsecret` en Fedora y Arch). Sin llavero, o con `KINDYR_NO_KEYRING=1`, la clave queda en un archivo con permisos `0600` en la carpeta de datos.
- **Fondo de vídeo:** necesita los códecs de GStreamer (`gstreamer1.0-plugins-good` para WebM, `gstreamer1.0-libav` para MP4).

## Reportar problemas

- Errores e ideas: [abrir un issue](https://github.com/iDontrixss/KindyrLauncher/issues).
- **Vulnerabilidades: nunca en un issue público.** Ver [SECURITY.es.md](docs/SECURITY.es.md) para los canales privados.

## Legal

- Español: [Términos de Uso](docs/legal/TERMINOS_DE_USO.md) · [Política de Privacidad](docs/legal/PRIVACY.md) (versión oficial y vinculante)
- English: [Terms of Use](docs/legal/TERMS_OF_USE.md) · [Privacy Policy](docs/legal/PRIVACY.en.md)
- Versiones en PDF en [docs/legal/pdf](docs/legal/pdf)
- [Avisos de terceros](THIRD_PARTY_NOTICES.es.md)

## Licencia

El código propio de Kindyr se distribuye bajo **GPL-3.0-or-later**: ver [LICENSE](LICENSE). Puedes usar, modificar y compartir el programa siempre que mantengas la misma licencia y facilites el código fuente.
