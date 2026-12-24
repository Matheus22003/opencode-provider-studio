import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ConfigError } from './config-file.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const publicDir = path.resolve(here, '..', 'public');

const CONTENT_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
};

const MAX_BODY_BYTES = 2 * 1024 * 1024;

class HttpError extends Error {
  constructor(status, code, message, details = {}) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

function sendJson(res, status, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'Content-Length': Buffer.byteLength(body),
    'X-Content-Type-Options': 'nosniff',
  });
  res.end(body);
}

function readBody(req, res) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    let tooLarge = false;
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > MAX_BODY_BYTES) {
        tooLarge = true;
        // Drena o restante sem guardar na memória e responde depois que o upload terminar.
        req.resume();
        return;
      }
      if (!tooLarge) chunks.push(chunk);
    });
    req.on('end', () => {
      if (tooLarge) {
        reject(new HttpError(413, 'BODY_TOO_LARGE', 'Requisição grande demais (máximo de 2 MB).'));
        return;
      }
      const raw = Buffer.concat(chunks).toString('utf8');
      if (!raw.trim()) {
        resolve({});
        return;
      }
      try {
        const parsed = JSON.parse(raw);
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
          reject(new HttpError(400, 'BAD_BODY', 'O corpo deve ser um objeto JSON.'));
          return;
        }
        resolve(parsed);
      } catch {
        reject(new HttpError(400, 'BAD_BODY', 'JSON inválido no corpo da requisição.'));
      }
    });
    req.on('error', (error) => {
      if (!tooLarge) reject(error);
    });
  });
}

function escapeHtml(value) {
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function serveStatic(req, res, relativePath, replacements = null, forbidTraversal = false) {
  let decoded;
  try {
    decoded = decodeURIComponent(relativePath);
  } catch {
    sendJson(res, 400, { ok: false, error: { code: 'BAD_PATH', message: 'Caminho inválido.' } });
    return false;
  }
  const normalized = path.normalize(decoded).replace(/^([/\\])+/, '');
  const full = path.resolve(publicDir, normalized);
  if (full !== publicDir && !full.startsWith(publicDir + path.sep)) {
    sendJson(res, 403, { ok: false, error: { code: 'FORBIDDEN', message: 'Acesso negado.' } });
    return false;
  }
  if (forbidTraversal && (decoded.includes('..') || decoded.includes('\\') || decoded.startsWith('/'))) {
    sendJson(res, 403, { ok: false, error: { code: 'FORBIDDEN', message: 'Acesso negado.' } });
    return false;
  }
  let data;
  try {
    data = fs.readFileSync(full);
  } catch {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Arquivo não encontrado.');
    return true;
  }
  const type = CONTENT_TYPES[path.extname(full).toLowerCase()] ?? 'application/octet-stream';
  if (replacements && type.startsWith('text/html')) {
    let text = data.toString('utf8');
    for (const [key, value] of Object.entries(replacements)) {
      text = text.replaceAll(`{{${key}}}`, value);
    }
    data = Buffer.from(text, 'utf8');
  }
  res.writeHead(200, {
    'Content-Type': type,
    'Cache-Control': 'no-store',
    'Content-Length': data.length,
    'X-Content-Type-Options': 'nosniff',
    'X-Frame-Options': 'DENY',
    'Referrer-Policy': 'no-referrer',
    'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  });
  res.end(data);
  return true;
}

function originAllowed(req, port) {
  const origin = req.headers.origin;
  if (origin) {
    const expected = [`http://127.0.0.1:${port}`, `http://localhost:${port}`];
    if (!expected.includes(origin)) return false;
  }
  const host = req.headers.host;
  if (host) {
    const expectedHosts = [`127.0.0.1:${port}`, `localhost:${port}`, `[::1]:${port}`];
    if (!expectedHosts.includes(host)) return false;
  }
  return true;
}

export function createServer(store, options = {}) {
  const token = options.token || crypto.randomBytes(24).toString('base64url');
  const portRef = { value: 0 };

  function requireToken(req) {
    const provided = req.headers['x-provider-studio-token'];
    if (typeof provided !== 'string' || provided.length !== token.length) {
      throw new HttpError(401, 'UNAUTHORIZED', 'Token ausente ou inválido. Abra o endereço exibido no terminal.');
    }
    const a = Buffer.from(provided);
    const b = Buffer.from(token);
    if (!crypto.timingSafeEqual(a, b)) {
      throw new HttpError(401, 'UNAUTHORIZED', 'Token inválido.');
    }
  }

  function wrap(handler) {
    return async (req, res) => {
      try {
        await handler(req, res);
      } catch (error) {
        if (error instanceof ConfigError) {
          const status = error.code === 'PROVIDER_NOT_FOUND' || error.code === 'MODEL_NOT_FOUND'
            ? 404
            : error.code === 'VALIDATION'
              ? 400
              : error.code === 'CONFLICT'
                ? 409
                : error.code === 'PROVIDER_EXISTS' || error.code === 'MODEL_EXISTS'
                  ? 409
                  : 400;
          sendJson(res, status, {
            ok: false,
            error: { code: error.code, message: error.message, details: error.details ?? {} },
          });
          return;
        }
        if (error instanceof HttpError) {
          sendJson(res, error.status, { ok: false, error: { code: error.code, message: error.message, details: error.details } });
          return;
        }
        console.error('[provider-studio] erro inesperado:', error);
        sendJson(res, 500, { ok: false, error: { code: 'INTERNAL', message: String(error?.message || error) } });
      }
    };
  }

  function baseHash(body) {
    return typeof body.hash === 'string' && body.hash ? body.hash : null;
  }

  const server = http.createServer(
    wrap(async (req, res) => {
      const url = new URL(req.url, `http://${req.headers.host || '127.0.0.1'}`);
      const port = portRef.value;
      if (!originAllowed(req, port)) {
        sendJson(res, 403, { ok: false, error: { code: 'FORBIDDEN', message: 'Origem não permitida.' } });
        return;
      }

      if (req.method === 'GET' && (url.pathname === '/' || url.pathname === '/index.html')) {
        const provided = url.searchParams.get('t') || '';
        if (provided !== token) {
          res.writeHead(401, { 'Content-Type': 'text/html; charset=utf-8' });
          res.end(
            '<!doctype html><meta charset="utf-8"><title>Provider Studio</title><body style="font-family:system-ui;padding:40px;max-width:640px;margin:auto"><h1>Link inválido</h1><p>Abra o endereço completo exibido no terminal, incluindo o parâmetro <code>?t=…</code>, ou execute o comando novamente.</p></body>',
          );
          return;
        }
        serveStatic(req, res, 'index.html', {
          TOKEN: escapeHtml(token),
          CONFIG_PATH: escapeHtml(store.configPath),
        });
        return;
      }

      if (url.pathname.startsWith('/assets/')) {
        serveStatic(req, res, url.pathname.slice('/assets/'.length), null, true);
        return;
      }

      if (url.pathname.startsWith('/api/')) {
        requireToken(req);
        if (['POST', 'PUT', 'PATCH', 'DELETE'].includes(req.method)) {
          // Token já exigido para qualquer rota de API.
        }
        await handleApi(req, res, url);
        return;
      }

      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Não encontrado.');
    }),
  );

  async function handleApi(req, res, url) {
    const route = `${req.method} ${url.pathname}`;

    if (route === 'GET /api/state') {
      // Recarrega o indicador de conexões do /connect junto com o estado.
      store.refreshConnections();
      sendJson(res, 200, { ok: true, ...store.snapshot() });
      return;
    }

    if (route === 'POST /api/provider') {
      const body = await readBody(req);
      const action = body.action;
      const providerId = String(body.providerId ?? '');
      if (action === 'create') {
        sendJson(res, 200, { ok: true, ...store.createProvider(body.input ?? {}, baseHash(body)) });
        return;
      }
      if (action === 'update') {
        sendJson(res, 200, { ok: true, ...store.updateProvider(providerId, body.input ?? {}, baseHash(body)) });
        return;
      }
      if (action === 'delete') {
        sendJson(res, 200, { ok: true, ...store.deleteProvider(providerId, baseHash(body)) });
        return;
      }
      if (action === 'enable' || action === 'disable') {
        sendJson(res, 200, { ok: true, ...store.setProviderEnabled(providerId, action === 'enable', baseHash(body)) });
        return;
      }
      throw new HttpError(400, 'BAD_ACTION', 'Ação de provedor desconhecida.');
    }

    if (route === 'POST /api/model') {
      const body = await readBody(req);
      const action = body.action;
      const providerId = String(body.providerId ?? '');
      const modelId = String(body.modelId ?? '');
      if (action === 'add') {
        sendJson(res, 200, { ok: true, ...store.addModel(providerId, body.input ?? {}, baseHash(body)) });
        return;
      }
      if (action === 'update') {
        sendJson(res, 200, { ok: true, ...store.updateModel(providerId, modelId, body.input ?? {}, baseHash(body)) });
        return;
      }
      if (action === 'delete') {
        sendJson(res, 200, { ok: true, ...store.deleteModel(providerId, modelId, baseHash(body)) });
        return;
      }
      if (action === 'hide' || action === 'show') {
        sendJson(res, 200, { ok: true, ...store.setModelDisabled(providerId, modelId, action === 'hide', baseHash(body)) });
        return;
      }
      throw new HttpError(400, 'BAD_ACTION', 'Ação de modelo desconhecida.');
    }

    if (route === 'POST /api/default-model') {
      const body = await readBody(req);
      sendJson(res, 200, { ok: true, ...store.setDefaultModel(body.selector ?? '', baseHash(body)) });
      return;
    }

    if (route === 'GET /api/backups') {
      sendJson(res, 200, { ok: true, backups: store.listBackups(), configPath: store.configPath });
      return;
    }

    if (route === 'POST /api/backup/restore') {
      const body = await readBody(req);
      sendJson(res, 200, { ok: true, ...store.restoreBackup(String(body.name ?? ''), baseHash(body)) });
      return;
    }

    if (route === 'POST /api/reload') {
      const result = store.reloadOpenCode();
      sendJson(res, 200, { ok: true, reload: result });
      return;
    }

    if (route === 'POST /api/refresh') {
      const snap = store.snapshot();
      sendJson(res, 200, { ok: true, ...snap });
      return;
    }

    throw new HttpError(404, 'NOT_FOUND', 'Rota não encontrada.');
  }

  return {
    server,
    token,
    setPort(port) {
      portRef.value = port;
    },
    listen(port, host) {
      return new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(port, host, () => {
          const address = server.address();
          portRef.value = address.port;
          resolve(address.port);
        });
      });
    },
    close() {
      return new Promise((resolve) => {
        server.close(() => resolve());
        if (typeof server.closeAllConnections === 'function') server.closeAllConnections();
      });
    },
  };
}
