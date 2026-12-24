#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { createStore } from '../src/store.mjs';
import { createServer } from '../src/server.mjs';

function parseArgs(argv) {
  const args = { config: null, port: 4730, host: '127.0.0.1', open: true, backup: true, dryRun: false, noReload: false, help: false };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--help' || arg === '-h') args.help = true;
    else if (arg === '--config' || arg === '-c') args.config = argv[++index] ?? null;
    else if (arg.startsWith('--config=')) args.config = arg.slice('--config='.length);
    else if (arg === '--port' || arg === '-p') args.port = Number(argv[++index]);
    else if (arg.startsWith('--port=')) args.port = Number(arg.slice('--port='.length));
    else if (arg === '--host') args.host = argv[++index] ?? '127.0.0.1';
    else if (arg.startsWith('--host=')) args.host = arg.slice('--host='.length);
    else if (arg === '--no-open') args.open = false;
    else if (arg === '--no-backup') args.backup = false;
    else if (arg === '--dry-run') args.dryRun = true;
    else if (arg === '--no-reload') args.noReload = true;
    else if (!arg.startsWith('-')) continue;
  }
  return args;
}

function usage() {
  console.log(`Provider Studio — interface local para os provedores do OpenCode

Uso:
  npx opencode-provider-studio [opções]

Opções:
  -c, --config <caminho>   opencode.jsonc a editar (padrão: o global do usuário)
  -p, --port <número>      porta em 127.0.0.1 (padrão: 4730; 0 = aleatória)
      --host <endereço>    endereço de escuta (padrão: 127.0.0.1)
      --no-open            não abrir o navegador automaticamente
      --no-backup          não criar backup .bak antes de gravar
      --no-reload          não chamar \`opencode reload\` após gravar
      --dry-run            simula as alterações sem gravar o arquivo
  -h, --help               mostra esta ajuda`);
}

function openBrowser(url) {
  try {
    let command;
    let args;
    if (process.platform === 'win32') {
      command = 'cmd';
      args = ['/c', 'start', '', url];
    } else if (process.platform === 'darwin') {
      command = 'open';
      args = [url];
    } else {
      command = 'xdg-open';
      args = [url];
    }
    const child = spawn(command, args, { stdio: 'ignore', detached: true, windowsHide: true });
    child.on('error', () => {});
    child.unref();
  } catch {
    /* o link continua impresso no terminal */
  }
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    usage();
    return;
  }
  if (!Number.isInteger(args.port) || args.port < 0 || args.port > 65535) {
    console.error('Porta inválida. Use um número entre 0 e 65535.');
    process.exitCode = 2;
    return;
  }
  if (!['127.0.0.1', 'localhost', '::1'].includes(args.host)) {
    console.error('Por segurança, o Provider Studio só escuta em endereços locais (127.0.0.1, localhost ou ::1).');
    process.exitCode = 2;
    return;
  }

  const { resolveConfigPath } = await import('../src/config-file.mjs');
  const configPath = resolveConfigPath(args.config);
  const store = createStore({
    configPath,
    backup: args.backup,
    dryRun: args.dryRun,
    noReload: args.noReload,
  });
  const instance = createServer(store);
  let port;
  try {
    port = await instance.listen(args.port, args.host);
  } catch (error) {
    if (error && error.code === 'EADDRINUSE') {
      console.error(`A porta ${args.port} já está em uso. Tente outra com --port 4731 ou use --port 0.`);
      process.exitCode = 1;
      return;
    }
    throw error;
  }
  instance.setPort(port);
  const url = `http://127.0.0.1:${port}/?t=${instance.token}`;
  console.log('');
  console.log('  OpenCode Provider Studio');
  console.log(`  Configuração: ${configPath}`);
  if (args.dryRun) console.log('  Modo simulação (--dry-run): nada será gravado.');
  if (args.noReload) console.log('  Recarga automática desligada (--no-reload).');
  console.log(`  Abra: ${url}`);
  console.log('  Deixe este terminal aberto. Ctrl+C encerra.');
  console.log('');
  if (args.open) openBrowser(url);

  const shutdown = async () => {
    await instance.close().catch(() => {});
    process.exit(0);
  };
  process.on('SIGINT', shutdown);
  process.on('SIGTERM', shutdown);
}

main().catch((error) => {
  console.error('Erro ao iniciar o Provider Studio:', error && error.message ? error.message : error);
  process.exitCode = 1;
});
