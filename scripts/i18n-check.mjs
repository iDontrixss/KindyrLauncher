// Comprueba (solo lectura) que I18N tenga es/en/ru/pt con el mismo conjunto de claves,
// y que las claves usadas en HTML/JS existan. Uso: node scripts/i18n-check.mjs [common.js]
import fs from 'fs'
import path from 'path'
import vm from 'vm'
import { fileURLToPath } from 'url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'app', 'ui-kindyr')
const file = process.argv[2] || path.join(root, 'common.js')
const src = fs.readFileSync(file, 'utf8')
const fail = msg => { console.error('FALLO i18n:', msg); process.exit(1) }
const start = src.indexOf('const I18N = {')
if (start === -1) fail('no se encuentra "const I18N = {" en ' + file)
const i = src.indexOf('{', start)
let depth = 0
let j = i
for (; j < src.length; j++) {
  const c = src[j]
  if (c === '"' || c === "'" || c === '`') {
    const q = c
    j++
    while (j < src.length && src[j] !== q) {
      if (src[j] === String.fromCharCode(92)) j++
      j++
    }
    if (j >= src.length) fail('cadena sin cerrar dentro de I18N (' + q + ')')
  } else if (c === '/' && src[j + 1] === '/') {
    while (j < src.length && src[j] !== '\n') j++
  } else if (c === '/' && src[j + 1] === '*') {
    const e = src.indexOf('*/', j + 2)
    if (e === -1) fail('comentario /* sin cerrar dentro de I18N')
    j = e + 1
  } else if (c === '{') depth++
  else if (c === '}') {
    depth--
    if (!depth) break
  }
}
if (j >= src.length) fail('no se encuentra el cierre del objeto I18N')
const I18N = vm.runInNewContext('(' + src.slice(i, j + 1) + ')')
const langs = Object.keys(I18N)
console.log('idiomas', langs.join(','), langs.map(l => Object.keys(I18N[l]).length).join('/'))
let bad = 0
for (const need of ['es', 'en', 'ru', 'pt']) if (!I18N[need]) { console.log('FALTA idioma', need); bad++ }
const all = new Set(langs.flatMap(l => Object.keys(I18N[l])))
for (const l of langs) {
  const m = [...all].filter(k => !(k in I18N[l]))
  if (m.length) { bad++; console.log(l, 'sin clave:', m.length, m.slice(0, 20).join(' ')) }
}
for (const l of ['en', 'ru', 'pt']) {
  const same = Object.keys(I18N[l]).filter(k => I18N.es[k] && I18N[l][k] === I18N.es[k] && /[a-záéíóúñ]{5,}/i.test(I18N.es[k]))
  console.log(l, 'valores identicos al espanol:', same.length, same.slice(0, 30).join(' '))
}
for (const l of ['en', 'ru']) {
  const esl = Object.entries(I18N[l]).filter(([, v]) => /[¿¡ñ]|ción\b|\b(Crear|Cerrar|Ajustes|instancia|Cuenta)\b/.test(v))
  console.log(l, 'parece espanol:', esl.length, esl.slice(0, 15).map(e => e[0]).join(' '))
}
const files = []
const walk = d => {
  for (const f of fs.readdirSync(d, { withFileTypes: true })) {
    const p = path.join(d, f.name)
    if (f.isDirectory()) { if (f.name !== 'node_modules' && f.name !== 'assets') walk(p) }
    else if (/\.(js|html)$/.test(f.name)) files.push(p)
  }
}
walk(root)
const used = new Set()
for (const f of files) {
  const s = fs.readFileSync(f, 'utf8')
  for (const m of s.matchAll(/data-i18n(?:-[a-z]+)*="([^"]+)"/g)) used.add(m[1])
  for (const m of s.matchAll(/\bt\(\s*'([\w.\-]+)'/g)) used.add(m[1])
}
const miss = [...used].filter(k => !(k in (I18N.es || {})))
console.log('claves usadas y no definidas (es):', miss.length, miss.slice(0, 40).join(' '))
process.exitCode = bad ? 1 : 0
