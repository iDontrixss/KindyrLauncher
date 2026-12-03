// Último adaptador: solo el shim de electronAPI que aún consulta el renderer. Los métodos de window.kindyrAPI
// ya están todos definidos por los adaptadores anteriores (verificado: cada uso de la interfaz tiene implementación).
// Script clásico, sin módulos ni código en línea.
(function () {
  'use strict';

  // electronAPI solo lo usaba la ventana de confirmación de actualización (no se porta).
  window.electronAPI = window.electronAPI || { updateConfirm: function () {} };
})();
