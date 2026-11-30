// Genera public/og/<idioma>.png: la imagen de vista previa al compartir la web
// (og:image / twitter:image), una por idioma, a 1200x630.
//
// Uso (desde la carpeta website/):
//   npx playwright install chromium   (solo la primera vez)
//   node scripts/og-cards.mjs
//
// La captura del launcher sale de scripts/og/inicio.webp.

import { mkdir, readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const OUT = new URL('../public/og/', import.meta.url);
const FONTS = new URL('../public/fonts/', import.meta.url);

const TEXTS = {
  es: { eyebrow: 'LAUNCHER DE MINECRAFT', tagline: 'LISTO PARA JUGAR.', features: 'Instancias · Modrinth · Modpacks · Open source' },
  en: { eyebrow: 'MINECRAFT LAUNCHER', tagline: 'READY TO PLAY.', features: 'Instances · Modrinth · Modpacks · Open source' },
  pt: { eyebrow: 'LAUNCHER DE MINECRAFT', tagline: 'PRONTO PARA JOGAR.', features: 'Instâncias · Modrinth · Modpacks · Código aberto' },
  ru: { eyebrow: 'ЛАУНЧЕР MINECRAFT', tagline: 'ГОТОВ К ИГРЕ.', features: 'Экземпляры · Modrinth · Модпаки · Открытый код' },
};

const dataUri = async (url, type) => `data:${type};base64,${(await readFile(url)).toString('base64')}`;

const screenshot = await dataUri(new URL('./og/inicio.webp', import.meta.url), 'image/webp');
const fontFaces = (
  await Promise.all(
    [
      ['Space Grotesk', 'space-grotesk/space-grotesk-latin-ext-wght-normal.woff2', '300 700'],
      ['Space Grotesk', 'space-grotesk/space-grotesk-latin-wght-normal.woff2', '300 700'],
      ['JetBrains Mono', 'jetbrains-mono/jetbrains-mono-latin-ext-wght-normal.woff2', '100 800'],
      ['JetBrains Mono', 'jetbrains-mono/jetbrains-mono-latin-wght-normal.woff2', '100 800'],
    ].map(
      async ([family, file, weight]) =>
        `@font-face{font-family:'${family}';src:url(${await dataUri(new URL(file, FONTS), 'font/woff2')}) format('woff2');font-weight:${weight};}`,
    ),
  )
).join('\n');

const html = ({ eyebrow, tagline, features }) => `<!doctype html>
<html><head><meta charset="utf-8"><style>
${fontFaces}
* { margin: 0; box-sizing: border-box; }
body { width: 1200px; height: 630px; overflow: hidden; position: relative; background: #030f2b; font-family: 'Space Grotesk', Arial, sans-serif; }
.grid { position: absolute; inset: 0; background-image: linear-gradient(rgba(76,141,255,.14) 1px, transparent 1px), linear-gradient(90deg, rgba(76,141,255,.14) 1px, transparent 1px); background-size: 36px 36px; }
.shape { position: absolute; border: 8px solid #010712; }
.shape--orange { background: #ff5a3c; width: 340px; height: 340px; right: -170px; top: -200px; transform: rotate(35deg); }
.shape--blue { background: #4c8dff; width: 290px; height: 290px; left: -190px; bottom: -170px; transform: rotate(-18deg); }
.head { position: absolute; left: 90px; right: 90px; top: 52px; display: flex; align-items: flex-end; gap: 40px; }
.eyebrow { font-family: 'JetBrains Mono', monospace; font-size: 17px; font-weight: 800; letter-spacing: 3px; color: #a9cdff; margin-bottom: 4px; }
.logo { font-size: 104px; font-weight: 700; line-height: .86; letter-spacing: -4px; color: #f4f8ff; }
.side { padding-bottom: 6px; }
.tagline { font-size: 44px; font-weight: 700; line-height: 1; color: #4c8dff; white-space: nowrap; }
.features { margin-top: 12px; font-size: 21px; color: #aacdff; white-space: nowrap; }
.shot { position: absolute; left: 90px; top: 222px; width: 1020px; border: 8px solid #010712; box-shadow: 14px 14px 0 #010712; background: #010712; }
.shot img { display: block; width: 100%; }
</style></head><body>
<div class="grid"></div>
<div class="shape shape--orange"></div>
<div class="shape shape--blue"></div>
<div class="head">
  <div><div class="eyebrow">${eyebrow}</div><div class="logo">KINDYR</div></div>
  <div class="side"><div class="tagline">${tagline}</div><div class="features">${features}</div></div>
</div>
<div class="shot"><img src="${screenshot}" alt=""></div>
</body></html>`;

await mkdir(OUT, { recursive: true });
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
  for (const [lang, texts] of Object.entries(TEXTS)) {
    await page.setContent(html(texts), { waitUntil: 'load' });
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: new URL(`${lang}.png`, OUT).pathname.replace(/^\/([A-Za-z]:)/, '$1') });
    console.log(`✓ og/${lang}.png`);
  }
} finally {
  await browser.close();
}
