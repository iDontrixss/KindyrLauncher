// Adaptador de instancias y lanzamiento: kindyrAPI.instances.* (parte) y kindyrAPI.launcher.*
// Script clásico. Fusiona su parte en window.kindyrAPI sin pisar lo que definan otros adaptadores.
// Comandos Rust: app\src-tauri\src\cmd_instances.rs (prefijo k_).
;(function () {
  'use strict'

  var T = window.__TAURI__ || {}
  var invoke = T.core && T.core.invoke
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var U = window.kindyrAdapterUtil
  var msg = U.errorText

  // Último estado del lanzador leído con éxito: un fallo de IPC devuelve este estado (marcado stale), no "parado".
  var lastLauncherStatus = null

  // Marca un array de lista con el error de carga sin cambiar su forma (no enumerable: los for-in no lo ven).
  function withLoadError(list, message) {
    Object.defineProperty(list, 'loadError', { value: message, enumerable: false, writable: true, configurable: true })
    return list
  }

  // Resultado con la forma de Electron: { ok: true, ...datos } o { ok: false, error }.
  // Con `withCode`, el fallo conserva también `code` y `detail` del KpError del núcleo, y `termsRequired`, que es
  // true si el núcleo rechazó la acción por no constar la aceptación de los términos vigentes (TERMS_NOT_ACCEPTED).
  function call(cmd, args, withCode) {
    if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.' })
    return invoke(cmd, args).then(
      function (r) {
        var extra = r && typeof r === 'object' && !Array.isArray(r) ? r : {}
        return Object.assign({ ok: true }, extra)
      },
      function (e) {
        var out = { ok: false, error: msg(e) }
        if (withCode && e && typeof e === 'object') {
          out.code = typeof e.code === 'string' ? e.code : ''
          out.detail = typeof e.detail === 'string' ? e.detail : ''
          out.termsRequired = out.detail === 'TERMS_NOT_ACCEPTED'
        }
        return out
      }
    )
  }

  function intOrNull(v) {
    if (v === null || v === undefined || v === '') return null
    var n = Math.round(Number(v))
    return Number.isFinite(n) ? n : null
  }

  function byteArg(v) {
    var n = Math.floor(Number(v) || 0)
    return n > 0 ? n : 0
  }

  // EST-13: avisa en la barra de estado si instance.json se reparó desde su copia (una sola vez, el
  // núcleo solo lo marca en la lectura que repara) o si está dañado sin copia (una vez por sesión).
  var avisadasDanadas = {}
  function avisarInstanciasDanadas(list) {
    if (!Array.isArray(list)) return
    var textos = []
    list.forEach(function (i) {
      if (!i || typeof i !== 'object') return
      try {
        if (i.repaired) textos.push(t('instance.repaired', { name: i.name || i.id }))
        else if (i.damaged && !avisadasDanadas[i.id]) {
          avisadasDanadas[i.id] = true
          textos.push(t('instance.damaged', { name: i.name || i.id }))
        }
      } catch (e) {}
    })
    if (!textos.length) return
    setTimeout(function () { try { setStatus(textos.join(' ')) } catch (e) {} }, 1500)
  }

  // Resultado binario de invoke (ArrayBuffer, vista de bytes o array de números) -> Uint8Array, o null si va vacío.
  function iconBytesOrNull(buf) {
    var bytes = null
    if (buf instanceof ArrayBuffer) bytes = new Uint8Array(buf)
    else if (ArrayBuffer.isView(buf)) bytes = new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength)
    else if (Array.isArray(buf)) bytes = Uint8Array.from(buf)
    return bytes && bytes.length ? bytes : null
  }

  var instances = {
    // Array de instancias. Si el IPC falla devuelve [] con la propiedad no enumerable `loadError` y avisa en la barra:
    // así la UI no confunde un fallo con "no hay instancias".
    list: function () {
      if (!invoke) return Promise.resolve(withLoadError([], 'Tauri no está disponible.'))
      return invoke('k_instances_list').then(
        function (list) { avisarInstanciasDanadas(list); return list },
        function (e) {
          var detail = msg(e)
          try { setStatus(U.textOr('instances.loadError', 'No se pudieron cargar las instancias.')) } catch (err) {}
          return withLoadError([], detail)
        }
      )
    },

    versions: function (payload) {
      var p = payload || {}
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.' })
      return invoke('k_versions_list', {
        loader: String(p.loader || 'vanilla'),
        includeSnapshots: Boolean(p.includeSnapshots),
        query: String(p.query || '')
      }).then(
        function (versions) { return { ok: true, versions: versions || [] } },
        function (e) { return { ok: false, error: msg(e) } }
      )
    },

    create: function (payload) {
      return call('k_instance_create', { payload: payload || {} })
    },

    loaderVersions: function (payload) {
      var p = payload || {}
      return invoke('k_loader_versions', {
        loader: String(p.loader || ''),
        minecraftVersion: String(p.minecraftVersion || '')
      }).then(
        function (versions) { return { ok: true, versions: versions || [] } },
        function (e) { return { ok: false, error: msg(e) } }
      )
    },

    browseIcon: function () {
      // Usa el plugin de diálogos si la app lo tiene; si no, se comporta como una selección cancelada.
      var dialog = T.dialog
      if (dialog && typeof dialog.open === 'function') {
        return dialog.open({
          title: 'Elegir ícono de la instalación',
          multiple: false,
          directory: false,
          filters: [{ name: 'Imagen', extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }]
        }).then(
          function (path) { return path ? { ok: true, path: String(path) } : { ok: false, cancelled: true } },
          function (e) { return { ok: false, error: msg(e) } }
        )
      }
      // TODO(parity): sin plugin de diálogos no hay selector de archivos nativo.
      return Promise.resolve({ ok: false, cancelled: true })
    },

    // Bytes del icono de archivo de la instancia (Uint8Array; null si no hay, no es imagen o falla): WebView2 no carga
    // `file:///` desde tauri.localhost, así que la interfaz lo enseña como blob. Comando: k_instance_icon_bytes.
    iconBytes: function (instanceId) {
      if (!invoke) return Promise.resolve(null)
      return invoke('k_instance_icon_bytes', { instanceId: String(instanceId || '') }).then(iconBytesOrNull, function () { return null })
    },

    // Lo mismo para un icono recién elegido con el diálogo (k_icon_preview_bytes), solo para la vista previa.
    iconPreviewBytes: function (path) {
      if (!invoke) return Promise.resolve(null)
      return invoke('k_icon_preview_bytes', { path: String(path || '') }).then(iconBytesOrNull, function () { return null })
    },

    rename: function (payload) {
      var p = payload || {}
      return call('k_instance_rename', { id: String(p.id || ''), name: String(p.name || '') })
    },

    duplicate: function (payload) {
      var p = payload || {}
      return call('k_instance_duplicate', { id: String(p.id || '') })
    },

    remove: function (payload) {
      var p = payload || {}
      return call('k_instance_remove', { id: String(p.id || '') })
    },

    setIcon: function (payload) {
      var p = payload || {}
      return call('k_instance_set_icon', { id: String(p.id || ''), icon: p.icon || null })
    },

    setChannel: function (payload) {
      var p = payload || {}
      return call('k_instance_set_channel', { id: String(p.id || ''), versionType: String(p.versionType || '') })
    },

    setLaunchOpts: function (payload) {
      var p = payload || {}
      return call('k_instance_set_launch_opts', {
        id: String(p.id || ''),
        memoryMinMb: intOrNull(p.memoryMinMb),
        memoryMaxMb: intOrNull(p.memoryMaxMb),
        javaHome: String(p.javaHome || ''),
        javaArgs: String(p.javaArgs || ''),
        gpuPreference: typeof p.gpuPreference === 'string' ? p.gpuPreference : null
      })
    },

    changeVersion: function (payload) {
      var p = payload || {}
      return call('k_instance_change_version', {
        id: String(p.id || ''),
        version: String(p.version || ''),
        loader: String(p.loader || 'vanilla'),
        loaderVersion: String(p.loaderVersion || '')
      })
    },

    repair: function (payload) {
      var p = payload || {}
      return call('k_instance_repair', { id: String(p.id || '') })
    },

    // { ok, loaderUpdated?, problems: [] }: revisa lo ya instalado y sube el loader si un mod lo pide.
    fixMods: function (payload) {
      var p = payload || {}
      return call('k_instance_fix_mods', { id: String(p.id || '') })
    },

    unlinkModpack: function (payload) {
      var p = payload || {}
      return call('k_instance_unlink_modpack', { id: String(p.id || '') })
    },

    prepare: function (instanceId) {
      return call('k_instance_prepare', { instanceId: String(instanceId || '') })
    },

    // Un fallo no equivale a "nada en preparación": devuelve ok:false y preparing:null.
    prepareStatus: function () {
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.', preparing: null })
      return invoke('k_prepare_status').then(
        function (ids) { return { ok: true, preparing: ids || [] } },
        function (e) { return { ok: false, error: msg(e), preparing: null } }
      )
    },

    getDataRoot: function () {
      if (!invoke) return Promise.resolve('')
      return invoke('k_data_root').catch(function () { return '' })
    },

    openFolder: function (instanceId) {
      return call('k_instance_open_folder', { instanceId: String(instanceId || '') })
    },

    openTarget: function (instanceId, target) {
      return call('k_instance_open_target', { instanceId: String(instanceId || ''), target: String(target || '') })
    },

    readConsole: function (payload) {
      var p = payload || {}
      return call('k_instance_read_console', {
        instanceId: String(p.instanceId || ''),
        fromByte: byteArg(p.fromByte),
        sizeOnly: Boolean(p.sizeOnly)
      })
    },

    // Detalle de la vista de instancia: { ok, instance, counts, mods, content, worlds, logs }.
    getDetails: function (instanceId) {
      return call('k_instance_details', { instanceId: String(instanceId || '') })
    },

    readMinecraftLog: function (payload) {
      var p = payload || {}
      return call('k_instance_read_minecraft_log', {
        instanceId: String(p.instanceId || ''),
        fromByte: byteArg(p.fromByte),
        sizeOnly: Boolean(p.sizeOnly)
      })
    }
  }

  var launcher = {
    launch: function (payload) {
      var p = payload || {}
      // RAM, Java y argumentos viajan tal cual; Rust los valida con las reglas de Kindyr (vacío = los de la instancia).
      return call('k_launcher_launch', {
        instanceId: String(p.instanceId || ''),
        username: String(p.username || ''),
        minRam: p.minRam == null ? '' : String(p.minRam),
        maxRam: p.maxRam == null ? '' : String(p.maxRam),
        javaHome: p.javaHome == null ? '' : String(p.javaHome),
        customArgs: p.customArgs == null ? '' : String(p.customArgs)
      }, true)
    },

    // Sin id cierra todas las partidas; con id, las de esa instancia. Un fallo del núcleo es { ok: false, error }.
    kill: function (instanceId) {
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.' })
      return invoke('k_launcher_kill', instanceId ? { instanceId: instanceId } : {}).then(
        function () { return { ok: true } },
        function (e) { return { ok: false, error: msg(e) } }
      )
    },

    // { ok: true, running, instanceId, sessions, counts }. Si falla: { ok: false, error, stale: true } con el último
    // estado conocido, o con campos null si nunca se leyó. Nunca inventa "parado".
    status: function () {
      if (!invoke) return Promise.resolve({ ok: false, error: 'Tauri no está disponible.', stale: false, running: null, instanceId: null, sessions: null, counts: null })
      return invoke('k_launcher_status').then(
        function (st) {
          lastLauncherStatus = st && typeof st === 'object' ? Object.assign({}, st) : null
          return Object.assign({ ok: true }, lastLauncherStatus || {})
        },
        function (e) {
          var known = lastLauncherStatus
            ? Object.assign({}, lastLauncherStatus)
            : { running: null, instanceId: null, sessions: null, counts: null }
          return Object.assign(known, { ok: false, error: msg(e), stale: lastLauncherStatus !== null })
        }
      )
    },

    // JVM de sesiones anteriores aún vivas: { ok, orphan: null | { instanceId, pid, validated, reason }, orphans: [...] }.
    orphanStatus: function () {
      return call('k_orphan_status')
    },

    // Solo mata si el SO confirma que es la JVM lanzada (pid + carpeta de juego + hora de inicio).
    orphanKill: function (instanceId) {
      return call('k_orphan_kill', instanceId ? { instanceId: instanceId } : {})
    },

    // Devuelve la función para desuscribirse (como removeListener en Electron).
    onStatus: function (callback) {
      var listen = T.event && T.event.listen
      if (!listen) return function () {}
      var cancelled = false
      var unlisten = null
      listen('launcher-status', function (event) {
        if (!cancelled) callback(event.payload)
      }).then(function (un) {
        if (cancelled) un()
        else unlisten = un
      }).catch(function () {})
      return function () {
        cancelled = true
        if (unlisten) {
          unlisten()
          unlisten = null
        }
      }
    }
  }

  var api = window.kindyrAPI = window.kindyrAPI || {}
  api.instances = Object.assign(api.instances || {}, instances)
  api.launcher = Object.assign(api.launcher || {}, launcher)
})()
