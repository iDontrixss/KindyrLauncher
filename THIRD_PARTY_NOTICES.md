# Third-party notices

> [Español](THIRD_PARTY_NOTICES.es.md)

Kindyr Launcher is free software under **GPL-3.0-or-later** (see [LICENSE](./LICENSE)). You may use, modify and share it, as long as you keep the same license and provide the source code.

Kindyr bundles third-party software and contacts third-party services. Their licenses and terms prevail for those components.

## 1. External services contacted by Kindyr

Depending on the feature used, the application talks directly to the following services. Kindyr sends no telemetry of its own; only the traffic required for the requested feature. Each service applies its own privacy policy and terms.

| Service | Use in Kindyr | Main hosts |
|---|---|---|
| **Microsoft / Xbox / Minecraft Services** | Sign-in, profile, licence check and skins | `login.microsoftonline.com`, `user.auth.xboxlive.com`, `xsts.auth.xboxlive.com`, `api.minecraftservices.com`, `api.mojang.com` |
| **Mojang** | Version manifest, libraries and game resources | `piston-meta.mojang.com`, `piston-data.mojang.com`, `launcher.mojang.com`, `libraries.minecraft.net`, `resources.download.minecraft.net` |
| **Modrinth** | Search, versions and downloads of mods and modpacks | `api.modrinth.com`, `cdn.modrinth.com` |
| **CurseForge** | Search and install of mods and modpacks | `api.curseforge.com`, `edge.forgecdn.net` |
| **Adoptium (Eclipse Temurin)** | Java downloads | `api.adoptium.net` |
| **Fabric / Quilt** | Loader metadata and libraries | `meta.fabricmc.net`, `maven.fabricmc.net`, `meta.quiltmc.org`, `maven.quiltmc.org` |
| **Forge / NeoForge** | Installers and libraries | `maven.minecraftforge.net`, `files.minecraftforge.net`, `maven.neoforged.net` |
| **Maven Central** | Libraries required by some loaders | `repo1.maven.org`, `repo.maven.apache.org` |
| **GitHub** | Update checks and downloads | `github.com/iDontrixss/KindyrLauncher`, `api.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com` |
| **mc-heads.net** | Avatars and skin previews | `mc-heads.net` |
| **Discord** (optional) | Rich Presence, through the local Discord client | local IPC only |

These services receive the normal technical information of a connection (IP address and the User-Agent `KindyrLauncher/<version> (github.com/iDontrixss/KindyrLauncher)`), with no Kindyr-specific identifiers.

## 2. Runtime and libraries

- **Tauri 2** and its official plugins (dialog, single-instance, updater) — MIT or Apache-2.0. Application runtime.
- **System WebView** — Microsoft Edge WebView2 on Windows and WebKitGTK on Linux. Not bundled: they are part of the operating system (the Windows installer can download the WebView2 bootstrapper if it is missing).
- **Rust crates** — the full list, with exact versions, is in `Cargo.lock` and `app/src-tauri/Cargo.lock`. Main ones: `tokio`, `reqwest`, `serde`, `serde_json`, `aes-gcm`, `sha1`, `sha2`, `flate2`, `tar`, `zip` — MIT and/or Apache-2.0. `rusqlite` (MIT) bundles **SQLite** (public domain), used only to read Modrinth App instances in read-only mode.

## 3. Interface assets (bundled in `app/ui-kindyr/assets`)

- **Font Awesome Free 6.7.2** — icons CC BY 4.0, fonts SIL OFL 1.1, code MIT. Notice in `assets/vendor/fontawesome/LICENSE-NOTICE.txt`.
- **skinview3d** (includes three.js) — MIT. 3D skin rendering, bundled locally in `assets/skinview3d.bundle.js`.
- **Space Grotesk / JetBrains Mono** — SIL Open Font License 1.1, with their license texts in `assets/fonts/`.
- App icons and logos — Kindyr's own, under GPL-3.0-or-later.

## 4. Build tools (not shipped)

`@tauri-apps/cli` (MIT or Apache-2.0), Rust toolchain and the website tooling (`website/`, Astro) are only used to build and are not part of the installed application.

References:

- https://tauri.app/
- https://developer.microsoft.com/microsoft-edge/webview2/ and https://webkitgtk.org/
- https://fontawesome.com/license/free
- https://github.com/bs-community/skinview3d
- https://www.sqlite.org/copyright.html
