// Splash de Kindyr (Tauri): logo de respaldo y mensajes rotativos. Script clásico, sin código en línea
// (la CSP de la aplicación no permite scripts inline). La versión la pone el proceso principal.
(function () {
  'use strict';

  var logo = document.getElementById('splash-logo');
  var fallback = document.getElementById('splash-logo-fallback');
  if (logo && fallback) {
    logo.addEventListener('error', function () {
      logo.style.display = 'none';
      fallback.classList.add('show');
    });
  }

  var messages = ['Cargando interfaz...', 'Preparando instancias...', 'Comprobando ajustes...', 'Casi listo...'];
  var index = 0;
  var statusEl = document.getElementById('splash-status');
  if (!statusEl) return;
  setInterval(function () {
    statusEl.classList.add('fade');
    setTimeout(function () {
      index = (index + 1) % messages.length;
      statusEl.textContent = messages[index];
      statusEl.classList.remove('fade');
    }, 180);
  }, 1150);
})();
