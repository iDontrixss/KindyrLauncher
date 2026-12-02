// Adaptador Tauri de cuentas Microsoft, skins y Java para window.kindyrAPI.
// Replica las firmas y las formas de retorno de preload.js del original (Electron).
// Script clásico, sin módulos ni código en línea. Todo va dentro de una IIFE para no ensuciar el ámbito global.
(function () {
  'use strict';

  var invoke = window.__TAURI__.core.invoke;
  var listen = window.__TAURI__.event.listen;
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var errorText = window.kindyrAdapterUtil.errorText;

  // Majors que ofrece la interfaz (JAVA_MAJORS de Electron).
  var JAVA_MAJORS = [25, 21, 17, 8];
  // Mismo tope que MAX_PRELOAD_SKIN_BYTES de preload.js.
  var MAX_PRELOAD_SKIN_BYTES = 6 * 1024 * 1024;

  // Vista de cuenta igual a la de sanitizeMicrosoftAccount (account-storage.js). En Electron el id es el uuid.
  function toAccount(view, active) {
    var id = String((view && view.id) || '');
    return {
      id: id,
      name: String((view && view.name) || ''),
      uuid: id,
      xuid: String((view && view.xuid) || ''),
      active: active === true,
      type: 'microsoft'
    };
  }

  // Los bytes de la skin viajan como array de números (Vec<u8> en Rust). Mismo tope que assertSkinBytesSize.
  function bytesArg(bytes) {
    if (bytes == null) return null;
    var view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    if (view.length > MAX_PRELOAD_SKIN_BYTES) {
      throw new Error(t('msg.skinTooLarge'));
    }
    return Array.from(view);
  }

  var microsoft = {
    login: async function () {
      try {
        var account = await invoke('account_login');
        return { ok: true, account: toAccount(account, true) };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    logout: async function (accountId) {
      try {
        await invoke('account_remove', { id: accountId });
        return { ok: true };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    list: async function () {
      try {
        var views = await invoke('accounts_list');
        return {
          ok: true,
          accounts: views.map(function (v) { return toAccount(v, v.active); })
        };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    setActive: async function (accountId) {
      try {
        await invoke('account_set_active', { id: accountId });
        return { ok: true };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    // TODO(parity): en el original nadie emite 'ms-login-status' (no hay emisor en main/). Aquí tampoco se emite.
    onLoginStatus: function (callback) {
      var pending = listen('ms-login-status', function (event) {
        callback(event.payload);
      });
      return function () {
        pending.then(function (unlisten) { unlisten(); });
      };
    }
  };

  var skins = {
    saveLocal: async function (skinUrl, skinName, skinBytes) {
      try {
        var bytes = bytesArg(skinBytes);
        var saved = await invoke('k_skin_save_local', { skinUrl: skinUrl, skinName: skinName, skinBytes: bytes });
        return { ok: true, name: saved.fileName };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    // Búsqueda de perfil por nombre: va por Rust porque api.mojang.com no admite CORS desde el webview.
    lookupProfile: async function (username) {
      try {
        var profile = await invoke('k_skin_lookup_profile', { username: String(username) });
        return { ok: true, id: profile.id, name: profile.name };
      } catch (e) {
        return { ok: false, error: errorText(e), retryable: !!(e && e.retryable) };
      }
    },

    applyOnline: async function (skinUrl, model, skinBytes) {
      try {
        var bytes = bytesArg(skinBytes);
        await invoke('k_skin_apply_online', { skinUrl: skinUrl, model: model, skinBytes: bytes });
        return { ok: true };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    }
  };

  // Solo los métodos Java de settings. El resto de settings lo añade otro adaptador (Object.assign anidado).
  var settings = {
    getJavaInstalls: async function () {
      try {
        var pending = await Promise.all([
          invoke('java_list'),
          invoke('k_settings_get').catch(function () { return null; })
        ]);
        var runtimes = pending[0];
        var current = pending[1] || {};
        var saved = current.javaInstalls || {};
        var installs = JAVA_MAJORS.map(function (major) {
          // Una ruta guardada (ya aprobada por KL-05) manda, como en Electron ('custom').
          var custom = String(saved[String(major)] || '').trim();
          if (custom) return { major: major, path: custom, valid: true, source: 'custom' };
          var rt = runtimes.filter(function (r) { return r.major === major; })[0];
          return {
            major: major,
            path: rt ? rt.home : '',
            valid: !!rt,
            source: rt ? (rt.source === 'Managed' ? 'managed' : 'detected') : 'none'
          };
        });
        // Mismo rango que saveResources (1..20, por defecto 6).
        var maxDownloads = Math.max(1, Math.min(Number(current.maxConcurrentDownloads) || 6, 20));
        return { ok: true, installs: installs, maxConcurrentDownloads: maxDownloads };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    // KL-05: la ruta se valida en el núcleo (`java -version`, release, plataforma) y, si no es de procedencia
    // confiable, el propio backend pide confirmación en un diálogo nativo. La interfaz no aprueba nada.
    setJavaPath: async function (payload) {
      try {
        var major = Number(payload && payload.major);
        var path = String((payload && payload.path) || '');
        return await invoke('k_java_set_path', { major: major, path: path });
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    // Selector de carpeta nativo, en el backend: si la carpeta es un Java válido, su binario queda aprobado
    // (como `settings-browse-java` de Electron). Después la interfaz llama a setJavaPath para guardarla.
    browseJava: async function () {
      try {
        return await invoke('k_java_browse');
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    detectJava: async function (major) {
      try {
        var rt = await invoke('k_java_detect', { major: Number(major) });
        return { ok: true, path: rt.home, valid: true, source: rt.source === 'Managed' ? 'managed' : 'detected' };
      } catch (e) {
        return { ok: false, error: errorText(e) };
      }
    },

    // Emite estados como 'settings-status' de Electron (evento de ventana que escucha base.js) y reenvía
    // las líneas de registro del núcleo durante la instalación.
    installJava: async function (major) {
      var notify = function (type, message) {
        window.dispatchEvent(new CustomEvent('kindyr-settings-status', { detail: { type: type, message: message } }));
      };
      var unlisten = null;
      try {
        notify('info', 'Instalando Java ' + major + '…');
        unlisten = await listen('core-event', function (event) {
          var p = event.payload;
          if (p && p.type === 'log' && (p.level === 'info' || p.level === 'warn') && p.message) {
            notify(p.level, String(p.message));
          }
        });
        var rt = await invoke('k_java_install', { major: Number(major) });
        notify('info', 'Java ' + major + ' instalado.');
        return { ok: true, path: rt.home };
      } catch (e) {
        notify('error', t('msg.javaInstallErrorMajor', { major }));
        return { ok: false, error: errorText(e) };
      } finally {
        if (typeof unlisten === 'function') unlisten();
      }
    }
  };

  window.kindyrAPI = window.kindyrAPI || {};
  window.kindyrAPI.microsoft = Object.assign(window.kindyrAPI.microsoft || {}, microsoft);
  window.kindyrAPI.skins = Object.assign(window.kindyrAPI.skins || {}, skins);
  window.kindyrAPI.settings = Object.assign(window.kindyrAPI.settings || {}, settings);
})();
