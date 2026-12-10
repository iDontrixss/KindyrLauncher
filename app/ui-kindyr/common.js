// Kindyr Launcher - Copyright (C) 2026 iDontrixss
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// SPDX-License-Identifier: GPL-3.0-or-later

let selectedVersion = '1.21.4'
let selectedInstance = 'vanilla-1.21.4'
const JAVA_MAJORS_UI = [25, 21, 17, 8]
// Tema por defecto: el mismo al arrancar y en "Restaurar" (ajustes.js).
const DEFAULT_THEME = 'midnight'

const I18N = {
  es: {
    'background.videoUnsupported': 'No se puede reproducir el vídeo de fondo. Se usa el fondo por defecto; en Linux puede faltar un códec de GStreamer.',
    'settings.kicker': 'CENTRO DE CONTROL',
    'settings.title': 'Ajustes',
    'settings.subtitle': 'Personaliza el launcher y los valores predeterminados.',
    'settings.reset': 'Restaurar',
    'settings.save': 'Guardar',
    'settings.tab.personalization': 'Personalización',
    'settings.tab.general': 'General',
    'settings.tab.resources': 'Recursos',
    'settings.language': 'Idioma',
    'settings.theme': 'Tema',
    'settings.theme.dark': 'Oscuro',
    'settings.theme.light': 'Claro',
    'settings.theme.kindyr': 'Kindyr',
    'settings.theme.midnight': 'Midnight',
    'settings.theme.navy': 'Navy',
    'settings.theme.azure': 'Azure',
    'settings.theme.forest': 'Forest',
    'settings.theme.crimson': 'Crimson',
    'settings.theme.ember': 'Ember',
    'settings.theme.grape': 'Grape',
    'settings.theme.steel': 'Steel',
    'settings.background': 'Fondo personalizado',
    'settings.background.desc': 'Imagen de fondo del área principal del launcher.',
    'settings.background.pick': 'Elegir imagen',
    'settings.background.clear': 'Quitar fondo',
    'settings.background.processing': 'Procesando fondo...',
'settings.background.applied': 'Fondo aplicado',
'settings.background.error': 'Error al aplicar el fondo',
    'settings.defaults.ram': 'RAM predeterminada',
    'settings.defaults.ram.desc': 'Se usa al abrir Minecraft si no cambias la memoria manualmente.',
    'settings.ram.min': 'Mínima',
    'settings.ram.max': 'Máxima',
    'settings.javaArgs': 'Opciones extra de Java',
    'settings.javaArgs.desc': 'Opciones extra para Java al abrir Minecraft. Sepáralas con espacios.',
    'settings.java.title': 'Instalaciones de Java',
    'settings.java.desc': 'Ruta de Java para cada versión. Si la dejas vacía, el launcher descarga Java solo al jugar.',
    'settings.dataRoot': 'Carpeta de datos',
    'settings.dataRoot.desc': 'Instancias, Java descargado y archivos del launcher.',
    'settings.storage': 'Espacio ocupado',
    'settings.storage.total': 'Total',
    'settings.storage.instances': 'Instancias',
    'settings.storage.runtime': 'Java',
    'settings.storage.cache': 'Archivos temporales',
    'settings.storage.refresh': 'Actualizar',
    'settings.downloads': 'Descargas',
    'settings.downloads.max': 'Descargas simultáneas',
    'settings.downloads.max.desc': 'Cuántos archivos puede descargar el launcher a la vez.',
    'settings.cache.title': 'Archivos temporales del launcher',
    'settings.cache.desc': 'Borra datos guardados temporalmente y descargas de Java que ya no se usan.',
    'settings.cache.purge': 'Borrar archivos temporales',
    'settings.prepare.title': 'Preparar instancias',
    'settings.tab.game': 'Juego',
    'settings.tab.java': 'Java y memoria',
    'settings.tab.downloads': 'Descargas',
    'settings.tab.appearance': 'Apariencia',
    'settings.tab.advanced': 'Avanzado',
    'settings.onGameLaunch.title': 'Al abrir el juego',
    'settings.onGameLaunch.desc': 'Qué hace el launcher mientras juegas.',
    'settings.onGameLaunch.keep': 'Mantener abierto',
    'settings.onGameLaunch.minimize': 'Minimizar',
    'settings.onGameLaunch.hide': 'Ocultar hasta cerrar el juego',
    'settings.gpu.title': 'Tarjeta gráfica (GPU)',
    'settings.gpu.desc': 'Con qué GPU se abre Minecraft en todas las instancias. Cada instancia puede elegir la suya. Solo se nota en equipos con dos GPU.',
    'settings.gpu.auto': 'Automática',
    'settings.gpu.high': 'Alto rendimiento (dedicada)',
    'settings.gpu.low': 'Ahorro de energía (integrada)',
    'settings.gpu.detected': 'Detectadas: {names}',
    'instance.settings.gpuDesc': 'Con qué GPU se abre esta instancia.',
    'instance.settings.gpuGlobal': 'Usar la de Ajustes ({value})',
    'settings.game.resolution.title': 'Resolución de la ventana',
    'settings.game.resolution.desc': 'Tamaño con el que se abre Minecraft. Automática deja que decida el juego. Si una instancia tiene su propia resolución, esa manda.',
    'settings.game.resolution.auto': 'Automática',
    'settings.game.resolution.width': 'Ancho',
    'settings.game.resolution.height': 'Alto',
    'skins.searchInvalid': 'El nombre debe tener de 3 a 16 caracteres: letras, números o guion bajo.',
    'skins.searchFailed': 'No se pudo buscar el usuario ahora. Revisa tu conexión e inténtalo de nuevo.',
    'skins.invalidImage': 'El archivo no es una imagen PNG válida.',
    'settings.ram.invalid': 'Valor no válido: usa de 512 a 32768 MB (por ejemplo 2048 o 4G).',
    'settings.ram.minGtMax': 'La mínima no puede ser mayor que la máxima.',
    'settings.game.resolution.error': 'Pon ancho y alto a la vez (ancho de 320 a 7680, alto de 240 a 4320), o deja los dos vacíos para automática.',
    'settings.game.fullscreen.title': 'Pantalla completa',
    'settings.game.fullscreen.desc': 'Abre Minecraft a pantalla completa en lugar de en una ventana.',
    'settings.baseDeps.title': 'Fabric API y QSL automáticos',
    'settings.baseDeps.desc': 'Al crear una instancia de Fabric o Quilt, instala Fabric API (o QSL en Quilt). Así funcionan la mayoría de mods sin buscarlos a mano.',
    'instance.playAlso': 'Jugar también',
    'instance.openAnotherWindow': 'Abrir otra ventana',
    'instance.closeMinecraft': 'Cerrar Minecraft',
    'instance.closeMinecraftN': 'Cerrar Minecraft ({n})',
    'instance.inGame': 'En juego',
    'instance.inGameN': 'En juego ×{n}',
    'status.playingMany': 'Jugando: {n} partidas',
    'status.orphansNote': 'Partidas abiertas de una sesión anterior: {n}.',
    'status.orphanPlaying': 'En juego (sesión anterior del launcher)',
    'msg.orphansCloseAllConfirm': 'Hay {n} partidas de Minecraft abiertas desde una sesión anterior del launcher. ¿Cerrarlas todas ahora? Se perderán los cambios no guardados en el juego.',
    'settings.multiGame.title': 'Permitir varias partidas a la vez',
    'settings.multiGame.desc': 'Abre más de un Minecraft al mismo tiempo. Con la misma cuenta no puedes entrar dos veces al mismo servidor.',
    'settings.downloads.restart': 'Se aplica al reiniciar el launcher.',
    'settings.prepare.desc': 'Descarga Java y Minecraft al crear o instalar. El primer inicio será instantáneo. Usa más espacio y red.',
    'settings.prepare.on': 'Activado',
    'settings.prepare.off': 'Desactivado',
    'settings.prepare.preparing': 'Preparando {name}…',
    'settings.prepare.prepared': 'Instancia lista: {name}',
    'settings.prepare.failed': 'No se pudo preparar {name}',
    'settings.discord.title': 'Estado en Discord',
    'settings.discord.desc': 'Muestra en tu perfil de Discord que estás usando Kindyr Launcher y a qué estás jugando. Solo se ve mientras tengas Discord abierto.',
    'settings.discord.enabled': 'Activado',
    'settings.discord.disabled': 'Desactivado',
    'settings.discord.on': 'Mostrando estado en Discord',
    'settings.discord.off': 'No se muestra nada en Discord',
    'settings.discord.connected': 'Conectado a Discord',
    'settings.discord.notConnected': 'Sin conexión con Discord (¿está abierto?)',
    'settings.discord.unconfigured': 'Falta configurar el Client ID',
    'instance.preparing': 'Preparando…',
    'instance.ready': 'Lista',
    'nav.home': 'Inicio',
    'nav.instances': 'Instancias',
    'nav.discover': 'Descubrir',
    'nav.skins': 'Skins',
    'nav.settings': 'Ajustes',
    'home.recent': 'Instancias recientes',
    'home.allInstances': 'Ver todas las instancias',
    'home.recommended': 'Recomendado',
    'home.status': 'Estado',
    'home.ready': 'Listo',
    'home.quickActions': 'Acciones rápidas',
    'home.recentLabel': 'Recientes',
    'home.instanceUnit': 'instancia',
    'home.instancesUnit': 'instancias',
    'home.accountStatus': 'Cuenta: {name}',
    'home.action.new': 'Nueva instancia',
    'home.action.new.desc': 'Crea un perfil desde cero',
    'home.action.discover': 'Explorar contenido',
    'home.action.discover.desc': 'Busca mods y modpacks',
    'home.action.skins': 'Cambiar skin',
    'home.action.skins.desc': 'Gestiona tu apariencia',
    'home.action.settings': 'Ajustar launcher',
    'home.action.settings.desc': 'Java, memoria y apariencia',
    'home.action.import.desc': 'Desde un archivo o desde otro launcher',
    'instance.exportMrpack': 'Exportar como .mrpack',
    'instance.settings.open': 'Ajustes de la instancia',
    'instance.settings.tab.general': 'General',
    'instance.settings.tab.installation': 'Instalación',
    'instance.settings.tab.java': 'Java',
    'instance.settings.icon': 'Ícono',
    'instance.settings.duplicate': 'Duplicar instancia',
    'instance.settings.duplicateDesc': 'Crea una copia con sus mods, configs y mundos.',
    'instance.settings.duplicateBtn': 'Duplicar',
    'instance.settings.duplicateOk': 'Instancia duplicada: {name}',
    'instance.settings.updateChannel': 'Canal de updates',
    'instance.settings.updateChannelReleaseDesc': 'Solo versiones release.',
    'instance.settings.updateChannelBetaDesc': 'Versiones release y beta.',
    'instance.settings.updateChannelAlphaDesc': 'Versiones release, beta y alpha.',
    'instance.settings.delete': 'Eliminar instancia',
    'instance.settings.deleteDesc': 'Borra la instancia con sus mundos, configs y contenido. No se puede deshacer.',
    'instance.settings.deletePlaceholder': 'Escribe el nombre de la instalación',
    'instance.settings.deleteBtn': 'Eliminar',
    'instance.settings.current': 'Instalación actual',
    'instance.settings.changeVersion': 'Cambiar versión',
    'instance.settings.changeVersionDesc': 'Se reinstala el perfil al jugar. Tus mundos y configs se conservan.',
    'instance.settings.applyVersion': 'Aplicar y reinstalar',
    'instance.settings.versionApplied': 'Versión actualizada. Se reinstalará al jugar.',
    'instance.settings.modpack': 'Modpack vinculado',
    'instance.settings.unlinkModpack': 'Desvincular',
    'instance.settings.unlinked': 'Modpack desvinculado.',
    'instance.settings.repair': 'Reparar instalación',
    'instance.settings.repairDesc': 'Borra el perfil generado y lo vuelve a instalar. Tus mundos y configs se conservan.',
    'instance.settings.repairBtn': 'Reparar',
    'instance.settings.repaired': 'Perfil borrado. Se reinstalará al jugar.',
    'instance.settings.memory': 'Memoria (RAM)',
    'instance.settings.memoryDesc': 'Déjala vacía para usar la de Ajustes.',
    'instance.settings.memoryError': 'Memoria no válida: usa números entre 512 y 32768, y el mínimo debe ser menor que el máximo.',
    'instance.settings.javaHome': 'Java de esta instancia',
    'instance.settings.javaHomeDesc': 'Déjala vacía para elegirla automáticamente según la versión.',
    'instance.settings.jvmArgs': 'Opciones extra de Java',
    'instance.settings.jvmArgsDesc': 'Déjalas vacías para usar las de Ajustes. Sepáralas con espacios.',
    'instance.settings.saveJava': 'Guardar Java',
    'instance.settings.saved': 'Ajustes guardados.',
'instance.exporting': 'Exportando modpack...',
'instance.exportSuccess': 'Exportado: {name}',
'instance.exportError': 'Error al exportar',
'instance.showMore': 'Ver más',
'instance.showLess': 'Ver menos',
    'home.subtitle': 'Elige una instalación reciente para gestionarla, instalar mods y jugar.',
    'home.empty': 'Todavía no hay instalaciones recientes. Elige una en Instancias o pulsa Jugar.',
    'java.installRecommended': 'Instalar recomendado',
    'java.detect': 'Detectar',
    'java.browse': 'Examinar',
    'java.location': 'Java {major} location',
    'discover.title': 'Descubrir',
    'discover.subtitle': 'Explora proyectos reales publicados en Modrinth.',
    'discover.api.live': 'EN VIVO',
    'discover.filters': 'Filtros',
    'discover.reset': 'Restablecer',
    'discover.projectType': 'Tipo de proyecto',
    'discover.contentType': 'Tipo de contenido',
    'discover.minecraftVersion': 'Versión de Minecraft',
    'discover.anyVersion': 'Todas las versiones',
    'discover.loader': 'Loader',
    'discover.modLoaders': 'Cargadores de mods',
    'discover.categories': 'Categorías',
    'discover.info': 'Información',
    'project.tab.description': 'Descripción',
    'project.tab.versions': 'Versiones',
    'project.tab.gallery': 'Galería',
    'project.loadingDetails': 'Cargando detalle...',
    'project.detailsFailed': 'No se pudo cargar el detalle.',
    'project.noDescription': 'Este proyecto no tiene descripción.',
    'project.noVersions': 'Sin versiones.',
    'project.noGallery': 'Sin imágenes.',
    'project.close': 'Cerrar detalle',
    'project.col.status': 'Estado',
    'project.versionType.release': 'Release',
    'project.versionType.beta': 'Beta',
    'project.versionType.alpha': 'Alpha',
    'project.info.creator': 'Creador',
    'project.info.license': 'Licencia',
    'project.info.clientSide': 'Lado cliente',
    'project.info.serverSide': 'Lado servidor',
    'project.info.gameVersions': 'Versiones de juego',
    'project.info.compatibility': 'Compatibilidad',
    'project.info.tags': 'Tags',
    'project.info.creators': 'Creadores',
    'project.role.owner': 'Propietario',
    'project.role.admin': 'Administrador',
    'project.role.moderator': 'Moderador',
    'project.role.member': 'Miembro',
    'project.role.author': 'Autor',
    'project.info.published': 'Publicado',
    'project.info.updated': 'Actualizado',
    'project.info.links': 'Enlaces',
    'project.info.required': 'Requerido',
    'project.info.optional': 'Opcional',
    'project.info.unsupported': 'No soportado',
    'project.link.discord': 'Discord',
    'project.link.source': 'Código',
    'project.link.issues': 'Problemas',
    'project.link.wiki': 'Wiki',
    'project.link.website': 'Sitio',
    'cat.adventure': 'Aventura',
    'cat.adventure-and-rpg': 'Aventura y RPG',
    'cat.adventure-rpg': 'Aventura y RPG',
    'cat.animated': 'Animados',
    'cat.admin-tools': 'Administración',
    'cat.anti-griefing-tools': 'Anti-griefing',
    'cat.atmosphere': 'Atmósfera',
    'cat.audio': 'Audio',
    'cat.technology-automation': 'Automatización',
    'cat.blocks': 'Bloques',
    'cat.bug-fixes': 'Corrección de errores',
    'cat.cartoon': 'Caricaturescos',
    'cat.challenging': 'Desafiante',
    'cat.chat-related': 'Chat',
    'cat.colored-lighting': 'Iluminación de colores',
    'cat.combat': 'Combate',
    'cat.combat-pvp': 'Combate / PvP',
    'cat.cosmetic': 'Cosméticos',
    'cat.creativemode': 'Modo creativo',
    'cat.cursed': 'Malditos',
    'cat.decoration': 'Decoración',
    'cat.developer-tools': 'Desarrollo',
    'cat.economy': 'Economía',
    'cat.education': 'Educación',
    'cat.technology-energy': 'Energía',
    'cat.entities': 'Entidades',
    'cat.environment': 'Ambiente',
    'cat.equipment': 'Equipamiento',
    'cat.expert': 'Experto',
    'cat.exploration': 'Exploración',
    'cat.extra-large': 'Extragrandes',
    'cat.fantasy': 'Fantasía',
    'cat.technology-farming': 'Agricultura',
    'cat.fixes': 'Correcciones',
    'cat.foliage': 'Vegetación',
    'cat.font-packs': 'Fuentes',
    'cat.fonts': 'Fuentes',
    'cat.food': 'Comida',
    'cat.mc-food': 'Comida',
    'cat.fun': 'Diversión',
    'cat.game-mechanics': 'Mecánicas de juego',
    'cat.general': 'Generales',
    'cat.technology-genetics': 'Genética',
    'cat.gui': 'Interfaz',
    'cat.high': 'Alto',
    'cat.horror': 'Terror',
    'cat.informational': 'Información',
    'cat.items': 'Objetos',
    'cat.library': 'Librerías',
    'cat.library-api': 'API y librerías',
    'cat.lightweight': 'Ligeros',
    'cat.locale': 'Idiomas',
    'cat.low': 'Bajo',
    'cat.magic': 'Magia',
    'cat.management': 'Gestión',
    'cat.map-based': 'Basados en mapas',
    'cat.map-information': 'Mapas e información',
    'cat.mc-miscellaneous': 'Misceláneos',
    'cat.mechanics': 'Mecánicas',
    'cat.medieval': 'Medievales',
    'cat.medium': 'Medio',
    'cat.mini-game': 'Minijuegos',
    'cat.minigame': 'Minijuegos',
    'cat.miscellaneous': 'Misceláneos',
    'cat.mod-support': 'Compatibles con mods',
    'cat.modern': 'Modernos',
    'cat.models': 'Modelos',
    'cat.modded': 'Para mods',
    'cat.multiplayer': 'Multijugador',
    'cat.optimization': 'Optimización',
    'cat.photo-realistic': 'Fotorrealistas',
    'cat.technology-player-transport': 'Transporte de jugadores',
    'cat.technology-processing': 'Procesamiento',
    'cat.quests': 'Misiones',
    'cat.realistic': 'Realistas',
    'cat.reflections': 'Reflejos',
    'cat.role-playing': 'Rol',
    'cat.sci-fi': 'Ciencia ficción',
    'cat.screenshot': 'Capturas',
    'cat.semi-realistic': 'Semirrealistas',
    'cat.server-utility': 'Utilidades de servidor',
    'cat.shadows': 'Sombras',
    'cat.simplistic': 'Simples',
    'cat.small-light': 'Pequeños / Ligeros',
    'cat.social': 'Social',
    'cat.storage': 'Almacenamiento',
    'cat.tech': 'Tecnología',
    'cat.technology': 'Tecnología',
    'cat.teleportation': 'Teletransporte',
    'cat.themed': 'Temáticos',
    'cat.traditional': 'Tradicionales',
    'cat.transportation': 'Transporte',
    'cat.technology-item-fluid-energy-transport': 'Transporte de objetos, fluidos y energía',
    'cat.tweaks': 'Ajustes',
    'cat.twitch-integration': 'Integración con Twitch',
    'cat.utility': 'Utilidades',
    'cat.utility-qol': 'Utilidad y calidad de vida',
    'cat.vanilla-like': 'Tipo vainilla',
    'cat.website-administration': 'Administración web',
    'cat.world-biomes': 'Biomas',
    'cat.world-dimensions': 'Dimensiones',
    'cat.world-editing-and-management': 'Edición de mundos',
    'cat.world-generators': 'Generadores de mundos',
    'cat.world-ores-resources': 'Minerales y recursos',
    'cat.world-structures': 'Estructuras',
    'cat.world-gen': 'Generación de mundos',
    'cat.worldgen': 'Generación de mundos',
    'discover.anyLoader': 'Cualquier loader',
    'discover.autoLoader': 'Automático compatible',
    'discover.sortBy': 'Ordenar por',
    'discover.pageSize': 'Resultados por página',
    'discover.source.live': 'Datos en vivo',
    'discover.context.label': 'Instalación directa',
    'discover.context.note': 'Cada instalación irá directamente a esta instancia, sin menús intermedios.',
    'discover.context.back': 'Volver a la instancia',
    'discover.installDirect': 'Instalar aquí',
    'discover.installingDirect': 'Instalando...',
    'discover.queued': 'En cola',
    'discover.dep.one': '+{n} dependencia',
    'discover.dep.few': '+{n} dependencias',
    'discover.dep.other': '+{n} dependencias',
    'discover.skipped.one': '{n} omitida (sin versión compatible)',
    'discover.skipped.few': '{n} omitidas (sin versión compatible)',
    'discover.skipped.other': '{n} omitidas (sin versión compatible)',
    'discover.present.one': '{n} ya instalada',
    'discover.present.few': '{n} ya instaladas',
    'discover.present.other': '{n} ya instaladas',
    'status.installingMods.one': 'Instalando {count} mod',
    'status.installingMods.few': 'Instalando {count} mods',
    'status.installingMods.other': 'Instalando {count} mods',
    'status.installingItems.one': 'Instalando {count} elemento',
    'status.installingItems.few': 'Instalando {count} elementos',
    'status.installingItems.other': 'Instalando {count} elementos',
    'discover.installDirectError': 'No se pudo instalar el proyecto en esta instancia.',
    'discover.installedDirect': 'Instalación completada',
    'discover.installedDirectMessage': '{project} ({version}) se instaló en {instance}.',
    'discover.installed': 'Instalado',
    'curseforge.noDistribution': 'Este proyecto no se puede descargar desde el launcher: su autor solo permite verlo en la web o en la app de CurseForge. Descárgalo a mano y usa "Subir archivo" en el Centro de control.',
    'curseforge.webOnly': 'Solo web',
    'curseforge.openSite': 'Abrir en CurseForge',
    'compat.installAnyway': 'Instalar igual',
    'compat.forceTag': 'Solo otras versiones',
    'compat.warnTitle': 'Instalar sin compatibilidad directa',
    'compat.warnMessage': '“{title}” solo es compatible hasta {packVersions} y tu instalación usa {instanceVersion}. Se instalará la versión más reciente ({packVersion}), que puede fallar o tener errores visuales.',
    'compat.confirmAnyway': 'Instalar de todos modos',
    'twin.title': 'Instalar desde Modrinth',
    'twin.message': '“{title}” bloqueó las descargas por API en CurseForge, pero {author} lo publica en Modrinth como “{twin}”. ¿Instalar la versión de Modrinth en tu instancia?',
    'twin.confirm': 'Instalar desde Modrinth',
    'twin.finding': 'Buscando en Modrinth...',
    'twin.findButton': 'Buscar en Modrinth',
    'twin.fromModrinth': 'Se instalará desde Modrinth (mismo proyecto, mismo autor, verificado).',
    'discover.search': 'Buscar en Modrinth...',
    'discover.version': 'Versión, ej: 1.21.4',
    'discover.relevance': 'Relevancia',
    'discover.downloads': 'Descargas',
    'discover.followers': 'Seguidores',
    'discover.updated': 'Actualizados',
    'discover.newest': 'Nuevos',
    'discover.search.btn': 'Buscar',
    'discover.ready': 'Listo para buscar mods y contenido.',
    'discover.loading': 'Buscando en Modrinth...',
    'discover.error': 'Error en Modrinth',
    'discover.prev': 'Anterior',
    'discover.next': 'Siguiente',
    'discover.type.all': 'Todo',
    'discover.type.mod': 'Mods',
    'discover.type.modpack': 'Modpacks',
    'discover.type.resourcepack': 'Paquetes de recursos',
    'discover.type.shader': 'Shaders',
    'discover.type.datapack': 'Datapacks',
    'discover.type.plugin': 'Plugins',
    'discover.type.modSingle': 'Mod',
    'discover.type.modpackSingle': 'Modpack',
    'discover.type.resourcepackSingle': 'Paquete de recursos',
    'discover.type.shaderSingle': 'Shader',
    'discover.project': 'Proyecto',
    'discover.by': 'por {author}',
    'discover.install': 'Instalar',
    'discover.view': 'Ver',
    'instances.title': 'Instancias',
    'instances.subtitle': 'Elige un perfil de juego para usar.',
    'instances.summary.total': 'Total',
    'instances.summary.modded': 'Con loader',
    'instances.summary.visible': 'Visibles',
    'instances.library.label': 'Biblioteca',
    'instances.library.title': 'Tus instalaciones',
    'instances.empty': 'Todavía no hay instalaciones. Crea una para empezar.',
    'instances.search': 'Buscar instancia...',
    'instances.add': 'Añadir instalación',
    'instances.import': 'Importar modpack',
    'instances.importDesc': 'Sube un archivo o trae instalaciones de otro launcher',
    'instances.uploadFile': 'Subir archivo',
'instances.importing': 'Importando...',
'instances.importSuccess': 'Modpack importado: {name}',
'instances.importError': 'Error al importar el modpack',
'instances.importInvalid': 'El archivo no es un .mrpack o .zip válido',
    'instances.open': 'Abrir',
    'instances.current': 'Actual',
    'account.title': 'Gestor de cuentas',
    'account.offline': 'Cuenta offline actual',
    'account.none': 'Sin cuenta',
    'account.ms.section': 'Cuentas Microsoft',
    'account.offline.section': 'Cuentas offline',
    'account.add': 'Añadir',
    'account.placeholder': 'Nuevo nombre offline',
    'account.ms.login': 'Iniciar sesión con Microsoft',
    'account.ms.opening': 'Abriendo Microsoft...',
    'account.ms.waiting': 'Esperando inicio de sesión...',
    'account.ms.none': 'No hay cuentas Microsoft añadidas.',
    'account.ms.premium': 'Microsoft · Premium',
    'account.ms.active': '· Activa',
    'account.offline.active': '· Activa',
    'account.offlineNotice': 'El modo offline no verifica la licencia de Minecraft. Minecraft: Java Edition es un juego de pago. Para entrar a la mayoría de los servidores en línea necesitas una cuenta de Microsoft con el juego comprado.',
    'account.offlineNotice.ok': 'Entendido',
    'confirm.delete.account': '¿Eliminar la cuenta "{name}"? Esta acción no se puede deshacer.',
    'confirm.logout.ms': '¿Cerrar sesión con esta cuenta Microsoft? Tendrás que volver a iniciar sesión para usarla.',
    'confirm.delete': 'Eliminar',
    'settings.recovered': 'Tus ajustes estaban dañados. Se restauró la última copia buena.',
    'instances.loadError': 'No se pudieron cargar las instancias.',
    'instance.cfUpdatesError': 'No se pudieron comprobar las actualizaciones de CurseForge.',
    'msg.closeMinecraftConfirm': '¿Cerrar Minecraft de «{name}»? Se perderán los cambios no guardados en el juego.',
    'settings.prepare.timeout': 'La preparación tarda demasiado. Revisa la instancia más tarde.',
    'settings.prepare.cancelled': 'Espera cancelada: la preparación sigue en segundo plano.',
    'settings.recoveredReset': 'Tus ajustes estaban dañados y no había una copia buena. Se restablecieron los valores por defecto.',
    'notice.accounts': 'Tus cuentas no se pudieron leer y se apartaron; vuelve a iniciar sesión.',
    'notice.manifest': 'El registro de contenido de {name} estaba dañado; se recuperó desde la copia.',
    'notice.manifestReset': 'El registro de contenido de {name} estaba dañado; se reinició.',
    'instance.exportSkipped': 'Exportado: {name}. No se incluyeron {count} archivos: {files}',
    'instance.repaired': 'Los datos de la instancia «{name}» estaban dañados. Se restauró la última copia buena.',
    'instance.damaged': 'Los datos de la instancia «{name}» están dañados y no hay copia para restaurarlos.',
    'confirm.cancel': 'Cancelar',
    'settings.cache.purgeConfirm': 'Se borrarán los archivos temporales y la caché del launcher. Tus instancias y mundos no se tocan. ¿Continuar?',
    'settings.cache.purgeConfirmOk': 'Borrar caché',
    'settings.reset.confirm': 'Todos los ajustes volverán a sus valores originales (RAM, resolución, tema, fondo…). Tus instancias y cuentas no se tocan. ¿Continuar?',
    'settings.reset.confirmOk': 'Restablecer',
    'confirm.title': 'Confirmar',
    'app.ready': 'Listo',
    'app.launchError': 'Error al iniciar Minecraft',
    'app.minecraftStarting': 'Minecraft arrancando...',
    'app.playing': 'Jugando...',
    'app.downloadingFiles': 'Descargando archivos...',
    'app.close': 'Cerrar',
    'app.window.minimize': 'Minimizar ventana',
    'app.window.maximize': 'Maximizar ventana',
    'app.window.close': 'Cerrar ventana',
    'sidebar.collapse': 'Contraer barra lateral',
    'sidebar.expand': 'Expandir barra lateral',
    'nav.main': 'Navegación principal',
    'account.open': 'Abrir gestor de cuentas',
    'account.mode.offline': 'Modo offline',
    'account.mode.microsoft': 'Cuenta Microsoft',
    'account.ms.premiumStatus': 'Cuenta Microsoft · Premium',
    'account.none.offline': 'No hay cuentas offline.',
    'account.delete': 'Eliminar cuenta',
    'account.selected': 'Cuenta seleccionada: {name}',
    'account.name.required': 'Escribe un nombre',
    'account.name.invalid': 'Nombre inválido: usa 3-16 letras, números o _',
    'account.exists': 'Ya existe una cuenta con ese nombre',
    'account.added': 'Cuenta offline añadida: {name}',
    'account.added.microsoft': '¡Cuenta añadida: {name}!',
    'account.logout': 'Cerrar sesión',
    'time.now': 'Ahora',
    'time.minutes': 'Hace {count} min',
    'time.hours': 'Hace {count} h',
    'time.days': 'Hace {count} días',
    'time.weeks': 'Hace {count} semanas',
    'time.months': 'Hace {count} meses',
    'time.years': 'Hace {count} años',
    'instance.label': 'Instalación',
    'instance.title.fallback': 'Instancia',
    'instance.isolatedFolder': 'carpeta aislada',
    'instance.controlCenter': 'Centro de control',
    'instance.managerHint': 'Gestiona contenido, archivos, mundos y registros.',
    'instance.loaderLabel': 'Loader',
    'instance.versionLabel': 'Versión',
    'instance.modsCount': 'Mods',
    'instance.worldsCount': 'Mundos',
    'instance.quickFolders': 'Accesos rápidos',
    'instance.play': 'Jugar',
    'instance.refresh': 'Refrescar',
    'instance.discover': 'Descubrir',
    'instance.content': 'Contenido',
    'instance.folders': 'Carpetas',
    'instance.worlds': 'Mundos',
    'instance.logs': 'Logs',
    'instance.openFolder': 'Abrir carpeta',
    'instance.openInstanceFolder': 'Abrir carpeta de la instancia',
    'instance.openMods': 'Abrir mods',
    'instance.minecraftLogs': 'Logs de Minecraft',
    'instance.launcherLogs': 'Logs del launcher',
    'instance.selectedStatus': 'Instancia: {name}',
    'instance.folderOpened': 'Carpeta de instancia abierta',
    'instance.folderOpen': 'Carpeta abierta',
    'instance.modUpdated': 'Mod actualizado',
    'instance.emptyMods': 'No hay mods en esta instancia todavía',
    'instance.emptyWorlds': 'No hay mundos guardados en esta instancia',
    'instance.emptyLogs': 'Todavía no hay logs para mostrar',
    'instance.active': 'Activo',
    'instance.disabled': 'Desactivado',
    'instance.enable': 'Activar',
    'instance.disable': 'Desactivar',
    'instance.additionalContent': 'Contenido adicional',
    'instance.searchContent': 'Buscar {count} proyectos...',
    'instance.uploadFiles': 'Subir archivos',
    'instance.browseContent': 'Explorar contenido',
    'instance.filter': 'Filtro',
    'instance.filterAll': 'Todos',
    'instance.filterMods': 'Mods',
    'instance.filterResourcepacks': 'Paquetes de recursos',
    'instance.filterShaders': 'Shaders',
    'instance.filterDatapacks': 'Datapacks',
    'instance.updatesOnly': 'Solo updates',
    'instance.updateAll': 'Actualizar todo',
    'instance.colProject': 'Proyecto',
    'instance.colVersion': 'Versión',
    'instance.colActions': 'Acciones',
    'instance.selectAll': 'Seleccionar todo',
    'instance.selectedCount': '{count} seleccionados',
    'instance.uploaded': 'Subido',
    'instance.uploadedHint': 'Archivo subido a mano: sin proyecto vinculado',
    'instance.unknownVersion': 'Desconocida',
    'instance.seeVersions': 'Ver todas las versiones del proyecto',
    'instance.updateAvailable': 'Hay una actualización compatible: {version}. Haz clic para actualizar',
    'instance.versionsHint': 'Elige qué versión instalar (primero las compatibles con tu instalación).',
    'instance.viewOnModrinth': 'Ver en Modrinth',
    'instance.copyName': 'Copiar nombre de archivo',
    'instance.deleteConfirm': '¿Eliminar {name} de la instancia?',
    'instance.deleteBulkConfirm': '¿Eliminar {count} archivos de la instancia?',
    'instance.deleted': 'Contenido eliminado',
    'instance.uploading': 'Eligiendo archivos...',
    'instance.uploadedOk': '{count} archivo(s) subidos',
    'instance.uploadSkipped': '({count} omitidos: tipo/tamaño no permitido o ya existen)',
    'instance.uploadIsModpack': '“{file}” es un modpack completo: instálalo desde Descubrir en vez de subirlo suelto',
    'instance.uploadSkipType': '“{file}” no es un formato válido para subir (.jar/.zip/.mrpack)',
    'instance.uploadSkipNotLocal': '“{file}” no está en un disco local: cópialo a tu PC y vuelve a soltarlo',
    'instance.uploadSkipTooLarge': '“{file}” supera el tamaño máximo (2 GiB)',
    'instance.uploadSkipUnknown': '“{file}” no se reconoció como mod, paquete de recursos, shader o datapack',
    'instance.uploadSkipUnreadable': '“{file}” no se pudo leer como archivo ZIP',
    'instance.dropHint': 'Arrastra aquí archivos .jar, .zip o .mrpack para subirlos',
    'instance.dropEmpty': 'No se pudo leer ningún archivo del arrastre',
    'instance.dropFolder': 'Las carpetas no se suben: arrastra los archivos sueltos',
    'instance.updating': 'Actualizando {name}...',
    'instance.updatedOk': 'Actualizado: {name}',
    'instance.updateError': 'No se pudo actualizar',
    'instance.updatingAll': 'Actualizando {count} proyecto(s)...',
    'instance.updatedAll': '{count} proyecto(s) actualizados',
    'instance.updatedAllPartial': '{count} proyecto(s) actualizados, {failed} sin actualizar. {reason}',
    'instance.loaderRaised': '{loader} subió de {from} a {to} porque tus mods lo piden.',
    'instance.heldBack': '{count} mod(s) quedaron en la última versión compatible con tu loader.',
    'instance.noUpdates': 'Todo está actualizado',
    'instance.modsProblems': 'El juego no arrancará: {count} choque(s) entre mods.',
    'instance.modsProblemsTitle': 'Mods incompatibles',
    'instance.modsProblemsHint': 'Desactiva uno de los dos mods o instala la versión que pide.',
    'instance.modsProblemsOk': 'Entendido',
    'instance.updatesFound': '{count} update(s) compatibles',
    'instance.sortBy': 'Ordenar',
    'instance.sortName': 'Nombre (A-Z)',
    'instance.sortRecent': 'Recientes',
    'instance.sortSize': 'Tamaño',
    'instance.updateVersion': 'Actualizar versión',
    'instance.searchVersion': 'Buscar versión...',
    'instance.showIncompatible': 'Mostrar incompatibles',
    'instance.hideIncompatible': 'Ocultar incompatibles',
    'instance.updateTo': 'Actualizar a {version}',
    'instance.updateWarning': 'Actualizar puede romper tu instalación. Revisa las novedades y haz una copia de seguridad antes.',
    'instance.noChangelog': 'Sin changelog para esta versión.',
    'instance.changelogTitle': 'Changelog',
    'instance.current': 'Actual',
    'instance.consoleTab': 'Consola',
    'instance.consoleIdle': 'Inicia tu instalación con el botón Jugar para ver aquí el registro en vivo.',
    'instance.console.live': 'En vivo',
    'instance.console.stopped': 'Detenida',
    'instance.console.lines': '{count} líneas',
    'instance.console.follow': 'Seguir',
    'instance.console.copy': 'Copiar',
    'instance.console.copied': 'Consola copiada',
    'instance.console.clear': 'Limpiar',
    'instance.updatedAt': 'Actualizado: {date}',
    'instance.world': 'Mundo',
    'instance.folder.root': 'Instancia',
    'instance.folder.saves': 'Mundos',
    'instances.use': 'Usar',
    'instances.lastSelected': 'Última seleccionada',
    'instances.stable': 'Estable',
    'instances.modFriendly': 'Compatible con muchos mods',
    'instances.oldModpacks': 'Buena para modpacks viejos',
    'discover.loaded': 'Resultados cargados',
    'discover.noResults': 'No se encontró nada. Prueba con otra búsqueda.',
    'discover.loadingResults': 'Cargando resultados...',
    'discover.searchFailed': 'No se pudo buscar en Modrinth.',
    'discover.openingProject': 'Abriendo proyecto en Modrinth',
    'discover.noDescription': 'Sin descripción.',
    'discover.resultsSummary': '{start}-{end} de {total} resultados',
    'discover.pageSummary': 'Página {page} de {pages}',
    'home.title': 'Inicio',
    'home.optimized.title': 'Crear instalación optimizada',
    'home.optimized.loading': 'Keo Optimized · cargando desde Modrinth...',
    'home.optimized.meta': 'Keo Optimized · por {creator} · {downloads} descargas',
    'home.optimized.fallbackDesc': 'Pack de optimización para mejorar FPS y mantener una experiencia vanilla.',
    'home.optimized.versionUnknown': 'Última',
    'home.optimized.loadError': 'No se pudo cargar Keo Optimized desde Modrinth.',
    'home.optimized.notFound': 'No encontré Keo Optimized en Modrinth.',
    'home.search.mods': 'Buscar mods...',
    'home.search.resourcepacks': 'Buscar paquetes de recursos...',
    'home.search.datapacks': 'Buscar data packs...',
    'home.search.shaders': 'Buscar shaders...',
    'home.search.content': 'Buscar contenido...',
    'home.sort.label': 'Ordenar por',
    'home.sort.relevance': 'Ordenar por: Relevancia',
    'home.sort.downloads': 'Ordenar por: Descargas',
    'home.sort.followers': 'Ordenar por: Seguidores',
    'home.sort.updated': 'Ordenar por: Actualizados',
    'home.sort.newest': 'Ordenar por: Nuevos',
    'home.limit.label': 'Resultados por página',
    'home.limit': 'Ver: {count}',
    'home.prevPage': 'Página anterior',
    'home.nextPage': 'Página siguiente',
    'home.noCompatible': 'No hay contenido compatible con esta instalación.',
    'home.loadingContent': 'Cargando contenido...',
    'home.searchFailed': 'No se pudo buscar contenido.',
    'home.loadedFor': '{type} para {version} cargados',
    'home.vanillaModsWarning': 'Esta instalación es vanilla (sin mods). Crea una con Fabric, Forge o similar para instalar mods.',
    'home.installing': 'Instalando...',
    'home.installingRelease': 'Instalando release estable de {title}',
    'home.installed': 'Instalado: {name}',
    'install.title': 'Instalar contenido',
    'install.titleProject': 'Instalar {title}',
    'install.any': 'Cualquiera',
    'install.destination': 'Destino',
    'install.destination.downloads': 'Descargar local',
    'install.destination.instance': 'Instalación del launcher',
    'install.destination.newInstance': 'Nueva instancia',
    'install.destination.downloadsShort': 'Descargar local',
    'install.localPath': 'Ruta',
    'install.localPath.placeholder': 'Carpeta de descarga',
    'install.browse': 'Examinar…',
    'install.pickFolder': 'Elegir carpeta de descarga',
    'install.instance': 'Instalación',
    'install.compatibleVersions': 'Versiones compatibles',
    'install.versions': 'Versiones',
    'install.note': 'Elige versión, loader y destino.',
    'install.cancel': 'Cancelar',
    'install.install': 'Instalar',
    'install.download': 'Descargar',
    'install.downloading': 'Descargando...',
    'install.installing': 'Instalando...',
    'install.loadingVersions': 'Cargando versiones...',
    'install.loadingModpackVersions': 'Cargando versiones del modpack...',
    'install.searchingCompatible': 'Buscando versiones compatibles...',
    'install.checkingCompatibility': 'Revisando compatibilidad...',
    'install.noModpackVersions': 'No hay versiones disponibles para este modpack.',
    'install.noCompatible': 'No hay versiones compatibles con esa combinación.',
    'install.noCompatibleNote': 'No compatible con esa versión/loader.',
    'install.noLoaders': 'Esta versión no indica loaders compatibles.',
    'install.noVersions': 'Sin versiones compatibles.',
    'install.availableVersions': '{count} versión(es) disponibles.',
    'install.compatibleFound': '{count} versión(es) compatibles encontradas.',
    'install.pickVersion': 'Elige una versión compatible primero',
    'install.done': 'Listo: {path}',
    'install.downloaded': 'Descargado en Descargas',
    'install.installedLauncher': 'Instalado en el launcher',
    'create.title': 'Crear instancia',
    'create.snapshots': 'Mostrar snapshots · versiones de prueba',
    'create.baseDeps': 'Instalar {name} automáticamente',
    'msg.javaNone': 'Sin Java',
    'msg.javaPathSaveError': 'Error al guardar ruta de Java',
    'msg.javaPathBrowseError': 'Error al buscar ruta de Java',
    'msg.javaDetectError': 'Error al detectar Java',
    'msg.javaDownloading': 'Descargando Java {major}...',
    'msg.javaInstallError': 'Error al instalar Java',
    'msg.javaInstallErrorMajor': 'Error al instalar Java {major}.',
    'msg.dataFolderError': 'Error al abrir carpeta de datos',
    'msg.cachePurgeFailed': 'No se pudo vaciar la caché',
    'msg.cachePurgeError': 'Error al vaciar caché',
    'msg.backgroundClearError': 'Error al quitar imagen de fondo',
    'msg.settingsValidateError': 'Error al validar ajustes',
    'msg.settingsReadOnly': 'Config de versión futura: solo lectura, no se guarda.',
    'msg.settingsCorrupt': 'Config corrupta preservada ({bak}). No se persistió.',
    'msg.settingsNotPersisted': 'No se persistieron los cambios en el proceso principal.',
    'msg.javaPathNotSaved': 'Error al guardar ruta de Java (no persistido)',
    'msg.settingsNotSaved': 'Error al guardar ajustes (no persistido)',
    'msg.settingsResetError': 'Error al restaurar ajustes',
    'msg.genericFail': 'No se pudo: {error}',
    'msg.githubFail': 'No se pudo consultar GitHub',
    'msg.upToDate': 'Sin actualizaciones',
    'msg.errorPrefix': 'Error: {error}',
    'msg.versionsLoadFail': 'No se pudo cargar versiones',
    'msg.rollbackError': 'Error al revertir: {error}',
    'msg.searchingPrevious': 'Buscando versión anterior...',
    'msg.noPrevious': 'No hay versión anterior',
    'msg.downgradeError': 'Error al volver a la versión anterior: {error}',
    'msg.backToTag': 'Volver a {tag} ({source})',
    'msg.sourceStored': 'versión previa instalada',
    'msg.sourceGithub': 'anterior en GitHub',
    'msg.noPreviousAvailable': 'No hay versión anterior disponible',
    'msg.instanceStillOpen': 'Minecraft de «{name}» sigue abierto (PID {pid}) y no se puede verificar. Ciérralo desde el Administrador de tareas.',
    'msg.minecraftClosed': 'Minecraft cerrado.',
    'msg.minecraftCloseFailed': 'No se pudo cerrar Minecraft.',
    'msg.skins3dError': '⚠️ Error 3D. Usando vista 2D.',
    'msg.saveFailed': 'No se pudo guardar',
    'msg.alreadyUpToDate': 'Ya está actualizado.',
    'msg.pickValidPack': 'Elige un archivo .mrpack o .zip válido.',
    'msg.downloadingMods': 'Descargando mods...',
    'msg.skinTooLarge': 'Skin demasiado grande para enviar al proceso principal.',
    'msg.instanceStillOpenConfirm': 'Minecraft de «{name}» sigue abierto desde una sesión anterior del launcher. ¿Cerrarlo ahora? Se perderán los cambios no guardados en el juego.',
    'discover.cf.keyTitle': 'CurseForge requiere API key',
    'discover.cf.keyDesc': 'La key se guarda cifrada con safeStorage, nunca en texto plano. Pégala una vez.',
    'settings.beta.desc': 'Canal beta con actualización automática. Puede traer errores; el launcher no vuelve solo a una versión anterior.',
    'settings.store.desc': 'Las actualizaciones llegan por Microsoft Store. Para reportar contenido inapropiado de un mod o modpack, o un problema, usa el botón o escribe a KindyrSupport@gmail.com.',
    'settings.store.report': 'Reportar contenido o problema',
    'settings.discord.status': 'Mostrando estado en Discord',
    'skins.search': 'Buscar',
    'skins.viewer.loading': 'Cargando...',
    'skins.viewer.pickOne': 'SELECCIONA UNA SKIN',
    'create.minecraftVersion': 'Versión de Minecraft',
    'create.searchVersion': 'Buscar versión...',
    'create.note': 'Elige loader y versión.',
    'create.create': 'Crear instalación',
    'create.loadingVersions': 'Cargando versiones...',
    'create.compatibleVersions': '{count} versiones compatibles.',
    'create.pickVersion': 'Elige una versión primero',
    'create.created': 'Instalación creada: {name}',
    'create.creating': 'Creando...',
    'create.choice.title': '¿Cómo quieres empezar?',
    'create.choice.modpack': 'Comenzar con un modpack',
    'create.choice.modpackDesc': 'Un pack listo para jugar, desde Modrinth o un archivo .mrpack o .zip',
    'create.choice.custom': 'Personalizado',
    'create.choice.customDesc': 'Elige loader y versión de Minecraft',
    'create.choice.search': 'Descubrir modpacks',
    'create.choice.searchDesc': 'Desde Modrinth, listo para instalar',
    'create.choice.importFile': 'Importar archivo .mrpack o .zip',
    'create.choice.importFileDesc': 'Ya tienes el archivo descargado',
    'create.choice.importExternal': 'Importar desde otro launcher',
    'create.choice.importExternalDesc': 'Prism, CurseForge, Modrinth, SKLauncher u oficial',
    'external.title': 'Importar desde otro launcher',
    'external.pickLauncher': 'Elige tu launcher',
    'external.pickSubtitle': 'Elige dónde están tus instancias',
    'external.notFound': 'No encontrado',
    'external.manualFolder': 'Elegir carpeta manualmente',
    'external.backLaunchers': 'Launchers',
    'external.instances': 'Instancias encontradas',
    'external.noInstances': 'No se encontraron instancias en esa carpeta.',
    'external.selectAll': 'Todas',
    'external.selectNone': 'Ninguna',
    'external.unsupported': 'No compatible',
    'external.sharedWarning': '{n} selecciones comparten carpeta: se copiará una vez por cada una. Total: {size}.',
    'external.totalSize': 'Total: {size}',
    'external.selected': '{n} seleccionadas',
    'external.importSelected': 'Importar selección',
    'external.importing': 'Importando...',
    'external.cancel': 'Cancelar',
    'external.importCancelled': 'Importación cancelada.',
    'external.importDone': 'Listo: {ok} importadas, {fail} con error.',
    'external.detectError': 'No se pudieron detectar launchers.',
    'external.launcher.prism': 'Prism Launcher',
    'external.launcher.curseforge': 'CurseForge',
    'external.launcher.modrinth': 'Modrinth App',
    'external.launcher.sklauncher': 'SKLauncher',
    'external.launcher.official': 'Minecraft oficial',
    'external.desc.prism': 'Trae instancias desde Prism Launcher',
    'external.desc.curseforge': 'Trae instancias desde la aplicación CurseForge',
    'external.desc.modrinth': 'Trae instancias desde la aplicación Modrinth',
    'external.desc.sklauncher': 'Trae instancias desde SKLauncher',
    'external.desc.official': 'Trae perfiles desde el launcher oficial de Minecraft',
    'external.chooseFolder': 'Elegir carpeta...',
    'external.instancesTitle': 'Instancias',
    'external.profilesTitle': 'Perfiles',
    'external.clear': 'Limpiar',
    'external.continue': 'Continuar',
    'create.back': 'Volver',
    'create.name': 'Nombre',
    'create.gameVersion': 'Versión del juego',
    'create.loaderVersion': 'Versión del loader',
    'create.channel.stable': 'Estable',
    'create.channel.latest': 'Más Reciente',
    'create.channel.other': 'Otro',
    'create.channel.release': 'Release',
    'create.channel.beta': 'Beta',
    'create.channel.alpha': 'Alpha',
    'create.otherPlaceholder': '0.16.9',
    'create.badLoaderVersion': 'Escribe la versión del loader',
    'create.icon.upload': 'Subir',
    'create.icon.random': 'Aleatorizar',
    'create.icon.customize': 'Personalizar',
    'create.icon.browseError': 'No se pudo elegir el ícono',
    'settings.java.auto': 'Automático',
    'settings.java.none': 'Sin Java',
    'settings.java.unknown': 'Desconocido',
    'settings.java.loadError': 'Error al cargar instalaciones de Java: {error}',
    'settings.java.renderError': 'Error al renderizar instalaciones de Java',
    'settings.java.saveError': 'Error al guardar ruta de Java',
    'settings.java.browseError': 'Error al buscar ruta de Java',
    'settings.java.detected': 'Java {major} detectado',
    'settings.java.detectError': 'Error al detectar Java',
    'settings.java.downloading': 'Descargando Java {major}...',
    'settings.java.installed': 'Java {major} instalado',
    'settings.java.installError': 'Error al instalar Java',
    'settings.dataRoot.openError': 'Error al abrir carpeta de datos',
    'settings.cache.purgeFailed': 'No se pudo vaciar la caché',
    'settings.cache.purgeError': 'Error al vaciar caché',
    'settings.background.loadFailed': 'No se pudo cargar la imagen',
    'settings.background.pickError': 'Error al elegir imagen de fondo',
    'settings.background.clearError': 'Error al quitar imagen de fondo',
    'settings.validation.username': 'Nombre offline inválido: usa 3-16 letras, números o _',
    'settings.validation.ram': 'Memoria no válida: escribe algo como 2048, 4096M o 4G',
    'settings.validation.ramOrder': 'La memoria mínima no puede ser mayor que la máxima',
    'settings.validation.error': 'Error al validar ajustes',
    'settings.saveError': 'Error al guardar ajustes',
    'settings.readError': 'No se pudieron leer los ajustes. Reintentando…',
    'settings.unsavedChanges': 'Tienes cambios sin guardar en Ajustes. ¿Salir sin guardarlos?',
    'settings.unsavedLeave': 'Salir sin guardar',
    'skins.applyConfirm': 'Aplicar esta skin reemplazará la skin actual de tu cuenta Microsoft. ¿Continuar?',
    'skins.applyConfirmOk': 'Aplicar skin',
    'skins.fileTooLarge': 'La imagen supera el tamaño máximo (5 MB).',
    'terms.title': 'Términos de uso',
    'terms.text': 'Antes de usar Kindyr, revisa y acepta los Términos de uso y la Política de privacidad. Si no estás de acuerdo, sal de la aplicación.',
    'terms.linkTerms': 'Términos de uso',
    'terms.linkPrivacy': 'Política de privacidad',
    'terms.accept': 'Acepto',
    'terms.exit': 'Salir',
    'terms.saveError': 'No se pudo guardar la aceptación. Inténtalo de nuevo.',
    'terms.openError': 'No se pudo abrir el enlace.',
    'onboarding.title': 'Bienvenido a Kindyr',
    'onboarding.step': 'Paso {current} de {total}',
    'onboarding.back': 'Atrás',
    'onboarding.next': 'Siguiente',
    'onboarding.account.title': 'Elige tu cuenta',
    'onboarding.account.desc': 'Define cómo vas a jugar en este launcher.',
    'onboarding.account.ms': 'Cuenta Microsoft',
    'onboarding.account.msDesc': 'Inicio de sesión oficial · servidores premium',
    'onboarding.account.msHint': 'Inicia sesión para continuar.',
    'onboarding.account.offline': 'Modo offline',
    'onboarding.account.offlineDesc': 'Sin cuenta · solo servidores sin verificación',
    'onboarding.account.name': 'Tu nombre de jugador',
    'onboarding.account.nameHint': 'De 3 a 16 letras, números o guiones bajos.',
    'onboarding.theme.title': 'Elige tu tema',
    'onboarding.theme.desc': 'Puedes cambiarlo en cualquier momento desde Ajustes.',
    'onboarding.theme.midnightDesc': 'Azul profundo, el clásico de Kindyr',
    'onboarding.theme.navyDesc': 'Oscuro, compacto y con mucho contraste',
    'onboarding.theme.azureDesc': 'Azul brillante, más eléctrico',
    'onboarding.theme.forestDesc': 'Verde oscuro y tranquilo',
    'onboarding.theme.crimsonDesc': 'Rojo intenso sobre fondo oscuro',
    'onboarding.theme.emberDesc': 'Cálido, con tonos naranja tostado',
    'onboarding.theme.grapeDesc': 'Violeta profundo',
    'onboarding.theme.steelDesc': 'Claro, limpio y sobrio',
    'onboarding.theme.oscuroDesc': 'Gris casi negro, sin brillos',
    'onboarding.lang.title': 'Elige tu idioma',
    'onboarding.lang.desc': 'La interfaz cambia al instante.',
    'onboarding.terms.title': 'Términos y privacidad',
    'onboarding.terms.desc': 'Lee los textos completos antes de continuar.',
    'onboarding.terms.tabs': 'Documentos legales',
    'onboarding.terms.loading': 'Cargando texto...',
    'onboarding.terms.loadError': 'No se pudo cargar el texto. Vuelve a intentarlo.',
    'onboarding.terms.accept': 'Aceptar los Términos de Uso y la Política de Privacidad',
    'terms.requiredToPlay': 'Acepta los Términos de uso para poder jugar.',
    'settings.gate.title': 'No se pueden leer los ajustes',
    'settings.gate.desc': 'Kindyr necesita leer su configuración para saber si ya aceptaste los Términos de uso. Se reintenta solo cada pocos segundos; hasta entonces no se puede usar el launcher.',
    'settings.gate.retry': 'Reintentar ahora',
    'onboarding.terms.retry': 'Reintentar',
    'onboarding.terms.fallback': 'También puedes leerlos en el navegador:',
    'settings.resetError': 'Error al restaurar ajustes',
    'skins.apply': 'Aplicar skin',
    'skins.kicker': 'IDENTIDAD DEL JUGADOR',
    'skins.title': 'Skins',
    'skins.subtitle': 'Busca, previsualiza y guarda tu próxima apariencia.',
    'skins.dragRotate': 'Arrastra para rotar',
    'skins.upload': 'Subir skin',
    'skins.saveFavorite': 'Guardar favorita',
    'skins.popular': 'Populares',
    'skins.favorites': 'Favoritas',
    'skins.uploadTab': 'Subir',
    'skins.featured': 'Jugadores destacados',
    'skins.loading': 'Cargando jugadores...',
    'skins.searching': 'Buscando "{q}"...',
    'skins.searchResult': 'Resultado — {name}',
    'skins.searchNotFound': 'No se encontró el usuario <strong>"{q}"</strong>.<br>Comprueba que el nombre esté bien escrito.',
    'skins.sourcePopular': 'POPULAR',
    'skins.sourceSearch': 'BÚSQUEDA',
    'skins.sourceFavorite': 'FAVORITA',
    'skins.sourceUpload': 'PROPIA',
    'skins.sourceEquipped': 'EQUIPADA',
    'skins.equipped': 'Skin equipada — tu skin premium actual',
    'skins.modelClassic': 'CLASSIC',
    'skins.modelSlim': 'SLIM',
    'skins.view2dActive': '✓ Vista 2D activa',
    'skins.skinLoaded': '✓ Skin cargada',
    'skins.skinLoadError': '❌ Error al cargar skin',
    'skins.viewerNotInitialized': '❌ Viewer no inicializado',
    'skins.skinApplied': '✓ Skin aplicada. Se verá en el juego.',
    'skins.skinSavedLocal': '✓ Guardada localmente (solo visible para vos).',
    'skins.tryAgain': 'inténtalo de nuevo',
    'skins.applying': 'Aplicando...',
    'skins.favoriteSaved': '★ Guardada en favoritas',
    'skins.noFavorites': 'No tienes skins favoritas todavía.<br>Marca una skin con ★ para guardarla aquí.',
    'skins.myFavorites': 'Mis favoritas ({count})',
    'skins.dragDrop': 'Arrastra tu skin aquí',
    'skins.orclick': 'o haz clic para seleccionar un archivo<br>',
    'skins.fileSpec': '<span style="font-size:11px;color:#555">PNG · 64×64 o 64×32 px</span>',
    'skins.pngOnly': 'Solo se aceptan archivos .png',
    'skins.previewReady': '✓ Vista previa lista. Haz clic en "Aplicar skin".',
    'skins.selectSkin': 'Selecciona una skin para comenzar',
    'skins.webglUnavailable': '⚠️ WebGL no disponible. Usando vista 2D.',
    'skins.skinview3dUnavailable': '⚠️ skinview3d no disponible. Usando vista 2D.',
    'skins.error3d': '⚠️ Error 3D. Usando vista 2D.',
    'skins.skinview3dLoadError': '❌ Error: No se pudo cargar el visor 3D. Revisa tu conexión.',
    'status.downloading': 'Descargando {percent}%',
    'status.preparing': 'Preparando el juego',
    'status.playing': 'Jugando',
    'status.error': 'Error: {reason}',
    'status.reason.launch': 'no se pudo abrir el juego',
    'discover.subtitle.curseforge': 'Explora proyectos reales publicados en CurseForge.',
    'create.ramMin': 'Mínima (MB)',
    'create.ramMax': 'Máxima (MB)',
  },
  ru: {
    'background.videoUnsupported': 'Не удалось воспроизвести фоновое видео. Используется фон по умолчанию; в Linux может не хватать кодека GStreamer.',
    'settings.kicker': 'ЦЕНТР УПРАВЛЕНИЯ',
    'settings.title': 'Настройки',
    'settings.subtitle': 'Настройте лаунчер и значения по умолчанию.',
    'settings.reset': 'Сбросить',
    'settings.save': 'Сохранить',
    'settings.tab.personalization': 'Персонализация',
    'settings.tab.general': 'Общие',
    'settings.tab.resources': 'Ресурсы',
    'settings.language': 'Язык',
    'settings.theme': 'Тема',
    'settings.theme.dark': 'Тёмная',
    'settings.theme.light': 'Светлая',
    'settings.theme.kindyr': 'Kindyr',
    'settings.theme.midnight': 'Midnight',
    'settings.theme.navy': 'Navy',
    'settings.theme.azure': 'Azure',
    'settings.theme.forest': 'Forest',
    'settings.theme.crimson': 'Crimson',
    'settings.theme.ember': 'Ember',
    'settings.theme.grape': 'Grape',
    'settings.theme.steel': 'Steel',
    'settings.background': 'Свой фон',
    'settings.background.desc': 'Фоновое изображение основной части лаунчера.',
    'settings.background.pick': 'Выбрать изображение',
    'settings.background.clear': 'Убрать фон',
    'settings.background.processing': 'Обработка фона...',
    'settings.background.applied': 'Фон применён',
    'settings.background.error': 'Не удалось применить фон',
    'settings.defaults.ram': 'Память по умолчанию',
    'settings.defaults.ram.desc': 'Используется при запуске Minecraft, если вы не меняете память вручную.',
    'settings.ram.min': 'Минимум',
    'settings.ram.max': 'Максимум',
    'settings.javaArgs': 'Дополнительные параметры Java',
    'settings.javaArgs.desc': 'Дополнительные параметры для Java при запуске Minecraft. Разделяйте пробелами.',
    'settings.java.title': 'Установки Java',
    'settings.java.desc': 'Путь к Java для каждой версии. Если поле пустое, лаунчер сам скачает Java при запуске игры.',
    'settings.dataRoot': 'Папка с данными',
    'settings.dataRoot.desc': 'Экземпляры, скачанная Java и файлы лаунчера.',
    'settings.storage': 'Занято места',
    'settings.storage.total': 'Всего',
    'settings.storage.instances': 'Экземпляры',
    'settings.storage.runtime': 'Java',
    'settings.storage.cache': 'Временные файлы',
    'settings.storage.refresh': 'Обновить',
    'settings.downloads': 'Загрузки',
    'settings.downloads.max': 'Одновременные загрузки',
    'settings.downloads.max.desc': 'Сколько файлов лаунчер может загружать одновременно.',
    'settings.cache.title': 'Временные файлы лаунчера',
    'settings.cache.desc': 'Удаляет временно сохранённые данные и ненужные загрузки Java.',
    'settings.cache.purge': 'Очистить временные файлы',
    'settings.prepare.title': 'Подготовка экземпляров',
    'settings.tab.game': 'Игра',
    'settings.tab.java': 'Java и память',
    'settings.tab.downloads': 'Загрузки',
    'settings.tab.appearance': 'Оформление',
    'settings.tab.advanced': 'Дополнительно',
    'settings.onGameLaunch.title': 'При запуске игры',
    'settings.onGameLaunch.desc': 'Что делает лаунчер, пока вы играете.',
    'settings.onGameLaunch.keep': 'Оставить открытым',
    'settings.onGameLaunch.minimize': 'Свернуть',
    'settings.onGameLaunch.hide': 'Скрыть до выхода из игры',
    'settings.gpu.title': 'Видеокарта (GPU)',
    'settings.gpu.desc': 'Какую видеокарту использует Minecraft во всех сборках. Для каждой сборки можно выбрать свою. Имеет значение только на компьютерах с двумя GPU.',
    'settings.gpu.auto': 'Автоматически',
    'settings.gpu.high': 'Высокая производительность (дискретная)',
    'settings.gpu.low': 'Энергосбережение (встроенная)',
    'settings.gpu.detected': 'Обнаружены: {names}',
    'instance.settings.gpuDesc': 'Какую видеокарту использует эта сборка.',
    'instance.settings.gpuGlobal': 'Как в Настройках ({value})',
    'settings.game.resolution.title': 'Разрешение окна',
    'settings.game.resolution.desc': 'Размер окна Minecraft при запуске. «Автоматическое» означает, что решает игра. Если у экземпляра свое разрешение, оно важнее.',
    'settings.game.resolution.auto': 'Автоматическое',
    'settings.game.resolution.width': 'Ширина',
    'settings.game.resolution.height': 'Высота',
    'skins.searchInvalid': 'Имя должно содержать от 3 до 16 символов: буквы, цифры или подчёркивание.',
    'skins.searchFailed': 'Сейчас не удалось найти пользователя. Проверь подключение и попробуй снова.',
    'skins.invalidImage': 'Этот файл не является корректным изображением PNG.',
    'settings.ram.invalid': 'Недопустимое значение: укажи от 512 до 32768 МБ (например, 2048 или 4G).',
    'settings.ram.minGtMax': 'Минимум не может быть больше максимума.',
    'settings.game.resolution.error': 'Укажите ширину и высоту вместе (ширина 320–7680, высота 240–4320) или оставьте оба поля пустыми.',
    'settings.game.fullscreen.title': 'Полноэкранный режим',
    'settings.game.fullscreen.desc': 'Запускать Minecraft на весь экран, а не в окне.',
    'settings.baseDeps.title': 'Автоматически Fabric API и QSL',
    'settings.baseDeps.desc': 'При создании экземпляра Fabric или Quilt устанавливает Fabric API (или QSL для Quilt). Так большинство модов работает без ручного поиска.',
    'instance.playAlso': 'Играть ещё',
    'instance.openAnotherWindow': 'Открыть ещё одно окно',
    'instance.closeMinecraft': 'Закрыть Minecraft',
    'instance.closeMinecraftN': 'Закрыть Minecraft ({n})',
    'instance.inGame': 'В игре',
    'instance.inGameN': 'В игре ×{n}',
    'status.playingMany': 'Запущено игр: {n}',
    'status.orphansNote': 'Открытые игры с прошлой сессии: {n}.',
    'status.orphanPlaying': 'В игре (прошлая сессия лаунчера)',
    'msg.orphansCloseAllConfirm': 'С прошлой сессии лаунчера остались открытые игры Minecraft: {n}. Закрыть все сейчас? Несохранённые изменения в игре будут потеряны.',
    'settings.multiGame.title': 'Разрешить несколько игр одновременно',
    'settings.multiGame.desc': 'Открывает больше одного Minecraft одновременно. С одной учётной записью нельзя дважды зайти на один и тот же сервер.',
    'settings.downloads.restart': 'Применяется после перезапуска лаунчера.',
    'settings.prepare.desc': 'Скачивает Java и Minecraft при создании или установке. Первый запуск будет мгновенным. Занимает больше места и трафика.',
    'settings.prepare.on': 'Включено',
    'settings.prepare.off': 'Выключено',
    'settings.prepare.preparing': 'Подготовка {name}…',
    'settings.prepare.prepared': 'Экземпляр готов: {name}',
    'settings.prepare.failed': 'Не удалось подготовить {name}',
    'settings.discord.title': 'Статус в Discord',
    'settings.discord.desc': 'Показывает в вашем профиле Discord, что вы играете в Kindyr Launcher и во что. Видно, только пока открыт Discord.',
    'settings.discord.enabled': 'Включено',
    'settings.discord.disabled': 'Выключено',
    'settings.discord.on': 'Статус в Discord показывается',
    'settings.discord.off': 'В Discord ничего не показывается',
    'settings.discord.connected': 'Подключено к Discord',
    'settings.discord.notConnected': 'Нет связи с Discord (он открыт?)',
    'settings.discord.unconfigured': 'Не задан Client ID',
    'instance.preparing': 'Подготовка…',
    'instance.ready': 'Готово',
    'nav.home': 'Главная',
    'nav.instances': 'Экземпляры',
    'nav.discover': 'Обзор',
    'nav.skins': 'Скины',
    'nav.settings': 'Настройки',
    'home.recent': 'Недавние экземпляры',
    'home.allInstances': 'Все экземпляры',
    'home.recommended': 'Рекомендуем',
    'home.status': 'Статус',
    'home.ready': 'Готово',
    'home.quickActions': 'Быстрые действия',
    'home.recentLabel': 'Недавние',
    'home.instanceUnit': 'экземпляр',
    'home.instancesUnit': 'экземпляров',
    'home.accountStatus': 'Аккаунт: {name}',
    'home.action.new': 'Новый экземпляр',
    'home.action.new.desc': 'Создать профиль с нуля',
    'home.action.discover': 'Найти контент',
    'home.action.discover.desc': 'Поиск модов и модпаков',
    'home.action.skins': 'Сменить скин',
    'home.action.skins.desc': 'Управление внешним видом',
    'home.action.settings': 'Настроить лаунчер',
    'home.action.settings.desc': 'Java, память и оформление',
    'home.action.import.desc': 'Из файла или из другого лаунчера',
    'instance.exportMrpack': 'Экспорт в .mrpack',
    'instance.settings.open': 'Настройки экземпляра',
    'instance.settings.tab.general': 'Общие',
    'instance.settings.tab.installation': 'Установка',
    'instance.settings.tab.java': 'Java',
    'instance.settings.icon': 'Значок',
    'instance.settings.duplicate': 'Копировать экземпляр',
    'instance.settings.duplicateDesc': 'Создаёт копию с модами, настройками и мирами.',
    'instance.settings.duplicateBtn': 'Копировать',
    'instance.settings.duplicateOk': 'Экземпляр скопирован: {name}',
    'instance.settings.updateChannel': 'Канал обновлений',
    'instance.settings.updateChannelReleaseDesc': 'Только стабильные версии.',
    'instance.settings.updateChannelBetaDesc': 'Стабильные и бета-версии.',
    'instance.settings.updateChannelAlphaDesc': 'Стабильные, бета- и альфа-версии.',
    'instance.settings.delete': 'Удалить экземпляр',
    'instance.settings.deleteDesc': 'Удаляет экземпляр вместе с мирами, настройками и содержимым. Отменить нельзя.',
    'instance.settings.deletePlaceholder': 'Введите название экземпляра',
    'instance.settings.deleteBtn': 'Удалить',
    'instance.settings.current': 'Текущая установка',
    'instance.settings.changeVersion': 'Сменить версию',
    'instance.settings.changeVersionDesc': 'Профиль переустановится при запуске игры. Миры и настройки сохранятся.',
    'instance.settings.applyVersion': 'Применить и переустановить',
    'instance.settings.versionApplied': 'Версия обновлена. Она переустановится при запуске игры.',
    'instance.settings.modpack': 'Связанный модпак',
    'instance.settings.unlinkModpack': 'Отвязать',
    'instance.settings.unlinked': 'Модпак отвязан.',
    'instance.settings.repair': 'Исправить установку',
    'instance.settings.repairDesc': 'Удаляет созданный профиль и устанавливает его заново. Миры и настройки сохранятся.',
    'instance.settings.repairBtn': 'Исправить',
    'instance.settings.repaired': 'Профиль удалён. Он переустановится при запуске игры.',
    'instance.settings.memory': 'Память (RAM)',
    'instance.settings.memoryDesc': 'Оставьте пустым, чтобы использовать значение из Настроек.',
    'instance.settings.memoryError': 'Неверная память: используйте числа от 512 до 32768, а минимум должен быть меньше максимума.',
    'instance.settings.javaHome': 'Java для этого экземпляра',
    'instance.settings.javaHomeDesc': 'Оставьте пустым, чтобы Java подбиралась автоматически по версии.',
    'instance.settings.jvmArgs': 'Доп. параметры Java',
    'instance.settings.jvmArgsDesc': 'Оставьте пустым, чтобы использовать параметры из Настроек. Разделяйте пробелами.',
    'instance.settings.saveJava': 'Сохранить Java',
    'instance.settings.saved': 'Настройки сохранены.',
    'instance.exporting': 'Экспорт модпака...',
    'instance.exportSuccess': 'Экспортировано: {name}',
    'instance.exportError': 'Не удалось экспортировать',
    'instance.showMore': 'Показать больше',
    'instance.showLess': 'Показать меньше',
    'home.subtitle': 'Выберите недавний экземпляр, чтобы управлять им, ставить моды и играть.',
    'home.empty': 'Недавних экземпляров пока нет. Выберите один в разделе «Экземпляры» или нажмите «Играть».',
    'java.installRecommended': 'Установить рекомендуемую',
    'java.detect': 'Найти',
    'java.browse': 'Обзор',
    'java.location': 'Расположение Java {major}',
    'discover.title': 'Обзор',
    'discover.subtitle': 'Смотрите реальные проекты, опубликованные на Modrinth.',
    'discover.api.live': 'В СЕТИ',
    'discover.filters': 'Фильтры',
    'discover.reset': 'Сбросить',
    'discover.projectType': 'Тип проекта',
    'discover.contentType': 'Тип контента',
    'discover.minecraftVersion': 'Версия Minecraft',
    'discover.anyVersion': 'Все версии',
    'discover.loader': 'Загрузчик',
    'discover.modLoaders': 'Загрузчики модов',
    'discover.categories': 'Категории',
    'discover.info': 'Информация',
    'project.tab.description': 'Описание',
    'project.tab.versions': 'Версии',
    'project.tab.gallery': 'Галерея',
    'project.loadingDetails': 'Загрузка подробностей...',
    'project.detailsFailed': 'Не удалось загрузить подробности.',
    'project.noDescription': 'У этого проекта нет описания.',
    'project.noVersions': 'Версий нет.',
    'project.noGallery': 'Изображений нет.',
    'project.close': 'Закрыть подробности',
    'project.col.status': 'Статус',
    'project.versionType.release': 'Релиз',
    'project.versionType.beta': 'Бета',
    'project.versionType.alpha': 'Альфа',
    'project.info.creator': 'Автор',
    'project.info.license': 'Лицензия',
    'project.info.clientSide': 'Клиент',
    'project.info.serverSide': 'Сервер',
    'project.info.gameVersions': 'Версии игры',
    'project.info.compatibility': 'Совместимость',
    'project.info.tags': 'Теги',
    'project.info.creators': 'Авторы',
    'project.role.owner': 'Владелец',
    'project.role.admin': 'Администратор',
    'project.role.moderator': 'Модератор',
    'project.role.member': 'Участник',
    'project.role.author': 'Автор',
    'project.info.published': 'Опубликовано',
    'project.info.updated': 'Обновлено',
    'project.info.links': 'Ссылки',
    'project.info.required': 'Обязательно',
    'project.info.optional': 'Необязательно',
    'project.info.unsupported': 'Не поддерживается',
    'project.link.discord': 'Discord',
    'project.link.source': 'Исходный код',
    'project.link.issues': 'Проблемы',
    'project.link.wiki': 'Вики',
    'project.link.website': 'Сайт',
    'cat.adventure': 'Приключения',
    'cat.adventure-and-rpg': 'Приключения и RPG',
    'cat.adventure-rpg': 'Приключения и RPG',
    'cat.animated': 'Анимированные',
    'cat.admin-tools': 'Администрирование',
    'cat.anti-griefing-tools': 'Защита от грифинга',
    'cat.atmosphere': 'Атмосфера',
    'cat.audio': 'Звук',
    'cat.technology-automation': 'Автоматизация',
    'cat.blocks': 'Блоки',
    'cat.bug-fixes': 'Исправления ошибок',
    'cat.cartoon': 'Мультяшные',
    'cat.challenging': 'Сложные',
    'cat.chat-related': 'Чат',
    'cat.colored-lighting': 'Цветное освещение',
    'cat.combat': 'Бои',
    'cat.combat-pvp': 'Бои / PvP',
    'cat.cosmetic': 'Косметика',
    'cat.creativemode': 'Творческий режим',
    'cat.cursed': 'Проклятые',
    'cat.decoration': 'Декор',
    'cat.developer-tools': 'Для разработчиков',
    'cat.economy': 'Экономика',
    'cat.education': 'Обучение',
    'cat.technology-energy': 'Энергия',
    'cat.entities': 'Существа',
    'cat.environment': 'Окружение',
    'cat.equipment': 'Снаряжение',
    'cat.expert': 'Для опытных',
    'cat.exploration': 'Исследование',
    'cat.extra-large': 'Очень большие',
    'cat.fantasy': 'Фэнтези',
    'cat.technology-farming': 'Фермерство',
    'cat.fixes': 'Исправления',
    'cat.foliage': 'Растительность',
    'cat.font-packs': 'Шрифты',
    'cat.fonts': 'Шрифты',
    'cat.food': 'Еда',
    'cat.mc-food': 'Еда',
    'cat.fun': 'Развлечения',
    'cat.game-mechanics': 'Игровые механики',
    'cat.general': 'Общие',
    'cat.technology-genetics': 'Генетика',
    'cat.gui': 'Интерфейс',
    'cat.high': 'Высокие',
    'cat.horror': 'Ужасы',
    'cat.informational': 'Информационные',
    'cat.items': 'Предметы',
    'cat.library': 'Библиотеки',
    'cat.library-api': 'API и библиотеки',
    'cat.lightweight': 'Лёгкие',
    'cat.locale': 'Языки',
    'cat.low': 'Низкие',
    'cat.magic': 'Магия',
    'cat.management': 'Управление',
    'cat.map-based': 'Для карт',
    'cat.map-information': 'Карты и информация',
    'cat.mc-miscellaneous': 'Разное',
    'cat.mechanics': 'Механики',
    'cat.medieval': 'Средневековье',
    'cat.medium': 'Средние',
    'cat.mini-game': 'Мини-игры',
    'cat.minigame': 'Мини-игры',
    'cat.miscellaneous': 'Разное',
    'cat.mod-support': 'Поддержка модов',
    'cat.modern': 'Современные',
    'cat.models': 'Модели',
    'cat.modded': 'Для модов',
    'cat.multiplayer': 'Мультиплеер',
    'cat.optimization': 'Оптимизация',
    'cat.photo-realistic': 'Фотореалистичные',
    'cat.technology-player-transport': 'Перемещение игроков',
    'cat.technology-processing': 'Переработка',
    'cat.quests': 'Задания',
    'cat.realistic': 'Реалистичные',
    'cat.reflections': 'Отражения',
    'cat.role-playing': 'Ролевые',
    'cat.sci-fi': 'Фантастика',
    'cat.screenshot': 'Скриншоты',
    'cat.semi-realistic': 'Полуреалистичные',
    'cat.server-utility': 'Утилиты для серверов',
    'cat.shadows': 'Тени',
    'cat.simplistic': 'Простые',
    'cat.small-light': 'Маленькие / лёгкие',
    'cat.social': 'Социальные',
    'cat.storage': 'Хранение',
    'cat.tech': 'Технологии',
    'cat.technology': 'Технологии',
    'cat.teleportation': 'Телепортация',
    'cat.themed': 'Тематические',
    'cat.traditional': 'Традиционные',
    'cat.transportation': 'Транспорт',
    'cat.technology-item-fluid-energy-transport': 'Перенос предметов, жидкостей и энергии',
    'cat.tweaks': 'Настройки игры',
    'cat.twitch-integration': 'Интеграция с Twitch',
    'cat.utility': 'Утилиты',
    'cat.utility-qol': 'Утилиты и удобство',
    'cat.vanilla-like': 'В духе ванили',
    'cat.website-administration': 'Администрирование сайтов',
    'cat.world-biomes': 'Биомы',
    'cat.world-dimensions': 'Измерения',
    'cat.world-editing-and-management': 'Редактирование миров',
    'cat.world-generators': 'Генераторы миров',
    'cat.world-ores-resources': 'Руды и ресурсы',
    'cat.world-structures': 'Постройки',
    'cat.world-gen': 'Генерация миров',
    'cat.worldgen': 'Генерация миров',
    'discover.anyLoader': 'Любой загрузчик',
    'discover.autoLoader': 'Автоматически совместимый',
    'discover.sortBy': 'Сортировать по',
    'discover.pageSize': 'Результатов на странице',
    'discover.source.live': 'Актуальные данные',
    'discover.context.label': 'Прямая установка',
    'discover.context.note': 'Каждая установка пойдёт прямо в этот экземпляр, без промежуточных меню.',
    'discover.context.back': 'Вернуться к экземпляру',
    'discover.installDirect': 'Установить здесь',
    'discover.installingDirect': 'Установка...',
    'discover.queued': 'В очереди',
    'discover.dep.one': '+{n} зависимость',
    'discover.dep.few': '+{n} зависимости',
    'discover.dep.other': '+{n} зависимостей',
    'discover.skipped.one': '{n} пропущена (нет совместимой версии)',
    'discover.skipped.few': '{n} пропущены (нет совместимой версии)',
    'discover.skipped.other': '{n} пропущено (нет совместимой версии)',
    'discover.present.one': '{n} уже установлена',
    'discover.present.few': '{n} уже установлены',
    'discover.present.other': '{n} уже установлено',
    'status.installingMods.one': 'Установка {count} мода',
    'status.installingMods.few': 'Установка {count} модов',
    'status.installingMods.other': 'Установка {count} модов',
    'status.installingItems.one': 'Установка {count} элемента',
    'status.installingItems.few': 'Установка {count} элементов',
    'status.installingItems.other': 'Установка {count} элементов',
    'discover.installDirectError': 'Не удалось установить проект в этот экземпляр.',
    'discover.installedDirect': 'Установка завершена',
    'discover.installedDirectMessage': '{project} ({version}) установлен в {instance}.',
    'discover.installed': 'Установлено',
    'curseforge.noDistribution': 'Этот проект нельзя скачать через лаунчер: автор разрешил его только на сайте или в приложении CurseForge. Скачайте файл вручную и используйте «Загрузить файл» в Центре управления.',
    'curseforge.webOnly': 'Только на сайте',
    'curseforge.openSite': 'Открыть в CurseForge',
    'compat.installAnyway': 'Всё равно установить',
    'compat.forceTag': 'Только другие версии',
    'compat.warnTitle': 'Установка без прямой совместимости',
    'compat.warnMessage': '«{title}» совместим только до {packVersions}, а ваш экземпляр — {instanceVersion}. Будет установлена самая новая версия ({packVersion}), которая может не работать или иметь визуальные ошибки.',
    'compat.confirmAnyway': 'Установить всё равно',
    'twin.title': 'Установить из Modrinth',
    'twin.message': '«{title}» заблокировал загрузки через API CurseForge, но {author} публикует его на Modrinth как «{twin}». Установить версию из Modrinth в ваш экземпляр?',
    'twin.confirm': 'Установить из Modrinth',
    'twin.finding': 'Поиск на Modrinth...',
    'twin.findButton': 'Искать на Modrinth',
    'twin.fromModrinth': 'Будет установлено из Modrinth (тот же проект, тот же автор, проверено).',
    'discover.search': 'Поиск на Modrinth...',
    'discover.version': 'Версия, напр.: 1.21.4',
    'discover.relevance': 'По соответствию',
    'discover.downloads': 'Загрузки',
    'discover.followers': 'Подписчики',
    'discover.updated': 'Обновлённые',
    'discover.newest': 'Новые',
    'discover.search.btn': 'Искать',
    'discover.ready': 'Готово к поиску модов и контента.',
    'discover.loading': 'Поиск на Modrinth...',
    'discover.error': 'Ошибка Modrinth',
    'discover.prev': 'Назад',
    'discover.next': 'Далее',
    'discover.type.all': 'Всё',
    'discover.type.mod': 'Моды',
    'discover.type.modpack': 'Модпаки',
    'discover.type.resourcepack': 'Ресурспаки',
    'discover.type.shader': 'Шейдеры',
    'discover.type.datapack': 'Датапаки',
    'discover.type.plugin': 'Плагины',
    'discover.type.modSingle': 'Мод',
    'discover.type.modpackSingle': 'Модпак',
    'discover.type.resourcepackSingle': 'Ресурспак',
    'discover.type.shaderSingle': 'Шейдер',
    'discover.project': 'Проект',
    'discover.by': 'автор: {author}',
    'discover.install': 'Установить',
    'discover.view': 'Открыть',
    'instances.title': 'Экземпляры',
    'instances.subtitle': 'Выберите игровой профиль.',
    'instances.summary.total': 'Всего',
    'instances.summary.modded': 'С загрузчиком',
    'instances.summary.visible': 'Видимые',
    'instances.library.label': 'Библиотека',
    'instances.library.title': 'Ваши установки',
    'instances.empty': 'Установок пока нет. Создайте первую, чтобы начать.',
    'instances.search': 'Поиск экземпляра...',
    'instances.add': 'Добавить установку',
    'instances.import': 'Импорт модпака',
    'instances.importDesc': 'Загрузите файл или перенесите экземпляры из другого лаунчера',
    'instances.uploadFile': 'Загрузить файл',
    'instances.importing': 'Импорт...',
    'instances.importSuccess': 'Модпак импортирован: {name}',
    'instances.importError': 'Не удалось импортировать модпак',
    'instances.importInvalid': 'Файл не является корректным .mrpack или .zip',
    'instances.open': 'Открыть',
    'instances.current': 'Текущий',
    'account.title': 'Аккаунты',
    'account.offline': 'Текущий офлайн-аккаунт',
    'account.none': 'Нет аккаунта',
    'account.ms.section': 'Аккаунты Microsoft',
    'account.offline.section': 'Офлайн-аккаунты',
    'account.add': 'Добавить',
    'account.placeholder': 'Новое офлайн-имя',
    'account.ms.login': 'Войти через Microsoft',
    'account.ms.opening': 'Открываем Microsoft...',
    'account.ms.waiting': 'Ожидание входа...',
    'account.ms.none': 'Аккаунты Microsoft не добавлены.',
    'account.ms.premium': 'Microsoft · Premium',
    'account.ms.active': '· Активен',
    'account.offline.active': '· Активен',
    'account.offlineNotice': 'Офлайн-режим не проверяет лицензию Minecraft. Minecraft: Java Edition — платная игра. Чтобы заходить на большинство онлайн-серверов, нужна учётная запись Microsoft с купленной игрой.',
    'account.offlineNotice.ok': 'Понятно',
    'confirm.delete.account': 'Удалить аккаунт «{name}»? Это действие нельзя отменить.',
    'confirm.logout.ms': 'Выйти из этого аккаунта Microsoft? Чтобы снова им пользоваться, придётся войти заново.',
    'confirm.delete': 'Удалить',
    'settings.recovered': 'Файл настроек был повреждён. Восстановлена последняя рабочая копия.',
    'instances.loadError': 'Не удалось загрузить экземпляры.',
    'instance.cfUpdatesError': 'Не удалось проверить обновления CurseForge.',
    'msg.closeMinecraftConfirm': 'Закрыть Minecraft для «{name}»? Несохранённые изменения в игре будут потеряны.',
    'settings.prepare.timeout': 'Подготовка занимает слишком много времени. Проверьте экземпляр позже.',
    'settings.prepare.cancelled': 'Ожидание отменено: подготовка продолжается в фоне.',
    'settings.recoveredReset': 'Файл настроек был повреждён, а рабочей копии не нашлось. Настройки сброшены к значениям по умолчанию.',
    'notice.accounts': 'Не удалось прочитать учётные записи: их отложили в сторону. Войдите в аккаунт снова.',
    'notice.manifest': 'Реестр контента «{name}» был повреждён; он восстановлен из копии.',
    'notice.manifestReset': 'Реестр контента «{name}» был повреждён; он сброшен.',
    'instance.exportSkipped': 'Экспортировано: {name}. Не включено файлов: {count}: {files}',
    'instance.repaired': 'Данные экземпляра «{name}» были повреждены. Восстановлена последняя рабочая копия.',
    'instance.damaged': 'Данные экземпляра «{name}» повреждены, и резервной копии для восстановления нет.',
    'confirm.cancel': 'Отмена',
    'settings.cache.purgeConfirm': 'Временные файлы и кэш лаунчера будут удалены. Сборки и миры не затрагиваются. Продолжить?',
    'settings.cache.purgeConfirmOk': 'Очистить кэш',
    'settings.reset.confirm': 'Все настройки вернутся к значениям по умолчанию (память, разрешение, тема, фон…). Сборки и аккаунты не затрагиваются. Продолжить?',
    'settings.reset.confirmOk': 'Сбросить',
    'confirm.title': 'Подтверждение',
    'app.ready': 'Готово',
    'app.launchError': 'Не удалось запустить Minecraft',
    'app.minecraftStarting': 'Запуск Minecraft...',
    'app.playing': 'Игра запущена...',
    'app.downloadingFiles': 'Загрузка файлов...',
    'app.close': 'Закрыть',
    'app.window.minimize': 'Свернуть окно',
    'app.window.maximize': 'Развернуть окно',
    'app.window.close': 'Закрыть окно',
    'sidebar.collapse': 'Свернуть боковую панель',
    'sidebar.expand': 'Развернуть боковую панель',
    'nav.main': 'Главное меню',
    'account.open': 'Открыть управление аккаунтами',
    'account.mode.offline': 'Офлайн-режим',
    'account.mode.microsoft': 'Аккаунт Microsoft',
    'account.ms.premiumStatus': 'Аккаунт Microsoft · Premium',
    'account.none.offline': 'Офлайн-аккаунтов нет.',
    'account.delete': 'Удалить аккаунт',
    'account.selected': 'Выбран аккаунт: {name}',
    'account.name.required': 'Введите имя',
    'account.name.invalid': 'Неверное имя: от 3 до 16 букв, цифр или символ _',
    'account.exists': 'Аккаунт с таким именем уже есть',
    'account.added': 'Офлайн-аккаунт добавлен: {name}',
    'account.added.microsoft': 'Аккаунт добавлен: {name}!',
    'account.logout': 'Выйти',
    'time.now': 'Только что',
    'time.minutes': '{count} мин назад',
    'time.hours': '{count} ч назад',
    'time.days': '{count} дн. назад',
    'time.weeks': '{count} нед. назад',
    'time.months': '{count} мес. назад',
    'time.years': '{count} г. назад',
    'instance.label': 'Установка',
    'instance.title.fallback': 'Экземпляр',
    'instance.isolatedFolder': 'отдельная папка',
    'instance.controlCenter': 'Центр управления',
    'instance.managerHint': 'Управляйте контентом, файлами, мирами и журналами.',
    'instance.loaderLabel': 'Загрузчик',
    'instance.versionLabel': 'Версия',
    'instance.modsCount': 'Моды',
    'instance.worldsCount': 'Миры',
    'instance.quickFolders': 'Быстрый доступ',
    'instance.play': 'Играть',
    'instance.refresh': 'Обновить',
    'instance.discover': 'Обзор',
    'instance.content': 'Контент',
    'instance.folders': 'Папки',
    'instance.worlds': 'Миры',
    'instance.logs': 'Журналы',
    'instance.openFolder': 'Открыть папку',
    'instance.openInstanceFolder': 'Открыть папку экземпляра',
    'instance.openMods': 'Открыть моды',
    'instance.minecraftLogs': 'Журналы Minecraft',
    'instance.launcherLogs': 'Журналы лаунчера',
    'instance.selectedStatus': 'Экземпляр: {name}',
    'instance.folderOpened': 'Папка экземпляра открыта',
    'instance.folderOpen': 'Папка открыта',
    'instance.modUpdated': 'Мод обновлён',
    'instance.emptyMods': 'В этом экземпляре пока нет модов',
    'instance.emptyWorlds': 'В этом экземпляре нет сохранённых миров',
    'instance.emptyLogs': 'Журналов пока нет',
    'instance.active': 'Включён',
    'instance.disabled': 'Выключен',
    'instance.enable': 'Включить',
    'instance.disable': 'Выключить',
    'instance.additionalContent': 'Дополнительный контент',
    'instance.searchContent': 'Поиск среди проектов ({count})...',
    'instance.uploadFiles': 'Загрузить файлы',
    'instance.browseContent': 'Найти контент',
    'instance.filter': 'Фильтр',
    'instance.filterAll': 'Все',
    'instance.filterMods': 'Моды',
    'instance.filterResourcepacks': 'Ресурспаки',
    'instance.filterShaders': 'Шейдеры',
    'instance.filterDatapacks': 'Датапаки',
    'instance.updatesOnly': 'Только обновления',
    'instance.updateAll': 'Обновить всё',
    'instance.colProject': 'Проект',
    'instance.colVersion': 'Версия',
    'instance.colActions': 'Действия',
    'instance.selectAll': 'Выбрать всё',
    'instance.selectedCount': 'Выбрано: {count}',
    'instance.uploaded': 'Загружено',
    'instance.uploadedHint': 'Файл загружен вручную: проект не связан',
    'instance.unknownVersion': 'Неизвестно',
    'instance.seeVersions': 'Все версии проекта',
    'instance.updateAvailable': 'Есть совместимое обновление: {version}. Нажмите, чтобы обновить',
    'instance.versionsHint': 'Выберите версию для установки (сначала совместимые с экземпляром).',
    'instance.viewOnModrinth': 'Открыть на Modrinth',
    'instance.copyName': 'Копировать имя файла',
    'instance.deleteConfirm': 'Удалить {name} из экземпляра?',
    'instance.deleteBulkConfirm': 'Удалить файлы ({count}) из экземпляра?',
    'instance.deleted': 'Контент удалён',
    'instance.uploading': 'Выбор файлов...',
    'instance.uploadedOk': 'Загружено файлов: {count}',
    'instance.uploadSkipped': '(пропущено: {count}; неподходящий тип или размер, либо файл уже есть)',
    'instance.uploadIsModpack': '«{file}» — это целый модпак: установите его из раздела «Обзор», а не загружайте по одному файлу',
    'instance.uploadSkipType': '«{file}» нельзя загрузить: допустимы только .jar, .zip и .mrpack',
    'instance.uploadSkipNotLocal': '«{file}» находится не на локальном диске: скопируйте его на компьютер и перетащите снова',
    'instance.uploadSkipTooLarge': '«{file}» больше максимального размера (2 ГиБ)',
    'instance.uploadSkipUnknown': '«{file}» не распознан как мод, ресурспак, шейдер или датапак',
    'instance.uploadSkipUnreadable': '«{file}» не удалось прочитать как ZIP-архив',
    'instance.dropHint': 'Перетащите сюда файлы .jar, .zip или .mrpack',
    'instance.dropEmpty': 'Не удалось прочитать файлы из перетаскивания',
    'instance.dropFolder': 'Папки не загружаются: перетащите отдельные файлы',
    'instance.updating': 'Обновление {name}...',
    'instance.updatedOk': 'Обновлено: {name}',
    'instance.updateError': 'Не удалось обновить',
    'instance.updatingAll': 'Обновление проектов: {count}...',
    'instance.updatedAll': 'Обновлено проектов: {count}',
    'instance.updatedAllPartial': 'Обновлено проектов: {count}, не обновлено: {failed}. {reason}',
    'instance.loaderRaised': '{loader} обновлён с {from} до {to}: этого требуют ваши моды.',
    'instance.heldBack': 'Модов, оставшихся на новейшей версии, совместимой с вашим загрузчиком: {count}.',
    'instance.noUpdates': 'Всё актуально',
    'instance.modsProblems': 'Игра не запустится: конфликтов между модами — {count}.',
    'instance.modsProblemsTitle': 'Несовместимые моды',
    'instance.modsProblemsHint': 'Отключите один из двух модов или установите нужную версию.',
    'instance.modsProblemsOk': 'Понятно',
    'instance.updatesFound': 'Совместимых обновлений: {count}',
    'instance.sortBy': 'Сортировка',
    'instance.sortName': 'Имя (А–Я)',
    'instance.sortRecent': 'Недавние',
    'instance.sortSize': 'Размер',
    'instance.updateVersion': 'Обновить версию',
    'instance.searchVersion': 'Поиск версии...',
    'instance.showIncompatible': 'Показать несовместимые',
    'instance.hideIncompatible': 'Скрыть несовместимые',
    'instance.updateTo': 'Обновить до {version}',
    'instance.updateWarning': 'Обновление может сломать экземпляр. Сначала посмотрите список изменений и сделайте резервную копию.',
    'instance.noChangelog': 'Для этой версии нет списка изменений.',
    'instance.changelogTitle': 'Список изменений',
    'instance.current': 'Текущий',
    'instance.consoleTab': 'Консоль',
    'instance.consoleIdle': 'Запустите экземпляр кнопкой «Играть», чтобы увидеть журнал в реальном времени.',
    'instance.console.live': 'В реальном времени',
    'instance.console.stopped': 'Остановлено',
    'instance.console.lines': 'Строк: {count}',
    'instance.console.follow': 'Следовать',
    'instance.console.copy': 'Копировать',
    'instance.console.copied': 'Консоль скопирована',
    'instance.console.clear': 'Очистить',
    'instance.updatedAt': 'Обновлено: {date}',
    'instance.world': 'Мир',
    'instance.folder.root': 'Экземпляр',
    'instance.folder.saves': 'Миры',
    'instances.use': 'Выбрать',
    'instances.lastSelected': 'Выбран последним',
    'instances.stable': 'Стабильный',
    'instances.modFriendly': 'Подходит для многих модов',
    'instances.oldModpacks': 'Подходит для старых модпаков',
    'discover.loaded': 'Результаты загружены',
    'discover.noResults': 'Ничего не найдено. Попробуйте другой запрос.',
    'discover.loadingResults': 'Загрузка результатов...',
    'discover.searchFailed': 'Не удалось выполнить поиск на Modrinth.',
    'discover.openingProject': 'Открываем проект на Modrinth',
    'discover.noDescription': 'Без описания.',
    'discover.resultsSummary': '{start}–{end} из {total}',
    'discover.pageSummary': 'Страница {page} из {pages}',
    'home.title': 'Главная',
    'home.optimized.title': 'Создать оптимизированную установку',
    'home.optimized.loading': 'Keo Optimized · загрузка с Modrinth...',
    'home.optimized.meta': 'Keo Optimized · автор: {creator} · загрузок: {downloads}',
    'home.optimized.fallbackDesc': 'Сборка оптимизации для повышения FPS с сохранением ванильного вида.',
    'home.optimized.versionUnknown': 'Последняя',
    'home.optimized.loadError': 'Не удалось загрузить Keo Optimized с Modrinth.',
    'home.optimized.notFound': 'Keo Optimized не найден на Modrinth.',
    'home.search.mods': 'Поиск модов...',
    'home.search.resourcepacks': 'Поиск ресурспаков...',
    'home.search.datapacks': 'Поиск датапаков...',
    'home.search.shaders': 'Поиск шейдеров...',
    'home.search.content': 'Поиск контента...',
    'home.sort.label': 'Сортировать по',
    'home.sort.relevance': 'Сортировка: по соответствию',
    'home.sort.downloads': 'Сортировка: по загрузкам',
    'home.sort.followers': 'Сортировка: по подписчикам',
    'home.sort.updated': 'Сортировка: по обновлению',
    'home.sort.newest': 'Сортировка: новые',
    'home.limit.label': 'Результатов на странице',
    'home.limit': 'Показывать: {count}',
    'home.prevPage': 'Предыдущая страница',
    'home.nextPage': 'Следующая страница',
    'home.noCompatible': 'Для этой установки нет совместимого контента.',
    'home.loadingContent': 'Загрузка контента...',
    'home.searchFailed': 'Не удалось найти контент.',
    'home.loadedFor': 'Загружено: {type} для {version}',
    'home.vanillaModsWarning': 'Эта установка — ванильная (без модов). Создайте установку с Fabric, Forge или похожим загрузчиком, чтобы ставить моды.',
    'home.installing': 'Установка...',
    'home.installingRelease': 'Установка стабильной версии {title}',
    'home.installed': 'Установлено: {name}',
    'install.title': 'Установить контент',
    'install.titleProject': 'Установить {title}',
    'install.any': 'Любой',
    'install.destination': 'Куда установить',
    'install.destination.downloads': 'Скачать на компьютер',
    'install.destination.instance': 'Установка в лаунчере',
    'install.destination.newInstance': 'Новый экземпляр',
    'install.destination.downloadsShort': 'На компьютер',
    'install.localPath': 'Путь',
    'install.localPath.placeholder': 'Папка для загрузки',
    'install.browse': 'Обзор…',
    'install.pickFolder': 'Выберите папку для загрузки',
    'install.instance': 'Установка',
    'install.compatibleVersions': 'Совместимые версии',
    'install.versions': 'Версии',
    'install.note': 'Выберите версию, загрузчик и место установки.',
    'install.cancel': 'Отмена',
    'install.install': 'Установить',
    'install.download': 'Скачать',
    'install.downloading': 'Загрузка...',
    'install.installing': 'Установка...',
    'install.loadingVersions': 'Загрузка версий...',
    'install.loadingModpackVersions': 'Загрузка версий модпака...',
    'install.searchingCompatible': 'Поиск совместимых версий...',
    'install.checkingCompatibility': 'Проверка совместимости...',
    'install.noModpackVersions': 'Для этого модпака нет доступных версий.',
    'install.noCompatible': 'Нет версий, совместимых с этой комбинацией.',
    'install.noCompatibleNote': 'Не совместимо с этой версией или загрузчиком.',
    'install.noLoaders': 'Эта версия не указывает совместимые загрузчики.',
    'install.noVersions': 'Нет совместимых версий.',
    'install.availableVersions': 'Доступных версий: {count}.',
    'install.compatibleFound': 'Найдено совместимых версий: {count}.',
    'install.pickVersion': 'Сначала выберите совместимую версию',
    'install.done': 'Готово: {path}',
    'install.downloaded': 'Скачано в «Загрузки»',
    'install.installedLauncher': 'Установлено в лаунчер',
    'create.title': 'Создать экземпляр',
    'create.snapshots': 'Показывать снапшоты (тестовые версии)',
    'create.baseDeps': 'Устанавливать {name} автоматически',
    'msg.javaNone': 'Java не найдена',
    'msg.javaPathSaveError': 'Не удалось сохранить путь к Java',
    'msg.javaPathBrowseError': 'Не удалось выбрать путь к Java',
    'msg.javaDetectError': 'Не удалось определить Java',
    'msg.javaDownloading': 'Загрузка Java {major}...',
    'msg.javaInstallError': 'Не удалось установить Java',
    'msg.javaInstallErrorMajor': 'Не удалось установить Java {major}.',
    'msg.dataFolderError': 'Не удалось открыть папку с данными',
    'msg.cachePurgeFailed': 'Не удалось очистить кэш',
    'msg.cachePurgeError': 'Не удалось очистить кэш',
    'msg.backgroundClearError': 'Не удалось убрать фоновое изображение',
    'msg.settingsValidateError': 'Не удалось проверить настройки',
    'msg.settingsReadOnly': 'Настройки из более новой версии: только чтение, ничего не сохраняется.',
    'msg.settingsCorrupt': 'Повреждённые настройки сохранены в резервную копию ({bak}). Ничего не сохранено.',
    'msg.settingsNotPersisted': 'Изменения не сохранены основным процессом.',
    'msg.javaPathNotSaved': 'Не удалось сохранить путь к Java (не сохранено)',
    'msg.settingsNotSaved': 'Не удалось сохранить настройки (не сохранено)',
    'msg.settingsResetError': 'Не удалось восстановить настройки',
    'msg.genericFail': 'Не удалось: {error}',
    'msg.githubFail': 'Не удалось проверить GitHub',
    'msg.upToDate': 'Обновлений нет',
    'msg.errorPrefix': 'Ошибка: {error}',
    'msg.versionsLoadFail': 'Не удалось загрузить версии',
    'msg.rollbackError': 'Ошибка отката: {error}',
    'msg.searchingPrevious': 'Ищем предыдущую версию...',
    'msg.noPrevious': 'Предыдущая версия не найдена',
    'msg.downgradeError': 'Не удалось вернуться к предыдущей версии: {error}',
    'msg.backToTag': 'Вернуться к {tag} ({source})',
    'msg.sourceStored': 'ранее установленная версия',
    'msg.sourceGithub': 'предыдущая на GitHub',
    'msg.noPreviousAvailable': 'Предыдущая версия недоступна',
    'msg.instanceStillOpen': 'Minecraft «{name}» всё ещё открыт (PID {pid}), проверить нельзя. Закройте его через Диспетчер задач.',
    'msg.minecraftClosed': 'Minecraft закрыт.',
    'msg.minecraftCloseFailed': 'Не удалось закрыть Minecraft.',
    'msg.skins3dError': '⚠️ Ошибка 3D. Используется 2D-вид.',
    'msg.saveFailed': 'Не удалось сохранить',
    'msg.alreadyUpToDate': 'Уже обновлено.',
    'msg.pickValidPack': 'Выберите файл .mrpack или .zip.',
    'msg.downloadingMods': 'Загрузка модов...',
    'msg.skinTooLarge': 'Скин слишком большой для отправки в главный процесс.',
    'msg.instanceStillOpenConfirm': 'Minecraft «{name}» всё ещё открыт из предыдущей сессии лаунчера. Закрыть его сейчас? Несохранённые изменения в игре будут потеряны.',
    'discover.cf.keyTitle': 'CurseForge требует API-ключ',
    'discover.cf.keyDesc': 'Ключ хранится в зашифрованном виде через safeStorage, никогда не в открытом тексте. Вставьте его один раз.',
    'settings.beta.desc': 'Бета-канал с автообновлением. В нём могут быть ошибки; лаунчер сам не возвращается к предыдущей версии.',
    'settings.store.desc': 'Обновления приходят через Microsoft Store. Чтобы сообщить о неприемлемом содержимом мода или модпака или о проблеме, нажмите кнопку или напишите на KindyrSupport@gmail.com.',
    'settings.store.report': 'Сообщить о содержимом или проблеме',
    'settings.discord.status': 'Показываем статус в Discord',
    'skins.search': 'Искать',
    'skins.viewer.loading': 'Загрузка...',
    'skins.viewer.pickOne': 'ВЫБЕРИТЕ СКИН',
    'create.minecraftVersion': 'Версия Minecraft',
    'create.searchVersion': 'Поиск версии...',
    'create.note': 'Выберите загрузчик и версию.',
    'create.create': 'Создать установку',
    'create.loadingVersions': 'Загрузка версий...',
    'create.compatibleVersions': 'Совместимых версий: {count}.',
    'create.pickVersion': 'Сначала выберите версию',
    'create.created': 'Установка создана: {name}',
    'create.creating': 'Создание...',
    'create.choice.title': 'С чего начнём?',
    'create.choice.modpack': 'Начать с модпака',
    'create.choice.modpackDesc': 'Готовая сборка из Modrinth или файл .mrpack или .zip',
    'create.choice.custom': 'Своя установка',
    'create.choice.customDesc': 'Выберите загрузчик и версию Minecraft',
    'create.choice.search': 'Найти модпаки',
    'create.choice.searchDesc': 'Из Modrinth, готово к установке',
    'create.choice.importFile': 'Импорт файла .mrpack или .zip',
    'create.choice.importFileDesc': 'Файл уже скачан',
    'create.choice.importExternal': 'Импорт из другого лаунчера',
    'create.choice.importExternalDesc': 'Prism, CurseForge, Modrinth, SKLauncher или официальный',
    'external.title': 'Импорт из другого лаунчера',
    'external.pickLauncher': 'Выберите лаунчер',
    'external.pickSubtitle': 'Укажите, где лежат ваши экземпляры',
    'external.notFound': 'Не найден',
    'external.manualFolder': 'Выбрать папку вручную',
    'external.backLaunchers': 'Лаунчеры',
    'external.instances': 'Найденные экземпляры',
    'external.noInstances': 'В этой папке экземпляры не найдены.',
    'external.selectAll': 'Все',
    'external.selectNone': 'Ни одного',
    'external.unsupported': 'Не поддерживается',
    'external.sharedWarning': 'Выбрано {n}: они используют одну папку, и она будет скопирована для каждого. Всего: {size}.',
    'external.totalSize': 'Всего: {size}',
    'external.selected': 'Выбрано: {n}',
    'external.importSelected': 'Импортировать выбранное',
    'external.importing': 'Импорт...',
    'external.cancel': 'Отмена',
    'external.importCancelled': 'Импорт отменён.',
    'external.importDone': 'Готово: импортировано {ok}, с ошибкой {fail}.',
    'external.detectError': 'Не удалось найти лаунчеры.',
    'external.launcher.prism': 'Prism Launcher',
    'external.launcher.curseforge': 'CurseForge',
    'external.launcher.modrinth': 'Приложение Modrinth',
    'external.launcher.sklauncher': 'SKLauncher',
    'external.launcher.official': 'Официальный Minecraft',
    'external.desc.prism': 'Импорт экземпляров из Prism Launcher',
    'external.desc.curseforge': 'Импорт экземпляров из приложения CurseForge',
    'external.desc.modrinth': 'Импорт экземпляров из приложения Modrinth',
    'external.desc.sklauncher': 'Импорт экземпляров из SKLauncher',
    'external.desc.official': 'Импорт профилей из официального лаунчера Minecraft',
    'external.chooseFolder': 'Выбрать папку...',
    'external.instancesTitle': 'Экземпляры',
    'external.profilesTitle': 'Профили',
    'external.clear': 'Очистить',
    'external.continue': 'Продолжить',
    'create.back': 'Назад',
    'create.name': 'Название',
    'create.gameVersion': 'Версия игры',
    'create.loaderVersion': 'Версия загрузчика',
    'create.channel.stable': 'Стабильная',
    'create.channel.latest': 'Последняя',
    'create.channel.other': 'Другая',
    'create.channel.release': 'Релиз',
    'create.channel.beta': 'Бета',
    'create.channel.alpha': 'Альфа',
    'create.otherPlaceholder': '0.16.9',
    'create.badLoaderVersion': 'Укажите версию загрузчика',
    'create.icon.upload': 'Загрузить',
    'create.icon.random': 'Случайный',
    'create.icon.customize': 'Настроить',
    'create.icon.browseError': 'Не удалось выбрать значок',
    'settings.java.auto': 'Автоматически',
    'settings.java.none': 'Без Java',
    'settings.java.unknown': 'Неизвестно',
    'settings.java.loadError': 'Не удалось загрузить установки Java: {error}',
    'settings.java.renderError': 'Не удалось отобразить установки Java',
    'settings.java.saveError': 'Не удалось сохранить путь к Java',
    'settings.java.browseError': 'Не удалось найти путь к Java',
    'settings.java.detected': 'Java {major} найдена',
    'settings.java.detectError': 'Не удалось найти Java',
    'settings.java.downloading': 'Загрузка Java {major}...',
    'settings.java.installed': 'Java {major} установлена',
    'settings.java.installError': 'Не удалось установить Java',
    'settings.dataRoot.openError': 'Не удалось открыть папку с данными',
    'settings.cache.purgeFailed': 'Не удалось очистить временные файлы',
    'settings.cache.purgeError': 'Ошибка очистки временных файлов',
    'settings.background.loadFailed': 'Не удалось загрузить изображение',
    'settings.background.pickError': 'Ошибка выбора фонового изображения',
    'settings.background.clearError': 'Ошибка удаления фонового изображения',
    'settings.validation.username': 'Неверное офлайн-имя: от 3 до 16 букв, цифр или символ _',
    'settings.validation.ram': 'Неверная память: укажите, например, 2048, 4096M или 4G',
    'settings.validation.ramOrder': 'Минимум памяти не может быть больше максимума',
    'settings.validation.error': 'Ошибка проверки настроек',
    'settings.saveError': 'Не удалось сохранить настройки',
    'settings.readError': 'Не удалось прочитать настройки. Повторная попытка…',
    'settings.unsavedChanges': 'В настройках есть несохранённые изменения. Выйти без сохранения?',
    'settings.unsavedLeave': 'Выйти без сохранения',
    'skins.applyConfirm': 'Применение этого скина заменит текущий скин вашего аккаунта Microsoft. Продолжить?',
    'skins.applyConfirmOk': 'Применить скин',
    'skins.fileTooLarge': 'Изображение превышает максимальный размер (5 МБ).',
    'terms.title': 'Условия использования',
    'terms.text': 'Перед использованием Kindyr прочитайте и примите Условия использования и Политику конфиденциальности. Если вы не согласны, закройте приложение.',
    'terms.linkTerms': 'Условия использования',
    'terms.linkPrivacy': 'Политика конфиденциальности',
    'terms.accept': 'Принимаю',
    'terms.exit': 'Выход',
    'terms.saveError': 'Не удалось сохранить согласие. Попробуйте ещё раз.',
    'terms.openError': 'Не удалось открыть ссылку.',
    'onboarding.title': 'Добро пожаловать в Kindyr',
    'onboarding.step': 'Шаг {current} из {total}',
    'onboarding.back': 'Назад',
    'onboarding.next': 'Далее',
    'onboarding.account.title': 'Выберите аккаунт',
    'onboarding.account.desc': 'Выберите, как вы будете играть в этом лаунчере.',
    'onboarding.account.ms': 'Аккаунт Microsoft',
    'onboarding.account.msDesc': 'Официальный вход · премиум-серверы',
    'onboarding.account.msHint': 'Войдите, чтобы продолжить.',
    'onboarding.account.offline': 'Офлайн-режим',
    'onboarding.account.offlineDesc': 'Без аккаунта · только серверы без проверки',
    'onboarding.account.name': 'Ваше игровое имя',
    'onboarding.account.nameHint': 'От 3 до 16 букв, цифр или символов _.',
    'onboarding.theme.title': 'Выберите тему',
    'onboarding.theme.desc': 'Это можно изменить в любой момент в настройках.',
    'onboarding.theme.midnightDesc': 'Глубокий синий, классика Kindyr',
    'onboarding.theme.navyDesc': 'Тёмный, компактный, с высоким контрастом',
    'onboarding.theme.azureDesc': 'Ярче и электричнее',
    'onboarding.theme.forestDesc': 'Тёмно-зелёный и спокойный',
    'onboarding.theme.crimsonDesc': 'Насыщенный красный на тёмном фоне',
    'onboarding.theme.emberDesc': 'Тёплые оттенки жжёного оранжевого',
    'onboarding.theme.grapeDesc': 'Глубокий фиолетовый',
    'onboarding.theme.steelDesc': 'Светлый, чистый и строгий',
    'onboarding.theme.oscuroDesc': 'Почти чёрный серый, без свечения',
    'onboarding.lang.title': 'Выберите язык',
    'onboarding.lang.desc': 'Интерфейс сразу переключится.',
    'onboarding.terms.title': 'Условия и конфиденциальность',
    'onboarding.terms.desc': 'Прочитайте полные тексты перед продолжением.',
    'onboarding.terms.tabs': 'Юридические документы',
    'onboarding.terms.loading': 'Загрузка текста...',
    'onboarding.terms.loadError': 'Не удалось загрузить текст. Попробуйте ещё раз.',
    'onboarding.terms.accept': 'Принять Условия использования и Политику конфиденциальности',
    'terms.requiredToPlay': 'Примите Условия использования, чтобы играть.',
    'settings.gate.title': 'Не удаётся прочитать настройки',
    'settings.gate.desc': 'Kindyr должен прочитать свои настройки, чтобы узнать, приняты ли Условия использования. Попытка повторяется сама каждые несколько секунд; до тех пор лаунчером пользоваться нельзя.',
    'settings.gate.retry': 'Повторить сейчас',
    'onboarding.terms.retry': 'Повторить',
    'onboarding.terms.fallback': 'Их также можно прочитать в браузере:',
    'settings.resetError': 'Не удалось сбросить настройки',
    'skins.apply': 'Применить скин',
    'skins.kicker': 'ОБЛИК ИГРОКА',
    'skins.title': 'Скины',
    'skins.subtitle': 'Ищите, просматривайте и сохраняйте новый облик.',
    'skins.upload': 'Загрузить скин',
    'skins.saveFavorite': 'Сохранить в избранное',
    'skins.popular': 'Популярные',
    'skins.favorites': 'Избранное',
    'skins.uploadTab': 'Загрузка',
    'skins.featured': 'Избранные игроки',
    'skins.loading': 'Загрузка игроков...',
    'skins.searching': 'Поиск «{q}»...',
    'skins.searchResult': 'Результат — {name}',
    'skins.searchNotFound': 'Пользователь <strong>«{q}»</strong> не найден.<br>Проверьте, правильно ли введено имя.',
    'skins.sourcePopular': 'ПОПУЛЯРНЫЙ',
    'skins.sourceSearch': 'ПОИСК',
    'skins.sourceFavorite': 'ИЗБРАННОЕ',
    'skins.sourceUpload': 'СВОЙ',
    'skins.sourceEquipped': 'НАДЕТ',
    'skins.equipped': 'Надетый скин — ваш текущий скин Premium',
    'skins.modelClassic': 'CLASSIC',
    'skins.modelSlim': 'SLIM',
    'skins.view2dActive': '✓ Включён вид 2D',
    'skins.skinLoaded': '✓ Скин загружен',
    'skins.skinLoadError': '❌ Не удалось загрузить скин',
    'skins.viewerNotInitialized': '❌ Просмотрщик не запущен',
    'skins.skinApplied': '✓ Скин применён. Он будет виден в игре.',
    'skins.skinSavedLocal': '✓ Сохранено на этом компьютере (видно только вам).',
    'skins.tryAgain': 'попробуйте ещё раз',
    'skins.applying': 'Применение...',
    'skins.favoriteSaved': '★ Сохранено в избранное',
    'skins.noFavorites': 'Избранных скинов пока нет.<br>Отметьте скин ★, чтобы сохранить его здесь.',
    'skins.myFavorites': 'Мои избранные ({count})',
    'skins.dragDrop': 'Перетащите свой скин сюда',
    'skins.dragRotate': 'Перетащите, чтобы повернуть',
    'skins.orclick': 'или нажмите, чтобы выбрать файл<br>',
    'skins.fileSpec': '<span style="font-size:11px;color:#555">PNG · 64×64 или 64×32 пикс.</span>',
    'skins.pngOnly': 'Принимаются только файлы .png',
    'skins.previewReady': '✓ Просмотр готов. Нажмите «Применить скин».',
    'skins.selectSkin': 'Выберите скин, чтобы начать',
    'skins.webglUnavailable': '⚠️ WebGL недоступен. Используется вид 2D.',
    'skins.skinview3dUnavailable': '⚠️ Просмотрщик 3D недоступен. Используется вид 2D.',
    'skins.error3d': '⚠️ Ошибка 3D. Используется вид 2D.',
    'skins.skinview3dLoadError': '❌ Не удалось загрузить 3D-просмотрщик. Проверьте подключение к интернету.',
    'status.downloading': 'Загрузка {percent}%',
    'status.preparing': 'Подготовка игры',
    'status.playing': 'Игра запущена',
    'status.error': 'Ошибка: {reason}',
    'status.reason.launch': 'не удалось открыть игру',
    'discover.subtitle.curseforge': 'Смотрите реальные проекты, опубликованные на CurseForge.',
    'create.ramMin': 'Минимум (МБ)',
    'create.ramMax': 'Максимум (МБ)',
  },
  pt: {
    'background.videoUnsupported': 'Não é possível reproduzir o vídeo de fundo. Usa-se o fundo padrão; no Linux pode faltar um codec do GStreamer.',
    'settings.kicker': 'CENTRAL DE CONTROLE',
    'settings.title': 'Configurações',
    'settings.subtitle': 'Personalize o launcher e os valores padrão.',
    'settings.reset': 'Restaurar',
    'settings.save': 'Salvar',
    'settings.tab.personalization': 'Personalização',
    'settings.tab.general': 'Geral',
    'settings.tab.resources': 'Recursos',
    'settings.language': 'Idioma',
    'settings.theme': 'Tema',
    'settings.theme.dark': 'Escuro',
    'settings.theme.light': 'Claro',
    'settings.theme.kindyr': 'Kindyr',
    'settings.theme.midnight': 'Midnight',
    'settings.theme.navy': 'Navy',
    'settings.theme.azure': 'Azure',
    'settings.theme.forest': 'Forest',
    'settings.theme.crimson': 'Crimson',
    'settings.theme.ember': 'Ember',
    'settings.theme.grape': 'Grape',
    'settings.theme.steel': 'Steel',
    'settings.background': 'Fundo personalizado',
    'settings.background.desc': 'Imagem de fundo da área principal do launcher.',
    'settings.background.pick': 'Escolher imagem',
    'settings.background.clear': 'Remover fundo',
    'settings.background.processing': 'Processando fundo...',
    'settings.background.applied': 'Fundo aplicado',
    'settings.background.error': 'Erro ao aplicar o fundo',
    'settings.defaults.ram': 'Memória padrão',
    'settings.defaults.ram.desc': 'Usada ao abrir o Minecraft, se você não mudar a memória manualmente.',
    'settings.ram.min': 'Mínima',
    'settings.ram.max': 'Máxima',
    'settings.javaArgs': 'Opções extras de Java',
    'settings.javaArgs.desc': 'Opções extras para o Java ao abrir o Minecraft. Separe com espaços.',
    'settings.java.title': 'Instalações de Java',
    'settings.java.desc': 'Caminho do Java para cada versão. Se ficar vazio, o launcher baixa o Java automaticamente ao jogar.',
    'settings.dataRoot': 'Pasta de dados',
    'settings.dataRoot.desc': 'Instâncias, Java baixado e arquivos do launcher.',
    'settings.storage': 'Espaço usado',
    'settings.storage.total': 'Total',
    'settings.storage.instances': 'Instâncias',
    'settings.storage.runtime': 'Java',
    'settings.storage.cache': 'Arquivos temporários',
    'settings.storage.refresh': 'Atualizar',
    'settings.downloads': 'Downloads',
    'settings.downloads.max': 'Downloads simultâneos',
    'settings.downloads.max.desc': 'Quantos arquivos o launcher pode baixar ao mesmo tempo.',
    'settings.cache.title': 'Arquivos temporários do launcher',
    'settings.cache.desc': 'Apaga dados guardados temporariamente e downloads de Java que não são mais usados.',
    'settings.cache.purge': 'Apagar arquivos temporários',
    'settings.prepare.title': 'Preparar instâncias',
    'settings.tab.game': 'Jogo',
    'settings.tab.java': 'Java e memória',
    'settings.tab.downloads': 'Downloads',
    'settings.tab.appearance': 'Aparência',
    'settings.tab.advanced': 'Avançado',
    'settings.onGameLaunch.title': 'Ao abrir o jogo',
    'settings.onGameLaunch.desc': 'O que o launcher faz enquanto você joga.',
    'settings.onGameLaunch.keep': 'Manter aberto',
    'settings.onGameLaunch.minimize': 'Minimizar',
    'settings.onGameLaunch.hide': 'Ocultar até fechar o jogo',
    'settings.gpu.title': 'Placa de vídeo (GPU)',
    'settings.gpu.desc': 'Com qual GPU o Minecraft abre em todas as instâncias. Cada instância pode escolher a sua. Só faz diferença em computadores com duas GPUs.',
    'settings.gpu.auto': 'Automática',
    'settings.gpu.high': 'Alto desempenho (dedicada)',
    'settings.gpu.low': 'Economia de energia (integrada)',
    'settings.gpu.detected': 'Detectadas: {names}',
    'instance.settings.gpuDesc': 'Com qual GPU esta instância abre.',
    'instance.settings.gpuGlobal': 'Usar a das Configurações ({value})',
    'settings.game.resolution.title': 'Resolução da janela',
    'settings.game.resolution.desc': 'Tamanho com que o Minecraft abre. Automática deixa o jogo decidir. Se uma instância tiver resolução própria, ela prevalece.',
    'settings.game.resolution.auto': 'Automática',
    'settings.game.resolution.width': 'Largura',
    'settings.game.resolution.height': 'Altura',
    'skins.searchInvalid': 'O nome deve ter de 3 a 16 caracteres: letras, números ou sublinhado.',
    'skins.searchFailed': 'Não foi possível buscar o usuário agora. Verifique sua conexão e tente de novo.',
    'skins.invalidImage': 'O arquivo não é uma imagem PNG válida.',
    'settings.ram.invalid': 'Valor inválido: use de 512 a 32768 MB (por exemplo 2048 ou 4G).',
    'settings.ram.minGtMax': 'A mínima não pode ser maior que a máxima.',
    'settings.game.resolution.error': 'Defina largura e altura juntas (largura de 320 a 7680, altura de 240 a 4320), ou deixe as duas vazias para automática.',
    'settings.game.fullscreen.title': 'Tela cheia',
    'settings.game.fullscreen.desc': 'Abre o Minecraft em tela cheia em vez de em uma janela.',
    'settings.baseDeps.title': 'Fabric API e QSL automáticos',
    'settings.baseDeps.desc': 'Ao criar uma instância de Fabric ou Quilt, instala a Fabric API (ou a QSL no Quilt). Assim a maioria dos mods funciona sem procurá-los à mão.',
    'instance.playAlso': 'Jogar também',
    'instance.openAnotherWindow': 'Abrir outra janela',
    'instance.closeMinecraft': 'Fechar Minecraft',
    'instance.closeMinecraftN': 'Fechar Minecraft ({n})',
    'instance.inGame': 'Em jogo',
    'instance.inGameN': 'Em jogo ×{n}',
    'status.playingMany': 'Jogando: {n} partidas',
    'status.orphansNote': 'Partidas abertas de uma sessão anterior: {n}.',
    'status.orphanPlaying': 'Em jogo (sessão anterior do launcher)',
    'msg.orphansCloseAllConfirm': 'Há {n} partidas do Minecraft abertas desde uma sessão anterior do launcher. Fechar todas agora? As alterações não salvas no jogo serão perdidas.',
    'settings.multiGame.title': 'Permitir várias partidas ao mesmo tempo',
    'settings.multiGame.desc': 'Abre mais de um Minecraft ao mesmo tempo. Com a mesma conta você não pode entrar duas vezes no mesmo servidor.',
    'settings.downloads.restart': 'Aplica-se ao reiniciar o launcher.',
    'settings.prepare.desc': 'Baixa o Java e o Minecraft ao criar ou instalar. A primeira abertura será instantânea. Usa mais espaço e internet.',
    'settings.prepare.on': 'Ativado',
    'settings.prepare.off': 'Desativado',
    'settings.prepare.preparing': 'Preparando {name}…',
    'settings.prepare.prepared': 'Instância pronta: {name}',
    'settings.prepare.failed': 'Não foi possível preparar {name}',
    'settings.discord.title': 'Status no Discord',
    'settings.discord.desc': 'Mostra no seu perfil do Discord que você está usando o Kindyr Launcher e o que está jogando. Só aparece enquanto o Discord estiver aberto.',
    'settings.discord.enabled': 'Ativado',
    'settings.discord.disabled': 'Desativado',
    'settings.discord.on': 'Mostrando o status no Discord',
    'settings.discord.off': 'Nada é mostrado no Discord',
    'settings.discord.connected': 'Conectado ao Discord',
    'settings.discord.notConnected': 'Sem conexão com o Discord (ele está aberto?)',
    'settings.discord.unconfigured': 'Falta configurar o Client ID',
    'instance.preparing': 'Preparando…',
    'instance.ready': 'Pronta',
    'nav.home': 'Início',
    'nav.instances': 'Instâncias',
    'nav.discover': 'Descobrir',
    'nav.skins': 'Skins',
    'nav.settings': 'Configurações',
    'home.recent': 'Instâncias recentes',
    'home.allInstances': 'Ver todas as instâncias',
    'home.recommended': 'Recomendado',
    'home.status': 'Status',
    'home.ready': 'Pronto',
    'home.quickActions': 'Ações rápidas',
    'home.recentLabel': 'Recentes',
    'home.instanceUnit': 'instância',
    'home.instancesUnit': 'instâncias',
    'home.accountStatus': 'Conta: {name}',
    'home.action.new': 'Nova instância',
    'home.action.new.desc': 'Cria um perfil do zero',
    'home.action.discover': 'Explorar conteúdo',
    'home.action.discover.desc': 'Busque mods e modpacks',
    'home.action.skins': 'Trocar skin',
    'home.action.skins.desc': 'Gerencie sua aparência',
    'home.action.settings': 'Ajustar o launcher',
    'home.action.settings.desc': 'Java, memória e aparência',
    'home.action.import.desc': 'De um arquivo ou de outro launcher',
    'instance.exportMrpack': 'Exportar como .mrpack',
    'instance.settings.open': 'Configurações da instância',
    'instance.settings.tab.general': 'Geral',
    'instance.settings.tab.installation': 'Instalação',
    'instance.settings.tab.java': 'Java',
    'instance.settings.icon': 'Ícone',
    'instance.settings.duplicate': 'Duplicar instância',
    'instance.settings.duplicateDesc': 'Cria uma cópia com seus mods, configurações e mundos.',
    'instance.settings.duplicateBtn': 'Duplicar',
    'instance.settings.duplicateOk': 'Instância duplicada: {name}',
    'instance.settings.updateChannel': 'Canal de atualizações',
    'instance.settings.updateChannelReleaseDesc': 'Só versões estáveis.',
    'instance.settings.updateChannelBetaDesc': 'Versões estáveis e beta.',
    'instance.settings.updateChannelAlphaDesc': 'Versões estáveis, beta e alfa.',
    'instance.settings.delete': 'Excluir instância',
    'instance.settings.deleteDesc': 'Apaga a instância com seus mundos, configurações e conteúdo. Não é possível desfazer.',
    'instance.settings.deletePlaceholder': 'Digite o nome da instância',
    'instance.settings.deleteBtn': 'Excluir',
    'instance.settings.current': 'Instalação atual',
    'instance.settings.changeVersion': 'Trocar versão',
    'instance.settings.changeVersionDesc': 'O perfil será reinstalado ao jogar. Seus mundos e configurações são mantidos.',
    'instance.settings.applyVersion': 'Aplicar e reinstalar',
    'instance.settings.versionApplied': 'Versão atualizada. Será reinstalada ao jogar.',
    'instance.settings.modpack': 'Modpack vinculado',
    'instance.settings.unlinkModpack': 'Desvincular',
    'instance.settings.unlinked': 'Modpack desvinculado.',
    'instance.settings.repair': 'Reparar instalação',
    'instance.settings.repairDesc': 'Apaga o perfil gerado e o instala de novo. Seus mundos e configurações são mantidos.',
    'instance.settings.repairBtn': 'Reparar',
    'instance.settings.repaired': 'Perfil apagado. Será reinstalado ao jogar.',
    'instance.settings.memory': 'Memória (RAM)',
    'instance.settings.memoryDesc': 'Deixe vazio para usar a memória global das Configurações.',
    'instance.settings.memoryError': 'Memória inválida: use números entre 512 e 32768 e um mínimo menor que o máximo.',
    'instance.settings.javaHome': 'Java desta instância',
    'instance.settings.javaHomeDesc': 'Deixe vazio para escolher automaticamente conforme a versão.',
    'instance.settings.jvmArgs': 'Opções extras de Java',
    'instance.settings.jvmArgsDesc': 'Deixe vazio para usar as globais. Separe com espaços.',
    'instance.settings.saveJava': 'Salvar Java',
    'instance.settings.saved': 'Configurações salvas.',
    'instance.exporting': 'Exportando modpack...',
    'instance.exportSuccess': 'Exportado: {name}',
    'instance.exportError': 'Erro ao exportar',
    'instance.showMore': 'Ver mais',
    'instance.showLess': 'Ver menos',
    'home.subtitle': 'Escolha uma instalação recente para gerenciá-la, instalar mods e jogar.',
    'home.empty': 'Ainda não há instâncias recentes. Escolha uma em Instâncias ou clique em Jogar.',
    'java.installRecommended': 'Instalar recomendado',
    'java.detect': 'Detectar',
    'java.browse': 'Procurar',
    'java.location': 'Local do Java {major}',
    'discover.title': 'Descobrir',
    'discover.subtitle': 'Explore projetos reais publicados no Modrinth.',
    'discover.api.live': 'AO VIVO',
    'discover.filters': 'Filtros',
    'discover.reset': 'Redefinir',
    'discover.projectType': 'Tipo de projeto',
    'discover.contentType': 'Tipo de conteúdo',
    'discover.minecraftVersion': 'Versão do Minecraft',
    'discover.anyVersion': 'Todas as versões',
    'discover.loader': 'Loader',
    'discover.modLoaders': 'Loaders de mods',
    'discover.categories': 'Categorias',
    'discover.info': 'Informações',
    'project.tab.description': 'Descrição',
    'project.tab.versions': 'Versões',
    'project.tab.gallery': 'Galeria',
    'project.loadingDetails': 'Carregando detalhes...',
    'project.detailsFailed': 'Não foi possível carregar os detalhes.',
    'project.noDescription': 'Este projeto não tem descrição.',
    'project.noVersions': 'Sem versões.',
    'project.noGallery': 'Sem imagens.',
    'project.close': 'Fechar detalhes',
    'project.col.status': 'Status',
    'project.versionType.release': 'Estável',
    'project.versionType.beta': 'Beta',
    'project.versionType.alpha': 'Alfa',
    'project.info.creator': 'Criador',
    'project.info.license': 'Licença',
    'project.info.clientSide': 'Cliente',
    'project.info.serverSide': 'Servidor',
    'project.info.gameVersions': 'Versões do jogo',
    'project.info.compatibility': 'Compatibilidade',
    'project.info.tags': 'Tags',
    'project.info.creators': 'Criadores',
    'project.role.owner': 'Proprietário',
    'project.role.admin': 'Administrador',
    'project.role.moderator': 'Moderador',
    'project.role.member': 'Membro',
    'project.role.author': 'Autor',
    'project.info.published': 'Publicado',
    'project.info.updated': 'Atualizado',
    'project.info.links': 'Links',
    'project.info.required': 'Obrigatório',
    'project.info.optional': 'Opcional',
    'project.info.unsupported': 'Não suportado',
    'project.link.discord': 'Discord',
    'project.link.source': 'Código',
    'project.link.issues': 'Problemas',
    'project.link.wiki': 'Wiki',
    'project.link.website': 'Site',
    'cat.adventure': 'Aventura',
    'cat.adventure-and-rpg': 'Aventura e RPG',
    'cat.adventure-rpg': 'Aventura e RPG',
    'cat.animated': 'Animados',
    'cat.admin-tools': 'Administração',
    'cat.anti-griefing-tools': 'Anti-griefing',
    'cat.atmosphere': 'Atmosfera',
    'cat.audio': 'Áudio',
    'cat.technology-automation': 'Automação',
    'cat.blocks': 'Blocos',
    'cat.bug-fixes': 'Correção de bugs',
    'cat.cartoon': 'Cartoon',
    'cat.challenging': 'Desafiador',
    'cat.chat-related': 'Chat',
    'cat.colored-lighting': 'Iluminação colorida',
    'cat.combat': 'Combate',
    'cat.combat-pvp': 'Combate / PvP',
    'cat.cosmetic': 'Cosméticos',
    'cat.creativemode': 'Modo criativo',
    'cat.cursed': 'Amaldiçoados',
    'cat.decoration': 'Decoração',
    'cat.developer-tools': 'Desenvolvimento',
    'cat.economy': 'Economia',
    'cat.education': 'Educação',
    'cat.technology-energy': 'Energia',
    'cat.entities': 'Entidades',
    'cat.environment': 'Ambiente',
    'cat.equipment': 'Equipamentos',
    'cat.expert': 'Especialista',
    'cat.exploration': 'Exploração',
    'cat.extra-large': 'Extragrandes',
    'cat.fantasy': 'Fantasia',
    'cat.technology-farming': 'Agricultura',
    'cat.fixes': 'Correções',
    'cat.foliage': 'Vegetação',
    'cat.font-packs': 'Fontes',
    'cat.fonts': 'Fontes',
    'cat.food': 'Comida',
    'cat.mc-food': 'Comida',
    'cat.fun': 'Diversão',
    'cat.game-mechanics': 'Mecânicas de jogo',
    'cat.general': 'Geral',
    'cat.technology-genetics': 'Genética',
    'cat.gui': 'Interface',
    'cat.high': 'Alto',
    'cat.horror': 'Terror',
    'cat.informational': 'Informativos',
    'cat.items': 'Itens',
    'cat.library': 'Bibliotecas',
    'cat.library-api': 'API e bibliotecas',
    'cat.lightweight': 'Leves',
    'cat.locale': 'Idiomas',
    'cat.low': 'Baixo',
    'cat.magic': 'Magia',
    'cat.management': 'Gerenciamento',
    'cat.map-based': 'Baseados em mapas',
    'cat.map-information': 'Mapas e informações',
    'cat.mc-miscellaneous': 'Diversos',
    'cat.mechanics': 'Mecânicas',
    'cat.medieval': 'Medieval',
    'cat.medium': 'Médio',
    'cat.mini-game': 'Minijogos',
    'cat.minigame': 'Minijogos',
    'cat.miscellaneous': 'Diversos',
    'cat.mod-support': 'Compatíveis com mods',
    'cat.modern': 'Moderno',
    'cat.models': 'Modelos',
    'cat.modded': 'Para mods',
    'cat.multiplayer': 'Multijogador',
    'cat.optimization': 'Otimização',
    'cat.photo-realistic': 'Fotorrealistas',
    'cat.technology-player-transport': 'Transporte de jogadores',
    'cat.technology-processing': 'Processamento',
    'cat.quests': 'Missões',
    'cat.realistic': 'Realistas',
    'cat.reflections': 'Reflexos',
    'cat.role-playing': 'RPG',
    'cat.sci-fi': 'Ficção científica',
    'cat.screenshot': 'Capturas de tela',
    'cat.semi-realistic': 'Semirrealistas',
    'cat.server-utility': 'Utilitários de servidor',
    'cat.shadows': 'Sombras',
    'cat.simplistic': 'Simples',
    'cat.small-light': 'Pequenos / leves',
    'cat.social': 'Social',
    'cat.storage': 'Armazenamento',
    'cat.tech': 'Tecnologia',
    'cat.technology': 'Tecnologia',
    'cat.teleportation': 'Teletransporte',
    'cat.themed': 'Temáticos',
    'cat.traditional': 'Tradicionais',
    'cat.transportation': 'Transporte',
    'cat.technology-item-fluid-energy-transport': 'Transporte de itens, fluidos e energia',
    'cat.tweaks': 'Ajustes',
    'cat.twitch-integration': 'Integração com Twitch',
    'cat.utility': 'Utilidades',
    'cat.utility-qol': 'Utilidade e qualidade de vida',
    'cat.vanilla-like': 'Estilo vanilla',
    'cat.website-administration': 'Administração de sites',
    'cat.world-biomes': 'Biomas',
    'cat.world-dimensions': 'Dimensões',
    'cat.world-editing-and-management': 'Edição de mundos',
    'cat.world-generators': 'Geradores de mundos',
    'cat.world-ores-resources': 'Minérios e recursos',
    'cat.world-structures': 'Estruturas',
    'cat.world-gen': 'Geração de mundos',
    'cat.worldgen': 'Geração de mundos',
    'discover.anyLoader': 'Qualquer loader',
    'discover.autoLoader': 'Automático compatível',
    'discover.sortBy': 'Ordenar por',
    'discover.pageSize': 'Resultados por página',
    'discover.source.live': 'Dados ao vivo',
    'discover.context.label': 'Instalação direta',
    'discover.context.note': 'Cada instalação vai direto para esta instância, sem menus intermediários.',
    'discover.context.back': 'Voltar para a instância',
    'discover.installDirect': 'Instalar aqui',
    'discover.installingDirect': 'Instalando...',
    'discover.queued': 'Na fila',
    'discover.dep.one': '+{n} dependência',
    'discover.dep.few': '+{n} dependências',
    'discover.dep.other': '+{n} dependências',
    'discover.skipped.one': '{n} ignorada (sem versão compatível)',
    'discover.skipped.few': '{n} ignoradas (sem versão compatível)',
    'discover.skipped.other': '{n} ignoradas (sem versão compatível)',
    'discover.present.one': '{n} já instalada',
    'discover.present.few': '{n} já instaladas',
    'discover.present.other': '{n} já instaladas',
    'status.installingMods.one': 'Instalando {count} mod',
    'status.installingMods.few': 'Instalando {count} mods',
    'status.installingMods.other': 'Instalando {count} mods',
    'status.installingItems.one': 'Instalando {count} item',
    'status.installingItems.few': 'Instalando {count} itens',
    'status.installingItems.other': 'Instalando {count} itens',
    'discover.installDirectError': 'Não foi possível instalar o projeto nesta instância.',
    'discover.installedDirect': 'Instalação concluída',
    'discover.installedDirectMessage': '{project} ({version}) foi instalado em {instance}.',
    'discover.installed': 'Instalado',
    'curseforge.noDistribution': 'Este projeto não permite download pelo launcher: o autor liberou apenas o site ou o app do CurseForge. Baixe o arquivo manualmente e use "Enviar arquivo" no Painel de controle.',
    'curseforge.webOnly': 'Somente no site',
    'curseforge.openSite': 'Abrir no CurseForge',
    'compat.installAnyway': 'Instalar mesmo assim',
    'compat.forceTag': 'Só outras versões',
    'compat.warnTitle': 'Instalar sem compatibilidade direta',
    'compat.warnMessage': '“{title}” só é compatível até {packVersions} e sua instância usa {instanceVersion}. Será instalada a versão mais recente ({packVersion}), que pode falhar ou ter erros visuais.',
    'compat.confirmAnyway': 'Instalar mesmo assim',
    'twin.title': 'Instalar pelo Modrinth',
    'twin.message': '“{title}” bloqueou os downloads pela API do CurseForge, mas {author} publica no Modrinth como “{twin}”. Instalar a versão do Modrinth na sua instância?',
    'twin.confirm': 'Instalar pelo Modrinth',
    'twin.finding': 'Procurando no Modrinth...',
    'twin.findButton': 'Procurar no Modrinth',
    'twin.fromModrinth': 'Será instalado pelo Modrinth (mesmo projeto, mesmo autor, verificado).',
    'discover.search': 'Buscar no Modrinth...',
    'discover.version': 'Versão, ex.: 1.21.4',
    'discover.relevance': 'Relevância',
    'discover.downloads': 'Downloads',
    'discover.followers': 'Seguidores',
    'discover.updated': 'Atualizados',
    'discover.newest': 'Novos',
    'discover.search.btn': 'Buscar',
    'discover.ready': 'Pronto para buscar mods e conteúdo.',
    'discover.loading': 'Buscando no Modrinth...',
    'discover.error': 'Erro no Modrinth',
    'discover.prev': 'Anterior',
    'discover.next': 'Próxima',
    'discover.type.all': 'Tudo',
    'discover.type.mod': 'Mods',
    'discover.type.modpack': 'Modpacks',
    'discover.type.resourcepack': 'Pacotes de recursos',
    'discover.type.shader': 'Shaders',
    'discover.type.datapack': 'Datapacks',
    'discover.type.plugin': 'Plugins',
    'discover.type.modSingle': 'Mod',
    'discover.type.modpackSingle': 'Modpack',
    'discover.type.resourcepackSingle': 'Pacote de recursos',
    'discover.type.shaderSingle': 'Shader',
    'discover.project': 'Projeto',
    'discover.by': 'por {author}',
    'discover.install': 'Instalar',
    'discover.view': 'Ver',
    'instances.title': 'Instâncias',
    'instances.subtitle': 'Escolha um perfil de jogo para usar.',
    'instances.summary.total': 'Total',
    'instances.summary.modded': 'Com loader',
    'instances.summary.visible': 'Visíveis',
    'instances.library.label': 'Biblioteca',
    'instances.library.title': 'Suas instalações',
    'instances.empty': 'Ainda não há instalações. Crie uma para começar.',
    'instances.search': 'Buscar instância...',
    'instances.add': 'Adicionar instalação',
    'instances.import': 'Importar modpack',
    'instances.importDesc': 'Envie um arquivo ou traga instâncias de outro launcher',
    'instances.uploadFile': 'Enviar arquivo',
    'instances.importing': 'Importando...',
    'instances.importSuccess': 'Modpack importado: {name}',
    'instances.importError': 'Erro ao importar o modpack',
    'instances.importInvalid': 'O arquivo não é um .mrpack ou .zip válido',
    'instances.open': 'Abrir',
    'instances.current': 'Atual',
    'account.title': 'Gerenciador de contas',
    'account.offline': 'Conta offline atual',
    'account.none': 'Sem conta',
    'account.ms.section': 'Contas Microsoft',
    'account.offline.section': 'Contas offline',
    'account.add': 'Adicionar',
    'account.placeholder': 'Novo nome offline',
    'account.ms.login': 'Entrar com a Microsoft',
    'account.ms.opening': 'Abrindo a Microsoft...',
    'account.ms.waiting': 'Aguardando login...',
    'account.ms.none': 'Nenhuma conta Microsoft adicionada.',
    'account.ms.premium': 'Microsoft · Premium',
    'account.ms.active': '· Ativa',
    'account.offline.active': '· Ativa',
    'account.offlineNotice': 'O modo offline não verifica a licença do Minecraft. Minecraft: Java Edition é um jogo pago. Para entrar na maioria dos servidores online, você precisa de uma conta Microsoft com o jogo comprado.',
    'account.offlineNotice.ok': 'Entendi',
    'confirm.delete.account': 'Excluir a conta "{name}"? Esta ação não pode ser desfeita.',
    'confirm.logout.ms': 'Sair desta conta Microsoft? Você precisará entrar de novo para usa-la.',
    'confirm.delete': 'Excluir',
    'settings.recovered': 'O arquivo de configurações estava danificado. A última cópia boa foi restaurada.',
    'instances.loadError': 'Não foi possível carregar as instâncias.',
    'instance.cfUpdatesError': 'Não foi possível verificar as atualizações do CurseForge.',
    'msg.closeMinecraftConfirm': 'Fechar o Minecraft de «{name}»? As alterações não salvas no jogo serão perdidas.',
    'settings.prepare.timeout': 'A preparação está demorando demais. Verifique a instância mais tarde.',
    'settings.prepare.cancelled': 'Espera cancelada: a preparação continua em segundo plano.',
    'settings.recoveredReset': 'As configurações estavam danificadas e não havia uma cópia boa. Os valores padrão foram restaurados.',
    'notice.accounts': 'Não foi possível ler as suas contas e elas foram postas de lado; inicie sessão novamente.',
    'notice.manifest': 'O registo de conteúdo de {name} estava danificado; foi recuperado a partir da cópia.',
    'notice.manifestReset': 'O registo de conteúdo de {name} estava danificado; foi reiniciado.',
    'instance.exportSkipped': 'Exportado: {name}. {count} arquivos não foram incluídos: {files}',
    'instance.repaired': 'Os dados da instância «{name}» estavam danificados. A última cópia boa foi restaurada.',
    'instance.damaged': 'Os dados da instância «{name}» estão danificados e não há cópia para restaurá-los.',
    'confirm.cancel': 'Cancelar',
    'settings.cache.purgeConfirm': 'Os arquivos temporários e o cache do launcher serão apagados. Suas instâncias e mundos não são afetados. Continuar?',
    'settings.cache.purgeConfirmOk': 'Limpar cache',
    'settings.reset.confirm': 'Todas as configurações voltarão aos valores originais (RAM, resolução, tema, fundo…). Suas instâncias e contas não são afetadas. Continuar?',
    'settings.reset.confirmOk': 'Restaurar',
    'confirm.title': 'Confirmar',
    'app.ready': 'Pronto',
    'app.launchError': 'Erro ao iniciar o Minecraft',
    'app.minecraftStarting': 'Iniciando o Minecraft...',
    'app.playing': 'Jogando...',
    'app.downloadingFiles': 'Baixando arquivos...',
    'app.close': 'Fechar',
    'app.window.minimize': 'Minimizar janela',
    'app.window.maximize': 'Maximizar janela',
    'app.window.close': 'Fechar janela',
    'sidebar.collapse': 'Recolher barra lateral',
    'sidebar.expand': 'Expandir barra lateral',
    'nav.main': 'Navegação principal',
    'account.open': 'Abrir gerenciador de contas',
    'account.mode.offline': 'Modo offline',
    'account.mode.microsoft': 'Conta Microsoft',
    'account.ms.premiumStatus': 'Conta Microsoft · Premium',
    'account.none.offline': 'Não há contas offline.',
    'account.delete': 'Excluir conta',
    'account.selected': 'Conta selecionada: {name}',
    'account.name.required': 'Digite um nome',
    'account.name.invalid': 'Nome inválido: use de 3 a 16 letras, números ou _',
    'account.exists': 'Já existe uma conta com esse nome',
    'account.added': 'Conta offline adicionada: {name}',
    'account.added.microsoft': 'Conta adicionada: {name}!',
    'account.logout': 'Sair',
    'time.now': 'Agora',
    'time.minutes': 'Há {count} min',
    'time.hours': 'Há {count} h',
    'time.days': 'Há {count} dias',
    'time.weeks': 'Há {count} semanas',
    'time.months': 'Há {count} meses',
    'time.years': 'Há {count} anos',
    'instance.label': 'Instalação',
    'instance.title.fallback': 'Instância',
    'instance.isolatedFolder': 'pasta isolada',
    'instance.controlCenter': 'Painel de controle',
    'instance.managerHint': 'Gerencie conteúdo, arquivos, mundos e registros.',
    'instance.loaderLabel': 'Loader',
    'instance.versionLabel': 'Versão',
    'instance.modsCount': 'Mods',
    'instance.worldsCount': 'Mundos',
    'instance.quickFolders': 'Atalhos',
    'instance.play': 'Jogar',
    'instance.refresh': 'Atualizar',
    'instance.discover': 'Descobrir',
    'instance.content': 'Conteúdo',
    'instance.folders': 'Pastas',
    'instance.worlds': 'Mundos',
    'instance.logs': 'Registros',
    'instance.openFolder': 'Abrir pasta',
    'instance.openInstanceFolder': 'Abrir pasta da instância',
    'instance.openMods': 'Abrir mods',
    'instance.minecraftLogs': 'Registros do Minecraft',
    'instance.launcherLogs': 'Registros do launcher',
    'instance.selectedStatus': 'Instância: {name}',
    'instance.folderOpened': 'Pasta da instância aberta',
    'instance.folderOpen': 'Pasta aberta',
    'instance.modUpdated': 'Mod atualizado',
    'instance.emptyMods': 'Ainda não há mods nesta instância',
    'instance.emptyWorlds': 'Não há mundos salvos nesta instância',
    'instance.emptyLogs': 'Ainda não há registros para mostrar',
    'instance.active': 'Ativo',
    'instance.disabled': 'Desativado',
    'instance.enable': 'Ativar',
    'instance.disable': 'Desativar',
    'instance.additionalContent': 'Conteúdo adicional',
    'instance.searchContent': 'Buscar entre {count} projetos...',
    'instance.uploadFiles': 'Enviar arquivos',
    'instance.browseContent': 'Explorar conteúdo',
    'instance.filter': 'Filtro',
    'instance.filterAll': 'Todos',
    'instance.filterMods': 'Mods',
    'instance.filterResourcepacks': 'Pacotes de recursos',
    'instance.filterShaders': 'Shaders',
    'instance.filterDatapacks': 'Datapacks',
    'instance.updatesOnly': 'Só atualizações',
    'instance.updateAll': 'Atualizar tudo',
    'instance.colProject': 'Projeto',
    'instance.colVersion': 'Versão',
    'instance.colActions': 'Ações',
    'instance.selectAll': 'Selecionar tudo',
    'instance.selectedCount': '{count} selecionados',
    'instance.uploaded': 'Enviado',
    'instance.uploadedHint': 'Arquivo enviado manualmente: sem projeto vinculado',
    'instance.unknownVersion': 'Desconhecida',
    'instance.seeVersions': 'Ver todas as versões do projeto',
    'instance.updateAvailable': 'Há uma atualização compatível: {version}. Clique para atualizar',
    'instance.versionsHint': 'Escolha a versão a instalar (as compatíveis com sua instância aparecem primeiro).',
    'instance.viewOnModrinth': 'Ver no Modrinth',
    'instance.copyName': 'Copiar nome do arquivo',
    'instance.deleteConfirm': 'Excluir {name} da instância?',
    'instance.deleteBulkConfirm': 'Excluir {count} arquivos da instância?',
    'instance.deleted': 'Conteúdo excluído',
    'instance.uploading': 'Escolhendo arquivos...',
    'instance.uploadedOk': '{count} arquivo(s) enviado(s)',
    'instance.uploadSkipped': '({count} ignorado(s): tipo ou tamanho não permitido, ou já existem)',
    'instance.uploadIsModpack': '“{file}” é um modpack completo: instale-o pela aba Descobrir em vez de enviá-lo avulso',
    'instance.uploadSkipType': '“{file}” não é um formato aceito (.jar, .zip ou .mrpack)',
    'instance.uploadSkipNotLocal': '“{file}” não está em um disco local: copie para o seu PC e arraste de novo',
    'instance.uploadSkipTooLarge': '“{file}” ultrapassa o tamanho máximo (2 GiB)',
    'instance.uploadSkipUnknown': '“{file}” não foi reconhecido como mod, pacote de recursos, shader ou datapack',
    'instance.uploadSkipUnreadable': '“{file}” não pôde ser lido como arquivo ZIP',
    'instance.dropHint': 'Arraste aqui arquivos .jar, .zip ou .mrpack para enviá-los',
    'instance.dropEmpty': 'Não foi possível ler nenhum arquivo do arraste',
    'instance.dropFolder': 'Pastas não podem ser enviadas: arraste os arquivos avulsos',
    'instance.updating': 'Atualizando {name}...',
    'instance.updatedOk': 'Atualizado: {name}',
    'instance.updateError': 'Não foi possível atualizar',
    'instance.updatingAll': 'Atualizando {count} projeto(s)...',
    'instance.updatedAll': '{count} projeto(s) atualizado(s)',
    'instance.updatedAllPartial': '{count} projeto(s) atualizado(s), {failed} sem atualizar. {reason}',
    'instance.loaderRaised': '{loader} subiu de {from} para {to} porque os seus mods exigem.',
    'instance.heldBack': '{count} mod(s) ficaram na versão mais recente compatível com o seu loader.',
    'instance.noUpdates': 'Tudo está atualizado',
    'instance.modsProblems': 'O jogo não vai iniciar: {count} conflito(s) entre mods.',
    'instance.modsProblemsTitle': 'Mods incompatíveis',
    'instance.modsProblemsHint': 'Desative um dos dois mods ou instale a versão exigida.',
    'instance.modsProblemsOk': 'Entendi',
    'instance.updatesFound': '{count} atualização(ões) compatível(is)',
    'instance.sortBy': 'Ordenar',
    'instance.sortName': 'Nome (A-Z)',
    'instance.sortRecent': 'Recentes',
    'instance.sortSize': 'Tamanho',
    'instance.updateVersion': 'Atualizar versão',
    'instance.searchVersion': 'Buscar versão...',
    'instance.showIncompatible': 'Mostrar incompatíveis',
    'instance.hideIncompatible': 'Ocultar incompatíveis',
    'instance.updateTo': 'Atualizar para {version}',
    'instance.updateWarning': 'Atualizar pode quebrar sua instância. Veja as novidades e faça um backup antes.',
    'instance.noChangelog': 'Sem registro de mudanças para esta versão.',
    'instance.changelogTitle': 'Novidades',
    'instance.current': 'Atual',
    'instance.consoleTab': 'Console',
    'instance.consoleIdle': 'Inicie sua instância com o botão Jogar, no canto superior direito, para ver os registros ao vivo.',
    'instance.console.live': 'Ao vivo',
    'instance.console.stopped': 'Parado',
    'instance.console.lines': '{count} linhas',
    'instance.console.follow': 'Acompanhar',
    'instance.console.copy': 'Copiar',
    'instance.console.copied': 'Console copiado',
    'instance.console.clear': 'Limpar',
    'instance.updatedAt': 'Atualizado: {date}',
    'instance.world': 'Mundo',
    'instance.folder.root': 'Instância',
    'instance.folder.saves': 'Mundos',
    'instances.use': 'Usar',
    'instances.lastSelected': 'Último selecionado',
    'instances.stable': 'Estável',
    'instances.modFriendly': 'Compatível com muitos mods',
    'instances.oldModpacks': 'Boa para modpacks antigos',
    'discover.loaded': 'Resultados carregados',
    'discover.noResults': 'Não encontrei nada. Tente outra busca.',
    'discover.loadingResults': 'Carregando resultados...',
    'discover.searchFailed': 'Não foi possível buscar no Modrinth.',
    'discover.openingProject': 'Abrindo o projeto no Modrinth',
    'discover.noDescription': 'Sem descrição.',
    'discover.resultsSummary': '{start}-{end} de {total} resultados',
    'discover.pageSummary': 'Página {page} de {pages}',
    'home.title': 'Início',
    'home.optimized.title': 'Criar instalação otimizada',
    'home.optimized.loading': 'Keo Optimized · carregando do Modrinth...',
    'home.optimized.meta': 'Keo Optimized · por {creator} · {downloads} downloads',
    'home.optimized.fallbackDesc': 'Pacote de otimização para melhorar o FPS e manter a experiência vanilla.',
    'home.optimized.versionUnknown': 'Mais recente',
    'home.optimized.loadError': 'Não foi possível carregar o Keo Optimized do Modrinth.',
    'home.optimized.notFound': 'Não encontrei o Keo Optimized no Modrinth.',
    'home.search.mods': 'Buscar mods...',
    'home.search.resourcepacks': 'Buscar pacotes de recursos...',
    'home.search.datapacks': 'Buscar data packs...',
    'home.search.shaders': 'Buscar shaders...',
    'home.search.content': 'Buscar conteúdo...',
    'home.sort.label': 'Ordenar por',
    'home.sort.relevance': 'Ordenar por: Relevância',
    'home.sort.downloads': 'Ordenar por: Downloads',
    'home.sort.followers': 'Ordenar por: Seguidores',
    'home.sort.updated': 'Ordenar por: Atualizados',
    'home.sort.newest': 'Ordenar por: Novos',
    'home.limit.label': 'Resultados por página',
    'home.limit': 'Mostrar: {count}',
    'home.prevPage': 'Página anterior',
    'home.nextPage': 'Próxima página',
    'home.noCompatible': 'Não há conteúdo compatível com esta instalação.',
    'home.loadingContent': 'Carregando conteúdo...',
    'home.searchFailed': 'Não foi possível buscar conteúdo.',
    'home.loadedFor': '{type} para {version} carregados',
    'home.vanillaModsWarning': 'Esta instalação é vanilla (sem mods). Crie uma com Fabric, Forge ou similar para instalar mods.',
    'home.installing': 'Instalando...',
    'home.installingRelease': 'Instalando a versão estável de {title}',
    'home.installed': 'Instalado: {name}',
    'install.title': 'Instalar conteúdo',
    'install.titleProject': 'Instalar {title}',
    'install.any': 'Qualquer',
    'install.destination': 'Destino',
    'install.destination.downloads': 'Baixar no PC',
    'install.destination.instance': 'Instalação do launcher',
    'install.destination.newInstance': 'Nova instância',
    'install.destination.downloadsShort': 'Baixar no PC',
    'install.localPath': 'Caminho',
    'install.localPath.placeholder': 'Pasta de download',
    'install.browse': 'Procurar…',
    'install.pickFolder': 'Escolher pasta de download',
    'install.instance': 'Instalação',
    'install.compatibleVersions': 'Versões compatíveis',
    'install.versions': 'Versões',
    'install.note': 'Escolha a versão, o loader e o destino.',
    'install.cancel': 'Cancelar',
    'install.install': 'Instalar',
    'install.download': 'Baixar',
    'install.downloading': 'Baixando...',
    'install.installing': 'Instalando...',
    'install.loadingVersions': 'Carregando versões...',
    'install.loadingModpackVersions': 'Carregando versões do modpack...',
    'install.searchingCompatible': 'Buscando versões compatíveis...',
    'install.checkingCompatibility': 'Verificando compatibilidade...',
    'install.noModpackVersions': 'Não há versões disponíveis para este modpack.',
    'install.noCompatible': 'Não há versões compatíveis com essa combinação.',
    'install.noCompatibleNote': 'Não compatível com essa versão ou loader.',
    'install.noLoaders': 'Esta versão não indica loaders compatíveis.',
    'install.noVersions': 'Sem versões compatíveis.',
    'install.availableVersions': '{count} versão(ões) disponíveis.',
    'install.compatibleFound': '{count} versão(ões) compatíveis encontradas.',
    'install.pickVersion': 'Escolha primeiro uma versão compatível',
    'install.done': 'Pronto: {path}',
    'install.downloaded': 'Baixado na pasta Downloads',
    'install.installedLauncher': 'Instalado no launcher',
    'create.title': 'Criar instância',
    'create.snapshots': 'Mostrar snapshots · versões de teste',
    'create.baseDeps': 'Instalar {name} automaticamente',
    'msg.javaNone': 'Sem Java',
    'msg.javaPathSaveError': 'Não foi possível salvar o caminho do Java',
    'msg.javaPathBrowseError': 'Não foi possível procurar o caminho do Java',
    'msg.javaDetectError': 'Não foi possível detectar o Java',
    'msg.javaDownloading': 'Baixando o Java {major}...',
    'msg.javaInstallError': 'Não foi possível instalar o Java',
    'msg.javaInstallErrorMajor': 'Não foi possível instalar o Java {major}.',
    'msg.dataFolderError': 'Não foi possível abrir a pasta de dados',
    'msg.cachePurgeFailed': 'Não foi possível limpar o cache',
    'msg.cachePurgeError': 'Não foi possível limpar o cache',
    'msg.backgroundClearError': 'Não foi possível remover a imagem de fundo',
    'msg.settingsValidateError': 'Não foi possível validar as configurações',
    'msg.settingsReadOnly': 'Configurações de uma versão mais nova: somente leitura, nada é salvo.',
    'msg.settingsCorrupt': 'Configurações corrompidas foram mantidas em cópia ({bak}). Nada foi salvo.',
    'msg.settingsNotPersisted': 'As alterações não foram salvas pelo processo principal.',
    'msg.javaPathNotSaved': 'Não foi possível salvar o caminho do Java (não salvo)',
    'msg.settingsNotSaved': 'Não foi possível salvar as configurações (não salvo)',
    'msg.settingsResetError': 'Não foi possível restaurar as configurações',
    'msg.genericFail': 'Não foi possível: {error}',
    'msg.githubFail': 'Não foi possível consultar o GitHub',
    'msg.upToDate': 'Sem atualizações',
    'msg.errorPrefix': 'Erro: {error}',
    'msg.versionsLoadFail': 'Não foi possível carregar as versões',
    'msg.rollbackError': 'Erro ao reverter: {error}',
    'msg.searchingPrevious': 'Procurando a versão anterior...',
    'msg.noPrevious': 'Não há versão anterior',
    'msg.downgradeError': 'Erro ao voltar para a versão anterior: {error}',
    'msg.backToTag': 'Voltar para {tag} ({source})',
    'msg.sourceStored': 'versão anterior instalada',
    'msg.sourceGithub': 'anterior no GitHub',
    'msg.noPreviousAvailable': 'Nenhuma versão anterior disponível',
    'msg.instanceStillOpen': 'O Minecraft de «{name}» continua aberto (PID {pid}) e não pode ser verificado. Feche-o pelo Gerenciador de Tarefas.',
    'msg.minecraftClosed': 'Minecraft fechado.',
    'msg.minecraftCloseFailed': 'Não foi possível fechar o Minecraft.',
    'msg.skins3dError': '⚠️ Erro 3D. Usando a visualização 2D.',
    'msg.saveFailed': 'Não foi possível salvar',
    'msg.alreadyUpToDate': 'Já está atualizado.',
    'msg.pickValidPack': 'Escolha um arquivo .mrpack ou .zip válido.',
    'msg.downloadingMods': 'Baixando mods...',
    'msg.skinTooLarge': 'A skin é grande demais para enviar ao processo principal.',
    'msg.instanceStillOpenConfirm': 'O Minecraft de «{name}» continua aberto de uma sessão anterior do launcher. Fechar agora? As alterações não salvas no jogo serão perdidas.',
    'discover.cf.keyTitle': 'O CurseForge exige uma API key',
    'discover.cf.keyDesc': 'A key é guardada criptografada com safeStorage, nunca em texto puro. Cole-a uma vez.',
    'settings.beta.desc': 'Canal beta com atualização automática. Pode ter erros; o launcher não volta sozinho a uma versão anterior.',
    'settings.store.desc': 'As atualizações chegam pela Microsoft Store. Para denunciar conteúdo impróprio de um mod ou modpack, ou um problema, use o botão ou escreva para KindyrSupport@gmail.com.',
    'settings.store.report': 'Denunciar conteúdo ou problema',
    'settings.discord.status': 'Mostrando o status no Discord',
    'skins.search': 'Buscar',
    'skins.viewer.loading': 'Carregando...',
    'skins.viewer.pickOne': 'ESCOLHA UMA SKIN',
    'create.minecraftVersion': 'Versão do Minecraft',
    'create.searchVersion': 'Buscar versão...',
    'create.note': 'Escolha o loader e a versão.',
    'create.create': 'Criar instalação',
    'create.loadingVersions': 'Carregando versões...',
    'create.compatibleVersions': '{count} versões compatíveis.',
    'create.pickVersion': 'Escolha uma versão primeiro',
    'create.created': 'Instalação criada: {name}',
    'create.creating': 'Criando...',
    'create.choice.title': 'Como você quer começar?',
    'create.choice.modpack': 'Começar com um modpack',
    'create.choice.modpackDesc': 'Um pacote pronto para jogar, do Modrinth ou de um arquivo .mrpack ou .zip',
    'create.choice.custom': 'Personalizado',
    'create.choice.customDesc': 'Escolha o loader e a versão do Minecraft',
    'create.choice.search': 'Descobrir modpacks',
    'create.choice.searchDesc': 'Do Modrinth, pronto para instalar',
    'create.choice.importFile': 'Importar arquivo .mrpack ou .zip',
    'create.choice.importFileDesc': 'Você já tem o arquivo baixado',
    'create.choice.importExternal': 'Importar de outro launcher',
    'create.choice.importExternalDesc': 'Prism, CurseForge, Modrinth, SKLauncher ou oficial',
    'external.title': 'Importar de outro launcher',
    'external.pickLauncher': 'Escolha seu launcher',
    'external.pickSubtitle': 'Indique onde estão suas instâncias',
    'external.notFound': 'Não encontrado',
    'external.manualFolder': 'Escolher pasta manualmente',
    'external.backLaunchers': 'Launchers',
    'external.instances': 'Instâncias encontradas',
    'external.noInstances': 'Nenhuma instância foi encontrada nessa pasta.',
    'external.selectAll': 'Todas',
    'external.selectNone': 'Nenhuma',
    'external.unsupported': 'Não compatível',
    'external.sharedWarning': '{n} seleções compartilham a pasta: ela será copiada uma vez para cada uma. Total: {size}.',
    'external.totalSize': 'Total: {size}',
    'external.selected': '{n} selecionadas',
    'external.importSelected': 'Importar seleção',
    'external.importing': 'Importando...',
    'external.cancel': 'Cancelar',
    'external.importCancelled': 'Importação cancelada.',
    'external.importDone': 'Pronto: {ok} importadas, {fail} com erro.',
    'external.detectError': 'Não foi possível detectar os launchers.',
    'external.launcher.prism': 'Prism Launcher',
    'external.launcher.curseforge': 'CurseForge',
    'external.launcher.modrinth': 'Modrinth App',
    'external.launcher.sklauncher': 'SKLauncher',
    'external.launcher.official': 'Minecraft oficial',
    'external.desc.prism': 'Traz instâncias do Prism Launcher',
    'external.desc.curseforge': 'Traz instâncias do aplicativo CurseForge',
    'external.desc.modrinth': 'Traz instâncias do aplicativo Modrinth',
    'external.desc.sklauncher': 'Traz instâncias do SKLauncher',
    'external.desc.official': 'Traz perfis do launcher oficial do Minecraft',
    'external.chooseFolder': 'Escolher pasta...',
    'external.instancesTitle': 'Instâncias',
    'external.profilesTitle': 'Perfis',
    'external.clear': 'Limpar',
    'external.continue': 'Continuar',
    'create.back': 'Voltar',
    'create.name': 'Nome',
    'create.gameVersion': 'Versão do jogo',
    'create.loaderVersion': 'Versão do loader',
    'create.channel.stable': 'Estável',
    'create.channel.latest': 'Mais recente',
    'create.channel.other': 'Outra',
    'create.channel.release': 'Estável',
    'create.channel.beta': 'Beta',
    'create.channel.alpha': 'Alfa',
    'create.otherPlaceholder': '0.16.9',
    'create.badLoaderVersion': 'Digite a versão do loader',
    'create.icon.upload': 'Enviar',
    'create.icon.random': 'Aleatório',
    'create.icon.customize': 'Personalizar',
    'create.icon.browseError': 'Não foi possível escolher o ícone',
    'settings.java.auto': 'Automático',
    'settings.java.none': 'Sem Java',
    'settings.java.unknown': 'Desconhecido',
    'settings.java.loadError': 'Erro ao carregar as instalações de Java: {error}',
    'settings.java.renderError': 'Erro ao exibir as instalações de Java',
    'settings.java.saveError': 'Erro ao salvar o caminho do Java',
    'settings.java.browseError': 'Erro ao procurar o caminho do Java',
    'settings.java.detected': 'Java {major} detectado',
    'settings.java.detectError': 'Erro ao detectar o Java',
    'settings.java.downloading': 'Baixando Java {major}...',
    'settings.java.installed': 'Java {major} instalado',
    'settings.java.installError': 'Erro ao instalar o Java',
    'settings.dataRoot.openError': 'Erro ao abrir a pasta de dados',
    'settings.cache.purgeFailed': 'Não foi possível apagar os arquivos temporários',
    'settings.cache.purgeError': 'Erro ao apagar os arquivos temporários',
    'settings.background.loadFailed': 'Não foi possível carregar a imagem',
    'settings.background.pickError': 'Erro ao escolher a imagem de fundo',
    'settings.background.clearError': 'Erro ao remover a imagem de fundo',
    'settings.validation.username': 'Nome offline inválido: use de 3 a 16 letras, números ou _',
    'settings.validation.ram': 'Memória inválida: use algo como 2048, 4096M ou 4G',
    'settings.validation.ramOrder': 'A memória mínima não pode ser maior que a máxima',
    'settings.validation.error': 'Erro ao validar as configurações',
    'settings.saveError': 'Erro ao salvar as configurações',
    'settings.readError': 'Não foi possível ler as configurações. Tentando novamente…',
    'settings.unsavedChanges': 'Há alterações não salvas nas configurações. Sair sem salvar?',
    'settings.unsavedLeave': 'Sair sem salvar',
    'skins.applyConfirm': 'Aplicar esta skin substituirá a skin atual da sua conta Microsoft. Continuar?',
    'skins.applyConfirmOk': 'Aplicar skin',
    'skins.fileTooLarge': 'A imagem excede o tamanho máximo (5 MB).',
    'terms.title': 'Termos de uso',
    'terms.text': 'Antes de usar o Kindyr, leia e aceite os Termos de Uso e a Política de Privacidade. Se não concordar, saia do aplicativo.',
    'terms.linkTerms': 'Termos de Uso',
    'terms.linkPrivacy': 'Política de Privacidade',
    'terms.accept': 'Aceito',
    'terms.exit': 'Sair',
    'terms.saveError': 'Não foi possível salvar o aceite. Tente novamente.',
    'terms.openError': 'Não foi possível abrir o link.',
    'onboarding.title': 'Bem-vindo ao Kindyr',
    'onboarding.step': 'Passo {current} de {total}',
    'onboarding.back': 'Voltar',
    'onboarding.next': 'Próximo',
    'onboarding.account.title': 'Escolha sua conta',
    'onboarding.account.desc': 'Defina como quer jogar neste launcher.',
    'onboarding.account.ms': 'Conta Microsoft',
    'onboarding.account.msDesc': 'Login oficial · servidores premium',
    'onboarding.account.msHint': 'Entre na sua conta para continuar.',
    'onboarding.account.offline': 'Modo offline',
    'onboarding.account.offlineDesc': 'Sem conta · apenas servidores sem verificação',
    'onboarding.account.name': 'Seu nome de jogador',
    'onboarding.account.nameHint': 'De 3 a 16 letras, números ou sublinhados.',
    'onboarding.theme.title': 'Escolha seu tema',
    'onboarding.theme.desc': 'Você pode mudar a qualquer momento nas configurações.',
    'onboarding.theme.midnightDesc': 'Azul profundo, o clássico do Kindyr',
    'onboarding.theme.navyDesc': 'Escuro, compacto e com muito contraste',
    'onboarding.theme.azureDesc': 'Azul brilhante, mais elétrico',
    'onboarding.theme.forestDesc': 'Verde escuro e tranquilo',
    'onboarding.theme.crimsonDesc': 'Vermelho intenso sobre fundo escuro',
    'onboarding.theme.emberDesc': 'Quente, com tons de laranja queimado',
    'onboarding.theme.grapeDesc': 'Violeta profundo',
    'onboarding.theme.steelDesc': 'Claro, limpo e sóbrio',
    'onboarding.theme.oscuroDesc': 'Cinza quase preto, sem brilho',
    'onboarding.lang.title': 'Escolha seu idioma',
    'onboarding.lang.desc': 'A interface muda na hora.',
    'onboarding.terms.title': 'Termos e privacidade',
    'onboarding.terms.desc': 'Leia os textos completos antes de continuar.',
    'onboarding.terms.tabs': 'Documentos legais',
    'onboarding.terms.loading': 'Carregando texto...',
    'onboarding.terms.loadError': 'Não foi possível carregar o texto. Tente novamente.',
    'onboarding.terms.accept': 'Aceitar os Termos de Uso e a Política de Privacidade',
    'terms.requiredToPlay': 'Aceite os Termos de uso para poder jogar.',
    'settings.gate.title': 'Não é possível ler as configurações',
    'settings.gate.desc': 'O Kindyr precisa ler a sua configuração para saber se você já aceitou os Termos de uso. Ele tenta de novo sozinho a cada poucos segundos; até lá o launcher não pode ser usado.',
    'settings.gate.retry': 'Tentar agora',
    'onboarding.terms.retry': 'Tentar de novo',
    'onboarding.terms.fallback': 'Você também pode lê-los no navegador:',
    'settings.resetError': 'Erro ao restaurar as configurações',
    'skins.apply': 'Aplicar skin',
    'skins.kicker': 'IDENTIDADE DO JOGADOR',
    'skins.title': 'Skins',
    'skins.subtitle': 'Busque, visualize e salve sua próxima aparência.',
    'skins.upload': 'Enviar skin',
    'skins.saveFavorite': 'Salvar favorita',
    'skins.popular': 'Populares',
    'skins.favorites': 'Favoritas',
    'skins.uploadTab': 'Enviar',
    'skins.featured': 'Jogadores em destaque',
    'skins.loading': 'Carregando jogadores...',
    'skins.searching': 'Buscando "{q}"...',
    'skins.searchResult': 'Resultado — {name}',
    'skins.searchNotFound': 'Não foi encontrado o usuário <strong>"{q}"</strong>.<br>Confira se o nome está escrito corretamente.',
    'skins.sourcePopular': 'POPULAR',
    'skins.sourceSearch': 'BUSCA',
    'skins.sourceFavorite': 'FAVORITA',
    'skins.sourceUpload': 'PRÓPRIA',
    'skins.sourceEquipped': 'EQUIPADA',
    'skins.equipped': 'Skin equipada — sua skin premium atual',
    'skins.modelClassic': 'CLASSIC',
    'skins.modelSlim': 'SLIM',
    'skins.view2dActive': '✓ Visão 2D ativa',
    'skins.skinLoaded': '✓ Skin carregada',
    'skins.skinLoadError': '❌ Erro ao carregar a skin',
    'skins.viewerNotInitialized': '❌ Visualizador não iniciado',
    'skins.skinApplied': '✓ Skin aplicada. Ela aparecerá no jogo.',
    'skins.skinSavedLocal': '✓ Salva localmente (visível só para você).',
    'skins.tryAgain': 'tente de novo',
    'skins.applying': 'Aplicando...',
    'skins.favoriteSaved': '★ Salva nas favoritas',
    'skins.noFavorites': 'Você ainda não tem skins favoritas.<br>Marque uma skin com ★ para salvá-la aqui.',
    'skins.myFavorites': 'Minhas favoritas ({count})',
    'skins.dragDrop': 'Arraste sua skin para cá',
    'skins.dragRotate': 'Arraste para girar',
    'skins.orclick': 'ou clique para selecionar um arquivo<br>',
    'skins.fileSpec': '<span style="font-size:11px;color:#555">PNG · 64×64 ou 64×32 px</span>',
    'skins.pngOnly': 'Só são aceitos arquivos .png',
    'skins.previewReady': '✓ Pré-visualização pronta. Clique em "Aplicar skin".',
    'skins.selectSkin': 'Selecione uma skin para começar',
    'skins.webglUnavailable': '⚠️ WebGL indisponível. Usando a visão 2D.',
    'skins.skinview3dUnavailable': '⚠️ skinview3d indisponível. Usando a visão 2D.',
    'skins.error3d': '⚠️ Erro 3D. Usando a visão 2D.',
    'skins.skinview3dLoadError': '❌ Erro: não foi possível carregar o visualizador 3D. Verifique sua conexão.',
    'status.downloading': 'Baixando {percent}%',
    'status.preparing': 'Preparando o jogo',
    'status.playing': 'Jogando',
    'status.error': 'Erro: {reason}',
    'status.reason.launch': 'não foi possível abrir o jogo',
    'discover.subtitle.curseforge': 'Explore projetos reais publicados no CurseForge.',
    'create.ramMin': 'Mínima (MB)',
    'create.ramMax': 'Máxima (MB)',
  },
  en: {
    'background.videoUnsupported': 'The background video cannot be played. The default background is used; on Linux a GStreamer codec may be missing.',
    'settings.kicker': 'CONTROL CENTER',
    'settings.title': 'Settings',
    'settings.subtitle': 'Customize the launcher and default values.',
    'settings.reset': 'Reset',
    'settings.save': 'Save',
    'settings.tab.personalization': 'Personalization',
    'settings.tab.general': 'General',
    'settings.tab.resources': 'Resources',
    'settings.language': 'Language',
    'settings.theme': 'Theme',
    'settings.theme.dark': 'Dark',
    'settings.theme.light': 'Light',
    'settings.theme.kindyr': 'Kindyr',
    'settings.theme.midnight': 'Midnight',
    'settings.theme.navy': 'Navy',
    'settings.theme.azure': 'Azure',
    'settings.theme.forest': 'Forest',
    'settings.theme.crimson': 'Crimson',
    'settings.theme.ember': 'Ember',
    'settings.theme.grape': 'Grape',
    'settings.theme.steel': 'Steel',
    'settings.background': 'Custom background',
    'settings.background.desc': 'Background image for the main launcher area.',
    'settings.background.pick': 'Choose image/Video',
    'settings.background.clear': 'Remove background',
    'settings.background.processing': 'Processing background...',
'settings.background.applied': 'Background applied',
'settings.background.error': 'Error applying background',
    'settings.defaults.ram': 'Default RAM',
    'settings.defaults.ram.desc': 'Used when launching Minecraft unless changed manually.',
    'settings.ram.min': 'Minimum',
    'settings.ram.max': 'Maximum',
    'settings.javaArgs': 'JVM arguments',
    'settings.javaArgs.desc': 'Extra Java arguments when launching Minecraft. Space separated.',
    'settings.java.title': 'Java installations',
    'settings.java.desc': 'Paths per version. Empty = automatic Temurin download when playing.',
    'settings.dataRoot': 'Data folder',
    'settings.dataRoot.desc': 'Instances, downloaded Java and launcher files.',
    'settings.storage': 'Storage usage',
    'settings.storage.total': 'Total',
    'settings.storage.instances': 'Instances',
    'settings.storage.runtime': 'Java (runtime)',
    'settings.storage.cache': 'Cache',
    'settings.storage.refresh': 'Refresh',
    'instance.exportMrpack': 'Export as .mrpack',
    'instance.settings.open': 'Instance settings',
    'instance.settings.tab.general': 'General',
    'instance.settings.tab.installation': 'Installation',
    'instance.settings.tab.java': 'Java',
    'instance.settings.icon': 'Icon',
    'instance.settings.duplicate': 'Duplicate instance',
    'instance.settings.duplicateDesc': 'Creates a copy with its mods, configs and worlds.',
    'instance.settings.duplicateBtn': 'Duplicate',
    'instance.settings.duplicateOk': 'Instance duplicated: {name}',
    'instance.settings.updateChannel': 'Update channel',
    'instance.settings.updateChannelReleaseDesc': 'Release versions only.',
    'instance.settings.updateChannelBetaDesc': 'Release and beta versions.',
    'instance.settings.updateChannelAlphaDesc': 'Release, beta and alpha versions.',
    'instance.settings.delete': 'Delete instance',
    'instance.settings.deleteDesc': 'Deletes the instance with its worlds, configs and content. Cannot be undone.',
    'instance.settings.deletePlaceholder': 'Type the instance name',
    'instance.settings.deleteBtn': 'Delete',
    'instance.settings.current': 'Current installation',
    'instance.settings.changeVersion': 'Change version',
    'instance.settings.changeVersionDesc': 'The profile reinstalls on play. Your worlds and configs are kept.',
    'instance.settings.applyVersion': 'Apply and reinstall',
    'instance.settings.versionApplied': 'Version updated. It will reinstall on play.',
    'instance.settings.modpack': 'Linked modpack',
    'instance.settings.unlinkModpack': 'Unlink',
    'instance.settings.unlinked': 'Modpack unlinked.',
    'instance.settings.repair': 'Repair installation',
    'instance.settings.repairDesc': 'Deletes the generated profile and reinstalls it. Your worlds and configs are kept.',
    'instance.settings.repairBtn': 'Repair',
    'instance.settings.repaired': 'Profile deleted. It will reinstall on play.',
    'instance.settings.memory': 'Memory (RAM)',
    'instance.settings.memoryDesc': 'Empty = use the global Settings value.',
    'instance.settings.memoryError': 'Invalid RAM: use numbers 512-32768 with min lower than max.',
    'instance.settings.javaHome': 'This instance Java',
    'instance.settings.javaHomeDesc': 'Empty = automatic for the version.',
    'instance.settings.jvmArgs': 'Extra JVM arguments',
    'instance.settings.jvmArgsDesc': 'Empty = use the global ones. Space separated.',
    'instance.settings.saveJava': 'Save Java',
    'instance.settings.saved': 'Settings saved.',
'instance.exporting': 'Exporting modpack...',
'instance.exportSuccess': 'Exported: {name}',
'instance.exportError': 'Error exporting',
'instance.showMore': 'Show more',
'instance.showLess': 'Show less',
    'settings.downloads': 'Downloads',
    'settings.downloads.max': 'Concurrent downloads',
    'settings.downloads.max.desc': 'How many files the launcher can download at once.',
    'settings.cache.title': 'Launcher cache',
    'settings.cache.desc': 'Clears cached metadata and temporary Java download files.',
    'settings.cache.purge': 'Purge cache',
    'settings.prepare.title': 'Prepare instances',
    'settings.tab.game': 'Game',
    'settings.tab.java': 'Java & memory',
    'settings.tab.downloads': 'Downloads',
    'settings.tab.appearance': 'Appearance',
    'settings.tab.advanced': 'Advanced',
    'settings.onGameLaunch.title': 'When the game opens',
    'settings.onGameLaunch.desc': 'What the launcher does while you play.',
    'settings.onGameLaunch.keep': 'Keep open',
    'settings.onGameLaunch.minimize': 'Minimize',
    'settings.onGameLaunch.hide': 'Hide until the game closes',
    'settings.gpu.title': 'Graphics card (GPU)',
    'settings.gpu.desc': 'Which GPU Minecraft uses in every instance. Each instance can pick its own. Only matters on computers with two GPUs.',
    'settings.gpu.auto': 'Automatic',
    'settings.gpu.high': 'High performance (dedicated)',
    'settings.gpu.low': 'Power saving (integrated)',
    'settings.gpu.detected': 'Detected: {names}',
    'instance.settings.gpuDesc': 'Which GPU this instance uses.',
    'instance.settings.gpuGlobal': 'Use the one in Settings ({value})',
    'settings.game.resolution.title': 'Window resolution',
    'settings.game.resolution.desc': 'Size Minecraft opens with. Automatic lets the game decide. An instance with its own resolution keeps it.',
    'settings.game.resolution.auto': 'Automatic',
    'settings.game.resolution.width': 'Width',
    'settings.game.resolution.height': 'Height',
    'skins.searchInvalid': 'The name must be 3 to 16 characters: letters, numbers or underscore.',
    'skins.searchFailed': 'Could not look up the user right now. Check your connection and try again.',
    'skins.invalidImage': 'This file is not a valid PNG image.',
    'settings.ram.invalid': 'Invalid value: use 512 to 32768 MB (for example 2048 or 4G).',
    'settings.ram.minGtMax': 'The minimum cannot be greater than the maximum.',
    'settings.game.resolution.error': 'Set width and height together (width 320 to 7680, height 240 to 4320), or leave both empty for automatic.',
    'settings.game.fullscreen.title': 'Fullscreen',
    'settings.game.fullscreen.desc': 'Opens Minecraft fullscreen instead of in a window.',
    'settings.baseDeps.title': 'Automatic Fabric API and QSL',
    'settings.baseDeps.desc': 'When you create a Fabric or Quilt instance, installs Fabric API (or QSL on Quilt). Most mods then work without searching for them by hand.',
    'instance.playAlso': 'Play too',
    'instance.openAnotherWindow': 'Open another window',
    'instance.closeMinecraft': 'Close Minecraft',
    'instance.closeMinecraftN': 'Close Minecraft ({n})',
    'instance.inGame': 'In game',
    'instance.inGameN': 'In game ×{n}',
    'status.playingMany': 'Playing: {n} games',
    'status.orphansNote': 'Games still open from a previous session: {n}.',
    'status.orphanPlaying': 'In game (previous launcher session)',
    'msg.orphansCloseAllConfirm': '{n} Minecraft games are still open from a previous launcher session. Close them all now? Unsaved changes in the game will be lost.',
    'settings.multiGame.title': 'Allow several games at once',
    'settings.multiGame.desc': 'Opens more than one Minecraft at the same time. With the same account you cannot join the same server twice.',
    'settings.downloads.restart': 'Applies after restarting the launcher.',
    'settings.prepare.desc': 'Download Java and Minecraft when creating or installing. First launch will be instant. Uses more space and network.',
    'settings.prepare.on': 'Enabled',
    'settings.prepare.off': 'Disabled',
    'settings.prepare.preparing': 'Preparing {name}…',
    'settings.prepare.prepared': 'Instance ready: {name}',
    'settings.prepare.failed': 'Could not prepare {name}',
    'settings.discord.title': 'Discord Rich Presence',
    'settings.discord.desc': 'Shows on your Discord profile that you are using Kindyr Launcher and what you are playing. Only visible while Discord is open.',
    'settings.discord.enabled': 'Enabled',
    'settings.discord.disabled': 'Disabled',
    'settings.discord.on': 'Showing status on Discord',
    'settings.discord.off': 'Nothing is shown on Discord',
    'settings.discord.connected': 'Connected to Discord',
    'settings.discord.notConnected': 'Not connected to Discord (is it open?)',
    'settings.discord.unconfigured': 'Client ID not configured',
    'instance.preparing': 'Preparing…',
    'instance.ready': 'Ready',
    'nav.home': 'Home',
    'nav.instances': 'Instances',
    'nav.discover': 'Discover',
    'nav.skins': 'Skins',
    'nav.settings': 'Settings',
    'home.recent': 'Recent instances',
    'home.allInstances': 'View all instances',
    'home.recommended': 'Recommended',
    'home.status': 'Status',
    'home.ready': 'Ready',
    'home.quickActions': 'Quick actions',
    'home.recentLabel': 'Recent',
    'home.instanceUnit': 'instance',
    'home.instancesUnit': 'instances',
    'home.accountStatus': 'Account: {name}',
    'home.action.new': 'New instance',
    'home.action.new.desc': 'Create a profile from scratch',
    'home.action.discover': 'Explore content',
    'home.action.discover.desc': 'Find mods and modpacks',
    'home.action.skins': 'Change skin',
    'home.action.skins.desc': 'Manage your appearance',
    'home.action.settings': 'Launcher settings',
    'home.action.settings.desc': 'Java, memory and appearance',
    'home.action.import.desc': 'From a file or another launcher',
    'home.subtitle': 'Choose a recent installation to manage, install mods and play.',
    'home.empty': 'No recent instances yet. Choose one in Instances or press Play.',
    'java.installRecommended': 'Install recommended',
    'java.detect': 'Detect',
    'java.browse': 'Browse',
    'java.location': 'Java {major} location',
    'discover.title': 'Discover',
    'discover.subtitle': 'Explore real projects published on Modrinth.',
    'discover.api.live': 'LIVE API',
    'discover.filters': 'Filters',
    'discover.reset': 'Reset',
    'discover.projectType': 'Project type',
    'discover.contentType': 'Content type',
    'discover.minecraftVersion': 'Minecraft version',
    'discover.anyVersion': 'All versions',
    'discover.loader': 'Loader',
    'discover.modLoaders': 'Mod loaders',
    'discover.categories': 'Categories',
    'discover.info': 'Information',
    'project.tab.description': 'Description',
    'project.tab.versions': 'Versions',
    'project.tab.gallery': 'Gallery',
    'project.loadingDetails': 'Loading details...',
    'project.detailsFailed': 'Could not load details.',
    'project.noDescription': 'This project has no description.',
    'project.noVersions': 'No versions.',
    'project.noGallery': 'No images.',
    'project.close': 'Close details',
    'project.col.status': 'Status',
    'project.versionType.release': 'Release',
    'project.versionType.beta': 'Beta',
    'project.versionType.alpha': 'Alpha',
    'project.info.creator': 'Creator',
    'project.info.license': 'License',
    'project.info.clientSide': 'Client side',
    'project.info.serverSide': 'Server side',
    'project.info.gameVersions': 'Game versions',
    'project.info.compatibility': 'Compatibility',
    'project.info.tags': 'Tags',
    'project.info.creators': 'Creators',
    'project.info.published': 'Published',
    'project.info.updated': 'Updated',
    'project.info.links': 'Links',
    'project.info.required': 'Required',
    'project.info.optional': 'Optional',
    'project.info.unsupported': 'Unsupported',
    'project.link.discord': 'Discord',
    'project.link.source': 'Source',
    'project.link.issues': 'Issues',
    'project.link.wiki': 'Wiki',
    'project.link.website': 'Website',
    'discover.anyLoader': 'Any loader',
    'discover.autoLoader': 'Automatic compatible loader',
    'discover.sortBy': 'Sort by',
    'discover.pageSize': 'Results per page',
    'discover.source.live': 'Live data',
    'discover.context.label': 'Direct installation',
    'discover.context.note': 'Every installation goes straight to this instance, without intermediate menus.',
    'discover.context.back': 'Back to instance',
    'discover.installDirect': 'Install here',
    'discover.installingDirect': 'Installing...',
    'discover.queued': 'Queued',
    'discover.dep.one': '+{n} dependency',
    'discover.dep.few': '+{n} dependencies',
    'discover.dep.other': '+{n} dependencies',
    'discover.skipped.one': '{n} skipped (no compatible version)',
    'discover.skipped.few': '{n} skipped (no compatible version)',
    'discover.skipped.other': '{n} skipped (no compatible version)',
    'discover.present.one': '{n} already installed',
    'discover.present.few': '{n} already installed',
    'discover.present.other': '{n} already installed',
    'status.installingMods.one': 'Installing {count} mod',
    'status.installingMods.few': 'Installing {count} mods',
    'status.installingMods.other': 'Installing {count} mods',
    'status.installingItems.one': 'Installing {count} item',
    'status.installingItems.few': 'Installing {count} items',
    'status.installingItems.other': 'Installing {count} items',
    'discover.installDirectError': 'Could not install the project into this instance.',
    'discover.installedDirect': 'Installation complete',
    'discover.installedDirectMessage': '{project} ({version}) was installed in {instance}.',
    'discover.installed': 'Installed',
    'curseforge.noDistribution': 'This project disallows automatic downloads: the author only enabled the CurseForge website/app. Download it manually and use Upload files in the Control Center.',
    'curseforge.webOnly': 'Web only',
    'curseforge.openSite': 'Open on CurseForge',
    'compat.installAnyway': 'Install anyway',
    'compat.forceTag': 'Only other versions',
    'compat.warnTitle': 'Install without direct compatibility',
    'compat.warnMessage': '"{title}" only declares compatibility up to {packVersions} and your instance is {instanceVersion}. The newest ({packVersion}) will be installed, which may fail or show visual bugs.',
    'compat.confirmAnyway': 'Install anyway',
    'twin.title': 'Install from Modrinth',
    'twin.message': '"{title}" blocked API downloads on CurseForge, but {author} publishes it on Modrinth as "{twin}". Install the Modrinth version into your instance?',
    'twin.confirm': 'Install from Modrinth',
    'twin.finding': 'Looking up on Modrinth...',
    'twin.findButton': 'Find on Modrinth',
    'twin.fromModrinth': 'Will install from Modrinth (same project, same author, verified).',
    'discover.search': 'Search on Modrinth...',
    'discover.version': 'Version, e.g: 1.21.4',
    'discover.relevance': 'Relevance',
    'discover.downloads': 'Downloads',
    'discover.followers': 'Followers',
    'discover.updated': 'Updated',
    'discover.newest': 'Newest',
    'discover.search.btn': 'Search',
    'discover.ready': 'Ready to search mods and content.',
    'discover.loading': 'Searching on Modrinth...',
    'discover.error': 'Modrinth error',
    'discover.prev': 'Previous',
    'discover.next': 'Next',
    'discover.type.all': 'All',
    'discover.type.mod': 'Mods',
    'discover.type.modpack': 'Modpacks',
    'discover.type.resourcepack': 'Resource packs',
    'discover.type.shader': 'Shaderpacks',
    'discover.type.datapack': 'Datapacks',
    'discover.type.plugin': 'Plugins',
    'discover.type.modSingle': 'Mod',
    'discover.type.modpackSingle': 'Modpack',
    'discover.type.resourcepackSingle': 'Resource pack',
    'discover.type.shaderSingle': 'Shader',
    'discover.project': 'Project',
    'discover.by': 'by {author}',
    'discover.install': 'Install',
    'discover.view': 'View',
    'instances.title': 'Instances',
    'instances.subtitle': 'Choose a game profile to use.',
    'instances.summary.total': 'Total',
    'instances.summary.modded': 'Modded',
    'instances.summary.visible': 'Visible',
    'instances.library.label': 'Library',
    'instances.library.title': 'Your installations',
    'instances.empty': 'No installations yet. Create one to get started.',
    'instances.search': 'Search instance...',
    'instances.add': 'Add installation',
    'instances.import': 'Import modpack',
    'instances.importDesc': 'Upload a file or bring instances from another launcher',
    'instances.uploadFile': 'Upload file',
'instances.importing': 'Importing...',
'instances.importSuccess': 'Modpack imported: {name}',
'instances.importError': 'Error importing modpack',
'instances.importInvalid': 'Invalid .mrpack or .zip file',
    'instances.open': 'Open',
    'instances.current': 'Current',
    'account.title': 'Account manager',
    'account.offline': 'Offline account',
    'account.none': 'No account',
    'account.ms.section': 'Microsoft accounts',
    'account.offline.section': 'Offline accounts',
    'account.add': 'Add',
    'account.placeholder': 'New offline name',
    'account.ms.login': 'Sign in with Microsoft',
    'account.ms.opening': 'Opening Microsoft...',
    'account.ms.waiting': 'Waiting for login...',
    'account.ms.none': 'No Microsoft accounts added.',
    'account.ms.premium': 'Microsoft · Premium',
    'account.ms.active': '· Active',
    'account.offline.active': '· Active',
    'account.offlineNotice': 'Offline mode does not verify your Minecraft license. Minecraft: Java Edition is a paid game. To join most online servers, you need a Microsoft account that has purchased the game.',
    'account.offlineNotice.ok': 'Got it',
    'confirm.delete.account': 'Delete account "{name}"? This action cannot be undone.',
    'confirm.logout.ms': 'Sign out of this Microsoft account? You\'ll need to sign in again to use it.',
    'confirm.delete': 'Delete',
    'settings.recovered': 'Your settings file was damaged. The last good copy was restored.',
    'instances.loadError': 'Could not load the instances.',
    'instance.cfUpdatesError': 'Could not check CurseForge updates.',
    'msg.closeMinecraftConfirm': 'Close Minecraft for "{name}"? Unsaved changes in the game will be lost.',
    'settings.prepare.timeout': 'Preparation is taking too long. Check the instance later.',
    'settings.prepare.cancelled': 'Wait cancelled: preparation continues in the background.',
    'settings.recoveredReset': 'Your settings file was damaged and there was no good copy. Default values were restored.',
    'notice.accounts': 'Your accounts could not be read and were set aside; sign in again.',
    'notice.manifest': 'The content log of {name} was damaged; it was recovered from the backup copy.',
    'notice.manifestReset': 'The content log of {name} was damaged; it was reset.',
    'instance.exportSkipped': 'Exported: {name}. {count} files were not included: {files}',
    'instance.repaired': 'The data for instance "{name}" was damaged. The last good copy was restored.',
    'instance.damaged': 'The data for instance "{name}" is damaged and there is no copy to restore it.',
    'confirm.cancel': 'Cancel',
    'settings.cache.purgeConfirm': 'Temporary files and the launcher cache will be deleted. Your instances and worlds are not touched. Continue?',
    'settings.cache.purgeConfirmOk': 'Clear cache',
    'settings.reset.confirm': 'All settings will go back to their defaults (RAM, resolution, theme, background…). Your instances and accounts are not touched. Continue?',
    'settings.reset.confirmOk': 'Reset',
    'confirm.title': 'Confirm',
    'app.ready': 'Ready',
    'app.launchError': 'Error launching Minecraft',
    'app.minecraftStarting': 'Minecraft starting...',
    'app.playing': 'Playing...',
    'app.downloadingFiles': 'Downloading files...',
    'app.close': 'Close',
    'app.window.minimize': 'Minimize window',
    'app.window.maximize': 'Maximize window',
    'app.window.close': 'Close window',
    'sidebar.collapse': 'Collapse sidebar',
    'sidebar.expand': 'Expand sidebar',
    'nav.main': 'Main navigation',
    'account.open': 'Open account manager',
    'account.mode.offline': 'Offline mode',
    'account.mode.microsoft': 'Microsoft account',
    'account.ms.premiumStatus': 'Microsoft account · Premium',
    'account.none.offline': 'No offline accounts.',
    'account.delete': 'Delete account',
    'account.selected': 'Selected account: {name}',
    'account.name.required': 'Type a name',
    'account.name.invalid': 'Invalid name: use 3-16 letters, numbers or _',
    'account.exists': 'An account with that name already exists',
    'account.added': 'Offline account added: {name}',
    'account.added.microsoft': 'Account added: {name}!',
    'account.logout': 'Sign out',
    'time.now': 'Now',
    'time.minutes': '{count} min ago',
    'time.hours': '{count} h ago',
    'time.days': '{count} days ago',
    'time.weeks': '{count} weeks ago',
    'time.months': '{count} months ago',
    'time.years': '{count} years ago',
    'instance.label': 'Installation',
    'instance.title.fallback': 'Instance',
    'instance.isolatedFolder': 'isolated folder',
    'instance.controlCenter': 'Control center',
    'instance.managerHint': 'Manage content, files, worlds and logs.',
    'instance.loaderLabel': 'Loader',
    'instance.versionLabel': 'Version',
    'instance.modsCount': 'Mods',
    'instance.worldsCount': 'Worlds',
    'instance.quickFolders': 'Quick access',
    'instance.play': 'Play',
    'instance.refresh': 'Refresh',
    'instance.discover': 'Discover',
    'instance.content': 'Content',
    'instance.folders': 'Folders',
    'instance.worlds': 'Worlds',
    'instance.logs': 'Logs',
    'instance.openFolder': 'Open folder',
    'instance.openInstanceFolder': 'Open instance folder',
    'instance.openMods': 'Open mods',
    'instance.minecraftLogs': 'Minecraft logs',
    'instance.launcherLogs': 'Launcher logs',
    'instance.selectedStatus': 'Instance: {name}',
    'instance.folderOpened': 'Instance folder opened',
    'instance.folderOpen': 'Folder opened',
    'instance.modUpdated': 'Mod updated',
    'instance.emptyMods': 'There are no mods in this instance yet',
    'instance.emptyWorlds': 'There are no saved worlds in this instance',
    'instance.emptyLogs': 'No logs to show yet',
    'instance.active': 'Active',
    'instance.disabled': 'Disabled',
    'instance.enable': 'Enable',
    'instance.disable': 'Disable',
    'instance.additionalContent': 'Additional content',
    'instance.searchContent': 'Search {count} projects...',
    'instance.uploadFiles': 'Upload files',
    'instance.browseContent': 'Browse content',
    'instance.filter': 'Filter',
    'instance.filterAll': 'All',
    'instance.filterMods': 'Mods',
    'instance.filterResourcepacks': 'Resource Packs',
    'instance.filterShaders': 'Shaders',
    'instance.filterDatapacks': 'Datapacks',
    'instance.updatesOnly': 'Updates only',
    'instance.updateAll': 'Update all',
    'instance.colProject': 'Project',
    'instance.colVersion': 'Version',
    'instance.colActions': 'Actions',
    'instance.selectAll': 'Select all',
    'instance.selectedCount': '{count} selected',
    'instance.uploaded': 'Uploaded',
    'instance.uploadedHint': 'Manually uploaded file: no linked project',
    'instance.unknownVersion': 'Unknown',
    'instance.seeVersions': 'See all versions of this project',
    'instance.updateAvailable': 'Compatible update available: {version}. click to update',
    'instance.versionsHint': 'Choose which version to install (compatible with your instance first).',
    'instance.viewOnModrinth': 'View on Modrinth',
    'instance.copyName': 'Copy file name',
    'instance.deleteConfirm': 'Delete {name} from the instance?',
    'instance.deleteBulkConfirm': 'Delete {count} files from the instance?',
    'instance.deleted': 'Content deleted',
    'instance.uploading': 'Choosing files...',
    'instance.uploadedOk': '{count} file(s) uploaded',
    'instance.uploadSkipped': '({count} skipped: disallowed type/size or already present)',
    'instance.uploadIsModpack': '“{file}” is a full modpack: install it from Discover instead of uploading it loose',
    'instance.uploadSkipType': '“{file}” is not a valid format to upload (.jar/.zip/.mrpack)',
    'instance.uploadSkipNotLocal': '“{file}” is not on a local drive: copy it to your PC and drop it again',
    'instance.uploadSkipTooLarge': '“{file}” exceeds the maximum size (2 GiB)',
    'instance.uploadSkipUnknown': '“{file}” was not recognized as a mod, resource pack, shader or datapack',
    'instance.uploadSkipUnreadable': '“{file}” could not be read as a ZIP file',
    'instance.dropHint': 'Drag .jar, .zip or .mrpack files here to upload',
    'instance.dropEmpty': 'Could not read any file from the drop',
    'instance.dropFolder': 'Folders cannot be uploaded: drag the loose files instead',
    'instance.updating': 'Updating {name}...',
    'instance.updatedOk': 'Updated: {name}',
    'instance.updateError': 'Could not update',
    'instance.updatingAll': 'Updating {count} project(s)...',
    'instance.updatedAll': '{count} project(s) updated',
    'instance.updatedAllPartial': '{count} project(s) updated, {failed} not updated. {reason}',
    'instance.loaderRaised': '{loader} went from {from} to {to} because your mods require it.',
    'instance.heldBack': '{count} mod(s) were kept on the newest version that works with your loader.',
    'instance.noUpdates': 'Everything is up to date',
    'instance.modsProblems': 'The game will not start: {count} conflict(s) between mods.',
    'instance.modsProblemsTitle': 'Incompatible mods',
    'instance.modsProblemsHint': 'Disable one of the two mods or install the version it asks for.',
    'instance.modsProblemsOk': 'Got it',
    'instance.updatesFound': '{count} compatible update(s)',
    'instance.sortBy': 'Sort',
    'instance.sortName': 'Name (A-Z)',
    'instance.sortRecent': 'Recent',
    'instance.sortSize': 'Size',
    'instance.updateVersion': 'Update version',
    'instance.searchVersion': 'Search version...',
    'instance.showIncompatible': 'Show incompatible',
    'instance.hideIncompatible': 'Hide incompatible',
    'instance.updateTo': 'Update to {version}',
    'instance.updateWarning': 'Updating can break your instance. Review version changelogs and back up first.',
    'instance.noChangelog': 'No changelog for this version.',
    'instance.changelogTitle': 'Changelog',
    'instance.current': 'Current',
    'instance.consoleTab': 'Console',
    'instance.consoleIdle': 'Start your instance in the top right to start receiving live\nlogs!',
    'instance.console.live': 'Live',
    'instance.console.stopped': 'Stopped',
    'instance.console.lines': '{count} lines',
    'instance.console.follow': 'Follow',
    'instance.console.copy': 'Copy',
    'instance.console.copied': 'Console copied',
    'instance.console.clear': 'Clear',
    'instance.updatedAt': 'Updated: {date}',
    'instance.world': 'World',
    'instance.folder.root': 'Instance',
    'instance.folder.saves': 'Worlds',
    'instances.use': 'Use',
    'instances.lastSelected': 'Last selected',
    'instances.stable': 'Stable',
    'instances.modFriendly': 'Compatible with many mods',
    'instances.oldModpacks': 'Good for old modpacks',
    'discover.loaded': 'Results loaded',
    'discover.noResults': 'Nothing found. Try another search.',
    'discover.loadingResults': 'Loading results...',
    'discover.searchFailed': 'Could not search Modrinth.',
    'discover.openingProject': 'Opening project on Modrinth',
    'discover.noDescription': 'No description.',
    'discover.resultsSummary': '{start}-{end} of {total} results',
    'discover.pageSummary': 'Page {page} of {pages}',
    'home.title': 'Home',
    'home.optimized.title': 'Create optimized installation',
    'home.optimized.loading': 'Keo Optimized · loading from Modrinth...',
    'home.optimized.meta': 'Keo Optimized · by {creator} · {downloads} downloads',
    'home.optimized.fallbackDesc': 'Optimization pack to improve FPS while keeping a vanilla-like experience.',
    'home.optimized.versionUnknown': 'Latest',
    'home.optimized.loadError': 'Could not load Keo Optimized from Modrinth.',
    'home.optimized.notFound': 'Could not find Keo Optimized on Modrinth.',
    'home.search.mods': 'Search mods...',
    'home.search.resourcepacks': 'Search resource packs...',
    'home.search.datapacks': 'Search data packs...',
    'home.search.shaders': 'Search shaders...',
    'home.search.content': 'Search content...',
    'home.sort.label': 'Sort by',
    'home.sort.relevance': 'Sort by: Relevance',
    'home.sort.downloads': 'Sort by: Downloads',
    'home.sort.followers': 'Sort by: Followers',
    'home.sort.updated': 'Sort by: Updated',
    'home.sort.newest': 'Sort by: Newest',
    'home.limit.label': 'Results per page',
    'home.limit': 'Show: {count}',
    'home.prevPage': 'Previous page',
    'home.nextPage': 'Next page',
    'home.noCompatible': 'No compatible content for this installation.',
    'home.loadingContent': 'Loading content...',
    'home.searchFailed': 'Could not search content.',
    'home.loadedFor': '{type} for {version} loaded',
    'home.vanillaModsWarning': 'This installation is vanilla. Create one with Fabric, Forge or similar to install mods.',
    'home.installing': 'Installing...',
    'home.installingRelease': 'Installing stable release of {title}',
    'home.installed': 'Installed: {name}',
    'install.title': 'Install content',
    'install.titleProject': 'Install {title}',
    'install.any': 'Any',
    'install.destination': 'Destination',
    'install.destination.downloads': 'Download locally',
    'install.destination.instance': 'Launcher installation',
    'install.destination.newInstance': 'New instance',
    'install.destination.downloadsShort': 'Download locally',
    'install.localPath': 'Path',
    'install.localPath.placeholder': 'Download folder',
    'install.browse': 'Browse…',
    'install.pickFolder': 'Choose download folder',
    'install.instance': 'Installation',
    'install.compatibleVersions': 'Compatible versions',
    'install.versions': 'Versions',
    'install.note': 'Choose version, loader and destination.',
    'install.cancel': 'Cancel',
    'install.install': 'Install',
    'install.download': 'Download',
    'install.downloading': 'Downloading...',
    'install.installing': 'Installing...',
    'install.loadingVersions': 'Loading versions...',
    'install.loadingModpackVersions': 'Loading modpack versions...',
    'install.searchingCompatible': 'Searching compatible versions...',
    'install.checkingCompatibility': 'Checking compatibility...',
    'install.noModpackVersions': 'No versions available for this modpack.',
    'install.noCompatible': 'No compatible versions for that combination.',
    'install.noCompatibleNote': 'Not compatible with that version/loader.',
    'install.noLoaders': 'This version does not list compatible loaders.',
    'install.noVersions': 'No compatible versions.',
    'install.availableVersions': '{count} version(s) available.',
    'install.compatibleFound': '{count} compatible version(s) found.',
    'install.pickVersion': 'Choose a compatible version first',
    'install.done': 'Done: {path}',
    'install.downloaded': 'Downloaded to Downloads',
    'install.installedLauncher': 'Installed in the launcher',
    'create.title': 'Create instance',
    'create.snapshots': 'Show snapshots · test versions',
    'create.baseDeps': 'Install {name} automatically',
    'msg.javaNone': 'No Java',
    'msg.javaPathSaveError': 'Could not save the Java path',
    'msg.javaPathBrowseError': 'Could not browse for the Java path',
    'msg.javaDetectError': 'Could not detect Java',
    'msg.javaDownloading': 'Downloading Java {major}...',
    'msg.javaInstallError': 'Could not install Java',
    'msg.javaInstallErrorMajor': 'Could not install Java {major}.',
    'msg.dataFolderError': 'Could not open the data folder',
    'msg.cachePurgeFailed': 'The cache could not be cleared',
    'msg.cachePurgeError': 'Could not clear the cache',
    'msg.backgroundClearError': 'Could not remove the background image',
    'msg.settingsValidateError': 'Could not validate the settings',
    'msg.settingsReadOnly': 'Settings from a newer version: read-only, nothing is saved.',
    'msg.settingsCorrupt': 'Corrupt settings were kept as a backup ({bak}). Nothing was saved.',
    'msg.settingsNotPersisted': 'The changes were not saved by the main process.',
    'msg.javaPathNotSaved': 'Could not save the Java path (not saved)',
    'msg.settingsNotSaved': 'Could not save the settings (not saved)',
    'msg.settingsResetError': 'Could not restore the settings',
    'msg.genericFail': 'Failed: {error}',
    'msg.githubFail': 'Could not check GitHub',
    'msg.upToDate': 'No updates',
    'msg.errorPrefix': 'Error: {error}',
    'msg.versionsLoadFail': 'Could not load versions',
    'msg.rollbackError': 'Rollback error: {error}',
    'msg.searchingPrevious': 'Looking for the previous version...',
    'msg.noPrevious': 'No previous version found',
    'msg.downgradeError': 'Could not go back to the previous version: {error}',
    'msg.backToTag': 'Go back to {tag} ({source})',
    'msg.sourceStored': 'previously installed version',
    'msg.sourceGithub': 'previous on GitHub',
    'msg.noPreviousAvailable': 'No previous version available',
    'msg.instanceStillOpen': 'Minecraft for «{name}» is still open (PID {pid}) and cannot be checked. Close it from Task Manager.',
    'msg.minecraftClosed': 'Minecraft closed.',
    'msg.minecraftCloseFailed': 'Could not close Minecraft.',
    'msg.skins3dError': '⚠️ 3D error. Using 2D view.',
    'msg.saveFailed': 'Could not save',
    'msg.alreadyUpToDate': 'Already up to date.',
    'msg.pickValidPack': 'Choose a valid .mrpack or .zip file.',
    'msg.downloadingMods': 'Downloading mods...',
    'msg.skinTooLarge': 'The skin is too large to send to the main process.',
    'msg.instanceStillOpenConfirm': 'Minecraft for «{name}» is still open from a previous launcher session. Close it now? Unsaved changes in the game will be lost.',
    'discover.cf.keyTitle': 'CurseForge needs an API key',
    'discover.cf.keyDesc': 'The key is stored encrypted with safeStorage, never as plain text. Paste it once.',
    'settings.beta.desc': 'Beta channel with auto-update. It may contain bugs; the launcher does not roll back to an earlier version by itself.',
    'settings.store.desc': 'Updates arrive through the Microsoft Store. To report inappropriate content in a mod or modpack, or a problem, use the button or email KindyrSupport@gmail.com.',
    'settings.store.report': 'Report content or a problem',
    'settings.discord.status': 'Showing status in Discord',
    'skins.search': 'Search',
    'skins.viewer.loading': 'Loading...',
    'skins.viewer.pickOne': 'PICK A SKIN',
    'create.minecraftVersion': 'Minecraft version',
    'create.searchVersion': 'Search version...',
    'create.note': 'Choose loader and version.',
    'create.create': 'Create installation',
    'create.loadingVersions': 'Loading versions...',
    'create.compatibleVersions': '{count} compatible versions.',
    'create.pickVersion': 'Choose a version first',
    'create.created': 'Installation created: {name}',
    'create.creating': 'Creating...',
    'create.choice.title': 'How do you want to start?',
    'create.choice.modpack': 'Start with a modpack',
    'create.choice.modpackDesc': 'A ready-to-play pack, from Modrinth or an .mrpack or .zip file',
    'create.choice.custom': 'Custom',
    'create.choice.customDesc': 'Choose loader and Minecraft version',
    'create.choice.search': 'Discover modpacks',
    'create.choice.searchDesc': 'From Modrinth, ready to install',
    'create.choice.importFile': 'Import .mrpack or .zip file',
    'create.choice.importFileDesc': 'You already have the file downloaded',
    'create.choice.importExternal': 'Import from another launcher',
    'create.choice.importExternalDesc': 'Prism, CurseForge, Modrinth, SKLauncher or official',
    'external.title': 'Import from another launcher',
    'external.pickLauncher': 'Choose your launcher',
    'external.pickSubtitle': 'Choose where your instances are',
    'external.notFound': 'Not found',
    'external.manualFolder': 'Choose folder manually',
    'external.backLaunchers': 'Launchers',
    'external.instances': 'Instances found',
    'external.noInstances': 'No instances found in that folder.',
    'external.selectAll': 'All',
    'external.selectNone': 'None',
    'external.unsupported': 'Unsupported',
    'external.sharedWarning': '{n} selections share a folder: it will be copied once each. Total: {size}.',
    'external.totalSize': 'Total: {size}',
    'external.selected': '{n} selected',
    'external.importSelected': 'Import selection',
    'external.importing': 'Importing...',
    'external.cancel': 'Cancel',
    'external.importCancelled': 'Import cancelled.',
    'external.importDone': 'Done: {ok} imported, {fail} failed.',
    'external.detectError': 'Could not detect launchers.',
    'external.launcher.prism': 'Prism Launcher',
    'external.launcher.curseforge': 'CurseForge',
    'external.launcher.modrinth': 'Modrinth App',
    'external.launcher.sklauncher': 'SKLauncher',
    'external.launcher.official': 'Official Minecraft',
    'external.desc.prism': 'Bring instances from Prism Launcher',
    'external.desc.curseforge': 'Bring instances from the CurseForge app',
    'external.desc.modrinth': 'Bring instances from the Modrinth app',
    'external.desc.sklauncher': 'Bring instances from SKLauncher',
    'external.desc.official': 'Bring profiles from the official Minecraft launcher',
    'external.chooseFolder': 'Choose folder...',
    'external.instancesTitle': 'Instances',
    'external.profilesTitle': 'Profiles',
    'external.clear': 'Clear',
    'external.continue': 'Continue',
    'create.back': 'Back',
    'create.name': 'Name',
    'create.gameVersion': 'Game version',
    'create.loaderVersion': 'Loader version',
    'create.channel.stable': 'Stable',
    'create.channel.latest': 'Latest',
    'create.channel.other': 'Other',
    'create.channel.release': 'Release',
    'create.channel.beta': 'Beta',
    'create.channel.alpha': 'Alpha',
    'create.otherPlaceholder': '0.16.9',
    'create.badLoaderVersion': 'Type the loader version',
    'create.icon.upload': 'Upload',
    'create.icon.random': 'Randomize',
    'create.icon.customize': 'Customize',
    'create.icon.browseError': 'Could not pick the icon',
    'settings.java.auto': 'Automatic',
    'settings.java.none': 'No Java',
    'settings.java.unknown': 'Unknown',
    'settings.java.loadError': 'Error loading Java installations: {error}',
    'settings.java.renderError': 'Error rendering Java installations',
    'settings.java.saveError': 'Error saving Java path',
    'settings.java.browseError': 'Error browsing Java path',
    'settings.java.detected': 'Java {major} detected',
    'settings.java.detectError': 'Error detecting Java',
    'settings.java.downloading': 'Downloading Java {major}...',
    'settings.java.installed': 'Java {major} installed',
    'settings.java.installError': 'Error installing Java',
    'settings.dataRoot.openError': 'Error opening data folder',
    'settings.cache.purgeFailed': 'Could not purge cache',
    'settings.cache.purgeError': 'Error purging cache',
    'settings.background.loadFailed': 'Could not load image',
    'settings.background.pickError': 'Error choosing background image',
    'settings.background.clearError': 'Error removing background image',
    'settings.validation.username': 'Invalid offline name: use 3-16 letters, numbers or _',
    'settings.validation.ram': 'Invalid RAM: use something like 2048, 4096M or 4G',
    'settings.validation.ramOrder': 'Minimum RAM cannot be greater than maximum RAM',
    'settings.validation.error': 'Error validating settings',
    'settings.saveError': 'Error saving settings',
    'settings.readError': 'Could not read settings. Retrying…',
    'settings.unsavedChanges': 'You have unsaved changes in Settings. Leave without saving?',
    'settings.unsavedLeave': 'Leave without saving',
    'skins.applyConfirm': 'Applying this skin will replace the current skin on your Microsoft account. Continue?',
    'skins.applyConfirmOk': 'Apply skin',
    'skins.fileTooLarge': 'The image exceeds the maximum size (5 MB).',
    'terms.title': 'Terms of use',
    'terms.text': 'Before using Kindyr, please read and accept the Terms of Use and the Privacy Policy. If you do not agree, exit the application.',
    'terms.linkTerms': 'Terms of Use',
    'terms.linkPrivacy': 'Privacy Policy',
    'terms.accept': 'I accept',
    'terms.exit': 'Exit',
    'terms.saveError': 'Could not save your acceptance. Please try again.',
    'terms.openError': 'Could not open the link.',
    'onboarding.title': 'Welcome to Kindyr',
    'onboarding.step': 'Step {current} of {total}',
    'onboarding.back': 'Back',
    'onboarding.next': 'Next',
    'onboarding.account.title': 'Choose your account',
    'onboarding.account.desc': 'Choose how you want to play in this launcher.',
    'onboarding.account.ms': 'Microsoft account',
    'onboarding.account.msDesc': 'Official sign-in · premium servers',
    'onboarding.account.msHint': 'Sign in to continue.',
    'onboarding.account.offline': 'Offline mode',
    'onboarding.account.offlineDesc': 'No account · only servers without verification',
    'onboarding.account.name': 'Your player name',
    'onboarding.account.nameHint': '3 to 16 letters, numbers or underscores.',
    'onboarding.theme.title': 'Choose your theme',
    'onboarding.theme.desc': 'You can change it at any time in Settings.',
    'onboarding.theme.midnightDesc': 'Deep blue, the classic Kindyr look',
    'onboarding.theme.navyDesc': 'Dark, compact and high contrast',
    'onboarding.theme.azureDesc': 'Bright, more electric blue',
    'onboarding.theme.forestDesc': 'Dark green and calm',
    'onboarding.theme.crimsonDesc': 'Intense red on a dark background',
    'onboarding.theme.emberDesc': 'Warm, with burnt-orange tones',
    'onboarding.theme.grapeDesc': 'Deep violet',
    'onboarding.theme.steelDesc': 'Light, clean and sober',
    'onboarding.theme.oscuroDesc': 'Near-black grey, no glow',
    'onboarding.lang.title': 'Choose your language',
    'onboarding.lang.desc': 'The interface changes instantly.',
    'onboarding.terms.title': 'Terms and privacy',
    'onboarding.terms.desc': 'Read the full texts before continuing.',
    'onboarding.terms.tabs': 'Legal documents',
    'onboarding.terms.loading': 'Loading text...',
    'onboarding.terms.loadError': 'The text could not be loaded. Try again.',
    'onboarding.terms.accept': 'Accept the Terms of Use and the Privacy Policy',
    'terms.requiredToPlay': 'Accept the Terms of Use to be able to play.',
    'settings.gate.title': 'Settings cannot be read',
    'settings.gate.desc': 'Kindyr needs to read its settings to know whether you already accepted the Terms of Use. It retries by itself every few seconds; until then the launcher cannot be used.',
    'settings.gate.retry': 'Retry now',
    'onboarding.terms.retry': 'Try again',
    'onboarding.terms.fallback': 'You can also read them in your browser:',
    'settings.resetError': 'Error resetting settings',
    'skins.apply': 'Apply skin',
    'skins.kicker': 'PLAYER IDENTITY',
    'skins.title': 'Skins',
    'skins.subtitle': 'Find, preview and save your next look.',
    'skins.dragRotate': 'Drag to rotate',
    'skins.upload': 'Upload skin',
    'skins.saveFavorite': 'Save favorite',
    'skins.popular': 'Popular',
    'skins.favorites': 'Favorites',
    'skins.uploadTab': 'Upload',
    'skins.featured': 'Featured players',
    'skins.loading': 'Loading players...',
    'skins.searching': 'Searching "{q}"...',
    'skins.searchResult': 'Result — {name}',
    'skins.searchNotFound': 'User <strong>"{q}"</strong> not found.<br>Make sure the name is exact.',
    'skins.sourcePopular': 'POPULAR',
    'skins.sourceSearch': 'SEARCH',
    'skins.sourceFavorite': 'FAVORITE',
    'skins.sourceUpload': 'OWN',
    'skins.sourceEquipped': 'EQUIPPED',
    'skins.equipped': 'Equipped skin — your current premium skin',
    'skins.modelClassic': 'CLASSIC',
    'skins.modelSlim': 'SLIM',
    'skins.view2dActive': '✓ 2D view active',
    'skins.skinLoaded': '✓ Skin loaded',
    'skins.skinLoadError': '❌ Error loading skin',
    'skins.viewerNotInitialized': '❌ Viewer not initialized',
    'skins.skinApplied': '✓ Skin applied. Will appear in game.',
    'skins.skinSavedLocal': '✓ Saved locally (only visible to you).',
    'skins.tryAgain': 'try again',
    'skins.applying': 'Applying...',
    'skins.favoriteSaved': '★ Saved to favorites',
    'skins.noFavorites': 'You don\'t have favorite skins yet.<br>Mark a skin with ★ to save it here.',
    'skins.myFavorites': 'My favorites ({count})',
    'skins.dragDrop': 'Drag your skin here',
    'skins.orclick': 'or click to select a file<br>',
    'skins.fileSpec': '<span style="font-size:11px;color:#555">PNG · 64×64 or 64×32 px</span>',
    'skins.pngOnly': 'Only .png files are accepted',
    'skins.previewReady': '✓ Preview ready. click "Apply skin".',
    'skins.selectSkin': 'Select a skin to begin',
    'skins.webglUnavailable': '⚠️ WebGL unavailable. Using 2D view.',
    'skins.skinview3dUnavailable': '⚠️ skinview3d unavailable. Using 2D view.',
    'skins.error3d': '⚠️ 3D error. Using 2D view.',
    'skins.skinview3dLoadError': '❌ Error: Could not load 3D viewer. Check your connection.',
    'project.role.owner': 'Owner',
    'project.role.admin': 'Administrator',
    'project.role.moderator': 'Moderator',
    'project.role.member': 'Member',
    'project.role.author': 'Author',
    'cat.adventure': 'Adventure',
    'cat.adventure-and-rpg': 'Adventure and RPG',
    'cat.adventure-rpg': 'Adventure RPG',
    'cat.animated': 'Animated',
    'cat.admin-tools': 'Admin Tools',
    'cat.anti-griefing-tools': 'Anti Griefing Tools',
    'cat.atmosphere': 'Atmosphere',
    'cat.audio': 'Audio',
    'cat.technology-automation': 'Automation',
    'cat.blocks': 'Blocks',
    'cat.bug-fixes': 'Bug Fixes',
    'cat.cartoon': 'Cartoon',
    'cat.challenging': 'Challenging',
    'cat.chat-related': 'Chat Related',
    'cat.colored-lighting': 'Colored Lighting',
    'cat.combat': 'Combat',
    'cat.combat-pvp': 'Combat Pvp',
    'cat.cosmetic': 'Cosmetic',
    'cat.creativemode': 'Creativemode',
    'cat.cursed': 'Cursed',
    'cat.decoration': 'Decoration',
    'cat.developer-tools': 'Developer Tools',
    'cat.economy': 'Economy',
    'cat.education': 'Education',
    'cat.technology-energy': 'Energy',
    'cat.entities': 'Entities',
    'cat.environment': 'Environment',
    'cat.equipment': 'Equipment',
    'cat.expert': 'Expert',
    'cat.exploration': 'Exploration',
    'cat.extra-large': 'Extra Large',
    'cat.fantasy': 'Fantasy',
    'cat.technology-farming': 'Farming',
    'cat.fixes': 'Fixes',
    'cat.foliage': 'Foliage',
    'cat.font-packs': 'Font Packs',
    'cat.fonts': 'Fonts',
    'cat.food': 'Food',
    'cat.mc-food': 'Mc Food',
    'cat.fun': 'Fun',
    'cat.game-mechanics': 'Game Mechanics',
    'cat.general': 'General',
    'cat.technology-genetics': 'Genetics',
    'cat.gui': 'Gui',
    'cat.high': 'High',
    'cat.horror': 'Horror',
    'cat.informational': 'Informational',
    'cat.items': 'Items',
    'cat.library': 'Library',
    'cat.library-api': 'Library API',
    'cat.lightweight': 'Lightweight',
    'cat.locale': 'Locale',
    'cat.low': 'Low',
    'cat.magic': 'Magic',
    'cat.management': 'Management',
    'cat.map-based': 'Map Based',
    'cat.map-information': 'Map Information',
    'cat.mc-miscellaneous': 'Mc Miscellaneous',
    'cat.mechanics': 'Mechanics',
    'cat.medieval': 'Medieval',
    'cat.medium': 'Medium',
    'cat.mini-game': 'Mini Game',
    'cat.minigame': 'Minigame',
    'cat.miscellaneous': 'Miscellaneous',
    'cat.mod-support': 'Mod Support',
    'cat.modern': 'Modern',
    'cat.models': 'Models',
    'cat.modded': 'Modded',
    'cat.multiplayer': 'Multiplayer',
    'cat.optimization': 'Optimization',
    'cat.photo-realistic': 'Photo Realistic',
    'cat.technology-player-transport': 'Player Transport',
    'cat.technology-processing': 'Processing',
    'cat.quests': 'Quests',
    'cat.realistic': 'Realistic',
    'cat.reflections': 'Reflections',
    'cat.role-playing': 'Role Playing',
    'cat.sci-fi': 'Sci Fi',
    'cat.screenshot': 'Screenshot',
    'cat.semi-realistic': 'Semi Realistic',
    'cat.server-utility': 'Server Utility',
    'cat.shadows': 'Shadows',
    'cat.simplistic': 'Simplistic',
    'cat.small-light': 'Small Light',
    'cat.social': 'Social',
    'cat.storage': 'Storage',
    'cat.tech': 'Tech',
    'cat.technology': 'Technology',
    'cat.teleportation': 'Teleportation',
    'cat.themed': 'Themed',
    'cat.traditional': 'Traditional',
    'cat.transportation': 'Transportation',
    'cat.technology-item-fluid-energy-transport': 'Item Fluid Energy Transport',
    'cat.tweaks': 'Tweaks',
    'cat.twitch-integration': 'Twitch Integration',
    'cat.utility': 'Utility',
    'cat.utility-qol': 'Utility QoL',
    'cat.vanilla-like': 'Vanilla Like',
    'cat.website-administration': 'Website Administration',
    'cat.world-biomes': 'World Biomes',
    'cat.world-dimensions': 'World Dimensions',
    'cat.world-editing-and-management': 'World Editing and Management',
    'cat.world-generators': 'World Generators',
    'cat.world-ores-resources': 'World Ores Resources',
    'cat.world-structures': 'World Structures',
    'cat.world-gen': 'World Generation',
    'cat.worldgen': 'Worldgen',
    'status.downloading': 'Downloading {percent}%',
    'status.preparing': 'Preparing the game',
    'status.playing': 'Playing',
    'status.error': 'Error: {reason}',
    'status.reason.launch': 'could not open the game',
    'discover.subtitle.curseforge': 'Explore real projects published on CurseForge.',
    'create.ramMin': 'Minimum (MB)',
    'create.ramMax': 'Maximum (MB)',
  }
}

let settings = {
  username: '',
  minRam: '2G',
  maxRam: '4G',
  minRamMb: 2048,
  maxRamMb: 4096,
  language: 'es',
  theme: DEFAULT_THEME,
  backgroundImage: '',
  javaArgs: '',
  maxConcurrentDownloads: 6,
  eagerPrepareOnCreate: true,
  discordRPC: true
}
let accounts = []
let activeInstanceTab = 'content'
let launcherInstances = []
const RECENT_INSTANCES_KEY = 'kindyr-recent-instances'
const MAX_RECENT_INSTANCES = 6

function t(key, vars = {}) {
  const dict = I18N[settings.language] || I18N.es
  let text = dict[key] || I18N.es[key] || key
  Object.keys(vars).forEach(name => {
    const placeholder = '{' + name + '}'
    const value = String(vars[name] ?? '')
    text = text.split(placeholder).join(value)
  })
  return text
}

// Forma plural de una clave del diccionario: `base.one`, `base.few` o `base.other` según el idioma de la interfaz
// (ruso distingue 1 / 2-4 / resto; los demás, 1 / resto).
function tCount(base, n, vars = {}) {
  const m10 = n % 10
  const m100 = n % 100
  let form = 'other'
  if (settings.language === 'ru') {
    if (m10 === 1 && m100 !== 11) form = 'one'
    else if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) form = 'few'
  } else if (n === 1) form = 'one'
  return t(base + '.' + form, vars)
}

// Locale BCP 47 para formatear fechas y números según el idioma de la UI.
function uiLocale() {
  return ({ en: 'en-US', ru: 'ru-RU', pt: 'pt-BR' })[settings.language] || 'es-ES'
}

function applyLanguage() {
  document.documentElement.lang = I18N[settings.language] ? settings.language : 'es'

  translateElement(document)

  const navTranslations = {
    'nav-home': 'nav.home',
    'nav-instances': 'nav.instances',
    'nav-discover': 'nav.discover',
    'nav-skins': 'nav.skins',
    'nav-settings': 'nav.settings'
  }
  Object.entries(navTranslations).forEach(([id, key]) => {
    const nav = document.getElementById(id)
    if (!nav) return
    const label = nav.querySelector('.nav-label')
    const translated = t(key)
    if (label) label.textContent = translated
    nav.dataset.viewTitle = translated
  })

  const topbarTitle = document.getElementById('topbar-title')
  if (topbarTitle && topbarTitle.dataset.i18nKey) topbarTitle.textContent = t(topbarTitle.dataset.i18nKey)

  if (typeof renderDiscoverTypes === 'function') renderDiscoverTypes()
  if (typeof syncDiscoverContextView === 'function') syncDiscoverContextView(false)
  if (typeof renderLauncherInstancesList === 'function') renderLauncherInstancesList()
  if (typeof renderRecentInstances === 'function') renderRecentInstances()
  if (typeof renderKeoOptimizedCard === 'function') renderKeoOptimizedCard(typeof keoOptimizedProject !== 'undefined' ? keoOptimizedProject : null)
  if (typeof renderAccounts === 'function') renderAccounts()
  if (typeof applyActiveAccount === 'function') applyActiveAccount(settings.username, settings.accountType || 'offline')
  if (typeof renderJavaInstalls === 'function') renderJavaInstalls(true)
  if (typeof updateHomeView === 'function') updateHomeView()
  if (typeof loadInstanceDetailContent === 'function' && document.getElementById('instance-detail-view')?.classList.contains('active')) {
    loadInstanceDetailContent()
  }

  // Textos que genera cada sección al cargar (etiquetas de los interruptores de Ajustes): se refrescan al cambiar de idioma.
  if (typeof applyExtraSettingsToForm === 'function') { try { applyExtraSettingsToForm() } catch {} }

  if (typeof syncKindyrSelects === 'function') syncKindyrSelects()
}

function translateElement(root) {
  root.querySelectorAll('[data-i18n]').forEach(el => {
    const key = el.getAttribute('data-i18n')
    if (key) {
      const translated = t(key)
      // Claves con HTML (skins.searchNotFound) deben usar innerHTML
      if (translated.includes('<')) el.innerHTML = translated
      else el.textContent = translated
    }
  })
  
  root.querySelectorAll('[data-i18n-placeholder]').forEach(el => {
    const key = el.getAttribute('data-i18n-placeholder')
    if (key) el.placeholder = t(key)
  })

  root.querySelectorAll('[data-i18n-title]').forEach(el => {
    const key = el.getAttribute('data-i18n-title')
    if (key) el.title = t(key)
  })

  root.querySelectorAll('[data-i18n-aria-label]').forEach(el => {
    const key = el.getAttribute('data-i18n-aria-label')
    if (key) el.setAttribute('aria-label', t(key))
  })

  root.querySelectorAll('[data-i18n-view-title]').forEach(el => {
    const key = el.getAttribute('data-i18n-view-title')
    if (key) el.dataset.viewTitle = t(key)
  })

  root.querySelectorAll('option[data-i18n]').forEach(el => {
    const key = el.getAttribute('data-i18n')
    if (key) el.textContent = t(key)
  })
}

const kindyrSelectIcons = {
  'install-loader': 'fa-gears',
  'install-destination': 'fa-folder-open',
  'install-instance': 'fa-layer-group',
  'discover-version': 'fa-cube',
  'discover-loader': 'fa-gears',
  'discover-sort': 'fa-arrow-down-wide-short',
  'discover-limit': 'fa-list-ol'
}

let kindyrSelectsInitialized = false
let openKindyrSelect = null

function closeKindyrSelects(except = null) {
  const wrapper = openKindyrSelect
  if (!wrapper || wrapper === except) return
  wrapper.classList.remove('open')
  const trigger = wrapper.querySelector('.kindyr-select-trigger')
  const menu = wrapper.querySelector('.kindyr-select-menu')
  const chevron = wrapper.querySelector('.kindyr-select-chevron')
  if (trigger) trigger.setAttribute('aria-expanded', 'false')
  if (menu) menu.hidden = true
  if (chevron) chevron.className = 'fa-solid fa-chevron-down kindyr-select-chevron'
  openKindyrSelect = null
}

// Compara las opciones con la última foto guardada [value, textContent, disabled] sin serializarlas en cada sincronía.
function kindyrOptionsChanged(state, options) {
  const prev = state.optionsSnapshot
  if (!prev || prev.length !== options.length) return true
  for (let i = 0; i < options.length; i++) {
    const [value, text, disabled] = prev[i]
    if (value !== options[i].value || text !== options[i].textContent || disabled !== options[i].disabled) return true
  }
  return false
}

function syncKindyrSelect(select) {
  const state = select?.__kindyrSelect
  if (!state) return

  const { trigger, label, menu } = state
  const options = Array.from(select.options)
  const selectedOption = select.options[select.selectedIndex]
  label.textContent = selectedOption?.textContent?.trim() || select.getAttribute('placeholder') || ''
  trigger.disabled = select.disabled
  trigger.setAttribute('aria-label', select.getAttribute('aria-label') || label.textContent)

  if (kindyrOptionsChanged(state, options)) {
    menu.replaceChildren()
    state.optionButtons = options.map((option, index) => {
      const item = document.createElement('button')
      item.type = 'button'
      item.className = 'type-chip kindyr-select-option'
      item.setAttribute('role', 'option')

      const marker = document.createElement('i')
      marker.setAttribute('aria-hidden', 'true')
      const text = document.createElement('span')
      text.textContent = option.textContent.trim()
      item.append(marker, text)
      // El clic lo atiende el listener de captura de initKindyrSelects (ver allí por qué). Se guarda el índice y no
      // el <option>: si la lista se vuelve a generar con las mismas opciones, el menú no se reconstruye y un
      // <option> guardado quedaría desconectado del <select>.
      item.__kindyrOption = { index, select, trigger }
      menu.appendChild(item)
      return { item, marker }
    })
    state.optionsSnapshot = options.map(option => [option.value, option.textContent, option.disabled])
  }

  state.optionButtons.forEach(({ item, marker }, index) => {
    const option = options[index]
    const isSelected = index === select.selectedIndex
    item.classList.toggle('active', isSelected)
    item.disabled = option.disabled
    item.setAttribute('aria-selected', String(isSelected))
    marker.className = 'fa-solid ' + (isSelected ? 'fa-square-check' : 'fa-square')
  })
}

// Un ancestro con transform/filter/backdrop-filter/contain hace que position: fixed sea relativo a él (p. ej. el
// fondo de los modales, que lleva backdrop-filter). Devuelve ese ancestro, o null si el menú se coloca respecto a
// la ventana.
function kindyrMenuContainingBlock(el) {
  for (let node = el.parentElement; node && node !== document.documentElement; node = node.parentElement) {
    const style = getComputedStyle(node)
    if (style.transform !== 'none' || style.filter !== 'none' || style.perspective !== 'none' ||
        (style.backdropFilter && style.backdropFilter !== 'none') || /paint|layout|strict|content/.test(style.contain)) return node
  }
  return null
}

// Coloca el menú abierto. Con position: fixed no lo recorta un contenedor con scroll (p. ej. el cuerpo del
// modal Crear, donde el menú de versiones quedaba oculto); se abre hacia donde haya más sitio en la ventana.
function placeKindyrMenu(wrapper, menu) {
  menu.style.position = menu.style.left = menu.style.top = menu.style.bottom = menu.style.width = menu.style.maxHeight = ''
  const rect = wrapper.getBoundingClientRect()
  const width = Math.max(rect.width, 220)
  const gap = 7
  const margin = 12
  // Límite vertical: la parte visible del contenedor con scroll más cercano (p. ej. el cuerpo del modal, para
  // no tapar su cabecera ni su pie), recortada a la ventana.
  let boundTop = 0
  let boundBottom = window.innerHeight
  for (let node = wrapper.parentElement; node && node !== document.body; node = node.parentElement) {
    if (/(auto|scroll|hidden|clip)/.test(getComputedStyle(node).overflowY)) {
      const box = node.getBoundingClientRect()
      boundTop = Math.max(boundTop, box.top)
      boundBottom = Math.min(boundBottom, box.bottom)
      break
    }
  }
  const below = boundBottom - rect.bottom - gap - (boundBottom === window.innerHeight ? margin : 4)
  const above = rect.top - boundTop - gap - (boundTop === 0 ? margin : 4)
  const wanted = Math.min(menu.scrollHeight, 270)
  const up = below < wanted && above > below
  wrapper.classList.remove('align-right', 'align-up')
  // Coordenadas de ventana pasadas al bloque contenedor del position: fixed (la ventana o el ancestro que lo atrapa).
  const block = kindyrMenuContainingBlock(wrapper)
  const origin = block ? block.getBoundingClientRect() : { left: 0, top: 0, bottom: window.innerHeight }
  menu.style.position = 'fixed'
  menu.style.left = (Math.max(margin, Math.min(rect.left, window.innerWidth - margin - width)) - origin.left) + 'px'
  menu.style.width = width + 'px'
  menu.style.maxHeight = Math.max(120, Math.min(270, up ? above : below)) + 'px'
  if (up) {
    menu.style.top = 'auto'
    menu.style.bottom = (origin.bottom - rect.top + gap) + 'px'
  } else {
    menu.style.top = (rect.bottom + gap - origin.top) + 'px'
    menu.style.bottom = 'auto'
  }
}

function enhanceKindyrSelect(select) {
  if (!(select instanceof HTMLSelectElement) || select.__kindyrSelect) return

  const wrapper = document.createElement('div')
  wrapper.className = 'kindyr-select'
  const trigger = document.createElement('button')
  trigger.type = 'button'
  trigger.className = 'type-chip kindyr-select-trigger'
  trigger.setAttribute('aria-haspopup', 'listbox')
  trigger.setAttribute('aria-expanded', 'false')

  const triggerContent = document.createElement('span')
  const icon = document.createElement('i')
  icon.className = 'fa-solid ' + (kindyrSelectIcons[select.id] || 'fa-list')
  icon.setAttribute('aria-hidden', 'true')
  const label = document.createElement('span')
  label.className = 'kindyr-select-label'
  const chevron = document.createElement('i')
  chevron.className = 'fa-solid fa-chevron-down kindyr-select-chevron'
  chevron.setAttribute('aria-hidden', 'true')
  triggerContent.append(icon, label)
  trigger.append(triggerContent, chevron)

  const menu = document.createElement('div')
  menu.className = 'kindyr-select-menu'
  menu.setAttribute('role', 'listbox')
  menu.hidden = true

  select.parentNode.insertBefore(wrapper, select)
  wrapper.append(select, trigger, menu)
  select.classList.add('kindyr-native-select')
  select.__kindyrSelect = { wrapper, trigger, label, menu }
  select.__kindyrSync = () => syncKindyrSelect(select)
  trigger.__kindyrToggle = () => {
    if (select.disabled) return
    const shouldOpen = !wrapper.classList.contains('open')
    closeKindyrSelects(wrapper)
    wrapper.classList.toggle('open', shouldOpen)
    menu.hidden = !shouldOpen
    trigger.setAttribute('aria-expanded', String(shouldOpen))
    chevron.className = 'fa-solid fa-chevron-' + (shouldOpen ? 'up' : 'down') + ' kindyr-select-chevron'
    openKindyrSelect = shouldOpen ? wrapper : null
    if (shouldOpen) placeKindyrMenu(wrapper, menu)
  }
  select.addEventListener('change', () => syncKindyrSelect(select))
  syncKindyrSelect(select)
}

function syncKindyrSelects(root = document) {
  const selects = root instanceof HTMLSelectElement
    ? [root]
    : Array.from(root.querySelectorAll?.('select') || [])
  selects.forEach(select => {
    if (select.__kindyrSync) select.__kindyrSync()
    else enhanceKindyrSelect(select)
  })
}

function patchKindyrSelectProperty(property) {
  const descriptor = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, property)
  if (!descriptor?.get || !descriptor?.set || descriptor.set.__kindyrPatched) return
  const nativeSetter = descriptor.set
  const patchedSetter = function(value) {
    nativeSetter.call(this, value)
    queueMicrotask(() => this.__kindyrSync?.())
  }
  patchedSetter.__kindyrPatched = true
  Object.defineProperty(HTMLSelectElement.prototype, property, {
    ...descriptor,
    set: patchedSetter
  })
}

// Accesibilidad de los modales (.modal-backdrop.active), también los creados al vuelo:
// - Escape cierra el de más arriba pulsando su propio botón de cierre (misma lógica que el ×).
//   Si hay un desplegable abierto, Escape solo lo cierra a él.
// - Tab / Shift+Tab se quedan dentro del modal (focus trap).
// - Al abrir, el foco entra en el modal; al cerrar, vuelve al elemento que lo abrió.
let modalA11yReady = false
function activeModals() {
  return Array.from(document.querySelectorAll('.modal-backdrop.active'))
}
function topModal() {
  const list = activeModals()
  if (!list.length) return null
  const over = list.find(m => m.id === 'confirm-modal') || list.find(m => m.id === 'compat-warn-modal')
  return over || list[list.length - 1]
}
function modalFocusables(modal) {
  const selector = 'a[href], button, input, select, textarea, summary, [tabindex]'
  return Array.from(modal.querySelectorAll(selector)).filter(el => {
    if (el.disabled || el.getAttribute('tabindex') === '-1' || el.hidden) return false
    if (el.type === 'hidden' || el.closest('[hidden]')) return false
    return el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden'
  })
}
function closeTopModal() {
  const modal = topModal()
  // Los modales bloqueantes (términos de uso) no se cierran con Escape: solo con su propio botón.
  if (!modal || modal.dataset.blocking === 'true') return false
  const closer = modal.querySelector('.modal-close, .content-versions-close, [data-click^="close"]')
  if (closer) closer.click()
  else modal.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  return true
}
function initModalA11y() {
  if (modalA11yReady) return
  modalA11yReady = true
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape') {
      if (openKindyrSelect || event.defaultPrevented) return
      const details = document.getElementById('discover-details')
      if (!topModal() && details && !details.hidden && details.getClientRects().length > 0 && typeof closeProjectDetails === 'function') {
        closeProjectDetails()
        event.preventDefault()
        return
      }
      if (closeTopModal()) event.preventDefault()
      return
    }
    if (event.key !== 'Tab') return
    const modal = topModal()
    if (!modal) return
    const items = modalFocusables(modal)
    if (!items.length) {
      event.preventDefault()
      return
    }
    const first = items[0]
    const last = items[items.length - 1]
    const current = document.activeElement
    if (!modal.contains(current)) {
      event.preventDefault()
      first.focus()
    } else if (event.shiftKey && (current === first || current.getAttribute('role') === 'dialog')) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && current === last) {
      event.preventDefault()
      first.focus()
    }
  }, true)
  const opener = new WeakMap()
  const wasActive = new WeakSet()
  const sync = target => {
    if (!(target instanceof Element) || !target.classList.contains('modal-backdrop')) return
    const active = target.classList.contains('active')
    if (active && !wasActive.has(target)) {
      wasActive.add(target)
      const from = document.activeElement
      if (from && from !== document.body && !target.contains(from)) opener.set(target, from)
      setTimeout(() => {
        if (!target.classList.contains('active') || target.contains(document.activeElement)) return
        const items = modalFocusables(target)
        const dialog = target.querySelector('[role="dialog"]')
        if (items.length) items[0].focus()
        else if (dialog) { dialog.setAttribute('tabindex', '-1'); dialog.focus() }
      }, 0)
    } else if (!active && wasActive.has(target)) {
      wasActive.delete(target)
      const back = opener.get(target)
      opener.delete(target)
      const focusInside = target.contains(document.activeElement) || document.activeElement === document.body
      if (back && back.isConnected && focusInside && back.getClientRects().length > 0) back.focus()
    }
  }
  // Solo los backdrops de modal (hijos directos de body) y sus cambios de clase, no todo el documento.
  const watchModal = modal => {
    modalObserver.observe(modal, { attributes: true, attributeFilter: ['class'] })
    sync(modal)
  }
  const modalObserver = new MutationObserver(records => {
    for (const record of records) {
      if (record.type === 'attributes') sync(record.target)
      else record.addedNodes.forEach(node => {
        if (node instanceof Element && node.classList.contains('modal-backdrop')) watchModal(node)
      })
    }
  })
  document.querySelectorAll('.modal-backdrop').forEach(watchModal)
  modalObserver.observe(document.body, { childList: true })
}

function initKindyrSelects() {
  if (kindyrSelectsInitialized) return
  kindyrSelectsInitialized = true
  patchKindyrSelectProperty('value')
  syncKindyrSelects()

  // Solo las zonas con selectores: el contenido de las secciones y cada modal. El body se mira sin subárbol
  // (para detectar modales nuevos, que se añaden como hijos directos) y no se recorre todo el documento.
  const observer = new MutationObserver(mutations => {
    mutations.forEach(mutation => mutation.addedNodes.forEach(node => {
      if (!(node instanceof Element)) return
      if (node.matches('select')) enhanceKindyrSelect(node)
      node.querySelectorAll?.('select').forEach(enhanceKindyrSelect)
      if (node.parentElement === document.body && node.classList.contains('modal-backdrop')) watchSelectRoot(node)
    }))
  })
  const watchSelectRoot = root => observer.observe(root, { childList: true, subtree: true })
  observer.observe(document.body, { childList: true })
  document.querySelectorAll('.content, .modal-backdrop').forEach(watchSelectRoot)

  // Clics de los desplegables en FASE DE CAPTURA sobre document: dentro de un modal con data-stop, el
  // despachador de ui-actions.js corta la propagación en captura y los listeners puestos en el propio botón
  // nunca se ejecutaban (por eso el desplegable de versiones del modal Crear no se abría). stopPropagation no
  // impide otros listeners del mismo nodo, así que este siempre corre.
  document.addEventListener('click', event => {
    const target = event.target instanceof Element ? event.target : null
    const item = target?.closest('.kindyr-select-option')
    if (item?.__kindyrOption) {
      const { index, select, trigger } = item.__kindyrOption
      const option = select.options[index]
      if (!option || option.disabled) return
      option.selected = true
      select.dispatchEvent(new Event('change', { bubbles: true }))
      closeKindyrSelects()
      trigger.focus()
      return
    }
    const trigger = target?.closest('.kindyr-select-trigger')
    if (trigger?.__kindyrToggle) {
      trigger.__kindyrToggle()
      return
    }
    if (openKindyrSelect && !(target && openKindyrSelect.contains(target))) closeKindyrSelects()
  }, true)
  // Sin foco al pulsar una opción: el foco desplazaría el contenedor y el menú se cerraría antes del clic.
  document.addEventListener('mousedown', event => {
    if (event.target instanceof Element && event.target.closest('.kindyr-select-option')) event.preventDefault()
  }, true)
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape') closeKindyrSelects()
  })
  initModalA11y()
  // El menú fijo no sigue al contenido: se cierra al desplazar la página (salvo su propia lista) o al redimensionar.
  document.addEventListener('scroll', event => {
    if (openKindyrSelect && !(event.target instanceof Node && openKindyrSelect.contains(event.target))) closeKindyrSelects()
  }, true)
  window.addEventListener('resize', () => closeKindyrSelects())
}

function applyTheme() {
  document.documentElement.dataset.theme = settings.theme || 'midnight'
  document.documentElement.style.colorScheme = settings.theme === 'steel' ? 'light' : 'dark'
  // Solo los chips de tema: otros grupos de botones (modo de lanzamiento, resolución...) comparten la clase .theme-chip.
  const themeChips = document.querySelectorAll('.theme-chip[data-theme]')
  themeChips.forEach(chip => {
    chip.classList.toggle('active', chip.dataset.theme === settings.theme)
  })
  const logoEl = document.querySelector('.logo-area img')
  if (logoEl) {
    const logoSrc = settings.theme === 'steel' ? 'assets/logo-light.png' : 'assets/logo-dark.png'
    logoEl.style.display = ''
    if (!logoEl.src.endsWith(logoSrc)) logoEl.src = logoSrc
  }
}

// Idioma y tema: los usan Ajustes y el onboarding (onboarding.js), así que viven aquí y no en la sección de Ajustes.
function selectLanguage(lang, button) {
  settings.language = lang
  commitSettings()
  document.querySelectorAll('.lang-chip').forEach(chip => chip.classList.remove('active'))
  if (button) button.classList.add('active')
  applyLanguage()
}

function selectTheme(theme, button) {
  settings.theme = theme
  commitSettings()
  document.querySelectorAll('.theme-chip[data-theme]').forEach(chip => chip.classList.remove('active'))
  if (button) button.classList.add('active')
  applyTheme()
}

// Ruta de Windows -> file:///. Cada segmento se codifica (espacios, #, %, comillas...) y la unidad (C:) se deja tal cual.
function toFileUrl(filePath) {
  if (!filePath) return ''
  if (filePath.startsWith('file://')) return filePath
  const normalized = filePath.replace(/\\/g, '/')
  const drive = normalized.match(/^[A-Za-z]:/)
  const rest = drive ? normalized.slice(drive[0].length) : normalized.replace(/^\/+/, '')
  return 'file:///' + (drive ? drive[0] : '') + rest.split('/').map(encodeURIComponent).join('/')
}

// Valor para url("...") en CSS: escapa comillas, barras invertidas y saltos de línea.
function cssUrl(url) {
  const escaped = String(url).replace(/[\\"\n\r]/g, ch => (ch === '\\' || ch === '"') ? '\\' + ch : '\\a ')
  return 'url("' + escaped + '")'
}

// Único <video> de fondo: la referencia vive aquí. Se quita (y libera el decodificador) antes de crear otro.
let bgVideo = null

function removeBackgroundVideo() {
  if (bgVideo) {
    bgVideo.pause()
    bgVideo.removeAttribute('src')
    bgVideo.load()
    bgVideo.remove()
  }
  bgVideo = null
  document.querySelectorAll('#custom-bg-video').forEach(el => el.remove())
}

function applyBackground() {
  const content = document.querySelector('.content')
  const preview = document.getElementById('settings-bg-preview')
  if (!content) return

  removeBackgroundVideo()
  content.classList.remove('has-custom-bg', 'has-video-bg')
  content.style.removeProperty('--custom-bg')
  if (preview) {
    preview.style.backgroundImage = ''
    preview.querySelectorAll('video').forEach(el => {
      el.pause()
      el.removeAttribute('src')
      el.load()
      el.remove()
    })
  }

  if (!settings.backgroundImage) return

  const url = toFileUrl(settings.backgroundImage)
  const isVideo = /\.(mp4|webm|ogg)$/i.test(settings.backgroundImage)

  if (isVideo) {
    // Sin autoplay: syncRendererActivity lo reproduce solo en Inicio, con la ventana activa.
    const video = document.createElement('video')
    video.id = 'custom-bg-video'
    video.src = url
    video.preload = 'metadata'
    video.loop = true
    video.muted = true
    video.playsInline = true
    video.addEventListener('error', (e) => {
      window.kindyrAPI?.log?.error('Video error code: ' + (e.target?.error?.code) + ' msg: ' + (e.target?.error?.message))
      // Sin el codec (GStreamer en Linux) o con un archivo no valido: se quita el video y queda el fondo por defecto.
      if (bgVideo === video) bgVideo = null
      video.remove()
      content.classList.remove('has-video-bg')
      setStatus(t('background.videoUnsupported'))
    })
    video.addEventListener('loadeddata', () => {
      window.kindyrAPI?.log?.info('Video cargado ok: ' + url)
    })
    bgVideo = video
    content.classList.add('has-video-bg')
    content.insertBefore(video, content.firstChild)

    if (preview) {
      // Vista previa de Ajustes: solo el primer fotograma, en pausa. Nunca reproduce y no es el fondo.
      const previewVideo = document.createElement('video')
      previewVideo.src = url
      previewVideo.preload = 'auto'
      previewVideo.muted = true
      previewVideo.playsInline = true
      previewVideo.style.cssText = 'width:100%;height:100%;object-fit:cover;border-radius:inherit;'
      preview.appendChild(previewVideo)
    }
  } else {
    content.classList.add('has-custom-bg')
    content.style.setProperty('--custom-bg', cssUrl(url))
    if (preview) preview.style.backgroundImage = cssUrl(url)
  }
  syncRendererActivity()
}

function syncRendererActivity() {
  const appIsActive = !document.hidden && document.hasFocus()
  const activeSection = typeof currentSection === 'string' ? currentSection : ''
  // Fondo de vídeo: suena solo en Inicio y con la ventana activa; en cualquier otro caso queda en pausa.
  if (bgVideo) {
    if (appIsActive && activeSection === 'home') bgVideo.play().catch(() => {})
    else bgVideo.pause()
  }
  // La vista previa de Ajustes es un fotograma fijo.
  document.querySelectorAll('#settings-bg-preview video').forEach(video => video.pause())

  if (typeof setSkinsPerformanceMode === 'function') {
    setSkinsPerformanceMode(appIsActive && activeSection === 'skins')
  }
}

document.addEventListener('visibilitychange', syncRendererActivity)
window.addEventListener('focus', syncRendererActivity)
window.addEventListener('blur', syncRendererActivity)

function mbToRamString(mb) {
  if (mb % 1024 === 0) return (mb / 1024) + 'G'
  return mb + 'M'
}

// Campo de RAM -> { value, mb } o null. Acepta "2G", "2048", "2048MB"... dentro del rango 512-32768 MB.
function parseRamValue(value) {
  const clean = String(value || '').trim().toUpperCase().replace(/\s+/g, '')
  if (!clean) return null
  const match = clean.match(/^(\d+(?:\.\d+)?)(G|M|GB|MB)?$/)
  if (!match) return null
  const amount = Number(match[1])
  const unit = (match[2] || 'M').replace('B', '')
  const mb = unit === 'G' ? Math.round(amount * 1024) : Math.round(amount)
  if (!Number.isFinite(mb) || mb < 512 || mb > 32768) return null
  const normalized = unit === 'G' ? (mb % 1024 === 0 ? (mb / 1024) + 'G' : mb + 'M') : mb + 'M'
  return { value: normalized, mb }
}

function parseRamInput(value) {
  const parsed = parseRamValue(value)
  return parsed ? parsed.mb : null
}

function syncRamFromSlider(kind) {
  const slider = document.getElementById('setting-' + kind + '-ram-slider')
  const input = document.getElementById('setting-' + kind + '-ram-mb')
  const mb = Number(slider.value)
  input.value = String(mb)
  settings[kind + 'RamMb'] = mb
  settings[kind + 'Ram'] = mbToRamString(mb)
  refreshRamValidation()
}

function syncRamFromInput(kind) {
  const input = document.getElementById('setting-' + kind + '-ram-mb')
  const slider = document.getElementById('setting-' + kind + '-ram-slider')
  const mb = parseRamInput(input.value)
  if (mb) {
    slider.value = String(mb)
    if (window.kindyrPaintRanges) window.kindyrPaintRanges()
    settings[kind + 'RamMb'] = mb
    settings[kind + 'Ram'] = mbToRamString(mb)
  }
  refreshRamValidation()
}

// Validación en vivo de los dos campos de RAM: formato y rango (512-32768 MB) de cada uno y mínima <= máxima.
// Los valores no válidos no tocan el slider ni los ajustes; el aviso aparece al instante en el texto de ayuda.
function refreshRamValidation() {
  const fields = {}
  for (const kind of ['min', 'max']) {
    const input = document.getElementById('setting-' + kind + '-ram-mb')
    const hint = document.getElementById('setting-' + kind + '-ram-hint')
    if (!input || !hint) return { ok: true }
    fields[kind] = { input, hint, mb: parseRamInput(input.value) }
  }
  const order = Boolean(fields.min.mb && fields.max.mb && fields.min.mb > fields.max.mb)
  let error = ''
  for (const kind of ['min', 'max']) {
    const f = fields[kind]
    let problem = ''
    if (!f.mb) problem = t('settings.ram.invalid')
    else if (order) problem = t('settings.ram.minGtMax')
    f.input.classList.toggle('invalid', Boolean(problem))
    f.input.setAttribute('aria-invalid', problem ? 'true' : 'false')
    f.hint.style.color = problem ? '#ff5a3c' : ''
    f.hint.textContent = problem || f.mb + ' MB (' + mbToRamString(f.mb) + ')'
    if (problem && !error) error = problem
  }
  return error ? { ok: false, error } : { ok: true, minMb: fields.min.mb, maxMb: fields.max.mb }
}

function escapeHtml(value) {
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function formatFileSize(bytes) {
  if (!bytes) return '0 KB'
  if (bytes < 1024 * 1024) return Math.max(1, Math.round(bytes / 1024)) + ' KB'
  return (bytes / 1024 / 1024).toFixed(1) + ' MB'
}

function formatCompactNumber(value) {
  const number = Number(value) || 0
  if (number >= 1000000) return (number / 1000000).toFixed(1) + 'M'
  if (number >= 1000) return (number / 1000).toFixed(1) + 'K'
  return String(number)
}

function formatRelativeTime(value) {
  if (!value) return ''
  const diffMs = Date.now() - new Date(value).getTime()
  const minutes = Math.floor(diffMs / 60000)
  if (minutes < 60) return t('time.minutes', { count: Math.max(1, minutes) })
  const hours = Math.floor(minutes / 60)
  if (hours < 48) return t('time.hours', { count: hours })
  const days = Math.floor(hours / 24)
  if (days < 14) return t('time.days', { count: days })
  const weeks = Math.floor(days / 7)
  if (weeks < 8) return t('time.weeks', { count: weeks })
  const months = Math.floor(days / 30)
  if (months < 24) return t('time.months', { count: Math.max(1, months) })
  return t('time.years', { count: Math.max(1, Math.floor(days / 365)) })
}

function setStatus(message) {
  const statusEl = document.getElementById('status')
  if (statusEl) statusEl.textContent = message
}

function isValidUsername(name) {
  // typeof: undefined/null se convertirían en el texto "undefined" y la regex lo aceptaría.
  return typeof name === 'string' && /^[A-Za-z0-9_]{3,16}$/.test(name)
}

function parseRam(value) {
  return parseRamValue(value)
}

function loadSidebarState() {
  const sidebar = document.getElementById('sidebar')
  if (!sidebar) return
  const collapsed = localStorage.getItem('kindyr-sidebar-collapsed') === '1'
  sidebar.classList.toggle('collapsed', collapsed)
}

function closeWindow() { window.kindyrAPI.window.close() }
function minimizeWindow() { window.kindyrAPI.window.minimize() }
function maximizeWindow() { window.kindyrAPI.window.maximize() }

function loadRecentInstanceIds() {
  try {
    const data = JSON.parse(localStorage.getItem(RECENT_INSTANCES_KEY) || '[]')
    return Array.isArray(data) ? data.filter(id => typeof id === 'string') : []
  } catch {
    return []
  }
}

function saveRecentInstanceIds(ids) {
  localStorage.setItem(RECENT_INSTANCES_KEY, JSON.stringify(ids.slice(0, MAX_RECENT_INSTANCES)))
}

function pruneRecentInstanceIds() {
  const valid = new Set(launcherInstances.map(instance => instance.id))
  saveRecentInstanceIds(loadRecentInstanceIds().filter(id => valid.has(id)))
}

function recordRecentInstance(instanceId) {
  if (!instanceId) return
  const ids = loadRecentInstanceIds().filter(id => id !== instanceId)
  ids.unshift(instanceId)
  saveRecentInstanceIds(ids)
  if (typeof renderRecentInstances === 'function') renderRecentInstances()
}

function loadAccounts() {
  // La lista de cuentas offline viene de settings.json (la carga loadSettings).
  if (settings.accountType !== 'microsoft' && isValidUsername(settings.username)) ensureAccount(settings.username)
  if (typeof renderAccounts === 'function') renderAccounts()
}

function saveAccounts() {
  return commitSettings()
}

function ensureAccount(name) {
  if (!isValidUsername(name)) return
  if (!accounts.some(account => account.name.toLowerCase() === name.toLowerCase())) {
    accounts.push({ name, type: 'offline' })
    saveAccounts()
  }
}

function renderAccounts() {
  const list = document.getElementById('account-list')
  if (!list) return
  // S2: igual que en accounts.js — el nombre nunca se interpola en un string
  // JS dentro de onclick. Viaja en data-* y se enlaza con addEventListener.
  list.innerHTML = accounts
    .filter(a => a.type === 'offline')
    .map(a => {
      const isActive = a.name === settings.username && settings.accountType !== 'microsoft'
      return `
        <div class="account-item ${isActive ? 'active' : ''}" data-click="selectOfflineAccount" data-args="[&quot;$data:name&quot;]" data-name="${escapeHtml(a.name)}">
          <div class="avatar offline">
            ${getInitials(a.name)}
          </div>
          <div class="account-meta">
            <strong>${escapeHtml(a.name)}</strong>
            <span>${escapeHtml(t('account.mode.offline'))}${isActive ? ' ' + t('account.offline.active') : ''}</span>
          </div>
          <button type="button" class="icon-action" data-offline-delete="${escapeHtml(a.name)}" data-click="deleteOfflineAccount" data-args="[&quot;$event&quot;,&quot;$data:offlineDelete&quot;]" data-stop title="${escapeHtml(t('account.delete'))}">
            <i class="fa-solid fa-trash"></i>
          </button>
        </div>
      `
    }).join('') || '<div style="color:#666;font-size:13px;">' + escapeHtml(t('account.none.offline')) + '</div>'
  // Los botones usan data-click + data-stop (ui-actions.js). No enlazar aquí con
  // addEventListener: el modal lleva data-stop y el despachador (fase de
  // captura) corta la propagación antes de que llegue a listeners del objetivo.
}
function getInitials(name) {
  return isValidUsername(name) ? name.slice(0, 2).toUpperCase() : '--'
}

function getPremiumHeadUrl(uuid) {
  const clean = String(uuid || '').replace(/-/g, '').trim()
  if (!/^[a-f0-9]{32}$/i.test(clean)) return ''
  return `https://mc-heads.net/avatar/${clean}/48`
}

function setAvatarContent(element, name, type, uuid) {
  if (!element) return
  element.className = 'avatar ' + (type === 'microsoft' ? 'premium' : 'offline')
  const headUrl = type === 'microsoft' ? getPremiumHeadUrl(uuid) : ''
  if (headUrl) {
    element.textContent = ''
    element.style.padding = '0'
    element.style.overflow = 'hidden'
    const img = document.createElement('img')
    img.src = headUrl
    img.alt = name || 'avatar'
    img.loading = 'eager'
    img.decoding = 'async'
    img.style.width = '100%'
    img.style.height = '100%'
    img.style.objectFit = 'cover'
    img.style.imageRendering = 'pixelated'
    img.style.display = 'block'
    img.onerror = () => {
      element.textContent = getInitials(name)
      element.style.padding = ''
      element.style.overflow = ''
    }
    element.appendChild(img)
  } else {
    element.textContent = getInitials(name)
    element.style.padding = ''
    element.style.overflow = ''
  }
}

async function hydratePremiumAvatars() {
  if (settings.accountType !== 'microsoft' || !isValidUsername(settings.username)) return
  try {
    if (!window.kindyrAPI?.microsoft?.list) return
    const result = await window.kindyrAPI.microsoft.list()
    if (!result?.ok || !Array.isArray(result.accounts)) return
    const active = result.accounts.find(a => a.active) || result.accounts.find(a => a.name === settings.username)
    if (!active || !active.uuid) return
    if (active.name !== settings.username) {
      settings.username = active.name
      settings.settingsSavedAt = Date.now()
      commitSettings()
      const usernameEl = document.getElementById('username')
      if (usernameEl) usernameEl.textContent = active.name
      const modalNameEl = document.getElementById('modal-current-name')
      if (modalNameEl) modalNameEl.textContent = active.name
    }
    settings.activeUuid = String(active.uuid).replace(/-/g, '')
    settings.settingsSavedAt = Date.now()
    commitSettings()
    const avatarEls = document.querySelectorAll('.topnav-account .avatar, .profile-area .avatar, #nav-avatar, #modal-avatar')
    avatarEls.forEach(el => setAvatarContent(el, active.name, 'microsoft', active.uuid))
    if (typeof window.refreshSkinsEquipped === 'function') {
      try { window.refreshSkinsEquipped() } catch {}
    }
  } catch {}
}

// Modal de cuentas: nombre, avatar y modo de la cuenta activa (lo usan applyActiveAccount y openAccountManager).
function paintAccountModal(noneModeKey = 'account.none') {
  const hasAccount = isValidUsername(settings.username)
  const isMicrosoft = settings.accountType === 'microsoft'
  const nameEl = document.getElementById('modal-current-name')
  if (nameEl) nameEl.textContent = hasAccount ? settings.username : t('account.none')
  const avatarEl = document.getElementById('modal-avatar')
  if (avatarEl) setAvatarContent(avatarEl, settings.username, isMicrosoft ? 'microsoft' : 'offline', settings.activeUuid || '')
  const modeEl = document.querySelector('.account-current span')
  if (modeEl) modeEl.textContent = hasAccount ? (isMicrosoft ? t('account.ms.premiumStatus') : t('account.offline')) : t(noneModeKey)
}

function applyActiveAccount(name, type = 'offline', uuid = '') {
  const hasAccount = isValidUsername(name)
  settings.username = hasAccount ? name : ''
  settings.accountType = type
  if (type === 'microsoft' && uuid) settings.activeUuid = String(uuid).replace(/-/g, '')
  else if (type !== 'microsoft') delete settings.activeUuid
  settings.settingsSavedAt = Date.now()
  commitSettings()
  const usernameEl = document.getElementById('username')
  const avatarEls = document.querySelectorAll('.topnav-account .avatar, .profile-area .avatar, #nav-avatar')
  const modeEl = document.querySelector('.topnav-account-mode, .profile-mode')
  if (usernameEl) usernameEl.textContent = hasAccount ? name : t('account.none')
  avatarEls.forEach(el => setAvatarContent(el, name, type, uuid || settings.activeUuid || ''))
  if (modeEl) modeEl.textContent = hasAccount ? (type === 'microsoft' ? t('account.mode.microsoft') : t('account.mode.offline')) : t('account.none')
  paintAccountModal('account.none.offline')
  if (typeof renderAccounts === 'function') renderAccounts()
  if (type === 'microsoft' && !uuid) hydratePremiumAvatars()
  else if (type === 'microsoft' && typeof window.refreshSkinsEquipped === 'function') {
    try { window.refreshSkinsEquipped() } catch {}
  }
}

function openAccountManager() {
  const modal = document.getElementById('account-modal')
  if (modal) modal.classList.add('active')
  if (typeof loadMicrosoftAccounts === 'function') loadMicrosoftAccounts()
  paintAccountModal()
  if (settings.accountType === 'microsoft') hydratePremiumAvatars()
  
  renderAccounts()
}

function closeAccountManager(event) {
  if (event && event.target.id !== 'account-modal') return
  const modal = document.getElementById('account-modal')
  if (modal) modal.classList.remove('active')
}

function selectOfflineAccount(name) {
  applyActiveAccount(name, 'offline')
  setStatus(t('account.selected', { name }))
  const modal = document.getElementById('account-modal')
  if (modal) modal.classList.remove('active')
}

function deleteOfflineAccount(event, name) {
  event.stopPropagation()
  showConfirm(t('confirm.delete.account', { name }), () => {
    accounts = accounts.filter(a => a.name !== name)
    saveAccounts()
    if (settings.username === name && settings.accountType !== 'microsoft') {
      const next = accounts.find(a => a.type === 'offline')
      if (next) applyActiveAccount(next.name, 'offline')
      else applyActiveAccount('', 'offline')
    }
    renderAccounts()
  })
}

function addOfflineAccount() {
  const input = document.getElementById('new-account-name')
  const name = input.value.trim()
  if (!name) { setStatus(t('account.name.required')); return }
  if (!isValidUsername(name)) { setStatus(t('account.name.invalid')); return }
  const exists = accounts.some(a => a.name.toLowerCase() === name.toLowerCase())
  if (exists) { setStatus(t('account.exists')); return }
  const add = () => {
    accounts.push({ name, type: 'offline' })
    saveAccounts()
    input.value = ''
    applyActiveAccount(name, 'offline')
    renderAccounts()
    setStatus(t('account.added', { name }))
  }
  // Primera cuenta offline: aviso de que el modo offline no verifica la licencia (Términos 5.3).
  if (!accounts.some(a => a.type === 'offline') && typeof showConfirm === 'function') {
    showConfirm(t('account.offlineNotice'), add, 'account.offlineNotice.ok')
    return
  }
  add()
}

const UI_SETTINGS_KEYS = ['minRam', 'maxRam', 'minRamMb', 'maxRamMb', 'language', 'theme', 'javaArgs', 'eagerPrepareOnCreate', 'username', 'accountType', 'activeUuid', 'offlineAccounts']
let settingsLoaded = false

// Caché de la interfaz. La fuente de verdad es settings.json (Rust). En localStorage solo quedan idioma y tema,
// para el arranque; cuenta, RAM y argumentos no se copian aquí. Mientras la migración de RUN-03 no se haya
// confirmado, la copia antigua no se sobrescribe (legacyMigrationPending): de ella salen esos valores.
let legacyMigrationPending = false
function cacheSettings() {
  if (legacyMigrationPending) return
  try { localStorage.setItem('kindyr-settings', JSON.stringify({ language: settings.language, theme: settings.theme })) } catch {}
}

// Ajustes de la interfaz tal como se guardan en settings.json. Sin cuenta, username y accountType quedan
// vacíos y no se exige ningún nombre.
function uiSettingsSnapshot() {
  return {
    minRam: settings.minRam,
    maxRam: settings.maxRam,
    minRamMb: settings.minRamMb,
    maxRamMb: settings.maxRamMb,
    language: settings.language,
    theme: settings.theme,
    javaArgs: settings.javaArgs || '',
    eagerPrepareOnCreate: Boolean(settings.eagerPrepareOnCreate),
    discordEnabled: settings.discordRPC !== false,
    accountType: settings.accountType === 'microsoft' || settings.accountType === 'offline' ? settings.accountType : '',
    username: isValidUsername(settings.username) ? settings.username : '',
    activeUuid: /^[a-f0-9]{32}$/i.test(settings.activeUuid || '') ? settings.activeUuid : '',
    offlineAccounts: accounts.filter(a => a.type === 'offline' && isValidUsername(a.name)).map(a => a.name),
    prefsMigrated: true
  }
}

function persistUiSettings() {
  cacheSettings()
  const api = window.kindyrAPI?.settings
  if (!api?.save) return Promise.resolve(false)
  return api.save(uiSettingsSnapshot()).then(res => {
    if (res && res.ok) return true
    console.error('[ajustes] no persistido en settings.json:', res && res.error)
    return false
  }).catch(error => {
    console.error('[ajustes] no persistido en settings.json:', error)
    return false
  })
}

// Punto único para guardar un cambio de ajustes: caché siempre; settings.json una vez cargados los ajustes.
function commitSettings() {
  if (!settingsLoaded) { cacheSettings(); return Promise.resolve(true) }
  return persistUiSettings()
}

let termsAcceptedVersion = ''
let settingsRetryTimer = 0
const SETTINGS_RETRY_MS = 3000
// Versión de los Términos de uso aceptados (ver showTermsModal). Si cambia, se vuelve a pedir la aceptación.
const TERMS_VERSION = '0.3'

// Lectura de settings.json. { ok:false } es un fallo de lectura, no "sin ajustes guardados".
async function readSavedSettings() {
  if (!window.kindyrAPI?.onboarding?.getSettings) return { ok: false }
  try {
    const result = await window.kindyrAPI.onboarding.getSettings()
    if (result?.ok && result.settings && typeof result.settings === 'object') return { ok: true, settings: { ...result.settings } }
  } catch {}
  return { ok: false }
}

// Llama a una función de onboarding.js si está cargada (el bloqueo no debe romper la carga de ajustes si falta).
function callOnboarding(name, ...args) {
  return typeof window[name] === 'function' ? window[name](...args) : undefined
}

// `true` cuando loadSettingsOnce ya ha leído termsAcceptedVersion: a partir de ahí se puede decidir sobre los términos.
let termsKnown = false
let settingsLoading = false

// Lectura fallida: el launcher no se usa sin saber si los términos están aceptados (puerta #settings-gate; sin ella,
// el modal de términos) y se reintenta cada SETTINGS_RETRY_MS hasta leer bien.
function failSettingsRead() {
  settingsLoaded = false
  legacyMigrationPending = true
  applyTheme()
  applyLanguage()
  setStatus(t('settings.readError'))
  if (!callOnboarding('showSettingsGate')) showTermsModal()
  if (!settingsRetryTimer) {
    settingsRetryTimer = setTimeout(() => {
      settingsRetryTimer = 0
      loadSettings()
    }, SETTINGS_RETRY_MS)
  }
}

// Botón "Reintentar ahora" de la puerta: adelanta el reintento sin duplicar el temporizador.
function retrySettingsNow() {
  if (settingsRetryTimer) {
    clearTimeout(settingsRetryTimer)
    settingsRetryTimer = 0
  }
  loadSettings()
}

// Un fallo inesperado a mitad de la carga no puede dejar el launcher sin decisión sobre los términos: si ya se
// leyeron, se decide con ellos; si no, se trata como lectura fallida (puerta y reintento).
async function loadSettings() {
  if (settingsLoading) return
  settingsLoading = true
  try {
    await loadSettingsOnce()
  } catch (error) {
    console.error('[ajustes] fallo inesperado al cargar:', error)
    if (termsKnown) decideTermsGate()
    else failSettingsRead()
  } finally {
    settingsLoading = false
  }
}

async function loadSettingsOnce() {
  termsKnown = false
  const read = await readSavedSettings()
  if (!read.ok) {
    // Sin lectura válida no se sabe qué hay guardado: no se migra, no se escriben valores por defecto y la
    // caché antigua se conserva.
    failSettingsRead()
    return
  }
  const saved = read.settings

  // Migración única (RUN-03): antes estos ajustes solo vivían en localStorage del WebView. Si settings.json
  // aún no tiene prefsMigrated, se suben desde localStorage. Después manda siempre settings.json.
  let local = {}
  let legacyAccounts = []
  try {
    local = JSON.parse(localStorage.getItem('kindyr-settings') || '{}') || {}
    legacyAccounts = JSON.parse(localStorage.getItem('kindyr-accounts') || '[]')
  } catch {}
  const migrating = saved.prefsMigrated !== true
  legacyMigrationPending = migrating
  if (migrating) {
    for (const key of UI_SETTINGS_KEYS) {
      if (local[key] !== undefined) saved[key] = local[key]
    }
    if (local.discordRPC !== undefined) saved.discordEnabled = local.discordRPC !== false
    if (saved.offlineAccounts === undefined && Array.isArray(legacyAccounts)) {
      saved.offlineAccounts = legacyAccounts.filter(a => a && a.type === 'offline' && isValidUsername(a.name)).map(a => a.name)
    }
  }

  if (!saved.minRamMb && saved.minRam) {
    const parsedMin = parseRam(saved.minRam)
    if (parsedMin) saved.minRamMb = parsedMin.mb
  }
  if (!saved.maxRamMb && saved.maxRam) {
    const parsedMax = parseRam(saved.maxRam)
    if (parsedMax) saved.maxRamMb = parsedMax.mb
  }
  const legacyThemes = { dark: 'midnight', kindyr: 'midnight', light: 'steel', green: 'azure', neobrutal: 'navy' }
  const offlineAccounts = Array.isArray(saved.offlineAccounts) ? saved.offlineAccounts.filter(isValidUsername) : []

  settings = {
    minRam: saved.minRam || '2G',
    maxRam: saved.maxRam || '4G',
    minRamMb: Number(saved.minRamMb) || 2048,
    maxRamMb: Number(saved.maxRamMb) || 4096,
    language: saved.language || 'es',
    theme: legacyThemes[saved.theme] || saved.theme || 'midnight',
    backgroundImage: '',
    javaArgs: saved.javaArgs || '',
    maxConcurrentDownloads: Math.max(1, Math.min(Number(saved.maxConcurrentDownloads) || 6, 20)),
    eagerPrepareOnCreate: saved.eagerPrepareOnCreate === undefined ? true : Boolean(saved.eagerPrepareOnCreate),
    discordRPC: saved.discordEnabled !== false,
    username: '',
    accountType: 'offline',
    offlineAccounts
  }

  // Cuenta activa: la de Microsoft la lleva el almacén de cuentas (Rust); la offline, settings.json.
  let msActive = null
  try {
    if (window.kindyrAPI?.microsoft?.list) {
      const list = await window.kindyrAPI.microsoft.list()
      if (list?.ok && Array.isArray(list.accounts)) msActive = list.accounts.find(a => a.active) || null
    }
  } catch {}
  if (saved.accountType !== 'offline' && msActive) {
    settings.accountType = 'microsoft'
    settings.username = msActive.name
    settings.activeUuid = String(msActive.uuid || '').replace(/-/g, '')
  } else if (saved.accountType !== 'microsoft' && isValidUsername(saved.username)) {
    settings.username = saved.username
  }

  termsAcceptedVersion = typeof saved.termsAcceptedVersion === 'string' ? saved.termsAcceptedVersion : ''
  termsKnown = true
  accounts = offlineAccounts.map(name => ({ name, type: 'offline' }))
  cacheSettings()
  if (typeof loadBackgroundFromDisk === 'function') await loadBackgroundFromDisk()

  applyActiveAccount(settings.username, settings.accountType, settings.activeUuid || '')
  if (settings.accountType === 'microsoft') hydratePremiumAvatars()
  applyTheme()
  applyLanguage()
  if (migrating) {
    // Si no se confirma, la copia antigua se conserva para el siguiente arranque.
    const ok = await persistUiSettings()
    legacyMigrationPending = !ok
    if (!ok) console.error('[ajustes] migración a settings.json pendiente: se reintenta al arrancar')
  }
  settingsLoaded = true
  cacheSettings()
  try {
    if (window.kindyrAPI?.discord?.setEnabled) {
      window.kindyrAPI.discord.setEnabled(settings.discordRPC !== false).catch(() => {})
    }
  } catch {}
  // Si la lectura se reintentó, la lista de cuentas y el formulario de Ajustes (si ya está abierto) se repintan
  // con los datos reales.
  if (typeof renderAccounts === 'function') renderAccounts()
  if (document.getElementById('setting-min-ram-mb') && typeof applySettingsToForm === 'function') applySettingsToForm()
  decideTermsGate()
}

// Primera vez (sin términos aceptados): onboarding a pantalla completa. Si no puede mostrarse, o si hubo una
// versión aceptada que cambió, se pide la aceptación con el modal: la puerta de términos no se pierde.
// Al final se retira la puerta de ajustes ilegibles (si estaba) y se recalcula el bloqueo del launcher.
function decideTermsGate() {
  let onboardingShown = false
  if (termsAcceptedVersion === '') {
    try { onboardingShown = Boolean(callOnboarding('startOnboarding')) } catch (error) { console.error('[onboarding] no se pudo mostrar:', error) }
  }
  if (!onboardingShown && termsAcceptedVersion !== TERMS_VERSION) showTermsModal()
  callOnboarding('hideSettingsGate')
  callOnboarding('refreshLauncherLock')
}

// K-02: aceptación de términos. Modal bloqueante (data-blocking) con enlaces; "Acepto" guarda la versión.
function termsLinkUrls() {
  const base = 'https://github.com/iDontrixss/KindyrLauncher/blob/main/docs/legal/'
  return settings.language === 'es'
    ? { terms: base + 'TERMINOS_DE_USO.md', privacy: base + 'PRIVACY.md' }
    : { terms: base + 'TERMS_OF_USE.md', privacy: base + 'PRIVACY.en.md' }
}

function showTermsModal() {
  const modal = document.getElementById('terms-modal')
  if (!modal) return
  modal.classList.add('active')
  callOnboarding('refreshLauncherLock')
}

// Quien espera la aceptación de los términos (el lanzamiento que el núcleo rechazó): se resuelve a true al aceptar,
// ya sea con el modal o con el onboarding.
let termsWaiters = []

function notifyTermsAccepted() {
  const waiting = termsWaiters
  termsWaiters = []
  waiting.forEach(resolve => resolve(true))
}

// El núcleo rechazó jugar (TERMS_NOT_ACCEPTED): muestra la capa de onboarding si no hay ninguna aceptación guardada,
// o el modal de términos. Devuelve una promesa que se resuelve a true cuando se acepta. Si el usuario sale del
// launcher, no se resuelve.
function promptTermsForLaunch() {
  return new Promise(resolve => {
    termsWaiters.push(resolve)
    let shown = false
    if (termsAcceptedVersion === '') {
      try { shown = Boolean(callOnboarding('startOnboarding')) } catch (error) { console.error('[onboarding] no se pudo mostrar:', error) }
    }
    if (!shown) showTermsModal()
  })
}

// Abre un enlace externo por el canal de enlaces del adaptador (k_open_external valida la URL en el núcleo).
function openExternalUrl(url) {
  const api = window.kindyrAPI?.modrinth
  if (!url || !api?.openProject) return
  // Mismo canal que los enlaces de proyecto (k_open_external, con allowlist de hosts).
  Promise.resolve(api.openProject(url)).then(result => {
    if (result && result.ok === false) setStatus(t('terms.openError'))
  }).catch(() => setStatus(t('terms.openError')))
}

function openTermsLink(kind) {
  openExternalUrl(termsLinkUrls()[kind])
}

// Guarda la aceptación de los Términos. La usan el modal #terms-modal y el onboarding: lanza error si no se confirma.
async function saveTermsAcceptance() {
  const result = await window.kindyrAPI.settings.save({
    termsAcceptedVersion: TERMS_VERSION,
    termsAcceptedAt: new Date().toISOString()
  })
  if (!result || result.ok === false) throw new Error(result?.error || 'sin confirmación')
  termsAcceptedVersion = TERMS_VERSION
}

async function acceptTerms() {
  const accept = document.getElementById('terms-accept-btn')
  const errorEl = document.getElementById('terms-modal-error')
  if (accept) accept.disabled = true
  if (errorEl) errorEl.textContent = ''
  try {
    await saveTermsAcceptance()
    document.getElementById('terms-modal')?.classList.remove('active')
    callOnboarding('refreshLauncherLock')
    showRecoveryNotices()
    notifyTermsAccepted()
  } catch (error) {
    console.error('[terminos] no guardado:', error)
    if (errorEl) errorEl.textContent = t('terms.saveError')
  } finally {
    if (accept) accept.disabled = false
  }
}

// Avisos de recuperación del arranque (cuentas, ajustes y registros de contenido apartados). El proceso los
// entrega una sola vez: si todavía no se aceptaron los términos, quedan pendientes y se muestran al aceptarlos.
let pendingRecoveryNotices = null

async function loadRecoveryNotices() {
  try {
    pendingRecoveryNotices = await window.kindyrAPI.app.recoveryNotices()
  } catch {
    pendingRecoveryNotices = null
  }
}

function showRecoveryNotices() {
  const notices = pendingRecoveryNotices
  if (!notices || termsAcceptedVersion !== TERMS_VERSION) return
  pendingRecoveryNotices = null
  const messages = []
  if (notices.accounts) messages.push(t('notice.accounts'))
  if (notices.settingsRecovered) messages.push(t(notices.settingsReset ? 'settings.recoveredReset' : 'settings.recovered'))
  for (const m of Array.isArray(notices.manifests) ? notices.manifests : []) {
    messages.push(t(m.restoredFromBackup ? 'notice.manifest' : 'notice.manifestReset', { name: m.name || m.instanceId }))
  }
  if (messages.length === 0) return
  console.warn('[recuperacion]', messages.join(' '))
  // Con retardo, como el aviso de ajustes de antes: si no, otro estado del arranque lo sobrescribe enseguida.
  setTimeout(() => { try { setStatus(messages.join(' ')) } catch {} }, 1500)
}

function bindTermsModal() {
  document.getElementById('terms-accept-btn')?.addEventListener('click', acceptTerms)
  document.getElementById('terms-link-terms')?.addEventListener('click', () => openTermsLink('terms'))
  document.getElementById('terms-link-privacy')?.addEventListener('click', () => openTermsLink('privacy'))
}

async function loadBackgroundFromDisk() {
  if (!window.kindyrAPI?.settings?.getBackground) return
  const result = await window.kindyrAPI.settings.getBackground()
  if (result.ok && result.path) settings.backgroundImage = result.path
  applyBackground()
}

// ===== Progreso: una sola fuente de verdad por operación =====
// Cada operación larga (crear, preparar, lanzar, instalar contenido) es un `op` con un porcentaje propio.
// La barra inferior, su texto y la tostada leen ese mismo número. Al terminar (hecho, error o cancelado)
// la operación se cierra: la barra queda completa un instante y se oculta, sin animación colgada.
// Con varias operaciones a la vez manda la de la tostada y, si no, la que se actualizó última.
const kindyrProgress = (() => {
  const ops = new Map()
  // Operaciones de un mismo grupo (instalaciones de contenido simultáneas) se resumen con UN porcentaje:
  // lo ya terminado cuenta como 100 para que el número no retroceda cuando una acaba.
  const groups = new Map()
  const WEIGHT = { 'version-json': 2, client: 15, libraries: 25, 'asset-index': 1, assets: 50, 'log-config': 1, natives: 2, fabric: 5, quilt: 5, forge: 5, neoforge: 5, 'java-download': 8, 'java-extract': 2 }
  let seq = 0
  let base = 'ready'
  let toastOp = null
  let hold = null
  let holdTimer = null
  let sweepTimer = null
  let lastText = null
  const IDLE_MS = 5 * 60 * 1000

  function primary() {
    if (toastOp && ops.has(toastOp)) return ops.get(toastOp)
    let best = null
    ops.forEach(op => { if (!best || op.seq > best.seq) best = op })
    return best
  }

  function statusText(percent) {
    return percent == null ? t('status.preparing') : t('status.downloading', { percent })
  }

  // Lo que se pinta de una operación: su porcentaje y, si es de un grupo con varias, el texto del resumen
  // ("Instalando 3 mods · 45 %"). Una operación suelta usa su propio número y el texto de siempre.
  function viewOf(op) {
    if (!op || !op.group) return { percent: op ? op.percent : null, text: null }
    const g = groups.get(op.group)
    const active = []
    ops.forEach(o => { if (o.group === op.group) active.push(o) })
    if (!g || !active.length) return { percent: op.percent, text: null }
    const total = Math.max(g.total, g.finished + active.length)
    const started = active.some(o => !o.queued && o.percent != null)
    let percent = null
    if (started || g.finished > 0) {
      const sum = g.finished * 100 + active.reduce((s, o) => s + (o.percent || 0), 0)
      percent = Math.min(99, Math.floor(sum / total))
    }
    if (total < 2) return { percent: op.percent, text: null }
    const allMods = active.every(o => o.kind === 'mod')
    const base = tCount(allMods ? 'status.installingMods' : 'status.installingItems', active.length, { count: active.length })
    return { percent, text: percent == null ? base : base + ' · ' + percent + ' %' }
  }

  function paint(writeText) {
    const el = document.getElementById('bottombar')
    if (!el) return
    const prog = el.querySelector('.status-progress')
    const bar = prog && prog.firstElementChild
    const op = primary()
    const view = op ? viewOf(op) : null
    let state = base
    let percent = null
    let indeterminate = false
    let visible = false
    if (op) {
      state = 'busy'
      visible = true
      percent = view.percent
      indeterminate = percent == null
    } else if (hold) {
      state = hold.state
      visible = hold.percent != null
      percent = hold.percent
    }
    el.dataset.state = state
    if (prog && bar) {
      prog.hidden = !visible
      prog.classList.toggle('is-indeterminate', visible && indeterminate)
      bar.style.width = visible && percent != null ? percent + '%' : (visible ? '' : '0%')
    }
    if (op && writeText) {
      const status = document.getElementById('status')
      if (status) status.textContent = lastText = view.text || statusText(percent)
    }
  }

  // Al quedar sin operaciones, un texto de progreso que escribimos nosotros no se queda colgado.
  function settleText() {
    const status = document.getElementById('status')
    if (!status || lastText === null || status.textContent !== lastText) { lastText = null; return }
    lastText = null
    status.textContent = base === 'playing' && typeof playingStatusText === 'function' ? playingStatusText() : t('app.ready')
  }

  function sweep() {
    const now = Date.now()
    ops.forEach((op, id) => { if (!op.queued && now - op.touched > IDLE_MS) api.end(id, 'cancel') })
    if (!ops.size) { clearInterval(sweepTimer); sweepTimer = null }
  }

  const api = {
    // Empieza (o reinicia) una operación. `percent` null = indeterminada. `group` agrupa operaciones simultáneas
    // (p. ej. 'content') en un solo resumen; `queued` la deja esperando turno hasta `start`.
    begin(id, { percent = null, toast = false, group = null, kind = 'mod', queued = false } = {}) {
      if (ops.has(id)) api.drop(id)
      ops.set(id, { id, percent: percent == null ? null : Math.round(percent), seq: ++seq, touched: Date.now(), group, kind, queued })
      if (group) {
        const g = groups.get(group) || { total: 0, finished: 0 }
        g.total++
        groups.set(group, g)
      }
      if (toast) toastOp = id
      hold = null
      clearTimeout(holdTimer)
      if (!sweepTimer) sweepTimer = setInterval(sweep, 30000)
      paint(true)
    },
    set(id, percent) {
      const op = ops.get(id)
      if (!op) return
      const next = percent == null ? null : Math.max(0, Math.min(100, Math.round(percent)))
      op.touched = Date.now()
      op.seq = ++seq
      if (next === op.percent) return
      op.percent = next
      paint(true)
    },
    // Una operación en cola pasa a ejecutarse.
    start(id, percent = 0) {
      const op = ops.get(id)
      if (!op) return
      op.queued = false
      op.touched = Date.now()
      op.seq = ++seq
      op.percent = percent == null ? null : Math.round(percent)
      paint(true)
    },
    // Quita una operación sin pintar ni contarla como terminada (reinicio con el mismo id).
    drop(id) {
      const op = ops.get(id)
      if (!op) return
      ops.delete(id)
      if (op.group) {
        const g = groups.get(op.group)
        if (g) {
          g.total = Math.max(0, g.total - 1)
          if (![...ops.values()].some(o => o.group === op.group)) groups.delete(op.group)
        }
      }
    },
    has(id) { return ops.has(id) },
    percentOf(id) { const op = ops.get(id); return op ? op.percent : null },
    // outcome: 'done' (queda completa un instante), 'error' (punto rojo un rato) o 'cancel' (se oculta).
    end(id, outcome = 'done') {
      const op = ops.get(id)
      if (!op) return
      ops.delete(id)
      if (op.group) {
        const g = groups.get(op.group)
        if (g) {
          g.finished++
          if (![...ops.values()].some(o => o.group === op.group)) groups.delete(op.group)
        }
      }
      if (toastOp === id) toastOp = null
      clearTimeout(holdTimer)
      hold = null
      if (!ops.size) {
        if (outcome === 'done' && op.percent != null) hold = { state: 'busy', percent: 100 }
        else if (outcome === 'error') hold = { state: 'error', percent: null }
        if (hold) {
          holdTimer = setTimeout(() => { hold = null; paint(false) }, outcome === 'error' ? 4000 : 700)
        }
      }
      paint(false)
      // Un texto de progreso nuestro no se queda colgado tampoco tras un error (los mensajes de error los pone quien llama).
      if (!ops.size) settleText()
    },
    // Estado de reposo (listo / jugando / error) para cuando no hay operaciones.
    setBase(state) { base = state; paint(false) },
    // Porcentaje por fases: cada fase pesa distinto y el valor nunca retrocede ni pasa de 98 hasta el final.
    stageTracker() {
      let current = null
      let completed = 0
      let percent = 3
      const seen = new Set()
      const weightOf = stage => WEIGHT[stage] || 2
      return {
        feed(p) {
          if (!p || !p.stage) return percent
          if (p.stage !== current) {
            if (current !== null && !seen.has(current)) { seen.add(current); completed += weightOf(current) }
            current = p.stage
          }
          const fraction = p.total > 0 ? Math.min(1, p.done / p.total) : 0
          percent = Math.max(percent, Math.min(98, Math.round(completed + weightOf(current) * fraction + 3)))
          return percent
        },
        get percent() { return percent }
      }
    },
    // Eventos `launcher-status` de lanzamiento (con sessionId). Crear y preparar los pinta su propia tostada.
    onLauncherEvent(ev, launcherApi) {
      if (!ev) return
      const iid = ev.instanceId
      if (!iid) return
      if (!ev.sessionId) {
        // Preparación: la lleva runEagerPrepare con su tostada. Si nadie la lleva, la barra queda como estaba.
        return
      }
      const id = 'launch:' + ev.sessionId
      if (ev.type === 'starting') {
        const tr = api.stageTracker()
        api.begin(id)
        ops.get(id).tracker = tr
      } else if (ev.type === 'progress') {
        if (!ops.has(id)) return
        const p = ev.progress
        if (p && p.stage && p.total > 0) api.set(id, ops.get(id).tracker.feed(p))
      } else if (ev.type === 'running') {
        api.end(id, 'done')
        base = 'playing'
        paint(false)
      } else if (ev.type === 'error') {
        api.end(id, 'error')
        base = 'ready'
        paint(false)
      } else if (ev.type === 'close') {
        api.end(id, 'cancel')
        const crashed = /crash/i.test(ev.message || '')
        const settle = running => { base = crashed ? 'error' : (running ? 'playing' : 'ready'); paint(false) }
        if (crashed) settle(false)
        else if (launcherApi && typeof launcherApi.status === 'function') {
          launcherApi.status().then(st => settle(!!(st && st.running))).catch(() => settle(false))
        } else settle(false)
      }
    }
  }
  return api
})()
window.kindyrProgress = kindyrProgress

let prepareToastEl = null
let prepareToastTimeout = null
let prepareToastOp = null

// `opId` es la operación a la que pertenece la tostada: su porcentaje es el mismo que el de la barra inferior.
function showPrepareToast(name, message = 'Iniciando…', opId = 'toast') {
  const stack = document.getElementById('prepare-toast-stack')
  kindyrProgress.begin(opId, { percent: 0, toast: true })
  prepareToastOp = opId
  if (!stack) return
  if (prepareToastEl) prepareToastEl.remove()
  clearTimeout(prepareToastTimeout)
  const toast = document.createElement('div')
  toast.id = 'prepare-toast'
  toast.setAttribute('role', 'status')
  toast.setAttribute('aria-live', 'polite')
  toast.style.cssText = 'pointer-events:auto; width:340px; background:var(--kindyr-surface, #0a2559); border:2px solid var(--kindyr-ink, #010712); border-left:3px solid var(--kindyr-accent, #ff5a3c); border-radius:0; padding:14px; display:flex; flex-direction:column; gap:10px; box-shadow:4px 4px 0 var(--kindyr-ink, #010712); animation: viewIn 0.14s ease-out;'
  toast.innerHTML = `
    <div style="display:flex; align-items:center; gap:10px;">
      <div style="width:36px;height:36px;border-radius:0;background:var(--kindyr-blue, #4c8dff);color:var(--kindyr-ink, #010712);border:2px solid var(--kindyr-ink, #010712);display:flex;align-items:center;justify-content:center;flex-shrink:0;box-shadow:2px 2px 0 var(--kindyr-ink, #010712);"><i class="fa-solid fa-download" aria-hidden="true"></i></div>
      <div style="min-width:0; flex:1;">
        <div style="color:var(--kindyr-text, #f4f8ff);font-family:'Space Grotesk','Segoe UI',system-ui,sans-serif;font-weight:800;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;letter-spacing:-0.01em;">${escapeHtml(name)}</div>
        <div id="prepare-toast-message" style="color:var(--kindyr-blue-soft, #aacdff);font-size:11px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-weight:600;">${escapeHtml(message)}</div>
      </div>
      <button type="button" data-click="hidePrepareToast" data-args="[true]" style="background:var(--kindyr-accent, #ff5a3c);border:2px solid var(--kindyr-ink, #010712);color:var(--kindyr-ink, #010712);cursor:pointer;font-size:14px;line-height:1;width:28px;height:28px;display:flex;align-items:center;justify-content:center;box-shadow:2px 2px 0 var(--kindyr-ink, #010712);font-weight:800;">×</button>
    </div>
    <div style="height:8px;background:var(--kindyr-bg, #030f2b);border:2px solid var(--kindyr-ink, #010712);border-radius:0;overflow:hidden;box-shadow:inset 0 1px 0 rgba(255,255,255,0.06);">
      <div id="prepare-toast-bar" style="height:100%;width:0%;background:var(--kindyr-accent, #ff5a3c);transition:width 0.3s ease;"></div>
    </div>
    <div style="display:flex;justify-content:space-between;align-items:center;">
      <span id="prepare-toast-percent" style="color:var(--kindyr-accent, #ff5a3c);font-family:'JetBrains Mono',monospace;font-weight:800;font-size:11px;letter-spacing:0.04em;">0%</span>
      <span id="prepare-toast-stage" style="color:var(--kindyr-blue-soft, #79b0ff);font-size:10px;font-weight:700;text-transform:uppercase;letter-spacing:0.06em;">Preparando…</span>
    </div>
  `
  stack.appendChild(toast)
  prepareToastEl = toast
}

function updatePrepareToast(percent, message, stage, opId = prepareToastOp) {
  const p = Math.max(0, Math.min(100, Math.round(percent)))
  if (opId) kindyrProgress.set(opId, p)
  if (!prepareToastEl || opId !== prepareToastOp) return
  const bar = document.getElementById('prepare-toast-bar')
  const pctEl = document.getElementById('prepare-toast-percent')
  const msgEl = document.getElementById('prepare-toast-message')
  const stageEl = document.getElementById('prepare-toast-stage')
  if (bar) bar.style.width = p + '%'
  if (pctEl) pctEl.textContent = p + '%'
  if (msgEl && message) msgEl.textContent = message
  if (stageEl && stage) stageEl.textContent = stage
}

// Cierra la operación de la tostada: 'done' (completa un instante), 'error' o 'cancel'. No toca la tostada.
function finishPrepareToast(opId, outcome = 'done') {
  kindyrProgress.end(opId || prepareToastOp, outcome)
}

function hidePrepareToast(immediate = false) {
  if (!prepareToastEl) return
  if (immediate) {
    prepareToastEl.remove()
    prepareToastEl = null
    clearTimeout(prepareToastTimeout)
    return
  }
  prepareToastEl.style.opacity = '0'
  prepareToastEl.style.transform = 'translateX(8px)'
  prepareToastEl.style.transition = 'opacity 0.2s, transform 0.2s'
  prepareToastTimeout = setTimeout(() => {
    if (prepareToastEl) prepareToastEl.remove()
    prepareToastEl = null
  }, 220)
}


function showUpdateNotice() {
  if (window.kindyrAPI?.updater?.showUpdateNotice) {
    window.kindyrAPI.updater.showUpdateNotice().catch(()=>{})
  } else if (window.kindyrAPI?.updater?.checkForUpdates) {
    window.kindyrAPI.updater.checkForUpdates().catch(()=>{})
  }
}
if (window.kindyrAPI?.updater?.onUpdateAvailable) {
  window.kindyrAPI.updater.onUpdateAvailable((info) => {
    const btn = document.getElementById('topnav-update-btn')
    const verEl = document.getElementById('topnav-update-ver')
    if (btn) {
      btn.style.display = 'inline-flex'
      if (verEl && info && info.version) verEl.textContent = 'v' + String(info.version).replace(/^[vV]/,'')
    }
  })
}

document.addEventListener('DOMContentLoaded', async () => {
  initKindyrSelects()
  bindTermsModal()
  bindOnboarding()
  await loadSettings()
  await loadRecoveryNotices()
  showRecoveryNotices()
  loadAccounts()
  loadSidebarState()
  // Mostrar botón actualizar si ya hay update pendiente
  if (window.kindyrAPI?.updater?.getLastUpdateInfo) {
    try {
      const info = await window.kindyrAPI.updater.getLastUpdateInfo()
      if (info && info.version) {
        const btn = document.getElementById('topnav-update-btn')
        const verEl = document.getElementById('topnav-update-ver')
        if (btn) {
          btn.style.display = 'inline-flex'
          if (verEl) verEl.textContent = 'v' + String(info.version).replace(/^[vV]/,'')
        }
      }
    } catch {}
  }
})
