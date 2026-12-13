//! Empresas com histórico: quem já assinou contratos públicos do mesmo objeto.
//!
//! É o sinal mais forte de competência disponível em fonte pública (manual,
//! seção 8.1): a empresa já entregou aquilo a um órgão, provavelmente tem
//! atestado de capacidade técnica, já tem cadastro nos portais e o valor dos
//! contratos mostra o porte que consegue executar. Usa a busca textual do
//! PNCP, a mesma do site, que devolve o fornecedor de cada contrato.
//!
//! Só pessoas jurídicas entram: fornecedor pessoa física é dado pessoal e
//! não serve à prospecção (LGPD, minimização).

use crate::classify::{classify, Sector};
use crate::pncp::{pick_f64, pick_str, Fetch};
use crate::report::money;
use crate::store::{self, CompanyMatch, Doc, Opportunity};
use crate::suppliers::{legal_from_json, LegalProfile};
use crate::text::{has_any, norm};
use chrono::NaiveDate;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;

const SEARCH: &str = "https://pncp.gov.br/api/search/";
const APP: &str = "https://pncp.gov.br/app";
const BRASILAPI: &str = "https://brasilapi.com.br/api/cnpj/v1";
/// Reserva quando a BrasilAPI cai; o plano gratuito aceita 3 consultas/minuto.
const RECEITAWS: &str = "https://receitaws.com.br/v1/cnpj";
#[cfg(not(test))]
const RECEITAWS_PAUSE: std::time::Duration = std::time::Duration::from_secs(21);
#[cfg(test)]
const RECEITAWS_PAUSE: std::time::Duration = std::time::Duration::ZERO;
/// Consultas à reserva por licitação: só as empresas mais bem colocadas.
const RECEITAWS_PER_TENDER: usize = 3;
const PAGE_SIZE: u32 = 100;
/// Contratos assinados há mais tempo que isso não contam.
const MAX_AGE_DAYS: i64 = 730;
/// Perfis da Receita revalidados depois desse prazo.
const CNPJ_TTL_DAYS: i64 = 30;
/// Empresas enriquecidas na BrasilAPI por licitação (limite de requisições).
const ENRICH: usize = 15;

/// Palavras que não descrevem o objeto e só restringiriam a busca (que é E).
const STOP: &[&str] = &[
    "a", "o", "as", "os", "de", "da", "do", "das", "dos", "e", "em", "no", "na", "nos", "nas", "para", "por", "com", "sem",
    "ao", "aos", "um", "uma", "que", "se", "ou", "conforme", "objeto", "presente", "aquisicao", "aquisicoes", "contratacao",
    "contratacoes", "empresa", "empresas", "especializada", "especializadas", "prestacao", "servico", "servicos", "fornecimento",
    "material", "materiais", "atender", "atendimento", "necessidades", "necessidade", "demanda", "demandas", "municipio",
    "municipal", "secretaria", "prefeitura", "estado", "unidade", "unidades", "eventual", "eventuais", "futura", "futuras",
    "registro", "precos", "preco", "termo", "referencia", "edital", "anexo", "exercicio", "destinado", "destinados",
    "destinada", "destinadas", "visando", "durante", "periodo", "meses", "dias", "ano", "anos", "conforme", "especificacoes",
    "condicoes", "exigencias", "estabelecidas", "quantidades", "tipo", "diversos", "diversas", "geral", "uso", "portal",
    "compras", "publicas", "licitanet", "dispensa", "eletronica", "pregao", "processo", "item", "itens", "lote", "lotes",
    "deste", "desta", "neste", "nesta", "sua", "seu", "suas", "seus", "bem", "como", "outros", "outras", "demais",
    "constitui", "presente", "despesa", "referente", "solicito", "solicitacao", "pessoa", "juridica", "objetivo",
    "garantir", "visando", "mediante", "inclusive", "incluindo",
    // Texto padrão de credenciamento: casaria qualquer credenciamento com qualquer outro.
    "credenciamento", "credenciar", "chamamento", "chamada", "pessoas", "fisicas", "fisica", "juridicas", "interessados",
    "interessadas", "especializados", "profissionais", "ramo", "pertinente", "carater", "exclusividade", "procedimento",
    "aptos", "aptas", "habilitados", "demanda", "sob", "publico", "publica",
];

/// Palavras significativas do objeto, na ordem em que aparecem.
pub fn keywords(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in norm(text).split_whitespace() {
        if w.len() < 3 || w.chars().all(|c| c.is_ascii_digit()) || STOP.contains(&w) || out.iter().any(|x| x == w) {
            continue;
        }
        out.push(w.to_string());
    }
    out
}

pub fn region(uf: &str) -> &'static [&'static str] {
    const REGIONS: [&[&str]; 5] = [
        &["AC", "AM", "AP", "PA", "RO", "RR", "TO"],
        &["AL", "BA", "CE", "MA", "PB", "PE", "PI", "RN", "SE"],
        &["DF", "GO", "MS", "MT"],
        &["ES", "MG", "RJ", "SP"],
        &["PR", "RS", "SC"],
    ];
    REGIONS.into_iter().find(|r| r.contains(&uf)).unwrap_or(&[])
}

#[derive(Clone, Debug, PartialEq)]
pub struct PastContract {
    pub supplier_cnpj: String,
    pub supplier_name: String,
    pub description: String,
    pub value: f64,
    pub signed: String,
    pub agency: String,
    pub uf: String,
    pub url: String,
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn parse_item(v: &Value) -> Option<PastContract> {
    if pick_str(v, &["fornecedor_tipo_pessoa"]) != "PJ" || v["cancelado"] == true {
        return None;
    }
    let cnpj: String = pick_str(v, &["fornecedor_ni"]).chars().filter(char::is_ascii_digit).collect();
    if cnpj.len() != 14 {
        return None;
    }
    let path = pick_str(v, &["item_url"]);
    Some(PastContract {
        supplier_cnpj: cnpj,
        supplier_name: pick_str(v, &["fornecedor_nome"]),
        description: pick_str(v, &["description"]).split_whitespace().collect::<Vec<_>>().join(" "),
        value: pick_f64(v, &["valor_global"]),
        signed: pick_str(v, &["data_assinatura"]),
        agency: pick_str(v, &["orgao_nome"]),
        uf: pick_str(v, &["uf"]),
        url: if path.starts_with('/') { format!("{APP}{path}") } else { String::new() },
    })
}

/// Busca por relevância. A API do PNCP usa E entre as palavras.
pub fn search(f: &dyn Fetch, words: &[String], uf: Option<&str>) -> Vec<PastContract> {
    let mut url = format!("{SEARCH}?q={}&tipos_documento=contrato&pagina=1&tam_pagina={PAGE_SIZE}&status=todos", enc(&words.join(" ")));
    if let Some(uf) = uf {
        url.push_str(&format!("&ufs={uf}"));
    }
    // A busca derruba conexões de vez em quando; uma nova tentativa resolve.
    let payload = f.get_json(&url).or_else(|_| f.get_json(&url));
    payload.ok().and_then(|v| v["items"].as_array().cloned()).unwrap_or_default().iter().filter_map(parse_item).collect()
}

/// Contrato do mesmo objeto: mesmo setor pela classificação, ou várias
/// palavras do objeto em comum. Evita "recebimento de carnês" (banco) para
/// uma licitação de impressão de carnês.
/// Só o núcleo do objeto conta: o resto do texto costuma ser justificativa
/// ("integridade", "preservação do patrimônio") e casaria com qualquer coisa.
const CORE_WORDS: usize = 6;

/// Contratos semelhantes a juntar antes de parar de afrouxar a busca. Com
/// poucos (antes eram 5), a lista ficava só com as empresas de maior nota no
/// país e quase nunca tinha uma da região ou com celular.
const ENOUGH_CONTRACTS: usize = 40;

fn similar(c: &PastContract, sector: Option<Sector>, words: &[String]) -> bool {
    let core = &words[..words.len().min(CORE_WORDS)];
    let desc = norm(&c.description);
    let shared = core.iter().filter(|w| desc.contains(&format!(" {w} "))).count();
    let same_sector = sector.is_some() && classify(&c.description).sector == sector;
    (same_sector && shared >= 2.min(core.len())) || shared >= 3.min(core.len()).max(2)
}

/// Palavras da busca: as primeiras do objeto (a ficha da IA, se houver,
/// descreve o objeto sem o texto padrão do portal).
fn query_words(o: &Opportunity) -> Vec<String> {
    let ai: Value = serde_json::from_str(&o.ai_json).unwrap_or(Value::Null);
    let base = ai["objeto"]["descricao"].as_str().filter(|d| !d.trim().is_empty()).unwrap_or(&o.object_text);
    keywords(base)
}

/// Contratos semelhantes: estado do órgão primeiro, depois o país. Se a busca
/// com muitas palavras não achar nada, tira palavras do fim.
pub fn past_contracts(f: &dyn Fetch, o: &Opportunity, today: NaiveDate) -> Vec<PastContract> {
    let words = query_words(o);
    if words.is_empty() {
        return Vec::new();
    }
    let sector = Sector::from_slug(&o.sector);
    let mut found: Vec<PastContract> = Vec::new();
    for n in [5usize, 3, 2] {
        let q: Vec<String> = words.iter().take(n).cloned().collect();
        if n > q.len() && n != 2 {
            continue;
        }
        for uf in [Some(o.uf.as_str()).filter(|u| !u.is_empty()), None] {
            for c in search(f, &q, uf) {
                if !found.iter().any(|x| x.url == c.url) {
                    found.push(c);
                }
            }
        }
        found.retain(|c| similar(c, sector, &words) && recent(&c.signed, today));
        if found.len() >= ENOUGH_CONTRACTS {
            break;
        }
    }
    found
}

fn recent(signed: &str, today: NaiveDate) -> bool {
    crate::pncp::as_date(signed).is_none_or(|d| (today - d).num_days() <= MAX_AGE_DAYS)
}

struct Supplier {
    cnpj: String,
    name: String,
    contracts: Vec<PastContract>,
}

/// Pontuação explicável: histórico pesa mais que cadastro.
fn score(s: &Supplier, o: &Opportunity, legal: Option<&LegalProfile>, today: NaiveDate) -> CompanyMatch {
    let n = s.contracts.len();
    let mut value = 10 + (n as i32 * 8).min(32);
    let mut notes = vec![format!("{n} contrato(s) público(s) semelhante(s) nos últimos 2 anos (+{})", (n as i32 * 8).min(32))];
    let mut gaps: Vec<String> = vec!["confirmar atestado do objeto e documentos de habilitação".into()];
    let mut blockers: Vec<String> = Vec::new();
    let newest = s.contracts.iter().filter_map(|c| crate::pncp::as_date(&c.signed)).max();
    if newest.is_some_and(|d| (today - d).num_days() <= 365) {
        value += 8;
        notes.push("contrato no último ano (+8)".into());
    }
    let ufs: Vec<&str> = s.contracts.iter().map(|c| c.uf.as_str()).collect();
    if ufs.contains(&o.uf.as_str()) {
        value += 15;
        notes.push(format!("já atendeu órgão em {} (+15)", o.uf));
    } else if ufs.iter().any(|u| region(&o.uf).contains(u)) {
        value += 8;
        notes.push("já atendeu órgão na mesma região (+8)".into());
    } else {
        gaps.push(format!("sem contrato em {}: confirmar logística de entrega", o.uf));
    }
    let biggest = s.contracts.iter().map(|c| c.value).fold(0.0, f64::max);
    if o.value > 0.0 && biggest >= o.value * 0.5 {
        value += 10;
        notes.push(format!("maior contrato {} ≥ metade do valor estimado (+10)", money(biggest)));
    } else if o.value > 0.0 && biggest > 0.0 && biggest < o.value * 0.1 {
        gaps.push(format!("maior contrato anterior ({}) bem menor que esta licitação", money(biggest)));
    }
    let req = norm(&format!("{} {}", o.object_text, o.analysis));
    let exclusive = crate::score::me_epp_exclusive(&req)
        || serde_json::from_str::<Value>(&o.ai_json).is_ok_and(|v| v["participacao"]["me_epp"] == "exclusiva");
    match legal {
        Some(l) if l.status.eq_ignore_ascii_case("ATIVA") => {
            value += 15;
            notes.push("CNPJ ativo (+15)".into());
            let small = has_any(&norm(&l.size), &["micro empresa", "microempresa", "pequeno porte"]);
            if exclusive && !l.size.is_empty() && !small {
                blockers.push(format!("licitação exclusiva para ME/EPP e porte cadastral {}", l.size));
            } else if small {
                value += 5;
                notes.push(format!("porte {} (+5)", l.size));
            }
            if l.capital > 0.0 && o.value > 0.0 && l.capital >= o.value * 0.1 {
                value += 5;
                notes.push(format!("capital social {} (+5)", money(l.capital)));
            }
        }
        Some(l) if !l.status.is_empty() => blockers.push(format!("CNPJ com situação {}", l.status)),
        _ => gaps.push("situação cadastral não consultada".into()),
    }
    if !blockers.is_empty() {
        value = value.min(10);
    }
    let examples: Vec<String> = s.contracts.iter().take(3)
        .map(|c| format!("{} ({}, {}, {})", c.agency, c.uf, c.signed.get(..4).unwrap_or(""), money(c.value)))
        .collect();
    notes.push(format!("ex.: {}", examples.join("; ")));
    let city = legal.map(|l| l.city.clone()).unwrap_or_default();
    let confidence = if n >= 3 && legal.is_some() { "alta" } else if n >= 2 || legal.is_some() { "média" } else { "baixa" };
    CompanyMatch {
        name: legal.map(|l| l.legal_name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| s.name.clone()),
        category: legal.map(|l| l.activity.clone()).unwrap_or_default(),
        address: city,
        website: String::new(),
        source: "PNCP: contratos anteriores".into(),
        cnpj: s.cnpj.clone(),
        score: value.clamp(0, 100) as u8,
        evidence: notes.join("; "),
        gaps: gaps.join("; "),
        blockers: blockers.join("; "),
        confidence: confidence.into(),
        contracts: s.contracts.iter().take(5).map(|c| Doc { title: format!("{} — {}", c.agency, money(c.value)), url: c.url.clone() }).collect(),
    }
}

std::thread_local! {
    /// Falhas seguidas da BrasilAPI nesta execução; depois de 2, vai direto à reserva.
    static BRASILAPI_FAILURES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static RECEITAWS_LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

fn receitaws(f: &dyn Fetch, cnpj: &str) -> Option<Value> {
    if let Some(last) = RECEITAWS_LAST.get() {
        let wait = RECEITAWS_PAUSE.saturating_sub(last.elapsed());
        std::thread::sleep(wait);
    }
    RECEITAWS_LAST.set(Some(std::time::Instant::now()));
    f.get_json(&format!("{RECEITAWS}/{cnpj}")).ok().filter(|v| v["status"] != "ERROR" && v["situacao"].is_string())
}

/// Perfil da Receita com cache no banco. `allow_fallback` limita as consultas
/// lentas à ReceitaWS às empresas mais bem colocadas.
fn legal(db: &Connection, f: &dyn Fetch, cnpj: &str, today: NaiveDate, allow_fallback: bool) -> Option<LegalProfile> {
    if let Ok(Some((json, at))) = store::cnpj_cached(db, cnpj)
        && crate::pncp::as_date(&at).is_some_and(|d| (today - d).num_days() <= CNPJ_TTL_DAYS)
    {
        return serde_json::from_str::<Value>(&json).ok().map(|v| legal_from_json(&v));
    }
    let primary = if BRASILAPI_FAILURES.get() < 2 { f.get_json(&format!("{BRASILAPI}/{cnpj}")).ok() } else { None };
    match &primary {
        Some(_) => BRASILAPI_FAILURES.set(0),
        None => BRASILAPI_FAILURES.set(BRASILAPI_FAILURES.get() + 1),
    }
    let v = primary.or_else(|| allow_fallback.then(|| receitaws(f, cnpj)).flatten())?;
    let _ = store::cache_cnpj(db, cnpj, &v.to_string(), &today.to_string());
    Some(legal_from_json(&v))
}

/// Fornecedores com contratos semelhantes, melhores primeiro.
pub fn find(db: &Connection, f: &dyn Fetch, o: &Opportunity, limit: usize, today: NaiveDate) -> Vec<CompanyMatch> {
    let contracts = past_contracts(f, o, today);
    let mut by_cnpj: HashMap<String, Supplier> = HashMap::new();
    for c in contracts {
        by_cnpj.entry(c.supplier_cnpj.clone())
            .or_insert_with(|| Supplier { cnpj: c.supplier_cnpj.clone(), name: c.supplier_name.clone(), contracts: Vec::new() })
            .contracts.push(c);
    }
    let mut suppliers: Vec<Supplier> = by_cnpj.into_values().collect();
    for s in &mut suppliers {
        s.contracts.sort_by(|a, b| b.signed.cmp(&a.signed));
    }
    // Ordem preliminar sem a Receita, para consultar só os mais promissores.
    let mut ranked: Vec<(CompanyMatch, Supplier)> = suppliers.into_iter().map(|s| (score(&s, o, None, today), s)).collect();
    ranked.sort_by(|a, b| b.0.score.cmp(&a.0.score).then_with(|| a.0.name.cmp(&b.0.name)));
    let mut out: Vec<CompanyMatch> = ranked.into_iter().take(limit.max(ENRICH)).enumerate().map(|(i, (m, s))| {
        if i < ENRICH {
            let profile = legal(db, f, &s.cnpj, today, i < RECEITAWS_PER_TENDER);
            score(&s, o, profile.as_ref(), today)
        } else {
            m
        }
    }).collect();
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pncp::tests::Fake;
    use serde_json::json;

    fn item(cnpj: &str, name: &str, desc: &str, uf: &str, value: f64, signed: &str, seq: u32) -> Value {
        json!({"fornecedor_tipo_pessoa": "PJ", "fornecedor_ni": cnpj, "fornecedor_nome": name, "description": desc,
               "valor_global": value, "data_assinatura": signed, "orgao_nome": "Órgão", "uf": uf, "cancelado": false,
               "item_url": format!("/contratos/111/2026/{seq}")})
    }

    fn tender() -> Opportunity {
        let mut o = store::tests_support::opportunity();
        o.object_text = "Aquisição de Papel Higiênico celulose virgem, fardo com 8 unidades".into();
        o.sector = "limpeza".into();
        o.uf = "BA".into();
        o.value = 20_000.0;
        o
    }

    #[test]
    fn keywords_drop_boilerplate() {
        assert_eq!(keywords("[Portal de Compras Públicas] - contratação de gráfica para confecção e impressão dos carnês de IPTU 2027"),
            vec!["grafica", "confeccao", "impressao", "carnes", "iptu"]);
    }

    #[test]
    fn one_shared_word_is_not_enough() {
        let words = keywords("Constitui objeto o registro de preços de serviço de segurança não armada para controle de acesso, revistas pessoais e segurança preventiva, com objetivo de garantir a integridade física das pessoas e a preservação do patrimônio");
        let c = |d: &str| PastContract { supplier_cnpj: String::new(), supplier_name: String::new(), description: d.into(),
            value: 0.0, signed: String::new(), agency: String::new(), uf: String::new(), url: String::new() };
        assert!(!similar(&c("Aquisição de armários com fechadura para controle de patrimônio"), Some(Sector::SegurancaEletronica), &words));
        assert!(similar(&c("Serviço de segurança não armada e controle de acesso em prédios públicos"), Some(Sector::SegurancaEletronica), &words));
    }

    #[test]
    fn credenciamento_boilerplate_is_not_a_keyword() {
        assert_eq!(keywords("CREDENCIAMENTO, por chamamento público, de pessoas jurídicas que explorem posto revendedor de combustíveis")[..3],
            ["explorem", "posto", "revendedor"]);
    }

    #[test]
    fn regions_group_states() {
        assert!(region("PB").contains(&"BA"));
        assert!(!region("PB").contains(&"SP"));
    }

    #[test]
    fn ignores_individuals_and_cancelled() {
        let mut pf = item("12345678901", "Fulano", "papel", "BA", 1.0, "2026-01-01", 1);
        pf["fornecedor_tipo_pessoa"] = json!("PF");
        assert!(parse_item(&pf).is_none());
        let mut cancelled = item("12345678000190", "X", "papel", "BA", 1.0, "2026-01-01", 2);
        cancelled["cancelado"] = json!(true);
        assert!(parse_item(&cancelled).is_none());
        assert_eq!(parse_item(&item("12.345.678/0001-90", "X", "papel", "BA", 1.0, "2026-01-01", 3)).unwrap().url, "https://pncp.gov.br/app/contratos/111/2026/3");
    }

    #[test]
    fn unrelated_contract_is_not_similar() {
        let words = keywords("contratação de gráfica para confecção e impressão dos carnês de IPTU");
        let bank = PastContract { supplier_cnpj: String::new(), supplier_name: String::new(), description: "Recebimento de carnês do IPTU pela rede bancária".into(),
            value: 0.0, signed: String::new(), agency: String::new(), uf: String::new(), url: String::new() };
        let print = PastContract { description: "Serviços gráficos para confecção e impressão de carnês de IPTU".into(), ..bank.clone() };
        assert!(!similar(&bank, Some(Sector::Grafica), &words));
        assert!(similar(&print, Some(Sector::Grafica), &words));
    }

    #[test]
    fn ranks_suppliers_with_more_local_history_first() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let f = Fake::new(|url| {
            if url.starts_with(BRASILAPI) {
                return Ok(json!({"descricao_situacao_cadastral": "ATIVA", "porte": "MICRO EMPRESA", "razao_social": "RAZAO", "capital_social": 50000}));
            }
            Ok(json!({"items": [
                item("11111111000111", "Local Ltda", "Papel higiênico folha dupla", "BA", 15000.0, "2026-05-01", 1),
                item("11111111000111", "Local Ltda", "Papel higiênico e papel toalha", "BA", 9000.0, "2025-12-01", 2),
                item("22222222000122", "Distante Ltda", "Papel higiênico rolão", "RS", 3000.0, "2026-02-01", 3),
                item("33333333000133", "Velha Ltda", "Papel higiênico", "BA", 3000.0, "2022-02-01", 4),
                item("44444444000144", "Carne Ltda", "Carnes bovinas", "BA", 3000.0, "2026-02-01", 5),
            ]}))
        });
        let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let found = find(&db, &f, &tender(), 10, today);
        let cnpjs: Vec<&str> = found.iter().map(|m| m.cnpj.as_str()).collect();
        assert_eq!(cnpjs, vec!["11111111000111", "22222222000122"], "antigos e sem relação ficam de fora");
        assert!(found[0].score > found[1].score);
        assert_eq!(found[0].contracts.len(), 2);
        assert!(found[0].evidence.contains("BA"));
        // O perfil da Receita foi guardado e não é buscado de novo.
        assert!(store::cnpj_cached(&db, "11111111000111").unwrap().is_some());
    }

    #[test]
    fn falls_back_to_receitaws() {
        BRASILAPI_FAILURES.set(0);
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let f = Fake::new(|url| {
            if url.starts_with(BRASILAPI) {
                return Err("HTTP 503".into());
            }
            if url.starts_with(RECEITAWS) {
                return Ok(json!({"status": "OK", "situacao": "ATIVA", "porte": "DEMAIS", "nome": "GRANDE SA", "capital_social": "28000000.00", "municipio": "RIBEIRAO PRETO", "uf": "SP"}));
            }
            Ok(json!({"items": [item("55555555000155", "Grande", "Papel higiênico", "BA", 30000.0, "2026-05-01", 1)]}))
        });
        let found = find(&db, &f, &tender(), 10, NaiveDate::from_ymd_opt(2026, 10, 15).unwrap());
        assert_eq!(found[0].name, "GRANDE SA");
        assert_eq!(found[0].address, "RIBEIRAO PRETO/SP");
        assert!(found[0].evidence.contains("CNPJ ativo"));
        BRASILAPI_FAILURES.set(0);
    }

    #[test]
    fn exclusive_me_epp_blocks_large_supplier() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let f = Fake::new(|url| {
            if url.starts_with(BRASILAPI) {
                return Ok(json!({"descricao_situacao_cadastral": "ATIVA", "porte": "DEMAIS", "razao_social": "GRANDE SA"}));
            }
            Ok(json!({"items": [item("55555555000155", "Grande", "Papel higiênico", "BA", 30000.0, "2026-05-01", 1)]}))
        });
        let mut o = tender();
        o.object_text.push_str(". Participação exclusiva para microempresas e empresas de pequeno porte");
        let found = find(&db, &f, &o, 10, NaiveDate::from_ymd_opt(2026, 10, 15).unwrap());
        assert!(found[0].blockers.contains("ME/EPP"));
        assert!(found[0].score <= 10);
    }
}
