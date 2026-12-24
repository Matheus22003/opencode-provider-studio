<div align="center">

<img src="docs/screenshot.png" alt="OpenCode Provider Studio — captura da interface mostrando provedores, modelos e o seletor de modelo padrão" width="860">

# OpenCode Provider Studio

**Gerencie os provedores e modelos do OpenCode com botões, não com JSON na mão.**

[![CI](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci.yml)
[![CI (Rust)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci-rust.yml/badge.svg?branch=rust)](https://github.com/Matheus22003/opencode-provider-studio/actions/workflows/ci-rust.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Node](https://img.shields.io/badge/node-%E2%89%A520-3c873a.svg)](package.json)
[![Rust](https://img.shields.io/badge/rust-%E2%89%A51.92-orange.svg)](Cargo.toml)

[English](README.md) · **Português (Brasil)**

[Como usar](#como-usar-versão-web) · [O que dá para fazer](#o-que-dá-para-fazer) · [App nativo em Rust](#app-nativo-em-rust) · [Como funciona](#como-funciona-por-dentro) · [Contribuindo](#contribuindo)

</div>

---

Duas versões da mesma ferramenta, com as mesmas garantias:

- **Versão web (Node.js):** página local em `http://127.0.0.1:4730`, sem etapa de build. Roda com `npx`.
- **App nativo (Rust, egui/eframe):** um único executável de ~3,5 MB para Windows, Linux e macOS — sem navegador, sem servidor e sem Node em tempo de execução. Baixe em [Releases](../../releases).

## Por que existe

O OpenCode já tem `/connect` para conectar contas e chaves e `/models` para escolher o modelo da sessão — mas criar e editar provedores, adicionar ou remover modelos, ocultar modelos e ativar/desativar provedores ainda acontece no `opencode.jsonc`. O **OpenCode Provider Studio** transforma isso em uma página local com busca, interruptores, formulários, confirmações e backup automático.

- Roda 100 % na sua máquina. Nada sai dela.
- Preserva comentários, indentação e quebras de linha do seu `opencode.jsonc`.
- Faz backup antes de cada gravação e recarrega o OpenCode depois.
- **Nunca guarda nem edita chaves de API** — isso continua com o `/connect` e as variáveis de ambiente.

## O que dá para fazer

| Ação | No `opencode.jsonc` |
| --- | --- |
| Adicionar provedor | novo bloco em `providers` (nome, pacote, `baseURL`, `env`, cabeçalhos, corpo) |
| Editar provedor | nome, pacote, URL, `env`, cabeçalhos e corpo, mantendo os modelos existentes |
| Excluir provedor | remove o bloco e as regras de política específicas dele |
| Ativar / desativar provedor | política `provider.use` com `deny` / `allow` (funciona inclusive sob política ampla, como `"*"`) |
| Adicionar modelo | nova chave em `providers.<id>.models` |
| Editar modelo | nome, tipo, `modelID`, contexto, saída, ferramentas e variantes |
| Ocultar / mostrar modelo | `"disabled": true` (some do seletor sem perder a configuração) |
| Ações em lote | marque vários modelos de um provedor para ocultar, mostrar ou excluir de uma vez (uma gravação, um backup, uma recarga) |
| Paginação de modelos | provedores com muitos modelos mostram 12 por página, com Anterior/Próxima, seletor de página e botão "Mostrar todos" |
| Excluir modelo | remove a chave de `models` |
| Escolher modelo padrão | campo `model` no topo do arquivo |
| Backups | cópia automática antes de cada gravação, com restauração pela própria tela |

A interface também mostra as contas já conectadas no `/connect` e as variáveis `env` de cada provedor, só para consulta.

### O que ele não faz (de propósito)

- **Não mexe em chaves de API.** Credenciais continuam vindo do `/connect` ou das variáveis de ambiente do servidor; o Studio só grava nomes de variáveis (`env`) e referências `{env:...}`.
- **Não altera o resto do arquivo** — sessões, agentes, MCP e demais campos ficam como estavam.
- **Não remove comentários** — cada edição é cirúrgica no JSONC (com `jsonc-parser`).

## Requisitos

- Versão web: Node.js 20 ou mais novo.
- Versão nativa: nenhum (baixe o binário), ou Rust ≥ 1.92 com suporte a edition 2024 para compilar.
- OpenCode instalado para o botão **Recarregar OpenCode** funcionar e para o indicador de contas do `/connect`. Sem ele, salve e use `/reload` dentro do OpenCode.

## Como usar (versão web)

```bash
npm start
```

Isso abre a página em `http://127.0.0.1:4730`. O terminal exibe também o link completo com o token de acesso; deixe-o aberto enquanto usa. `Ctrl+C` encerra.

### Pela primeira vez (a partir do código)

```bash
git clone https://github.com/Matheus22003/opencode-provider-studio.git
cd opencode-provider-studio
npm install
npm start
```

Ou direto do GitHub, sem clonar:

```bash
npx --yes github:Matheus22003/opencode-provider-studio
```

Ainda não está publicado no npm; quando a primeira versão for publicada, `npx opencode-provider-studio` funcionará.

### Opções de linha de comando

```bash
node bin/cli.mjs [opções]
```

| Opção | Para quê |
| --- | --- |
| `-c, --config <caminho>` | editar outro `opencode.jsonc` (padrão: o global, `~/.config/opencode/opencode.jsonc` ou `opencode.json`) |
| `-p, --port <número>` | porta em `127.0.0.1` (padrão `4730`; `0` escolhe uma livre) |
| `--host <endereço>` | só `127.0.0.1`, `localhost` ou `::1` |
| `--no-open` | não abrir o navegador automaticamente |
| `--no-backup` | não criar o arquivo `.bak` antes de gravar |
| `--no-reload` | não chamar `opencode reload` depois de gravar |
| `--dry-run` | simular: valida e mostra o resultado sem gravar nada |

### Segurança

Ao iniciar, o servidor só escuta em endereço local e exige um **token** (o `?t=...` do link) em todas as rotas de API. Ele também rejeita requisições de outras origens (`Origin`/`Host`) e limita o corpo das requisições a 2 MB.

### Fluxo típico

1. Expanda um provedor para ver modelos, pacote, URL, `env` e contas conectadas.
2. Use o interruptor para ativar/desativar um provedor.
3. Em **Adicionar modelo**, informe o ID (o que aparece depois de `provedor/`), opcionalmente contexto, saída e variantes de raciocínio.
4. Use o olho para ocultar um modelo sem apagar sua configuração.
5. Em **Modelo padrão**, escolha o que novas sessões usam.
6. Arrependeu-se? **Backups** lista as cópias e permite restaurar.

## App nativo em Rust

A versão nativa tem a mesma paridade funcional da versão web:

- Sem navegador, sem servidor HTTP e **sem Node em tempo de execução** — um único executável.
- Interface escura em egui/eframe 0.33 (glow/OpenGL), com cartões de provedor, interruptores, formulários, confirmações, backups e notificações.
- Mesmas garantias: edição cirúrgica do JSONC (comentários, indentação e quebras de linha preservados), backup automático, escrita atômica, detecção de conflito por SHA-256 e recarga via `opencode reload`.
- Nunca guarda nem edita chaves de API: só nomes de variáveis (`env`) e referências `{env:...}`.
- Textos da interface em português do Brasil.

![Captura do app nativo em Rust](docs/screenshot-rust.png)

### Download

Baixe o arquivo da sua plataforma em [Releases](../../releases):

| Plataforma | Arquivo |
| --- | --- |
| Windows x86_64 | `opencode-provider-studio-<versão>-windows-x86_64.zip` |
| Linux x86_64 | `opencode-provider-studio-<versão>-linux-x86_64.tar.gz` |
| macOS Apple Silicon (arm64) | `opencode-provider-studio-<versão>-macos-arm64.tar.gz` |
| macOS Intel (x86_64) | `opencode-provider-studio-<versão>-macos-x86_64.tar.gz` |

Extraia e execute `opencode-provider-studio` (`opencode-provider-studio.exe` no Windows). Os binários ainda não têm assinatura de código, então o SmartScreen do Windows pode pedir confirmação e o Gatekeeper do macOS pode exigir clicar com o botão direito → **Abrir** (ou `xattr -d com.apple.quarantine opencode-provider-studio`).

### Compilar e rodar (a partir do código)

```bash
git clone -b rust https://github.com/Matheus22003/opencode-provider-studio.git
cd opencode-provider-studio
cargo build --release -p studio-app
./target/release/opencode-provider-studio
```

No Windows o binário fica em `target\release\opencode-provider-studio.exe`.

### Opções

| Opção | Para quê |
| --- | --- |
| `-c, --config <caminho>` | editar outro `opencode.jsonc` (padrão: o global, `~/.config/opencode/opencode.jsonc` ou `opencode.json`) |
| `--no-backup` | não criar o arquivo `.bak` antes de gravar |
| `--no-reload` | não chamar `opencode reload` depois de gravar |
| `--dry-run` | simular: valida e mostra o resultado sem gravar nada |
| `-h, --help` | mostra a ajuda |

Gravações e o `opencode reload` rodam em segundo plano, então a janela nunca trava enquanto o OpenCode recarrega. Atalhos dentro do app: `F5` relê o arquivo do disco; `Esc` fecha o modal aberto (ou limpa a seleção em lote).

### Estrutura Rust

```
Cargo.toml                 workspace
crates/
  studio-core/             lógica pura (testável, sem UI)
    src/config_file.rs     JSONC via CST, backup, escrita atômica
    src/domain.rs          validação, políticas provider.use, resumo, blocos JSON
    src/store.rs           operações de alto nível, conflito por hash, opencode reload/auth
    src/text.rs            formatação de tokens, datas, caminhos e SHA-256
  studio-app/              app nativo egui/eframe
    src/main.rs            telas, modais, toasts e fluxo de estado
    src/theme.rs           paleta e estilos
    src/icons.rs           ícones vetoriais desenhados no painter
test/fixtures/             fixture compartilhado com a versão web
```

```bash
cargo test -p studio-core   # 36 testes: domínio, JSONC, store, backups, conflito
cargo build -p studio-app   # app de desenvolvimento
cargo build --release -p studio-app
```

## Como funciona por dentro

```
bin/cli.mjs        ponto de entrada (opções, porta, abertura do navegador)
public/            index.html, styles.css, app.js (interface, sem build)
src/
  config-file.mjs  leitura/gravação do JSONC, backup e escrita atômica
  domain.mjs       validação dos formulários, regras de política e modelos
  store.mjs        operações de alto nível + `opencode reload` e `opencode auth list`
  server.mjs       servidor HTTP local, token, CORS e limite de corpo
test/              domínio, servidor/HTTP e interface (JSDOM)
crates/            workspace Rust (app nativo, veja acima)
```

- **Edição cirúrgica do JSONC:** usa `jsonc-parser` (CST no Rust) para modificar apenas o campo alterado; comentários, indentação (espaços ou tabs) e EOL (LF/CRLF) do restante são preservados.
- **Gravação atômica + backup:** o arquivo novo é escrito em um temporário e renomeado; antes, o estado atual vira `opencode.jsonc.before-provider-studio-<data>.bak`.
- **Conflitos:** cada mutação envia o SHA-256 do arquivo que a página leu. Se o arquivo mudou por fora nesse meio-tempo, a gravação é recusada (`409` na API web), a lista é recarregada e você revê antes de tentar de novo.
- **Políticas de provedor:** desativar acrescenta `{ "action": "provider.use", "resource": "<id>", "effect": "deny" }` ao fim de `policies`. Ativar remove as regras explícitas do provedor; se uma política ampla ainda bloquear (ex.: `resource: "*"`), o Studio acrescenta uma exceção `allow` para ele.
- **Provedor do catálogo embutido:** blocos sem `package` e sem `settings.baseURL` são tratados como provedores do catálogo do OpenCode; o formulário não exige URL/pacote para eles.

## Desenvolvimento

```bash
npm install
npm test            # 68 testes: domínio, arquivo/config, servidor HTTP e UI (JSDOM)
npm run test:ui     # só os testes de interface
npm start           # sobe em 127.0.0.1:4730

cargo test -p studio-core
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Os testes nunca tocam no seu `opencode.jsonc` real: sempre trabalham em cópias temporárias do fixture em `test/fixtures/`.

## Publicando uma versão

1. Suba a versão em `Cargo.toml` (`[workspace.package]`), `package.json` e `package-lock.json` (mantenha os três iguais — o workflow confere a tag contra ambos).
2. Crie a tag e envie:

   ```bash
   git tag v0.1.1
   git push origin v0.1.1
   ```

3. O workflow **Release** compila o app nativo para Windows, Linux e as duas arquiteturas de macOS, empacota cada arquivo com os READMEs e a LICENSE e publica uma GitHub Release com notas geradas.
4. **Publicar no npm (opcional):** defina a variável de repositório `PUBLISH_NPM` como `true` e adicione o segredo `NPM_TOKEN` (um token de automação do npm) nas configurações do repositório. Depois disso, cada tag `v*` também roda os testes da versão web e publica o pacote Node.

O `workflow_dispatch` no workflow Release gera os quatro arquivos como artifacts do workflow sem criar release — útil para testar o empacotamento.

## Limitações conhecidas

- O recarregamento depende do comando `opencode` no `PATH`. Sem ele, salve e use `/reload` no OpenCode.
- O indicador de contas do `/connect` pode ficar até 15 s desatualizado.
- Campos avançados que ainda não têm formulário (como `compatibility`, `cost`, `realtime`, `discovery`) permanecem intactos no arquivo, mas não são editados pela interface.
- O suporte está focado no arquivo global do usuário. Para um arquivo de projeto, use `--config`; não há seletor de projeto na interface.
- A interface está em português do Brasil; tradução para inglês é bem-vinda.

## Contribuindo

Veja [CONTRIBUTING.md](CONTRIBUTING.md). Ideias bem-vindas: editor de campos avançados, tradução da interface para inglês, tema claro, mais testes e empacotamento como plugin nativo do OpenCode Desktop.

## Licença

[MIT](LICENSE)
