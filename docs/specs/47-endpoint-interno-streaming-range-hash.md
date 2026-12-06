# Especificação Técnica — Ticket #47: Endpoint Interno de Streaming com Range por Hash

- **Ticket**: [#47](https://gambi.2lp.in/lumen/mocambo/issues/47)
- **Status**: Fase 3 - Especificação
- **Data**: 2026-12-06
- **Autoria**: Lumen Pink & Antigravity

---

## 1. Contexto e Motivação (Natasha)

Serviços internos da rede `infra_net` — começando pelo `gralha` — precisam ler e fazer streaming de arquivos mantidos no `mocambo` sem duplicar centenas de megabytes em disco e sem quebrar referências quando a usuária move ou renomeia pastas no drive WebDAV.

---

## 2. Contrato da API (`GET /api/internal/files/by-hash/{sha256}`)

### 2.1. Autenticação e Escopo Obrigatório
- **Autenticação interna fail-closed:** exige `Authorization: Bearer <MOCAMBO_INTERNAL_API_TOKEN>`, validado por comparação em tempo constante. Se `internal_api_token` estiver vazio na configuração ou o token não corresponder, responde `401 Unauthorized`.
- **Escopo de usuária obrigatório:** exige cabeçalho `X-User: <user_id>` validado via `auth::is_valid_username` (ausente ou inválido retorna `400 Bad Request`). Aceita cabeçalho opcional `X-Groups: <g1,g2>`.
- **Resolução multiusuária por hash:** consulta todos os registros na tabela `files` com `sha256 = ?` e seleciona o primeiro cujo `storage_path` seja acessível à usuária (`users/<user_id>/...` ou `shared/<slug>/...` onde ela tenha ACL `ro`/`rw`). Caso não exista ou pertença apenas a outra usuária sem compartilhamento, retorna `404 Not Found`.

### 2.2. Streaming com Suporte a `HTTP 206 Partial Content`
- O arquivo físico é resolvido com `Config::resolve_physical_path` e validado por caminho canônico dentro de `storage_dir`.
- O envio é feito com `tower_http::services::ServeFile`, suportando nativamente:
  - `200 OK` + `Accept-Ranges: bytes`
  - `206 Partial Content` + `Content-Range` para cabeçalhos `Range` (viabilizando *seek* no player de áudio do `gralha`)
  - `416 Range Not Satisfiable` para faixas inválidas.

### 2.3. Alternativas Descartadas (Natasha)
- **Descartado:** reutilizar `ReaderStream` do `raw_file_handler`, pois não suporta `Range` e impediria avançar/voltar em áudios longos.
- **Descartado:** bind-mount de volumes Docker compartilhados ou hardlinks entre containers, o que acopla partições de disco e dessincroniza o SQLite.

---

## 3. Critérios de Aceite DD-TDD

- [ ] **Red Test:** `tests/internal_stream_by_hash_test.rs` validando `401` (sem token/token errado/token vazio), `400` (`X-User` ausente/inválido), `200`, `206 Partial Content` (`Range` + `Content-Range`), isolamento entre usuárias (`404`), acesso via pasta compartilhada, deduplicação multiusuária e preservação após `MOVE`.
- [ ] **Green Implementation:** `Cargo.toml` (`tower-http/fs`), `src/config.rs`, `src/db/mod.rs` e `src/api/mod.rs`.
- [ ] **Quality Gate:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` e testes aprovados.
