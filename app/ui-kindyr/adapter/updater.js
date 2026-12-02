// Adaptador Tauri del namespace `updater` de window.kindyrAPI. Carga después de base.js y añade el historial
// de versiones publicadas. La reversión, la bajada de versión y el simulacro de crash ya no existen en la interfaz.
// Los métodos reales de base.js (getVersion, checkForUpdates, installUpdate, etc.) no se tocan.
// Script clásico: sin módulos ni atributos en línea. Mismas formas de retorno que Kindyr.
(function () {
  'use strict';

  var api = window.kindyrAPI = window.kindyrAPI || {};
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var invoke = window.kindyrAdapterUtil.invoke;
  var fail = window.kindyrAdapterUtil.fail;

  api.updater = Object.assign(api.updater || {}, {
    // { ok, current, versions: [{ tag, version, name, prerelease, published_at, url, assets }] } o { ok:false, error }
    getPreviousVersions: function () {
      return invoke('k_updater_previous_versions').catch(fail);
    }
  });
})();
