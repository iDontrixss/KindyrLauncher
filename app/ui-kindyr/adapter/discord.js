// Adaptador de Discord Rich Presence: kindyrAPI.discord.* sobre los comandos k_discord_* (cmd_discord.rs).
// Sustituye los stubs de base.js (getState, setActivity) y envuelve setEnabled para aplicar o borrar la
// presencia al cambiar el ajuste. Estados del lanzador: 'starting' → 'playing' → 'idle' según launcher-status.
// Script clásico: sin módulos ni código en línea. Se carga después de instances.js y antes de zz-fallbacks.js.
(function () {
  'use strict';

  var T = window.__TAURI__;
  var api = window.kindyrAPI = window.kindyrAPI || {};
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var invoke = window.kindyrAdapterUtil.invoke;
  var fail = window.kindyrAdapterUtil.fail;

  var discord = api.discord = api.discord || {};

  // Estado para la pantalla de ajustes: { ok, enabled, connected, configured }.
  discord.getState = function () {
    return invoke('k_discord_state').catch(fail);
  };

  // Actividad: 'starting' | 'playing' | 'idle'. info = { instanceName, version, loader } (opcional).
  // Resuelve { ok, reason? }; si Discord no está abierto devuelve reason 'not-connected' sin error visible.
  discord.setActivity = function (state, info) {
    return invoke('k_discord_set_activity', { activity: String(state || 'idle'), info: info || null })
      .catch(fail);
  };

  // El ajuste lo guarda base.js (k_settings_save). Aquí se aplica al instante: al activar se muestra
  // la actividad en reposo y al desactivar se borra y se cierra la conexión.
  var baseSetEnabled = discord.setEnabled;
  discord.setEnabled = function (enabled) {
    var on = !!enabled;
    var saved = typeof baseSetEnabled === 'function'
      ? Promise.resolve(baseSetEnabled(on))
      : invoke('k_settings_save', { patch: { discordEnabled: on } }).then(function (s) {
          return { ok: true, enabled: s.discordEnabled !== false };
        }).catch(fail);
    return saved.then(function (result) {
      if (!result || result.ok === false) return result;
      var applied = on ? discord.setActivity('idle') : invoke('k_discord_clear').catch(fail);
      return applied.then(function () { return result; });
    });
  };

  // Seguir el lanzador: launcher-status llega con type 'starting' | 'progress' | 'data' | 'running' | 'close' | 'error'.
  // Solo se escucha; nunca lanza ni bloquea la interfaz.
  function followLauncher() {
    var listen = T.event && T.event.listen;
    if (!listen) return;
    listen('launcher-status', function (event) {
      var payload = (event && event.payload) || {};
      if (payload.type === 'starting') discord.setActivity('starting', {});
      else if (payload.type === 'running') discord.setActivity('playing', {});
      else if (payload.type === 'close' || payload.type === 'error') {
        // Con varias partidas, un cierre no apaga la presencia si aún queda alguna abierta.
        invoke('k_launcher_status').then(function (st) {
          discord.setActivity(st && st.running ? 'playing' : 'idle', {});
        }).catch(function () { discord.setActivity('idle'); });
      }
    }).catch(function () {});
  }

  followLauncher();

  // Presencia inicial en reposo (si el ajuste está activo y Discord está abierto).
  discord.getState().then(function (state) {
    if (state && state.ok && state.enabled) discord.setActivity('idle');
  });
})();
