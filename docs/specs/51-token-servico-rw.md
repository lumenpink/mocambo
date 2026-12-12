# Spec: escopo `rw` para token de serviço

- Ticket: [lumen/mocambo#51](https://gambi.2lp.in/lumen/mocambo/issues/51)
- Status: implementando
- Data: 2026-12-11
- Autoria: Lumen Pink & Blau
- Relacionado: [lumen/mocambo#49](https://gambi.2lp.in/lumen/mocambo/issues/49) (token somente leitura), spec `docs/specs/49-token-servico-blau.md`

## Contexto e Motivação (Natasha)

O #49 entregou o token de serviço somente leitura e ele já está em produção
(Caddy liberando o Bearer, código respondendo). Antes de gerar o primeiro
token, a Lumen decidiu já ir de `rw`: a Blau não só lê o Mocambo, ela também
escreve nele — sobe arquivo, organiza o próprio espaço e trabalha nas pastas
que a Lumen compartilhar com permissão de escrita.

A identidade continua sendo a usuária `blau`. O escopo `rw` não é passe
livre: é a mesma fronteira do `read` (espaço próprio + ACLs), com escrita
dentro dela. Arquivo da Lumen fora de pasta compartilhada continua invisível
e intocável.

## Contrato

### Escopo

- `ServiceTokenScope` ganha a variante `Rw` (`"rw"` no banco e na CLI).
- Token `read`: comportamento idêntico ao #49, `403` em qualquer escrita.
- Token `rw`: leitura igual à do `read`, mais escrita nas rotas abaixo.
- Sem token: comportamento atual intacto, inclusive nas rotas que não
  extraem identidade.

### Rotas de escrita liberadas para `rw`

| Rota | Regra |
|---|---|
| WebDAV (`/dav/...`) | Espaço da identidade e pastas compartilhadas com ACL `rw`; pasta `ro` recusa escrita na camada WebDAV, como já faz para usuária comum |
| `POST /api/files/dedup` | Regras de destino atuais (próprio espaço ou compartilhada `rw`) |
| `POST /api/shares` | Só arquivo acessível à identidade, como já é |
| `DELETE /api/shares/{token}` | Só shares cuja dona é a identidade do token; share de outra usuária é `403` |
| `GET /api/shared-folders` | Lista as pastas acessíveis à identidade |
| `POST /api/shared-folders` | Cria pasta tendo a identidade como dona `rw` |
| `POST /api/shared-folders/{slug}/acl` | Regra atual: só quem tem `rw` na pasta gerencia ACL |

### Fora de escopo

- **S3 continua recusando qualquer token, inclusive `rw`.** Os handlers S3
  não têm escopo de identidade: bucket é diretório direto no storage.
  Liberar token ali seria fuga de escopo. S3 escopado por identidade, se um
  dia fizer sentido, é ticket próprio.
- Rotas internas (`/api/internal/...`) seguem com o token interno, sem
  relação com token de serviço.

### Auditoria

Escritas autenticadas por token entram na `service_token_audit` igual às
leituras: rota + alvo (caminho, slug), nunca conteúdo nem token.

### CLI

```bash
mocambo create-service-token --name blau-rw --scope rw
```

`--user` continua com padrão `blau`, `--expires-days` com padrão 365.

## Alternativas Descartadas (Natasha)

- **Token `rw` agindo como a Lumen**: descartado no #49 e continua
  descartado. Escrita com identidade própria é auditável e revogável sem
  tocar na conta dela; ACL é o mecanismo de concessão, pasta a pasta.
- **Liberar S3 para `rw`**: descartado acima. Sem escopo de identidade nos
  handlers, o token escreveria em qualquer bucket do storage.
- **Escopos granulares por rota** (`write:webdav`, `write:shares`...):
  descartado por ora. Dois escopos, `read` e `rw`, cobrem o uso real; a
  fronteira que importa é a ACL, não a rota.

## Critérios de Aceite (DD-TDD)

- Token `rw` cria e verifica com escopo `rw`; `--scope rw` é aceito na CLI.
- Token `read` continua `403` em escrita (testes do #49 seguem verdes).
- WebDAV PUT e DELETE com token `rw` funcionam no espaço da identidade, e o
  arquivo gravado é legível via `/raw/`.
- WebDAV PUT em pasta compartilhada `ro` com token `rw` é recusado.
- Dedup, criar pasta compartilhada, grant de ACL e listar compartilhadas
  funcionam com token `rw`.
- Revogar share da própria identidade funciona com token `rw`; share de
  outra usuária é `403`.
- S3 com token `rw` continua `403`.
- Escritas com token são auditadas, sem conteúdo e sem o token.
- Suíte inteira verde, `cargo fmt --check` e `clippy -D warnings` limpos.
