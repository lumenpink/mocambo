# Spec: expiração e revogação de share coerentes com o Fuxico

- Ticket: [lumen/mocambo#57](https://gambi.2lp.in/lumen/mocambo/issues/57)
- Relacionado: [lumen/fuxico#65](https://gambi.2lp.in/lumen/fuxico/issues/65)
  (regra completa e tabela de divergências na spec
  `65-expiracao-revogacao-mocambo.md` do Fuxico)
- Status: implementando
- Data: 2026-12-12
- Autoria: Lumen Pink & Blau

## Contexto e Motivação (Natasha)

O `ttl` de `POST /api/shares` era repassado ao Fuxico, mas o share
nascia com `expires_at = NULL`: o token interno nunca expirava. Na
revogação, a falha do `DELETE` no Fuxico era ignorada em silêncio.

## Contrato (resumo da regra)

- **Prevalece a expiração mais cedo**, e o Mocambo é a autoridade do
  prazo: `ttl` é interpretado aqui (relativo `10m`/`2h`/`7d`/`1w`,
  horas numéricas, epoch em segundos/milissegundos — mesmos formatos
  do Fuxico), `expires_at` é gravado no share, enviado ao Fuxico no
  registro e devolvido na resposta de `POST /api/shares`.
- `ttl` presente e inválido: `400`, sem chamar o Fuxico e sem gravar
  share. Sem `ttl`: sem expiração dos dois lados.
- Stream de share expirado: `410` e o share é marcado revogado
  (comportamento que já existia, agora alcançável pelo `ttl`).
- **Revogação local primeiro**: `DELETE /api/shares/{token}` revoga
  aqui e depois tenta apagar o item no Fuxico (best-effort). A
  resposta declara `fuxico_revoked`. Se a borda não confirmar, o
  item órfão responde `410` na leitura e é apagado lá (fuxico#64).
- Revogar/expirar só no Fuxico não revoga o share aqui; revogação
  completa é pelo Mocambo.

## Critérios de Aceite (DD-TDD)

- `ttl: "24h"` grava `expires_at ≈ agora + 86400`, envia ao mock do
  Fuxico e devolve na resposta.
- `ttl` inválido é `400` e o Fuxico não é chamado.
- Share com `expires_at` vencido responde `410` no stream interno.
- Revogar com o Fuxico respondendo erro mantém a revogação local,
  stream `410` depois, e `fuxico_revoked: false` na resposta.
- Suíte `cargo test` verde, `fmt --check` e `clippy -D warnings`
  limpos.
