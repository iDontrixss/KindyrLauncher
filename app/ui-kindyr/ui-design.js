// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

// Pequeños apoyos de diseño que el CSS solo no puede dar. No tocan la lógica de las secciones:
//  1) Relleno de los sliders (variable --fill) para que la barra se vea llena hasta el valor.
//  2) Estado de la barra inferior (data-state + progreso fino) a partir de los eventos del lanzador.
(function () {
  'use strict'

  // ---- 1) Sliders ----
  function paintRange(input) {
    if (!input || input.type !== 'range') return
    const min = Number(input.min || 0)
    const max = Number(input.max || 100)
    const value = Number(input.value || 0)
    const pct = max > min ? Math.min(100, Math.max(0, ((value - min) / (max - min)) * 100)) : 0
    input.style.setProperty('--fill', pct + '%')
  }
  function paintAllRanges(root) {
    (root || document).querySelectorAll('input[type="range"]').forEach(paintRange)
  }
  // Sin parche global ni observador: los sliders solo existen en Ajustes. Quien asigne .value por código
  // llama a window.kindyrPaintRanges() justo después (common.js syncRamFromInput, ajustes.js).
  window.kindyrPaintRanges = paintAllRanges
  document.addEventListener('input', event => { if (event.target && event.target.type === 'range') paintRange(event.target) }, true)
  document.addEventListener('DOMContentLoaded', () => paintAllRanges())

  // ---- 2) Barra inferior ----
  const bar = () => document.getElementById('bottombar')
  function setState(state, percent) {
    const el = bar()
    if (!el) return
    el.dataset.state = state
    const prog = el.querySelector('.status-progress')
    if (!prog) return
    if (typeof percent === 'number') {
      prog.hidden = false
      prog.classList.remove('is-indeterminate')
      prog.firstElementChild.style.width = Math.max(0, Math.min(100, percent)) + '%'
    } else if (state === 'busy') {
      prog.hidden = false
      prog.classList.add('is-indeterminate')
      prog.firstElementChild.style.width = ''
    } else {
      prog.hidden = true
      prog.classList.remove('is-indeterminate')
      prog.firstElementChild.style.width = '0%'
    }
  }
  function hookLauncher() {
    const api = window.kindyrAPI && window.kindyrAPI.launcher
    if (!api || typeof api.onStatus !== 'function') return
    api.onStatus(event => {
      if (!event) return
      // Barra, porcentaje y estado de reposo salen de kindyrProgress (common.js), igual que la tostada.
      if (window.kindyrProgress) return window.kindyrProgress.onLauncherEvent(event, api)
      const p = event.progress
      if (event.type === 'progress' && p && p.total > 0 && (p.unit === 'bytes' || p.unit === 'files')) {
        setState('busy', (p.done / p.total) * 100)
      } else if (event.type === 'starting' || event.type === 'progress' || event.type === 'data' || event.type === 'download') {
        setState('busy')
      } else if (event.type === 'running') {
        setState('playing')
      } else if (event.type === 'error') {
        setState('error')
      } else if (event.type === 'close') {
        if (/crash/i.test(event.message || '')) setState('error')
        else if (typeof api.status === 'function') {
          // Con varias partidas, un cierre solo vuelve a "listo" si no queda ninguna abierta.
          api.status().then(st => setState(st && st.running ? 'playing' : 'ready')).catch(() => setState('ready'))
        } else setState('ready')
      }
    })
  }
  document.addEventListener('DOMContentLoaded', hookLauncher)
})()
