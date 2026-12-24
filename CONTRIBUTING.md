# Contribuindo

Obrigado pelo interesse! Este projeto é pequeno de propósito: sem framework, sem etapa de build, só Node e JavaScript puro.

## Rodando localmente

```bash
npm install
npm test
npm start
```

## O que ajudar é bem-vindo

- Novos campos do OpenCode que ainda não têm formulário (ex.: `compatibility`, `cost`, `limit.input`).
- Mais testes de interface (JSDOM) e de casos de JSONC (comentários, vírgulas finais, CRLF/LF).
- Tradução da interface para inglês (os textos estão em `public/index.html` e `public/app.js`).
- Melhorias de acessibilidade e teclado.
- Documentação de receitas (gateways comuns, proxies, etc.).

## Regras do projeto

- **Nunca** escreva chaves de API no `opencode.jsonc`; a interface só grava nomes de variáveis (`env`) e referências `{env:...}`.
- Toda edição do arquivo passa por `jsonc-parser` (edições pontuais) em `src/config-file.mjs`; não reescreva o arquivo inteiro com `JSON.stringify`.
- Toda gravação deve criar backup e ser atômica (temporário + rename), como em `writeConfigFile`.
- Toda rota de API exige o token do servidor (`X-Provider-Studio-Token`).
- Nenhum teste pode tocar no `~/.config/opencode/opencode.jsonc` real; use uma cópia temporária do fixture.
- Mudanças de comportamento pedem teste em `test/*.test.mjs`.

## Enviando uma mudança

1. Abra uma issue descrevendo o problema ou ideia, se ainda não existir.
2. Faça um fork e crie um branch curto (`fix/conflito-backup`, `feat/cost-modelo`).
3. Rode `npm test` e garanta tudo verde.
4. Abra o pull request explicando o que mudou e como testou.

## Reportando bugs

Inclua:

- sistema operacional e versão do Node (`node --version`);
- versão do OpenCode (`opencode --version`), se disponível;
- passos para reproduzir;
- o que esperava e o que aconteceu;
- trechos do `opencode.jsonc` **sem chaves, tokens ou dados sensíveis**.

Nunca cole seu `opencode.jsonc` completo em uma issue pública.
