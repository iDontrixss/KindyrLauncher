// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

let launchInProgress = false
let launchingInstance = ''
// Partidas abiertas desde este launcher: [{ sessionId, instanceId, started }] y recuento por instancia.
let launcherSessions = []
let launcherCounts = {}
// Ajuste allowMultipleGames (por defecto activado): varias partidas a la vez.
let launcherAllowMultiple = true

// Consulta al backend las partidas abiertas y el ajuste, y repinta botones, tarjetas y barra de estado.
// Las consultas van en fila: si dos `close` llegan juntos, la más antigua no puede pisar a la más reciente.
let launcherRefreshChain = Promise.resolve()
function refreshLauncherSessions() {
  const run = launcherRefreshChain.then(refreshLauncherSessionsNow, refreshLauncherSessionsNow)
  launcherRefreshChain = run.catch(() => {})
  return run
}

async function refreshLauncherSessionsNow() {
  try {
    const res = await window.kindyrAPI.launcher.status()
    // Un fallo de la consulta no vacía la lista: se conserva lo último que se leyó.
    if (res && res.ok !== false) {
      launcherSessions = Array.isArray(res.sessions) ? res.sessions : []
      launcherCounts = res.counts || {}
    }
  } catch {}
  try {
    const saved = await window.kindyrAPI?.onboarding?.getSettings?.()
    if (saved && saved.ok && saved.settings) launcherAllowMultiple = saved.settings.allowMultipleGames !== false
  } catch {}
  renderPlayState()
}

function gamesOpenTotal() {
  return launcherSessions.length + (typeof orphanTotal === 'function' ? orphanTotal() : 0)
}

// Texto de la barra de estado mientras hay juegos abiertos.
function playingStatusText() {
  const total = gamesOpenTotal()
  return total > 1 ? t('status.playingMany', { n: total }) : t('status.playing')
}

function playBtnLabel(icon, text) {
  return '<i class="fa-solid ' + icon + '"></i> ' + escapeHtml(text)
}

// Pinta el botón principal y el secundario de la instancia abierta según sus partidas:
// sin partidas -> "Jugar" (o "Jugar también" si hay otra instancia abierta y se permite);
// con partidas -> "Cerrar Minecraft (N)" y, si se permite, "Abrir otra ventana".
function renderPlayState() {
  const btn = document.getElementById('play-btn')
  const extra = document.getElementById('play-extra-btn')
  const sel = typeof selectedInstance !== 'undefined' ? selectedInstance : ''
  const live = launcherSessions.filter(item => item.instanceId === sel)
  const orphans = typeof orphanCountFor === 'function' ? orphanCountFor(sel) : 0
  const n = live.length + orphans
  const others = gamesOpenTotal() - n
  const starting = live.length > 0 && orphans === 0 && live.every(item => !item.started)
  if (btn) {
    btn.onclick = function(e) { launchGame(e) }
    btn.disabled = false
    if (n > 0) {
      btn.classList.add('danger')
      btn.innerHTML = starting
        ? playBtnLabel('fa-stop', t('confirm.cancel'))
        : playBtnLabel('fa-stop', n > 1 ? t('instance.closeMinecraftN', { n }) : t('instance.closeMinecraft'))
      btn.onclick = function(e) { cancelGame(e) }
    } else if (launchInProgress && launchingInstance === sel) {
      btn.classList.add('danger')
      btn.disabled = true
      btn.innerHTML = playBtnLabel('fa-stop', t('confirm.cancel'))
    } else {
      btn.classList.remove('danger')
      btn.innerHTML = playBtnLabel('fa-play', others > 0 && launcherAllowMultiple ? t('instance.playAlso') : t('instance.play'))
    }
  }
  if (extra) {
    // "Abrir otra ventana" lanzaría la MISMA instancia otra vez y el launcher lo rechaza siempre (sesión propia o
    // juego huérfano de una sesión anterior): dos JVM sobre la misma carpeta se pisarían options.txt, servers.dat y
    // los registros. Se mantiene el elemento (otros scripts lo buscan) pero no se muestra. Para jugar otra instancia
    // a la vez basta su propio botón "Jugar también".
    extra.hidden = true
    extra.onclick = function(e) { launchGame(e) }
    extra.disabled = launchInProgress
  }
  if (typeof applyInGameStyle === 'function') applyInGameStyle()
}

function getValidatedLaunchSettings() {
  try {
    const minRam = parseRam(settings.minRam)
    const maxRam = parseRam(settings.maxRam)

    if (!isValidUsername(settings.username)) {
      return { ok: false, error: t('settings.validation.username') }
    }
    if (!minRam || !maxRam) {
      return { ok: false, error: t('settings.validation.ram') }
    }
    if (minRam.mb > maxRam.mb) {
      return { ok: false, error: t('settings.validation.ramOrder') }
    }

    return {
      ok: true,
      settings: {
        username: settings.username,
        minRam: minRam.value,
        maxRam: maxRam.value,
        minRamMb: minRam.mb,
        maxRamMb: maxRam.mb,
        language: settings.language,
        theme: settings.theme,
        backgroundImage: settings.backgroundImage,
        javaArgs: settings.javaArgs || '',
        maxConcurrentDownloads: Math.max(1, Math.min(Number(settings.maxConcurrentDownloads) || 6, 20))
      }
    }
  } catch (error) {
    return { ok: false, error: t('settings.validation.error') }
  }
}

// Reintento único tras aceptar los términos: evita un bucle si el núcleo siguiera rechazando.
let termsRetryActive = false

async function launchGame() {
  if (launchInProgress) {
    return
  }

  launchInProgress = true
  // El núcleo rechazó jugar porque no constan aceptados los términos vigentes (TERMS_NOT_ACCEPTED).
  let needsTerms = false

  try {
    await refreshLauncherSessions()
    // Con el ajuste de varias partidas desactivado, una JVM de una sesión anterior sigue abierta: no se lanza otra
    // (instances.js avisa y ofrece cerrarla).
    if (typeof handleOrphanBeforeLaunch === 'function' && await handleOrphanBeforeLaunch()) return
    const btn = document.getElementById('play-btn')
    const status = document.getElementById('status')
    const log = document.getElementById('log')
    if (!btn || !status || !log) throw new Error(t('app.launchError'))

    const validated = getValidatedLaunchSettings()
    if (!validated.ok) {
      setStatus(validated.error)
      log.textContent = validated.error
      return
    }
    settings = { ...settings, ...validated.settings, settingsSavedAt: Date.now() }
    cacheSettings()
    recordRecentInstance(selectedInstance)
    launchingInstance = selectedInstance
    renderPlayState()
    status.textContent = t('status.preparing')
    log.textContent = ''
    const launchInstance = (typeof launcherInstances !== 'undefined' && Array.isArray(launcherInstances))
      ? launcherInstances.find(item => item.id === selectedInstance)
      : null
    const effMinRam = launchInstance && Number(launchInstance.memoryMinMb) > 0
      ? String(Math.round(Number(launchInstance.memoryMinMb))) + 'M'
      : settings.minRam
    const effMaxRam = launchInstance && Number(launchInstance.memoryMaxMb) > 0
      ? String(Math.round(Number(launchInstance.memoryMaxMb))) + 'M'
      : settings.maxRam
    const effArgs = launchInstance && String(launchInstance.javaArgs || '').trim()
      ? String(launchInstance.javaArgs)
      : settings.javaArgs
    const result = await window.kindyrAPI.launcher.launch({
      instanceId: selectedInstance,
      username: settings.username,
      minRam: effMinRam,
      maxRam: effMaxRam,
      customArgs: effArgs,
      javaHome: (launchInstance && launchInstance.javaHome) || ''
    })
    if (!result.ok) {
      if (result.cancelled) {
        status.textContent = t('app.ready')
        log.textContent = result.error
        resetPlayBtn()
        return
      }
      if (result.termsRequired) {
        // Términos sin aceptar: no es un fallo del juego. Tras el bloque se pide la aceptación (modal u onboarding)
        // y se reintenta una vez. Sin `return`: el reintento va después del finally.
        needsTerms = true
        status.textContent = t('terms.requiredToPlay')
        log.textContent = ''
        resetPlayBtn()
      } else {
        // Un motivo corto y claro del núcleo (p. ej. "Ya hay un Minecraft abierto...") se muestra tal cual; si no, el genérico.
        const reason = String(result.error || '').trim()
        status.textContent = reason && reason.length <= 160 ? reason : t('status.error', { reason: t('status.reason.launch') })
        log.textContent = String(result.error || '').slice(0, 500)
        resetPlayBtn()
      }
    }
  } catch (error) {
    const message = error?.message || t('app.launchError')
    const log = document.getElementById('log')
    if (log) log.textContent = message.slice(0, 500)
    setStatus(t('status.error', { reason: t('status.reason.launch') }))
    resetPlayBtn()
  } finally {
    launchInProgress = false
    launchingInstance = ''
    refreshLauncherSessions()
  }
  // Fuera del bloqueo de lanzamiento: espera a que el usuario acepte y lanza una sola vez más.
  if (needsTerms && !termsRetryActive) {
    const accepted = await promptTermsForLaunch()
    if (!accepted) return
    termsRetryActive = true
    try {
      await launchGame()
    } finally {
      termsRetryActive = false
    }
  }
}

// Cierra todas las partidas de la instancia abierta (o las cancela si aún arrancan). Si quedan juegos de una
// sesión anterior en esa instancia, pide confirmar su cierre. Cerrar una partida ya iniciada también pide
// confirmación (se pierde lo no guardado); cancelar un lanzamiento que aún arranca no.
async function cancelGame() {
  try {
    if (typeof orphanCountFor === 'function' && orphanCountFor(selectedInstance) > 0) {
      promptCloseOrphan()
      return
    }
    const started = launcherSessions.some(item => item.instanceId === selectedInstance && item.started)
    if (started) {
      const instance = (typeof launcherInstances !== 'undefined' && Array.isArray(launcherInstances))
        ? launcherInstances.find(item => item.id === selectedInstance)
        : null
      const name = (instance && instance.name) || selectedInstance
      const text = tOr('msg.closeMinecraftConfirm', 'Cerrar Minecraft de «{name}»? Se perderán los cambios no guardados en el juego.', { name })
      showConfirm(text, () => killSelectedGame(selectedInstance), 'app.close')
      return
    }
    await killSelectedGame(selectedInstance)
  } catch (error) {
    setStatus(error?.message || t('app.launchError'))
  } finally {
    await refreshLauncherSessions()
  }
}

// Pide al núcleo cerrar las partidas de la instancia. Un fallo se muestra (no se da por cerrada la partida).
async function killSelectedGame(instanceId) {
  try {
    const res = await window.kindyrAPI.launcher.kill(instanceId)
    if (res && res.ok === false) setStatus(res.error || t('msg.minecraftCloseFailed'))
  } catch (error) {
    setStatus(error?.message || t('msg.minecraftCloseFailed'))
  } finally {
    await refreshLauncherSessions()
  }
}

function resetPlayBtn() {
  renderPlayState()
}

window.kindyrAPI.launcher.onStatus(async (event) => {
  const status = document.getElementById('status')
  const log = document.getElementById('log')
  if (!status || !log) return
  const message = String(event.message || '')

  // La barra muestra frases cortas; el detalle técnico de cada evento va al registro (#log).
  if (event.type === 'starting') {
    status.textContent = t('status.preparing')
    log.textContent = ''
  }

  // El porcentaje y el texto de progreso los pone kindyrProgress (common.js): un solo número por operación,
  // el mismo de la tostada y de la barra. Aquí solo se completa el registro (#log).

  if ((event.type === 'starting' || event.type === 'running') && event.instanceId && typeof reviveInstanceConsole === 'function') {
    reviveInstanceConsole(event.instanceId)
  }

  if (event.type === 'debug' || event.type === 'download' || event.type === 'progress') {
    log.textContent = message.slice(0, 500)
  }

  if (event.type === 'data') {
    status.textContent = t('status.preparing')
  }

  // Quedan juegos de una sesión anterior del launcher (con varias partidas permitidas no bloquean).
  if (event.type === 'note' && event.code === 'orphans') {
    setStatus(t('status.orphansNote', { n: event.count }))
  }

  if (event.type === 'starting') await refreshLauncherSessions()

  if (event.type === 'running') {
    await refreshLauncherSessions()
    status.textContent = playingStatusText()
  }

  // Cada sesión cierra solo lo suyo: el estado sale de la lista del backend, no del evento.
  if (event.type === 'close' || event.type === 'error') {
    await refreshLauncherSessions()
    // La sesión que acaba de cerrarse no cuenta aunque la consulta haya llegado antes de que el backend la quitara.
    if (event.sessionId && launcherSessions.some(item => item.sessionId === event.sessionId)) {
      launcherSessions = launcherSessions.filter(item => item.sessionId !== event.sessionId)
      launcherCounts = {}
      launcherSessions.forEach(item => { launcherCounts[item.instanceId] = (launcherCounts[item.instanceId] || 0) + 1 })
      renderPlayState()
    }
    if (event.type === 'close' && event.instanceId && !launcherCounts[event.instanceId] && typeof clearInstanceConsoleFor === 'function') {
      clearInstanceConsoleFor(event.instanceId)
    }
    const crashed = event.type === 'error' || /crash/i.test(message)
    if (crashed) status.textContent = t('status.error', { reason: t('status.reason.launch') })
    else status.textContent = launcherSessions.length ? playingStatusText() : t('app.ready')
    log.textContent = message.slice(0, 500)
  }
})

if (window.kindyrAPI?.settings?.onStatus) {
  window.kindyrAPI.settings.onStatus((event) => {
    if (event.message) setStatus(event.message)
  })
}

document.addEventListener('DOMContentLoaded', () => { refreshLauncherSessions() })
