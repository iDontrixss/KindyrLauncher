// Adaptador Tauri de contenido de window.kindyrAPI: mods, packs de recursos, shaders y datapacks de cada
// instancia; búsqueda, ficha, versiones e instalación en Modrinth y CurseForge; modpacks.
// Script clásico: sin módulos ni atributos en línea. Mismos nombres, argumentos y formas de retorno que
// preload.js. Lo que no tiene equivalente todavía va marcado TODO(parity).
(function () {
  'use strict';

  var T = window.__TAURI__;
  var api = window.kindyrAPI = window.kindyrAPI || {};
  // Helpers compartidos (base.js los publica antes que este adaptador).
  var U = window.kindyrAdapterUtil;
  var invoke = U.invoke;
  var fail = U.fail;
  var ns = U.ns;

  // La clave de CurseForge guardada se carga al arrancar; lo que depende de ella espera a esa carga.
  var keyRestored = invoke('k_cf_restore_key').then(function () { return true; }, function () { return false; });

  // ------------------------------------------------------------------ Markdown (descripciones y changelogs)

  // Convierte Markdown a HTML como `marked` en Kindyr. El HTML crudo se deja pasar: el renderer lo sanea
  // al mostrarlo (html-sanitizer.js), igual que con la salida de Electron.
  // Escapado propio del Markdown: NO escapa las comillas simples, porque los títulos de enlace se reconocen
  // por su &quot; (escapeHtml de la utilidad compartida las convertiría en &#39; y no coincidirían).
  function escapeHtml(s) {
    return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  }

  function applyInlineMarkdown(s) {
    return s
      .replace(/!\[([^\]]*)\]\(([^)\s]+)(?:\s+&quot;([^&]*)&quot;)?\)/g, function (_, alt, src, title) {
        return '<img src="' + src + '" alt="' + alt + '"' + (title ? ' title="' + title + '"' : '') + '>';
      })
      .replace(/\[([^\]]+)\]\(([^)\s]+)(?:\s+&quot;([^&]*)&quot;)?\)/g, function (_, label, href, title) {
        return '<a href="' + href + '"' + (title ? ' title="' + title + '"' : '') + '>' + label + '</a>';
      })
      .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
      .replace(/__([^_]+)__/g, '<strong>$1</strong>')
      .replace(/\*([^*\n]+)\*/g, '<em>$1</em>')
      .replace(/(^|[^A-Za-z0-9])_([^_\n]+)_(?![A-Za-z0-9])/g, '$1<em>$2</em>');
  }

  function renderInline(text) {
    var codes = [];
    // El código en línea se aparta antes para que no le afecten las demás reglas.
    text = text.replace(/`([^`]+)`/g, function (_, code) {
      codes.push('<code>' + escapeHtml(code) + '</code>');
      return '\u0000' + (codes.length - 1) + '\u0000';
    });
    // Las etiquetas HTML se dejan tal cual (índices impares del split); el texto alrededor se escapa.
    var parts = text.split(/(<\/?[a-zA-Z][^<>]*>)/);
    for (var i = 0; i < parts.length; i += 2) parts[i] = applyInlineMarkdown(escapeHtml(parts[i]));
    return parts.join('').replace(/\u0000(\d+)\u0000/g, function (_, n) { return codes[Number(n)]; });
  }

  function startsBlock(line) {
    return /^(```|~~~|#{1,6}\s|>|([-*+]|\d+\.)\s|<\/?[a-zA-Z])/.test(line.trim());
  }

  function markdownToHtml(src) {
    var lines = String(src || '').replace(/\r\n?/g, '\n').split('\n');
    var out = [];
    var i = 0;
    while (i < lines.length) {
      var line = lines[i];
      var trimmed = line.trim();
      var fence = /^(```|~~~)/.exec(trimmed);
      if (fence) {
        var code = [];
        i++;
        while (i < lines.length && lines[i].trim().indexOf(fence[1]) !== 0) { code.push(lines[i]); i++; }
        i++;
        out.push('<pre><code>' + escapeHtml(code.join('\n')) + '</code></pre>');
        continue;
      }
      if (!trimmed) { i++; continue; }
      var heading = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(trimmed);
      if (heading) {
        var level = heading[1].length;
        out.push('<h' + level + '>' + renderInline(heading[2]) + '</h' + level + '>');
        i++;
        continue;
      }
      if (/^([-*_])(\s*\1){2,}$/.test(trimmed)) { out.push('<hr>'); i++; continue; }
      if (/^>/.test(trimmed)) {
        var quote = [];
        while (i < lines.length && /^\s*>/.test(lines[i])) { quote.push(lines[i].replace(/^\s*>\s?/, '')); i++; }
        out.push('<blockquote>' + markdownToHtml(quote.join('\n')) + '</blockquote>');
        continue;
      }
      var first = /^\s*([-*+]|\d+\.)\s+(.*)$/.exec(line);
      if (first) {
        var tag = /\d/.test(first[1]) ? 'ol' : 'ul';
        var items = [];
        while (i < lines.length) {
          var m = /^\s*([-*+]|\d+\.)\s+(.*)$/.exec(lines[i]);
          if (!m) break;
          items.push('<li>' + renderInline(m[2]) + '</li>');
          i++;
        }
        out.push('<' + tag + '>' + items.join('') + '</' + tag + '>');
        continue;
      }
      // Bloque HTML crudo: la línea se deja tal cual.
      if (/^<\/?[a-zA-Z]/.test(trimmed)) { out.push(line); i++; continue; }
      var para = [];
      while (i < lines.length && lines[i].trim() && !startsBlock(lines[i])) { para.push(lines[i].trim()); i++; }
      if (!para.length) { para.push(lines[i].trim()); i++; }
      out.push('<p>' + renderInline(para.join('\n')) + '</p>');
    }
    return out.join('\n');
  }

  // Nombre por defecto del .mrpack (como Kindyr: solo a-z0-9 y guiones, máximo 60 caracteres).
  function safeModpackName(name) {
    var base = String(name || 'modpack').replace(/[^a-z0-9]/gi, '-').replace(/-+/g, '-').replace(/^-|-$/g, '').slice(0, 60);
    return base || 'modpack';
  }

  var MOD_TYPES = ['mod', 'modpack', 'plugin'];

  // Tipo de contenido de un proyecto como `getProjectInstallKindFromProject` de Kindyr: un datapack es un
  // proyecto `mod` con la categoría datapack.
  function installKindOf(project) {
    project = project || {};
    var cats = project.categories || project.display_categories || [];
    if (Array.isArray(cats) && cats.indexOf('datapack') >= 0) return 'datapack';
    return String(project.project_type || project.projectType || 'mod');
  }

  // Carpeta de descarga local: la elegida o, si va vacía, la de Kindyr dentro de Descargas.
  function resolveDownloadDir(dir) {
    var chosen = String(dir || '').trim();
    if (chosen) return Promise.resolve(chosen);
    return invoke('k_downloads_dir').then(function (d) { return d.defaultPath || d.path; });
  }

  // ------------------------------------------------------------------ Modrinth

  // `p`: carga de install de Kindyr (project, installKind, versionId, instanceId, destination, gameVersion,
  // loader, versionType, downloadDir). Destino `downloads`: archivo suelto a una carpeta local; `instance`:
  // al contenido de la instancia (o instancia nueva si es un modpack).
  function modrinthInstall(p, jobId) {
    var project = p.project || {};
    var projectId = project.project_id || project.id || project.slug;
    var projectType = String(project.project_type || p.projectType || 'mod');
    var kind = String(p.installKind || projectType);
    var destination = String(p.destination || 'downloads');
    var versionId = String(p.versionId || '').trim() || null;
    var versionType = p.versionType || null;
    if (destination === 'downloads') {
      return resolveDownloadDir(p.downloadDir || p.downloadPath || p.localPath).then(function (dir) {
        return invoke('k_modrinth_download', {
          projectId: projectId,
          versionId: versionId,
          kind: projectType === 'modpack' ? 'mod' : kind,
          gameVersion: p.gameVersion || null,
          loader: p.loader || null,
          versionType: versionType,
          downloadDir: dir
        });
      }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    }
    if (projectType === 'modpack') {
      return invoke('pack_install', { project: projectId, mcVersion: p.gameVersion || null, versionId: versionId, name: null })
        .then(function (instance) { return { ok: true, type: 'instance', instance: instance }; }, fail);
    }
    return invoke('k_modrinth_install', {
      instanceId: p.instanceId,
      projectId: projectId,
      versionId: versionId,
      kind: kind,
      gameVersion: p.gameVersion || null,
      versionType: versionType,
      jobId: jobId || null
    }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
  }

  var modrinth = {
    search: function (p) {
      p = p || {};
      return invoke('k_modrinth_discover', {
        query: p.query || '',
        projectType: p.type || 'all',
        gameVersion: p.version || null,
        loader: p.loader || null,
        category: p.category || null,
        sort: p.sort || null,
        offset: p.offset || 0,
        limit: p.limit || 20
      }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    },
    details: function (p) {
      p = p || {};
      var id = p.projectId || p.slug || '';
      return invoke('k_modrinth_project', { projectId: id })
        .then(function (details) {
          // La descripción de Modrinth llega en Markdown; aquí se convierte a HTML.
          if (details && !details.bodyHtml) details.bodyHtml = markdownToHtml(details.body);
          return { ok: true, details: details };
        }, fail);
    },
    versions: function (p) {
      p = p || {};
      return invoke('k_modrinth_versions', {
        projectId: p.projectId || p.slug || '',
        gameVersion: p.gameVersion || null,
        loader: p.loader || null,
        versionType: p.versionType || null
      }).then(function (versions) { return { ok: true, versions: versions }; }, fail);
    },
    version: function (p) {
      p = p || {};
      return invoke('k_modrinth_version', { versionId: p.versionId || '' })
        .then(function (version) {
          if (version && !version.changelogHtml) version.changelogHtml = markdownToHtml(version.changelog);
          return { ok: true, version: version };
        }, fail);
    },
    install: function (p) {
      return modrinthInstall(p || {});
    },
    installLatestRelease: function (p) {
      p = p || {};
      var kind = installKindOf(p.project);
      // Los mods usan el planificador con dependencias (versión compatible más nueva, prefiere release); el
      // resto prueba antes release y, si no hay, cualquier canal (lo hace el núcleo).
      return modrinthInstall({
        project: p.project,
        installKind: kind,
        versionId: null,
        instanceId: p.instanceId,
        destination: 'instance',
        gameVersion: p.gameVersion,
        versionType: kind === 'mod' ? null : 'release'
      });
    },
    // openProject, getDownloadsDir y browseDownloadDir los define base.js (reales).
  };

  // ------------------------------------------------------------------ CurseForge

  // Dependencias de un mod de CurseForge instalado con su planificador: las que trajo consigo (`dependencies`,
  // ids de proyecto) y las obligatorias que se omitieron por no tener versión compatible (`skippedDependencies`).
  function cfDependencies(res) {
    var installed = (res && res.installed) || [];
    var skipped = (res && res.plan && res.plan.skipped) || [];
    return {
      dependencies: installed.filter(function (m) { return !!m.requiredBy; }).map(function (m) { return m.projectId; }),
      skippedDependencies: skipped.map(function (s) { return s.title || s.projectId; })
    };
  }

  // `p`: carga de install de Kindyr. Sin `destination` el original descarga a una carpeta local.
  function cfInstall(p, jobId) {
    var project = p.project || {};
    var modId = Number(project.project_id || project.id);
    var projectType = String(project.project_type || p.projectType || 'mod');
    var kind = String(p.installKind || projectType);
    var destination = String(p.destination || 'downloads');
    var fileId = Number(p.versionId) > 0 ? Number(p.versionId) : null;
    if (destination === 'downloads') {
      return resolveDownloadDir(p.downloadDir || p.downloadPath || p.localPath).then(function (dir) {
        return invoke('k_cf_download', {
          modId: modId,
          fileId: fileId,
          kind: projectType === 'modpack' ? 'mod' : kind,
          gameVersion: p.gameVersion || null,
          loader: p.loader || null,
          downloadDir: dir
        });
      }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    }
    if (projectType === 'modpack') {
      return invoke('cf_pack_install', { modId: modId, fileId: fileId, name: null })
        .then(function (instance) { return { ok: true, type: 'instance', instance: instance }; }, fail);
    }
    // Un mod sin versión elegida usa el planificador con dependencias; lo demás instala el archivo pedido.
    if (kind === 'mod' && fileId === null) {
      return invoke('cf_install', { instanceId: p.instanceId, modId: modId, jobId: jobId || null })
        .then(function (res) { return Object.assign({ ok: true, type: 'content' }, res, cfDependencies(res)); }, fail);
    }
    return invoke('k_cf_install_content', {
      instanceId: p.instanceId,
      modId: modId,
      fileId: fileId,
      kind: kind,
      gameVersion: p.gameVersion || null,
      jobId: jobId || null
    }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
  }

  var curseforge = {
    search: function (p) {
      p = p || {};
      var type = p.type || 'all';
      var ids = Array.isArray(p.categoryIds) ? p.categoryIds : (p.categoryId != null ? [p.categoryId] : []);
      return invoke('k_cf_discover', {
        query: p.query || '',
        class: type === 'all' ? null : type,
        sort: p.sort || null,
        loader: MOD_TYPES.indexOf(type) >= 0 ? (p.loader || null) : null,
        gameVersion: p.version || null,
        categoryIds: ids.map(Number).filter(function (n) { return n > 0; }),
        offset: p.offset || 0,
        limit: p.limit || 18
      }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    },
    details: function (p) {
      p = p || {};
      return invoke('k_cf_details', { modId: Number(p.modId || p.projectId) })
        .then(function (details) { return { ok: true, details: details }; }, fail);
    },
    versions: function (p) {
      p = p || {};
      return invoke('k_cf_files', {
        modId: Number(p.modId || p.projectId),
        gameVersion: p.gameVersion || null,
        loader: p.loader && p.loader !== 'any' ? p.loader : null
      }).then(function (versions) { return { ok: true, versions: versions }; }, fail);
    },
    install: function (p) {
      return cfInstall(p || {});
    },
    installLatestRelease: function (p) {
      p = p || {};
      return cfInstall({
        project: p.project,
        installKind: installKindOf(p.project),
        destination: 'instance',
        instanceId: p.instanceId
      });
    },
    status: function () {
      return keyRestored
        .then(function () { return invoke('cf_available'); })
        .then(function (hasKey) { return { ok: true, hasKey: !!hasKey }; }, fail);
    },
    setKey: function (apiKey) {
      return invoke('k_cf_set_key', { key: String(apiKey || '') }).then(function () { return { ok: true }; }, fail);
    },
    categories: function () {
      return invoke('k_cf_categories').then(function (categories) { return { ok: true, categories: categories }; }, fail);
    },
    findTwin: function (p) {
      p = p || {};
      return keyRestored.then(function () {
        return invoke('k_cf_find_twin', {
          slug: String(p.slug || ''),
          kind: String(p.kind || 'mod'),
          title: String(p.title || ''),
          author: String(p.author || '')
        });
      }).then(function (twin) { return Object.assign({ ok: true }, twin); }, fail);
    },
    // openProject, getDownloadsDir y browseDownloadDir los define base.js (reales).
  };

  // ------------------------------------------------------------------ contenido de instancias

  var importListen = null;
  var importCallback = null;
  var importTotal = 0;

  // Actualizaciones disponibles de todo el contenido con proyecto: Modrinth de cualquier tipo (núcleo) y,
  // aparte, los mods de CurseForge (solo si la instancia tiene alguno). Misma forma que `check-content-updates`.
  // Devuelve { updates, checked, list, cfError }. Si la consulta de CurseForge falla, no se oculta: `cfError`
  // lo dice y las actualizaciones de Modrinth siguen llegando.
  function collectUpdates(instanceId) {
    return invoke('k_content_list', { instanceId: instanceId }).then(function (list) {
      list = list || [];
      var withProject = list.filter(function (i) { return i.projectId; });
      var hasCfMods = withProject.some(function (i) { return i.kind === 'mod' && i.source === 'curseforge'; });
      var cfError = '';
      return Promise.all([
        invoke('k_content_check_updates', { instanceId: instanceId }),
        hasCfMods
          ? invoke('mods_check_updates', { instanceId: instanceId }).catch(function (e) {
            cfError = U.errorText(e) || 'error';
            return {};
          })
          : Promise.resolve({})
      ]).then(function (res) {
        var updates = (res[0] || []).slice();
        ((res[1] && res[1].curseforge) || []).forEach(function (u) {
          updates.push({
            id: 'mod:' + u.filename, kind: 'mod', file: u.filename, projectId: u.projectId, hasUpdate: true,
            latestVersionId: String(u.latestFileId), latestNumber: u.latestVersionNumber || '',
            latestName: u.latestFilename || '', gameVersions: [], loaders: []
          });
        });
        return { updates: updates, checked: withProject.length, list: list, cfError: cfError };
      });
    });
  }

  // Busca un contenido en una lista ya leída (por id "kind:file" o por kind + file).
  function findContentItem(list, kind, file) {
    return (list || []).find(function (i) { return i.id === kind + ':' + file; }) ||
      (list || []).find(function (i) { return i.kind === kind && i.file === file; }) || null;
  }

  // Actualiza un contenido ya resuelto. Modrinth (cualquier tipo) lo resuelve el núcleo, que ofrece la última
  // aunque no haya versión instalada registrada; los mods de CurseForge usan el actualizador de mods.
  // `skipReread`: no vuelve a listar tras una actualización de CurseForge (lo usa updateAllContent).
  function updateItem(instanceId, item, skipReread) {
    if (!item) return Promise.reject(new Error('No existe el contenido seleccionado.'));
    if (!item.projectId) return Promise.reject(new Error('Este archivo fue subido manualmente, no tiene updates.'));
    if (item.source !== 'curseforge') {
      return invoke('k_content_update', { instanceId: instanceId, kind: item.kind, file: item.file });
    }
    return invoke('mods_apply_updates', { instanceId: instanceId, only: [item.projectId] }).then(function (rep) {
      if (rep.failed && rep.failed.length) throw new Error(rep.failed[0].message);
      if (!rep.updated || !rep.updated.length) throw new Error(t('msg.alreadyUpToDate'));
      // Si el mod pedía un loader más nuevo: el informe dice si se subió el loader o se dejó una versión anterior.
      var extra = { loaderUpdated: rep.loaderUpdated || null, heldBack: !!(rep.heldBack && rep.heldBack.length) };
      if (skipReread) return Object.assign({ file: item.file, version: null }, extra);
      return invoke('k_content_list', { instanceId: instanceId }).then(function (after) {
        var next = (after || []).find(function (i) { return i.projectId === item.projectId; });
        return Object.assign({ file: next ? next.file : item.file, version: next ? { id: next.versionId } : null }, extra);
      });
    });
  }

  function updateOne(instanceId, kind, file) {
    return invoke('k_content_list', { instanceId: instanceId }).then(function (list) {
      return updateItem(instanceId, findContentItem(list, kind, file), false);
    });
  }

  var instances = {
    toggleMod: function (instanceId, fileName) {
      return invoke('k_content_toggle', { instanceId: instanceId, kind: 'mod', file: fileName })
        .then(function () { return { ok: true }; }, fail);
    },
    toggleContent: function (p) {
      p = p || {};
      return invoke('k_content_toggle', { instanceId: p.instanceId, kind: p.kind, file: p.file })
        .then(function (file) { return { ok: true, file: file }; }, fail);
    },
    deleteContent: function (p) {
      p = p || {};
      return invoke('k_content_delete', { instanceId: p.instanceId, kind: p.kind, file: p.file })
        .then(function () { return { ok: true }; }, fail);
    },
    uploadFiles: function (p) {
      p = p || {};
      // Sin rutas ni bytes el original abre el diálogo nativo; aquí no está conectado.
      if (p.filePaths === undefined && p.fileBlobs === undefined) {
        return Promise.resolve({ ok: false, cancelled: true });
      }
      if (p.filePaths !== undefined && !Array.isArray(p.filePaths)) return Promise.resolve({ ok: false, error: 'filePaths debe ser un array.' });
      if (p.fileBlobs !== undefined && !Array.isArray(p.fileBlobs)) return Promise.resolve({ ok: false, error: 'fileBlobs debe ser un array.' });
      var MAX_FILES = 20;
      var copied = [];
      var skipped = [];
      var paths = (p.filePaths || []).slice(0, MAX_FILES);
      var blobs = (p.fileBlobs || []).slice(0, Math.max(0, MAX_FILES - paths.length));
      function absorb(r) {
        copied = copied.concat((r && r.copied) || []);
        skipped = skipped.concat((r && r.skipped) || []);
      }
      // Los archivos arrastrados sin ruta llegan como bytes: cada uno viaja como cuerpo en bruto de una
      // petición propia (sin pasar por JSON), con el nombre y la instancia en cabeceras. Solo se aceptan
      // binarios (Uint8Array/ArrayBuffer), como en Kindyr; el núcleo los valida igual que un archivo en disco.
      function sendBlob(blob) {
        var name = String((blob && blob.name) || '');
        var raw = blob && blob.bytes;
        var bytes = raw instanceof Uint8Array ? raw : (raw instanceof ArrayBuffer ? new Uint8Array(raw) : null);
        if (!bytes) {
          skipped.push({ file: name || '?', reason: 'unreadable' });
          return Promise.resolve();
        }
        return invoke('k_content_upload_blob', bytes, {
          headers: { 'x-instance-id': encodeURIComponent(String(p.instanceId || '')), 'x-file-name': encodeURIComponent(name) }
        }).then(absorb, function () { skipped.push({ file: name || '?', reason: 'unreadable' }); });
      }
      var chain = Promise.resolve();
      if (paths.length) {
        chain = invoke('k_content_upload', { instanceId: p.instanceId, kindHint: p.kindHint || 'mod', paths: paths }).then(absorb);
      }
      blobs.forEach(function (blob) { chain = chain.then(function () { return sendBlob(blob); }); });
      return chain.then(function () { return { ok: true, copied: copied, skipped: skipped }; }, fail);
    },
    // cfError: texto si falló la comprobación de CurseForge (las de Modrinth vienen igual en updates).
    checkUpdates: function (p) {
      p = p || {};
      return collectUpdates(p.instanceId).then(function (res) {
        return { ok: true, updates: res.updates, checked: res.checked, cfError: res.cfError || '' };
      }).catch(fail);
    },
    updateContent: function (p) {
      p = p || {};
      return updateOne(p.instanceId, p.kind, p.file).then(function (r) {
        return Object.assign({ ok: true }, r);
      }).catch(fail);
    },
    // Lista el contenido una sola vez (collectUpdates) y cada actualización trabaja sobre esa misma lista.
    updateAllContent: function (p) {
      p = p || {};
      return collectUpdates(p.instanceId).then(function (res) {
        var updated = 0;
        var failed = [];
        var reasons = [];
        // Lo que pasó con el loader por el camino: se sube una vez (el primer mod que lo necesita) y los demás ya
        // lo encuentran al día; los mods que quedaron en una versión anterior por no poder subirlo se cuentan.
        var loaderUpdated = null;
        var heldBack = 0;
        var chain = Promise.resolve();
        res.updates.forEach(function (u) {
          chain = chain.then(function () {
            return updateItem(p.instanceId, findContentItem(res.list, u.kind, u.file), true).then(
              function (r) {
                updated++;
                if (r && r.loaderUpdated) loaderUpdated = r.loaderUpdated;
                if (r && r.heldBack) heldBack++;
              },
              // El motivo no se pierde: p. ej. "No se actualizó X: pide Fabric Loader >=0.19.0 y la instancia usa 0.18.4".
              function (e) { failed.push(u.file); reasons.push(U.errorText(e) || ''); }
            );
          });
        });
        return chain.then(function () {
          return { ok: true, updated: updated, failed: failed, reasons: reasons, loaderUpdated: loaderUpdated, heldBack: heldBack };
        });
      }).catch(fail);
    },
    setContentVersion: function (p) {
      p = p || {};
      return invoke('k_content_set_version', {
        instanceId: p.instanceId,
        kind: p.kind,
        file: p.file,
        versionId: p.versionId
      }).then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    },
    identifyContent: function (p) {
      p = p || {};
      return invoke('k_content_identify', { instanceId: p.instanceId, limit: p.limit || null })
        .then(function (res) { return Object.assign({ ok: true }, res); }, fail);
    },
    importMrpack: function () {
      // Diálogo nativo de Tauri; cancelar devuelve { cancelled: true } como en Kindyr.
      return Promise.resolve()
        .then(function () {
          return T.dialog.open({
            title: 'Importar modpack (.mrpack o .zip)',
            multiple: false,
            directory: false,
            filters: [{ name: 'Modpack (.mrpack, .zip)', extensions: ['mrpack', 'zip'] }]
          });
        })
        .then(function (picked) {
          if (!picked) return { cancelled: true };
          var path = String(Array.isArray(picked) ? picked[0] : picked);
          if (!/\.(mrpack|zip)$/i.test(path)) return { ok: false, error: t('msg.pickValidPack') };
          importTotal = 0;
          return tracked(function () { return invoke('k_content_import_pack', { path: path }); }).then(function (res) {
            // Kindyr cierra el progreso con la etapa 'done' al terminar la importación.
            if (typeof importCallback === 'function') {
              importCallback({ stage: 'done', done: importTotal, total: importTotal, message: 'Completado' });
            }
            return Object.assign({ ok: true }, res);
          });
        })
        .catch(fail);
    },
    exportMrpack: function (instanceId) {
      return invoke('k_instances_list')
        .then(function (list) {
          var inst = (list || []).find(function (i) { return i && i.id === instanceId; });
          return T.dialog.save({
            title: 'Exportar modpack',
            defaultPath: safeModpackName(inst && inst.name) + '.mrpack',
            filters: [{ name: 'Modpack Modrinth', extensions: ['mrpack'] }]
          });
        })
        .then(function (path) {
          if (!path) return { cancelled: true };
          var dest = String(path);
          if (!/\.mrpack$/i.test(dest)) dest += '.mrpack';
          return invoke('k_content_export_mrpack', { instanceId: instanceId, dest: dest })
            .then(function (res) {
              // El núcleo devuelve { name, written, skipped: [{ path, reason }] }; un texto suelto = solo el nombre.
              var r = res && typeof res === 'object' ? res : { name: res };
              return { ok: true, name: r.name, written: r.written, skipped: Array.isArray(r.skipped) ? r.skipped : [] };
            });
        })
        .catch(fail);
    },
    onImportProgress: function (callback) {
      if (importListen) return;
      importCallback = callback;
      // Etapas del núcleo -> las de Kindyr: 'mods' (descargas por archivos) = 'downloading', 'pack-overrides'
      // = 'overrides' y, al terminar, 'done' (lo emite importMrpack). Las demás etapas no existen en Kindyr.
      // Si la escucha falla, se libera la marca: si no, los registros siguientes no harían nada.
      var listening = T.event.listen('core-event', function (e) {
        var p = e && e.payload;
        if (!p || p.job || typeof callback !== 'function') return;
        if (p.type === 'progress' && p.stage === 'mods' && p.unit === 'files') {
          importTotal = p.total;
          callback({ stage: 'downloading', done: p.done, total: p.total, message: t('msg.downloadingMods') + ' ' + p.done + '/' + p.total });
        } else if (p.type === 'stage-started' && p.stage === 'pack-overrides') {
          callback({ stage: 'overrides', done: 0, total: 0, message: 'Extrayendo archivos...' });
        }
      }).catch(function () {
        if (importListen === listening) importListen = null;
        return function () {};
      });
      importListen = listening;
    },
    offImportProgress: function () {
      var pending = importListen;
      importListen = null;
      importCallback = null;
      if (pending) pending.then(function (unlisten) { unlisten(); }).catch(function () {});
    }
  };

  // ------------------------------------------------------------------ progreso de instalaciones

  // Avance de las descargas del núcleo (evento `progress` de `core-event`). Cada instalación o actualización
  // es una operación de `kindyrProgress` (common.js) con UN porcentaje: el mismo en la barra inferior y en la
  // tarjeta de Descubrir. `contentProgress.subscribe` entrega ese porcentaje como done/total (100).
  // Escucha solo mientras hay alguien suscrito o una operación en curso.
  //
  // Dos tipos de trabajo:
  // - Instalar contenido en una instancia (mod, pack de recursos, shader, datapack): VARIOS a la vez. Cada uno
  //   lleva un `jobId` que el núcleo pone en sus eventos, así que cada uno tiene su propio porcentaje. Corren
  //   como mucho `MAX_PARALLEL` a la vez; el resto espera "en cola" (lo ve la tarjeta y la barra inferior).
  // - Todo lo demás (modpacks, actualizar, cambiar versión, descargar a una carpeta): una operación exclusiva del
  //   núcleo, como siempre; sus eventos no llevan `jobId`.
  var MAX_PARALLEL = 3;
  var progressSubs = [];
  var progressUnlisten = null;
  var jobs = [];           // trabajos exclusivos (sin jobId)
  var concurrent = {};     // jobId -> trabajo de instalación simultánea
  var waiting = [];        // instalaciones en cola, por orden de llegada
  var active = 0;
  var jobSeq = 0;

  function ensureCoreListener() {
    if (!progressUnlisten) progressUnlisten = T.event.listen('core-event', onCoreEvent);
  }

  function percentOf(p) {
    var fraction = p.total > 0 ? Math.min(1, p.done / p.total) : 0;
    return Math.min(99, Math.floor(fraction * 100));
  }

  function notifyJob(job) {
    if (typeof job.onProgress !== 'function') return;
    try { job.onProgress({ percent: job.percent, queued: !!job.queued }); } catch (_) { /* un oyente roto no corta el avance */ }
  }

  function onCoreEvent(e) {
    var p = e && e.payload;
    if (!p || p.type !== 'progress' || p.stage === 'update') return;
    var hub = window.kindyrProgress;
    if (p.job) {
      var own = concurrent[p.job];
      if (!own || own.queued) return;
      // Un archivo nuevo (otra etapa) no hace retroceder el número; hasta terminar no pasa de 99.
      own.percent = Math.max(own.percent || 0, percentOf(p));
      if (hub) hub.set(own.id, own.percent);
      notifyJob(own);
      return;
    }
    var job = jobs[jobs.length - 1];
    if (!job) return;
    // Operación exclusiva: el avance es de la última en curso.
    job.percent = Math.max(job.percent, percentOf(p));
    if (hub) hub.set(job.id, job.percent);
    progressSubs.slice().forEach(function (cb) {
      try { cb({ stage: p.stage, done: job.percent, total: 100, unit: 'percent' }); } catch (_) { /* un suscriptor roto no corta a los demás */ }
    });
  }

  function outcomeOf(res) {
    return res && (res.ok === false || res.error) ? 'error' : (res && res.cancelled ? 'cancel' : 'done');
  }

  // Ejecuta `fn` (devuelve una promesa) como una operación exclusiva con progreso. Éxito, error o `{ ok:false }` la cierran.
  function tracked(fn) {
    var hub = window.kindyrProgress;
    var job = { id: 'content:' + (++jobSeq), percent: 0 };
    jobs.push(job);
    ensureCoreListener();
    if (hub) hub.begin(job.id, { percent: null });
    var finish = function (outcome) {
      jobs = jobs.filter(function (j) { return j !== job; });
      if (hub) hub.end(job.id, outcome);
    };
    var run;
    try { run = Promise.resolve(fn()); } catch (e) { run = Promise.reject(e); }
    return run.then(function (res) {
      finish(outcomeOf(res));
      return res;
    }, function (e) {
      finish('error');
      throw e;
    });
  }

  function pumpQueue() {
    while (active < MAX_PARALLEL && waiting.length) waiting.shift()();
  }

  // Instalación simultánea: entra en cola y arranca cuando hay hueco. `run(jobId)` hace la llamada al núcleo.
  // `options.onProgress({ percent, queued })` avisa a quien la pidió (la tarjeta de Descubrir). Siempre resuelve
  // con un resultado `{ ok }`; si `run` lanza, se cierra como error y se relanza.
  function queuedInstall(options, run) {
    var hub = window.kindyrProgress;
    var job = {
      id: 'content:' + (++jobSeq),
      percent: null,
      queued: true,
      onProgress: options && options.onProgress,
      kind: (options && options.kind) || 'mod'
    };
    concurrent[job.id] = job;
    ensureCoreListener();
    if (hub) hub.begin(job.id, { percent: null, group: 'content', kind: job.kind, queued: true });
    notifyJob(job);
    return new Promise(function (resolve, reject) {
      var finish = function (outcome) {
        delete concurrent[job.id];
        active = Math.max(0, active - 1);
        if (hub) hub.end(job.id, outcome);
        pumpQueue();
      };
      waiting.push(function () {
        active++;
        job.queued = false;
        job.percent = 0;
        if (hub) hub.start(job.id, 0);
        notifyJob(job);
        var result;
        try { result = Promise.resolve(run(job.id)); } catch (e) { result = Promise.reject(e); }
        result.then(function (res) {
          finish(outcomeOf(res));
          resolve(res);
        }, function (e) {
          finish('error');
          reject(e);
        });
      });
      pumpQueue();
    });
  }

  // Instalar en una instancia contenido que no es un modpack: simultánea. Lo demás (modpack, carpeta de descargas): exclusiva.
  function isConcurrentInstall(p) {
    p = p || {};
    var project = p.project || {};
    var projectType = String(project.project_type || p.projectType || 'mod');
    return String(p.destination || 'downloads') === 'instance' && projectType !== 'modpack';
  }

  function wrapInstall(obj, names, run) {
    names.forEach(function (name) {
      var original = obj[name];
      obj[name] = function (p) {
        p = p || {};
        var args = arguments;
        if (!isConcurrentInstall(name === 'installLatestRelease' ? Object.assign({ destination: 'instance' }, p) : p)) {
          return tracked(function () { return original.apply(obj, args); });
        }
        var kind = installKindOf(p.project);
        return queuedInstall({ onProgress: p.onProgress, kind: kind === 'mod' ? 'mod' : 'item' }, function (jobId) {
          return run(name, p, jobId);
        });
      };
    });
  }

  function wrapTracked(obj, names) {
    names.forEach(function (name) {
      var original = obj[name];
      obj[name] = function () {
        var args = arguments;
        return tracked(function () { return original.apply(obj, args); });
      };
    });
  }

  wrapInstall(modrinth, ['install', 'installLatestRelease'], function (name, p, jobId) {
    if (name === 'install') return modrinthInstall(p, jobId);
    var kind = installKindOf(p.project);
    return modrinthInstall({
      project: p.project,
      installKind: kind,
      versionId: null,
      instanceId: p.instanceId,
      destination: 'instance',
      gameVersion: p.gameVersion,
      versionType: kind === 'mod' ? null : 'release'
    }, jobId);
  });
  wrapInstall(curseforge, ['install', 'installLatestRelease'], function (name, p, jobId) {
    if (name === 'install') return cfInstall(p, jobId);
    return cfInstall({
      project: p.project,
      installKind: installKindOf(p.project),
      destination: 'instance',
      instanceId: p.instanceId
    }, jobId);
  });
  wrapTracked(instances, ['updateContent', 'updateAllContent', 'setContentVersion']);
  api.trackJob = tracked;

  ns('contentProgress', {
    subscribe: function (cb) {
      if (typeof cb !== 'function') return function () {};
      progressSubs.push(cb);
      ensureCoreListener();
      return function () { progressSubs = progressSubs.filter(function (f) { return f !== cb; }); };
    }
  });

  ns('modrinth', modrinth);
  ns('curseforge', curseforge);
  ns('instances', instances);
})();
