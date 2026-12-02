// Trinquete de sinks de HTML (K-37). Cuenta por archivo las asignaciones innerHTML/outerHTML y las llamadas
// a insertAdjacentHTML en app/ui-kindyr, y falla si algún archivo tiene MÁS que en la línea base.
// Es un conteo textual (también cuenta menciones en comentarios): sirve para que la deuda no crezca, no para
// demostrar que no haya XSS. Excluye assets/vendor y assets/skinview3d.bundle.js.
// Uso: node scripts/check-innerhtml.mjs             (comprueba contra scripts/innerhtml-baseline.json)
//      node scripts/check-innerhtml.mjs --update    (regenera la línea base con el estado actual)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const UI = path.join(ROOT, 'app', 'ui-kindyr');
const BASELINE = path.join(ROOT, 'scripts', 'innerhtml-baseline.json');
const UPDATE = process.argv.includes('--update');
const SINKS = [/\b(?:innerHTML|outerHTML)\s*\+?=(?!=)/g, /\binsertAdjacentHTML\s*\(/g];

const rel = (p) => path.relative(UI, p).split(path.sep).join('/');
const excluido = (r) => r.startsWith('assets/vendor/') || r === 'assets/skinview3d.bundle.js';

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else if (/\.(js|html)$/.test(e.name)) out.push(p);
  }
  return out;
}

const actual = {};
let total = 0;
for (const f of walk(UI)) {
  const r = rel(f);
  if (excluido(r)) continue;
  const text = fs.readFileSync(f, 'utf8');
  const n = SINKS.reduce((acc, re) => acc + (text.match(re) || []).length, 0);
  if (n > 0) { actual[r] = n; total += n; }
}

if (UPDATE) {
  const ordenado = Object.fromEntries(Object.keys(actual).sort().map((k) => [k, actual[k]]));
  fs.writeFileSync(BASELINE, JSON.stringify(ordenado, null, 2) + '\n');
  console.log(`Línea base escrita en ${path.relative(ROOT, BASELINE)}: ${Object.keys(ordenado).length} archivos, ${total} sinks.`);
  process.exit(0);
}

if (!fs.existsSync(BASELINE)) {
  console.error(`FALLO innerHTML: no existe ${path.relative(ROOT, BASELINE)}. Genérala con: node scripts/check-innerhtml.mjs --update`);
  process.exit(1);
}
const base = JSON.parse(fs.readFileSync(BASELINE, 'utf8'));

const suben = [];
const bajan = [];
for (const [r, n] of Object.entries(actual)) {
  const b = base[r] || 0;
  if (n > b) suben.push(`  ${r}: ${b} -> ${n}`);
}
for (const [r, b] of Object.entries(base)) {
  const n = actual[r] || 0;
  if (n < b) bajan.push(`  ${r}: ${b} -> ${n}`);
}

console.log(`innerHTML/outerHTML/insertAdjacentHTML: ${total} sinks en ${Object.keys(actual).length} archivos (línea base: ${Object.values(base).reduce((a, b) => a + b, 0)}).`);
if (bajan.length) console.log(`Han bajado (puedes regenerar la línea base con --update):\n${bajan.join('\n')}`);
if (suben.length) {
  console.error(`FALLO innerHTML: estos archivos tienen más sinks que la línea base (usa textContent, createElement o el sanitizador de html-sanitizer.js):\n${suben.join('\n')}`);
  process.exit(1);
}
console.log('OK innerHTML: ningún archivo supera la línea base.');
