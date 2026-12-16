import { LATEST_RELEASE_API } from '../data/downloads.ts';
import { parseRelease, type Latest } from './release-parse.ts';

// Reemplaza los enlaces de descarga del HTML (que son el respaldo de la release conocida al
// compilar) por los de la última release de GitHub. Si algo falla, quedan los de respaldo.
//
//   <a data-release-asset="windows|linux|deb">   → href del instalador
//   <… data-release-file="windows|linux|deb">    → nombre del archivo
//   <… data-release-version>                     → número de versión, sin "v"
//   evento "kindyr:release" en window            → para páginas con lógica propia (inicio);
//                                                  también queda en window.__kindyrRelease
const CACHE_KEY = 'kindyr:latest-release:v1';
const CACHE_TTL_MS = 30 * 60 * 1000; // la API sin token permite 60 consultas/hora por IP
const TIMEOUT_MS = 6000;

type Cached = { t: number; data: Latest };

function readCache(): Cached | null {
  try {
    const raw = JSON.parse(localStorage.getItem(CACHE_KEY) || 'null');
    if (!raw || typeof raw.t !== 'number' || !raw.data) return null;
    // Se vuelve a validar: lo guardado en localStorage no es de fiar.
    const data = parseRelease({
      tag_name: `v${raw.data.version}`,
      assets: Object.values(raw.data.files ?? {}).map((f: any) => ({ name: f?.name, browser_download_url: f?.url })),
    });
    return data ? { t: raw.t, data } : null;
  } catch {
    return null;
  }
}

function writeCache(data: Latest) {
  try { localStorage.setItem(CACHE_KEY, JSON.stringify({ t: Date.now(), data })); } catch { /* sin almacenamiento */ }
}

async function getLatest(): Promise<Latest | null> {
  const cached = readCache();
  if (cached && Date.now() - cached.t < CACHE_TTL_MS) return cached.data;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    const res = await fetch(LATEST_RELEASE_API, { headers: { Accept: 'application/vnd.github+json' }, signal: controller.signal });
    if (!res.ok) throw new Error(`GitHub respondió ${res.status}`);
    const data = parseRelease(await res.json());
    if (data) { writeCache(data); return data; }
  } catch {
    /* sin red, límite de la API o respuesta rara: se usa lo último que se supo, o el respaldo */
  } finally {
    clearTimeout(timer);
  }
  return cached?.data ?? null;
}

function apply(latest: Latest) {
  document.querySelectorAll<HTMLAnchorElement>('[data-release-asset]').forEach((el) => {
    const file = latest.files[el.dataset.releaseAsset as keyof Latest['files']];
    if (file) el.href = file.url;
  });
  document.querySelectorAll<HTMLElement>('[data-release-file]').forEach((el) => {
    const file = latest.files[el.dataset.releaseFile as keyof Latest['files']];
    if (file) el.textContent = file.name;
  });
  document.querySelectorAll<HTMLElement>('[data-release-version]').forEach((el) => { el.textContent = latest.version; });
  (window as any).__kindyrRelease = latest; // por si la página aún no registró su listener
  window.dispatchEvent(new CustomEvent('kindyr:release', { detail: latest }));
}

getLatest().then((latest) => { if (latest) apply(latest); });
