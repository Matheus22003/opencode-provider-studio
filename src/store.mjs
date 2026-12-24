import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import {
  addModelText,
  addProviderText,
  ConfigError,
  parseConfig,
  readConfig,
  removeModelText,
  removeProviderText,
  setDefaultModelText,
  setModelDisabledText,
  setProviderEnabledText,
  updateModelText,
  updateProviderText,
  writeConfigFile,
} from './config-file.mjs';
import {
  buildModelEntry,
  buildProviderEntry,
  summarizeConfig,
  validateModelInput,
  validateProviderInput,
} from './domain.mjs';

function editingCatalogProvider(raw) {
  if (!raw || typeof raw !== 'object') return false;
  const hasPackage = typeof raw.package === 'string' && raw.package !== '';
  const hasURL = raw.settings && typeof raw.settings === 'object' && typeof raw.settings.baseURL === 'string' && raw.settings.baseURL !== '';
  return !hasPackage && !hasURL;
}

export function sha256(text) {
  return crypto.createHash('sha256').update(text, 'utf8').digest('hex');
}

export function runOpencode(args, timeout = 20000) {
  try {
    const result = spawnSync('opencode', args, {
      encoding: 'utf8',
      timeout,
      shell: process.platform === 'win32',
      windowsHide: true,
    });
    if (result.error) return { ok: false, stdout: '', stderr: result.error.message };
    const stdout = result.stdout ?? '';
    const stderr = result.stderr ?? '';
    const ok = result.status === 0;
    return { ok, stdout, stderr, message: (stdout || stderr).trim() };
  } catch (error) {
    return { ok: false, stdout: '', stderr: String(error?.message || error), message: String(error?.message || error) };
  }
}

function defaultReloader() {
  return runOpencode(['reload'], 30000);
}

function parseJsonLoose(text) {
  const start = text.search(/[[{]/);
  if (start === -1) return null;
  const end = Math.max(text.lastIndexOf(']'), text.lastIndexOf('}'));
  if (end <= start) return null;
  try {
    return JSON.parse(text.slice(start, end + 1));
  } catch {
    return null;
  }
}

function probeConnectionsDefault() {
  const result = runOpencode(['auth', 'list', '--format', 'json'], 15000);
  if (!result.ok) return null;
  const parsed = parseJsonLoose(result.stdout);
  if (!Array.isArray(parsed)) return null;
  const map = {};
  for (const integration of parsed) {
    if (!integration || typeof integration.id !== 'string') continue;
    const connections = Array.isArray(integration.connections) ? integration.connections : [];
    map[integration.id] = connections
      .filter((connection) => connection && typeof connection === 'object')
      .map((connection) => ({
        label: typeof connection.label === 'string' ? connection.label : '',
        method: typeof connection.method === 'string' ? connection.method : '',
        type: connection.type === 'credential' ? 'credential' : 'env',
        ...(connection.type !== 'credential' && typeof connection.name === 'string'
          ? { variable: connection.name }
          : {}),
      }));
  }
  return map;
}

export function createStore(options) {
  const configPath = options.configPath;
  const reloader = options.reloader ?? defaultReloader;
  const authProbe = options.authProbe ?? probeConnectionsDefault;
  let connectionsCache = { at: 0, value: null };

  function connections() {
    const now = Date.now();
    if (now - connectionsCache.at < 15000) return connectionsCache.value;
    let value = null;
    try {
      value = authProbe();
    } catch {
      value = null;
    }
    connectionsCache = { at: now, value };
    return value;
  }

  function snapshotFrom(loaded) {
    const summary = summarizeConfig(loaded.doc);
    const auth = connections();
    for (const provider of summary.providers) {
      provider.accounts = auth && Array.isArray(auth[provider.id]) ? auth[provider.id] : [];
    }
    return {
      path: loaded.path,
      exists: loaded.exists,
      hash: sha256(loaded.text),
      text: loaded.text,
      summary,
      source: 'file',
    };
  }

  function load() {
    try {
      return readConfig(configPath);
    } catch (error) {
      if (error instanceof ConfigError) throw error;
      throw new ConfigError('READ_ERROR', String(error?.message || error));
    }
  }

  function snapshot() {
    const loaded = load();
    const snap = snapshotFrom(loaded);
    return snap;
  }

  function checkHash(loaded, baseHash) {
    if (!baseHash) return;
    const current = sha256(loaded.text);
    if (current !== baseHash) {
      throw new ConfigError(
        'CONFLICT',
        'O arquivo de configuração mudou depois que a página foi carregada. Recarreguei a lista atualizada; revise antes de tentar de novo.',
      );
    }
  }

  function commit(newText, extra) {
    const parsed = parseConfig(newText, configPath);
    const summary = summarizeConfig(parsed);
    const write = writeConfigFile(configPath, newText, { backup: options.backup !== false, dryRun: Boolean(options.dryRun) });
    let reload;
    if (options.dryRun) reload = { ok: false, skipped: true, message: 'Dry-run: nada foi gravado nem recarregado.' };
    else if (typeof reloader === 'function' && !options.noReload) {
      const result = reloader();
      reload = {
        ok: Boolean(result?.ok),
        message: String(result?.message ?? (result?.ok ? 'Configuração recarregada.' : 'Não foi possível recarregar o OpenCode.')),
      };
    } else {
      reload = { ok: true, skipped: true, message: 'Recarga automática desligada; use /reload no OpenCode.' };
    }
    const snap = snapshotFrom({ path: configPath, exists: true, text: newText, doc: parsed, summary });
    return { ...snap, result: { backupPath: write.backupPath, written: write.written, reload, ...extra } };
  }

  function mutate(baseHash, transform) {
    const loaded = load();
    checkHash(loaded, baseHash);
    const outcome = transform(loaded);
    const text = typeof outcome === 'string' ? outcome : outcome.text;
    const extra = typeof outcome === 'string' ? {} : outcome.extra;
    return commit(text, extra);
  }

  function createProvider(input, baseHash) {
    return mutate(baseHash, (loaded) => {
      const existingIds = Object.keys(loaded.doc.providers || {});
      const validated = validateProviderInput(input, { existingIds });
      if (!validated.ok) throw new ConfigError('VALIDATION', validated.errors.join(' '), { errors: validated.errors });
      const entry = buildProviderEntry({}, validated.value);
      return addProviderText(loaded.text, validated.value.id, entry, configPath);
    });
  }

  function updateProvider(id, input, baseHash) {
    return mutate(baseHash, (loaded) => {
      if (!loaded.doc.providers || !Object.prototype.hasOwnProperty.call(loaded.doc.providers, id)) {
        throw new ConfigError('PROVIDER_NOT_FOUND', `Provedor "${id}" não encontrado em providers.`);
      }
      const validated = validateProviderInput(input, { editing: true, currentId: id, existingCatalog: editingCatalogProvider(loaded.doc.providers[id]) });
      if (!validated.ok) throw new ConfigError('VALIDATION', validated.errors.join(' '), { errors: validated.errors });
      const entry = buildProviderEntry(loaded.doc.providers[id], validated.value);
      return updateProviderText(loaded.text, id, entry, configPath);
    });
  }

  function deleteProvider(id, baseHash) {
    return mutate(baseHash, (loaded) => {
      const provider = loaded.doc.providers && loaded.doc.providers[id];
      const modelCount = provider && provider.models && typeof provider.models === 'object'
        ? Object.keys(provider.models).length
        : 0;
      const text = removeProviderText(loaded.text, id, configPath);
      return { text, extra: { removed: { id, models: modelCount } } };
    });
  }

  function setProviderEnabled(id, enabled, baseHash) {
    return mutate(baseHash, (loaded) => {
      const outcome = setProviderEnabledText(loaded.text, id, Boolean(enabled), configPath);
      const notes = [];
      if (!enabled && loaded.doc.policies && Array.isArray(loaded.doc.policies)) {
        // sem nota extra necessária
      }
      if (enabled && outcome.allowException) {
        notes.push('O provedor era bloqueado por uma política ampla. Uma exceção explícita foi adicionada ao final da lista de políticas.');
      }
      return { text: outcome.text, extra: { notes } };
    });
  }

  function addModel(providerId, input, baseHash) {
    return mutate(baseHash, (loaded) => {
      const provider = loaded.doc.providers && loaded.doc.providers[providerId];
      if (!provider) throw new ConfigError('PROVIDER_NOT_FOUND', `Provedor "${providerId}" não encontrado em providers.`);
      const existingIds = provider.models && typeof provider.models === 'object' ? Object.keys(provider.models) : [];
      const validated = validateModelInput(input, { existingIds });
      if (!validated.ok) throw new ConfigError('VALIDATION', validated.errors.join(' '), { errors: validated.errors });
      const entry = buildModelEntry({}, validated.value);
      return addModelText(loaded.text, providerId, validated.value.id, entry, configPath);
    });
  }

  function updateModel(providerId, modelId, input, baseHash) {
    return mutate(baseHash, (loaded) => {
      const provider = loaded.doc.providers && loaded.doc.providers[providerId];
      if (!provider || !provider.models || !Object.prototype.hasOwnProperty.call(provider.models, modelId)) {
        throw new ConfigError('MODEL_NOT_FOUND', `Modelo "${modelId}" não encontrado no provedor "${providerId}".`);
      }
      const validated = validateModelInput(input, { editing: true, currentId: modelId });
      if (!validated.ok) throw new ConfigError('VALIDATION', validated.errors.join(' '), { errors: validated.errors });
      const entry = buildModelEntry(provider.models[modelId], validated.value);
      return updateModelText(loaded.text, providerId, modelId, entry, configPath);
    });
  }

  function deleteModel(providerId, modelId, baseHash) {
    return mutate(baseHash, (loaded) => removeModelText(loaded.text, providerId, modelId, configPath));
  }

  function setModelDisabled(providerId, modelId, disabled, baseHash) {
    return mutate(baseHash, (loaded) => setModelDisabledText(loaded.text, providerId, modelId, Boolean(disabled), configPath));
  }

  function setDefaultModel(selector, baseHash) {
    return mutate(baseHash, (loaded) => {
      const value = typeof selector === 'string' ? selector.trim() : '';
      if (value) {
        const slash = value.indexOf('/');
        if (slash <= 0) throw new ConfigError('VALIDATION', 'Use o formato provedor/modelo.');
        const providerId = value.slice(0, slash);
        const modelId = value.slice(slash + 1);
        const provider = loaded.doc.providers && loaded.doc.providers[providerId];
        if (!provider || !provider.models || !Object.prototype.hasOwnProperty.call(provider.models, modelId)) {
          throw new ConfigError('MODEL_NOT_FOUND', `O modelo "${value}" não existe nesta configuração.`);
        }
        const entry = provider.models[modelId];
        if (entry && entry.disabled === true) {
          throw new ConfigError('VALIDATION', `O modelo "${value}" está oculto. Ative-o antes de torná-lo padrão.`);
        }
      }
      return setDefaultModelText(loaded.text, value || null, configPath);
    });
  }

  function listBackups() {
    const dir = path.dirname(configPath);
    const base = path.basename(configPath);
    let names = [];
    try {
      names = fs.readdirSync(dir);
    } catch {
      return [];
    }
    const prefix = `${base}.before-`;
    return names
      .filter((name) => name.startsWith(prefix) && name.endsWith('.bak'))
      .map((name) => {
        try {
          const stat = fs.statSync(path.join(dir, name));
          return { name, size: stat.size, modified: stat.mtime.toISOString() };
        } catch {
          return null;
        }
      })
      .filter(Boolean)
      .sort((a, b) => b.modified.localeCompare(a.modified));
  }

  function readBackupText(name) {
    if (typeof name !== 'string' || !name || name.includes('/') || name.includes('\\') || name.includes('..')) {
      throw new ConfigError('VALIDATION', 'Nome de backup inválido.');
    }
    const base = path.basename(configPath);
    if (!name.startsWith(`${base}.before-`) || !name.endsWith('.bak')) {
      throw new ConfigError('VALIDATION', 'Backup não reconhecido.');
    }
    const full = path.join(path.dirname(configPath), name);
    const text = fs.readFileSync(full, 'utf8');
    parseConfig(text, full);
    return { text, path: full };
  }

  function restoreBackup(name, baseHash) {
    const loaded = load();
    checkHash(loaded, baseHash);
    const backup = readBackupText(name);
    return commit(backup.text, { restoredFrom: name });
  }

  function reloadOpenCode() {
    if (typeof reloader !== 'function') {
      return { ok: false, message: 'Recarga não configurada.' };
    }
    const result = reloader();
    return { ok: Boolean(result?.ok), message: String(result?.message ?? '') };
  }

  return {
    configPath,
    snapshot,
    loadRaw: load,
    createProvider,
    updateProvider,
    deleteProvider,
    setProviderEnabled,
    addModel,
    updateModel,
    deleteModel,
    setModelDisabled,
    setDefaultModel,
    listBackups,
    restoreBackup,
    reloadOpenCode,
    refreshConnections() {
      connectionsCache = { at: 0, value: null };
      return snapshot();
    },
  };
}
