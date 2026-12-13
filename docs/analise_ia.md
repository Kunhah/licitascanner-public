# Especificação da análise de licitações por IA

Base: `Manual_operacional_licitacoes.txt` (15/10/2026) e decisões de modelo de negócio.
O escopo **não** se limita a licenciamento de software: vale para qualquer setor que o radar
classificar. O capítulo 16 do manual (licenciamento) é um caso especial de checagem de canal/fabricante.

Implementação: `src/ai.rs` (pedido para colar numa conversa, importação da resposta,
esquema JSON da ficha e chamada opcional à API) e `src/ai_system.md` (prompt de sistema).
O fluxo padrão é manual: copiar o pedido, colar numa conversa com o Claude, colar a ficha de volta. A ficha é salva em `opportunities.ai_json`;
modelo, data, documentos lidos/ignorados e erro ficam em `ai_meta`.

## Papel da IA

A IA apoia a decisão; não decide. Ela lê edital, TR, minuta, anexos e retificações e produz uma
ficha rastreável. A decisão de participar, preço, piso, lances, declarações, assinatura e execução
pertencem à empresa licitante. Ninguém envia proposta porque a IA aprovou (human-in-the-loop).

## Regras de extração

- Cada requisito aponta para documento + página/trecho de origem. Sem trecho, não afirme.
- Quando o texto não permitir concluir, responda "não sei" / `indeterminado`. Nunca invente.
- Retificações e esclarecimentos prevalecem sobre o edital original; recalcule prazos.
- Guarde datas em UTC com o fuso original.

## Ficha de extração (saída obrigatória)

| Campo | Conteúdo |
|---|---|
| Identificação | órgão, UASG/unidade, processo, modalidade, ID PNCP, link, portal |
| Objeto | o que será entregue: itens, lotes/grupos, quantidades, unidades, CATMAT/CATSER, marcas/SKU |
| Participação | ME/EPP (exclusiva, cota, preferência), consórcio, subcontratação, restrições |
| Julgamento | menor preço / maior desconto / técnica e preço; por item, grupo ou global; modo de disputa |
| Prazos | esclarecimento, impugnação, proposta, sessão, amostra/POC, entrega, vigência |
| Valor | estimado total e por item; orçamento sigiloso? |
| Execução | local, remoto/presencial, SLA, equipe, dedicação exclusiva, vistoria |
| Habilitação | jurídica, fiscal/social/trabalhista, técnica (atestados: objeto e quantidade mínima), econômico-financeira (índices, patrimônio/capital) |
| Prova do produto | catálogo, part number, declaração/autorização do fabricante, amostra, POC |
| Recebimento | medição, aceite, prazo de pagamento, retenções, glosas, garantia contratual |
| Riscos | multas, SLA, câmbio, volume incerto (ARP não garante pedido), propriedade intelectual |

## Match empresa × licitação: bloqueios antes da pontuação

Uma média nunca esconde um impedimento. Qualquer bloqueio confirmado = **no-go**, salvo se
esclarecimento/impugnação ou documento preexistente puder resolver legalmente a tempo.

Bloqueios típicos:
- empresa não fornece exatamente o item/serviço (CNAE compatível **não** prova capacidade);
- licitação não aceita mais propostas;
- atestado obrigatório ausente ou abaixo do quantitativo;
- prazo, local ou logística inviáveis;
- requisito econômico-financeiro que a empresa não atende;
- valor estimado incompatível com capacidade/capital de giro da empresa;
- fabricante exige autorização/revenda que a empresa não tem.

Pontuação (após bloqueios):

| Dimensão | Peso | Evidência |
|---|---|---|
| Objeto/portfólio | 25% | SKU, serviço, catálogo, case |
| Qualificação técnica | 25% | atestado, certificação, equipe |
| Operação e prazo | 15% | estoque, implantação, cobertura regional |
| Preço e caixa | 15% | cotação, margem, capital de giro |
| Documentos | 10% | SICAF, certidões, índices |
| Estratégia | 10% | concorrência, histórico de vencedores |

Saída do match: score, decisão preliminar (avançar / condicional / descartar), até 5 evidências,
até 3 lacunas a validar, documentos-fonte e nível de confiança.

## Resumo de uma página (para contato com a empresa)

Identificação · objeto em 2 linhas · valor/itens · por que combina (3 evidências) · bloqueios ·
lacunas · preço/caixa · prazos · recomendação · próxima ação (responsável + data).

## Limites que a IA deve respeitar ao redigir textos

Modelo do negócio: **consultoria de bastidores**, não representação comercial (Lei 4.886/1965).

- A mensagem de contato oferece a *assessoria* do consultor; nunca oferece os produtos da empresa
  em nome dela, nem promete vitória, acesso privilegiado ou pagamento garantido.
- Sempre deixar explícito: "a empresa participa e executa em seu próprio nome".
- Nunca sugerir preço combinado, concorrente fictício, divisão de lotes, documento alterado,
  declaração ME/EPP não confirmada ou lance abaixo do custo.
- Contato individual, para canal comercial público, com identificação, motivo e opção de não
  receber novos contatos (LGPD, legítimo interesse com minimização). Nada de disparo em massa.
- Se houver sinal de pedido antiético do cliente, sinalizar como "sinal de parada".

## Validação antes de apresentar uma oportunidade como viável

A ficha gerada pela IA é rascunho. O operador confere manualmente edital, TR, minuta e anexos
antes de contatar qualquer empresa.
