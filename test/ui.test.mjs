import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { JSDOM } from 'jsdom';
import { createStore } from '../src/store.mjs';
import { createServer } from '../src/server.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = path.join(here, 'fixtures', 'opencode.jsonc');

/**
 * Sobe um Provider Studio real em uma cópia do fixture e abre a página no JSDOM.
 * O fetch do JSDOM é ligado ao servidor HTTP de verdade, então os cliques da UI
 * exercitam front-end, API, gravação do JSONC e backups de ponta a ponta.
 */
async function boot() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'provider-studio-ui-'));
  const configPath = path.join(dir, 'opencode.jsonc');
  fs.copyFileSync(fixture, configPath);
  const store = createStore({ configPath, noReload: true, authProbe: () => null, backup: true });
  const instance = createServer(store);
  const port = await instance.listen(0, '127.0.0.1');
  const token = instance.token;
  const origin = `http://127.0.0.1:${port}`;
  const html = await (await fetch(`${origin}/?t=${token}`)).text();

  const dom = new JSDOM(html, {
    url: `${origin}/?t=${token}`,
    runScripts: 'outside-only',
    pretendToBeVisual: true,
  });
  const { window } = dom;
  window.fetch = (input, init) => fetch(new URL(String(input), origin), init);
  window.navigator.clipboard = { writeText: async () => {} };
  window.eval(fs.readFileSync(path.join(here, '..', 'public', 'app.js'), 'utf8'));

  const document = window.document;
  const wait = async (predicate, label = 'condição', timeout = 4000) => {
    const started = Date.now();
    while (!predicate()) {
      if (Date.now() - started > timeout) {
        throw new Error(`Tempo esgotado esperando: ${label}. Texto atual: ${document.body.textContent.slice(0, 500)}`);
      }
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
  };
  const settle = async () => {
    await new Promise((resolve) => setTimeout(resolve, 40));
  };
  await wait(() => document.querySelectorAll('.provider').length === 2, 'lista inicial de provedores');

  return { dom, window, document, wait, settle, store, instance, configPath, origin, token, dir };
}

let current = null;
afterEach(async () => {
  if (!current) return;
  current.dom.window.close();
  await current.instance.close().catch(() => {});
  fs.rmSync(current.dir, { recursive: true, force: true });
  current = null;
});

describe('UI: lista e filtros', () => {
  it('renderiza provedores, contadores, padrão e detalhes expandidos', async () => {
    const ctx = await boot();
    current = ctx;
    const { document } = ctx;
    assert.equal(document.getElementById('default-model').textContent, 'demo/demo-model');
    assert.equal(document.getElementById('count-all').textContent, '2');
    assert.equal(document.getElementById('count-enabled').textContent, '2');
    assert.equal(document.getElementById('count-disabled').textContent, '0');
    assert.equal(document.querySelectorAll('.provider').length, 2);

    // Clica no cabeçalho do primeiro provedor para expandir
    document.querySelector('.provider-head').click();
    await ctx.wait(() => document.querySelectorAll('.model-row').length === 2, 'modelos expandidos');
    assert.equal(document.querySelector('.provider.is-open').dataset.provider, 'demo');
    const rows = [...document.querySelectorAll('.model-row')];
    assert.match(rows[0].textContent, /demo-model/);
    assert.match(rows[0].textContent, /ctx 128k/);
    assert.match(rows[0].textContent, /out 16k/);
    assert.match(rows[1].textContent, /oculto/);
    assert.match(document.querySelector('.provider-body').textContent, /api\.demo\.example\/v1/);
    assert.match(document.querySelector('.provider-body').textContent, /DEMO_API_KEY/);
  });

  it('busca por provedor e por modelo, e filtra por status', async () => {
    const ctx = await boot();
    current = ctx;
    const { document } = ctx;
    const search = document.getElementById('search');
    search.value = 'claude';
    search.dispatchEvent(new ctx.window.Event('input'));
    assert.equal(document.querySelectorAll('.provider').length, 1);
    assert.equal(document.querySelector('.provider').dataset.provider, 'claude-demo');

    search.value = 'demo-model';
    search.dispatchEvent(new ctx.window.Event('input'));
    assert.equal(document.querySelectorAll('.provider').length, 1);
    assert.equal(document.querySelector('.provider').dataset.provider, 'demo');

    search.value = '';
    search.dispatchEvent(new ctx.window.Event('input'));
    // Desativa o demo pelo switch
    const firstSwitch = document.querySelector('.provider .switch');
    firstSwitch.click();
    await ctx.wait(() => document.querySelectorAll('.provider.is-disabled').length === 1, 'provedor desativado');
    assert.equal(document.getElementById('count-disabled').textContent, '1');
    assert.equal(document.getElementById('count-enabled').textContent, '1');

    document.querySelector('[data-filter="disabled"]').click();
    assert.equal(document.querySelectorAll('.provider').length, 1);
    assert.equal(document.querySelector('.provider').dataset.provider, 'demo');
    document.querySelector('[data-filter="enabled"]').click();
    assert.equal(document.querySelector('.provider').dataset.provider, 'claude-demo');
    document.querySelector('[data-filter="all"]').click();
    assert.equal(document.querySelectorAll('.provider').length, 2);
  });

  it('mostra estado vazio quando não há provedores', async () => {
    const ctx = await boot();
    current = ctx;
    fs.writeFileSync(ctx.configPath, '{ "model": "a/b" }\n', 'utf8');
    ctx.document.getElementById('btn-refresh').click();
    await ctx.wait(() => ctx.document.querySelector('.empty-state') !== null, 'estado vazio');
    assert.match(ctx.document.querySelector('.empty-state').textContent, /Nenhum provedor personalizado/);
    ctx.document.querySelector('.empty-state .btn-primary').click();
    await ctx.wait(() => ctx.document.querySelector('.modal') !== null, 'modal de novo provedor');
    assert.match(ctx.document.querySelector('.modal h2').textContent, /Adicionar provedor/);
  });
});

describe('UI: criar provedor e modelo', () => {
  it('adiciona provedor pelo formulário e grava no JSONC mantendo comentários', async () => {
    const ctx = await boot();
    current = ctx;
    const { document, window } = ctx;
    document.getElementById('btn-add-provider').click();
    const modal = document.querySelector('.modal');
    assert.ok(modal);
    modal.querySelector('#provider-id').value = 'ui-gw';
    modal.querySelector('#provider-name').value = 'UI Gateway';
    modal.querySelector('#provider-package').value = '@opencode/ai/providers/openai-compatible';
    modal.querySelector('#provider-base').value = 'https://ui.example/v1';
    modal.querySelector('#provider-env').value = 'UI_API_KEY';
    modal.querySelector('.btn-primary').click();
    await ctx.wait(() => document.querySelectorAll('.provider').length === 3, 'provedor criado');
    assert.equal(document.querySelector('.modal'), null);
    assert.match(document.getElementById('toasts').textContent, /Provedor “UI Gateway” adicionado/);
    const text = fs.readFileSync(ctx.configPath, 'utf8');
    assert.match(text, /"ui-gw"/);
    assert.match(text, /\/\/ Exemplo de gateway/);
    assert.match(text, /"UI_API_KEY"/);
    assert.ok(fs.readdirSync(ctx.dir).some((name) => name.endsWith('.bak')));

    // O provedor criado fica aberto para adicionar modelos
    assert.equal(document.querySelector('.provider.is-open').dataset.provider, 'ui-gw');
  });

  it('valida formulário de provedor sem gravar e mostra os erros', async () => {
    const ctx = await boot();
    current = ctx;
    const { document, window } = ctx;
    const before = fs.readFileSync(ctx.configPath, 'utf8');
    document.getElementById('btn-add-provider').click();
    const modal = document.querySelector('.modal');
    modal.querySelector('#provider-id').value = 'demo';
    modal.querySelector('#provider-name').value = '';
    modal.querySelector('#provider-base').value = 'nao-e-url';
    modal.querySelector('.btn-primary').click();
    await ctx.wait(() => !modal.querySelector('.form-error').hidden, 'erros de validação');
    const text = modal.querySelector('.form-error').textContent;
    assert.match(text, /nome/);
    assert.match(text, /URL/);
    assert.match(text, /pacote/);
    assert.match(text, /Já existe um provedor/);
    assert.equal(fs.readFileSync(ctx.configPath, 'utf8'), before);
  });

  it('adiciona, oculta e exclui modelo pela interface', async () => {
    const ctx = await boot();
    current = ctx;
    const { document } = ctx;
    document.querySelector('.provider-head').click();
    await ctx.wait(() => document.querySelector('.provider-body'), 'corpo expandido');
    // Adicionar modelo
    document.querySelector('.models-head .btn').click();
    await ctx.wait(() => document.querySelector('.modal #model-id'), 'formulário de modelo');
    const modal = document.querySelector('.modal');
    modal.querySelector('#model-id').value = 'novo-ui';
    modal.querySelector('#model-name').value = 'Novo UI';
    modal.querySelector('#model-context').value = '64000';
    modal.querySelector('#model-output').value = '8000';
    modal.querySelector('.btn-primary').click();
    await ctx.wait(() => document.querySelectorAll('.model-row').length === 3, 'modelo adicionado');
    assert.match(document.getElementById('toasts').textContent, /Modelo “novo-ui” adicionado/);
    let saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.deepEqual(saved.providers.demo.models['novo-ui'], {
      name: 'Novo UI', limit: { context: 64000, output: 8000 },
    });

    // Ocultar o modelo recém-adicionado (último botão de olho)
    const newRow = [...document.querySelectorAll('.model-row')].find((row) => row.textContent.includes('novo-ui'));
    newRow.querySelector('.model-actions button').click();
    await ctx.wait(() => [...document.querySelectorAll('.model-row')].some((row) => row.textContent.includes('novo-ui') && row.classList.contains('is-hidden-model')), 'modelo oculto');
    saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.equal(saved.providers.demo.models['novo-ui'].disabled, true);

    // Mostrar de novo pelo mesmo botão
    const hiddenRow = [...document.querySelectorAll('.model-row')].find((row) => row.textContent.includes('novo-ui'));
    hiddenRow.querySelector('.model-actions button').click();
    await ctx.wait(() => [...document.querySelectorAll('.model-row')].some((row) => row.textContent.includes('novo-ui') && !row.classList.contains('is-hidden-model')), 'modelo visível');
    saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.equal('disabled' in saved.providers.demo.models['novo-ui'], false);

    // Excluir modelo com confirmação
    const rowToDelete = [...document.querySelectorAll('.model-row')].find((row) => row.textContent.includes('novo-ui'));
    rowToDelete.querySelector('.icon-btn.danger').click();
    await ctx.wait(() => document.querySelector('.modal .btn-danger'), 'diálogo de exclusão');
    assert.match(document.querySelector('.modal h2').textContent, /Excluir o modelo/);
    document.querySelector('.modal .btn-danger').click();
    await ctx.wait(() => ![...document.querySelectorAll('.model-row')].some((row) => row.textContent.includes('novo-ui')), 'modelo excluído');
    saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.equal('novo-ui' in saved.providers.demo.models, false);
  });

  it('edita modelo preservando variantes existentes ao mudar o esforço', async () => {
    const ctx = await boot();
    current = ctx;
    fs.writeFileSync(ctx.configPath, JSON.stringify({
      providers: {
        demo: {
          name: 'Demo', package: '@opencode/ai/providers/openai-compatible', settings: { baseURL: 'https://d/v1' },
          models: { m: { name: 'M', limit: { context: 1000 }, variants: [{ id: 'high', settings: { reasoningEffort: 'high', reasoningSummary: 'auto' } }] } },
        },
      },
    }, null, 2), 'utf8');
    ctx.document.getElementById('btn-refresh').click();
    await ctx.wait(() => ctx.document.querySelectorAll('.provider').length === 1, 'recarregado');
    ctx.document.querySelector('.provider-head').click();
    const row = ctx.document.querySelector('.model-row');
    row.querySelectorAll('.icon-btn')[1].click();
    await ctx.wait(() => ctx.document.querySelector('.modal #model-context'), 'formulário de edição');
    const modal = ctx.document.querySelector('.modal');
    assert.equal(modal.querySelector('#model-id').disabled, true);
    assert.equal(modal.querySelector('#model-context').value, '1000');
    modal.querySelector('.variant-editor input').value = 'high';
    modal.querySelectorAll('.variant-editor input')[1].value = 'max';
    modal.querySelector('.btn-primary').click();
    await ctx.wait(() => ctx.document.querySelector('.modal') === null, 'salvo');
    const saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.deepEqual(saved.providers.demo.models.m.variants, [
      { id: 'high', settings: { reasoningEffort: 'max', reasoningSummary: 'auto' } },
    ]);
  });
});

describe('UI: provedor, padrão, backups e conflitos', () => {
  it('desativa e reativa provedor pelo switch e mostra nota de política ampla', async () => {
    const ctx = await boot();
    current = ctx;
    fs.writeFileSync(ctx.configPath, JSON.stringify({
      providers: { demo: { name: 'Demo', package: 'p', settings: { baseURL: 'https://d/v1' }, models: {} } },
      policies: [{ action: 'provider.use', resource: '*', effect: 'deny' }],
    }, null, 2), 'utf8');
    ctx.document.getElementById('btn-refresh').click();
    await ctx.wait(() => ctx.document.querySelector('.badge-off'), 'bloqueado');
    assert.match(ctx.document.querySelector('.provider').textContent, /Desativado \(política\)/);

    ctx.document.querySelector('.provider .switch').click();
    await ctx.wait(() => ctx.document.querySelector('.badge-on') || ctx.document.querySelector('.badge-accent'), 'ativado');
    await ctx.wait(() => ctx.document.querySelector('.provider .switch').getAttribute('aria-checked') === 'true', 'switch ligado');
    assert.match(ctx.document.getElementById('toasts').textContent, /ativado/);
  });

  it('escolhe modelo padrão pelo seletor', async () => {
    const ctx = await boot();
    current = ctx;
    ctx.document.getElementById('btn-pick-default').click();
    await ctx.wait(() => ctx.document.querySelector('#default-select'), 'seletor de padrão');
    assert.equal(ctx.document.querySelector('#default-select').value, 'demo/demo-model');
    ctx.document.querySelector('#default-select').value = 'claude-demo/claude-a';
    ctx.document.querySelector('.modal .btn-primary').click();
    await ctx.wait(() => ctx.document.getElementById('default-model').textContent === 'claude-demo/claude-a', 'padrão atualizado');
    assert.match(fs.readFileSync(ctx.configPath, 'utf8'), /"model": "claude-demo\/claude-a"/);
  });

  it('exclui provedor pedindo confirmação e avisa sobre conta/ambiente preservados', async () => {
    const ctx = await boot();
    current = ctx;
    ctx.document.querySelector('.provider .icon-btn.danger').click();
    await ctx.wait(() => ctx.document.querySelector('.modal .btn-danger'), 'confirmação');
    const text = ctx.document.querySelector('.modal').textContent;
    assert.match(text, /Excluir o provedor/);
    assert.match(text, /2 modelos/);
    assert.match(text, /não são apagadas/);
    ctx.document.querySelector('.modal .btn-danger').click();
    await ctx.wait(() => ctx.document.querySelectorAll('.provider').length === 1, 'provedor excluído');
    assert.equal(ctx.document.querySelector('.provider').dataset.provider, 'claude-demo');
    const saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.equal('demo' in saved.providers, false);
  });

  it('lista backups e restaura um estado anterior', async () => {
    const ctx = await boot();
    current = ctx;
    // faz uma alteração para gerar backup
    ctx.document.querySelector('.provider .switch').click();
    await ctx.wait(() => ctx.document.querySelectorAll('.provider.is-disabled').length === 1, 'alterado');
    ctx.document.getElementById('btn-backups').click();
    await ctx.wait(() => ctx.document.querySelectorAll('.backup-item').length === 1, 'backup listado');
    ctx.document.querySelector('.backup-item .btn').click();
    await ctx.wait(() => ctx.document.querySelector('.modal .btn-primary'), 'confirmar restauração');
    ctx.document.querySelector('.modal .btn-primary').click();
    await ctx.wait(() => ctx.document.querySelectorAll('.provider.is-disabled').length === 0, 'restaurado');
    assert.match(ctx.document.getElementById('toasts').textContent, /Backup restaurado/);
  });

  it('avisa conflito quando o arquivo muda por fora e recarrega a lista', async () => {
    const ctx = await boot();
    current = ctx;
    fs.appendFileSync(ctx.configPath, '\n// mexido por fora\n');
    fs.writeFileSync(ctx.configPath, fs.readFileSync(ctx.configPath, 'utf8').replace('Demo Gateway', 'Mudou Por Fora'), 'utf8');
    ctx.document.querySelector('.provider .switch').click();
    await ctx.wait(() => /O arquivo mudou/.test(ctx.document.getElementById('toasts').textContent), 'aviso de conflito');
    await ctx.wait(() => ctx.document.querySelector('.provider-title').textContent === 'Mudou Por Fora', 'lista atualizada');
    const saved = JSON.parse(stripJsonc(fs.readFileSync(ctx.configPath, 'utf8')));
    assert.equal(saved.providers.demo.name, 'Mudou Por Fora');
    assert.equal('policies' in saved && saved.policies.some((r) => r.resource === 'demo'), false);
  });

  it('fecha modais com Esc e pelo botão Cancelar', async () => {
    const ctx = await boot();
    current = ctx;
    ctx.document.getElementById('btn-add-provider').click();
    assert.ok(ctx.document.querySelector('.modal'));
    ctx.document.dispatchEvent(new ctx.window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    assert.equal(ctx.document.querySelector('.modal'), null);
    ctx.document.getElementById('btn-add-provider').click();
    ctx.document.querySelector('.modal .modal-foot .btn').click();
    assert.equal(ctx.document.querySelector('.modal'), null);
  });
});

function stripJsonc(text) {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:"'])\/\/.*$/gm, '$1')
    .replace(/,\s*([}\]])/g, '$1');
}
