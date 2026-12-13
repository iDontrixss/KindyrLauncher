// Adaptador Tauri (capa base) de window.kindyrAPI. Sustituye al preload de Electron para:
// ventana, log, profile, ajustes globales, updater, enlaces y carpetas, fondo, Discord y onboarding.
// Script clásico: sin módulos ni atributos en línea. Mismos nombres, argumentos y formas de retorno
// que preload.js. Los métodos sin equivalente devuelven un valor neutro con la misma forma y van marcados TODO(parity).
// Este archivo se carga primero: window.kindyrAdapterUtil es la caja de utilidades que comparten los demás adaptadores.
(function () {
  'use strict';

  var T = window.__TAURI__;
  var api = window.kindyrAPI = window.kindyrAPI || {};

  function invoke(cmd, args, options) {
    return T.core.invoke(cmd, args, options);
  }

  // Texto de un error de IPC (string, Error o { message | detail }).
  function errorText(e) {
    if (typeof e === 'string') return e;
    return (e && (e.message || e.detail)) || String(e);
  }

  function fail(e) {
    return { ok: false, error: errorText(e) };
  }

  // Escapado completo (también para atributos entre comillas simples).
  function escapeHtml(s) {
    return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;').replace(/'/g, '&#39;');
  }

  // Texto de la interfaz con respaldo: t() devuelve la propia clave si no existe en el diccionario.
  function textOr(key, fallback, vars) {
    var out = typeof t === 'function' ? t(key, vars || {}) : key;
    if (out !== key) return out;
    var text = fallback || key;
    Object.keys(vars || {}).forEach(function (name) {
      text = text.split('{' + name + '}').join(String(vars[name]));
    });
    return text;
  }

  // Une un espacio de nombres sin pisar lo que otros adaptadores ya hayan añadido.
  function ns(name, members) {
    api[name] = Object.assign(api[name] || {}, members);
    return api[name];
  }

  window.kindyrAdapterUtil = {
    invoke: invoke,
    fail: fail,
    errorText: errorText,
    escapeHtml: escapeHtml,
    textOr: textOr,
    ns: ns
  };

  // Suscripciones locales: el renderer espera una función de baja que se llama de forma síncrona.
  var subs = {};
  function subscribe(channel, cb) {
    (subs[channel] = subs[channel] || []).push(cb);
    return function () {
      subs[channel] = (subs[channel] || []).filter(function (f) { return f !== cb; });
    };
  }
  function emitLocal(channel, payload) {
    (subs[channel] || []).slice().forEach(function (cb) {
      try { cb(payload); } catch (e) { /* un suscriptor roto no detiene a los demás */ }
    });
  }

  // Estado del actualizador (el de Electron lo guardaba en main).
  var lastUpdateInfo = null;
  var updateDownloaded = false;
  var notifiedVersion = '';

  // Estados de ajustes: accounts.js los emite con este evento de ventana (equivale a 'settings-status').
  var SETTINGS_STATUS_EVENT = 'kindyr-settings-status';

  // ---------- Fondo de pantalla: bytes -> blob local ----------
  // El renderer toma la ruta del fondo y la pasa por toFileUrl() (common.js), que da un `file:` que la
  // ventana de Tauri no carga. Aquí el fondo se convierte en un blob: URL. El sufijo "#background.<ext>"
  // conserva la extensión que el renderer usa para distinguir vídeo de imagen.
  // Contrato: k_background_get (ruta o null) + k_background_bytes (ArrayBuffer crudo, vacío si no hay fondo).
  // Si k_background_bytes no existe en el núcleo, se usa k_background_data (base64 + ext + mime).
  var bgObjectUrl = '';
  var bgHookInstalled = false;
  var BG_MIME = {
    png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', bmp: 'image/bmp',
    mp4: 'video/mp4', m4v: 'video/mp4', webm: 'video/webm', mov: 'video/quicktime'
  };

  function revokeBackground() {
    if (bgObjectUrl) {
      URL.revokeObjectURL(bgObjectUrl);
      bgObjectUrl = '';
    }
  }

  function backgroundExt(path) {
    var m = /\.([A-Za-z0-9]+)$/.exec(String(path || ''));
    return m ? m[1].toLowerCase() : 'bin';
  }

  // Bytes de un resultado de invoke: ArrayBuffer (binario crudo), vista de bytes o array de números.
  function bytesOf(buf) {
    if (!buf) return null;
    if (buf instanceof ArrayBuffer) return new Uint8Array(buf);
    if (ArrayBuffer.isView(buf)) return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
    if (Array.isArray(buf)) return Uint8Array.from(buf);
    return null;
  }

  function base64Bytes(base64) {
    var binary = atob(base64);
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
  }

  // Crea el Blob con su MIME, revoca la URL anterior y devuelve la URL de objeto con el sufijo de extensión.
  function backgroundFromData(bytes, mime, ext) {
    revokeBackground();
    bgObjectUrl = URL.createObjectURL(new Blob([bytes], { type: mime || 'application/octet-stream' }));
    return bgObjectUrl + '#background.' + ext;
  }

  function emptyBackground() {
    revokeBackground();
    return { ok: true, path: '' };
  }

  function backgroundResult() {
    return invoke('k_background_get').then(function (path) {
      if (!path) return emptyBackground();
      var ext = backgroundExt(path);
      var mime = BG_MIME[ext] || '';
      return invoke('k_background_bytes').then(function (buf) {
        var bytes = bytesOf(buf);
        if (!bytes || !bytes.length) return emptyBackground();
        return { ok: true, path: backgroundFromData(bytes, mime, ext) };
      }, function () {
        // Núcleo sin k_background_bytes: se vuelve al comando de datos (base64).
        return invoke('k_background_data').then(function (data) {
          if (!data || !data.base64) return emptyBackground();
          var dataExt = data.ext || ext;
          return { ok: true, path: backgroundFromData(base64Bytes(data.base64), data.mime || BG_MIME[dataExt] || mime, dataExt) };
        });
      });
    });
  }

  // El renderer llama a toFileUrl (global de common.js). Un blob: URL pasa tal cual; el resto sigue igual.
  // Se engancha en la primera llamada de ajustes de fondo, cuando common.js ya está cargado.
  function ensureBackgroundHook() {
    if (bgHookInstalled || typeof window.toFileUrl !== 'function') return;
    bgHookInstalled = true;
    var original = window.toFileUrl;
    window.toFileUrl = function (p) {
      return typeof p === 'string' && p.indexOf('blob:') === 0 ? p : original(p);
    };
  }

  // ---------- Eventos del núcleo: progreso de la descarga de la actualización ----------
  T.event.listen('core-event', function (e) {
    var p = e && e.payload;
    if (p && p.type === 'progress' && p.stage === 'update') {
      var total = Number(p.total) || 0;
      var done = Number(p.done) || 0;
      emitLocal('update-download-progress', {
        percent: total > 0 ? (done / total) * 100 : 0,
        transferred: done,
        total: total,
        bytesPerSecond: 0
      });
    }
  }).catch(function () { /* sin escucha de eventos no hay progreso, pero la app sigue */ });

  // ---------- Ventana sin marco ----------
  function win() {
    return T.window.getCurrentWindow();
  }

  ns('window', {
    minimize: function () { win().minimize().catch(function () {}); },
    maximize: function () { win().toggleMaximize().catch(function () {}); },
    close: function () { win().close().catch(function () {}); }
  });

  // Arrastre de la barra: el CSS usa -webkit-app-region, que WebView2 no interpreta.
  // Un listener delegado lee ese valor calculado (el más cercano manda) y arranca el arrastre.
  var INTERACTIVE = 'button, a, input, select, textarea, label, [contenteditable="true"]';
  function dragRegionOf(target) {
    for (var el = target instanceof Element ? target : null; el; el = el.parentElement) {
      var v = getComputedStyle(el).getPropertyValue('-webkit-app-region').trim();
      if (v === 'drag') return true;
      if (v === 'no-drag') return false;
    }
    return false;
  }
  document.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || !(e.target instanceof Element)) return;
    if (e.target.closest(INTERACTIVE)) return;
    if (!dragRegionOf(e.target)) return;
    if (e.detail >= 2) {
      win().toggleMaximize().catch(function () {});
    } else {
      win().startDragging().catch(function () {});
    }
  });

  // Como preload.js: sin menú contextual en la interfaz.
  document.addEventListener('contextmenu', function (e) { e.preventDefault(); });

  // ---------- profile y log ----------
  ns('profile', {
    checkpoint: function (label) {
      invoke('ui_mark', { label: String(label) }).catch(function () {});
    }
  });

  // En Electron eran no-op en main; se mantienen sin efecto.
  ns('log', {
    info: function () {},
    error: function () {}
  });

  // ---------- Ajustes globales (settings.json) ----------
  ns('settings', {
    // Claves de Electron: maxConcurrentDownloads (1-20, por defecto 6; el núcleo lo acota igual), discordEnabled (por defecto true).
    // Se aplica al reiniciar: el núcleo fija la concurrencia de descargas al arrancar.
    saveResources: function (payload) {
      var max = payload && payload.maxConcurrentDownloads;
      return invoke('k_settings_save', { patch: { maxConcurrentDownloads: Number(max) } })
        .then(function (s) { return { ok: true, maxConcurrentDownloads: s.maxConcurrentDownloads }; })
        .catch(fail);
    },
    // T0.1 (RUN-03): ajustes de la interfaz (RAM, idioma, tema, args JVM, cuenta activa y cuentas offline) en settings.json.
    // Rust valida cada campo; sin cuenta no se exige ningún nombre. Devuelve { ok, settings } con lo guardado.
    save: function (patch) {
      return invoke('k_settings_save', { patch: patch || {} })
        .then(function (s) { return { ok: true, settings: s }; })
        .catch(fail);
    },
    // { ok, sizes, formatted, dataRoot } con tamaños reales (recorrido en un hilo bloqueante).
    getStorage: function () {
      return invoke('k_storage_info').catch(fail);
    },
    purgeCache: function () {
      // Vacía <datos>/cache y runtime/_extract. Las cachés en memoria del núcleo se renuevan al reiniciar.
      return invoke('k_cache_purge')
        .then(function () { return { ok: true }; })
        .catch(fail);
    },
    listGpus: function () {
      return invoke('k_gpu_list').catch(function () { return []; });
    },
    openDataRoot: function () {
      return invoke('k_open_data_root')
        .then(function (path) { return { ok: true, path: path }; })
        .catch(fail);
    },
    // H4 del pentest de 2026-11-14: el diálogo va server-side (k_background_pick), no en el renderer.
    // Antes, el JS eligea el archivo con T.dialog.open() y mandaba la ruta a k_background_set(source);
    // como source era una ruta libre, cualquier script en la ventana podía copiar y leer de vuelta
    // (en base64, vía k_background_data) cualquier archivo cuyos primeros bytes imitaran una cabecera
    // de imagen/vídeo, sin pasar nunca por el diálogo real.
    pickBackground: function () {
      ensureBackgroundHook();
      return invoke('k_background_pick').then(function (result) {
        if (!result || !result.ok) return result || { ok: false, cancelled: true };
        return backgroundResult();
      }).catch(fail);
    },
    getBackground: function () {
      ensureBackgroundHook();
      return invoke('k_background_get')
        .then(function (path) { return path ? backgroundResult() : { ok: true, path: '' }; })
        .catch(fail);
    },
    clearBackground: function () {
      return invoke('k_background_clear')
        .then(function () { revokeBackground(); return { ok: true }; })
        .catch(fail);
    },
    // Estados de operaciones de ajustes ({ type, message }), como 'settings-status' de Electron.
    // accounts.js los emite al instalar Java. Devuelve la función de baja.
    onStatus: function (callback) {
      var handler = function (e) {
        try { callback(e.detail); } catch (err) { /* un suscriptor roto no detiene a los demás */ }
      };
      window.addEventListener(SETTINGS_STATUS_EVENT, handler);
      return function () { window.removeEventListener(SETTINGS_STATUS_EVENT, handler); };
    }
  });

  // Mismo contrato que el onboarding de Electron: { ok, settings } con los ajustes guardados.
  ns('onboarding', {
    getSettings: function () {
      return invoke('k_settings_get')
        .then(function (settings) { return { ok: true, settings: settings }; })
        .catch(function () { return { ok: false }; });
    }
  });

  // ---------- Discord (Rich Presence): solo la preferencia aquí; getState y setActivity están en discord.js ----------
  // Avisos de recuperación del arranque (cuentas, ajustes y registros de contenido apartados). Se piden una vez
  // por proceso; si falla la llamada, la interfaz sigue sin avisos.
  ns('app', {
    recoveryNotices: function () {
      return invoke('k_recovery_notices').catch(function () {
        return { accounts: false, settingsRecovered: false, settingsReset: false, manifests: [] };
      });
    }
  });

  ns('discord', {
    setEnabled: function (enabled) {
      return invoke('k_settings_save', { patch: { discordEnabled: !!enabled } })
        .then(function (s) { return { ok: true, enabled: s.discordEnabled !== false }; })
        .catch(fail);
    }
  });

  // ---------- Enlaces y carpeta de descargas (también usados por modrinth/curseforge) ----------
  function openExternal(url) {
    return invoke('k_open_external', { url: String(url || '') })
      .then(function () { return { ok: true }; })
      .catch(fail);
  }
  function downloadsDir() {
    return invoke('k_downloads_dir')
      .then(function (d) { return { ok: true, path: d.path, defaultPath: d.defaultPath }; })
      .catch(fail);
  }
  function browseDownloadDir(payload) {
    var dialog = T.dialog;
    if (!dialog || !dialog.open) {
      return Promise.resolve({ ok: false, error: 'Selector de carpetas no disponible.' });
    }
    var current = payload && payload.current ? String(payload.current) : undefined;
    return dialog.open({ directory: true, multiple: false, defaultPath: current })
      .then(function (picked) {
        if (!picked) return { ok: false, cancelled: true };
        return { ok: true, path: typeof picked === 'string' ? picked : picked.path };
      })
      .catch(fail);
  }
  ns('modrinth', {
    openProject: openExternal,
    getDownloadsDir: downloadsDir,
    browseDownloadDir: browseDownloadDir
  });
  ns('curseforge', {
    openProject: openExternal,
    getDownloadsDir: downloadsDir,
    browseDownloadDir: browseDownloadDir
  });

  // ---------- Actualizador ----------
  // getPreviousVersions (lista de versiones publicadas) lo define updater.js.
  ns('updater', {
    getVersion: function () {
      return invoke('k_app_version');
    },
    showUpdateNotice: function () {
      // TODO(parity): Electron abre un diálogo de confirmación nativo; aquí solo se reemite el aviso.
      if (!lastUpdateInfo) {
        return Promise.resolve({ ok: false, error: 'No hay actualización pendiente' });
      }
      emitLocal('update-available-notify', lastUpdateInfo);
      return Promise.resolve({ ok: true });
    },
    checkForUpdates: function () {
      // update_check devuelve null si no hay versión nueva (o si el build no lleva actualizador).
      return invoke('update_check')
        .then(function (info) {
          if (!info) return { ok: false, error: 'No hay una actualización firmada disponible.' };
          lastUpdateInfo = { version: info.version, currentVersion: info.currentVersion };
          // Un aviso por versión: el sondeo periódico no repite el mismo aviso.
          if (notifiedVersion !== info.version) {
            notifiedVersion = info.version;
            emitLocal('update-available-notify', lastUpdateInfo);
          }
          return { ok: true };
        })
        .catch(fail);
    },
    getLastUpdateInfo: function () {
      return Promise.resolve(lastUpdateInfo);
    },
    installUpdate: function () {
      // Descarga y verifica la firma; la instalación se lanza al cerrar la app (RunEvent::Exit).
      return invoke('update_enqueue')
        .then(function () {
          updateDownloaded = true;
          emitLocal('update-downloaded-notify', lastUpdateInfo || {});
          return { ok: true };
        })
        .catch(fail);
    },
    onUpdateAvailable: function (cb) {
      return subscribe('update-available-notify', cb);
    },
    onUpdateDownloaded: function (cb) {
      return subscribe('update-downloaded-notify', cb);
    },
    onDownloadProgress: function (cb) {
      return subscribe('update-download-progress', cb);
    }
  });

  // Comprobación automática como en Kindyr: una al arrancar (tras dar tiempo a que la interfaz se suscriba)
  // y otra cada 30 min. Sin actualizador en el build, o sin red, falla en silencio. No busca si ya hay una
  // actualización descargada esperando a instalarse al salir.
  var UPDATE_POLL_MS = 30 * 60 * 1000;
  function quietUpdateCheck() {
    if (updateDownloaded) return;
    api.updater.checkForUpdates().catch(function () {});
  }
  // Build de Microsoft Store (la marca la pone main.rs): actualiza la tienda y no se sondea nada.
  if (window.__KINDYR_STORE__) {
    document.documentElement.classList.add('store-build');
  } else {
    setTimeout(quietUpdateCheck, 3000);
    setInterval(quietUpdateCheck, UPDATE_POLL_MS);
  }

  // electronAPI.updateConfirm solo lo usaba update-confirmation.html, que no se copia: no hay ventana que confirmar.
})();
