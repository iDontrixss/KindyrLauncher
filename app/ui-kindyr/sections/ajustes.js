// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

// Lógica de la sección ajustes (cargada por navigation.js tras inyectar
// sections/ajustes.html; la CSP ya no admite scripts inline).
let settingsInitialized = false
let javaInstallsRequest = null
let javaInstallsLoadedAt = 0
let storageInfoRequest = null
let storageInfoLoadedAt = 0

function showSettingsTab(tabName, button) {
  document.querySelectorAll('.settings-nav-btn').forEach(btn => btn.classList.remove('active'))
  document.querySelectorAll('.settings-section').forEach(section => section.classList.remove('active'))
  if (button) button.classList.add('active')
  document.getElementById('settings-' + tabName).classList.add('active')
  
  if (tabName === 'advanced') {
    refreshStorageInfo()
  }
  if (tabName === 'java') {
    renderJavaInstalls()
  }
}

// Ajustes de juego y launcher que common.js no guarda en su caché: se leen de settings.json y se
// escriben con un parche parcial (settings.save), así no pisan lo que guarda la interfaz general.
const ON_GAME_LAUNCH_MODES = ['keep', 'minimize', 'hide']
const GPU_MODES = ['auto', 'high', 'low']
let extraSettings = { gameWidth: 0, gameHeight: 0, gameFullscreen: false, onGameLaunch: 'keep', autoInstallBaseDeps: true, allowMultipleGames: true, gpuPreference: 'auto' }

// Si settings.json no se puede leer, no se guarda nada desde esta sección (saveExtraSettings) hasta leerlo.
let extraSettingsLoaded = false
let extraSettingsRetryTimer = 0

async function loadExtraSettings() {
  const read = await readSavedSettings()
  if (!read.ok) {
    extraSettingsLoaded = false
    setStatus(t('settings.readError'))
    if (!extraSettingsRetryTimer) {
      extraSettingsRetryTimer = setTimeout(() => {
        extraSettingsRetryTimer = 0
        loadExtraSettings()
      }, 3000)
    }
  } else {
    const saved = read.settings
    extraSettings = {
      gameWidth: Number(saved.gameWidth) || 0,
      gameHeight: Number(saved.gameHeight) || 0,
      gameFullscreen: saved.gameFullscreen === true,
      onGameLaunch: ON_GAME_LAUNCH_MODES.includes(saved.onGameLaunch) ? saved.onGameLaunch : 'keep',
      autoInstallBaseDeps: saved.autoInstallBaseDeps !== false,
      allowMultipleGames: saved.allowMultipleGames !== false,
      gpuPreference: GPU_MODES.includes(saved.gpuPreference) ? saved.gpuPreference : 'auto'
    }
    extraSettingsLoaded = true
  }
  applyExtraSettingsToForm()
  applyGameResolutionToForm()
}

function applyExtraSettingsToForm() {
  updateSwitchUI('game-fullscreen-switch', 'game-fullscreen-label', extraSettings.gameFullscreen)
  updateSwitchUI('base-deps-switch', 'base-deps-label', extraSettings.autoInstallBaseDeps)
  updateSwitchUI('multi-game-switch', 'multi-game-label', extraSettings.allowMultipleGames)
  document.querySelectorAll('.game-launch-chip').forEach(chip => {
    chip.classList.toggle('active', chip.dataset.mode === extraSettings.onGameLaunch)
  })
  document.querySelectorAll('.gpu-chip').forEach(chip => {
    chip.classList.toggle('active', chip.dataset.gpu === extraSettings.gpuPreference)
  })
}

// Nombres de las GPU del equipo bajo el ajuste (solo informativo; si no se pueden leer, no se muestra nada).
async function showDetectedGpus() {
  const names = await window.kindyrAPI?.settings?.listGpus?.().catch(() => [])
  const hint = document.getElementById('gpu-detected')
  if (!hint || !Array.isArray(names) || !names.length) return
  hint.textContent = t('settings.gpu.detected', { names: names.join(' · ') })
  hint.style.display = 'block'
}

async function setGpuPreference(mode) {
  if (!GPU_MODES.includes(mode)) return
  if (!(await saveExtraSettings({ gpuPreference: mode }))) return
  applyExtraSettingsToForm()
  setStatus(t('settings.gpu.title') + ' · ' + t('settings.gpu.' + mode))
}

function applyGameResolutionToForm() {
  const width = document.getElementById('setting-game-width')
  const height = document.getElementById('setting-game-height')
  if (width) width.value = extraSettings.gameWidth ? String(extraSettings.gameWidth) : ''
  if (height) height.value = extraSettings.gameHeight ? String(extraSettings.gameHeight) : ''
  captureFormBaseline(['game'])
  bindGameResolutionLiveValidation()
  refreshGameResolutionState()
}

// Valores de la pantalla tal como están guardados (H5-03: aviso de cambios sin guardar). Cada grupo se
// captura cuando su valor viene de settings.json: ram/args/descargas al cargar o guardar, game al aplicar
// la resolución y javaPaths al pintar las rutas de Java.
let formBaseline = null

function formValuesNow() {
  const val = id => document.getElementById(id)?.value ?? ''
  return {
    ram: [val('setting-min-ram-mb'), val('setting-max-ram-mb')].join('|'),
    javaArgs: val('setting-java-args'),
    downloads: val('setting-max-downloads'),
    game: [val('setting-game-width'), val('setting-game-height')].join('|'),
    javaPaths: JAVA_MAJORS_UI.map(major => val('java-path-' + major)).join('|')
  }
}

function captureFormBaseline(keys) {
  if (!formBaseline) formBaseline = {}
  const now = formValuesNow()
  keys.forEach(key => { formBaseline[key] = now[key] })
}

function settingsFormDirty() {
  if (!formBaseline) return false
  const now = formValuesNow()
  return Object.keys(formBaseline).some(key => formBaseline[key] !== now[key])
}

// Validación en vivo de la resolución y presets marcados según lo que hay escrito en los campos.
function bindGameResolutionLiveValidation() {
  for (const id of ['setting-game-width', 'setting-game-height']) {
    const el = document.getElementById(id)
    if (el && !el.dataset.liveBound) {
      el.dataset.liveBound = '1'
      el.addEventListener('input', refreshGameResolutionState)
    }
  }
}

function refreshGameResolutionState() {
  const widthEl = document.getElementById('setting-game-width')
  const heightEl = document.getElementById('setting-game-height')
  if (!widthEl || !heightEl) return
  const width = parseGameSize(widthEl.value, 320, 7680)
  const height = parseGameSize(heightEl.value, 240, 4320)
  const mismatch = width.ok && height.ok && (width.value === 0) !== (height.value === 0)
  const badWidth = !width.ok || mismatch
  const badHeight = !height.ok || mismatch
  widthEl.classList.toggle('invalid', badWidth)
  heightEl.classList.toggle('invalid', badHeight)
  widthEl.setAttribute('aria-invalid', badWidth ? 'true' : 'false')
  heightEl.setAttribute('aria-invalid', badHeight ? 'true' : 'false')
  const hint = document.getElementById('setting-game-resolution-hint')
  if (hint) {
    hint.textContent = badWidth || badHeight ? t('settings.game.resolution.error') : ''
    hint.style.display = badWidth || badHeight ? 'block' : 'none'
  }
  const w = width.ok ? width.value : -1
  const h = height.ok ? height.value : -1
  document.querySelectorAll('[data-click="setGameResolution"]').forEach(btn => {
    let args = []
    try { args = JSON.parse(btn.dataset.args || '[]') } catch {}
    btn.classList.toggle('active', Number(args[0]) === w && Number(args[1]) === h)
  })
}

function updateSwitchUI(switchId, labelId, enabled) {
  const switchEl = document.getElementById(switchId)
  const label = document.getElementById(labelId)
  if (switchEl) {
    switchEl.classList.toggle('is-on', enabled)
    switchEl.setAttribute('aria-checked', enabled ? 'true' : 'false')
  }
  if (label) label.textContent = enabled ? t('settings.prepare.on') : t('settings.prepare.off')
}

// Guarda un parche parcial de ajustes en settings.json. Devuelve true si el núcleo lo confirma.
async function saveExtraSettings(patch) {
  if (!extraSettingsLoaded || !settingsLoaded) {
    setStatus(t('settings.readError'))
    return false
  }
  try {
    const result = await window.kindyrAPI.settings.save(patch)
    if (!result || result.ok === false) {
      setStatus(result?.error || t('settings.saveError'))
      return false
    }
    Object.assign(extraSettings, patch)
    return true
  } catch (error) {
    console.error('Error saving settings:', error)
    setStatus(t('settings.saveError'))
    return false
  }
}

async function setOnGameLaunch(mode) {
  if (!ON_GAME_LAUNCH_MODES.includes(mode)) return
  if (!(await saveExtraSettings({ onGameLaunch: mode }))) return
  applyExtraSettingsToForm()
  setStatus(t('settings.onGameLaunch.title') + ' · ' + t('settings.onGameLaunch.' + mode))
}

async function setGameResolution(width, height) {
  if (!(await saveExtraSettings({ gameWidth: width, gameHeight: height }))) return
  applyGameResolutionToForm()
  setStatus(t('settings.game.resolution.title') + ' · ' + (width ? width + ' × ' + height : t('settings.game.resolution.auto')))
}

async function toggleGameFullscreen() {
  const next = !extraSettings.gameFullscreen
  if (!(await saveExtraSettings({ gameFullscreen: next }))) return
  applyExtraSettingsToForm()
  setStatus(t('settings.game.fullscreen.title') + ' · ' + (next ? t('settings.prepare.on') : t('settings.prepare.off')))
}

async function toggleBaseDeps() {
  const next = !extraSettings.autoInstallBaseDeps
  if (!(await saveExtraSettings({ autoInstallBaseDeps: next }))) return
  applyExtraSettingsToForm()
  setStatus(t('settings.baseDeps.title') + ' · ' + (next ? t('settings.prepare.on') : t('settings.prepare.off')))
}

async function toggleMultiGame() {
  const next = !extraSettings.allowMultipleGames
  if (!(await saveExtraSettings({ allowMultipleGames: next }))) return
  applyExtraSettingsToForm()
  if (typeof refreshLauncherSessions === 'function') refreshLauncherSessions()
  setStatus(t('settings.multiGame.title') + ' · ' + (next ? t('settings.prepare.on') : t('settings.prepare.off')))
}

// Resolución del formulario: vacío o 0 = automática. Ambas medidas van juntas (el núcleo lo vuelve a comprobar).
function parseGameSize(raw, min, max) {
  const text = String(raw ?? '').trim()
  if (!text || Number(text) === 0) return { ok: true, value: 0 }
  const n = Number(text)
  if (!Number.isInteger(n) || n < min || n > max) return { ok: false }
  return { ok: true, value: n }
}

function readGameResolutionFromForm() {
  const width = parseGameSize(document.getElementById('setting-game-width')?.value, 320, 7680)
  const height = parseGameSize(document.getElementById('setting-game-height')?.value, 240, 4320)
  if (!width.ok || !height.ok || (width.value === 0) !== (height.value === 0)) {
    return { ok: false, error: t('settings.game.resolution.error') }
  }
  return { ok: true, width: width.value, height: height.value }
}

function updateDownloadsLabel() {
  const slider = document.getElementById('setting-max-downloads')
  const value = document.getElementById('setting-max-downloads-value')
  if (!slider || !value) return
  value.value = slider.value
  settings.maxConcurrentDownloads = Number(slider.value)
}

function updateEagerToggleUI() {
  const on = document.getElementById('prepare-on')
  const off = document.getElementById('prepare-off')
  const status = document.getElementById('prepare-status')
  const enabled = Boolean(settings.eagerPrepareOnCreate)
  if (on) on.classList.toggle('active', enabled)
  if (off) off.classList.toggle('active', !enabled)
  if (status) {
    status.style.display = 'block'
    status.textContent = enabled ? '✓ ' + t('settings.prepare.on') + ' · ' + t('settings.prepare.desc') : '○ ' + t('settings.prepare.off')
    status.style.color = enabled ? '#1bd96a' : '#666'
  }
}

function setEagerPrepare(enabled) {
  settings.eagerPrepareOnCreate = Boolean(enabled)
  settings.settingsSavedAt = Date.now()
  commitSettings()
  updateEagerToggleUI()
  setStatus((enabled ? t('settings.prepare.on') : t('settings.prepare.off')) + ' · ' + t('settings.prepare.title'))
}

function updateDiscordToggleUI() {
  const switchEl = document.getElementById('discord-rpc-switch')
  const label = document.getElementById('discord-rpc-label')
  const status = document.getElementById('discord-rpc-status')
  const enabled = settings.discordRPC !== false
  if (switchEl) {
    switchEl.classList.toggle('is-on', enabled)
    switchEl.setAttribute('aria-checked', enabled ? 'true' : 'false')
  }
  if (label) {
    label.textContent = enabled ? t('settings.discord.enabled') : t('settings.discord.disabled')
  }
  if (status) {
    status.textContent = (enabled ? '● ' : '○ ') + (enabled ? t('settings.discord.on') : t('settings.discord.off'))
  }
  refreshDiscordConnectionStatus()
}

async function refreshDiscordConnectionStatus() {
  const status = document.getElementById('discord-rpc-status')
  if (!status || settings.discordRPC === false) return
  if (!window.kindyrAPI?.discord?.getState) return
  try {
    const state = await window.kindyrAPI.discord.getState()
    if (!document.getElementById('discord-rpc-status') || settings.discordRPC === false) return
    let detail = ''
    if (state && state.configured === false) detail = ' · ' + t('settings.discord.unconfigured')
    else if (state && state.connected) detail = ' · ' + t('settings.discord.connected')
    else detail = ' · ' + t('settings.discord.notConnected')
    status.textContent = '● ' + t('settings.discord.on') + detail
  } catch {
    // Sin diagnóstico disponible: se deja el texto base
  }
}

function toggleDiscordRPC() {
  return setDiscordRPC(!(settings.discordRPC !== false))
}

// H5-09: primero el backend confirma el cambio; solo entonces se actualiza la copia en memoria y la interfaz.
async function setDiscordRPC(enabled) {
  const next = Boolean(enabled)
  let result = null
  try {
    if (window.kindyrAPI?.discord?.setEnabled) result = await window.kindyrAPI.discord.setEnabled(next)
  } catch (error) {
    console.error('Error toggling Discord RPC:', error)
  }
  if (!result || result.ok === false) {
    updateDiscordToggleUI()
    setStatus(result?.error || t('settings.saveError'))
    return
  }
  settings.discordRPC = next
  settings.settingsSavedAt = Date.now()
  updateDiscordToggleUI()
  setStatus(t('settings.discord.title') + ' · ' + (next ? t('settings.discord.enabled') : t('settings.discord.disabled')))
}

async function renderJavaInstalls(force = false) {
  const list = document.getElementById('java-installs-list')
  if (!list || !window.kindyrAPI?.settings?.getJavaInstalls) return
  if (!force && list.childElementCount && Date.now() - javaInstallsLoadedAt < 30_000) return
  if (javaInstallsRequest) return javaInstallsRequest

  javaInstallsRequest = window.kindyrAPI.settings.getJavaInstalls()
  try {
    const result = await javaInstallsRequest
    if (!result.ok) {
      list.innerHTML = '<div class="install-note">Error al cargar instalaciones de Java: ' + escapeHtml(result.error || 'Desconocido') + '</div>'
      return
    }
    
    try {
      list.innerHTML = result.installs.map(item => (
        '<div class="java-block" data-java-major="' + item.major + '">' +
          '<div class="java-block-title">' + escapeHtml(t('java.location', { major: item.major })) + '</div>' +
          '<div class="java-path-row">' +
            '<input class="setting-input java-path-input" id="java-path-' + item.major + '" value="' + escapeHtml(item.path || '') + '" placeholder="Automático">' +
            '<span class="java-status ' + (item.valid ? 'ok' : 'bad') + '" title="' + (item.valid ? 'OK' : t('msg.javaNone')) + '">' +
              (item.valid ? '<i class="fa-solid fa-check"></i>' : '<i class="fa-solid fa-minus"></i>') +
            '</span>' +
          '</div>' +
          '<div class="java-actions">' +
            '<button type="button" class="secondary-btn" data-click="installRecommendedJava" data-args="' + uiArgs(item.major) + '"><i class="fa-solid fa-download"></i> ' + escapeHtml(t('java.installRecommended')) + '</button>' +
            '<button type="button" class="secondary-btn" data-click="detectJavaPath" data-args="' + uiArgs(item.major) + '"><i class="fa-solid fa-magnifying-glass"></i> ' + escapeHtml(t('java.detect')) + '</button>' +
            '<button type="button" class="secondary-btn" data-click="browseJavaPath" data-args="' + uiArgs(item.major) + '"><i class="fa-regular fa-folder-open"></i> ' + escapeHtml(t('java.browse')) + '</button>' +
          '</div>' +
        '</div>'
      )).join('')
      
      // No sobrescribir maxConcurrentDownloads si el usuario está editando o si ya hay valor local más reciente
      // El valor se gestiona via slider y saveSettings (un solo parche con todo lo de la pantalla)
      captureFormBaseline(['javaPaths'])
      javaInstallsLoadedAt = Date.now()
    } catch (error) {
      console.error('Error rendering Java installs:', error)
      list.innerHTML = '<div class="install-note">Error al renderizar instalaciones de Java</div>'
    }
  } catch (error) {
    console.error('Error getting Java installs:', error)
    list.innerHTML = '<div class="install-note">Error al cargar instalaciones de Java</div>'
  } finally {
    javaInstallsRequest = null
  }
}

async function saveJavaPath(major) {
  const input = document.getElementById('java-path-' + major)
  if (!input || !window.kindyrAPI?.settings?.setJavaPath) return
  try {
    const result = await window.kindyrAPI.settings.setJavaPath({ major, path: input.value.trim() })
    if (!result.ok) {
      setStatus(result.error)
      return
    }
    renderJavaInstalls(true)
  } catch (error) {
    console.error('Error saving Java path:', error)
    setStatus(t('msg.javaPathSaveError'))
  }
}

async function browseJavaPath(major) {
  try {
    const result = await window.kindyrAPI.settings.browseJava()
    if (result.cancelled) return
    if (!result.ok) {
      setStatus(result.error)
      return
    }
    document.getElementById('java-path-' + major).value = result.path
    await saveJavaPath(major)
  } catch (error) {
    console.error('Error browsing Java path:', error)
    setStatus(t('msg.javaPathBrowseError'))
  }
}

async function detectJavaPath(major) {
  try {
    const result = await window.kindyrAPI.settings.detectJava(major)
    if (!result.ok) {
      setStatus(result.error)
      return
    }
    document.getElementById('java-path-' + major).value = result.path
    await saveJavaPath(major)
    setStatus('Java ' + major + ' detectado')
  } catch (error) {
    console.error('Error detecting Java path:', error)
    setStatus(t('msg.javaDetectError'))
  }
}

async function installRecommendedJava(major) {
  setStatus(t('msg.javaDownloading', { major }))
  try {
    const result = await window.kindyrAPI.settings.installJava(major)
    if (!result.ok) {
      setStatus(result.error)
      return
    }
    document.getElementById('java-path-' + major).value = result.path
    renderJavaInstalls(true)
    refreshStorageInfo(true)
    setStatus('Java ' + major + ' instalado')
  } catch (error) {
    console.error('Error installing Java:', error)
    setStatus(t('msg.javaInstallError'))
  }
}

async function refreshStorageInfo(force = false) {
  if (!window.kindyrAPI?.settings?.getStorage) return
  if (!force && storageInfoLoadedAt && Date.now() - storageInfoLoadedAt < 10_000) return
  if (storageInfoRequest) return storageInfoRequest

  storageInfoRequest = window.kindyrAPI.settings.getStorage()
  try {
    const result = await storageInfoRequest
    if (!result.ok) return
    document.getElementById('settings-data-root').value = result.dataRoot
    document.getElementById('storage-total').textContent = result.formatted.total
    document.getElementById('storage-instances').textContent = result.formatted.instances
    document.getElementById('storage-runtime').textContent = result.formatted.runtime
    document.getElementById('storage-cache').textContent = result.formatted.cache
    storageInfoLoadedAt = Date.now()
  } catch (error) {
    console.error('Error refreshing storage info:', error)
  } finally {
    storageInfoRequest = null
  }
}

async function openDataRoot() {
  try {
    await window.kindyrAPI.settings.openDataRoot()
  } catch (error) {
    console.error('Error opening data root:', error)
    setStatus(t('msg.dataFolderError'))
  }
}

function purgeLauncherCache() {
  showConfirm(t('settings.cache.purgeConfirm'), purgeLauncherCacheNow, 'settings.cache.purgeConfirmOk')
}

async function purgeLauncherCacheNow() {
  try {
    const result = await window.kindyrAPI.settings.purgeCache()
    if (result && result.ok) {
      refreshStorageInfo(true)
      setStatus(t('settings.cache.purge') + ' ✓')
      return
    }

    setStatus(result?.error || t('msg.cachePurgeFailed'))
  } catch (error) {
    console.error('Error purging cache:', error)
    setStatus(t('msg.cachePurgeError'))
  }
}

async function pickBackgroundImage() {
  try {
    setStatus(t('settings.background.processing'))
    const result = await window.kindyrAPI.settings.pickBackground()
    if (result.cancelled) {
      setStatus(t('app.ready'))
      return
    }
    if (!result.ok) {
      setStatus(result.error || t('settings.background.error'))
      return
    }
    settings.backgroundImage = result.path
    applyBackground()
    setStatus(t('settings.background.applied'))
  } catch (error) {
    console.error('Error picking background:', error)
    setStatus(error?.message || String(error) || t('settings.background.error'))
  }
}

async function clearBackgroundImage() {
  try {
    await window.kindyrAPI.settings.clearBackground()
    settings.backgroundImage = ''
    applyBackground()
  } catch (error) {
    console.error('Error clearing background:', error)
    setStatus(t('msg.backgroundClearError'))
  }
}

function applySettingsToForm() {
  try {
    document.getElementById('setting-min-ram-slider').value = String(settings.minRamMb || 2048)
    document.getElementById('setting-max-ram-slider').value = String(settings.maxRamMb || 4096)
    document.getElementById('setting-min-ram-mb').value = String(settings.minRamMb || 2048)
    document.getElementById('setting-max-ram-mb').value = String(settings.maxRamMb || 4096)
    syncRamFromSlider('min')
    syncRamFromSlider('max')
    const javaArgsEl = document.getElementById('setting-java-args')
    if (javaArgsEl) javaArgsEl.value = settings.javaArgs || ''
    const downloads = document.getElementById('setting-max-downloads')
    const downloadsValue = document.getElementById('setting-max-downloads-value')
    if (downloads) downloads.value = String(settings.maxConcurrentDownloads || 6)
    if (downloadsValue) downloadsValue.value = String(settings.maxConcurrentDownloads || 6)
    document.querySelectorAll('.lang-chip').forEach(chip => {
      chip.classList.toggle('active', chip.dataset.lang === settings.language)
    })
    if (window.kindyrPaintRanges) window.kindyrPaintRanges()
    captureFormBaseline(['ram', 'javaArgs', 'downloads'])
    applyTheme()
    try { updateEagerToggleUI() } catch {}
    try { updateDiscordToggleUI() } catch {}
  } catch (error) {
    console.error('Error applying settings to form:', error)
  }
}

// H5-02: valida sin tocar `settings`. Solo devuelve los valores ya normalizados; quien guarda los aplica.
function getValidatedSettings() {
  try {
    const ramCheck = refreshRamValidation()
    if (!ramCheck.ok) return { ok: false, error: ramCheck.error }
    const minRam = parseRam(mbToRamString(ramCheck.minMb))
    const maxRam = parseRam(mbToRamString(ramCheck.maxMb))
    if (!minRam || !maxRam) return { ok: false, error: t('settings.ram.invalid') }
    if (minRam.mb > maxRam.mb) return { ok: false, error: t('settings.ram.minGtMax') }

    const game = readGameResolutionFromForm()
    if (!game.ok) return { ok: false, error: game.error }

    const downloads = Number(document.getElementById('setting-max-downloads')?.value || settings.maxConcurrentDownloads || 6)
    return {
      ok: true,
      settings: {
        minRam: minRam.value,
        maxRam: maxRam.value,
        minRamMb: minRam.mb,
        maxRamMb: maxRam.mb,
        javaArgs: document.getElementById('setting-java-args')?.value.trim() || settings.javaArgs || '',
        maxConcurrentDownloads: Math.max(1, Math.min(downloads || 6, 20)),
        gameWidth: game.width,
        gameHeight: game.height
      }
    }
  } catch (error) {
    console.error('Error validando ajustes:', error)
    return { ok: false, error: t('msg.settingsValidateError') }
  }
}

// H5-01: las rutas de Java van por su comando (el núcleo las valida) y el resto de la pantalla va en UN solo
// parche a settings.json. Si el parche falla, la copia en memoria vuelve a su valor anterior.
async function saveSettings() {
  if (!settingsLoaded || !extraSettingsLoaded) {
    setStatus(t('settings.readError'))
    return
  }
  try {
    const validated = getValidatedSettings()
    if (!validated.ok) {
      setStatus(validated.error)
      return
    }
    const next = validated.settings

    const javaResults = await Promise.allSettled(JAVA_MAJORS_UI.map(major => {
      const input = document.getElementById('java-path-' + major)
      if (!input) return Promise.resolve({ ok: true })
      return window.kindyrAPI.settings.setJavaPath({ major, path: input.value.trim() })
    }))
    const failedJava = javaResults.find(r => r.status === 'fulfilled' && r.value && r.value.ok === false)
    if (failedJava) {
      setStatus(failedJava.value.error || t('msg.javaPathNotSaved'))
      return
    }
    if (javaResults.some(r => r.status === 'rejected')) {
      setStatus(t('msg.javaPathNotSaved'))
      return
    }

    const previous = { ...settings }
    settings = { ...settings, ...next, settingsSavedAt: Date.now() }
    const patch = {
      ...uiSettingsSnapshot(),
      maxConcurrentDownloads: next.maxConcurrentDownloads,
      gameWidth: next.gameWidth,
      gameHeight: next.gameHeight
    }
    let res = null
    try {
      res = await window.kindyrAPI.settings.save(patch)
    } catch (error) {
      console.error('Error saving settings:', error)
    }
    if (!res || res.ok === false) {
      settings = previous
      if (res?.readOnly) setStatus(t('msg.settingsReadOnly'))
      else if (res?.corrupt) setStatus(t('msg.settingsCorrupt', { bak: res.bak || '' }))
      else setStatus(res?.error || t('msg.settingsNotSaved'))
      return
    }
    extraSettings.gameWidth = next.gameWidth
    extraSettings.gameHeight = next.gameHeight
    captureFormBaseline(['ram', 'javaArgs', 'downloads', 'game', 'javaPaths'])
    updateDiscordToggleUI()
    cacheSettings()
    // Nota: guardar ajustes no debe tocar la cuenta activa. Antes estas dos
    // líneas creaban una cuenta offline con el nombre actual y la activaban,
    // sacando al usuario de su sesión de Microsoft al guardar.
    setStatus(t('settings.save') + ' ✓')
  } catch (error) {
    console.error('Error saving settings:', error)
    setStatus(t('msg.settingsNotSaved'))
  }
}

function resetSettings() {
  showConfirm(t('settings.reset.confirm'), resetSettingsNow, 'settings.reset.confirmOk')
}

async function resetSettingsNow() {
  try {
    settings = {
      username: settings.username,
      accountType: settings.accountType,
      activeUuid: settings.activeUuid,
      minRam: '2G',
      maxRam: '4G',
      minRamMb: 2048,
      maxRamMb: 4096,
      language: 'es',
      theme: DEFAULT_THEME,
      backgroundImage: '',
      javaArgs: '',
      maxConcurrentDownloads: 6,
      eagerPrepareOnCreate: settings.eagerPrepareOnCreate,
      discordRPC: true,
      settingsSavedAt: Date.now()
    }
    // Limpiar activeUuid si no corresponde
    if (settings.accountType !== 'microsoft') delete settings.activeUuid
    await commitSettings()
    await window.kindyrAPI.settings.clearBackground()
    try {
      if (window.kindyrAPI?.discord?.setEnabled) {
        await window.kindyrAPI.discord.setEnabled(true)
      }
    } catch {}
    if (!(await saveExtraSettings({ gameWidth: 0, gameHeight: 0, gameFullscreen: false, onGameLaunch: 'keep', autoInstallBaseDeps: true, allowMultipleGames: true, gpuPreference: 'auto' }))) return
    applyExtraSettingsToForm()
    applyGameResolutionToForm()
    applySettingsToForm()
    applyBackground()
    setStatus(t('settings.reset') + ' ✓')
  } catch (error) {
    console.error('Error resetting settings:', error)
    setStatus(t('msg.settingsResetError'))
  }
}


// Comparación semver simple (MAJOR.MINOR.PATCH). Un sufijo de preversión (-beta.1) cuenta como anterior a la
// versión sin sufijo. Devuelve 1, 0 o -1; si alguna versión no se entiende, 0 (sin aviso).
function compareVersions(a, b) {
  const parse = value => {
    const m = String(value || '').trim().replace(/^v/i, '').match(/^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?/)
    return m ? { nums: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] || '' } : null
  }
  const x = parse(a)
  const y = parse(b)
  if (!x || !y) return 0
  for (let i = 0; i < 3; i++) {
    if (x.nums[i] !== y.nums[i]) return x.nums[i] > y.nums[i] ? 1 : -1
  }
  if (x.pre === y.pre) return 0
  if (!x.pre) return 1
  if (!y.pre) return -1
  return x.pre > y.pre ? 1 : -1
}

// Solo visible en el build de Microsoft Store (política de contenido de terceros).
function reportContent() {
  openExternalUrl('https://github.com/iDontrixss/KindyrLauncher/issues/new')
}

async function checkForUpdatesManual() {
  const status = document.getElementById('update-status')
  if (status) { status.style.display = 'block'; status.textContent = 'Buscando actualizaciones...'; status.style.color = '#aacdff' }
  try {
    if (!window.kindyrAPI?.updater?.getVersion) throw new Error('Updater no disponible en dev')
    const current = await window.kindyrAPI.updater.getVersion()
    const res = await window.kindyrAPI.updater.getPreviousVersions()
    if (!res.ok) throw new Error(res.error || t('msg.githubFail'))
    // La lista viene con la más reciente primero: solo hay aviso si es más nueva que la instalada.
    const latest = res.versions[0]
    if (latest && compareVersions(latest.version, current) > 0) {
      if (status) { status.textContent = `Nueva versión disponible: ${latest.tag} — revisa el aviso Kindyr`; status.style.color = '#1bd96a' }
      setStatus(`Actualización disponible: ${latest.tag}`)
    } else {
      if (status) { status.textContent = `Estás en la última versión (v${current}) ✓`; status.style.color = '#1bd96a' }
      setStatus(t('msg.upToDate'))
    }
  } catch (e) {
    if (status) { status.textContent = t('msg.errorPrefix', { error: e.message || String(e) }); status.style.color = '#ff5a3c' }
  }
}

// H5-03: al pulsar otra sección de la barra con cambios sin guardar en Ajustes, se pide confirmación.
// Fase de captura en window: corre antes que el despachador de ui-actions.js (que escucha en document).
let settingsLeaveConfirmed = false
if (!window.__kindyrSettingsLeaveGuard) {
  window.__kindyrSettingsLeaveGuard = true
  window.addEventListener('click', event => {
    if (settingsLeaveConfirmed || currentSection !== 'settings') return
    const navEl = event.target instanceof Element ? event.target.closest('[data-click="loadSection"]') : null
    if (!navEl || !settingsFormDirty()) return
    event.preventDefault()
    event.stopImmediatePropagation()
    showConfirm(t('settings.unsavedChanges'), () => {
      settingsLeaveConfirmed = true
      try { navEl.click() } finally { settingsLeaveConfirmed = false }
    }, 'settings.unsavedLeave')
  }, true)
}

// S1-14: sin reversión (Rollback/Desactualizar bloqueados en el prototipo); no se consulta GitHub al abrir Ajustes.
function initializeSettings() {
  if (settingsInitialized) return
  settingsInitialized = true
  
  try {
    applySettingsToForm()
    applyBackground()
    loadExtraSettings()
    showDetectedGpus()
    // Versión actual en el badge (local, sin red).
    if (window.kindyrAPI?.updater?.getVersion) {
      window.kindyrAPI.updater.getVersion().then(v => {
        const badge = document.getElementById('settings-version-badge')
        if (badge && v) badge.textContent = 'v' + String(v).replace(/^[vV]/,'')
      }).catch(()=>{})
    }
  } catch (error) {
    console.error('Error initializing settings:', error)
  }
}


initializeSettings()
