// Descargas del instalador.
//
// Los enlaces de abajo son solo el RESPALDO estático (release v0.3.0): lo que se ve sin JavaScript
// o si la API de GitHub no responde. En el navegador, src/scripts/latest-release.ts consulta
// `releases/latest` y reemplaza los enlaces por los de la última release publicada, así que
// al sacar una versión nueva no hace falta tocar nada acá ni volver a desplegar la web.
// (`/releases/latest` ignora borradores y pre-releases; la release fija "updater", que solo
// guarda latest.json para el auto-actualizador, es pre-release y por eso nunca se toma.)
export const VERSION = '0.3.0';

const REPO = 'iDontrixss/KindyrLauncher';
const RELEASE_BASE = `https://github.com/${REPO}/releases/download/v${VERSION}`;

export const RELEASES_URL = `https://github.com/${REPO}/releases`;
export const LATEST_RELEASE_API = `https://api.github.com/repos/${REPO}/releases/latest`;
// Solo se aceptan enlaces de descarga que apunten a las releases de este repositorio.
export const DOWNLOAD_BASE = `https://github.com/${REPO}/releases/download/`;

export const downloads = {
  windows: {
    label: 'Windows',
    detail: 'Instalador NSIS x64',
    file: `KindyrLauncher_${VERSION}_x64-setup.exe`,
    url: `${RELEASE_BASE}/KindyrLauncher_${VERSION}_x64-setup.exe`,
  },
  linux: {
    label: 'Linux',
    detail: 'AppImage x64',
    file: `KindyrLauncher_${VERSION}_amd64.AppImage`,
    url: `${RELEASE_BASE}/KindyrLauncher_${VERSION}_amd64.AppImage`,
  },
  deb: {
    label: 'Linux (.deb)',
    detail: 'Debian / Ubuntu x64',
    file: `KindyrLauncher_${VERSION}_amd64.deb`,
    url: `${RELEASE_BASE}/KindyrLauncher_${VERSION}_amd64.deb`,
  },
} as const;

export type OS = keyof typeof downloads;

// Cómo reconocer cada instalador entre los assets de una release (el nombre lleva la versión,
// así que se busca por el final del nombre). Los .sig, latest.json y SHA256SUMS no coinciden.
export const ASSET_PATTERNS: Record<OS, RegExp> = {
  windows: /_x64-setup\.exe$/i,
  linux: /_(amd64|x86_64)\.AppImage$/i,
  deb: /_amd64\.deb$/i,
};
