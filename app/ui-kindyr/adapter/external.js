// Adaptador de importación desde otros launchers: kindyrAPI.instances.external* (Electron: preload.js).
// Script clásico. Fusiona su parte en window.kindyrAPI.instances sin pisar lo que definan otros adaptadores.
// Comandos Rust: app\src-tauri\src\cmd_external.rs (prefijo k_external_). Eventos: "external-import-progress".
;(function () {
  'use strict'

  var T = window.__TAURI__ || {}
  var invoke = T.core && T.core.invoke
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var msg = window.kindyrAdapterUtil.errorText

  // Suscripciones de progreso activas: { unlisten, dead }. offExternalImportProgress las da de baja todas.
  var progressSubs = []

  function dropSub(sub) {
    sub.dead = true
    if (sub.unlisten) {
      sub.unlisten()
      sub.unlisten = null
    }
  }

  var external = {
    externalDetect: function () {
      if (!invoke) return Promise.resolve([])
      return invoke('k_external_detect').then(
        function (list) { return list || [] },
        function () { return [] }
      )
    },

    externalList: function (payload) {
      var p = payload || {}
      if (!invoke) return Promise.resolve({ ok: false, root: null, instances: [], error: 'Tauri no está disponible.' })
      return invoke('k_external_list', {
        launcherId: String(p.launcherId || ''),
        rootOverride: p.rootOverride == null ? null : String(p.rootOverride)
      }).then(
        function (r) { return r },
        function (e) { return { ok: false, root: null, instances: [], error: msg(e) } }
      )
    },

    externalBrowse: function () {
      var dialog = T.dialog
      if (!invoke || !dialog || typeof dialog.open !== 'function') {
        // Sin el global del plugin de diálogos (`withGlobalTauri` + tauri-plugin-dialog) no hay selector nativo.
        return Promise.resolve({ ok: false, error: 'Selector de carpetas no disponible.' })
      }
      return dialog.open({ title: 'Elegir carpeta de instancias', multiple: false, directory: true }).then(function (picked) {
        if (!picked) return { cancelled: true }
        var path = String(Array.isArray(picked) ? picked[0] : picked)
        return invoke('k_external_check_dir', { path: path }).then(function (valid) {
          return valid ? { ok: true, path: path } : { ok: false, error: 'Carpeta no válida.' }
        })
      }).catch(function (e) {
        return { ok: false, error: msg(e) }
      })
    },

    externalImport: function (payload) {
      var p = payload || {}
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.' })
      return invoke('k_external_import', {
        payload: {
          importId: String(p.importId || ''),
          launcherId: String(p.launcherId || ''),
          gameDir: String(p.gameDir || ''),
          name: String(p.name || ''),
          minecraftVersion: String(p.minecraftVersion || ''),
          loader: String(p.loader || ''),
          loaderVersion: p.loaderVersion == null ? null : String(p.loaderVersion),
          selection: p.selection || null,
          // Icono que ofreció el listado ({ file } o { dataUri }); el núcleo lo valida.
          icon: p.icon || null
        }
      }).then(
        function (r) { return r },
        function (e) { return { ok: false, error: msg(e) } }
      )
    },

    externalImportCancel: function (payload) {
      var p = payload || {}
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.' })
      return invoke('k_external_import_cancel', { payload: { importId: String(p.importId || '') } }).then(
        function (r) { return r },
        function (e) { return { ok: false, error: msg(e) } }
      )
    },

    // Devuelve la función para desuscribirse (las on* de Electron no la devolvían; es inocua).
    onExternalImportProgress: function (callback) {
      var listen = T.event && T.event.listen
      if (!listen || typeof callback !== 'function') return function () {}
      var sub = { unlisten: null, dead: false }
      progressSubs.push(sub)
      listen('external-import-progress', function (event) {
        if (!sub.dead) callback(event.payload)
      }).then(function (un) {
        if (sub.dead) un()
        else sub.unlisten = un
      }).catch(function () {})
      return function () {
        dropSub(sub)
        progressSubs = progressSubs.filter(function (s) { return s !== sub })
      }
    },

    // Como removeAllListeners en Electron: da de baja todas las suscripciones de progreso.
    offExternalImportProgress: function () {
      var subs = progressSubs
      progressSubs = []
      subs.forEach(dropSub)
    }
  }

  var api = window.kindyrAPI = window.kindyrAPI || {}
  api.instances = Object.assign(api.instances || {}, external)
})()
