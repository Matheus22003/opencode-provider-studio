import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { applyEdits, findNodeAtLocation, modify, parse, parseTree, printParseErrorCode } from 'jsonc-parser';
import { isObject, providerAccess } from './domain.mjs';

export class ConfigError extends Error {
  constructor(code, message, details = {}) {
    super(message);
    this.name = 'ConfigError';
    this.code = code;
    this.details = details;
  }
}

export function defaultConfigPath(env = process.env) {
  const home = os.homedir();
  const base = env.XDG_CONFIG_HOME && env.XDG_CONFIG_HOME.trim()
    ? env.XDG_CONFIG_HOME
    : path.join(home, '.config');
  const dir = path.join(base, 'opencode');
  const jsonc = path.join(dir, 'opencode.jsonc');
  const json = path.join(dir, 'opencode.json');
  if (fs.existsSync(jsonc)) return jsonc;
  if (fs.existsSync(json)) return json;
  return jsonc;
}

export function resolveConfigPath(explicit, env = process.env) {
  if (explicit && String(explicit).trim()) return path.resolve(String(explicit));
  return defaultConfigPath(env);
}

export function detectFormatting(text) {
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  const match = text.match(/^([ \t]+)"/m);
  let insertSpaces = true;
  let tabSize = 2;
  if (match) {
    if (match[1].includes('\t')) insertSpaces = false;
    else tabSize = Math.min(match[1].length, 8);
  }
  return { insertSpaces, tabSize, eol };
}

export function parseConfig(text, filePath = 'opencode.jsonc') {
  let source = text;
  if (source === undefined || source === null || (typeof source === 'string' && source.trim() === '')) {
    return {};
  }
  const errors = [];
  const doc = parse(source, errors, { allowTrailingComma: true, disallowComments: false });
  if (errors.length) {
    const error = errors[0];
    const before = text.slice(0, error.offset);
    const line = before.split(/\r?\n/).length;
    const column = error.offset - (before.lastIndexOf('\n') + 1) + 1;
    throw new ConfigError(
      'PARSE_ERROR',
      `JSON inválido em ${filePath} (linha ${line}, coluna ${column}: ${printParseErrorCode(error.error)}). Nada foi alterado.`,
      { offset: error.offset, line, column },
    );
  }
  if (!isObject(doc)) {
    throw new ConfigError('PARSE_ERROR', `O arquivo ${filePath} não contém um objeto JSON no topo. Nada foi alterado.`);
  }
  return doc;
}

export function applyTextChange(text, targetPath, value, { allowMissing = false } = {}) {
  // Para um arquivo que ainda não existe (texto vazio), parte de um objeto vazio.
  const base = typeof text === 'string' && text.trim() === '' ? '{}' : text;
  const formatting = detectFormatting(base);
  const edits = modify(base, targetPath, value, { formattingOptions: formatting });
  if (!edits || edits.length === 0) {
    if (allowMissing) return base;
    throw new ConfigError('NO_CHANGE', 'A alteração não produziu mudanças no arquivo.');
  }
  let next = applyEdits(base, edits);
  // Reindenta o resultado quando o arquivo foi criado do zero, para não ficar em uma linha só.
  if (base === '{}') {
    next = `${JSON.stringify(parseConfig(next), null, formatting.insertSpaces ? formatting.tabSize : '\t')}\n`;
  }
  return next;
}

export function readConfig(filePath) {
  let text = '';
  let exists = false;
  try {
    text = fs.readFileSync(filePath, 'utf8');
    exists = true;
  } catch (error) {
    if (error.code !== 'ENOENT') {
      throw new ConfigError('READ_ERROR', `Não foi possível ler ${filePath}: ${error.message}`);
    }
  }
  const doc = parseConfig(text, filePath);
  return { path: filePath, exists, text, doc, formatting: detectFormatting(text) };
}

export function requireProvider(doc, id) {
  if (!isObject(doc.providers) || !isObject(doc.providers[id])) {
    throw new ConfigError('PROVIDER_NOT_FOUND', `Provedor "${id}" não encontrado em providers.`);
  }
  return doc.providers[id];
}

export function requireModel(doc, providerId, modelId) {
  const provider = requireProvider(doc, providerId);
  if (!isObject(provider.models) || !Object.prototype.hasOwnProperty.call(provider.models, modelId)) {
    throw new ConfigError('MODEL_NOT_FOUND', `Modelo "${modelId}" não encontrado no provedor "${providerId}".`);
  }
}

export function setModelDisabledText(text, providerId, modelId, disabled, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireModel(doc, providerId, modelId);
  const model = doc.providers[providerId].models[modelId];
  const base = ['providers', providerId, 'models', modelId];

  if (disabled) {
    if (isObject(model) && model.disabled === true) return text;
    return applyTextChange(text, [...base, 'disabled'], true);
  }
  if (!isObject(model) || model.disabled !== true) return text;

  const cleaned = { ...model };
  delete cleaned.disabled;
  if (Object.keys(cleaned).length === 0) {
    // Modelo ficaria vazio; recria o objeto vazio para não deixar "disabled": false.
    return applyTextChange(text, base, {});
  }
  return applyTextChange(text, [...base, 'disabled'], undefined);
}

export function addProviderText(text, id, entry, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  if (isObject(doc.providers) && Object.prototype.hasOwnProperty.call(doc.providers, id)) {
    throw new ConfigError('PROVIDER_EXISTS', `Já existe um provedor com o ID "${id}".`);
  }
  if (!isObject(doc.providers)) {
    return applyTextChange(text, ['providers'], { [id]: entry });
  }
  return applyTextChange(text, ['providers', id], entry);
}

export function updateProviderText(text, id, entry, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireProvider(doc, id);
  return applyTextChange(text, ['providers', id], entry);
}

function removeExactProviderPolicies(text, id, filePath) {
  let next = text;
  for (;;) {
    const doc = parseConfig(next, filePath);
    const list = Array.isArray(doc.policies) ? doc.policies : [];
    const index = list.findIndex(
      (rule) => isObject(rule) && rule.action === 'provider.use' && rule.resource === id,
    );
    if (index === -1) break;
    next = applyTextChange(next, ['policies', index], undefined);
  }
  return next;
}

export function removeProviderText(text, id, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireProvider(doc, id);
  let next = removeExactProviderPolicies(text, id, filePath);
  next = applyTextChange(next, ['providers', id], undefined);
  const after = parseConfig(next, filePath);
  if (isObject(after.providers) && Object.keys(after.providers).length === 0) {
    next = applyTextChange(next, ['providers'], undefined);
  }
  const finalDoc = parseConfig(next, filePath);
  if (Array.isArray(finalDoc.policies) && finalDoc.policies.length === 0) {
    next = applyTextChange(next, ['policies'], undefined);
  }
  return next;
}

export function setProviderEnabledText(text, id, enabled, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireProvider(doc, id);

  let next = removeExactProviderPolicies(text, id, filePath);
  const parsed = parseConfig(next, filePath);
  const policies = Array.isArray(parsed.policies) ? parsed.policies : [];
  let allowException = false;

  if (!enabled) {
    const rule = { action: 'provider.use', resource: id, effect: 'deny' };
    if (!Array.isArray(parsed.policies)) {
      next = applyTextChange(next, ['policies'], [rule]);
    } else {
      next = applyTextChange(next, ['policies', policies.length], rule);
    }
  } else if (providerAccess(policies, id).denied) {
    const rule = { action: 'provider.use', resource: id, effect: 'allow' };
    allowException = true;
    if (!Array.isArray(parsed.policies)) {
      next = applyTextChange(next, ['policies'], [rule]);
    } else {
      next = applyTextChange(next, ['policies', policies.length], rule);
    }
  }
  return { text: next, allowException };
}

export function addModelText(text, providerId, modelId, entry, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  const provider = requireProvider(doc, providerId);
  if (isObject(provider.models) && Object.prototype.hasOwnProperty.call(provider.models, modelId)) {
    throw new ConfigError('MODEL_EXISTS', `Já existe um modelo "${modelId}" neste provedor.`);
  }
  if (!isObject(provider.models)) {
    return applyTextChange(text, ['providers', providerId, 'models'], { [modelId]: entry });
  }
  return applyTextChange(text, ['providers', providerId, 'models', modelId], entry);
}

export function updateModelText(text, providerId, modelId, entry, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireModel(doc, providerId, modelId);
  return applyTextChange(text, ['providers', providerId, 'models', modelId], entry);
}

export function removeModelText(text, providerId, modelId, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  requireModel(doc, providerId, modelId);
  let next = applyTextChange(text, ['providers', providerId, 'models', modelId], undefined);
  const after = parseConfig(next, filePath);
  const models = after.providers[providerId].models;
  if (isObject(models) && Object.keys(models).length === 0) {
    next = applyTextChange(next, ['providers', providerId, 'models'], undefined);
  }
  return next;
}

export function setDefaultModelText(text, selector, filePath = 'opencode.jsonc') {
  const doc = parseConfig(text, filePath);
  const has = Object.prototype.hasOwnProperty.call(doc, 'model');
  if (selector === null || selector === '') {
    if (!has) return text;
    // Remove apenas a propriedade "model", preservando os comentários logo acima dela
    // (o jsonc-parser remove o comentário anterior junto com a propriedade).
    const tree = parseTree(text, [], { allowTrailingComma: true, disallowComments: false });
    const valueNode = tree ? findNodeAtLocation(tree, ['model']) : undefined;
    const property = valueNode && valueNode.parent;
    if (!property || property.type !== 'property' || !Array.isArray(property.children) || property.children.length < 2) {
      return applyTextChange(text, ['model'], undefined);
    }
    const keyNode = property.children[0];
    const lineStart = text.lastIndexOf('\n', keyNode.offset - 1) + 1;
    const indent = text.slice(lineStart, keyNode.offset);
    if (/^[ \t]*$/.test(indent)) {
      let end = valueNode.offset + valueNode.length;
      while (text[end] === ' ' || text[end] === '\t') end += 1;
      if (text[end] === ',') {
        end += 1;
        while (text[end] === ' ' || text[end] === '\t') end += 1;
      }
      if (text[end] === '\r' && text[end + 1] === '\n') end += 2;
      else if (text[end] === '\n') end += 1;
      const candidate = text.slice(0, lineStart) + text.slice(end);
      const expected = { ...doc };
      delete expected.model;
      try {
        if (JSON.stringify(parseConfig(candidate, filePath)) === JSON.stringify(expected)) return candidate;
      } catch {
        /* cai no caminho padrão */
      }
    }
    return applyTextChange(text, ['model'], undefined);
  }
  const current = typeof doc.model === 'string'
    ? doc.model
    : isObject(doc.model) && typeof doc.model.providerID === 'string'
      ? `${doc.model.providerID}/${doc.model.model ?? ''}`
      : '';
  if (current === selector) return text;
  return applyTextChange(text, ['model'], selector);
}

function timestamp(date = new Date()) {
  const pad = (value) => String(value).padStart(2, '0');
  return [
    date.getFullYear(),
    pad(date.getMonth() + 1),
    pad(date.getDate()),
    '-',
    pad(date.getHours()),
    pad(date.getMinutes()),
    pad(date.getSeconds()),
  ].join('');
}

export function backupName(filePath, date = new Date()) {
  const dir = path.dirname(filePath);
  const base = path.basename(filePath);
  let candidate = path.join(dir, `${base}.before-provider-studio-${timestamp(date)}.bak`);
  let counter = 1;
  while (fs.existsSync(candidate)) {
    candidate = path.join(dir, `${base}.before-provider-studio-${timestamp(date)}-${counter}.bak`);
    counter += 1;
  }
  return candidate;
}

export function writeConfigFile(filePath, text, options = {}) {
  const { backup = true, dryRun = false } = options;
  const dir = path.dirname(filePath);
  if (dryRun) return { written: false, backupPath: null, path: filePath };

  fs.mkdirSync(dir, { recursive: true });
  let backupPath = null;
  if (backup && fs.existsSync(filePath)) {
    const current = fs.readFileSync(filePath, 'utf8');
    if (current !== text) {
      backupPath = backupName(filePath);
      fs.writeFileSync(backupPath, current, 'utf8');
    }
  }

  const temp = path.join(dir, `.${path.basename(filePath)}.${process.pid}.${crypto.randomBytes(6).toString('hex')}.tmp`);
  const fd = fs.openSync(temp, 'w');
  try {
    fs.writeFileSync(fd, text, 'utf8');
    fs.fsyncSync(fd);
  } finally {
    fs.closeSync(fd);
  }
  try {
    fs.renameSync(temp, filePath);
  } catch (error) {
    try {
      fs.unlinkSync(temp);
    } catch {
      /* ignora */
    }
    throw error;
  }
  return { written: true, backupPath, path: filePath };
}
