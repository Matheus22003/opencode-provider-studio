(() => {
  'use strict';

  const TOKEN = document.querySelector('meta[name="provider-studio-token"]').content;
  const CONFIG_PATH = document.querySelector('meta[name="provider-studio-config"]').content;

  const MODEL_TYPES = ['chat', 'decision', 'image', 'video', 'realtime', 'embedding', 'transcription'];
  const MODEL_TYPE_LABELS = {
    chat: 'chat (aparece para sessões)',
    decision: 'decision',
    image: 'image',
    video: 'video',
    realtime: 'realtime (voz em tempo real)',
    embedding: 'embedding',
    transcription: 'transcription (áudio para texto)',
  };
  const KNOWN_PACKAGES = [
    '@opencode/ai/providers/openai-compatible',
    '@opencode/ai/providers/anthropic-compatible',
    '@opencode/ai/providers/openai-compatible/responses',
    '@opencode/ai/providers/openai',
    '@opencode/ai/providers/anthropic',
    '@opencode/ai/providers/google',
  ];
  const MODEL_PREVIEW = 12;

  const ICONS = {
    chevron: 'M7 4l6 6-6 6',
    edit: 'M4 16l.9-3.6L13 4.3a1.2 1.2 0 0 1 1.7 0l1 1a1.2 1.2 0 0 1 0 1.7L7.6 15.1 4 16zM11.8 5.5l2.7 2.7',
    trash: 'M4 6h12M8 6V4h4v2M5.5 6l.7 10h7.6l.7-10M8.3 9v4M11.7 9v4',
    eye: 'M2 10s3-5 8-5 8 5 8 5-3 5-8 5-8-5-8-5z',
    eyeOff: 'M3 3l14 14M8.5 5.2A7.8 7.8 0 0 1 10 5c5 0 8 5 8 5a13 13 0 0 1-2.3 2.9M5.2 6.5A13 13 0 0 0 2 10s3 5 8 5c1 0 1.9-.2 2.7-.5',
    plus: 'M10 4v12M4 10h12',
    close: 'M5 5l10 10M15 5L5 15',
    check: 'M4 10.5l4 4 8-9',
    alert: 'M10 3l8 14H2L10 3zM10 8v4M10 14.5v.2',
    info: 'M10 2.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15zM10 9v4.5M10 6.3v.2',
    backup: 'M4 4h10v13H6a2 2 0 0 1-2-2V4zM4 13a2 2 0 0 1 2-2h8M8 4v4l2-1 2 1V4',
    reload: 'M15.5 7.5A6 6 0 1 0 16 12M15.5 3.5v4h-4',
    refresh: 'M4 10a6 6 0 0 1 10.2-4.2M16 10a6 6 0 0 1-10.2 4.2M14 3v3.2h-3.2M6 17v-3.2h3.2',
    search: 'M9 3.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM13.2 13.2L17 17',
    star: 'M10 2.8l2.2 4.5 5 .7-3.6 3.5.8 5-4.4-2.3-4.4 2.3.8-5L2.8 8l5-.7L10 2.8z',
  };

  function svg(path, size = 16, extra = '') {
    return `<svg viewBox="0 0 20 20" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" ${extra}><path d="${path}"/></svg>`;
  }

  function h(tag, attrs, ...children) {
    const node = document.createElement(tag);
    if (attrs) {
      for (const [key, value] of Object.entries(attrs)) {
        if (value === null || value === undefined || value === false) continue;
        if (key === 'class') node.className = value;
        else if (key === 'text') node.textContent = value;
        else if (key === 'html') node.innerHTML = value;
        else if (key === 'dataset') Object.assign(node.dataset, value);
        else if (key.startsWith('on') && typeof value === 'function') node.addEventListener(key.slice(2), value);
        else if (value === true) node.setAttribute(key, '');
        else node.setAttribute(key, String(value));
      }
    }
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  /* ---------------- state ---------------- */

  const state = {
    data: null,
    filter: 'all',
    search: '',
    open: new Set(),
    showAll: new Set(),
    loaded: false,
  };

  function providers() { return state.data ? state.data.summary.providers : []; }

  function applySnapshot(data, message) {
    state.data = data;
    state.loaded = true;
    document.getElementById('config-path').textContent = data.path;
    document.getElementById('meta-source').textContent = data.exists
      ? 'Lido do arquivo. Cada gravação cria backup e recarrega o OpenCode.'
      : 'O arquivo ainda não existe — ele será criado na primeira gravação.';
    document.getElementById('error-banner').hidden = true;
    const ids = new Set(providers().map((p) => p.id));
    for (const id of [...state.open]) if (!ids.has(id)) state.open.delete(id);
    for (const id of [...state.showAll]) if (!ids.has(id)) state.showAll.delete(id);

    const defaultNode = document.getElementById('default-model');
    const def = data.summary.defaultModel;
    defaultNode.textContent = def || 'Nenhum modelo padrão definido';
    defaultNode.classList.toggle('empty', !def);
    document.getElementById('btn-pick-default').disabled = false;

    renderProviders();

    if (message) {
      const lines = [];
      if (message.backupPath) lines.push(`Backup criado: ${message.backupPath.split(/[\\/]/).pop()}`);
      if (message.notes && message.notes.length) lines.push(...message.notes);
      const reload = message.reload || data.result?.reload;
      if (reload && !reload.ok && !reload.skipped) {
        toast('error', 'Gravado, mas a recarga falhou', `${message.title}\nArquivo salvo. Rode "opencode reload" no terminal ou use o botão Recarregar OpenCode.\n${reload.message || ''}`.trim(), 14000);
      } else {
        toast('success', message.title, lines.join('\n'), 5000);
      }
    }
  }

  async function api(method, path, body) {
    const headers = { 'X-Provider-Studio-Token': TOKEN };
    const init = { method, headers };
    if (body !== undefined) {
      headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(body);
    }
    let response;
    try {
      response = await fetch(path, init);
    } catch {
      return { ok: false, error: { code: 'NETWORK', message: 'Não foi possível falar com o servidor local do Provider Studio. Ele ainda está aberto no terminal?' } };
    }
    let payload = null;
    try { payload = await response.json(); } catch { payload = null; }
    if (!response.ok || !payload || payload.ok !== true) {
      return { ok: false, status: response.status, error: (payload && payload.error) || { code: 'HTTP_' + response.status, message: `Erro HTTP ${response.status}.` } };
    }
    return payload;
  }

  async function loadState() {
    const data = await api('GET', '/api/state');
    if (!data.ok) {
      showLoadError(data.error);
      return false;
    }
    applySnapshot(data);
    return true;
  }

  function showLoadError(error) {
    state.loaded = false;
    document.getElementById('error-banner').hidden = false;
    document.getElementById('error-text').textContent = error.message || String(error);
    document.getElementById('meta-source').textContent = 'Falha ao ler a configuração.';
  }

  /**
   * Executa uma mutação. Em sucesso, atualiza a tela e mostra o toast.
   * Retorna { ok, conflict } para o formulário decidir se fecha ou mostra erro.
   */
  async function runAction(path, body, successTitle) {
    const data = await api('POST', path, { ...body, hash: state.data ? state.data.hash : '' });
    if (!data.ok) {
      if (data.error.code === 'CONFLICT') {
        await loadState();
        toast('error', 'O arquivo mudou enquanto você editava', data.error.message, 10000);
        return { ok: false, conflict: true, error: data.error };
      }
      return { ok: false, conflict: false, error: data.error };
    }
    const result = data.result || {};
    applySnapshot(data, {
      title: successTitle,
      backupPath: result.backupPath,
      notes: result.notes,
      reload: result.reload,
    });
    return { ok: true, data };
  }

  function errorText(error) {
    if (!error) return 'Erro desconhecido.';
    const errors = error.details && Array.isArray(error.details.errors) ? error.details.errors : null;
    if (errors && errors.length) return errors.map((e) => `• ${e}`).join('\n');
    return error.message || 'Erro desconhecido.';
  }

  /* ---------------- toasts ---------------- */

  function toast(kind, title, message, duration = kind === 'error' ? 10000 : 4500) {
    const host = document.getElementById('toasts');
    const iconName = kind === 'success' ? 'check' : kind === 'error' ? 'alert' : 'info';
    const node = h('div', { class: `toast toast-${kind}`, role: kind === 'error' ? 'alert' : 'status' },
      h('span', { class: 'toast-icon', html: svg(ICONS[iconName]) }),
      h('div', { class: 'toast-body' },
        h('div', { class: 'toast-title', text: title }),
        message ? h('div', { class: 'toast-msg', text: message }) : null,
      ),
      h('button', { class: 'toast-close', type: 'button', 'aria-label': 'Fechar aviso', text: '×', onclick: () => node.remove() }),
    );
    host.append(node);
    if (duration > 0) {
      setTimeout(() => { if (node.isConnected) node.remove(); }, duration);
    }
    while (host.children.length > 5) host.firstElementChild.remove();
  }

  /* ---------------- formatting ---------------- */

  function fmtTokens(value) {
    if (value === null || value === undefined) return '';
    if (value >= 1000000) return `${(value / 1000000).toLocaleString('pt-BR', { maximumFractionDigits: 1 })}M`;
    if (value >= 1000) return `${(value / 1000).toLocaleString('pt-BR', { maximumFractionDigits: 1 })}k`;
    return String(value);
  }

  function fmtBytes(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }

  function fmtDate(iso) {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return iso;
    return date.toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' });
  }

  /* ---------------- render: providers ---------------- */

  function visibleProviders() {
    const q = state.search.trim().toLowerCase();
    return providers().filter((provider) => {
      if (state.filter === 'enabled' && !provider.enabled) return false;
      if (state.filter === 'disabled' && provider.enabled) return false;
      if (!q) return true;
      if (provider.id.toLowerCase().includes(q)) return true;
      if (provider.name.toLowerCase().includes(q)) return true;
      if (provider.baseURL.toLowerCase().includes(q)) return true;
      if (provider.package.toLowerCase().includes(q)) return true;
      if (provider.env.some((name) => name.toLowerCase().includes(q))) return true;
      return provider.models.some((model) => model.id.toLowerCase().includes(q) || model.name.toLowerCase().includes(q));
    });
  }

  function renderProviders() {
    const all = providers();
    document.getElementById('count-all').textContent = String(all.length);
    document.getElementById('count-enabled').textContent = String(all.filter((p) => p.enabled).length);
    document.getElementById('count-disabled').textContent = String(all.filter((p) => !p.enabled).length);

    const host = document.getElementById('providers');
    host.replaceChildren();

    if (!all.length) {
      host.append(h('div', { class: 'empty-state' },
        h('h2', { text: 'Nenhum provedor personalizado ainda' }),
        h('p', { text: 'Adicione um provedor com nome, URL e modelos — ou conecte um provedor do catálogo pelo /connect do OpenCode. Esta página também passa a listar os provedores que você adicionar aqui.' }),
        h('button', { class: 'btn btn-primary', type: 'button', onclick: () => openProviderForm(null) },
          h('span', { html: svg(ICONS.plus) }), 'Adicionar provedor'),
      ));
      return;
    }

    const list = visibleProviders();
    if (!list.length) {
      host.append(h('div', { class: 'empty-state' },
        h('h2', { text: 'Nenhum provedor combina com esse filtro' }),
        h('p', { text: state.search ? `Nada encontrado para “${state.search}”.` : 'Escolha outro filtro acima.' }),
      ));
      return;
    }
    for (const provider of list) host.append(providerCard(provider));
  }

  function providerCard(provider) {
    const isOpen = state.open.has(provider.id);
    const badgeNodes = [];
    if (provider.enabled) {
      badgeNodes.push(h('span', { class: 'badge badge-on' }, 'Ativo'));
    } else if (provider.deniedBy === 'policy') {
      badgeNodes.push(h('span', { class: 'badge badge-off', title: `Bloqueado por política ampla: provider.use → ${provider.policyResource}` }, 'Desativado (política)'));
    } else {
      badgeNodes.push(h('span', { class: 'badge badge-off' }, 'Desativado'));
    }
    if (provider.catalog) {
      badgeNodes.push(h('span', { class: 'badge badge-accent', title: 'Sem package/baseURL próprios; usa o catálogo embutido do OpenCode' }, 'Catálogo embutido'));
    }
    if (provider.hasOwnPolicy && provider.enabled) {
      badgeNodes.push(h('span', { class: 'badge badge-neutral', title: 'Há uma regra provider.use explícita para este provedor' }, 'Política própria'));
    }

    const packageShort = provider.package
      ? provider.package
          .replace('@opencode/ai/providers/', '')
          .replace('openai-compatible/responses', 'openai (Responses)')
          .replace('anthropic-compatible', 'anthropic (Messages)')
      : '';
    const sub = [];
    if (packageShort) sub.push(h('span', { class: 'badge badge-neutral', title: provider.package, text: packageShort }));
    if (provider.baseURL) sub.push(h('span', { class: 'provider-url', text: provider.baseURL }));
    else if (provider.catalog) sub.push(h('span', { class: 'provider-url', text: 'URL do catálogo do OpenCode' }));
    const visibleModels = provider.models.filter((m) => !m.disabled).length;
    sub.push(h('span', null, provider.models.length === 1 ? '1 modelo' : `${provider.models.length} modelos`, visibleModels !== provider.models.length ? ` (${provider.models.length - visibleModels} oculto${provider.models.length - visibleModels === 1 ? '' : 's'})` : ''));
    if (provider.env.length) sub.push(h('span', { title: 'Variáveis de ambiente de credencial (env)' }, provider.env.join(', ')));
    else sub.push(h('span', { class: 'badge badge-amber', title: 'Sem env declarado — a credencial deve vir do /connect' }, 'sem env'));
    if (provider.accounts && provider.accounts.length) sub.push(h('span', null, `${provider.accounts.length} conta${provider.accounts.length === 1 ? '' : 's'} no /connect`));

    const switchBtn = h('button', {
      class: 'switch',
      type: 'button',
      role: 'switch',
      'aria-checked': String(provider.enabled),
      'aria-label': provider.enabled ? `Desativar provedor ${provider.name}` : `Ativar provedor ${provider.name}`,
      title: provider.enabled ? 'Desativar provedor' : 'Ativar provedor',
      onclick: (event) => {
        event.stopPropagation();
        switchBtn.disabled = true;
        toggleProvider(provider).finally(() => { switchBtn.disabled = false; });
      },
    });

    const head = h('div', {
      class: 'provider-head',
      onclick: () => toggleOpenProvider(provider.id),
    },
      h('span', { class: 'chev', html: svg(ICONS.chevron) }),
      h('div', { class: 'provider-main' },
        h('div', { class: 'provider-line' },
          h('span', { class: 'provider-title', text: provider.name }),
          h('span', { class: 'provider-id', text: provider.id }),
          ...badgeNodes,
        ),
        h('div', { class: 'provider-sub' }, ...sub),
      ),
      h('div', { class: 'provider-actions' },
        switchBtn,
        iconButton('edit', 'Editar provedor', () => openProviderForm(provider)),
        iconButton('trash', 'Excluir provedor', () => confirmDeleteProvider(provider), true),
      ),
    );

    const card = h('article', {
      class: `provider${isOpen ? ' is-open' : ''}${provider.enabled ? '' : ' is-disabled'}`,
      dataset: { provider: provider.id },
    }, head);
    if (isOpen) card.append(providerBody(provider));
    return card;
  }

  function iconButton(iconName, title, onClick, danger = false, extraClass = '') {
    return h('button', {
      class: `icon-btn${danger ? ' danger' : ''}${extraClass ? ' ' + extraClass : ''}`,
      type: 'button',
      title,
      'aria-label': title,
      html: svg(ICONS[iconName]),
      onclick: (event) => { event.stopPropagation(); onClick(event); },
    });
  }

  function providerBody(provider) {
    const body = h('div', { class: 'provider-body' });

    if (!provider.enabled && provider.deniedBy === 'policy') {
      body.append(h('p', { class: 'provider-note' },
        `Bloqueado por uma política ampla (provider.use → ${provider.policyResource}). Ao ligar o provedor, o Provider Studio acrescenta uma exceção "allow" para ele no fim da lista de políticas.`));
    }

    const kv = [];
    kv.push([provider.catalog ? 'Pacote' : 'Pacote', provider.package || (provider.catalog ? '— (catálogo embutido)' : '—')]);
    kv.push(['URL base', provider.baseURL || (provider.catalog ? '— (do catálogo)' : '—')]);
    kv.push(['env', provider.env.length ? provider.env.join(', ') : '—']);
    const accountLabel = provider.accounts === null || provider.accounts === undefined
      ? '(não consultado)'
      : provider.accounts.length
        ? provider.accounts.map((a) => a.type === 'env' ? `env:${a.variable}` : `${a.label || a.method || 'conta'}`).join(', ')
        : '—';
    kv.push(['Conexões no /connect', accountLabel]);
    const extraHeaders = Object.keys(provider.headers || {});
    kv.push([`Cabeçalhos HTTP extras (${extraHeaders.length})`, extraHeaders.length ? extraHeaders.join(', ') : '—']);
    kv.push(['Corpo extra', provider.body && Object.keys(provider.body).length ? Object.keys(provider.body).join(', ') : '—']);

    const grid = h('div', { class: 'provider-grid' });
    for (const [label, value] of kv) {
      grid.append(h('div', null,
        h('div', { class: 'kv-label', text: label }),
        h('div', { class: `kv-value${value === '—' ? ' muted' : ''}`, text: value }),
      ));
    }
    body.append(grid);

    const models = provider.models;
    const hiddenCount = models.filter((m) => m.disabled).length;
    const showAll = state.showAll.has(provider.id) || models.length <= MODEL_PREVIEW;
    const shown = showAll ? models : models.slice(0, MODEL_PREVIEW);

    body.append(h('div', { class: 'models-head' },
      h('div', { class: 'models-title' }, `Modelos (${models.length})`, hiddenCount ? ` · ${hiddenCount} oculto${hiddenCount === 1 ? '' : 's'}` : ''),
      h('button', { class: 'btn btn-small', type: 'button', onclick: () => openModelForm(provider, null) },
        h('span', { html: svg(ICONS.plus) }), 'Adicionar modelo'),
    ));

    if (!models.length) {
      body.append(h('div', { class: 'models-empty', text: 'Nenhum modelo em providers.' + provider.id + '.models. Use “Adicionar modelo”.' }));
    } else {
      const list = h('div', { class: 'models' });
      for (const model of shown) list.append(modelRow(provider, model));
      body.append(list);
      if (!showAll) {
        body.append(h('button', {
          class: 'link-btn models-toggle',
          type: 'button',
          text: `Mostrar todos os ${models.length} modelos (+${models.length - shown.length})`,
          onclick: (event) => {
            event.stopPropagation();
            state.showAll.add(provider.id);
            renderProviders();
          },
        }));
      }
    }
    return body;
  }

  function modelRow(provider, model) {
    const tags = [];
    if (model.name && model.name !== model.id) tags.push(h('span', { class: 'model-tag', text: model.name }));
    if (model.type && model.type !== 'chat') tags.push(h('span', { class: 'model-tag', text: model.type }));
    if (model.modelID && model.modelID !== model.id) tags.push(h('span', { class: 'model-tag', title: 'ID enviado ao provedor (modelID)', text: `→ ${model.modelID}` }));
    if (model.context) tags.push(h('span', { class: 'model-tag', title: 'Limite de contexto', text: `ctx ${fmtTokens(model.context)}` }));
    if (model.output) tags.push(h('span', { class: 'model-tag', title: 'Saída máxima', text: `out ${fmtTokens(model.output)}` }));
    if (model.tools === true) tags.push(h('span', { class: 'model-tag', title: 'capabilities.tools = true', text: 'ferramentas' }));
    if (model.tools === false) tags.push(h('span', { class: 'model-tag', title: 'capabilities.tools = false', text: 'sem ferramentas' }));
    if (model.variants.length) {
      tags.push(h('span', {
        class: 'model-tag',
        title: model.variants.map((v) => v.effort ? `${v.id} → reasoningEffort=${v.effort}` : v.id).join('\n'),
        text: `${model.variants.length} variante${model.variants.length === 1 ? '' : 's'}`,
      }));
    }

    return h('div', { class: `model-row${model.disabled ? ' is-hidden-model' : ''}` },
      h('div', { class: 'model-main' },
        h('div', { class: 'model-name' },
          model.id,
          model.disabled ? h('span', { class: 'badge badge-amber', title: '"disabled": true — não aparece na seleção de modelos' }, 'oculto') : null,
        ),
        tags.length ? h('div', { class: 'model-tags' }, tags) : null,
      ),
      h('div', { class: 'model-actions' },
        iconButton(model.disabled ? 'eye' : 'eyeOff', model.disabled ? 'Mostrar modelo (remover disabled)' : 'Ocultar modelo (disabled: true)', () => toggleModelHidden(provider, model)),
        iconButton('edit', 'Editar modelo', () => openModelForm(provider, model)),
        iconButton('trash', 'Excluir modelo', () => confirmDeleteModel(provider, model), true),
      ),
    );
  }

  function toggleOpenProvider(id) {
    if (state.open.has(id)) state.open.delete(id);
    else state.open.add(id);
    renderProviders();
  }

  /* ---------------- operations ---------------- */

  async function toggleProvider(provider) {
    const action = provider.enabled ? 'disable' : 'enable';
    const title = provider.enabled ? `Provedor “${provider.name}” desativado` : `Provedor “${provider.name}” ativado`;
    const result = await runAction('/api/provider', { action, providerId: provider.id }, title);
    if (!result.ok && !result.conflict) toast('error', 'Não foi possível alterar o provedor', errorText(result.error));
  }

  async function toggleModelHidden(provider, model) {
    const action = model.disabled ? 'show' : 'hide';
    const title = model.disabled ? `Modelo “${model.id}” voltou a aparecer` : `Modelo “${model.id}” ocultado`;
    const result = await runAction('/api/model', { action, providerId: provider.id, modelId: model.id }, title);
    if (!result.ok && !result.conflict) toast('error', 'Não foi possível alterar o modelo', errorText(result.error));
  }

  /* ---------------- modals ---------------- */

  let activeModal = null;

  function closeModal() {
    if (!activeModal || activeModal.busy) return;
    const { overlay, trigger } = activeModal;
    activeModal = null;
    overlay.remove();
    document.removeEventListener('keydown', onModalKeydown);
    if (trigger && document.contains(trigger)) {
      try { trigger.focus(); } catch { /* ignora */ }
    }
  }

  function onModalKeydown(event) {
    if (event.key === 'Escape' && activeModal && !activeModal.busy) {
      event.preventDefault();
      closeModal();
    }
  }

  function openModal({ title, subtitle = '', wide = false, content, actions = [], dismissible = true, onMount = null }) {
    if (activeModal) {
      activeModal.overlay.remove();
      activeModal = null;
      document.removeEventListener('keydown', onModalKeydown);
    }
    const trigger = document.activeElement;
    const overlay = h('div', {
      class: 'modal-overlay',
      onmousedown: (event) => { if (event.target === overlay && dismissible) closeModal(); },
    });
    const modal = h('div', { class: `modal${wide ? ' modal-wide' : ''}`, role: 'dialog', 'aria-modal': 'true', 'aria-label': title });
    const head = h('div', { class: 'modal-head' },
      h('div', null,
        h('h2', { text: title }),
        subtitle ? h('p', { text: subtitle }) : null,
      ),
      dismissible ? h('button', {
        class: 'icon-btn', type: 'button', 'aria-label': 'Fechar', title: 'Fechar (Esc)',
        html: svg(ICONS.close), onclick: () => closeModal(),
      }) : null,
    );
    const body = h('div', { class: 'modal-body' });
    for (const node of [].concat(content).filter(Boolean)) body.append(node);
    const footer = h('div', { class: 'modal-foot' });
    for (const button of actions) footer.append(button);
    modal.append(head, body, footer);
    overlay.append(modal);
    document.getElementById('modal-root').append(overlay);

    activeModal = {
      overlay,
      trigger,
      busy: false,
      dismissible,
      close: closeModal,
      setBusy(busy) {
        if (activeModal && activeModal.overlay === overlay) activeModal.busy = busy;
        for (const button of footer.querySelectorAll('button')) button.disabled = busy;
      },
      setContent(node) { body.replaceChildren(node); },
      setFooter(buttons) { footer.replaceChildren(...buttons); },
    };
    document.addEventListener('keydown', onModalKeydown);
    if (onMount) onMount(modal, body, footer);
    return activeModal;
  }

  function formField(label, control, { required = false, hint = null } = {}) {
    if (!control.id) control.id = 'f' + Math.random().toString(36).slice(2, 9);
    const wrap = h('div', { class: 'form-field' },
      h('label', { for: control.id }, label, required ? h('span', { class: 'req', text: ' *' }) : null),
      control,
    );
    if (hint) wrap.append(h('p', { class: 'form-hint', text: hint }));
    return wrap;
  }

  function makeInput(value, attrs = {}) {
    return h('input', {
      class: `input${attrs.mono ? ' mono' : ''}`,
      type: 'text',
      value: value ?? '',
      autocomplete: 'off',
      spellcheck: 'false',
      ...attrs,
    });
  }

  function makeSelect(options, value, attrs = {}) {
    const select = h('select', { class: 'select', ...attrs });
    for (const option of options) {
      const [optValue, label] = Array.isArray(option) ? option : [option, option];
      select.append(h('option', { value: optValue, text: label, selected: String(optValue) === String(value) }));
    }
    return select;
  }

  function makeErrorBox() {
    return h('div', { class: 'form-error', hidden: true });
  }

  function showFormError(box, error) {
    box.textContent = errorText(error);
    box.hidden = false;
    if (typeof box.scrollIntoView === 'function') box.scrollIntoView({ block: 'nearest' });
  }

  /* ---- provider form ---- */

  function openProviderForm(provider) {
    const editing = Boolean(provider);
    const current = provider || { id: '', name: '', package: '', baseURL: '', env: [], catalog: false, headers: {}, body: {} };

    const idInput = makeInput(current.id, { id: 'provider-id', class: 'input mono', placeholder: 'ex.: meugateway', disabled: editing, maxlength: '80' });
    const nameInput = makeInput(current.name, { id: 'provider-name', class: 'input', placeholder: 'ex.: Meu Gateway', maxlength: '120' });
    const datalist = h('datalist', { id: 'package-options' }, KNOWN_PACKAGES.map((pkg) => h('option', { value: pkg })));
    const packageInput = makeInput(current.package, { id: 'provider-package', class: 'input mono', placeholder: 'ex.: @opencode/ai/providers/openai-compatible', list: 'package-options', maxlength: '300' });
    const baseInput = makeInput(current.baseURL, { id: 'provider-base', class: 'input mono', placeholder: 'ex.: https://api.exemplo.com/v1', maxlength: '500' });
    const envInput = makeInput((current.env || []).join(', '), { id: 'provider-env', class: 'input mono', placeholder: 'ex.: MINHA_CHAVE_API', maxlength: '500' });

    const catalogCheck = h('input', { type: 'checkbox', id: 'provider-catalog', checked: Boolean(current.catalog), disabled: editing && !current.catalog });
    const catalogRow = h('label', { class: `check-row${editing && !current.catalog ? ' is-locked' : ''}`, for: 'provider-catalog', title: editing && !current.catalog ? 'Um provedor personalizado (com pacote/URL) não pode virar provedor do catálogo.' : '' },
      catalogCheck,
      h('span', null,
        'Usar um provedor do catálogo embutido do OpenCode (sem pacote nem URL próprios)',
        h('small', { text: 'Marque quando o OpenCode já conhece o provedor e você só quer ajustar nome, env ou parâmetros.' }),
      ),
    );

    const packageField = formField('Pacote do provedor', packageInput, {
      required: true,
      hint: 'Quem fala com a API do gateway. openai-compatible = Chat Completions; anthropic-compatible = Messages; openai-compatible/responses = Responses.',
    });
    const baseField = formField('URL base (settings.baseURL)', baseInput, {
      required: true,
      hint: 'Normalmente termina em /v1. O pacote acrescenta o caminho da API (ex.: /chat/completions ou /messages).',
    });
    packageField.append(datalist);

    const syncCatalog = () => {
      const on = catalogCheck.checked;
      packageField.style.display = on ? 'none' : '';
      baseField.style.display = on ? 'none' : '';
    };
    catalogCheck.addEventListener('change', syncCatalog);

    const headersBox = h('div', { class: 'variant-editor' });
    const headerRows = [];
    function addHeaderRow(key = '', value = '') {
      const keyInput = makeInput(key, { placeholder: 'Cabeçalho, ex.: X-Tenant', mono: true });
      const valueInput = makeInput(value, { placeholder: 'Valor, ex.: {env:MEU_TOKEN}', mono: true });
      const row = h('div', { class: 'variant-row' }, keyInput, valueInput);
      const entry = { row, keyInput, valueInput };
      headerRows.push(entry);
      row.append(h('button', {
        class: 'icon-btn danger', type: 'button', title: 'Remover cabeçalho', 'aria-label': 'Remover cabeçalho',
        html: svg(ICONS.trash),
        onclick: () => {
          const index = headerRows.indexOf(entry);
          if (index >= 0) headerRows.splice(index, 1);
          row.remove();
        },
      }));
      headersBox.append(row);
    }
    for (const [key, value] of Object.entries(current.headers || {})) addHeaderRow(key, typeof value === 'string' ? value : String(value));
    const addHeaderBtn = h('button', { class: 'link-btn', type: 'button', text: '+ Adicionar cabeçalho', onclick: () => addHeaderRow() });

    const bodyInput = h('textarea', {
      class: 'textarea mono', id: 'provider-body', rows: '3', spellcheck: 'false',
      placeholder: '{ }',
    });
    if (current.body && Object.keys(current.body).length) bodyInput.value = JSON.stringify(current.body, null, 2);
    const bodyField = formField('Campos extras do corpo (body), em JSON', bodyInput, {
      hint: 'Mesclados em todas as requisições deste provedor. Deixe em branco para não usar. Ex.: { "store": false }.',
    });

    const errorBox = makeErrorBox();
    let submitBtn;
    let cancelBtn;

    async function submit() {
      let bodyJson = {};
      const rawBody = bodyInput.value.trim();
      if (rawBody) {
        try {
          const parsed = JSON.parse(rawBody);
          if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
            showFormError(errorBox, { message: 'O corpo extra deve ser um objeto JSON.' });
            return;
          }
          bodyJson = parsed;
        } catch (error) {
          showFormError(errorBox, { message: 'JSON inválido no corpo extra: ' + String(error.message || error) });
          return;
        }
      }
      const headers = {};
      for (const { keyInput, valueInput } of headerRows) {
        const key = keyInput.value.trim();
        const value = valueInput.value.trim();
        if (!key && !value) continue;
        headers[key] = value;
      }
      const input = {
        id: idInput.value.trim(),
        name: nameInput.value.trim(),
        catalog: catalogCheck.checked,
        package: catalogCheck.checked ? '' : packageInput.value.trim(),
        baseURL: catalogCheck.checked ? '' : baseInput.value.trim(),
        env: envInput.value.split(/[\s,;]+/).map((s) => s.trim()).filter(Boolean),
        headers,
        body: bodyJson,
      };
      if (activeModal) activeModal.setBusy(true);
      submitBtn.replaceChildren(h('span', { class: 'spin' }), 'Salvando…');
      const result = await runAction('/api/provider', { action: editing ? 'update' : 'create', providerId: editing ? provider.id : input.id, input },
        editing ? `Provedor “${input.name || provider.id}” salvo` : `Provedor “${input.name || input.id}” adicionado`);
      if (activeModal) activeModal.setBusy(false);
      submitBtn.textContent = editing ? 'Salvar alterações' : 'Adicionar provedor';
      if (result.ok) {
        if (!editing) {
          state.open.add(input.id);
          renderProviders();
        }
        closeModal();
        return;
      }
      if (!result.conflict) showFormError(errorBox, result.error);
    }

    cancelBtn = h('button', { class: 'btn', type: 'button', text: 'Cancelar', onclick: () => closeModal() });
    submitBtn = h('button', {
      class: 'btn btn-primary', type: 'button', text: editing ? 'Salvar alterações' : 'Adicionar provedor',
      onclick: submit,
    });

    openModal({
      title: editing ? `Editar provedor “${provider.name}”` : 'Adicionar provedor',
      subtitle: editing ? `Alterando providers.${provider.id} no arquivo` : 'Cria um bloco novo em providers do opencode.jsonc',
      wide: true,
      content: [
        h('div', { class: 'form-row' },
          formField('ID do provedor', idInput, {
            required: true,
            hint: editing ? 'O ID é a chave usada em modelos e políticas e não pode mudar.' : 'Sem espaços, / ou #. Vira o prefixo dos modelos: id/modelo.',
          }),
          formField('Nome de exibição', nameInput, { required: true }),
        ),
        catalogRow,
        h('div', { class: 'form-row' }, packageField, baseField),
        formField('Variáveis de ambiente de credencial (env)', envInput, {
          hint: 'Nomes das variáveis, separados por vírgula. O valor da chave fica no /connect do OpenCode ou no ambiente do servidor — não no arquivo.',
        }),
        h('div', { class: 'form-field' },
          h('span', { class: 'form-label', text: 'Cabeçalhos HTTP extras (headers)' }),
          headersBox,
          addHeaderBtn,
          h('p', { class: 'form-hint', text: 'Opcional. Enviados em toda requisição do provedor; use {env:VARIAVEL} para não escrever segredos no arquivo.' }),
        ),
        bodyField,
        errorBox,
      ],
      actions: [cancelBtn, submitBtn],
      onMount: (node) => {
        syncCatalog();
        for (const field of [idInput, nameInput, packageInput, baseInput, envInput]) {
          field.addEventListener('keydown', (event) => {
            if (event.key === 'Enter') { event.preventDefault(); submit(); }
          });
        }
        if (!editing) idInput.focus();
        else nameInput.focus();
      },
    });
  }

  /* ---- model form ---- */

  function openModelForm(provider, model) {
    const editing = Boolean(model);
    const current = model || { id: '', name: '', type: 'chat', modelID: '', context: null, output: null, tools: null, variants: [] };

    const idInput = makeInput(current.id, { id: 'model-id', class: 'input mono', placeholder: 'ex.: gpt-6.1-sol', disabled: editing, maxlength: '160' });
    const nameInput = makeInput(current.name, { id: 'model-name', class: 'input', placeholder: 'ex.: GPT-6.1 Sol', maxlength: '120' });
    const modelIdInput = makeInput(current.modelID, { id: 'model-modelid', class: 'input mono', placeholder: 'ex.: gpt-6.1-sol-2026-01', maxlength: '200' });
    const typeSelect = makeSelect(
      MODEL_TYPES.map((type) => [type, MODEL_TYPE_LABELS[type] || type]),
      current.type || 'chat',
      { id: 'model-type' },
    );
    const contextInput = makeInput(current.context ?? '', { id: 'model-context', class: 'input mono', placeholder: 'ex.: 200000', inputmode: 'numeric' });
    const outputInput = makeInput(current.output ?? '', { id: 'model-output', class: 'input mono', placeholder: 'ex.: 32000', inputmode: 'numeric' });
    const toolsSelect = makeSelect([
      ['default', 'Padrão do pacote / catálogo'],
      ['true', 'Sim — habilitar ferramentas (tools: true)'],
      ['false', 'Não — desabilitar ferramentas (tools: false)'],
    ], current.tools === null || current.tools === undefined ? 'default' : String(current.tools), { id: 'model-tools' });

    const variantsBox = h('div', { class: 'variant-editor' });
    const variantRows = [];
    function addVariantRow(variant = { id: '', effort: '' }) {
      const idField = makeInput(variant.id || '', { placeholder: 'ID da variante (ex.: high)', mono: true });
      const effortField = makeInput(variant.effort || '', { placeholder: 'reasoningEffort (ex.: high)', mono: true });
      const row = h('div', { class: 'variant-row' }, idField, effortField);
      const entry = { row, idField, effortField };
      variantRows.push(entry);
      row.append(h('button', {
        class: 'icon-btn danger', type: 'button', title: 'Remover variante', 'aria-label': 'Remover variante',
        html: svg(ICONS.trash),
        onclick: () => {
          const index = variantRows.indexOf(entry);
          if (index >= 0) variantRows.splice(index, 1);
          row.remove();
        },
      }));
      variantsBox.append(row);
    }
    for (const variant of current.variants || []) addVariantRow(variant);
    if (!variantRows.length) addVariantRow();
    const addVariantBtn = h('button', { class: 'link-btn', type: 'button', text: '+ Adicionar variante', onclick: () => addVariantRow() });

    const errorBox = makeErrorBox();
    let submitBtn;
    let cancelBtn;

    async function submit() {
      const input = {
        id: idInput.value.trim(),
        name: nameInput.value.trim(),
        type: typeSelect.value,
        modelID: modelIdInput.value.trim(),
        context: contextInput.value.trim(),
        output: outputInput.value.trim(),
        tools: toolsSelect.value === 'default' ? null : toolsSelect.value === 'true',
        variants: variantRows.map(({ idField, effortField }) => ({ id: idField.value.trim(), effort: effortField.value.trim() })),
      };
      if (activeModal) activeModal.setBusy(true);
      submitBtn.replaceChildren(h('span', { class: 'spin' }), 'Salvando…');
      const result = await runAction('/api/model', {
        action: editing ? 'update' : 'add',
        providerId: provider.id,
        modelId: editing ? model.id : input.id,
        input,
      }, editing ? `Modelo “${model.id}” salvo` : `Modelo “${input.id}” adicionado`);
      if (activeModal) activeModal.setBusy(false);
      submitBtn.textContent = editing ? 'Salvar alterações' : 'Adicionar modelo';
      if (result.ok) {
        state.open.add(provider.id);
        closeModal();
        return;
      }
      if (!result.conflict) showFormError(errorBox, result.error);
    }

    cancelBtn = h('button', { class: 'btn', type: 'button', text: 'Cancelar', onclick: () => closeModal() });
    submitBtn = h('button', {
      class: 'btn btn-primary', type: 'button', text: editing ? 'Salvar alterações' : 'Adicionar modelo',
      onclick: submit,
    });

    openModal({
      title: editing ? `Editar modelo “${model.id}”` : `Adicionar modelo a ${provider.name}`,
      subtitle: `providers.${provider.id}.models${editing ? '.' + model.id : ''}`,
      wide: true,
      content: [
        h('div', { class: 'form-row' },
          formField('ID do modelo (chave em models)', idInput, {
            required: true,
            hint: editing ? 'O ID não pode ser alterado.' : 'É o que aparece depois de “' + provider.id + '/” na seleção de modelos.',
          }),
          formField('Nome de exibição (opcional)', nameInput),
        ),
        h('div', { class: 'form-row' },
          formField('Tipo', typeSelect, { hint: 'chat aparece para sessões; os demais tipos ficam fora do seletor de sessão.' }),
          formField('ID enviado ao provedor (modelID)', modelIdInput, { hint: 'Opcional. Só preencha se o gateway usar outro identificador internamente.' }),
        ),
        h('div', { class: 'form-row-3' },
          formField('Contexto (tokens)', contextInput, { hint: 'Deixe em branco para não fixar.' }),
          formField('Saída máxima (tokens)', outputInput),
          formField('Ferramentas (tools)', toolsSelect),
        ),
        h('div', { class: 'form-field' },
          h('span', { class: 'form-label', text: 'Variantes' }),
          variantsBox,
          addVariantBtn,
          h('p', { class: 'form-hint', text: 'Opcional. Cada variante vira model#variante na seleção; o esforço é gravado em settings.reasoningEffort.' }),
        ),
        errorBox,
      ],
      actions: [cancelBtn, submitBtn],
      onMount: () => {
        for (const field of [idInput, nameInput, modelIdInput, contextInput, outputInput]) {
          field.addEventListener('keydown', (event) => {
            if (event.key === 'Enter') { event.preventDefault(); submit(); }
          });
        }
        if (!editing) idInput.focus();
        else nameInput.focus();
      },
    });
  }

  /* ---- confirm dialog ---- */

  function openConfirm({ title, body, confirmLabel, danger = true, onConfirm }) {
    const errorBox = makeErrorBox();
    let confirmBtn;
    let cancelBtn;

    async function run() {
      if (activeModal) activeModal.setBusy(true);
      confirmBtn.replaceChildren(h('span', { class: 'spin' }), 'Aguarde…');
      const result = await onConfirm();
      if (activeModal) activeModal.setBusy(false);
      confirmBtn.textContent = confirmLabel;
      if (result && result.ok) {
        closeModal();
        return;
      }
      if (result && result.conflict) return;
      showFormError(errorBox, result ? result.error : { message: 'Falha na operação.' });
    }

    cancelBtn = h('button', { class: 'btn', type: 'button', text: 'Cancelar', onclick: () => closeModal() });
    confirmBtn = h('button', { class: `btn ${danger ? 'btn-danger' : 'btn-primary'}`, type: 'button', text: confirmLabel, onclick: run });

    openModal({
      title,
      content: [body, errorBox],
      actions: [cancelBtn, confirmBtn],
      onMount: () => cancelBtn.focus(),
    });
  }

  function confirmDeleteProvider(provider) {
    const total = provider.models.length;
    const hidden = provider.models.filter((m) => m.disabled).length;
    const notes = [];
    if (!provider.enabled && provider.deniedBy === 'provider') notes.push('A regra de política própria que o desativa também será removida.');
    if (!provider.enabled && provider.deniedBy === 'policy') notes.push(`A política ampla que o bloqueia (resource ${JSON.stringify(provider.policyResource)}) continuará valendo para outros provedores.`);
    notes.push('As conexões salvas no /connect e as variáveis de ambiente não são apagadas.');

    openConfirm({
      title: `Excluir o provedor “${provider.name}”?`,
      confirmLabel: 'Excluir provedor',
      danger: true,
      body: h('div', null,
        h('p', { class: 'confirm-text', text: `O bloco providers.${provider.id} será removido do opencode.jsonc.` }),
        total > 0 ? h('p', { class: 'confirm-sub', text: `Isso também remove a configuração de ${total} modelo${total === 1 ? '' : 's'}${hidden ? ` (${hidden} oculto${hidden === 1 ? '' : 's'})` : ''} declarado${total === 1 ? '' : 's'} nele.` }) : null,
        h('ul', { class: 'confirm-list' }, notes.map((note) => h('li', { text: note }))),
      ),
      onConfirm: () => runAction('/api/provider', { action: 'delete', providerId: provider.id }, `Provedor “${provider.name}” excluído`),
    });
  }

  function confirmDeleteModel(provider, model) {
    const isDefault = state.data.summary.defaultModel === `${provider.id}/${model.id}`;
    const notes = [];
    if (isDefault) notes.push('Este é o modelo padrão atual. O campo model continuará apontando para ele até você escolher outro (ou pode ser ajustado em “Modelo padrão”).');
    if (!model.disabled) notes.push('Se só quer escondê-lo da seleção sem perder os dados, use “Ocultar” (botão de olho) em vez de excluir.');
    notes.push('A alteração cria backup do arquivo e recarrega o OpenCode.');

    openConfirm({
      title: `Excluir o modelo “${model.id}”?`,
      confirmLabel: 'Excluir modelo',
      danger: true,
      body: h('div', null,
        h('p', { class: 'confirm-text', text: `O modelo será removido de providers.${provider.id}.models.` }),
        h('ul', { class: 'confirm-list' }, notes.map((note) => h('li', { text: note }))),
      ),
      onConfirm: () => runAction('/api/model', { action: 'delete', providerId: provider.id, modelId: model.id }, `Modelo “${model.id}” excluído`),
    });
  }

  /* ---- default model picker ---- */

  function openDefaultModelPicker() {
    const opts = [];
    for (const provider of providers()) {
      if (!provider.enabled) continue;
      for (const model of provider.models) {
        if (model.disabled || model.type !== 'chat') continue;
        opts.push({
          value: `${provider.id}/${model.id}`,
          label: `${provider.name} — ${model.name && model.name !== model.id ? model.name : model.id} (${provider.id}/${model.id})`,
        });
      }
    }
    opts.sort((a, b) => a.label.localeCompare(b.label, 'pt-BR'));
    const current = state.data.summary.defaultModel || '';
    const select = makeSelect([['', '— Nenhum (remover o campo model) —'], ...opts.map((o) => [o.value, o.label])], current, { id: 'default-select' });
    const hint = h('p', { class: 'form-hint' });
    const syncHint = () => {
      if (!opts.length) {
        hint.textContent = 'Nenhum modelo de chat visível em provedor ativo. Ative um provedor e desoculte ao menos um modelo primeiro.';
      } else if (!opts.some((o) => o.value === current) && current) {
        hint.textContent = `O padrão atual (${current}) não está na lista de provedores ativos com modelo visível; ele será limpo ou substituído ao salvar.`;
      } else {
        hint.textContent = 'O campo model do opencode.jsonc passa a apontar para esta escolha nas próximas sessões. Sessões já abertas não mudam.';
      }
    };
    select.addEventListener('change', syncHint);
    const errorBox = makeErrorBox();
    let saveBtn;
    let cancelBtn;

    saveBtn = h('button', {
      class: 'btn btn-primary', type: 'button', text: 'Definir padrão',
      onclick: async () => {
        if (activeModal) activeModal.setBusy(true);
        saveBtn.replaceChildren(h('span', { class: 'spin' }), 'Salvando…');
        const selector = select.value;
        const result = await runAction('/api/default-model', { selector }, selector ? `Modelo padrão definido: ${selector}` : 'Modelo padrão removido');
        if (activeModal) activeModal.setBusy(false);
        saveBtn.textContent = 'Definir padrão';
        if (result.ok) { closeModal(); return; }
        if (!result.conflict) showFormError(errorBox, result.error);
      },
    });
    cancelBtn = h('button', { class: 'btn', type: 'button', text: 'Cancelar', onclick: () => closeModal() });

    openModal({
      title: 'Escolher modelo padrão',
      subtitle: 'Define o campo "model" do opencode.jsonc (provedor/modelo)',
      content: [
        formField('Modelo para novas sessões', select, { hint: null }),
        hint,
        errorBox,
      ],
      actions: [cancelBtn, saveBtn],
      onMount: () => { syncHint(); if (opts.length) select.focus(); },
    });
  }

  /* ---- backups ---- */

  async function openBackupsModal() {
    openModal({
      title: 'Backups do opencode.jsonc',
      subtitle: 'Cópias criadas automaticamente antes de cada gravação desta página.',
      wide: true,
      content: h('p', { class: 'confirm-sub', text: 'Carregando backups…' }),
      actions: [h('button', { class: 'btn', type: 'button', text: 'Fechar', onclick: () => closeModal() })],
    });
    const data = await api('GET', '/api/backups');
    if (!activeModal) return;
    if (!data.ok) {
      activeModal.setContent(h('div', { class: 'form-error', text: errorText(data.error) }));
      return;
    }
    if (!data.backups.length) {
      activeModal.setContent(h('div', { class: 'empty-state' },
        h('h2', { text: 'Nenhum backup encontrado' }),
        h('p', { text: `Quando você salvar alguma alteração, uma cópia do arquivo atual aparece aqui (ao lado de ${data.configPath}).` }),
      ));
      return;
    }
    const list = h('div', { class: 'backup-list' });
    for (const backup of data.backups.slice(0, 100)) {
      list.append(h('div', { class: 'backup-item' },
        h('div', { class: 'backup-main' },
          h('div', { class: 'backup-name', text: backup.name }),
          h('div', { class: 'backup-meta', text: `${fmtDate(backup.modified)} · ${fmtBytes(backup.size)}` }),
        ),
        h('button', {
          class: 'btn btn-small', type: 'button', text: 'Restaurar',
          onclick: () => confirmRestoreBackup(backup),
        }),
      ));
    }
    if (data.backups.length > 100) {
      list.append(h('p', { class: 'form-hint', text: `Mostrando os 100 mais recentes de ${data.backups.length} backups em ${data.configPath}.` }));
    }
    activeModal.setContent(list);
  }

  function confirmRestoreBackup(backup) {
    openConfirm({
      title: 'Restaurar este backup?',
      confirmLabel: 'Restaurar backup',
      danger: false,
      body: h('div', null,
        h('p', { class: 'confirm-text', text: 'O conteúdo atual do opencode.jsonc será substituído pelo backup selecionado.' }),
        h('p', { class: 'confirm-sub' }, h('code', { text: backup.name }), ` — ${fmtDate(backup.modified)}`),
        h('ul', { class: 'confirm-list' },
          h('li', { text: 'O arquivo atual é salvo em um novo backup antes de restaurar, então dá para voltar atrás.' }),
          h('li', { text: 'Depois de restaurar, o OpenCode é recarregado.' }),
        ),
      ),
      onConfirm: () => runAction('/api/backup/restore', { name: backup.name }, `Backup restaurado: ${backup.name}`),
    });
  }

  /* ---------------- wiring ---------------- */

  function wire() {
    document.getElementById('btn-add-provider').addEventListener('click', () => openProviderForm(null));
    document.getElementById('btn-pick-default').addEventListener('click', () => openDefaultModelPicker());
    document.getElementById('btn-backups').addEventListener('click', () => openBackupsModal());

    const reloadBtn = document.getElementById('btn-reload');
    reloadBtn.addEventListener('click', async () => {
      reloadBtn.disabled = true;
      const data = await api('POST', '/api/reload', {});
      reloadBtn.disabled = false;
      if (!data.ok) {
        toast('error', 'Não foi possível recarregar', errorText(data.error));
        return;
      }
      if (data.reload.ok) toast('success', 'OpenCode recarregado', data.reload.message || 'Configuração recarregada.');
      else toast('error', 'Recarga não concluída', (data.reload.message || '') + '\nRode /reload dentro do OpenCode ou verifique se o comando opencode está no PATH.', 12000);
    });

    const refreshBtn = document.getElementById('btn-refresh');
    refreshBtn.addEventListener('click', async () => {
      refreshBtn.disabled = true;
      const ok = await loadState();
      refreshBtn.disabled = false;
      if (ok) toast('info', 'Lista atualizada', 'O arquivo foi relido agora.', 2500);
    });

    document.getElementById('btn-retry').addEventListener('click', () => loadState());

    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible' && state.data && !activeModal) {
        api('GET', '/api/state').then((data) => {
          if (data.ok && data.hash !== state.data.hash) {
            applySnapshot(data);
            toast('info', 'Arquivo atualizado por fora', 'A lista foi relida do disco.', 3500);
          }
        });
      }
    });

    document.getElementById('btn-copy-path').addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(state.data ? state.data.path : CONFIG_PATH);
        toast('info', 'Caminho copiado', state.data ? state.data.path : CONFIG_PATH, 2200);
      } catch {
        toast('error', 'Não foi possível copiar o caminho', 'Selecione o caminho manualmente.', 3500);
      }
    });

    document.getElementById('btn-dismiss-notice').addEventListener('click', () => {
      document.getElementById('notice-banner').hidden = true;
    });

    for (const button of document.querySelectorAll('.seg-btn')) {
      button.addEventListener('click', () => {
        state.filter = button.dataset.filter;
        for (const other of document.querySelectorAll('.seg-btn')) other.classList.toggle('active', other === button);
        renderProviders();
      });
    }

    const searchInput = document.getElementById('search');
    searchInput.addEventListener('input', () => {
      state.search = searchInput.value;
      renderProviders();
    });
    searchInput.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && searchInput.value) {
        searchInput.value = '';
        state.search = '';
        renderProviders();
      }
    });
  }

  wire();
  loadState();
})();
