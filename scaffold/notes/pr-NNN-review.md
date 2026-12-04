# Review tracing — {{REPO}} PR #{{PR_NUMBER}}

Documento interno. Análise e contexto aqui. Comentários prontos para GitHub em `pr-{{PR_NUMBER}}-comments.md`.

## Identificação

- PR: https://github.com/bitcoindevkit/{{REPO}}/pull/{{PR_NUMBER}}
- Issue:
- Branch do autor:
- Commit revisado:
- Base original:
- `master` usado na integração:
- Commit local integrado:
- Milestone:
- Labels:
- AI slop: none
- Resultado:

## Perguntas da review

1. 
2. 
3. 
4. 
5. 

## Resumo do diff

(Arquivos alterados, tamanho da mudança, natureza — feature, bugfix, breaking change, refactor?)

## Findings

### F1. (título descritivo)

**Severidade:** blocking | média | baixa | informativa
**Referência:** `src/arquivo.rs:linha`

(Descrição do finding, evidência, conclusão)

## Code & style (BDK conventions)

- Idiomatic Rust / error handling (`Result` + `?`, no production `unwrap`/`expect`, focused functions):
- Public API & docs (rustdoc, intra-doc links `[`Foo`]`, `# Errors` / `# Implementation Details`, minimal visibility):
- Feature gates & portability (`no_std`, `std`, optional backends like `rusqlite`/`file_store`):
- Test style & determinism (no timing sleeps when barriers/hooks/handlers work, clear failure messages):
- PR hygiene (changelog notice, `Fixes #N` vs `Addresses #N`, commit scope):

## AI-slop signal

- **Rating:** `none` | `low` | `medium` | `high` (must match `AI slop:` above and optional `bdk-test.json` `"ai_slop"`).
- **Observed indicators:** (padded/boilerplate prose, tests that pass vacuously or don't test the bug, over-engineered abstractions, redundant comments restating code, ungrounded claims vs diff, or "none observed").
- **Note:** Never accuse an author of using AI in upstream comments; translate any issues into concrete code/style feedback.

## Avaliação do approach

(O PR resolve a issue no nível correto? A fronteira de abstração está certa? Empurra decisões de policy pro layer correto?)

## Corretude do fluxo

### Conflito direto
### Sequences
### Fees

## Specs e policy

### (BIP ou documento relevante)
### Bitcoin Core

## Limitações preexistentes

(O que já era limitado antes deste PR e não foi introduzido por ele. Previne falsos findings.)

## Validação executada

- Run report: `.bdk-test/run.json`
- Backend usado: (ex.: `bitcoind` | `nigiri`)

### Unitário (head submetido)

```
(comandos e resultados)
```

### Integração local sobre master

```
(comandos e resultados)
```

### Regtest (bitcoind / Nigiri e bdk-cli)

(Ambiente, backend, resultados, txids, fees, mempool state)

## Handoff / publicação

> **Nota para agentes:** nunca publique no GitHub nem preencha links de publicação abaixo; deixe esta seção em branco para o revisor humano.

(Preencher após publicar no GitHub — links dos comentários postados)

- Review geral:
- Inline:

(Estado após publicação: head remoto, mergeable?, CI, respostas do autor)

## Estado local após a revisão

### {{REPO}}
- Branch:
- Estado:

### bdk-cli
- Branch:
- Mudanças locais:

### Backend regtest (bitcoind / Docker / Nigiri)

## Conclusão interna

(Veredito agregado: Concept ACK / tACK / Code ACK. O que bloqueia? Recomendação.)
