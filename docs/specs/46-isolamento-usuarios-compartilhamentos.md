# Especificação Técnica — Ticket #46: Isolamento por Usuária e Pastas Compartilhadas

- **Ticket**: [#46](https://gambi.2lp.in/lumen/mocambo/issues/46)
- **Status**: Fase 3 - Especificação
- **Data**: 2026-12-06
- **Autoria**: Lumen Pink & Antigravity

---

## 1. Contexto e Motivação (Natasha)

Com o `mocambo` assumindo o papel de ponto único de sincronização e WebDAV do ecossistema (`talha`, `gralha` e futuros aplicativos), o layout anterior de armazenamento compartilhava um único diretório `storage_dir` para todas as usuárias e gravava apenas o campo `user_id` no SQLite. Além disso:

1. Uma usuária conseguia enxergar e sobrescrever arquivos de outra no WebDAV e na Web UI.
2. Os cabeçalhos `Remote-User` / `X-Forwarded-User` eram aceitos sem validar se a conexão veio de um proxy confiável.
3. Operações de `rename()` e `remove_dir()` no WebDAV não atualizavam nem limpavam filhos no SQLite por prefixo de diretório.

Como atualmente o armazenamento de produção pertence apenas a uma usuária, esta especificação define a nova estrutura física e lógica já preparada para múltiplas usuárias e pastas compartilhadas internas.

---

## 2. Contratos e Arquitetura

### 2.1. Layout Físico e Caminho Canônico no SQLite

```text
<storage_dir>/
├── users/
│   ├── default/
│   │   ├── Drive/
│   │   └── Timeline/
│   └── <user_id>/
│       ├── Drive/
│       └── Timeline/
└── shared/
    └── <slug>/
```

- **Caminho canônico (`storage_path`):** nas tabelas `files`, `files_fts`, `files_vec` e `shares`, o caminho gravado passa a ser relativo à raiz do `storage_dir`, sem barra inicial e sem prefixo `/dav/`:
  - Arquivos privados: `users/<user_id>/<caminho_relativo>`
  - Arquivos compartilhados: `shared/<slug>/<caminho_relativo>`
- **`fuxico`:** permanece restrito à emissão e revogação de links públicos temporários externos, sem mistura com compartilhamento interno.

### 2.2. Filesystem Virtual `UserScopedFs`

O `UserScopedFs` substitui o `LocalFs` único no WebDAV (`src/webdav/mod.rs`) e mapeia caminhos virtuais por requisição autenticada:

- `/<caminho>` → `users/<user_id>/<caminho>` (leitura e escrita da usuária).
- `/Compartilhados` → diretório virtual somente leitura listado automaticamente em `/` quando a usuária possui acesso a pelo menos uma pasta compartilhada. Qualquer tentativa de escrita, remoção ou renomeação retorna `FsError::Forbidden` (`403`).
- `/Compartilhados/<slug>/<caminho>` → `shared/<slug>/<caminho>`, consultando a ACL efetiva da usuária (`Remote-User` + `Remote-Groups`):
  - Sem permissão → `403 Forbidden` (e oculto na listagem de `/Compartilhados`).
  - `ro` (leitura) → permite `read_dir`, `metadata`, `open` somente leitura; bloqueia escrita, `create_dir`, `remove_file`, `remove_dir`, `rename`, `copy` e `patch_props` com `403 Forbidden`.
  - `rw` (leitura e escrita) → delega operações internas para `shared/<slug>/`, mas bloqueia `remove_dir` e `rename` na raiz `/Compartilhados/<slug>` (`403 Forbidden`).

#### Alternativa Descartada (Natasha)
- **Descartado:** criar symlinks dentro de `users/<u>/Compartilhados/<slug>` apontando para `../../shared/<slug>`. Symlinks conflitam com a proteção contra path traversal do `dav-server::LocalFs`, não aplicam ACL `ro`/`rw` por usuária ou grupo e causam comportamento inconsistente de `DELETE`/`MOVE` entre clientes WebDAV (Windows Explorer, Finder, `davfs2`).

### 2.3. Autenticação e Guarda `trusted_proxy_cidrs`

O módulo `src/auth.rs` centraliza a extração de identidade (`user_id` + `groups`) para WebDAV, Web UI e API REST:

- Configurações em `Config`:
  - `trusted_proxy_cidrs` (`MOCAMBO_TRUSTED_PROXY_CIDRS`, padrão: `127.0.0.1/32,::1/128,172.16.0.0/12,10.0.0.0/8,100.64.0.0/10`).
  - `require_auth` (`MOCAMBO_REQUIRE_AUTH`, padrão `false` para compatibilidade local/testes).
- Se qualquer cabeçalho de proxy (`Remote-User`, `X-Forwarded-User`, `Remote-Groups`) estiver presente e o IP de origem (`ConnectInfo<SocketAddr>`) não pertencer a `trusted_proxy_cidrs`, a requisição é rejeitada imediatamente com `403 Forbidden`.
- Nomes de usuária são validados (`[a-zA-Z0-9._-]`, sem `..`, nem nomes reservados `users` / `shared`).

### 2.4. Banco de Dados (`src/db/mod.rs`)

- Novas tabelas:
  - `shared_folders (slug, display_name, created_by, created_at)`
  - `shared_folder_acls (slug, subject_type ['user'|'group'], subject_id, permission ['ro'|'rw'])`
- Operações por prefixo de diretório:
  - `rename_path_or_prefix(from_canon, to_canon)` atualiza o arquivo exato ou todos os descendentes (`LIKE prefix || '/%'`) em `files`, `files_fts` e `files_vec`, retornando os `shares` ativos afetados para revogação no `fuxico`.
  - `remove_path_or_prefix(target_canon)` remove o registro exato ou todos os descendentes em `files_fts`, `files_vec` e `files`, retornando os `shares` ativos afetados.
- API REST de compartilhamentos internos:
  - `GET /api/shared-folders`: lista pastas compartilhadas acessíveis pela usuária autenticada.
  - `POST /api/shared-folders`: cria uma pasta compartilhada e concede `rw` à criadora.
  - `POST /api/shared-folders/{slug}/acl`: concede ou atualiza permissão `ro`/`rw` para `user` ou `group` (exige `rw` da chamadora).

---

## 3. Critérios de Aceite DD-TDD

- [x] **Red Test:** `tests/user_isolation_and_shared_folders_test.rs` validando isolamento entre usuárias, ACL `ro`/`rw` por usuária e grupo em `/Compartilhados/<slug>`, rejeição `403` fora de `trusted_proxy_cidrs` e atualização/remoção por prefixo no SQLite ao mover/apagar diretórios.
- [x] **Green Implementation:** `src/auth.rs`, `src/config.rs`, `src/db/mod.rs`, `src/webdav/mod.rs`, `src/app.rs`, `src/main.rs`, `src/web_ui.rs`, `src/api/mod.rs`.
- [x] **Quality Gate:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` e toda a suíte de testes aprovada sem warnings.
