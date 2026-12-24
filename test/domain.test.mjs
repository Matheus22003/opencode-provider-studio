import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  buildModelEntry,
  buildProviderEntry,
  normalizeDefaultModel,
  patternMatches,
  providerAccess,
  removeProviderPolicies,
  setProviderEnabled,
  summarizeConfig,
  validateModelInput,
  validateProviderInput,
} from '../src/domain.mjs';

describe('patternMatches', () => {
  it('implementa * e ? com escape de metacaracteres', () => {
    assert.equal(patternMatches('company-*', 'company-us'), true);
    assert.equal(patternMatches('company-*', 'other'), false);
    assert.equal(patternMatches('a.b', 'aXb'), false);
    assert.equal(patternMatches('a.b', 'a.b'), true);
    assert.equal(patternMatches('?', 'x'), true);
    assert.equal(patternMatches('?', 'xy'), false);
    assert.equal(patternMatches('demo', 'demo?'), false);
  });
});

describe('providerAccess', () => {
  it('detecta bloqueio direto e por política ampla', () => {
    assert.equal(providerAccess([], 'demo').denied, false);
    assert.equal(providerAccess([{ action: 'provider.use', resource: 'openai', effect: 'deny' }], 'openai').denied, true);
    const wild = providerAccess([{ action: 'provider.use', resource: 'company-*', effect: 'deny' }], 'company-us');
    assert.equal(wild.denied, true);
    assert.equal(wild.deniedBy, 'policy');
    assert.equal(wild.ruleResource, 'company-*');
    const own = providerAccess([{ action: 'provider.use', resource: 'demo', effect: 'deny' }], 'demo');
    assert.equal(own.deniedBy, 'provider');
    assert.equal(own.exactRules, 1);
    assert.equal(own.hasOwnPolicy, undefined);
  });

  it('a última regra aplicável vence e ignora outras ações ou efeitos inválidos', () => {
    const policies = [
      { action: 'provider.use', resource: 'demo', effect: 'deny' },
      { action: 'provider.use', resource: 'demo', effect: 'allow' },
      { action: 'tool.use', resource: 'demo', effect: 'deny' },
      { action: 'provider.use', resource: 'demo', effect: 'maybe' },
    ];
    assert.equal(providerAccess(policies, 'demo').denied, false);
    assert.equal(providerAccess(policies, 'openai').denied, false);
  });
});

describe('setProviderEnabled / removeProviderPolicies', () => {
  it('desliga adicionando uma regra no fim', () => {
    const result = setProviderEnabled([], 'demo', false);
    assert.deepEqual(result.policies, [{ action: 'provider.use', resource: 'demo', effect: 'deny' }]);
    assert.equal(result.allowException, false);
  });

  it('ligar remove a regra própria e não cria exceção sem bloqueio amplo', () => {
    const result = setProviderEnabled([{ action: 'provider.use', resource: 'demo', effect: 'deny' }], 'demo', true);
    assert.deepEqual(result.policies, []);
    assert.equal(result.allowException, false);
  });

  it('ligar sob política ampla cria exceção allow e passa a valer', () => {
    const policies = [{ action: 'provider.use', resource: '*', effect: 'deny' }];
    const result = setProviderEnabled(policies, 'demo', true);
    assert.equal(result.allowException, true);
    assert.equal(result.policies.length, 2);
    assert.equal(providerAccess(result.policies, 'demo').denied, false);
    assert.equal(providerAccess(result.policies, 'outro').denied, true);
  });

  it('desligar de novo sob política ampla mantém a última regra vencendo', () => {
    const policies = setProviderEnabled([{ action: 'provider.use', resource: 'demo', effect: 'deny' }, { action: 'provider.use', resource: 'demo', effect: 'allow' }], 'demo', false).policies;
    assert.equal(providerAccess(policies, 'demo').denied, true);
    assert.equal(policies.filter((r) => r.resource === 'demo').length, 1);
    // Reativar sem política ampla remove a regra própria.
    const on = setProviderEnabled(policies, 'demo', true).policies;
    assert.equal(providerAccess(on, 'demo').denied, false);
    assert.equal(on.some((r) => r.resource === 'demo'), false);
  });

  it('remove regras explícitas do provedor ao excluir', () => {
    const policies = [
      { action: 'provider.use', resource: 'demo', effect: 'deny' },
      { action: 'provider.use', resource: 'outro', effect: 'deny' },
    ];
    const result = removeProviderPolicies(policies, 'demo');
    assert.equal(result.removed, 1);
    assert.deepEqual(result.policies, [{ action: 'provider.use', resource: 'outro', effect: 'deny' }]);
  });
});

describe('validateProviderInput', () => {
  const base = {
    id: 'demo',
    name: 'Demo',
    catalog: false,
    package: '@opencode/ai/providers/openai-compatible',
    baseURL: 'https://demo.example/v1',
    env: ['DEMO_API_KEY'],
  };

  it('aceita entrada válida', () => {
    const result = validateProviderInput(base, { existingIds: [] });
    assert.equal(result.ok, true, result.errors.join(' | '));
    assert.equal(result.value.env[0], 'DEMO_API_KEY');
  });

  it('rejeita id duplicado, inválido, nome vazio, URL inválida e env inválida', () => {
    const result = validateProviderInput(
      { ...base, id: 'bad id/1', name: '  ', baseURL: 'ftp://x', env: ['9BAD', 'OK', 'OK'] },
      { existingIds: ['demo'] },
    );
    assert.equal(result.ok, false);
    const text = result.errors.join(' | ');
    assert.match(text, /ID/);
    assert.match(text, /nome/);
    assert.match(text, /URL base/);
    assert.match(text, /repetida/);
    assert.match(text, /inválido/);
  });

  it('rejeita URL sem esquema e provedor personalizado sem pacote', () => {
    const result = validateProviderInput({ ...base, baseURL: 'demo.example/v1', package: '' }, { existingIds: [] });
    assert.equal(result.ok, false);
    assert.match(result.errors.join(' '), /pacote/);
    assert.match(result.errors.join(' '), /URL base/);
  });

  it('aceita provedor do catálogo sem pacote, URL ou env', () => {
    const result = validateProviderInput({ id: 'anthropic', name: 'Anthropic', catalog: true }, { existingIds: [] });
    assert.equal(result.ok, true, result.errors.join(' | '));
  });

  it('impede converter provedor personalizado em provedor do catálogo', () => {
    const result = validateProviderInput({ ...base, catalog: true }, { editing: true, currentId: 'demo', existingCatalog: false });
    assert.equal(result.ok, false);
    assert.match(result.errors.join(' '), /convertido/);
  });

  it('valida cabeçalhos e corpo', () => {
    assert.equal(validateProviderInput({ ...base, headers: { 'X-Ok': '1' } }, { existingIds: [] }).ok, true);
    assert.equal(validateProviderInput({ ...base, headers: { 'bad name': '1' } }, { existingIds: [] }).ok, false);
    assert.equal(validateProviderInput({ ...base, body: { store: false } }, { existingIds: [] }).ok, true);
  });
});

describe('buildProviderEntry', () => {
  it('cria provedor personalizado preservando campos extras existentes', () => {
    const existing = { extra: true, settings: { timeout: 1000 }, headers: { Old: 'x' }, models: { a: {} } };
    const value = {
      id: 'demo', name: 'Demo', catalog: false,
      package: 'pkg', baseURL: 'https://demo.example/v1',
      env: ['KEY'], headers: { New: 'y' }, body: { store: false },
    };
    const entry = buildProviderEntry(existing, value);
    assert.equal(entry.extra, true);
    assert.deepEqual(entry.settings, { timeout: 1000, baseURL: 'https://demo.example/v1' });
    assert.deepEqual(entry.headers, { New: 'y' });
    assert.deepEqual(entry.body, { store: false });
    assert.deepEqual(entry.env, ['KEY']);
    assert.deepEqual(entry.models, { a: {} });
  });

  it('limpa pacote, URL e campos vazios no modo catálogo', () => {
    const existing = {
      package: 'pkg', settings: { baseURL: 'https://x/v1', timeout: 500 }, headers: { A: 'b' }, body: { x: 1 }, models: {},
    };
    const value = { id: 'demo', name: 'Demo', catalog: true, package: '', baseURL: '', env: [], headers: {}, body: {} };
    const entry = buildProviderEntry(existing, value);
    assert.equal(entry.package, undefined);
    assert.deepEqual(entry.settings, { timeout: 500 });
    assert.equal(entry.headers, undefined);
    assert.equal(entry.body, undefined);
  });
});

describe('validateModelInput / buildModelEntry', () => {
  const base = { id: 'gpt-6.1-sol', name: 'GPT-6.1 Sol', type: 'chat', modelID: '', context: '200000', output: '32000', tools: null, variants: [] };

  it('normaliza e valida uma entrada comum', () => {
    const result = validateModelInput(base, { existingIds: [] });
    assert.equal(result.ok, true, result.errors.join(' | '));
    assert.equal(result.value.context, 200000);
    assert.equal(result.value.output, 32000);
    assert.equal(result.value.tools, 'default');
    assert.equal(result.value.variants.length, 0);
  });

  it('rejeita id com #, espaços ou duplicado, números inválidos e variantes repetidas', () => {
    const result = validateModelInput({
      ...base,
      id: 'bad#id',
      context: '1.5',
      output: '-3',
      variants: [{ id: 'high', effort: 'high' }, { id: 'high', effort: 'low' }, { id: ' ', effort: 'x' }],
    }, { existingIds: ['gpt-6.1-sol'] });
    assert.equal(result.ok, false);
    const text = result.errors.join(' | ');
    assert.match(text, /#/);
    assert.match(text, /Contexto/);
    assert.match(text, /Saída/);
    assert.match(text, /repetida/);
    assert.match(text, /precisa de um ID/);
  });

  it('rejeita saída maior que o contexto e tipo desconhecido', () => {
    const result = validateModelInput({ ...base, context: '100', output: '200', type: 'weird' }, { existingIds: [] });
    assert.equal(result.ok, false);
    assert.match(result.errors.join(' '), /maior que o contexto/);
    assert.match(result.errors.join(' '), /Tipo/);
  });

  it('aceita tools booleano e variante com esforço', () => {
    const result = validateModelInput({ ...base, tools: true, variants: [{ id: 'high', effort: 'high' }] }, { existingIds: [] });
    assert.equal(result.ok, true);
    assert.equal(result.value.tools, true);
    assert.deepEqual(result.value.variants, [{ id: 'high', effort: 'high' }]);
  });

  it('constrói entrada de modelo limpa preservando extras e variantes antigas', () => {
    const existing = {
      extra: { keep: 1 },
      limit: { context: 1000, output: 100 },
      capabilities: { tools: true, input: ['text'] },
      variants: [{ id: 'high', settings: { reasoningEffort: 'high', reasoningSummary: 'auto' } }, { id: 'old', settings: {} }],
    };
    const value = {
      id: 'gpt-6.1-sol', name: '', type: 'chat', modelID: '',
      context: 200000, output: 32000, tools: 'default',
      variants: [{ id: 'high', effort: 'max' }],
    };
    const entry = buildModelEntry(existing, value);
    assert.deepEqual(entry.extra, { keep: 1 });
    assert.deepEqual(entry.limit, { context: 200000, output: 32000 });
    assert.deepEqual(entry.capabilities, { input: ['text'] });
    assert.deepEqual(entry.variants, [{ id: 'high', settings: { reasoningEffort: 'max', reasoningSummary: 'auto' } }]);
    assert.equal(entry.disabled, undefined);
  });

  it('remove campos opcionais quando esvaziados', () => {
    const existing = { name: 'Old', type: 'image', modelID: 'x', limit: { context: 1 }, capabilities: { tools: true, input: ['text'] }, variants: [{ id: 'a' }] };
    const value = { id: 'm', name: '', type: 'chat', modelID: '', context: '', output: '', tools: 'default', variants: [] };
    const entry = buildModelEntry(existing, value);
    assert.deepEqual(entry, { capabilities: { input: ['text'] } });
  });

  it('cria entrada mínima com nome quando informado', () => {
    const entry = buildModelEntry({}, { id: 'm', name: 'm', type: 'chat', modelID: '', context: '', output: '', tools: 'default', variants: [] });
    assert.deepEqual(entry, { name: 'm' });
  });

  it('preserva disabled ao salvar (não mexe no campo de ocultar)', () => {
    const entry = buildModelEntry({ disabled: true }, { id: 'm', name: '', type: 'chat', modelID: '', context: '', output: '', tools: 'default', variants: [] });
    assert.deepEqual(entry, { disabled: true });
  });
});

describe('summarizeConfig e normalizeDefaultModel', () => {
  it('resume provedores, modelos, políticas e padrão', () => {
    const doc = {
      model: { providerID: 'demo', model: 'a' },
      providers: {
        demo: {
          name: 'Demo', package: 'pkg', settings: { baseURL: 'https://d/v1' }, env: ['K'], headers: { H: '1' }, body: { x: 1 },
          models: {
            a: { name: 'A', limit: { context: 1000, output: 100 }, capabilities: { tools: true }, variants: [{ id: 'high', settings: { reasoningEffort: 'high' } }] },
            b: { disabled: true, type: 'image', modelID: 'real-b' },
          },
        },
        cat: { name: 'Catálogo' },
      },
      policies: [{ action: 'provider.use', resource: 'cat', effect: 'deny' }],
    };
    const summary = summarizeConfig(doc);
    assert.equal(summary.defaultModel, 'demo/a');
    assert.equal(summary.providers.length, 2);
    const demo = summary.providers.find((p) => p.id === 'demo');
    assert.equal(demo.enabled, true);
    assert.equal(demo.catalog, false);
    assert.equal(demo.models.length, 2);
    assert.deepEqual(demo.models[0], {
      id: 'a', name: 'A', type: 'chat', modelID: '', disabled: false,
      context: 1000, output: 100, tools: true, variants: [{ id: 'high', effort: 'high' }],
    });
    assert.equal(demo.headers.H, '1');
    const cat = summary.providers.find((p) => p.id === 'cat');
    assert.equal(cat.enabled, false);
    assert.equal(cat.catalog, true);
    assert.equal(cat.deniedBy, 'provider');
  });

  it('lida com documento vazio', () => {
    const summary = summarizeConfig({});
    assert.deepEqual(summary.providers, []);
    assert.equal(summary.defaultModel, '');
    assert.equal(normalizeDefaultModel(undefined), '');
    assert.equal(normalizeDefaultModel('x/y'), 'x/y');
  });
});
