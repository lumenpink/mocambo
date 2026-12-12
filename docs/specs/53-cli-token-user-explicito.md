# Spec: CLI de token de serviço exige `--user` explícito

- Ticket: [lumen/mocambo#53](https://gambi.2lp.in/lumen/mocambo/issues/53)
- Status: implementando
- Data: 2026-12-12
- Autoria: Lumen Pink & Blau
- Relacionado: [lumen/mocambo#49](https://gambi.2lp.in/lumen/mocambo/issues/49), [lumen/mocambo#51](https://gambi.2lp.in/lumen/mocambo/issues/51)

## Contexto e Motivação (Natasha)

A CLI de token de serviço assumia `--user blau` quando a flag faltava,
porque a spec do #49 desenhava o token para a identidade `blau`. Na prática,
isso criou um token para a identidade errada por esquecimento: a Lumen rodou
o comando sem `--user` querendo o token no usuário dela, e ele nasceu para
`blau`.

Decisão da Lumen: a usuária do token deve ser sempre definida
explicitamente, sem nenhum padrão vinculado à Blau. Identidade de token é
decisão de segurança; padrão silencioso é armadilha.

## Contrato

- `--user` é obrigatório em `create-service-token`, `list-service-tokens` e
  `revoke-service-token`.
- Sem `--user`, o comando falha com erro claro
  (`--user é obrigatório para <comando>`) e não cria, lista nem revoga nada.
- Com `--user` explícito, comportamento idêntico ao atual.
- Nenhum padrão de identidade resta no código.

## Alternativas Descartadas (Natasha)

- **Manter o padrão e documentar melhor**: descartado. O erro já aconteceu
  uma vez com a documentação existente; padrão silencioso em decisão de
  segurança é o problema, não a falta de aviso.
- **Padrão para a usuária dona do servidor**: descartado pelo mesmo motivo.
  Qualquer padrão cria token para alguém sem a pessoa ter dito quem.

## Critérios de Aceite (DD-TDD)

- `create-service-token --name x --scope rw` sem `--user` falha e não cria
  token.
- `list-service-tokens` sem `--user` falha.
- `revoke-service-token --id x` sem `--user` falha.
- Com `--user` explícito, criar, listar e revogar funcionam como antes.
- Suíte inteira verde, `cargo fmt --check` e `clippy -D warnings` limpos.
