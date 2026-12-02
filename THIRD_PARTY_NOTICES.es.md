# Avisos de terceros

> [English](THIRD_PARTY_NOTICES.md)

Kindyr Launcher es software libre bajo **GPL-3.0-or-later** (ver [LICENSE](./LICENSE)). Puedes usarlo, modificarlo y compartirlo, siempre que mantengas la misma licencia y facilites el código fuente.

Kindyr incluye software de terceros y se conecta a servicios de terceros. Para esos componentes prevalecen sus propias licencias y condiciones.

## 1. Servicios externos a los que se conecta Kindyr

Según la función que se use, la aplicación se comunica directamente con estos servicios. Kindyr no envía telemetría propia: solo el tráfico necesario para la función pedida. Cada servicio aplica su propia política de privacidad y sus condiciones.

| Servicio | Uso en Kindyr | Hosts principales |
|---|---|---|
| **Microsoft / Xbox / Minecraft Services** | Inicio de sesión, perfil, comprobación de licencia y skins | `login.microsoftonline.com`, `user.auth.xboxlive.com`, `xsts.auth.xboxlive.com`, `api.minecraftservices.com`, `api.mojang.com` |
| **Mojang** | Manifiesto de versiones, librerías y recursos del juego | `piston-meta.mojang.com`, `piston-data.mojang.com`, `launcher.mojang.com`, `libraries.minecraft.net`, `resources.download.minecraft.net` |
| **Modrinth** | Búsqueda, versiones y descargas de mods y modpacks | `api.modrinth.com`, `cdn.modrinth.com` |
| **CurseForge** | Búsqueda e instalación de mods y modpacks | `api.curseforge.com`, `edge.forgecdn.net` |
| **Adoptium (Eclipse Temurin)** | Descargas de Java | `api.adoptium.net` |
| **Fabric / Quilt** | Metadatos y librerías de los loaders | `meta.fabricmc.net`, `maven.fabricmc.net`, `meta.quiltmc.org`, `maven.quiltmc.org` |
| **Forge / NeoForge** | Instaladores y librerías | `maven.minecraftforge.net`, `files.minecraftforge.net`, `maven.neoforged.net` |
| **Maven Central** | Librerías que piden algunos loaders | `repo1.maven.org`, `repo.maven.apache.org` |
| **GitHub** | Búsqueda y descarga de actualizaciones | `github.com/iDontrixss/KindyrLauncher`, `api.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com` |
| **mc-heads.net** | Avatares y vistas previas de skins | `mc-heads.net` |
| **Discord** (opcional) | Rich Presence, a través del cliente local de Discord | solo IPC local |

Estos servicios reciben la información técnica normal de una conexión (dirección IP y el User-Agent `KindyrLauncher/<versión> (github.com/iDontrixss/KindyrLauncher)`), sin identificadores propios de Kindyr.

## 2. Entorno de ejecución y librerías

- **Tauri 2** y sus plugins oficiales (dialog, single-instance, updater): MIT o Apache-2.0. Entorno de ejecución de la aplicación.
- **WebView del sistema**: Microsoft Edge WebView2 en Windows y WebKitGTK en Linux. No van incluidos: forman parte del sistema operativo (el instalador de Windows puede descargar el instalador de WebView2 si falta).
- **Crates de Rust**: la lista completa, con versiones exactas, está en `Cargo.lock` y `app/src-tauri/Cargo.lock`. Las principales: `tokio`, `reqwest`, `serde`, `serde_json`, `aes-gcm`, `sha1`, `sha2`, `flate2`, `tar`, `zip`, con licencia MIT y/o Apache-2.0. `rusqlite` (MIT) incluye **SQLite** (dominio público), que solo se usa para leer en modo de solo lectura las instancias de Modrinth App.

## 3. Recursos de la interfaz (incluidos en `app/ui-kindyr/assets`)

- **Font Awesome Free 6.7.2**: iconos CC BY 4.0, fuentes SIL OFL 1.1, código MIT. Aviso en `assets/vendor/fontawesome/LICENSE-NOTICE.txt`.
- **skinview3d** (incluye three.js): MIT. Render 3D de skins, incluido en local en `assets/skinview3d.bundle.js`.
- **Space Grotesk / JetBrains Mono**: SIL Open Font License 1.1, con sus textos de licencia en `assets/fonts/`.
- Iconos y logos de la aplicación: propios de Kindyr, bajo GPL-3.0-or-later.

## 4. Herramientas de compilación (no se distribuyen)

`@tauri-apps/cli` (MIT o Apache-2.0), la toolchain de Rust y las herramientas del sitio web (`website/`, Astro) solo se usan para compilar y no forman parte de la aplicación instalada.

Referencias:

- https://tauri.app/
- https://developer.microsoft.com/microsoft-edge/webview2/ y https://webkitgtk.org/
- https://fontawesome.com/license/free
- https://github.com/bs-community/skinview3d
- https://www.sqlite.org/copyright.html
