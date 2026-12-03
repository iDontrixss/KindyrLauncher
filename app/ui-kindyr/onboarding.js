// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

// Onboarding de primera vez: pantalla completa dentro de index.html que tapa el launcher.
// common.js la abre (startOnboarding) cuando termsAcceptedVersion está vacío. Pasos: cuenta, tema, idioma y
// términos. Al aceptar se guarda lo mismo que el modal #terms-modal (saveTermsAcceptance, en common.js).
// Todo el marcado de la pantalla está en index.html; aquí solo se muestra, valida y reacciona.
// Sin HTML en bruto: el DOM se construye con createElement y textContent (ver scripts/check-innerhtml.mjs).

const ONBOARDING_STEP_COUNT = 4

const onboarding = {
  started: false,
  step: 1,
  busy: false,      // login de Microsoft en curso
  mode: '',         // paso 1: 'microsoft' | 'offline' | ''
  msDone: false,    // cuenta de Microsoft conectada durante el onboarding
  doc: 'terms',     // documento visible en el paso 4: 'terms' | 'privacy'
  docKey: '',       // idioma:documento ya pintado en el panel
  docRequest: 0,    // descarta las cargas de texto que llegan tarde
  docCache: new Map(),
  docPending: new Map(), // cargas de texto en curso (idioma:documento -> promesa), para no pedir dos veces
  accepting: false,      // guardando la aceptación
  createdName: ''        // cuenta offline creada por este onboarding (se reemplaza si el nombre cambia al volver atrás)
}

function onboardingEl(id) {
  return document.getElementById(id)
}

// Capas que bloquean el launcher: la de ajustes ilegibles, el onboarding y el modal de términos. Mientras alguna
// está visible, todo lo demás queda inert (sin foco con Tab, sin clics ni atajos) para que no se llegue a "Jugar"
// sin una decisión sobre los términos. Se salvan las propias capas y los controles de ventana.
const LOCK_LAYER_SELECTOR = '#onboarding, #settings-gate, #terms-modal'

function lockLayerVisible() {
  const onboardingLayer = document.getElementById('onboarding')
  const gate = document.getElementById('settings-gate')
  const terms = document.getElementById('terms-modal')
  return Boolean((onboardingLayer && !onboardingLayer.hidden) || (gate && !gate.hidden) || (terms && terms.classList.contains('active')))
}

// Marca inert a los hijos de `container`. Si un hijo contiene los controles de ventana (la barra superior y su
// bloque derecho) o una capa de bloqueo, se desciende a sus hijos en vez de inutilizarlo entero.
function applyLauncherInert(container, on) {
  for (const el of container.children) {
    if (el.tagName === 'SCRIPT' || el.matches(LOCK_LAYER_SELECTOR) || el.classList.contains('window-controls')) continue
    if (el.querySelector('.window-controls, ' + LOCK_LAYER_SELECTOR)) {
      el.inert = false
      applyLauncherInert(el, on)
      continue
    }
    el.inert = on
  }
}

// Recalcula el bloqueo según las capas visibles. Se llama al mostrar u ocultar cualquiera de ellas.
function refreshLauncherLock() {
  const on = lockLayerVisible()
  document.body.classList.toggle('onboarding-open', on)
  applyLauncherInert(document.body, on)
}

// Devuelve true si el onboarding está visible; false si no hay marcado y common.js debe usar el modal de términos.
function startOnboarding() {
  const screen = onboardingEl('onboarding')
  if (!screen) return false
  if (onboarding.started) return true
  onboarding.started = true
  onboarding.createdName = ''
  // Si ya hay una cuenta guardada, el paso la refleja en vez de pedir otra.
  if (settings.accountType === 'microsoft' && isValidUsername(settings.username)) {
    onboarding.mode = 'microsoft'
    onboarding.msDone = true
  } else if (isValidUsername(settings.username)) {
    onboarding.mode = 'offline'
    onboardingEl('onboarding-name').value = settings.username
  }
  onboarding.step = 1
  screen.hidden = false
  refreshLauncherLock()
  renderOnboarding()
  return true
}

function finishOnboarding() {
  const screen = onboardingEl('onboarding')
  if (screen) screen.hidden = true
  // Se puede volver a abrir (p. ej. si el núcleo rechaza jugar por unos términos que no constan aceptados).
  onboarding.started = false
  refreshLauncherLock()
}

// Puerta de ajustes ilegibles (#settings-gate): si settings.json no se puede leer no se sabe si los términos
// están aceptados, así que el launcher no se usa hasta leerlo. El reintento automático (cada 3 s) lo lleva
// loadSettings en common.js; esta capa solo informa y ofrece "Reintentar ahora".
function showSettingsGate() {
  const gate = onboardingEl('settings-gate')
  if (!gate) return false
  const wasHidden = gate.hidden
  gate.hidden = false
  refreshLauncherLock()
  if (wasHidden) onboardingEl('settings-gate-retry')?.focus()
  return true
}

function hideSettingsGate() {
  const gate = onboardingEl('settings-gate')
  if (!gate || gate.hidden) return
  gate.hidden = true
  refreshLauncherLock()
}

function renderOnboarding() {
  const screen = onboardingEl('onboarding')
  if (!screen || screen.hidden) return
  const step = onboarding.step
  screen.querySelectorAll('.onboarding-step').forEach(section => {
    section.hidden = Number(section.dataset.step) !== step
  })
  onboardingEl('onboarding-counter').textContent = t('onboarding.step', { current: step, total: ONBOARDING_STEP_COUNT })
  screen.querySelectorAll('.onboarding-dot').forEach(dot => {
    dot.classList.toggle('active', Number(dot.dataset.dot) === step)
  })
  // El CSS usa data-step para quitar el logo en el paso de términos (sitio para el texto legal).
  screen.dataset.step = String(step)
  // Atrás se oculta con visibility (no con hidden): conserva su hueco y las barritas quedan centradas.
  onboardingEl('onboarding-back').style.visibility = step === 1 ? 'hidden' : ''
  onboardingEl('onboarding-next').hidden = step === ONBOARDING_STEP_COUNT
  // Aceptar sustituye a Siguiente en el último paso (ambos están en el pie, a la derecha).
  onboardingEl('onboarding-accept').hidden = step !== ONBOARDING_STEP_COUNT
  updateOnboardingNext()
  syncOnboardingChoices()
  if (step === ONBOARDING_STEP_COUNT) showOnboardingDoc()
}

// Paso 1: hace falta login correcto (Microsoft) o un nombre offline válido. Pasos 2 y 3 tienen valor por defecto.
function canContinueOnboarding() {
  if (onboarding.busy) return false
  if (onboarding.step !== 1) return true
  if (onboarding.mode === 'microsoft') return onboarding.msDone
  if (onboarding.mode === 'offline') return isValidUsername(onboardingNameValue())
  return false
}

function updateOnboardingNext() {
  const next = onboardingEl('onboarding-next')
  if (next) next.disabled = !canContinueOnboarding()
  const back = onboardingEl('onboarding-back')
  if (back) back.disabled = onboarding.busy
}

// Refleja en el marcado el estado de las elecciones (modo de cuenta, tema, idioma y logo).
function syncOnboardingChoices() {
  const screen = onboardingEl('onboarding')
  screen.querySelectorAll('[data-onb-mode]').forEach(btn => {
    const on = btn.dataset.onbMode === onboarding.mode
    btn.classList.toggle('active', on)
    btn.setAttribute('aria-pressed', String(on))
  })
  onboardingEl('onboarding-ms-panel').hidden = onboarding.mode !== 'microsoft'
  onboardingEl('onboarding-offline-panel').hidden = onboarding.mode !== 'offline'
  if (onboarding.msDone) {
    onboardingEl('onboarding-ms-status').textContent = t('account.added.microsoft', { name: settings.username })
  }
  screen.querySelectorAll('.onboarding-choice[data-theme]').forEach(btn => {
    const on = btn.dataset.theme === settings.theme
    btn.classList.toggle('active', on)
    btn.setAttribute('aria-pressed', String(on))
  })
  screen.querySelectorAll('.onboarding-choice[data-lang]').forEach(btn => {
    const on = btn.dataset.lang === settings.language
    btn.classList.toggle('active', on)
    btn.setAttribute('aria-pressed', String(on))
  })
  const logo = onboardingEl('onboarding-logo')
  const logoSrc = settings.theme === 'steel' ? 'assets/logo-light.png' : 'assets/logo-dark.png'
  if (logo && !logo.getAttribute('src').endsWith(logoSrc)) logo.src = logoSrc
}

function goToOnboardingStep(step) {
  onboarding.step = Math.min(ONBOARDING_STEP_COUNT, Math.max(1, step))
  renderOnboarding()
  // Cada paso empieza arriba: solo hace scroll la zona central (.onboarding-body).
  const scroller = document.querySelector('#onboarding .onboarding-body')
  if (scroller) scroller.scrollTop = 0
  document.querySelector('#onboarding .onboarding-step:not([hidden]) .onboarding-step-title')?.focus()
}

function goNextOnboarding() {
  if (onboarding.busy || !canContinueOnboarding()) return
  if (onboarding.step === 1 && onboarding.mode === 'offline') {
    createOnboardingOfflineAccount(onboardingNameValue())
  }
  goToOnboardingStep(onboarding.step + 1)
}

function onboardingNameValue() {
  return (onboardingEl('onboarding-name')?.value || '').trim()
}

function onOnboardingNameInput() {
  const value = onboardingNameValue()
  onboardingEl('onboarding-name-error').textContent = value && !isValidUsername(value) ? t('account.name.invalid') : ''
  updateOnboardingNext()
}

function selectOnboardingMode(mode) {
  if (onboarding.busy) return
  onboarding.mode = mode
  renderOnboarding()
  if (mode === 'offline') onboardingEl('onboarding-name').focus()
}

// Cuenta offline igual que el gestor de cuentas (accounts.push, saveAccounts, applyActiveAccount). No llama a
// addOfflineAccount, así que el aviso de primera cuenta offline no vuelve a salir.
function createOnboardingOfflineAccount(name) {
  const lower = name.toLowerCase()
  const existing = accounts.find(a => a.type === 'offline' && a.name.toLowerCase() === lower)
  // Si se volvió atrás y se cambió el nombre, la cuenta que creó este onboarding antes no se queda de sobra.
  if (onboarding.createdName && onboarding.createdName.toLowerCase() !== lower) {
    const previous = accounts.findIndex(a => a.type === 'offline' && a.name.toLowerCase() === onboarding.createdName.toLowerCase())
    if (previous >= 0) accounts.splice(previous, 1)
    onboarding.createdName = ''
  }
  if (!existing) {
    accounts.push({ name, type: 'offline' })
    onboarding.createdName = name
  }
  saveAccounts()
  applyActiveAccount(existing ? existing.name : name, 'offline')
  renderAccounts()
}

// Login de Microsoft con el mismo flujo del gestor de cuentas (runMicrosoftLogin, en accounts.js).
async function onboardingLoginMicrosoft() {
  if (onboarding.busy) return
  const btn = onboardingEl('onboarding-ms-login')
  const icon = btn.querySelector('i')
  const label = btn.querySelector('span')
  const status = onboardingEl('onboarding-ms-status')
  onboarding.busy = true
  btn.disabled = true
  icon.className = 'fa-solid fa-spinner fa-spin'
  label.removeAttribute('data-i18n')
  label.textContent = t('account.ms.opening')
  status.textContent = t('account.ms.waiting')
  updateOnboardingNext()

  let result
  try {
    result = await runMicrosoftLogin()
  } catch (error) {
    result = { ok: false, error: (error && error.message) || String(error) }
  }

  onboarding.busy = false
  btn.disabled = false
  icon.className = 'fa-brands fa-microsoft'
  label.setAttribute('data-i18n', 'account.ms.login')
  label.textContent = t('account.ms.login')

  if (!result.ok) {
    status.textContent = t('msg.errorPrefix', { error: result.error })
    updateOnboardingNext()
    return
  }
  onboarding.msDone = settings.accountType === 'microsoft' && isValidUsername(settings.username)
  renderOnboarding()
}

// Paso 4: texto completo de los Términos o de la Privacidad. Español para es; inglés para en, pt y ru.
function onboardingDocUrl(kind) {
  const files = settings.language === 'es'
    ? { terms: 'legal/TERMINOS_DE_USO.md', privacy: 'legal/PRIVACY.md' }
    : { terms: 'legal/TERMS_OF_USE.md', privacy: 'legal/PRIVACY.en.md' }
  return files[kind]
}

function onboardingStatusNode(text) {
  const p = document.createElement('p')
  p.className = 'onboarding-doc-status'
  p.textContent = text
  return p
}

const ONBOARDING_DOC_KINDS = ['terms', 'privacy']

function onboardingLang() {
  return settings.language === 'es' ? 'es' : 'en'
}

// Aceptar solo se activa con los dos textos legales cargados y leíbles para el idioma actual.
function onboardingDocsReady() {
  const lang = onboardingLang()
  return ONBOARDING_DOC_KINDS.every(kind => {
    const text = onboarding.docCache.get(lang + ':' + kind)
    return typeof text === 'string' && text.trim() !== ''
  })
}

function updateOnboardingAccept() {
  const accept = onboardingEl('onboarding-accept')
  if (accept) accept.disabled = onboarding.accepting || !onboardingDocsReady()
}

// Descarga un texto legal (una sola petición a la vez por documento) y lo guarda en la caché. Rechaza si falla
// la red o el texto llega vacío.
function fetchOnboardingDoc(kind) {
  const key = onboardingLang() + ':' + kind
  const cached = onboarding.docCache.get(key)
  if (cached !== undefined) return Promise.resolve(cached)
  if (!onboarding.docPending.has(key)) {
    const request = fetch(onboardingDocUrl(kind))
      .then(response => {
        if (!response.ok) throw new Error('HTTP ' + response.status)
        return response.text()
      })
      .then(text => {
        if (!text.trim()) throw new Error('texto vacío')
        onboarding.docCache.set(key, text)
        return text
      })
      .finally(() => {
        onboarding.docPending.delete(key)
        updateOnboardingAccept()
      })
    onboarding.docPending.set(key, request)
  }
  return onboarding.docPending.get(key)
}

// Error de carga: mensaje, "Reintentar" y los enlaces externos de respaldo (los mismos del modal de términos).
function onboardingDocErrorNode() {
  const box = document.createElement('div')
  box.className = 'onboarding-doc-status'
  const message = document.createElement('p')
  message.textContent = t('onboarding.terms.loadError')
  const retry = document.createElement('button')
  retry.type = 'button'
  retry.className = 'onboarding-btn onboarding-btn-back'
  retry.textContent = t('onboarding.terms.retry')
  retry.addEventListener('click', () => {
    onboarding.docKey = ''
    showOnboardingDoc()
  })
  const fallback = document.createElement('p')
  fallback.textContent = t('onboarding.terms.fallback') + ' '
  const urls = termsLinkUrls()
  ONBOARDING_DOC_KINDS.forEach((kind, index) => {
    if (index > 0) fallback.appendChild(document.createTextNode(' · '))
    const link = document.createElement('button')
    link.type = 'button'
    link.className = 'terms-link'
    link.textContent = t(kind === 'terms' ? 'terms.linkTerms' : 'terms.linkPrivacy')
    link.addEventListener('click', () => openExternalUrl(urls[kind]))
    fallback.appendChild(link)
  })
  box.append(message, retry, fallback)
  return box
}

async function showOnboardingDoc() {
  const panel = onboardingEl('onboarding-doc')
  if (!panel) return
  document.querySelectorAll('.onboarding-doc-tab').forEach(tab => {
    const on = tab.dataset.doc === onboarding.doc
    tab.classList.toggle('active', on)
    tab.setAttribute('aria-selected', String(on))
  })
  updateOnboardingAccept()
  const kind = onboarding.doc
  const key = onboardingLang() + ':' + kind
  if (onboarding.docKey === key && onboardingDocsReady()) return
  onboarding.docKey = ''
  const request = ++onboarding.docRequest
  if (!onboarding.docCache.has(key)) panel.replaceChildren(onboardingStatusNode(t('onboarding.terms.loading')))
  // Se piden los dos textos: Aceptar exige poder leer ambos, aunque solo se vea uno.
  const results = await Promise.all(ONBOARDING_DOC_KINDS.map(k => fetchOnboardingDoc(k).then(
    text => ({ ok: true, text }),
    error => {
      console.error('[onboarding] texto legal no cargado:', k, error)
      return { ok: false }
    }
  )))
  updateOnboardingAccept()
  if (request !== onboarding.docRequest) return
  const errorEl = onboardingEl('onboarding-terms-error')
  const current = results[ONBOARDING_DOC_KINDS.indexOf(kind)]
  if (!current.ok) {
    panel.replaceChildren(onboardingDocErrorNode())
    if (errorEl) errorEl.textContent = ''
    return
  }
  renderLegalMarkdown(panel, current.text, openExternalUrl)
  panel.scrollTop = 0
  // Si falla el otro documento, el motivo de que Aceptar siga desactivado queda visible (cambiar de pestaña reintenta).
  if (errorEl) errorEl.textContent = results.every(r => r.ok) ? '' : t('onboarding.terms.loadError')
  if (results.every(r => r.ok)) onboarding.docKey = key
}

// Markdown mínimo para los textos legales: títulos, párrafos, listas, tablas, citas, negrita, `código`,
// enlaces y URLs sueltas. Construye el DOM con createElement y textContent (nunca HTML en bruto).
function renderLegalMarkdown(container, source, openLink) {
  container.replaceChildren()
  const lines = String(source || '').replace(/\r\n?/g, '\n').split('\n')
  let paragraph = []
  const flush = () => {
    if (paragraph.length === 0) return
    const p = document.createElement('p')
    appendLegalInline(p, paragraph.join(' '), openLink)
    container.appendChild(p)
    paragraph = []
  }
  let i = 0
  while (i < lines.length) {
    const line = lines[i].trim()
    if (line === '') {
      flush()
      i++
      continue
    }
    const heading = /^(#{1,6})\s+(.*)$/.exec(line)
    if (heading) {
      flush()
      const node = document.createElement('h' + Math.min(heading[1].length, 3))
      appendLegalInline(node, heading[2], openLink)
      container.appendChild(node)
      i++
      continue
    }
    if (/^(-{3,}|\*{3,})$/.test(line)) {
      flush()
      container.appendChild(document.createElement('hr'))
      i++
      continue
    }
    if (line.startsWith('>')) {
      flush()
      const quoted = []
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        quoted.push(lines[i].trim().replace(/^>\s?/, ''))
        i++
      }
      const quote = document.createElement('blockquote')
      const p = document.createElement('p')
      appendLegalInline(p, quoted.join(' '), openLink)
      quote.appendChild(p)
      container.appendChild(quote)
      continue
    }
    if (/^[-*]\s+/.test(line)) {
      flush()
      const list = document.createElement('ul')
      while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
        const item = document.createElement('li')
        appendLegalInline(item, lines[i].trim().replace(/^[-*]\s+/, ''), openLink)
        list.appendChild(item)
        i++
      }
      container.appendChild(list)
      continue
    }
    if (line.startsWith('|')) {
      flush()
      const rows = []
      while (i < lines.length && lines[i].trim().startsWith('|')) {
        rows.push(splitLegalRow(lines[i]))
        i++
      }
      container.appendChild(buildLegalTable(rows, openLink))
      continue
    }
    paragraph.push(line)
    i++
  }
  flush()
}

const LEGAL_INLINE_RE = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)|(https?:\/\/[^\s<>()]*[^\s<>().,;:!?])/g

function appendLegalInline(parent, text, openLink) {
  let last = 0
  for (const match of text.matchAll(LEGAL_INLINE_RE)) {
    if (match.index > last) parent.appendChild(document.createTextNode(text.slice(last, match.index)))
    if (match[1] !== undefined) {
      const code = document.createElement('code')
      code.textContent = match[1]
      parent.appendChild(code)
    } else if (match[2] !== undefined) {
      const strong = document.createElement('strong')
      strong.textContent = match[2]
      parent.appendChild(strong)
    } else if (match[3] !== undefined) {
      parent.appendChild(legalLinkNode(match[3], match[4], openLink))
    } else {
      parent.appendChild(legalLinkNode(match[5], match[5], openLink))
    }
    last = match.index + match[0].length
  }
  if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)))
}

// Los enlaces no navegan dentro de la ventana: se abren con el canal de enlaces externos.
function legalLinkNode(label, url, openLink) {
  const a = document.createElement('a')
  a.textContent = label
  a.href = url
  a.rel = 'noopener noreferrer'
  a.addEventListener('click', event => {
    event.preventDefault()
    openLink(url)
  })
  return a
}

function splitLegalRow(line) {
  let text = line.trim()
  if (text.startsWith('|')) text = text.slice(1)
  if (text.endsWith('|')) text = text.slice(0, -1)
  return text.split('|').map(cell => cell.trim())
}

function buildLegalTable(rows, openLink) {
  const wrap = document.createElement('div')
  wrap.className = 'onboarding-table-wrap'
  const table = document.createElement('table')
  const isSeparator = cells => cells.length > 0 && cells.every(cell => /^:?-{3,}:?$/.test(cell))
  const addRow = (parent, cells, tag) => {
    const tr = document.createElement('tr')
    for (const text of cells) {
      const cell = document.createElement(tag)
      appendLegalInline(cell, text, openLink)
      tr.appendChild(cell)
    }
    parent.appendChild(tr)
  }
  if (rows.length > 1 && isSeparator(rows[1])) {
    const thead = document.createElement('thead')
    addRow(thead, rows[0], 'th')
    table.appendChild(thead)
    const tbody = document.createElement('tbody')
    for (const cells of rows.slice(2)) addRow(tbody, cells, 'td')
    table.appendChild(tbody)
  } else {
    const tbody = document.createElement('tbody')
    for (const cells of rows) addRow(tbody, cells, 'td')
    table.appendChild(tbody)
  }
  wrap.appendChild(table)
  return wrap
}

// Aceptación: la misma que el modal #terms-modal. Si no se confirma, el error queda visible y se puede reintentar.
// Sin los dos textos legales cargados no se acepta (el botón también está desactivado).
async function acceptOnboardingTerms() {
  const errorEl = onboardingEl('onboarding-terms-error')
  if (onboarding.accepting || !onboardingDocsReady()) return
  onboarding.accepting = true
  updateOnboardingAccept()
  errorEl.textContent = ''
  try {
    await saveTermsAcceptance()
    finishOnboarding()
    showRecoveryNotices()
    notifyTermsAccepted()
  } catch (error) {
    console.error('[onboarding] terminos no guardados:', error)
    errorEl.textContent = t('terms.saveError')
  } finally {
    onboarding.accepting = false
    updateOnboardingAccept()
  }
}

function bindOnboarding() {
  const screen = onboardingEl('onboarding')
  if (!screen) return
  onboardingEl('onboarding-back').addEventListener('click', () => {
    if (!onboarding.busy) goToOnboardingStep(onboarding.step - 1)
  })
  onboardingEl('onboarding-next').addEventListener('click', goNextOnboarding)
  onboardingEl('onboarding-ms-login').addEventListener('click', onboardingLoginMicrosoft)
  const name = onboardingEl('onboarding-name')
  name.addEventListener('input', onOnboardingNameInput)
  name.addEventListener('keydown', event => {
    if (event.key === 'Enter') {
      event.preventDefault()
      goNextOnboarding()
    }
  })
  onboardingEl('onboarding-accept').addEventListener('click', acceptOnboardingTerms)
  onboardingEl('settings-gate-retry')?.addEventListener('click', retrySettingsNow)
  screen.querySelectorAll('[data-onb-mode]').forEach(btn => {
    btn.addEventListener('click', () => selectOnboardingMode(btn.dataset.onbMode))
  })
  // selectTheme y selectLanguage son las de Ajustes (common.js): se aplican en vivo.
  screen.querySelectorAll('.onboarding-choice[data-theme]').forEach(btn => {
    btn.addEventListener('click', () => {
      selectTheme(btn.dataset.theme, btn)
      renderOnboarding()
    })
  })
  screen.querySelectorAll('.onboarding-choice[data-lang]').forEach(btn => {
    btn.addEventListener('click', () => {
      selectLanguage(btn.dataset.lang, btn)
      renderOnboarding()
    })
  })
  screen.querySelectorAll('.onboarding-doc-tab').forEach(tab => {
    tab.addEventListener('click', () => {
      onboarding.doc = tab.dataset.doc
      showOnboardingDoc()
    })
  })
}
