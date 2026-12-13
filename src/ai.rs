//! Ficha de extração do edital gerada pelo Claude (API de Mensagens).
//!
//! A IA lê edital, termo de referência, minuta e anexos e devolve uma ficha
//! rastreável no formato de `docs/analise_ia.md`: cada requisito aponta o
//! documento, a página e o trecho de origem, os bloqueios vêm antes de
//! qualquer recomendação e "indeterminado" é resposta válida. A ficha é
//! rascunho para o consultor conferir; nada é enviado a órgão ou empresa.
//!
//! Não há SDK oficial da Anthropic para Rust, então a chamada é HTTP direta,
//! com streaming (respostas longas não esbarram em timeout) e saída
//! estruturada por JSON Schema.

use crate::pncp::{self, Fetch};
use crate::report::money;
use crate::store::{self, Doc, Opportunity};
use crate::text::{has_any, norm};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::time::Duration;

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
/// Extração de requisitos é trabalho sensível a erro: `high` por padrão.
const DEFAULT_EFFORT: &str = "high";
const MAX_TOKENS: u32 = 64_000;
/// Texto total enviado por licitação (~110 mil tokens).
const DEFAULT_MAX_CHARS: usize = 400_000;
const MAX_DOCUMENTS: usize = 10;
const API_VERSION: &str = "2023-06-01";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const OAUTH_BETA: &str = "oauth-2025-04-20";

#[derive(Clone, Debug)]
pub struct Config {
    base_url: String,
    api_key: Option<String>,
    auth_token: Option<String>,
    pub model: String,
    pub effort: String,
    pub max_chars: usize,
    /// `fallbacks: "default"`: se o modelo recusar, a API refaz o pedido em
    /// outro modelo recomendado na mesma chamada.
    pub fallback: bool,
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Config::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let get = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let api_key = get("ANTHROPIC_API_KEY");
        let auth_token = get("ANTHROPIC_AUTH_TOKEN");
        if api_key.is_none() && auth_token.is_none() {
            return Err("análise por IA exige ANTHROPIC_API_KEY".into());
        }
        let effort = get("LICITASCANNER_AI_EFFORT").unwrap_or_else(|| DEFAULT_EFFORT.into());
        if !["low", "medium", "high", "xhigh", "max"].contains(&effort.as_str()) {
            return Err(format!("LICITASCANNER_AI_EFFORT inválido: {effort} (low, medium, high, xhigh, max)"));
        }
        let max_chars = match get("LICITASCANNER_AI_MAX_CHARS") {
            Some(v) => v.parse().map_err(|_| "LICITASCANNER_AI_MAX_CHARS deve ser um número".to_string())?,
            None => DEFAULT_MAX_CHARS,
        };
        Ok(Config {
            base_url: get("ANTHROPIC_BASE_URL").unwrap_or_else(|| "https://api.anthropic.com".into()).trim_end_matches('/').to_string(),
            api_key,
            auth_token,
            model: get("LICITASCANNER_AI_MODEL").unwrap_or_else(|| DEFAULT_MODEL.into()),
            effort,
            max_chars,
            fallback: get("LICITASCANNER_AI_FALLBACK").is_none_or(|v| v != "0" && v != "false"),
        })
    }

    pub fn available() -> bool {
        Config::from_env().is_ok()
    }
}

/// Envio de uma requisição à API de Mensagens; os testes trocam por um dublê.
pub trait Llm {
    /// Devolve a mensagem final montada a partir do stream.
    fn send(&self, body: &Value) -> Result<Value, String>;
}

pub struct Anthropic {
    cfg: Config,
    agent: ureq::Agent,
}

impl Anthropic {
    pub fn new(cfg: Config) -> Anthropic {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20 * 60)))
            .http_status_as_error(false)
            .build()
            .into();
        Anthropic { cfg, agent }
    }
}

impl Llm for Anthropic {
    fn send(&self, body: &Value) -> Result<Value, String> {
        match self.send_once(body) {
            // Se a conta ou a plataforma não aceitar `fallbacks`, a análise
            // segue sem ele em vez de falhar.
            Err(e) if body.get("fallbacks").is_some() && e.contains("HTTP 400") && e.to_lowercase().contains("fallback") => {
                let mut plain = body.clone();
                plain.as_object_mut().map(|o| o.remove("fallbacks"));
                self.send_once(&plain)
            }
            other => other,
        }
    }
}

impl Anthropic {
    fn send_once(&self, body: &Value) -> Result<Value, String> {
        let mut betas = Vec::new();
        if body.get("fallbacks").is_some() {
            betas.push(FALLBACK_BETA);
        }
        let mut req = self.agent.post(format!("{}/v1/messages", self.cfg.base_url))
            .header("anthropic-version", API_VERSION)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream");
        if let Some(key) = &self.cfg.api_key {
            req = req.header("x-api-key", key);
        } else if let Some(token) = &self.cfg.auth_token {
            req = req.header("authorization", &format!("Bearer {token}"));
            betas.push(OAUTH_BETA);
        }
        if !betas.is_empty() {
            req = req.header("anthropic-beta", &betas.join(","));
        }
        let mut resp = req.send_json(body).map_err(|e| format!("falha de conexão com a API: {e}"))?;
        let status = resp.status().as_u16();
        let request_id = resp.headers().get("request-id").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        if !(200..300).contains(&status) {
            let err: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
            let msg = err["error"]["message"].as_str().unwrap_or("sem detalhes");
            return Err(format!("API respondeu HTTP {status}: {msg} {request_id}").trim_end().to_string());
        }
        let reader = BufReader::new(resp.body_mut().as_reader());
        let lines = reader.lines().map(|l| l.map_err(|e| e.to_string()));
        let mut msg = assemble(lines)?;
        msg["_request_id"] = Value::from(request_id);
        Ok(msg)
    }
}

/// Monta a mensagem final a partir das linhas `data:` do stream SSE.
pub fn assemble(lines: impl Iterator<Item = Result<String, String>>) -> Result<Value, String> {
    let mut msg = json!({"content": []});
    for line in lines {
        let line = line?;
        let Some(data) = line.strip_prefix("data:") else { continue };
        let Ok(ev) = serde_json::from_str::<Value>(data.trim()) else { continue };
        match ev["type"].as_str().unwrap_or_default() {
            "message_start" => {
                msg = ev["message"].clone();
                if !msg["content"].is_array() {
                    msg["content"] = json!([]);
                }
            }
            "content_block_start" => {
                if let Some(blocks) = msg["content"].as_array_mut() {
                    blocks.push(ev["content_block"].clone());
                }
            }
            "content_block_delta" => {
                let i = ev["index"].as_u64().unwrap_or(0) as usize;
                if ev["delta"]["type"] == "text_delta"
                    && let Some(block) = msg["content"].get_mut(i)
                {
                    let text = format!("{}{}", block["text"].as_str().unwrap_or_default(), ev["delta"]["text"].as_str().unwrap_or_default());
                    block["text"] = Value::from(text);
                }
            }
            "message_delta" => {
                for key in ["stop_reason", "stop_details"] {
                    if !ev["delta"][key].is_null() {
                        msg[key] = ev["delta"][key].clone();
                    }
                }
                if let Some(out) = ev["usage"]["output_tokens"].as_u64() {
                    msg["usage"]["output_tokens"] = Value::from(out);
                }
            }
            "error" => return Err(format!("erro no stream da API: {}", ev["error"]["message"].as_str().unwrap_or("sem detalhes"))),
            _ => {}
        }
    }
    if msg["stop_reason"].is_null() {
        return Err("stream da API terminou antes do fim da resposta".into());
    }
    Ok(msg)
}

/// Texto JSON da resposta. Se um modelo recusou e outro continuou, só vale
/// o que veio depois do último bloco `fallback`.
pub fn parse_response(msg: &Value) -> Result<Value, String> {
    match msg["stop_reason"].as_str().unwrap_or_default() {
        "refusal" => {
            let why = msg["stop_details"]["explanation"].as_str().unwrap_or("sem explicação");
            return Err(format!("o modelo recusou a análise: {why}"));
        }
        "max_tokens" => return Err("resposta truncada (limite de tokens); tente LICITASCANNER_AI_EFFORT menor".into()),
        _ => {}
    }
    let blocks = msg["content"].as_array().cloned().unwrap_or_default();
    let start = blocks.iter().rposition(|b| b["type"] == "fallback").map_or(0, |i| i + 1);
    let text: String = blocks[start..].iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    let ficha: Value = serde_json::from_str(text.trim()).map_err(|e| format!("resposta da IA não é JSON válido: {e}"))?;
    for key in ["resumo", "requisitos", "bloqueios", "decisao_preliminar", "lacunas"] {
        if ficha.get(key).is_none() {
            return Err(format!("ficha da IA sem o campo {key}"));
        }
    }
    Ok(ficha)
}

/// Modelo que de fato respondeu, considerando um eventual fallback.
fn served_by(msg: &Value) -> String {
    let fallback = msg["content"].as_array().into_iter().flatten().rev()
        .find(|b| b["type"] == "fallback")
        .and_then(|b| b["to"]["model"].as_str());
    fallback.or(msg["model"].as_str()).unwrap_or_default().to_string()
}

/// Termos sugeridos pela IA para reconhecer quem fornece o objeto.
pub fn search_terms(ai_json: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(ai_json).unwrap_or(Value::Null);
    v["perfil_fornecedor"]["termos_busca"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(str::to_string).take(12).collect()
}

// ---------- documentos ----------

pub struct DocText {
    pub title: String,
    pub text: String,
}

pub struct Gathered {
    pub docs: Vec<DocText>,
    /// Documentos não lidos e o motivo.
    pub skipped: Vec<String>,
    pub truncated: bool,
    pub hash: String,
}

/// Edital, termo de referência e minuta primeiro: são onde ficam habilitação,
/// execução e pagamento (manual, seção 7.1).
pub fn priority(title: &str) -> u8 {
    let t = norm(title);
    if has_any(&t, &["termo de referencia", "projeto basico"]) { 0 }
    else if has_any(&t, &["edital", "aviso", "dispensa", "contratacao direta", "pregao", "chamamento"]) { 1 }
    else if has_any(&t, &["minuta", "contrato"]) { 2 }
    else if has_any(&t, &["retifica*", "esclarecimento*", "errata", "impugnac*"]) { 3 }
    else if has_any(&t, &["anexo*", "planilha*", "modelo*", "etp", "estudo tecnico"]) { 4 }
    else { 5 }
}

/// Texto legível de um anexo, com marcas de página quando é PDF.
fn readable(raw: &[u8]) -> Result<String, &'static str> {
    if raw.starts_with(b"%PDF") {
        let text = pncp::pdf_to_text(raw).ok_or("PDF sem texto (instale o pdftotext ou o arquivo é digitalizado)")?;
        let pages: Vec<String> = text.split('\u{c}').enumerate()
            .filter(|(_, p)| !p.trim().is_empty())
            .map(|(i, p)| format!("[página {}]\n{}", i + 1, p.trim()))
            .collect();
        if pages.is_empty() { return Err("PDF sem texto extraível (provavelmente digitalizado)"); }
        return Ok(pages.join("\n\n"));
    }
    if raw.starts_with(b"PK\x03\x04") { return Err("arquivo compactado ou planilha/DOCX (não lido)"); }
    if raw.iter().take(4096).filter(|b| **b == 0).count() > 8 { return Err("formato binário não suportado"); }
    let text = String::from_utf8_lossy(raw);
    let text = if text.trim_start().starts_with('<') { strip_tags(&text) } else { text.into_owned() };
    if text.trim().is_empty() { Err("documento vazio") } else { Ok(text) }
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => { inside = true; out.push(' '); }
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// FNV-1a 64: detecta documento novo ou retificado sem dependência extra.
fn fnv(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.bytes().chain(std::iter::once(0)) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

pub fn gather(f: &dyn Fetch, documents: &[Doc], max_chars: usize) -> Gathered {
    let mut ordered: Vec<&Doc> = documents.iter().filter(|d| !d.url.is_empty()).collect();
    ordered.sort_by_key(|d| priority(&d.title));
    let mut out = Gathered { docs: Vec::new(), skipped: Vec::new(), truncated: false, hash: String::new() };
    let mut budget = max_chars;
    for d in ordered.into_iter().take(MAX_DOCUMENTS) {
        if budget == 0 {
            out.truncated = true;
            out.skipped.push(format!("{}: limite de texto atingido", d.title));
            continue;
        }
        let raw = match f.get_bytes(&d.url) {
            Ok(raw) => raw,
            Err(e) => { out.skipped.push(format!("{}: download falhou ({e})", d.title)); continue; }
        };
        match readable(&raw) {
            Ok(text) => {
                let mut text: String = text;
                if text.chars().count() > budget {
                    text = text.chars().take(budget).collect();
                    text.push_str("\n[TEXTO CORTADO AQUI POR LIMITE DE TAMANHO]");
                    out.truncated = true;
                }
                budget = budget.saturating_sub(text.chars().count());
                out.docs.push(DocText { title: d.title.clone(), text });
            }
            Err(why) => out.skipped.push(format!("{}: {why}", d.title)),
        }
    }
    let parts: Vec<&str> = out.docs.iter().flat_map(|d| [d.title.as_str(), d.text.as_str()]).collect();
    out.hash = fnv(&parts);
    out
}

// ---------- requisição ----------

const SYSTEM: &str = include_str!("ai_system.md");

fn source_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "required": ["documento", "pagina", "trecho"],
        "properties": {
            "documento": {"type": "string", "description": "Título do documento de origem, como aparece em <documento titulo>"},
            "pagina": {"type": "string", "description": "Número da página ([página N]) ou vazio se não houver marca"},
            "trecho": {"type": "string", "description": "Citação literal curta (até ~300 caracteres) que sustenta a afirmação"}
        }
    })
}

fn string_enum(values: &[&str]) -> Value {
    json!({"type": "string", "enum": values})
}

/// Esquema da ficha. Objetos fechados e todos os campos obrigatórios, como
/// exige a saída estruturada; o que não estiver no texto vira "" ou
/// "indeterminado", nunca palpite.
pub fn schema() -> Value {
    let src = source_schema();
    let s = json!({"type": "string"});
    json!({
        "type": "object", "additionalProperties": false,
        "required": ["resumo", "objeto", "participacao", "julgamento", "prazos", "valor", "execucao", "requisitos",
                     "bloqueios", "riscos", "recebimento", "perfil_fornecedor", "decisao_preliminar", "justificativa",
                     "lacunas", "confianca"],
        "properties": {
            "resumo": {"type": "string", "description": "Duas a quatro frases: o que se compra, de quem, onde e o ponto de atenção principal"},
            "objeto": {"type": "object", "additionalProperties": false, "required": ["descricao", "itens"], "properties": {
                "descricao": s,
                "itens": {"type": "array", "items": {"type": "object", "additionalProperties": false,
                    "required": ["descricao", "quantidade", "unidade", "lote"],
                    "properties": {"descricao": s, "quantidade": s, "unidade": s, "lote": s}}}
            }},
            "participacao": {"type": "object", "additionalProperties": false,
                "required": ["me_epp", "consorcio", "subcontratacao", "observacoes"], "properties": {
                "me_epp": string_enum(&["exclusiva", "cota_reservada", "preferencia_desempate", "sem_beneficio", "indeterminado"]),
                "consorcio": string_enum(&["permitido", "vedado", "indeterminado"]),
                "subcontratacao": string_enum(&["permitida", "parcial", "vedada", "indeterminado"]),
                "observacoes": s
            }},
            "julgamento": {"type": "object", "additionalProperties": false, "required": ["criterio", "adjudicacao", "modo_disputa"], "properties": {
                "criterio": string_enum(&["menor_preco", "maior_desconto", "tecnica_e_preco", "melhor_tecnica", "outro", "indeterminado"]),
                "adjudicacao": string_enum(&["item", "lote_grupo", "global", "indeterminado"]),
                "modo_disputa": s
            }},
            "prazos": {"type": "array", "items": {"type": "object", "additionalProperties": false,
                "required": ["evento", "data_hora", "fonte"],
                "properties": {"evento": s, "data_hora": {"type": "string", "description": "AAAA-MM-DDTHH:MM no horário do edital, ou vazio"}, "fonte": src}}},
            "valor": {"type": "object", "additionalProperties": false, "required": ["estimado", "sigiloso", "observacoes"], "properties": {
                "estimado": {"type": "string", "description": "Valor total estimado como no texto, ou vazio"},
                "sigiloso": string_enum(&["sim", "nao", "indeterminado"]),
                "observacoes": s
            }},
            "execucao": {"type": "object", "additionalProperties": false,
                "required": ["local", "remoto", "prazo_execucao", "vigencia", "sla", "equipe"], "properties": {
                "local": s, "remoto": string_enum(&["sim", "nao", "parcial", "indeterminado"]),
                "prazo_execucao": s, "vigencia": s, "sla": s, "equipe": s
            }},
            "requisitos": {"type": "array", "items": {"type": "object", "additionalProperties": false,
                "required": ["categoria", "descricao", "obrigatorio", "fonte"], "properties": {
                "categoria": string_enum(&["juridica", "fiscal_social_trabalhista", "tecnica", "economico_financeira", "produto", "execucao", "proposta", "outro"]),
                "descricao": s, "obrigatorio": {"type": "boolean"}, "fonte": src
            }}},
            "bloqueios": {"type": "array", "description": "Exigências que tendem a impedir uma empresa pequena de participar ou executar", "items": {
                "type": "object", "additionalProperties": false, "required": ["tipo", "descricao", "fonte"], "properties": {
                "tipo": string_enum(&["atestado_quantitativo", "capital_patrimonio", "indices_contabeis", "equipe_dedicada", "presencial_continuo",
                                      "vistoria", "amostra_poc", "fabricante_autorizacao", "certificacao_registro", "garantia", "prazo_inviavel", "outro"]),
                "descricao": s, "fonte": src
            }}},
            "riscos": {"type": "array", "items": {"type": "object", "additionalProperties": false,
                "required": ["descricao", "severidade", "fonte"], "properties": {
                "descricao": s, "severidade": string_enum(&["alta", "media", "baixa"]), "fonte": src
            }}},
            "recebimento": {"type": "object", "additionalProperties": false,
                "required": ["condicoes_pagamento", "prazo_pagamento", "garantia_contratual", "reajuste"], "properties": {
                "condicoes_pagamento": s, "prazo_pagamento": s, "garantia_contratual": s, "reajuste": s
            }},
            "perfil_fornecedor": {"type": "object", "additionalProperties": false,
                "required": ["descricao", "termos_busca", "capacidades_obrigatorias"], "properties": {
                "descricao": {"type": "string", "description": "Que tipo de empresa consegue fornecer e executar isto"},
                "termos_busca": {"type": "array", "items": s, "description": "3 a 10 palavras ou expressões curtas que apareceriam no site ou na atividade de um fornecedor real"},
                "capacidades_obrigatorias": {"type": "array", "items": s}
            }},
            "decisao_preliminar": string_enum(&["avancar", "condicional", "descartar", "indeterminado"]),
            "justificativa": s,
            "lacunas": {"type": "array", "items": s, "description": "O que o consultor precisa confirmar antes de recomendar a participação"},
            "confianca": string_enum(&["alta", "media", "baixa"])
        }
    })
}

/// Valores da faixa atendida pelos clientes-alvo, para calibrar bloqueios.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub min_value: f64,
    pub max_value: f64,
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

fn licitacao_block(o: &Opportunity, target: Target, today: &str) -> String {
    format!(
        "Data de hoje: {today}\nFaixa de valor que os clientes-alvo atendem: {} a {}\n\n<licitacao>\nID PNCP: {}\nÓrgão: {}\nLocal: {} / {}\nModalidade: {}\nValor estimado (API): {}\nPublicação: {}\nEncerramento das propostas (API): {}\nLink: {}\nObjeto (API): {}\n</licitacao>\n",
        money(target.min_value), money(target.max_value), o.id, o.agency, o.city, o.uf, o.modality, money(o.value),
        o.published, o.closes, o.url, o.object_text
    )
}

/// Dados da licitação e texto dos documentos já baixados.
fn user_message(o: &Opportunity, g: &Gathered, target: Target, today: &str) -> String {
    let mut user = licitacao_block(o, target, today);
    if g.docs.is_empty() {
        user.push_str("\nNenhum documento legível foi obtido. Analise só os dados acima e marque como indeterminado tudo o que depende do edital.\n");
    }
    for d in &g.docs {
        user.push_str(&format!("\n<documento titulo=\"{}\">\n{}\n</documento>\n", escape_attr(&d.title), d.text));
    }
    if !g.skipped.is_empty() {
        user.push_str(&format!("\nDocumentos não lidos: {}\n", g.skipped.join("; ")));
    }
    if g.truncated {
        user.push_str("\nAtenção: parte do texto foi cortada por limite de tamanho; registre isso nas lacunas.\n");
    }
    user.push_str("\nPreencha a ficha de extração desta licitação.");
    user
}

/// Pedido para colar numa conversa com o Claude, sem usar a API: as mesmas
/// instruções, o esquema da ficha e a licitação. Sem `g`, vão só os links
/// dos documentos para a conversa abrir; com `g`, vai o texto extraído.
pub fn chat_prompt(o: &Opportunity, g: Option<&Gathered>, target: Target, today: &str) -> String {
    let schema = serde_json::to_string_pretty(&schema()).unwrap_or_default();
    let mut out = format!(
        "{SYSTEM}\nResponda somente com um objeto JSON válido, sem texto antes ou depois e sem bloco de código, \
         seguindo exatamente este JSON Schema (todos os campos são obrigatórios; use \"\" ou \"indeterminado\" quando não souber):\n\n\
         {schema}\n\n---\n\n"
    );
    match g {
        Some(g) => out.push_str(&user_message(o, g, target, today)),
        None => {
            out.push_str(&licitacao_block(o, target, today));
            let docs: Vec<String> = o.documents.iter().filter(|d| !d.url.is_empty()).map(|d| format!("- {}: {}", d.title, d.url)).collect();
            if docs.is_empty() {
                out.push_str("\nO portal não informou documentos. Analise os dados acima e a página do PNCP; marque como indeterminado o que depende do edital.\n");
            } else {
                out.push_str(&format!(
                    "\nDocumentos (abra e leia cada um; use o título abaixo como \"documento\" e o número da página do PDF como \"pagina\"). \
                     Se não conseguir abrir algum, registre isso em lacunas e marque como indeterminado o que depende dele; não suponha o conteúdo.\n{}\n",
                    docs.join("\n")
                ));
            }
            out.push_str("\nPreencha a ficha de extração desta licitação.");
        }
    }
    out
}

/// Aceita a resposta colada com texto em volta ou dentro de bloco de código.
pub fn extract_json(raw: &str) -> Result<Value, String> {
    let (Some(start), Some(end)) = (raw.find('{'), raw.rfind('}')) else {
        return Err("não encontrei um objeto JSON no texto colado".into());
    };
    if end < start {
        return Err("não encontrei um objeto JSON no texto colado".into());
    }
    serde_json::from_str(&raw[start..=end]).map_err(|e| format!("o JSON colado é inválido: {e}"))
}

/// Confere a ficha colada; sem saída estruturada, a conversa pode errar o formato.
pub fn validate(ficha: &Value) -> Result<(), String> {
    for key in ["resumo", "decisao_preliminar"] {
        if !ficha[key].is_string() {
            return Err(format!("a ficha precisa do campo de texto {key}"));
        }
    }
    for key in ["requisitos", "bloqueios", "lacunas"] {
        if !ficha[key].is_array() {
            return Err(format!("a ficha precisa da lista {key}"));
        }
    }
    let decision = ficha["decisao_preliminar"].as_str().unwrap_or_default();
    if !["avancar", "condicional", "descartar", "indeterminado"].contains(&decision) {
        return Err(format!("decisao_preliminar inválida: {decision}"));
    }
    Ok(())
}

/// Grava a ficha colada de uma conversa.
pub fn import(db: &Connection, id: &str, raw: &str, now: &str) -> Result<Value, String> {
    if store::get(db, id).map_err(|e| e.to_string())?.is_none() {
        return Err(format!("licitação {id} não está no banco"));
    }
    let ficha = extract_json(raw)?;
    validate(&ficha)?;
    let meta = json!({"model": "conversa com o Claude (colada)", "source": "manual", "at": now, "error": ""});
    store::set_ai(db, id, &ficha.to_string(), &meta.to_string()).map_err(|e| e.to_string())?;
    Ok(ficha)
}

pub fn request_body(cfg: &Config, o: &Opportunity, g: &Gathered, target: Target, today: &str) -> Value {
    let user = user_message(o, g, target, today);
    let mut body = json!({
        "model": cfg.model,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "thinking": {"type": "adaptive"},
        "output_config": {"effort": cfg.effort, "format": {"type": "json_schema", "schema": schema()}},
        "system": SYSTEM,
        "messages": [{"role": "user", "content": user}],
    });
    if cfg.fallback {
        body["fallbacks"] = Value::from("default");
    }
    body
}

// ---------- orquestração ----------

pub enum Outcome {
    Analyzed,
    /// Documentos iguais aos da última análise bem-sucedida.
    Unchanged,
}

fn meta(o: &Opportunity) -> Value {
    serde_json::from_str(&o.ai_meta).unwrap_or_else(|_| json!({}))
}

/// Analisa uma licitação e grava a ficha. `force` refaz mesmo sem mudança
/// nos documentos. Em erro, a ficha anterior é mantida e o erro registrado.
#[allow(clippy::too_many_arguments)]
pub fn analyze(db: &Connection, f: &dyn Fetch, llm: &dyn Llm, cfg: &Config, id: &str, target: Target, force: bool, now: &str)
    -> Result<Outcome, String> {
    let o = store::get(db, id).map_err(|e| e.to_string())?.ok_or_else(|| format!("licitação {id} não está no banco"))?;
    let g = gather(f, &o.documents, cfg.max_chars);
    let previous = meta(&o);
    if !force && !o.ai_json.is_empty() && previous["docs_hash"] == g.hash.as_str() && previous["error"].as_str().unwrap_or_default().is_empty() {
        return Ok(Outcome::Unchanged);
    }
    let body = request_body(cfg, &o, &g, target, &now[..now.len().min(10)]);
    let mut record = json!({
        "model": cfg.model, "at": now, "docs_hash": g.hash,
        "documents": g.docs.iter().map(|d| d.title.clone()).collect::<Vec<_>>(),
        "skipped": g.skipped, "truncated": g.truncated, "error": "",
    });
    let result = llm.send(&body).and_then(|msg| {
        record["served_by"] = Value::from(served_by(&msg));
        record["usage"] = json!({"input": msg["usage"]["input_tokens"], "output": msg["usage"]["output_tokens"]});
        record["request_id"] = msg["_request_id"].clone();
        parse_response(&msg)
    });
    match result {
        Ok(ficha) => {
            store::set_ai(db, id, &ficha.to_string(), &record.to_string()).map_err(|e| e.to_string())?;
            Ok(Outcome::Analyzed)
        }
        Err(e) => {
            record["error"] = Value::from(e.clone());
            store::set_ai(db, id, &o.ai_json, &record.to_string()).map_err(|e| e.to_string())?;
            Err(e)
        }
    }
}

/// Licitações abertas que merecem análise, melhor nota primeiro. Bloqueadas
/// pelas regras ficam de fora: a IA não deve gastar com no-go provável.
pub fn candidates(db: &Connection, min_score: u8) -> rusqlite::Result<Vec<String>> {
    let mut rows = store::all(db)?;
    rows.retain(|o| o.status == "aberta" && o.score >= min_score && o.blockers.is_empty());
    rows.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.closes.cmp(&b.closes)));
    Ok(rows.into_iter().map(|o| o.id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pncp::tests::Fake;
    use std::cell::RefCell;

    fn cfg() -> Config {
        Config::from_lookup(|k| (k == "ANTHROPIC_API_KEY").then(|| "sk-test".to_string())).unwrap()
    }

    struct FakeLlm {
        reply: Value,
        bodies: RefCell<Vec<Value>>,
    }

    impl Llm for FakeLlm {
        fn send(&self, body: &Value) -> Result<Value, String> {
            self.bodies.borrow_mut().push(body.clone());
            Ok(self.reply.clone())
        }
    }

    fn ficha() -> Value {
        json!({"resumo": "Compra de software", "requisitos": [], "bloqueios": [], "decisao_preliminar": "avancar",
               "lacunas": ["confirmar atestado"], "perfil_fornecedor": {"termos_busca": ["sistema web", "api"]}})
    }

    fn message(text: &str) -> Value {
        json!({"model": "claude-opus-5-5", "stop_reason": "end_turn", "usage": {"input_tokens": 10, "output_tokens": 5},
               "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": text}]})
    }

    #[test]
    fn config_requires_a_key_and_valid_effort() {
        assert!(Config::from_lookup(|_| None).is_err());
        let c = cfg();
        assert_eq!(c.model, DEFAULT_MODEL);
        assert_eq!(c.effort, "high");
        assert!(c.fallback);
        let bad = Config::from_lookup(|k| match k { "ANTHROPIC_API_KEY" => Some("k".into()), "LICITASCANNER_AI_EFFORT" => Some("turbo".into()), _ => None });
        assert!(bad.is_err());
    }

    #[test]
    fn assembles_streamed_message() {
        let lines = [
            r#"event: message_start"#,
            r#"data: {"type":"message_start","message":{"model":"claude-opus-5-5","content":[],"usage":{"input_tokens":12}}}"#,
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"{\"a\":"}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"1}"}}"#,
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#,
            r#"data: {"type":"message_stop"}"#,
        ];
        let msg = assemble(lines.iter().map(|l| Ok(l.to_string()))).unwrap();
        assert_eq!(msg["content"][1]["text"], "{\"a\":1}");
        assert_eq!(msg["stop_reason"], "end_turn");
        assert_eq!(msg["usage"]["output_tokens"], 7);
        assert!(assemble(lines[..5].iter().map(|l| Ok(l.to_string()))).is_err(), "stream incompleto");
    }

    #[test]
    fn parses_only_text_after_fallback() {
        let msg = json!({"stop_reason": "end_turn", "content": [
            {"type": "text", "text": "{\"parcial"},
            {"type": "fallback", "from": {"model": "a"}, "to": {"model": "claude-opus-4-8"}},
            {"type": "text", "text": ficha().to_string()}]});
        assert_eq!(parse_response(&msg).unwrap()["decisao_preliminar"], "avancar");
        assert_eq!(served_by(&msg), "claude-opus-4-8");
    }

    #[test]
    fn rejects_refusal_truncation_and_incomplete_ficha() {
        assert!(parse_response(&json!({"stop_reason": "refusal", "content": []})).unwrap_err().contains("recusou"));
        assert!(parse_response(&json!({"stop_reason": "max_tokens", "content": []})).unwrap_err().contains("truncada"));
        assert!(parse_response(&message("{\"resumo\": \"x\"}")).unwrap_err().contains("campo"));
    }

    #[test]
    fn readable_marks_pages_and_skips_binaries() {
        assert!(readable(b"PK\x03\x04zip").is_err());
        assert_eq!(readable(b"<html><body><p>Edital</p></body></html>").unwrap(), "Edital");
        assert!(readable(&[0u8; 100]).is_err());
    }

    #[test]
    fn documents_are_prioritized() {
        assert!(priority("Termo de Referência") < priority("Edital"));
        assert!(priority("Edital") < priority("Minuta do contrato"));
        assert!(priority("Anexo II") < priority("Foto"));
    }

    #[test]
    fn body_uses_structured_output_and_fallback() {
        let o = Opportunity { id: "1".into(), title: "t".into(), agency: "Prefeitura".into(), uf: "SP".into(), city: "Campinas".into(),
            object_text: "Desenvolvimento de sistema".into(), value: 30_000.0, modality: "Dispensa".into(), published: String::new(),
            closes: "2026-10-20".into(), url: "https://pncp.gov.br/x".into(), sector: "software".into(), documents: Vec::new(),
            analysis: String::new(), score: 80, status: "aberta".into(), blockers: Vec::new(), company_matches: Vec::new(),
            ai_json: String::new(), ai_meta: String::new() };
        let g = Gathered { docs: vec![DocText { title: "Edital \"1\"".into(), text: "[página 1]\nhabilitação".into() }], skipped: vec!["Anexo: zip".into()], truncated: true, hash: "h".into() };
        let b = request_body(&cfg(), &o, &g, Target { min_value: 5000.0, max_value: 60000.0 }, "2026-10-15");
        assert_eq!(b["model"], DEFAULT_MODEL);
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["fallbacks"], "default");
        assert!(b.get("temperature").is_none());
        let user = b["messages"][0]["content"].as_str().unwrap();
        assert!(user.contains("titulo=\"Edital &quot;1&quot;\""));
        assert!(user.contains("Documentos não lidos: Anexo: zip"));
        assert!(user.contains("cortada"));
    }

    #[test]
    fn chat_prompt_has_schema_and_links() {
        let mut o = store::tests_support::opportunity();
        o.documents = vec![Doc { title: "Edital".into(), url: "https://pncp.gov.br/pncp-api/v1/arquivos/1".into() }];
        let t = Target { min_value: 5000.0, max_value: 60000.0 };
        let p = chat_prompt(&o, None, t, "2026-10-15");
        assert!(p.contains("\"decisao_preliminar\""), "esquema ausente");
        assert!(p.contains("- Edital: https://pncp.gov.br/pncp-api/v1/arquivos/1"));
        assert!(p.contains("Responda somente com um objeto JSON"));
        let g = Gathered { docs: vec![DocText { title: "Edital".into(), text: "[página 1]\nhabilitação".into() }], skipped: Vec::new(), truncated: false, hash: String::new() };
        assert!(chat_prompt(&o, Some(&g), t, "2026-10-15").contains("<documento titulo=\"Edital\">"));
    }

    #[test]
    fn imports_pasted_ficha() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        store::upsert(&db, &store::tests_support::opportunity(), "n").unwrap();
        let pasted = format!("Aqui está a ficha:\n```json\n{}\n```", ficha());
        import(&db, "1", &pasted, "2026-10-15T10:00:00").unwrap();
        let o = store::get(&db, "1").unwrap().unwrap();
        assert!(o.ai_json.contains("avancar") && o.ai_meta.contains("manual"));
        assert!(import(&db, "1", "{\"resumo\": \"x\"}", "t").unwrap_err().contains("decisao_preliminar"));
        assert!(import(&db, "1", "sem json", "t").is_err());
        assert!(import(&db, "nada", &ficha().to_string(), "t").is_err());
    }

    #[test]
    fn schema_objects_are_closed() {
        fn check(v: &Value, path: &str) {
            if v["type"] == "object" {
                assert_eq!(v["additionalProperties"], false, "{path}");
                let props: Vec<&String> = v["properties"].as_object().unwrap().keys().collect();
                let req: Vec<&str> = v["required"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
                for p in &props { assert!(req.contains(&p.as_str()), "{path}.{p} não é obrigatório"); }
                for (k, child) in v["properties"].as_object().unwrap() { check(child, &format!("{path}.{k}")); }
            }
            if v["type"] == "array" { check(&v["items"], &format!("{path}[]")); }
        }
        check(&schema(), "ficha");
    }

    #[test]
    fn analyze_saves_ficha_and_skips_unchanged_documents() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        db.execute("INSERT INTO opportunities (id,title,agency,uf,object_text,value,modality,published,closes,url,sector,documents_json,score,status,updated_at)
                    VALUES ('1','t','a','SP','obj',1,'m','p','c','u','software','[{\"title\":\"Edital\",\"url\":\"https://e.test\"}]',80,'aberta','n')", []).unwrap();
        let fetch = Fake::new(|_| Ok(Value::Null));
        let llm = FakeLlm { reply: message(&ficha().to_string()), bodies: RefCell::new(Vec::new()) };
        let target = Target { min_value: 0.0, max_value: 1.0 };
        assert!(matches!(analyze(&db, &fetch, &llm, &cfg(), "1", target, false, "2026-10-15T10:00:00").unwrap(), Outcome::Analyzed));
        let o = store::get(&db, "1").unwrap().unwrap();
        assert_eq!(search_terms(&o.ai_json), vec!["sistema web", "api"]);
        assert!(o.ai_meta.contains("claude-opus-5-5"));
        assert!(matches!(analyze(&db, &fetch, &llm, &cfg(), "1", target, false, "2026-10-15T11:00:00").unwrap(), Outcome::Unchanged));
        assert!(matches!(analyze(&db, &fetch, &llm, &cfg(), "1", target, true, "2026-10-15T12:00:00").unwrap(), Outcome::Analyzed));
        assert_eq!(llm.bodies.borrow().len(), 2);
    }

    #[test]
    fn failed_analysis_keeps_previous_ficha() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        db.execute("INSERT INTO opportunities (id,title,agency,uf,object_text,value,modality,published,closes,url,sector,score,status,updated_at,ai_json)
                    VALUES ('1','t','a','SP','obj',1,'m','p','c','u','software',80,'aberta','n','{\"resumo\":\"antiga\"}')", []).unwrap();
        let fetch = Fake::new(|_| Ok(Value::Null));
        let llm = FakeLlm { reply: json!({"stop_reason": "refusal", "content": []}), bodies: RefCell::new(Vec::new()) };
        assert!(analyze(&db, &fetch, &llm, &cfg(), "1", Target { min_value: 0.0, max_value: 1.0 }, true, "2026-10-15T10:00:00").is_err());
        let o = store::get(&db, "1").unwrap().unwrap();
        assert!(o.ai_json.contains("antiga"));
        assert!(o.ai_meta.contains("recusou"));
    }
}
