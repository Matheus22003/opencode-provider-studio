export const ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const ENV_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const RESERVED_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

export const MODEL_TYPES = ['chat', 'decision', 'image', 'video', 'realtime', 'embedding', 'transcription'];

export function isObject(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export function isHttpUrl(value) {
  try {
    const url = new URL(value);
    return url.protocol === 'http:' || url.protocol === 'https:';
  } catch {
    return false;
  }
}

function escapeRegex(char) {
  return /[.*+?^${}()|[\]\\]/.test(char) ? '\\' + char : char;
}

export function patternMatches(pattern, value) {
  let regex = '^';
  for (const char of String(pattern)) {
    if (char === '*') regex += '.*';
    else if (char === '?') regex += '.';
    else regex += escapeRegex(char);
  }
  regex += '$';
  return new RegExp(regex, 's').test(value);
}

export function normalizePolicies(value) {
  return Array.isArray(value) ? value.filter((rule) => isObject(rule)) : [];
}

function isProviderRule(rule, id, exact) {
  if (!isObject(rule) || rule.action !== 'provider.use') return false;
  if (typeof rule.resource !== 'string' || typeof rule.effect !== 'string') return false;
  if (rule.effect !== 'allow' && rule.effect !== 'deny') return false;
  if (exact) return rule.resource === id;
  return patternMatches(rule.resource, id);
}

export function providerAccess(policies, id) {
  const list = normalizePolicies(policies);
  let denied = false;
  let lastRule = null;
  const matching = [];
  const own = [];
  list.forEach((rule, index) => {
    if (isProviderRule(rule, id, true)) own.push(index);
    if (!isProviderRule(rule, id, false)) return;
    matching.push(index);
    denied = rule.effect === 'deny';
    lastRule = rule;
  });
  return {
    denied,
    matched: matching,
    own,
    exactRules: own.length,
    lastRule: lastRule ? { ...lastRule, index: matching[matching.length - 1] } : null,
    deniedBy: denied ? (lastRule && lastRule.resource === id ? 'provider' : 'policy') : null,
    ruleResource: lastRule ? lastRule.resource : null,
  };
}

/**
 * Remove as regras explícitas do provedor e adiciona uma nova no fim,
 * garantindo que ela seja a última regra aplicável (última vence).
 * Ao ativar, se uma política curinga continuar negando, acrescenta uma exceção.
 */
export function setProviderEnabled(policies, id, enabled) {
  const list = normalizePolicies(policies);
  const kept = list.filter((rule) => !isProviderRule(rule, id, true));
  let allowException = false;
  if (!enabled) {
    kept.push({ action: 'provider.use', resource: id, effect: 'deny' });
  } else if (providerAccess(kept, id).denied) {
    kept.push({ action: 'provider.use', resource: id, effect: 'allow' });
    allowException = true;
  }
  return { policies: kept, allowException, changed: JSON.stringify(kept) !== JSON.stringify(list) };
}

export function removeProviderPolicies(policies, id) {
  const list = normalizePolicies(policies);
  const kept = list.filter((rule) => !isProviderRule(rule, id, true));
  return { policies: kept, removed: list.length - kept.length };
}

export function validateProviderInput(input, options = {}) {
  const editing = Boolean(options.editing);
  const currentId = options.currentId ?? '';
  const existingIds = new Set(options.existingIds ?? []);
  const errors = [];

  const id = editing ? String(currentId) : String(input.id ?? '').trim();
  const name = String(input.name ?? '').trim();
  const catalog = Boolean(input.catalog);
  if (editing && catalog && !options.existingCatalog) {
    errors.push('Um provedor com pacote/URL próprios não pode ser convertido em provedor do catálogo.');
  }
  const baseURL = catalog ? '' : String(input.baseURL ?? '').trim();
  const pkg = catalog ? '' : String(input.package ?? '').trim();
  const env = (Array.isArray(input.env) ? input.env : String(input.env ?? '').split(/[\s,;]+/))
    .map((entry) => String(entry).trim())
    .filter(Boolean);

  if (!editing) {
    if (!id) errors.push('Informe o ID do provedor.');
    else if (id.includes('/') || id.includes('#')) errors.push('O ID não pode conter / nem #.');
    else if (/\s/.test(id)) errors.push('O ID não pode conter espaços.');
    else if (!ID_RE.test(id)) errors.push('O ID contém caracteres inválidos (use letras, números, ponto, hífen ou sublinhado).');
    else if (id.length > 80) errors.push('O ID do provedor é longo demais.');
    else if (RESERVED_KEYS.has(id)) errors.push('Esse ID é reservado.');
    else if (existingIds.has(id)) errors.push(`Já existe um provedor com o ID "${id}".`);
  }

  if (!name) errors.push('Informe o nome de exibição.');
  else if (name.length > 120) errors.push('O nome de exibição é longo demais.');

  if (!catalog) {
    if (!pkg) errors.push('Informe o pacote do provedor.');
    else if (/\s/.test(pkg)) errors.push('O pacote não pode conter espaços.');
    if (!baseURL) errors.push('Informe a URL base (baseURL).');
    else if (!isHttpUrl(baseURL)) errors.push('A URL base deve ser http:// ou https:// válida.');
    else if (/\s/.test(baseURL)) errors.push('A URL base não pode conter espaços.');
  }

  const seenEnv = new Set();
  for (const entry of env) {
    if (seenEnv.has(entry)) errors.push(`Variável de ambiente repetida: ${entry}.`);
    else if (!ENV_RE.test(entry)) errors.push(`Nome de variável de ambiente inválido: ${entry}.`);
    seenEnv.add(entry);
  }

  const headers = {};
  for (const [key, raw] of Object.entries(isObject(input.headers) ? input.headers : {})) {
    const name = String(key).trim();
    const value = String(raw ?? '').trim();
    if (!name && !value) continue;
    if (!name) errors.push('Todo cabeçalho precisa de um nome.');
    else if (/\s/.test(name)) errors.push(`Nome de cabeçalho inválido: ${name}.`);
    else if (typeof raw !== 'string') errors.push(`O valor do cabeçalho "${name}" deve ser texto.`);
    else headers[name] = value;
  }

  const body = {};
  for (const [key, raw] of Object.entries(isObject(input.body) ? input.body : {})) {
    const name = String(key).trim();
    if (!name) errors.push('Os campos extras do corpo precisam de nome.');
    else body[name] = raw;
  }

  return {
    ok: errors.length === 0,
    errors,
    value: { id, name, catalog, package: pkg, baseURL, env, headers, body },
  };
}

export function buildProviderEntry(existing, value) {
  const entry = isObject(existing) ? { ...existing } : {};
  entry.name = value.name;

  if (value.env.length) entry.env = value.env;
  else delete entry.env;

  if (value.catalog) {
    delete entry.package;
    if (isObject(entry.settings)) {
      const settings = { ...entry.settings };
      delete settings.baseURL;
      if (Object.keys(settings).length) entry.settings = settings;
      else delete entry.settings;
    } else {
      delete entry.settings;
    }
  } else {
    entry.package = value.package;
    const settings = isObject(entry.settings) ? { ...entry.settings } : {};
    settings.baseURL = value.baseURL;
    entry.settings = settings;
  }

  if (Object.keys(value.headers).length) entry.headers = value.headers;
  else delete entry.headers;

  if (Object.keys(value.body).length) entry.body = value.body;
  else delete entry.body;

  if (!isObject(entry.models)) entry.models = {};
  return entry;
}

export function validateModelInput(input, options = {}) {
  const editing = Boolean(options.editing);
  const currentId = options.currentId ?? '';
  const existingIds = new Set(options.existingIds ?? []);
  const errors = [];

  const id = editing ? String(currentId) : String(input.id ?? '').trim();
  const name = String(input.name ?? '').trim();
  const type = String(input.type ?? 'chat').trim() || 'chat';
  const modelID = String(input.modelID ?? '').trim();
  const variantsInput = Array.isArray(input.variants) ? input.variants : [];

  if (!editing) {
    if (!id) errors.push('Informe o ID do modelo.');
    else if (id.includes('#')) errors.push('O ID do modelo não pode conter # (reservado para variantes).');
    else if (/\s/.test(id)) errors.push('O ID do modelo não pode conter espaços.');
    else if (id.length > 160) errors.push('O ID do modelo é longo demais.');
    else if (RESERVED_KEYS.has(id)) errors.push('Esse ID de modelo é reservado.');
    else if (existingIds.has(id)) errors.push(`Já existe um modelo "${id}" neste provedor.`);
  }
  if (name.length > 120) errors.push('O nome do modelo é longo demais.');
  if (!MODEL_TYPES.includes(type)) errors.push('Tipo de modelo inválido.');
  if (modelID && /\s/.test(modelID)) errors.push('O ID enviado ao provedor (modelID) não pode conter espaços.');
  if (modelID.length > 200) errors.push('O modelID é longo demais.');

  const parseLimit = (value, label) => {
    const text = value === '' || value === null || value === undefined ? '' : String(value).trim();
    if (text === '') return '';
    if (!/^\d+$/.test(text)) {
      errors.push(`${label} deve ser um número inteiro positivo (em tokens).`);
      return '';
    }
    const number = Number(text);
    if (!Number.isSafeInteger(number) || number <= 0) {
      errors.push(`${label} deve ser um número inteiro positivo (em tokens).`);
      return '';
    }
    return number;
  };
  const context = parseLimit(input.context, 'Contexto');
  const output = parseLimit(input.output, 'Saída máxima');
  if (context && output && output > context) errors.push('A saída máxima não pode ser maior que o contexto.');

  let tools = input.tools ?? 'default';
  if (tools === true || tools === 'true') tools = true;
  else if (tools === false || tools === 'false') tools = false;
  else tools = 'default';

  const variants = [];
  const seenVariants = new Set();
  if (variantsInput.length > 20) errors.push('Use no máximo 20 variantes por modelo.');
  for (const item of variantsInput.slice(0, 20)) {
    const variantId = String(item?.id ?? '').trim();
    const effort = String(item?.effort ?? '').trim();
    if (!variantId) {
      if (effort || variantsInput.some((v) => v === item && String(v?.id ?? '').trim() !== '')) {
        errors.push('Toda variante precisa de um ID.');
      }
      continue;
    }
    if (/\s/.test(variantId)) errors.push(`O ID da variante "${variantId}" não pode conter espaços.`);
    if (variantId.length > 60) errors.push('O ID de uma variante é longo demais.');
    if (seenVariants.has(variantId)) errors.push(`Variante repetida: "${variantId}".`);
    seenVariants.add(variantId);
    if (effort && (/\s/.test(effort) || effort.length > 40)) errors.push(`Esforço inválido na variante "${variantId}".`);
    variants.push({ id: variantId, effort });
  }

  return {
    ok: errors.length === 0,
    errors,
    value: { id, name, type, modelID, context, output, tools, variants },
  };
}

export function buildModelEntry(existing, value) {
  const entry = isObject(existing) ? { ...existing } : {};

  if (value.name) entry.name = value.name;
  else delete entry.name;

  if (value.type && value.type !== 'chat') entry.type = value.type;
  else delete entry.type;

  if (value.modelID && value.modelID !== value.id) entry.modelID = value.modelID;
  else delete entry.modelID;

  if (value.context || value.output) {
    const limit = isObject(entry.limit) ? { ...entry.limit } : {};
    if (value.context) limit.context = value.context;
    else delete limit.context;
    if (value.output) limit.output = value.output;
    else delete limit.output;
    if (Object.keys(limit).length) entry.limit = limit;
    else delete entry.limit;
  } else {
    delete entry.limit;
  }

  const setTools = (mode) => {
    const capabilities = isObject(entry.capabilities) ? { ...entry.capabilities } : {};
    if (mode === 'default') delete capabilities.tools;
    else capabilities.tools = mode;
    if (Object.keys(capabilities).length) entry.capabilities = capabilities;
    else delete entry.capabilities;
  };
  if (value.tools === true || value.tools === false || value.tools === 'default') setTools(value.tools);

  if (value.variants.length) {
    const previous = Array.isArray(entry.variants) ? entry.variants : [];
    entry.variants = value.variants.map((variant) => {
      const old = previous.find((item) => isObject(item) && item.id === variant.id) || {};
      const next = { ...old, id: variant.id };
      const settings = isObject(old.settings) ? { ...old.settings } : {};
      if (variant.effort) settings.reasoningEffort = variant.effort;
      if (Object.keys(settings).length) next.settings = settings;
      else delete next.settings;
      return next;
    });
  } else {
    delete entry.variants;
  }

  return entry;
}

export function normalizeDefaultModel(value) {
  if (typeof value === 'string') return value;
  if (isObject(value) && typeof value.providerID === 'string') {
    return `${value.providerID}/${value.model ?? ''}`;
  }
  return '';
}

export function summarizeProviderModels(provider) {
  const map = isObject(provider.models) ? provider.models : {};
  return Object.entries(map).map(([id, raw]) => {
    const entry = isObject(raw) ? raw : {};
    const capabilities = isObject(entry.capabilities) ? entry.capabilities : {};
    const limit = isObject(entry.limit) ? entry.limit : {};
    const variants = Array.isArray(entry.variants)
      ? entry.variants
          .filter((variant) => isObject(variant) && typeof variant.id === 'string')
          .map((variant) => ({
            id: variant.id,
            effort: isObject(variant.settings) && typeof variant.settings.reasoningEffort === 'string'
              ? variant.settings.reasoningEffort
              : '',
          }))
      : [];
    const tools = typeof capabilities.tools === 'boolean' ? capabilities.tools : null;
    return {
      id,
      name: typeof entry.name === 'string' ? entry.name : '',
      type: typeof entry.type === 'string' ? entry.type : 'chat',
      modelID: typeof entry.modelID === 'string' ? entry.modelID : '',
      disabled: entry.disabled === true,
      context: Number.isFinite(limit.context) ? limit.context : null,
      output: Number.isFinite(limit.output) ? limit.output : null,
      tools,
      variants,
    };
  });
}

export function summarizeConfig(doc) {
  const rawProviders = isObject(doc.providers) ? doc.providers : {};
  const policies = normalizePolicies(doc.policies);
  const providers = [];

  for (const [id, raw] of Object.entries(rawProviders)) {
    if (!isObject(raw)) continue;
    const provider = {
      id,
      name: typeof raw.name === 'string' && raw.name ? raw.name : id,
      package: typeof raw.package === 'string' ? raw.package : '',
      baseURL: isObject(raw.settings) && typeof raw.settings.baseURL === 'string' ? raw.settings.baseURL : '',
      env: Array.isArray(raw.env) ? raw.env.filter((entry) => typeof entry === 'string') : [],
      headers: isObject(raw.headers) ? raw.headers : {},
      body: isObject(raw.body) ? raw.body : {},
      models: summarizeProviderModels(raw),
    };
    provider.catalog = !provider.package && !provider.baseURL;
    const access = providerAccess(policies, id);
    provider.enabled = !access.denied;
    provider.deniedBy = access.deniedBy;
    provider.policyResource = access.ruleResource;
    provider.hasOwnPolicy = access.exactRules > 0;
    providers.push(provider);
  }

  return {
    providers,
    defaultModel: normalizeDefaultModel(doc.model),
    policyCount: policies.length,
  };
}
