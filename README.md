# Kindyr Launcher

> **[Español](README.es.md)** · Independent project. Not affiliated with Mojang Studios or Microsoft.

Kindyr is a desktop launcher for Minecraft: Java Edition. Manage Microsoft accounts, instances, loaders, mods and modpacks from Modrinth and CurseForge, plus Java, memory and skins — all in one place, with no ads.

Since **0.3.0-beta.1** Kindyr runs on **Tauri 2** with a core written in **Rust** (it was Electron up to 0.2.x).

## Status

- **Version:** `0.3.1-beta.1` (beta).
- **Windows:** supported (NSIS installer, not code-signed yet).
- **Linux:** AppImage and `.deb` are built, but **not tested on a real machine yet**. The `.rpm` is not published yet, because RPM does not accept the hyphen in the beta version. Treat them as experimental (see [Linux](#linux)).

## What it does

- Microsoft sign-in (Microsoft → Xbox → Minecraft) and offline accounts.
- Instances with vanilla, Fabric, Quilt, Forge and NeoForge.
- Java detection, selection and automatic download (Adoptium Temurin).
- Mods, resource packs, shaders and data packs from Modrinth and CurseForge, with dependencies and updates.
- Modpacks (`.mrpack` and CurseForge), and import from Prism Launcher, CurseForge, Modrinth App, SKLauncher and the official launcher.
- Skins with 3D preview.
- Signed updates.
- Spanish, English, Portuguese and Russian.

## Project structure

| Folder | Contents |
| --- | --- |
| `crates/kp-types` | Errors, events and cancellation |
| `crates/kp-download` | Downloads with verification, retries, resume and cache |
| `crates/kp-java` | Java detection, selection and download |
| `crates/kp-minecraft` | Version install, inheritance, arguments and launch |
| `crates/kp-instance` | Instances and Fabric profile |
| `crates/kp-forge` | Forge and NeoForge through their official installer |
| `crates/kp-modrinth` | Modrinth API client |
| `crates/kp-curseforge` | CurseForge API client |
| `crates/kp-content` | Mods and modpacks: install, dependencies, updates and `.mrpack` |
| `crates/kp-skins` | Skins: upload and local library |
| `crates/kp-auth` | Microsoft → Xbox → Minecraft sign-in |
| `crates/kp-secrets` | Encrypted account storage (DPAPI on Windows, AES-256-GCM + keyring on Linux) |
| `crates/kp-core` | Orchestration and account manager, UI-independent |
| `crates/kp-cli` | `kindyr-proto` command-line tool |
| `app/src-tauri` | Tauri 2 application on top of `kp-core` (separate Cargo project) |
| `app/ui-kindyr` | Interface (plain JavaScript, no bundler). `app/ui-kindyr/adapter` exposes `window.kindyrAPI` over the Tauri commands |
| `docs/legal` | Terms of Use and Privacy Policy (Spanish and English, Markdown and PDF). The app links here: do not move this folder |
| `scripts` | CI checks: translations, `innerHTML` ratchet and IPC coverage |
| `website` | Project website (Astro), deployed separately |

## Build and test

Requirements: Rust stable, Node 24 and pnpm 12 (same versions as CI). On Windows, WebView2 (included in Windows 10/11). On Linux, WebKitGTK 4.1 and GTK 3 development packages.

Core and CLI, from the repository root:

```bash
cargo test --workspace
cargo build --release -p kp-cli
```

Application:

```bash
cd app
pnpm install --frozen-lockfile
cd src-tauri
cargo test
cd ..
pnpm exec tauri build
```

`tauri.conf.json` enables `createUpdaterArtifacts`, so a full build needs the private signing key in `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if it has one). For a local build without installer use `pnpm exec tauri build --no-bundle`.

`PROTO_ROOT` sets the data folder of the app; without it, the app uses its normal application data folder.

CurseForge needs an API key: the one embedded at build time (`app/src-tauri/curseforge-embedded.json`, never committed; CI writes it from the `CURSEFORGE_EMBEDDED_JSON` secret), or the `KINDYR_CURSEFORGE_KEY` environment variable.

## CI and releases

- `.github/workflows/ci.yml` runs on every push and pull request: clippy and tests of the workspace and the app, `pnpm audit`, `cargo audit` of both `Cargo.lock` files, IPC coverage, translations and the `innerHTML` ratchet. A Linux job (Ubuntu 22.04) compiles and tests the Linux code paths. `scripts/ci-local.ps1` runs the same steps locally.
- `.github/workflows/release.yml` is manual and only runs from `main`, in the `release` environment (manual approval). It runs tests and `cargo audit`, builds with `--locked`, signs the packages and creates a **draft** GitHub Release with the Windows installer, the Linux packages and `latest.json`. It never publishes on its own.
- When the draft is published (pre-release included), `.github/workflows/publish-update.yml` copies its `latest.json` to the fixed `updater` release, which is the first place the launcher checks for updates. GitHub's "latest release" never points to a pre-release, so this channel is what lets betas update. It checks that `latest.json` matches the tag and never moves the channel backwards unless run manually with `force`.
- Updates are verified with the minisign signature of each package; the public key is in `app/src-tauri/tauri.conf.json`.

Secrets for `release.yml`: `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (if the key has a password) and, optionally, `CURSEFORGE_EMBEDDED_JSON`.

## Linux

**Not tested on a real Linux machine yet.**

| Distribution | Format | Notes |
| --- | --- | --- |
| Ubuntu 22.04 / 24.04, Debian 12, Linux Mint, Pop!_OS | `.deb` | Requires WebKitGTK 4.1 and GTK 3. Debian 11 is not supported (only WebKitGTK 4.0). |
| Fedora | AppImage | The `.rpm` is not published yet. |
| Arch, Manjaro, EndeavourOS | AppImage | |

- **AppImage** needs FUSE 2 (`libfuse2`, `libfuse2t64` on Ubuntu 24.04, `fuse-libs` on Fedora, `fuse2` on Arch), or run it with `--appimage-extract-and-run`.
- **Blank window on start:** on NVIDIA proprietary drivers the launcher sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` itself (`KINDYR_NO_WEBKIT_WORKAROUND=1` disables it). With other GPUs, start it with that variable.
- **Accounts** are encrypted with AES-256-GCM; the key is stored in the system keyring through `secret-tool` (`libsecret-tools` on Debian/Ubuntu, `libsecret` on Fedora/Arch). Without a keyring, or with `KINDYR_NO_KEYRING=1`, the key is kept in a `0600` file in the data folder.
- **Video background** needs GStreamer codecs (`gstreamer1.0-plugins-good` for WebM, `gstreamer1.0-libav` for MP4).

## Reporting issues

- Bugs and ideas: [open an issue](https://github.com/iDontrixss/KindyrLauncher/issues).
- **Vulnerabilities: never in a public issue.** See [SECURITY.md](docs/SECURITY.md) for private reporting channels.

## Legal

- Español: [Términos de Uso](docs/legal/TERMINOS_DE_USO.md) · [Política de Privacidad](docs/legal/PRIVACY.md)
- English: [Terms of Use](docs/legal/TERMS_OF_USE.md) · [Privacy Policy](docs/legal/PRIVACY.en.md) (informative translations; the Spanish version is the legally binding one)
- PDF versions in [docs/legal/pdf](docs/legal/pdf)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

## License

Kindyr's own code is distributed under **GPL-3.0-or-later** — see [LICENSE](LICENSE). You may use, modify and share the program as long as you keep the same license and provide the source code.
