# Especificação Técnica — Ticket #48: Motor de Regras por Pasta (`pipelines.toml`) e Fila de Dispatch

- **Ticket**: [#48](https://gambi.2lp.in/lumen/mocambo/issues/48)
- **Status**: Fase 3 - Especificação
- **Data**: 2026-12-06
- **Autoria**: Lumen Pink & Antigravity

---

## 1. Contexto e Motivação (Natasha)

Com isolamento multiusuário (`#46`) e streaming interno por hash (`#47`) prontos, o `mocambo` passa a atuar como barramento único de arquivos para aplicativos especializados da `infra_net` (`gralha`, `talha` e futuros serviços), evitando WebDAV duplicado e múltiplos drives montados no PC.

### Alternativas Descartadas (Natasha)
- **Volume compartilhado + `inotify` nos aplicativos satélites:** dessincroniza o SQLite do `mocambo` quando outros serviços criam/apagam arquivos direto no disco e sofre com race conditions durante uploads WebDAV em andamento.
- **Polling WebDAV pelos aplicativos satélites:** exige duplicar credenciais multiusuário e gera tráfego constante de `PROPFIND`.

---

## 2. Configuração Declarativa (`pipelines.toml`)

```toml
[[pipelines]]
id = "gralha-ingest"
folder = "Gralha"
mode = "ingest_ref"
endpoint = "http://gralha:7860/api/internal/ingest"
auth_token_env = "MOCAMBO_INTERNAL_API_TOKEN"
archive_subdir = "acervo"
auto_create = true
max_attempts = 5

[[pipelines]]
id = "talha-to-jpg"
folder = "Talha/to-jpg"
mode = "transform"
endpoint = "http://talha:7910/v1/convert"
preset = "to-jpg"
auth_token_env = "TALHA_INTERNAL_TOKEN"
on_success = "archive"       # "archive" (move para processados/) | "delete"
auto_create = true
max_attempts = 5
```

- Carregado via `MOCAMBO_PIPELINES_CONFIG` (opcional; padrão vazio quando não configurado).
- Cada regra opera sobre filhos diretos de `users/<user_id>/<rule.folder>/` (nunca dispara dentro de subpastas reservadas `saida/`, `processados/`, `erro/`, `acervo/`).

---

## 3. Fluxos, Fila Persistida (`pipeline_jobs`) e Segurança

1. **Disparo (`PUT` e `MOVE`):**
   - `InterceptingFile::flush()` e `UserScopedFs::rename()` detectam arquivos não vazios (`> 0` bytes) que correspondem a uma regra ativa.
   - Arquivos temporários/lixo de sistema (`desktop.ini`, `.DS_Store`, `Thumbs.db`, `._*`, `*.tmp`, `*.part`, `*.crdownload`, `*~`) são ignorados pela fila.
2. **Bypass de indexação e dedup na entrada:**
   - Arquivos gravados na caixa de entrada de uma regra (`is_pipeline_inbox_path`) pulam hardlink de deduplicação e indexação FTS5/CLIP na chegada, evitando ruído e registros órfãos.
3. **Auto-provisionamento e proteção `403`:**
   - Quando `auto_create = true`, o `mocambo` cria as pastas configuradas (e subpastas `saida/`, `processados/`, `erro/` ou `acervo/`) ao preparar o diretório da usuária.
   - Tentativas de `DELETE` ou `MOVE` sobre pastas-raiz de pipeline ou seus diretórios ancestrais (ex.: `Gralha`, `Talha`, `Talha/to-jpg`) são rejeitadas com `403 Forbidden`.
4. **Modo `ingest_ref`:**
   - Move atomicamente o arquivo da entrada para `<folder>/<archive_subdir>/` (evitando colisões de nome), atualiza o registro no SQLite (`files` + `pipeline_jobs.source_path`) e envia `POST` JSON `{ user_id, sha256, file_id, filename }` com `Authorization: Bearer <token>`.
   - O áudio permanece acessível no drive e no `mocambo`, sem duplicação no `gralha`.
5. **Modo `transform`:**
   - Envia o arquivo em streaming (`POST <endpoint>?preset=<preset>&filename=<nome>`).
   - `X-Output-Mode: single`: grava a saída atomicamente em `saida/<output_filename>` (sem sobrescrever colisões) e registra/indexa no SQLite.
   - `X-Output-Mode: tar`: extrai com proteção contra path traversal (`..` / caminho absoluto) para `saida/<stem>/` e registra/indexa cada arquivo extraído no SQLite.
   - Aplica `on_success` no original (padrão seguro: move para `processados/`).
6. **Retry e quarentena:**
   - Erros transitórios (`5xx` / falha de rede) aplicam backoff exponencial até `max_attempts`.
   - Erros definitivos (`4xx` ou estouro de tentativas) movem o original para `erro/` e gravam `<arquivo>.erro.txt` com o detalhe do erro.

---

## 4. Critérios de Aceite DD-TDD

- [x] **Red Test:** `tests/pipelines_dispatch_test.rs` validando auto-provisionamento, proteção `403`, `ingest_ref` integrado com `#47`, `transform` (`1 -> 1` via `MOVE` e `1 -> N` via `tar`), quarentena em `erro/` + `.erro.txt`, retry em `503` e bypass de lixo de SO / indexação na entrada.
- [x] **Green Implementation:** `Cargo.toml`, `src/pipelines/mod.rs`, `src/db/mod.rs`, `src/config.rs`, `src/webdav/mod.rs`, `src/app.rs`, `src/web_ui.rs`.
- [x] **Quality Gate:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` e testes aprovados.
