import { ASSET_PATTERNS, DOWNLOAD_BASE, type OS } from '../data/downloads.ts';

export type LatestFile = { name: string; url: string };
export type Latest = { version: string; files: Partial<Record<OS, LatestFile>> };

// Convierte la respuesta de `GET /repos/{repo}/releases/latest` en lo que necesita la web.
// Devuelve null si no parece una release de versión normal o no trae ningún instalador.
export function parseRelease(json: unknown): Latest | null {
  const r = json as { tag_name?: unknown; draft?: unknown; prerelease?: unknown; assets?: unknown } | null;
  if (!r || typeof r !== 'object') return null;
  if (r.draft === true || r.prerelease === true) return null;
  // Solo tags de versión (v0.3.0, 1.0.0…): descarta "updater" y cualquier otro tag fijo.
  const match = typeof r.tag_name === 'string' ? /^v?(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)$/.exec(r.tag_name) : null;
  if (!match || !Array.isArray(r.assets)) return null;

  const files: Latest['files'] = {};
  for (const key of Object.keys(ASSET_PATTERNS) as OS[]) {
    const asset = (r.assets as Array<{ name?: unknown; browser_download_url?: unknown }>).find(
      (a) => typeof a?.name === 'string' && typeof a.browser_download_url === 'string'
        && ASSET_PATTERNS[key].test(a.name) && a.browser_download_url.startsWith(DOWNLOAD_BASE),
    );
    if (asset) files[key] = { name: asset.name as string, url: asset.browser_download_url as string };
  }
  return Object.keys(files).length ? { version: match[1], files } : null;
}
