# licitascanner

> **In English:** a Rust command-line tool for consultants who help small businesses bid on Brazilian public tenders. It queries the national procurement API (PNCP), classifies each tender by sector, scores its viability, produces an AI (Claude) summary of the tender notice, finds companies that could compete, keeps history in SQLite, and can send WhatsApp alerts. The rest of this document is in Portuguese.

Radar de licitações do PNCP para quem presta **assessoria** a pequenas e médias empresas. Consulta a API pública do PNCP, classifica cada contratação por setor, aplica bloqueios e pontua a viabilidade, gera com IA (Claude) a ficha de extração do edital, encontra empresas que poderiam disputar na região do órgão, guarda o histórico em SQLite, gera `oportunidades.md` e, opcionalmente, envia alertas pelo WhatsApp.

O modelo de trabalho: o consultor encontra, analisa e prepara; a empresa cliente decide, propõe, assina e executa em nome próprio. A especificação da análise por IA está em [`docs/analise_ia.md`](docs/analise_ia.md).

Um binário Rust de ~3 MB, sem runtime.

## Instalação

```bash
cargo build --release
# binário em target/release/licitascanner
```

Opcional: com o `pdftotext` (pacote `poppler-utils`/`poppler`) instalado, o texto dos editais e termos de referência em PDF entra na análise de riscos.

## Uso

```bash
licitascanner                      # software, todas as UFs e modalidades PNCP
licitascanner --uf SP,MG --days 15
licitascanner --sectors software,licencas --min-value 3000 --max-value 80000
licitascanner --sectors limpeza,expediente,saude --uf PB
licitascanner --help-sectors       # lista os 16 setores
licitascanner --ai                 # ficha da IA para as 10 melhores abertas
licitascanner --analyze 15126437000305-2026-3957   # ficha de uma licitação do banco
licitascanner --no-documents       # mais rápido: não baixa editais
licitascanner --company-limit 50   # até 50 candidatos ordenados por licitação
licitascanner --no-companies       # pula enriquecimento de fornecedores
licitascanner --help
```

O comando usa o endpoint de **propostas abertas** do PNCP, com páginas de 50 registros e até 80 páginas por modalidade (`--max-pages`). Se o PNCP limitar as requisições (HTTP 429), espera e tenta de novo. A API de Dados Abertos do Compras.gov.br entra como fonte complementar e também como contingência (`--no-fallback` desativa). Esses resultados aparecem marcados, e os que não têm data de encerramento ficam como **verificar abertura**. Registros antigos não são apagados: passam a **encerrada** quando o prazo vence.

Por padrão, o radar percorre as modalidades PNCP 1–14, até 80 páginas por modalidade, cruza propostas abertas, publicações recentes e o Compras.gov.br, e remove duplicatas pelo identificador PNCP. Para um portal que ofereça API pública compatível com os campos do PNCP, adicione quantas fontes forem necessárias: `--extra-source https://portal.exemplo.gov.br/api/licitacoes`. A fonte adicional pode devolver um array JSON ou os envelopes `data`, `content`, `resultado` ou `results`; cada item precisa conter os identificadores e campos equivalentes ao PNCP. Falhas nessas fontes são reportadas, sem interromper as demais.

Códigos de saída: `0` ok, `2` PNCP indisponível (o relatório anterior é preservado), `3` banco bloqueado, `4` algum alerta não foi enviado, `5` a IA falhou em alguma licitação (as demais seguem), `64` argumento ou configuração (WhatsApp/IA) inválidos.

## Ficha da licitação por IA

A ficha de extração do manual reúne objeto e itens, participação (ME/EPP, consórcio, subcontratação), julgamento, prazos, habilitação, execução, recebimento, **bloqueios**, riscos, perfil de fornecedor, **lacunas a validar** e uma decisão preliminar (avançar, condicional, descartar ou indeterminado). Cada requisito, bloqueio, prazo e risco traz documento, página e trecho de origem; o que não está no texto fica "indeterminado".

**Pela conversa (padrão, sem API).** Na interface, abra a licitação e use **Copiar pedido (links)**: o texto traz as instruções do manual, o formato JSON da ficha, os dados da licitação e os links dos documentos no PNCP. Cole numa conversa com o Claude. Se a conversa não conseguir abrir os links, use **Copiar pedido com texto dos editais**: o servidor baixa os PDFs (precisa do `pdftotext`) e inclui o texto com marcas de página. Cole a resposta no campo da ficha e clique em **Importar ficha**; o JSON pode vir com texto em volta ou dentro de bloco de código. A ficha importada aparece na interface, no relatório e alimenta a busca de empresas da próxima execução.

A ficha é rascunho: confira no edital antes de falar com qualquer empresa. A decisão de participar continua humana e pertence à empresa.

**Pela API (opcional).** Com `ANTHROPIC_API_KEY` (ou `ANTHROPIC_AUTH_TOKEN`) definida, aparecem o botão **Analisar pela API** e a opção `--ai` (as 10 melhores abertas, nota ≥ `--ai-min-score`, sem bloqueio; só refaz se os documentos mudarem) e `--analyze ID`.

- Modelo `claude-opus-5-5` (`LICITASCANNER_AI_MODEL`), esforço `high` (`LICITASCANNER_AI_EFFORT`), saída estruturada; se o modelo recusar, a API refaz em outro modelo (`fallbacks: "default"`; `LICITASCANNER_AI_FALLBACK=0` desativa).
- Até 10 documentos e 400 mil caracteres por licitação (`LICITASCANNER_AI_MAX_CHARS`), priorizando TR, edital e minuta. PDFs digitalizados e ZIP/DOCX aparecem como não lidos.

## Bloqueios

Primeiro bloqueios, depois pontuação (manual, seção 5.4): um impedimento limita a nota a 45, abaixo do limite de alerta.

- Em todos os setores: valor estimado mais de 20× acima do teto da faixa (exceto registro de preços, em que o total soma itens disputados um a um).
- Nos setores de tecnologia: dedicação exclusiva de mão de obra, presença contínua e atendimento 24/7.
- Na ficha da IA: atestado com quantitativo alto, capital/patrimônio mínimo, índices, vistoria, amostra/POC, autorização de fabricante, certificações, garantia e prazo inviável.
- Nas empresas candidatas: CNPJ inativo e licitação exclusiva ME/EPP para empresa de porte "DEMAIS". Capital social abaixo de 10% do valor estimado (Lei 14.133, art. 69, § 4º) vira ponto a validar.

## Interface web

```bash
licitascanner --serve              # abre em http://127.0.0.1:8080
```

Pelo navegador você:

- **busca licitações** escolhendo setores, estados, faixa de valor e prazo (rápida ou completa; a busca roda em segundo plano com as mesmas regras da linha de comando);
- **filtra** por texto, situação, setor, UF, nota mínima e licitações com empresas, ordenando por nota, prazo, valor ou número de empresas;
- abre cada licitação com objeto, riscos, documentos, link do PNCP e **anotações** próprias;
- vê **bloqueios**, copia o **pedido de análise** para uma conversa com o Claude e importa a ficha de volta, e copia o **resumo de uma página** e a **ata de go/no-go** (modelos 22.1 e 22.2 do manual);
- vê as **empresas que poderiam disputar** (primeiro quem já tem contratos públicos do mesmo objeto, com os links; depois o mapa da cidade), com nota, confiança, evidências, bloqueios e o que validar, marca a situação do contato e **copia uma mensagem de primeiro contato** gerada com os dados da aba **Meu perfil**. A mensagem oferece a assessoria (nunca vitória ou acesso a órgãos), diz que a empresa participa em nome próprio e oferece a opção de não receber novos contatos. Empresas marcadas como **não contatar** ficam sem o botão em todas as licitações;
- acompanha o **funil** do manual: triada → match → contatada → qualificada → assessoria contratada → go/no-go → proposta enviada → ganha/perdida → execução → encerrada;
- vê na aba **Empresas** todos os fornecedores encontrados, agrupados, com as licitações em que aparecem.

O servidor usa o mesmo banco (`--db`) e relatório (`--output`) da busca. Etapas, anotações, contatos e perfil ficam nas tabelas `pipeline`, `company_status` e `settings`, sem alterar as oportunidades. Por padrão ele só escuta em `127.0.0.1`; para expor na rede use `--host 0.0.0.0` e defina `LICITASCANNER_WEB_PASSWORD` (HTTP Basic, qualquer usuário). `--port` muda a porta.

## Empresas que poderiam disputar

A busca de empresas roda para as **N melhores licitações abertas sem bloqueio** (`--match-top`, 40) ou para uma licitação específica (`--match ID`, ou o botão **Buscar empresas** na interface).

**1. Histórico de contratos públicos (principal).** O radar procura no PNCP contratos dos últimos 2 anos com o mesmo objeto (busca textual do próprio PNCP, com as palavras significativas do objeto ou da descrição da ficha da IA), primeiro no estado do órgão e depois no país. Fica só o que é realmente o mesmo objeto (mesmo setor pela classificação ou várias palavras em comum: "recebimento de carnês" por um banco não conta para "impressão de carnês"). Os contratos são agrupados por CNPJ. É o sinal mais forte de competência em fonte pública: a empresa já entregou aquilo a um órgão, provavelmente tem atestado e já conhece os portais. Fornecedores pessoa física ficam de fora (LGPD).

Nota (0–100): base 10, contratos semelhantes (+8 cada, até +32), contrato no último ano (+8), já atendeu órgão no mesmo estado (+15) ou região (+8), maior contrato ≥ metade do valor estimado (+10), CNPJ ativo (+15), porte ME/EPP (+5), capital social ≥ 10% do valor (+5). Bloqueios limitam a nota a 10: CNPJ inativo e licitação exclusiva para ME/EPP com empresa de porte "DEMAIS". Cada empresa traz os links dos contratos que sustentam a indicação.

A situação cadastral vem da BrasilAPI, com a ReceitaWS de reserva (3 consultas/minuto, só para as 3 melhores de cada licitação), e fica em cache no banco por 30 dias.

**2. Mapa (complemento).** Quando há menos de 5 empresas com histórico, o radar completa com estabelecimentos do setor na cidade do órgão no **Overture Maps Places** (exige o [DuckDB](https://duckdb.org/docs/installation/)) e no **OpenStreetMap/Overpass**. O OpenStreetMap exige que a aplicação se identifique: as consultas usam o User-Agent `licitascanner/<versão>`, e `LICITASCANNER_CONTACT` acrescenta um contato. Essas empresas são pistas (categoria no mapa, site, CNAE), não prova de capacidade; servem para achar quem ainda não vende ao governo. `--no-map` desliga, `--no-history` desliga o histórico.

Nenhuma das fontes prova regularidade fiscal, atestados, equipe ou habilitação: isso se confirma no edital e na conversa de qualificação com a empresa.

## Setores

A classificação usa só o objeto da contratação, comparando **palavras inteiras**. A versão Python buscava substrings, e "api" casava com "oxigenoter**api**a" e "c**api**na".

| Setor | Exemplos |
|---|---|
| `software` | desenvolvimento, sites, portais, sistemas, SaaS sob medida, APIs, IA |
| `licencas` | Microsoft 365, antivírus, Adobe, certificado digital, "10 licenças de…" |
| `hardware` | equipamentos e suprimentos de informática, impressoras, outsourcing de impressão |
| `conectividade` | links de internet, banda larga, satélite, telefonia |
| `seguranca_eletronica` | CFTV, alarmes, controle de acesso |
| `consultoria` | consultoria, assessoria, auditoria, cursos e capacitação |
| `comunicacao` | publicidade, audiovisual, redes sociais, design |
| `grafica` | impressos, banners, placas, carimbos |
| `mobiliario` | cadeiras, armários, estações de trabalho |
| `expediente` | material de expediente e papelaria |
| `limpeza` | material de limpeza e higiene, serviços de limpeza, controle de pragas |
| `alimentacao` | gêneros alimentícios, merenda, refeições, coffee break |
| `saude` | medicamentos, material médico-hospitalar, odontológico e laboratorial |
| `veiculos` | locação, manutenção, peças, pneus, combustível, máquinas pesadas |
| `manutencao_predial` | ar-condicionado, elétrica, hidráulica, combate a incêndio |
| `uniformes` | uniformes, fardamento, EPI |

Obras ficam de fora de propósito (o manual as exclui da triagem inicial). Cada setor soma pesos de termos. Termos genéricos ("suporte técnico", "hospedagem", "integração", "informática") valem pouco e **sozinhos não classificam nada**, então hotel, estágio e toner não viram software. Em empate, os setores de tecnologia vencem. Compra de licença de produto pronto vai para `licencas`, a não ser que haja trabalho sob medida (desenvolvimento, customização, migração de dados).

`tests/corpus.rs` traz mais de 100 contratações reais com o setor esperado. Ao ajustar termos em `src/classify.rs`, rode `cargo test`. Ao achar um erro de classificação, acrescente o caso ao corpus antes de corrigir.

## Pontuação

Base 40, mais até 15 pela força da classificação. Somam pontos: dispensa (+15), valor dentro da faixa priorizada (+15; fora dela, −12), menção a ME/EPP (+10) e, em tecnologia, execução remota (+10). Tiram pontos, quando aparecem no objeto ou nos documentos: certificação, patrimônio líquido, atestado, vistoria obrigatória e garantia de proposta; nos setores de tecnologia também graduação, 24/7, dedicação exclusiva, presencialidade, equipe mínima e equipe de 3+ pessoas (em compras de bens ou serviços de outros setores esses termos descrevem o órgão ou o próprio serviço). Exigências negadas ("**sem** dedicação exclusiva") não penalizam. Bloqueios limitam a nota a 45 (ver acima). A nota é triagem: confira sempre edital, habilitação, prazo e valor na página oficial.

## Alertas no WhatsApp

Usa a [WhatsApp Business Cloud API](https://developers.facebook.com/docs/whatsapp/cloud-api) oficial da Meta.

1. Crie um app em developers.facebook.com, adicione o produto WhatsApp e anote o **Phone number ID** e um **token** (para produção, um token permanente de usuário do sistema).
2. Copie `whatsapp.env.example` para `whatsapp.env` e preencha.
3. Teste sem enviar nada:
   ```bash
   licitascanner --notify-dry-run
   ```
4. Envie:
   ```bash
   set -a; . ./whatsapp.env; set +a
   licitascanner --notify
   ```

Cada oportunidade **aberta** com nota ≥ 70 (`--notify-min-score`) é enviada uma vez a cada número. O envio fica registrado na tabela `notifications`, e falhas são tentadas de novo na execução seguinte. Para não lotar o celular na primeira execução, o limite é de 10 alertas por número em cada execução (`--notify-max`). `--notify-only` envia o que já está no banco sem consultar o PNCP.

**Template.** A Meta só entrega mensagens iniciadas pela empresa como *template* aprovado, exceto nas 24 h seguintes a uma mensagem do destinatário. Sem `WHATSAPP_TEMPLATE`, o programa manda texto livre, o que serve para testes. Para uso diário, crie em WhatsApp Manager → Modelos de mensagem um template da categoria **Utilidade**, em pt_BR, com 6 variáveis no corpo, por exemplo:

```
Nova licitação ({{1}}/100): {{2}}
Valor: {{3}} · Propostas até {{4}}
Órgão: {{5}}
{{6}}
```

As variáveis são: nota, objeto, valor, data de encerramento, órgão (UF) e link. Depois de aprovado, defina `WHATSAPP_TEMPLATE` com o nome dele.

## Agendamento

Todo dia às 08:00, com alertas:

```cron
0 8 * * * cd /caminho/licitascanner && set -a && . ./whatsapp.env && set +a && ./target/release/licitascanner --notify >> radar.log 2>&1
```

Não execute duas buscas ao mesmo tempo. O banco espera até 30 s por uma gravação em andamento.

## Docker / Dokploy

A imagem é Alpine com o binário estático (musl), cerca de 15 MB. O contêiner fica no ar e roda a busca todo dia às `RUN_AT`. Banco e relatório ficam no volume `/data`.

No Dokploy: crie um serviço **Compose** apontando para este repositório (`docker-compose.yml`) e defina as variáveis na aba **Environment**:

| Variável | Padrão | Uso |
|---|---|---|
| `RUN_AT` | `08:00` | horário diário da busca (HH:MM) |
| `TZ` | `America/Sao_Paulo` | fuso do horário e das datas |
| `RUN_ON_START` | `false` | `true` roda também ao subir o contêiner |
| `LICITASCANNER_ARGS` | vazio | opções da linha de comando, ex.: `--notify --uf SP,MG` |
| `WHATSAPP_*` | vazio | as mesmas de `whatsapp.env.example` |
| `WITH_PDFTOTEXT` | `false` | `true` instala o `pdftotext` na imagem (+~30 MB) |
| `WEB` | `true` (compose) | sobe a interface web na porta 8080 do contêiner |
| `WEB_PORT` | `8080` | porta publicada no host |
| `LICITASCANNER_WEB_PASSWORD` | vazio | senha da interface; **defina sempre que o contêiner estiver na internet** |
| `ANTHROPIC_API_KEY` | vazio | opcional: ficha pela API (`--ai` em `LICITASCANNER_ARGS` e o botão na interface); sem ela, use copiar/colar |
| `LICITASCANNER_AI_MODEL` / `LICITASCANNER_AI_EFFORT` | `claude-opus-5-5` / `high` | modelo e esforço da análise |
| `LICITASCANNER_CONTACT` | vazio | contato no User-Agent das consultas ao OpenStreetMap |

Localmente:

```bash
docker compose up -d --build                             # interface em http://localhost:8080
docker compose logs -f
docker compose run --rm licitascanner --notify-dry-run   # execução única
docker compose cp licitascanner:/data/oportunidades.md .
```

## Testes

```bash
cargo test
```

## Licença

MIT
