# Kindyr Launcher: Política de Privacidad

**Versión:** 0.3 (beta) · **Fecha de entrada en vigor:** 16 de diciembre de 2026

La presente Política de Privacidad (la "Política") describe qué información almacena Kindyr Launcher ("Kindyr"), qué información reciben los servicios de terceros con los que se comunica y qué derechos asisten al Usuario. Complementa los Términos de Uso. Los términos definidos en estos últimos tienen el mismo significado en esta Política.

## 1. Resumen

1.1. Kindyr no opera servidores propios de telemetría ni analítica y no envía automáticamente información del Usuario a Kindyr ni a Loryq. La única excepción es la información que el Usuario decida enviar voluntariamente a Loryq, por ejemplo al solicitar soporte (cláusula 3.5).

1.2. La información que Kindyr almacena permanece en el equipo del Usuario.

1.3. Determinadas funciones requieren que Kindyr se comunique directamente con Servicios de Terceros, que reciben la información necesaria para cada función y la tratan conforme a sus propias políticas.

## 2. Responsable y contacto

2.1. Kindyr es desarrollado por Loryq, nombre del equipo de desarrolladores de Kindyr Launcher, con base en Uruguay. iDontrixss es el identificador público de uno de sus integrantes.

2.2. Las consultas sobre privacidad pueden dirigirse a KindyrSupport@gmail.com.

## 3. Información almacenada localmente

3.1. Toda la información que Kindyr persiste localmente se almacena en su carpeta de datos: `%APPDATA%\com.kindyr.launcher` en Windows y `~/.local/share/com.kindyr.launcher` en Linux (o la carpeta indicada por `XDG_DATA_HOME`). Si existe la carpeta de la versión anterior de Kindyr (`%APPDATA%\KindyrLauncher` en Windows), Kindyr la utiliza para detectar los datos de esa versión y escribe en ella el registro `bridge.log`.

3.2. La carpeta de datos contiene lo siguiente:

| Información | Archivo o carpeta | Detalle |
| --- | --- | --- |
| Ajustes y preferencias | `settings.json` (y su copia `settings.json.bak`) | Idioma, tema, tipo de cuenta, nombre de usuario offline, instalaciones de Java aprobadas, límite de descargas simultáneas, fondo personalizado (`background.<extensión>`), aceptación de los Términos (versión y fecha) y, si el Usuario la configura, la clave de CurseForge cifrada |
| Cuentas de Microsoft | `accounts.dat` | Cuentas y tokens de sesión, cifrados (cláusula 3.3). No contienen la contraseña de la cuenta |
| Clave de cifrado (solo Linux, sin llavero) | `.kindyr-keys/master.key` | Clave con la que se cifran las cuentas y la clave de CurseForge cuando el sistema no ofrece un llavero (cláusula 3.3) |
| Instancias | `instances/<id>/instance.json` (y su copia `instance.json.bak`) y el resto de archivos de cada instancia | Versión de Minecraft, loader, configuración y archivos de la instancia |
| Historial del actualizador | `update-history.json` | Versiones de Kindyr que se han ejecutado en el equipo |
| Historial de partidas | `stats/sessions.jsonl` | De cada partida: cuenta, inicio y fin, instancia, versión de Minecraft, loader, mods activos y los mundos y servidores en los que se jugó. Solo se guarda en el equipo del Usuario y puede borrarse eliminando el archivo |
| Caché y entorno de ejecución | `cache/`, `runtime/` | Archivos temporales y versiones de Java descargadas |
| Registros (logs) | `instances/<id>/launcher-logs/`, registros de Minecraft y `bridge.log` | Información técnica de diagnóstico (cláusula 3.5) |
| Copias apartadas | `*.corrupt-<marca de tiempo>` | Archivos dañados o ilegibles que Kindyr aparta sin borrarlos, para que puedan recuperarse a mano |

3.3. Cuentas. Kindyr no recibe ni almacena la contraseña de la cuenta de Microsoft. Los tokens se guardan cifrados:

- En Windows, con DPAPI, el mecanismo de protección de datos de la cuenta de usuario de Windows, por lo que solo pueden descifrarse en esa cuenta de Windows.
- En Linux, con AES-256-GCM. La clave de cifrado se guarda en el llavero del sistema (Secret Service, como GNOME Keyring o KWallet) con el nombre "KindyrLauncher". Si no hay un llavero disponible, la clave se guarda en el archivo `.kindyr-keys/master.key` de la carpeta de datos, accesible solo para el usuario del sistema; en ese caso, la protección depende únicamente de los permisos del sistema de archivos.

Si el archivo de cuentas está dañado o no puede descifrarse, Kindyr lo aparta sin borrarlo como `accounts.dat.corrupt-<marca de tiempo>`, inicia sin sesión online y permite seguir usando cuentas offline. La interfaz del launcher no tiene acceso a los tokens.

3.4. Clave de CurseForge. Si el Usuario configura su propia clave, se guarda cifrada dentro de `settings.json`, con el mismo mecanismo que los tokens de cuenta (cláusula 3.3). Si no la configura, Kindyr utiliza una clave incluida en la aplicación, almacenada de forma ofuscada, que se descifra solo en memoria cuando se necesita y no se escribe en el disco. La ofuscación no es una protección de secreto: el método es público en el código fuente, por lo que la clave incluida debe considerarse no secreta.

3.5. Registros. Según la operación realizada, los registros pueden incluir nombres de usuario, rutas locales, direcciones de servidores, argumentos de la JVM u otra información de diagnóstico. Se guardan en la carpeta `launcher-logs/` de cada instancia y en `bridge.log`, se almacenan únicamente en el equipo del Usuario y Kindyr no los envía automáticamente a Loryq. Si el Usuario decide remitirlos voluntariamente para recibir soporte, Loryq podrá tratarlos con el único fin de responder la consulta, los conservará solo durante el tiempo necesario para ello y los eliminará a solicitud del Usuario enviada a KindyrSupport@gmail.com. Se recomienda eliminar los datos personales de los registros antes de compartirlos.

## 4. Servicios de Terceros

4.1. Según las funciones utilizadas, Kindyr se comunica directamente con los servicios de la tabla. La biblioteca de previsualización de skins va incluida en Kindyr y no requiere conexión externa.

| Servicio o proveedor | Función | Información que puede intervenir |
| --- | --- | --- |
| Microsoft, Xbox y Minecraft | Inicio de sesión, autenticación, perfiles, versiones y skins | Tokens de autenticación e información de cuenta, perfil o skins necesaria para la operación |
| Mojang | Recursos del juego y búsqueda de perfiles por nombre | Información que identifica los recursos solicitados; el nombre de usuario buscado |
| Modrinth | Búsqueda, obtención y descarga de contenido; identificación de mods instalados | Términos de búsqueda, identificadores de contenido e información de la solicitud; para identificar mods, el hash SHA-512 de los archivos locales |
| CurseForge | Búsqueda, obtención y descarga de contenido | Términos de búsqueda, identificadores de contenido e información de la solicitud; la clave de API se envía solo a la API de CurseForge |
| Adoptium y el host de descarga que indique su respuesta | Distribuciones de Java | Versión de Java, arquitectura y sistema operativo |
| Fabric, Quilt, Forge y NeoForge | Repositorios de loaders | Información necesaria para obtener versiones y archivos de loaders |
| GitHub | Comprobación y descarga de actualizaciones, también la comprobación manual desde Ajustes | Solicitudes de actualización e información que identifica la versión o los archivos solicitados |
| Hosts de librerías y archivos indicados por los metadatos de versión o de loader, y por los modpacks `.mrpack` | Descarga de librerías y archivos de modpacks | Identificador del archivo solicitado |
| mc-heads.net | Avatares, vista previa y descarga de skins | Identificador (UUID) de la cuenta, incluido en la dirección de la solicitud |
| Sitios web que elige el autor de un proyecto | Imágenes de las descripciones de proyectos de Modrinth y CurseForge (cláusula 6.5 de los Términos) | La información técnica de la conexión (cláusula 4.2) |
| Discord | Presencia (opcional, activada por defecto y configurable en Ajustes) | Que el Usuario utiliza Kindyr y a qué juega; se comunica de forma local con el cliente de Discord, que puede mostrarlo en el perfil del Usuario según la configuración de privacidad de su cuenta, y Discord lo trata conforme a sus propias políticas |

4.2. Estos servicios reciben la información técnica habitual de una conexión de red, como la dirección IP y el agente de usuario. Según la función utilizada, pueden recibir además consultas de búsqueda, identificadores del contenido solicitado, tokens de autenticación, datos de cuenta o perfil, datos de skins u otra información necesaria para la operación solicitada.

4.3. Kindyr no envía esta información a servidores propios. Cada servicio la recibe directamente desde el launcher y la trata conforme a sus propios términos y políticas de privacidad, cuya lectura se recomienda.

4.4. Cuando el Usuario ingresa a un servidor de Minecraft, dicho servidor recibe su nombre de usuario y su dirección IP, y los mods instalados pueden establecer conexiones propias. Estas circunstancias escapan al control de Kindyr.

4.5. Kindyr consulta automáticamente a GitHub al iniciarse y cada 30 minutos para comprobar si hay actualizaciones, por lo que GitHub puede conocer la dirección IP del Usuario en esas consultas. La descarga de cada actualización requiere la confirmación del Usuario. La instalación de una actualización descargada se aplica al cerrar Kindyr, conforme a la cláusula 10.3 de los Términos de Uso.

4.6. El sitio web https://kindyrlauncher.pages.dev/ se aloja en Cloudflare Pages, que puede registrar visitas según su propia política. El sitio detecta el idioma y la región de quien lo visita a partir de la configuración de su navegador (idioma preferido y zona horaria), en el propio navegador del visitante y sin seguimiento propio, para mostrarse automáticamente en su idioma, y carga tipografías desde Google Fonts, por lo que Google puede conocer la dirección IP del visitante.

4.7. Los Servicios de Terceros pueden tratar la información en servidores ubicados fuera de Uruguay. Las comunicaciones con ellos se establecen directamente desde el equipo del Usuario y Loryq no opera servidores propios para ese fin; cada servicio las trata conforme a sus propias políticas.

## 5. Finalidad del tratamiento

5.1. La información almacenada localmente se utiliza exclusivamente para el funcionamiento de Kindyr: iniciar sesión, administrar instancias, descargar contenido y recordar la configuración.

5.2. Loryq no utiliza la información con fines publicitarios ni de elaboración de perfiles, y no la vende ni la comparte.

## 6. Menores

6.1. Kindyr no está dirigido a menores de 13 años y Loryq no recopila a sabiendas información de ellos en servidores propios. Cuando se utilizan funciones que implican comunicaciones con Servicios de Terceros, estos pueden tratar información conforme a sus propias políticas.

6.2. Las personas menores de 18 años deben utilizar Kindyr con la autorización de su madre, padre o tutor, conforme a los Términos de Uso.

## 7. Derechos del Usuario y eliminación de datos

7.1. Dado que Loryq no recibe la información del Usuario en servidores propios, este conserva el control directo de sus datos desde su equipo:

- Las cuentas pueden eliminarse desde el launcher.
- La desinstalación de Kindyr no elimina automáticamente los datos del Usuario, a fin de evitar la pérdida de instancias. Para eliminarlos por completo, deberá cerrarse la aplicación y borrarse la carpeta de datos indicada en la cláusula 3.1 y, si existe, la carpeta de la versión anterior (`%APPDATA%\KindyrLauncher`). Los tokens de cuenta están en `accounts.dat`, dentro de esa carpeta, por lo que su eliminación también los elimina. En Windows, Kindyr no guarda una clave propia en el almacén de credenciales: DPAPI usa la clave de la cuenta de usuario, que gestiona el sistema operativo. En Linux, la clave de cifrado puede permanecer en el llavero del sistema con el nombre "KindyrLauncher", sin los datos cifrados, y puede borrarse desde el gestor de llaveros.
- Respecto de la información en poder de Servicios de Terceros, los derechos deberán ejercerse directamente ante ellos, sin perjuicio de las solicitudes relativas a la información de cuyo tratamiento sea responsable Loryq (cláusula 7.3).

7.2. En Uruguay, la Ley N.º 18.331 de Protección de Datos Personales reconoce los derechos de acceso, rectificación, actualización, inclusión y supresión, sin perjuicio del derecho a acudir ante la Unidad Reguladora y de Control de Datos Personales (URCDP). Los usuarios residentes en la Unión Europea o en otras jurisdicciones pueden contar con derechos equivalentes.

7.3. Cualquier consulta sobre el ejercicio de estos derechos, incluida la eliminación de la información enviada voluntariamente a soporte, podrá dirigirse a KindyrSupport@gmail.com.

## 8. Seguridad

8.1. Los tokens de cuenta se guardan cifrados, conforme a la cláusula 3.3, y no se exponen a la interfaz del launcher.

8.2. Ningún software es infalible. Se recomienda mantener el equipo actualizado, no compartir los archivos de configuración e informar cualquier problema de seguridad conforme a los Términos de Uso. Si Loryq tuviera conocimiento de una vulneración de seguridad que afecte datos personales, la gestionará y efectuará las notificaciones que correspondan conforme a la normativa aplicable.

## 9. Modificaciones

9.1. Loryq podrá actualizar esta Política. La nueva versión se publicará en el repositorio oficial y, cuando el cambio sea sustancial, por ejemplo si Kindyr comenzara a recopilar información en servidores propios, se comunicará, además, en el sitio web y, siempre que sea técnicamente posible, dentro de la aplicación, con una antelación mínima de 15 días a su entrada en vigor.

## 10. Aceptación

10.1. La presente Política constituye un aviso informativo sobre el tratamiento de datos. La aceptación de los Términos de Uso no equivale por sí sola al consentimiento para tratamientos que requieran un consentimiento específico.

**Kindyr Launcher** · Loryq (iDontrixss) · Uruguay · Versión beta 0.3
