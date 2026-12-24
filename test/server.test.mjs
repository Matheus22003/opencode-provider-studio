import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { afterEach, beforeEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  ConfigError,
  defaultConfigPath,
  detectFormatting,
  parseConfig,
  readConfig,
} from '../src/config-file.mjs';
import { createStore } from '../src/store.mjs';
import { createServer } from '../src/server.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = path.join(here, 'fixtures', 'opencode.jsonc');

let dirs = [];
function tempDir() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'provider-studio-'));
  dirs.push(dir);
  return dir;
}

afterEach(() => {
  for (const dir of dirs) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
    } catch {
      /* ignora */
    }
  }
  dirs = [];
});

function freshStore({ fixtureCopy = true, ...options } = {}) {
  const dir = tempDir();
  const configPath = path.join(dir, 'opencode.jsonc');
  if (fixtureCopy) fs.copyFileSync(fixture, configPath);
  const reloads = [];
  const store = createStore({
    configPath,
    noReload: options.noReload ?? true,
    reloader: options.reloader,
    authProbe: options.authProbe ?? (() => null),
    ...options,
  });
  return { store, configPath, dir, reloads };
}

describe('parseConfig / readConfig', () => {
  it('aceita JSONC com comentários, vírgulas finais e indentação mista', () => {
    const text = '{\n  // comentário\n  "model": "a/b",\n  "policies": [],\n}\n';
    const doc = parseConfig(text);
    assert.equal(doc.model, 'a/b');
    assert.deepEqual(detectFormatting('{\n\t"a": 1\n}\n'), { insertSpaces: false, tabSize: 2, eol: '\n' });
    assert.deepEqual(detectFormatting('{\r\n    "a": 1\r\n}\r\n'), { insertSpaces: true, tabSize: 4, eol: '\r\n' });
  });

  it('informa linha e coluna em JSON inválido sem alterar nada', () => {
    assert.throws(() => parseConfig('{\n  "a": \n  "b": 1\n}', 'teste.jsonc'), (error) => {
      assert.ok(error instanceof ConfigError);
      assert.equal(error.code, 'PARSE_ERROR');
      assert.match(error.message, /linha 3/);
      return true;
    });
  });

  it('trata arquivo ausente como configuração vazia', () => {
    const dir = tempDir();
    const loaded = readConfig(path.join(dir, 'nao-existe.jsonc'));
    assert.equal(loaded.exists, false);
    assert.deepEqual(loaded.doc, {});
  });

  it('defaultConfigPath prefere jsonc, depois json e usa XDG_CONFIG_HOME', () => {
    const dir = tempDir();
    const env = { XDG_CONFIG_HOME: dir };
    assert.equal(defaultConfigPath(env), path.join(dir, 'opencode', 'opencode.jsonc'));
    fs.mkdirSync(path.join(dir, 'opencode'), { recursive: true });
    fs.writeFileSync(path.join(dir, 'opencode', 'opencode.json'), '{}', 'utf8');
    assert.equal(defaultConfigPath(env), path.join(dir, 'opencode', 'opencode.json'));
    fs.writeFileSync(path.join(dir, 'opencode', 'opencode.jsonc'), '{}', 'utf8');
    assert.equal(defaultConfigPath(env), path.join(dir, 'opencode', 'opencode.jsonc'));
  });
});

describe('store: providers e políticas', () => {
  let ctx;
  beforeEach(() => { ctx = freshStore(); });

  it('lê o fixture com comentários e resume provedores', () => {
    const snap = ctx.store.snapshot();
    assert.equal(snap.exists, true);
    assert.equal(snap.text.includes('// Exemplo de gateway'), true);
    const summary = snap.summary;
    assert.equal(summary.defaultModel, 'demo/demo-model');
    assert.equal(summary.providers.length, 2);
    assert.equal(summary.providers[0].id, 'demo');
    assert.equal(summary.providers[1].models.find((m) => m.id === 'claude-b').disabled, true);
    assert.equal(summary.policyCount, 1);
  });

  it('cria um provedor novo, preservando comentários, indentação CRLF e campos não relacionados', () => {
    const original = fs.readFileSync(ctx.configPath, 'utf8');
    const before = parseConfig(original);
    const snap = ctx.store.snapshot();
    const out = ctx.store.createProvider({
      id: 'novo', name: 'Novo Gateway', package: '@opencode/ai/providers/openai-compatible',
      baseURL: 'https://novo.example/v1', env: 'NOVO_API_KEY', headers: { 'X-Tenant': 'abc' }, body: { store: false },
    }, snap.hash);
    const after = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(after.providers.novo.name, 'Novo Gateway');
    assert.deepEqual(after.providers.novo.settings, { baseURL: 'https://novo.example/v1' });
    assert.deepEqual(after.providers.novo.env, ['NOVO_API_KEY']);
    assert.deepEqual(after.providers.novo.headers, { 'X-Tenant': 'abc' });
    assert.deepEqual(after.providers.novo.body, { store: false });
    assert.deepEqual(after.agent, before.agent);
    assert.deepEqual(after.policies, before.policies);
    assert.deepEqual(after.providers.demo, before.providers.demo);
    assert.equal(out.result.written, true);
    assert.ok(out.result.backupPath && fs.existsSync(out.result.backupPath));
    assert.equal(fs.readFileSync(out.result.backupPath, 'utf8'), original);
    const written = fs.readFileSync(ctx.configPath, 'utf8');
    assert.equal(written.includes('\r\n'), original.includes('\r\n'));
    assert.equal(written.includes('// Exemplo de gateway'), true);
    assert.equal(out.summary.providers.some((p) => p.id === 'novo' && p.enabled), true);
  });

  it('recusa provedor duplicado e entrada inválida sem gravar', () => {
    const before = fs.readFileSync(ctx.configPath, 'utf8');
    const snap = ctx.store.snapshot();
    assert.throws(() => ctx.store.createProvider({ id: 'demo', name: 'X', package: 'p', baseURL: 'https://x/v1' }, snap.hash),
      (error) => error instanceof ConfigError && error.code === 'VALIDATION' && /Já existe um provedor/.test(error.message));
    assert.throws(() => ctx.store.createProvider({ id: 'x', name: '', package: '', baseURL: 'nota-url' }, snap.hash),
      (error) => error instanceof ConfigError && error.code === 'VALIDATION' && error.details.errors.length >= 3);
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8'), before);
    assert.equal(fs.readdirSync(ctx.dir).length, 1);
  });

  it('edita provedor mantendo ID e modelos existentes', () => {
    const snap = ctx.store.snapshot();
    ctx.store.updateProvider('demo', {
      name: 'Demo Renomeado', package: '@opencode/ai/providers/openai-compatible',
      baseURL: 'https://novo.demo.example/v1', env: ['DEMO_API_KEY', 'DEMO_EXTRA'], headers: {}, body: {},
    }, snap.hash);
    const doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc.providers.demo.name, 'Demo Renomeado');
    assert.deepEqual(doc.providers.demo.env, ['DEMO_API_KEY', 'DEMO_EXTRA']);
    assert.equal(doc.providers.demo.settings.baseURL, 'https://novo.demo.example/v1');
    assert.deepEqual(Object.keys(doc.providers.demo.models), ['demo-model', 'demo-hidden']);
  });

  it('desativa e ativa provedor via políticas, inclusive sob política ampla', () => {
    fs.writeFileSync(ctx.configPath, JSON.stringify({
      model: 'demo/x',
      providers: { demo: { name: 'Demo', package: 'p', settings: { baseURL: 'https://x/v1' }, models: {} } },
      policies: [{ action: 'provider.use', resource: '*', effect: 'deny' }],
    }, null, 2), 'utf8');
    let snap = ctx.store.snapshot();
    assert.equal(snap.summary.providers[0].enabled, false);
    assert.equal(snap.summary.providers[0].deniedBy, 'policy');
    // Liga -> cria exceção allow explícita no fim da lista
    snap = ctx.store.setProviderEnabled('demo', true, snap.hash);
    assert.equal(snap.summary.providers[0].enabled, true);
    assert.equal(snap.result.notes.length, 1);
    let doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.policies, [
      { action: 'provider.use', resource: '*', effect: 'deny' },
      { action: 'provider.use', resource: 'demo', effect: 'allow' },
    ]);
    // Desliga -> troca allow por deny no fim, mantendo o bloqueio amplo vencido por último
    snap = ctx.store.setProviderEnabled('demo', false, snap.hash);
    assert.equal(snap.summary.providers[0].enabled, false);
    assert.equal(snap.summary.providers[0].deniedBy, 'provider');
    doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.policies, [
      { action: 'provider.use', resource: '*', effect: 'deny' },
      { action: 'provider.use', resource: 'demo', effect: 'deny' },
    ]);
    // Excluir remove só a regra explícita do provedor; a política ampla fica
    const out = ctx.store.deleteProvider('demo', snap.hash);
    doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.policies, [{ action: 'provider.use', resource: '*', effect: 'deny' }]);
    assert.equal(out.summary.providers.length, 0);
  });

  it('exclui provedor, seus modelos e suas regras de política explícitas', () => {
    const snap = ctx.store.snapshot();
    ctx.store.setProviderEnabled('demo', false, snap.hash);
    const snap2 = ctx.store.snapshot();
    const doc0 = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc0.policies.some((r) => r.resource === 'demo' && r.effect === 'deny'), true);
    const out = ctx.store.deleteProvider('demo', snap2.hash);
    const doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc.providers.demo, undefined);
    assert.equal(doc.providers['claude-demo'] !== undefined, true);
    assert.equal(doc.policies.some((r) => r.resource === 'demo'), false);
    assert.equal(doc.policies.some((r) => r.resource === 'openai' && r.effect === 'deny'), true);
    assert.equal(out.result.removed.models, 2);
    assert.equal(out.result.backupPath !== null, true);
  });

  it('detecta conflito quando o arquivo muda depois que a página carregou', () => {
    const snap = ctx.store.snapshot();
    const text = fs.readFileSync(ctx.configPath, 'utf8');
    fs.writeFileSync(ctx.configPath, text.replace('Demo Gateway', 'Mudou Por Fora'), 'utf8');
    assert.throws(() => ctx.store.createProvider({
      id: 'outro', name: 'Outro', package: 'p', baseURL: 'https://o/v1',
    }, snap.hash), (error) => error.code === 'CONFLICT');
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8').includes('Mudou Por Fora'), true);
  });
});

describe('store: modelos', () => {
  let ctx;
  beforeEach(() => { ctx = freshStore(); });

  it('adiciona, edita, oculta, mostra e exclui modelos mantendo o formato JSONC', () => {
    let snap = ctx.store.snapshot();
    snap = ctx.store.addModel('demo', {
      id: 'new-model', name: 'New Model', type: 'chat', modelID: 'provider-new', context: 200000, output: 32000, tools: true,
      variants: [{ id: 'high', effort: 'high' }],
    }, snap.hash);
    let doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.providers.demo.models['new-model'], {
      name: 'New Model', modelID: 'provider-new', limit: { context: 200000, output: 32000 },
      capabilities: { tools: true },
      variants: [{ id: 'high', settings: { reasoningEffort: 'high' } }],
    });
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8').includes('// Exemplo de gateway'), true);

    snap = ctx.store.updateModel('demo', 'new-model', {
      id: 'ignorado', name: '', type: 'image', modelID: '', context: '', output: '', tools: 'default', variants: [],
    }, snap.hash);
    doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.providers.demo.models['new-model'], { type: 'image' });

    snap = ctx.store.setModelDisabled('demo', 'new-model', true, snap.hash);
    doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc.providers.demo.models['new-model'].disabled, true);

    snap = ctx.store.deleteModel('demo', 'new-model', snap.hash);
    doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal('new-model' in doc.providers.demo.models, false);
    assert.throws(() => ctx.store.setModelDisabled('demo', 'new-model', true, snap.hash), (e) => e.code === 'MODEL_NOT_FOUND');
  });

  it('reativa modelo removendo disabled sem o transformar em objeto vazio estranho', () => {
    let snap = ctx.store.snapshot();
    snap = ctx.store.setModelDisabled('demo', 'demo-hidden', false, snap.hash);
    const doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.deepEqual(doc.providers.demo.models['demo-hidden'], {});
  });

  it('exclui o último modelo e limpa a chave models vazia', () => {
    fs.writeFileSync(ctx.configPath, JSON.stringify({
      providers: { p: { name: 'P', package: 'pkg', settings: { baseURL: 'https://p/v1' }, models: { only: {} } } },
    }, null, 2), 'utf8');
    const snap = ctx.store.snapshot();
    const out = ctx.store.deleteModel('p', 'only', snap.hash);
    const doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc.providers.p.models, undefined);
    assert.equal(out.summary.providers[0].models.length, 0);
  });

  it('rejeita modelo duplicado, inexistente e validação', () => {
    const snap = ctx.store.snapshot();
    assert.throws(() => ctx.store.addModel('demo', { id: 'demo-model' }, snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    assert.throws(() => ctx.store.deleteModel('demo', 'nao-existe', snap.hash), (e) => e instanceof ConfigError && e.code === 'MODEL_NOT_FOUND');
    assert.throws(() => ctx.store.addModel('demo', { id: 'x', context: '10', output: '20' }, snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    assert.throws(() => ctx.store.addModel('nao-existe', { id: 'x' }, snap.hash), (e) => e instanceof ConfigError && e.code === 'PROVIDER_NOT_FOUND');
  });

  it('define e limpa o modelo padrão somente com modelo existente e visível', () => {
    let snap = ctx.store.snapshot();
    assert.throws(() => ctx.store.setDefaultModel('demo/demo-hidden', snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    assert.throws(() => ctx.store.setDefaultModel('demo/nao-existe', snap.hash), (e) => e instanceof ConfigError && e.code === 'MODEL_NOT_FOUND');
    assert.throws(() => ctx.store.setDefaultModel('sembarra', snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    snap = ctx.store.setDefaultModel('', snap.hash);
    assert.equal(snap.summary.defaultModel, '');
    assert.equal('model' in parseConfig(fs.readFileSync(ctx.configPath, 'utf8')), false);
  });
});

describe('store: backups e recarga', () => {
  it('lista backups em ordem e restaura o anterior criando backup do estado atual', () => {
    const ctx = freshStore();
    let snap = ctx.store.snapshot();
    snap = ctx.store.addModel('demo', { id: 'z' }, snap.hash);
    const firstBackup = snap.result.backupPath;
    snap = ctx.store.updateProvider('demo', { name: 'Novo Nome', package: '@opencode/ai/providers/openai-compatible', baseURL: 'https://api.demo.example/v1' }, snap.hash);
    const backups = ctx.store.listBackups();
    assert.ok(backups.length >= 2);
    assert.ok(firstBackup && backups.some((b) => b.name === path.basename(firstBackup)));
    snap = ctx.store.restoreBackup(path.basename(firstBackup), snap.hash);
    const doc = parseConfig(fs.readFileSync(ctx.configPath, 'utf8'));
    assert.equal(doc.providers.demo.name, 'Demo Gateway');
    assert.ok(fs.readdirSync(ctx.dir).filter((name) => name.endsWith('.bak')).length >= 3);
  });

  it('rejeita nome de backup inválido', () => {
    const ctx = freshStore();
    const snap = ctx.store.snapshot();
    assert.throws(() => ctx.store.restoreBackup('../opencode.jsonc', snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    assert.throws(() => ctx.store.restoreBackup('outro.bak', snap.hash), (e) => e instanceof ConfigError && e.code === 'VALIDATION');
    assert.throws(() => ctx.store.restoreBackup('opencode.jsonc.before-x.bak', snap.hash), (e) => e instanceof Error);
  });

  it('chama o recarregador e reporta o resultado', () => {
    let called = 0;
    const ctx = freshStore({ noReload: false, reloader: () => { called += 1; return { ok: true, message: 'Configuração recarregada' }; } });
    const snap = ctx.store.snapshot();
    const out = ctx.store.addModel('demo', { id: 'novo' }, snap.hash);
    assert.equal(called, 1);
    assert.equal(out.result.reload.ok, true);
    assert.match(out.result.reload.message, /recarregada/);
    const reload = ctx.store.reloadOpenCode();
    assert.equal(called, 2);
    assert.equal(reload.ok, true);
  });

  it('dry-run não grava nada', () => {
    const ctx = freshStore({ dryRun: true });
    const before = fs.readFileSync(ctx.configPath, 'utf8');
    const snap = ctx.store.snapshot();
    const out = ctx.store.createProvider({ id: 'dry', name: 'Dry', package: 'p', baseURL: 'https://d/v1' }, snap.hash);
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8'), before);
    assert.equal(fs.readdirSync(ctx.dir).filter((n) => n.endsWith('.bak')).length, 0);
    assert.equal(out.result.written, false);
    assert.equal(out.result.reload.skipped, true);
  });

  it('cria o arquivo quando ainda não existe', () => {
    const ctx = freshStore({ fixtureCopy: false });
    const snap = ctx.store.snapshot();
    assert.equal(snap.exists, false);
    const out = ctx.store.createProvider({ id: 'a', name: 'A', package: 'p', baseURL: 'https://a/v1' }, snap.hash);
    assert.ok(fs.existsSync(ctx.configPath));
    assert.equal(out.result.backupPath, null);
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8').startsWith('{'), true);
  });

  it('deduplica sufixos de backup no mesmo segundo', async () => {
    const dir = tempDir();
    const target = path.join(dir, 'opencode.jsonc');
    fs.writeFileSync(target, '{"a":1}', 'utf8');
    const { backupName } = await import('../src/config-file.mjs');
    const d = new Date(2026, 11, 24, 10, 20, 30);
    const one = backupName(target, d);
    fs.writeFileSync(one, '{"a":0}', 'utf8');
    const two = backupName(target, d);
    assert.notEqual(one, two);
    assert.match(two, /-1\.bak$/);
  });
});

describe('HTTP server', () => {
  let ctx;
  beforeEach(async () => {
    ctx = freshStore();
    ctx.instance = createServer(ctx.store, { token: 'secret-token-123' });
    ctx.port = await ctx.instance.listen(0, '127.0.0.1');
  });
  afterEach(async () => {
    if (ctx && ctx.instance) await ctx.instance.close();
  });

  function request(method, pathname, { body, token = 'secret-token-123', headers = {}, raw = false } = {}) {
    return new Promise((resolve, reject) => {
      const payload = body === undefined ? null : typeof body === 'string' ? body : JSON.stringify(body);
      const req = http.request({
        host: '127.0.0.1', port: ctx.port, method, path: pathname,
        headers: {
          ...(payload !== null ? { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(payload) } : {}),
          ...(token ? { 'X-Provider-Studio-Token': token } : {}),
          ...headers,
        },
      }, (res) => {
        let data = '';
        res.on('data', (chunk) => { data += chunk; });
        res.on('end', () => {
          let json = null;
          try { json = JSON.parse(data); } catch { /* html */ }
          resolve({ status: res.statusCode, headers: res.headers, text: data, json });
        });
      });
      req.on('error', reject);
      if (payload !== null) req.write(payload);
      req.end();
    });
  }

  it('serve o HTML só com token correto e injeta token e caminho', async () => {
    const ok = await request('GET', '/?t=secret-token-123', { token: null });
    assert.equal(ok.status, 200);
    assert.match(ok.headers['content-type'], /text\/html/);
    assert.equal(ok.text.includes('secret-token-123'), true);
    assert.equal(ok.text.includes(ctx.configPath.replace(/&/g, '&amp;')), true);
    assert.equal(ok.text.includes('{{TOKEN}}'), false);
    const denied = await request('GET', '/?t=errado', { token: null });
    assert.equal(denied.status, 401);
    const missing = await request('GET', '/', { token: null });
    assert.equal(missing.status, 401);
  });

  it('serve assets estáticos sem escapar de public', async () => {
    const css = await request('GET', '/assets/styles.css', { token: null });
    assert.equal(css.status, 200);
    assert.match(css.headers['content-type'], /text\/css/);
    const nf = await request('GET', '/assets/nao-existe.js', { token: null });
    assert.equal(nf.status, 404);
  });

  it('exige token em toda rota de API e rejeita origem externa', async () => {
    const noToken = await request('GET', '/api/state', { token: null });
    assert.equal(noToken.status, 401);
    const wrong = await request('GET', '/api/state', { token: 'x' });
    assert.equal(wrong.status, 401);
    const state = await request('GET', '/api/state');
    assert.equal(state.status, 200);
    assert.equal(state.json.ok, true);
    assert.equal(state.json.summary.providers.length, 2);
    const foreign = await request('GET', '/api/state', { headers: { Origin: 'https://evil.example' } });
    assert.equal(foreign.status, 403);
    const foreignPost = await request('POST', '/api/provider', { body: { action: 'delete', providerId: 'demo' }, headers: { Origin: 'https://evil.example' } });
    assert.equal(foreignPost.status, 403);
    const local = await request('POST', '/api/refresh', { headers: { Origin: 'http://127.0.0.1:' + ctx.port }, body: {} });
    assert.equal(local.status, 200);
  });

  it('fluxo completo via API: criar, adicionar modelo, ocultar, ativar/desativar, padrão, excluir', async () => {
    let state = (await request('GET', '/api/state')).json;
    let res = await request('POST', '/api/provider', {
      body: { action: 'create', hash: state.hash, input: { id: 'api-gw', name: 'API GW', package: '@opencode/ai/providers/openai-compatible', baseURL: 'https://api.gw/v1', env: ['API_GW_KEY'] } },
    });
    assert.equal(res.status, 200, res.text);
    let hash = res.json.hash;
    assert.equal(res.json.summary.providers.some((p) => p.id === 'api-gw'), true);
    assert.equal(res.json.result.reload.skipped, true);

    res = await request('POST', '/api/model', { body: { action: 'add', providerId: 'api-gw', modelId: 'm1', hash, input: { id: 'm1', name: 'M1', type: 'chat', context: 100000, output: 8000 } } });
    assert.equal(res.status, 200, res.text);
    hash = res.json.hash;
    res = await request('POST', '/api/model', { body: { action: 'hide', providerId: 'api-gw', modelId: 'm1', hash } });
    hash = res.json.hash;
    assert.equal(res.json.summary.providers.find((p) => p.id === 'api-gw').models[0].disabled, true);

    res = await request('POST', '/api/default-model', { body: { selector: 'api-gw/m1', hash } });
    assert.equal(res.status, 400);
    assert.equal(res.json.error.code, 'VALIDATION');

    res = await request('POST', '/api/model', { body: { action: 'show', providerId: 'api-gw', modelId: 'm1', hash } });
    hash = res.json.hash;
    res = await request('POST', '/api/default-model', { body: { selector: 'api-gw/m1', hash } });
    assert.equal(res.status, 200, res.text);
    assert.equal(res.json.summary.defaultModel, 'api-gw/m1');
    hash = res.json.hash;

    res = await request('POST', '/api/provider', { body: { action: 'disable', providerId: 'api-gw', hash } });
    assert.equal(res.json.summary.providers.find((p) => p.id === 'api-gw').enabled, false);
    hash = res.json.hash;
    res = await request('POST', '/api/provider', { body: { action: 'enable', providerId: 'api-gw', hash } });
    assert.equal(res.json.summary.providers.find((p) => p.id === 'api-gw').enabled, true);
    hash = res.json.hash;

    res = await request('POST', '/api/provider', { body: { action: 'delete', providerId: 'api-gw', hash } });
    assert.equal(res.json.summary.providers.some((p) => p.id === 'api-gw'), false);
  });

  it('rejeita travessia codificada, barras invertidas e limita corpo grande', async () => {
    const encoded = await request('GET', '/assets/%2e%2e%2f%2e%2e%2fpackage.json', { token: null });
    assert.equal(encoded.status, 403);
    const backslash = await request('GET', '/assets/..%5Cpackage.json', { token: null });
    assert.equal(backslash.status, 403);
    const badEnc = await request('GET', '/assets/%zz', { token: null });
    assert.equal(badEnc.status, 400);
    const huge = await request('POST', '/api/provider', { body: 'x'.repeat(2 * 1024 * 1024 + 10) });
    assert.equal(huge.status, 413);
  });

  it('retorna 409 em conflito, 404 em inexistente, 400 em ação/JSON inválido', async () => {
    const state = (await request('GET', '/api/state')).json;
    fs.appendFileSync(ctx.configPath, '\n// mexido');
    let res = await request('POST', '/api/provider', { body: { action: 'delete', providerId: 'demo', hash: state.hash } });
    assert.equal(res.status, 409);
    assert.equal(res.json.error.code, 'CONFLICT');

    const fresh = (await request('GET', '/api/state')).json;
    res = await request('POST', '/api/provider', { body: { action: 'delete', providerId: 'nao-existe', hash: fresh.hash } });
    assert.equal(res.status, 404);
    res = await request('POST', '/api/provider', { body: { action: 'explodir', providerId: 'demo', hash: fresh.hash } });
    assert.equal(res.status, 400);
    res = await request('POST', '/api/provider', { body: '{quebrado' });
    assert.equal(res.status, 400);
    res = await request('POST', '/api/provider', { body: '[1,2,3]' });
    assert.equal(res.status, 400);
    res = await request('GET', '/api/nao-existe');
    assert.equal(res.status, 404);
  });

  it('lista e restaura backups via API', async () => {
    let state = (await request('GET', '/api/state')).json;
    const res = await request('POST', '/api/model', { body: { action: 'hide', providerId: 'demo', modelId: 'demo-model', hash: state.hash } });
    const backupName = res.json.result.backupPath.split(/[\\/]/).pop();
    const list = await request('GET', '/api/backups');
    assert.equal(list.status, 200);
    assert.ok(list.json.backups.some((b) => b.name === backupName));
    const restored = await request('POST', '/api/backup/restore', { body: { name: backupName, hash: res.json.hash } });
    assert.equal(restored.status, 200, restored.text);
    assert.equal(restored.json.summary.providers[0].models.find((m) => m.id === 'demo-model').disabled, false);
  });
});
