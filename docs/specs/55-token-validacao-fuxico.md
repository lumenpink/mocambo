# Spec: token de validação ao registrar share no Fuxico

- Ticket: [lumen/mocambo#55](https://gambi.2lp.in/lumen/mocambo/issues/55)
- Relacionado: [lumen/fuxico#64](https://gambi.2lp.in/lumen/fuxico/issues/64)
  (verificação no Fuxico; spec `64-token-validacao-mocambo.md` lá)
- Status: implementando
- Data: 2026-12-12
- Autoria: Lumen Pink & Blau

## Contexto e Motivação (Natasha)

Decisão da Lumen: o `POST /api/mocambo/share` do Fuxico usa um token de
validação vindo do Mocambo. Até aqui o Mocambo só mandava, quando
configurado, o `MOCAMBO_FUXICO_API_TOKEN` como `Bearer` — credencial
que o Fuxico tratava como identidade de usuária/admin, e que nem era
exigida de forma fail-closed. A spec 48 do Fuxico previa o PSK
`FUXICO_MOCAMBO_SECRET`; faltava o Mocambo emitir o token e o Fuxico
verificar.

## Contrato

- O cliente do Fuxico (`src/fuxico/mod.rs`) envia o cabeçalho
  `X-Mocambo-Validation-Token` em `create_share` e `revoke_share`,
  sempre que houver valor configurado.
- O valor vem de `MOCAMBO_FUXICO_VALIDATION_TOKEN` (env, nunca em
  código). Se essa env estiver ausente ou vazia, vale o fallback de
  migração para `MOCAMBO_FUXICO_API_TOKEN`, para a implantação atual
  não quebrar na virada: basta configurar `FUXICO_MOCAMBO_SECRET` no
  Fuxico com o mesmo valor. O destino é segredo dedicado dos dois
  lados, fora das credenciais de usuária.
- Sem nenhum dos dois valores, nenhum cabeçalho é enviado e o Fuxico
  recusa o registro (fail-closed lá): share não nasce sem validação.
  O erro do Fuxico continua propagado como `502` em `POST /api/shares`,
  sem gravar share local.
- O `Bearer` atual continua sendo enviado quando
  `MOCAMBO_FUXICO_API_TOKEN` existe, por compatibilidade; ele não é
  mais a credencial que autoriza a integração.

## Migração (Natasha)

Configurar o mesmo segredo em `MOCAMBO_FUXICO_VALIDATION_TOKEN`
(Mocambo) e `FUXICO_MOCAMBO_SECRET` (Fuxico), e
`FUXICO_MOCAMBO_STREAM_BASE_URL` no Fuxico igual ao
`MOCAMBO_INTERNAL_URL` daqui. Sem isso, criar share novo falha de
propósito; shares existentes seguem pelo stream.

## Critérios de Aceite (DD-TDD)

- Mock do Fuxico recebe `X-Mocambo-Validation-Token` com o valor
  configurado na criação e na revogação.
- Com `MOCAMBO_FUXICO_VALIDATION_TOKEN` vazio e
  `MOCAMBO_FUXICO_API_TOKEN` definido, o cabeçalho carrega o valor do
  fallback.
- Suíte `cargo test` verde, `cargo fmt --check` e
  `clippy -D warnings` limpos.
