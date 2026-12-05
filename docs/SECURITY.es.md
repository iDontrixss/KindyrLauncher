# Política de seguridad

> English? See [SECURITY.md](SECURITY.md).

## Versiones compatibles

| Versión | Soporte de seguridad |
|---|---|
| Última beta (`0.3.x-beta.x`, Tauri) | ✅ Recibe correcciones |
| Anteriores (`0.2.x` y previas, Electron; `V1.x`) | ❌ Sin soporte, actualizar |

## Reportar una vulnerabilidad

**No abras un issue público** para vulnerabilidades. No publiques tokens, credenciales, datos personales ni pruebas de concepto que pongan en riesgo a otros usuarios.

Usa una de estas vías privadas:

1. **Avisos privados de GitHub**: <https://github.com/iDontrixss/KindyrLauncher/security/advisories/new>
2. **Email**: `KindyrSupport@gmail.com` con asunto `[SECURITY] breve descripción`

Incluye: impacto, versión afectada, pasos mínimos para reproducir y mitigación conocida si la hay. No incluyas datos de terceros.

## Qué esperar

- Confirmación de recepción en ~7 días.
- Si se confirma, el parche sale en la siguiente beta y se da crédito público al reportero (salvo que pida anonimato).
- Nunca te pediremos credenciales ni tokens por email.

## Modelo de seguridad

Lo que el diseño garantiza y se audita antes de cada release:

- La interfaz (WebView) nunca recibe tokens de acceso de Microsoft.
- Las credenciales guardadas van cifradas (DPAPI en Windows; AES-256-GCM con el llavero del sistema en Linux).
- El contenido de archivos ZIP no puede escribir fuera de su destino.
- La ventana no puede salir de la app ni abrir ventanas nuevas; los enlaces se abren en el navegador del sistema. Una Content Security Policy estricta bloquea scripts en línea y remotos.
- Las URL que se abren o descargan mediante comandos de Tauri se validan en el núcleo de Rust. Las descargas solo vienen de hosts permitidos por HTTPS, con comprobación de hash.
- Las actualizaciones solo se instalan si su firma minisign coincide con la clave pública incluida en la app.

Sobre tus datos personales, ver [Política de privacidad](legal/PRIVACY.md).
