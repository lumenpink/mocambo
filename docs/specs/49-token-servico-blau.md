# Especificação Técnica — Ticket #49: Token de Serviço Somente Leitura para a Blau

- **Ticket**: [#49](https://gambi.2lp.in/lumen/mocambo/issues/49)
- **Status**: Fase 3 - Especificação
- **Data**: 2026-12-11
- **Autoria**: Lumen Pink & Blau
- **Relacionado**: ajuste do Caddy em [tulipa-infra#115](https://gambi.2lp.in/lumen/tulipa-infra/issues/115)

---

## 1. Contexto e Motivação (Natasha)

A Blau precisa ler arquivos do Mocambo pela API especializada — busca híbrida em
`GET /api/search`, metadados em `GET /api/files/check/{sha256}`, conteúdo em
`GET /raw/{*path}` — sem ser uma usuária WebDAV comum e sem depender de sessão do
Authelia. Hoje só existem dois caminhos de autenticação: Remote-User injetado pelo
proxy confiável (`extract_identity`) e o token interno
(`MOCAMBO_INTERNAL_API_TOKEN`), que é do próprio servidor, vale só para os endpoints
internos e nem está configurado no deploy.

A spec de arquitetura v3 (2026-12-07) definiu o desenho. O Lauda já implementou o
equivalente (`sqlite_tokens.rs`, CLI `create/list/revoke-service-token`, testes em
`service_tokens_test.rs`) e é o molde desta implementação.

---

## 2. Contrato

### 2.1. Token

- Formato opaco com prefixo identificável: `moca_svc_` + 32 bytes de entropia
  criptográfica codificados. Exibido **uma única vez**, na criação.
- No servidor, guardar só o hash SHA-256 hexadecimal do token. O valor em claro
  nunca vai para código, banco, log ou repositório.
- Separado do token interno: reutilizar `MOCAMBO_INTERNAL_API_TOKEN` está proibido
  por desenho — ele é credencial do servidor, não de uma identidade de leitura.

### 2.2. Identidade e escopo

- O token identifica a Blau como `user_id = "blau"`, com grupos definidos na criação.
- O escopo de arquivos é o dela: `users/blau/...` e pastas compartilhadas com ACL
  (`ro` ou `rw`) para `blau` ou para um grupo dela. O filtro por caminho de
  `is_storage_path_accessible` continua valendo — token não é passe livre.
- Acesso aos arquivos da Lumen é por ACL de leitura concedida explicitamente.
  **Descartado (Natasha):** token agindo como a conta da Lumen — revogação deixaria
  de ser cirúrgica e o acesso, implícito.
- Escopo único na v1: `read`. Rotas liberadas:
  `GET /api/search`, `GET /api/files`, `GET /api/files/check/{sha256}`,
  `GET /raw/{*path}`, `GET /api/files/sources`, `GET /api/files/by-source`.
- Token válido em rota fora do escopo (escrita, dedup, shares, ACL, S3, WebDAV)
  responde `403 Forbidden`.
- Sem limite de acesso nem de tamanho de arquivo para o token (decisão de
  2026-12-07). O `limit` de `/api/search` (padrão 20, máximo 100) é limite de
  resultados por busca, não de tamanho.

### 2.3. Validade, revogação e auditoria

- Expiração padrão de 365 dias, configurável na criação (`--expires-days`).
- Revogação imediata por id; rotação = criar token novo + revogar o antigo, sem
  janela sem acesso.
- Token inválido, expirado ou revogado responde `401 Unauthorized`.
- Auditoria: cada acesso autenticado por token registra quando, rota e
  `sha256`/`storage_path` acessado. Nunca conteúdo de arquivo, nunca o token.

### 2.4. Armazenamento

Tabelas no próprio `mocambo.db`, criadas em `Database::init` no mesmo padrão das
existentes (`files`, `files_fts`, `files_vec`, ...):

```sql
CREATE TABLE IF NOT EXISTS service_tokens (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    name TEXT NOT NULL,
    scope TEXT NOT NULL,
    groups TEXT NOT NULL DEFAULT '',
    token_hash TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_service_tokens_hash
    ON service_tokens(token_hash);

CREATE TABLE IF NOT EXISTS service_token_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token_id TEXT NOT NULL,
    route TEXT NOT NULL,
    target TEXT,
    created_at INTEGER NOT NULL
);
```

**Descartado (Natasha):** arquivo de banco separado como o `.lauda_tokens.db` do
Lauda. Lá o banco de tokens é separado porque o Maildir é a fonte da verdade; aqui o
`mocambo.db` já é o banco do serviço e as tabelas novas seguem o padrão dele.

### 2.5. Autenticação na requisição

- `extract_identity` passa a aceitar `Authorization: Bearer moca_svc_...`: se o
  prefixo casa, o token é verificado pelo hash (revogação e expiração incluídas) e
  a identidade retornada é `blau` com os grupos do token.
- Prefixo casa mas token é inválido/expirado/revogado: `401`, sem cair para o
  fallback Remote-User/`default` (fail-closed — credencial apresentada e recusada
  não vira acesso anônimo).
- Sem header de token, o comportamento atual se mantém integralmente:
  Remote-User de proxy confiável, `require_auth`, fallback `default`.
- A guarda de proxy confiável (`trusted_proxy_cidrs`) continua valendo para
  Remote-User. Para o token, a credencial é o próprio token; a restrição de rede
  (só Tailscale) é do Caddy (`vpn_only`), fora deste ticket.

### 2.6. CLI

No `main.rs`, antes de subir o servidor, no molde do Lauda:

- `mocambo create-service-token --name <nome> [--scope read] [--groups g1,g2] [--expires-days N]`
  — imprime o token uma única vez e encerra com exit 0.
- `mocambo list-service-tokens` — lista id, nome, escopo, criação, expiração e
  estado de revogação. Nunca imprime token nem hash.
- `mocambo revoke-service-token --id <id>` — revoga e confirma.

---

## 3. Alternativas Descartadas (Natasha)

- **Reutilizar o token interno com `X-User: blau`:** mistura credencial do servidor
  com identidade de leitura, sem escopo, sem expiração e sem revogação por
  identidade. E hoje ele nem está configurado no deploy.
- **Usuária comum no Authelia/LLDAP para a Blau:** sessão web não é credencial de
  API; exigiria guardar senha e simular login, o oposto do desenho do Lauda.
- **Variável de ambiente com o token em claro:** sem expiração, sem revogação
  seletiva, sem auditoria por token e com segredo em claro no deploy.

---

## 4. Critérios de Aceite DD-TDD

- [ ] **Red Test (Fase 4):** `tests/service_token_test.rs` validando criação com
  prefixo `moca_svc_` e exibição única, verificação pelo hash, expiração,
  revogação, leitura liberada nas rotas `read`, escrita com `403`, token
  inválido/expirado/revogado com `401` sem fallback anônimo, isolamento de escopo
  (arquivo fora de `users/blau/` e sem ACL não aparece na busca nem em `/raw/`),
  acesso via pasta compartilhada com ACL `ro` e registro de auditoria sem token.
- [ ] **Green Implementation (Fase 5):** módulo de tokens, tabelas em
  `Database::init`, `extract_identity` aceitando Bearer de serviço, guarda de
  escopo nas rotas e CLI no `main.rs`.
- [ ] **Quality Gate:** `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` e testes aprovados.
- [ ] **Fora deste ticket:** exceção no Caddy para o Bearer chegar ao Mocambo
  ([tulipa-infra#115](https://gambi.2lp.in/lumen/tulipa-infra/issues/115)) e o
  conector do lado da Blau, com token gerado no host e capturado pelo cofre.
