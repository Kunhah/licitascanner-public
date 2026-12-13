//! Cliente das APIs públicas de consulta do PNCP e do fallback Compras.gov.br.

use chrono::NaiveDate;
use serde_json::Value;
use std::cell::Cell;
use std::time::{Duration, Instant};

pub const API: &str = "https://pncp.gov.br/api/consulta/v1";
pub const DETAIL_API: &str = "https://pncp.gov.br/api/pncp/v1";
pub const FALLBACK_API: &str = "https://dadosabertos.compras.gov.br";
pub const APP: &str = "https://pncp.gov.br/app/editais";
const FALLBACK_PATH: &str = "/modulo-contratacoes/1_consultarContratacoes_PNCP_14133";
// O gateway do PNCP é mais confiável com um User-Agent de navegador completo.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/140 Safari/537.36";
const MAX_DOWNLOAD: u64 = 20 * 1024 * 1024;
/// OpenStreetMap (Nominatim/Overpass) recusa User-Agent de navegador: a
/// política de uso exige identificar a aplicação. LICITASCANNER_CONTACT
/// acrescenta um contato, como a política recomenda.
const OSM_HOSTS: &[&str] = &["openstreetmap.org", "overpass"];

fn app_agent() -> String {
    let base = format!("licitascanner/{} (radar de licitacoes publicas)", env!("CARGO_PKG_VERSION"));
    match std::env::var("LICITASCANNER_CONTACT").ok().filter(|c| !c.trim().is_empty()) {
        Some(contact) => format!("{base} {}", contact.trim()),
        None => base,
    }
}
/// Pausa entre páginas para não esbarrar no limite de requisições do PNCP.
#[cfg(not(test))]
const PAGE_PAUSE: Duration = Duration::from_millis(500);
#[cfg(test)]
const PAGE_PAUSE: Duration = Duration::ZERO;

/// O fallback usa a tabela SIASG/Compras.gov, não os códigos do PNCP.
pub fn fallback_modality(pncp: u32) -> u32 {
    match pncp {
        8 => 6,
        6 => 5,
        4 => 3,
        other => other,
    }
}

/// Transporte HTTP; os testes trocam por um dublê.
pub trait Fetch {
    fn get_json(&self, url: &str) -> Result<Value, String>;
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, String>;
    /// POST JSON com token Bearer. Retorna status e corpo, mesmo em erro HTTP.
    fn post_json(&self, url: &str, bearer: &str, body: &Value) -> Result<(u16, Value), String>;
}

pub struct Http {
    agent: ureq::Agent,
    app_agent: String,
    retries: u32,
    /// Intervalo mínimo entre chamadas ao pncp.gov.br. Começa em zero, dobra a
    /// cada HTTP 429 e volta a cair aos poucos enquanto as respostas vêm bem:
    /// sem isso o radar batia no limite, esperava e voltava ao mesmo ritmo.
    pace: Cell<Duration>,
    last_pncp: Cell<Option<Instant>>,
}

const PACE_MIN: Duration = Duration::from_secs(1);
const PACE_MAX: Duration = Duration::from_secs(15);
/// Esperas depois de um 429 antes de desistir da página (~4 min no total).
const THROTTLE_WAITS: [u64; 6] = [10, 20, 40, 60, 60, 60];

impl Http {
    pub fn new(timeout_secs: u64, retries: u32) -> Http {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(timeout_secs)))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .into();
        Http { agent, app_agent: app_agent(), retries, pace: Cell::new(Duration::ZERO), last_pncp: Cell::new(None) }
    }

    /// Respeita o intervalo atual antes de chamar o PNCP.
    fn wait_turn(&self, url: &str) {
        if !url.contains("pncp.gov.br") {
            return;
        }
        if let Some(last) = self.last_pncp.get() {
            let elapsed = last.elapsed();
            if elapsed < self.pace.get() {
                std::thread::sleep(self.pace.get() - elapsed);
            }
        }
        self.last_pncp.set(Some(Instant::now()));
    }

    fn throttled(&self) {
        let pace = (self.pace.get() * 2).clamp(PACE_MIN, PACE_MAX);
        self.pace.set(pace);
        eprintln!("PNCP limitou as requisições (HTTP 429); intervalo entre chamadas agora {:.1} s.", pace.as_secs_f32());
    }

    fn went_well(&self) {
        // Cai 5% por resposta boa: ~14 respostas para reduzir à metade.
        let pace = self.pace.get().mul_f32(0.95);
        self.pace.set(if pace < Duration::from_millis(100) { Duration::ZERO } else { pace });
    }

    fn get(&self, url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        let req = self.agent.get(url);
        if OSM_HOSTS.iter().any(|h| url.contains(h)) { req.header("User-Agent", &self.app_agent) } else { req }
    }

    /// `Err((mensagem, limitado))`: `limitado` indica HTTP 429.
    fn get_once(&self, url: &str) -> Result<Value, (String, bool)> {
        let mut resp = self
            .get(url)
            .header("Accept", "application/json, text/plain, */*")
            .header("Accept-Language", "pt-BR,pt;q=0.9")
            .call()
            .map_err(|e| (e.to_string(), false))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err((format!("HTTP {status}"), status == 429));
        }
        if status == 204 {
            return Ok(Value::Null);
        }
        resp.body_mut().read_json().map_err(|e| (e.to_string(), false))
    }
}

impl Fetch for Http {
    fn get_json(&self, url: &str) -> Result<Value, String> {
        // Limite de requisições (429) sempre ganha até 3 novas tentativas,
        // mesmo com `--retries 0`: é o PNCP pedindo calma, não uma queda.
        let (mut failures, mut throttles) = (0, 0);
        loop {
            self.wait_turn(url);
            let wait = match self.get_once(url) {
                Ok(v) => {
                    self.went_well();
                    return Ok(v);
                }
                Err((_, true)) if throttles < THROTTLE_WAITS.len() => {
                    self.throttled();
                    throttles += 1;
                    THROTTLE_WAITS[throttles - 1]
                }
                Err((e, true)) => {
                    self.throttled();
                    return Err(format!("PNCP indisponível em {url}: {e} (limite de requisições)"));
                }
                Err((e, _)) if failures >= self.retries => return Err(format!("PNCP indisponível em {url}: {e}")),
                Err(_) => {
                    failures += 1;
                    1 << failures
                }
            };
            std::thread::sleep(Duration::from_secs(wait));
        }
    }

    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut throttles = 0;
        let mut resp = loop {
            self.wait_turn(url);
            let resp = self.get(url).call().map_err(|e| e.to_string())?;
            if resp.status().as_u16() == 429 && throttles < 3 {
                self.throttled();
                std::thread::sleep(Duration::from_secs(THROTTLE_WAITS[throttles]));
                throttles += 1;
                continue;
            }
            break resp;
        };
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        self.went_well();
        resp.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(|e| e.to_string())
    }

    fn post_json(&self, url: &str, bearer: &str, body: &Value) -> Result<(u16, Value), String> {
        let mut resp = self
            .agent
            .post(url)
            .header("Authorization", &format!("Bearer {bearer}"))
            .send_json(body)
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_json().unwrap_or(Value::Null);
        Ok((status, body))
    }
}

/// Primeiro campo não vazio entre `names`; aceita caminhos "a.b".
pub fn pick<'a>(obj: &'a Value, names: &[&str]) -> Option<&'a Value> {
    names.iter().find_map(|name| {
        let v = name.split('.').try_fold(obj, |o, key| o.get(key))?;
        match v {
            Value::Null => None,
            Value::String(s) if s.trim().is_empty() => None,
            _ => Some(v),
        }
    })
}

pub fn pick_str(obj: &Value, names: &[&str]) -> String {
    match pick(obj, names) {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => String::new(),
    }
}

pub fn pick_f64(obj: &Value, names: &[&str]) -> f64 {
    match pick(obj, names) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn pick_u64(obj: &Value, names: &[&str]) -> u64 {
    pick_f64(obj, names) as u64
}

/// Lista de registros de uma resposta paginada, qualquer que seja o envelope.
fn records(payload: Value, keys: &[&str]) -> Vec<Value> {
    if let Value::Array(items) = payload {
        return items;
    }
    keys.iter()
        .find_map(|k| match payload.get(*k) {
            Some(Value::Array(items)) => Some(items.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Adaptador simples para fontes adicionais que exponham uma lista JSON no
/// formato PNCP (array puro, `data`, `content` ou `resultado`).
pub fn external_records(payload: Value) -> Vec<Value> {
    records(payload, &["data", "content", "resultado", "results"])
}

fn total_pages(payload: &Value, current: u32) -> u32 {
    let n = pick_u64(payload, &["totalPaginas", "totalPages"]) as u32;
    if n == 0 { current } else { n }
}

pub fn as_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()
}

pub struct SearchResult {
    pub records: Vec<Value>,
    pub failures: Vec<String>,
}

/// Endpoint de propostas abertas, próprio para oportunidades disputáveis.
pub fn search(
    f: &dyn Fetch,
    until: NaiveDate,
    modalities: &[u32],
    page_size: u32,
    max_pages: u32,
    on_modality: &mut dyn FnMut(&[Value]),
) -> Result<SearchResult, String> {
    let mut out = SearchResult { records: Vec::new(), failures: Vec::new() };
    let mut failed_modalities = 0;
    for &modality in modalities {
        let start = out.records.len();
        let mut pages = 0;
        for page in 1..=max_pages {
            let url = format!(
                "{API}/contratacoes/proposta?dataFinal={}&codigoModalidadeContratacao={modality}&pagina={page}&tamanhoPagina={page_size}",
                until.format("%Y%m%d")
            );
            if page > 1 {
                std::thread::sleep(PAGE_PAUSE);
            }
            match f.get_json(&url) {
                Ok(payload) => {
                    pages = page;
                    let total = total_pages(&payload, page);
                    let batch = records(payload, &["data", "content"]);
                    let done = batch.is_empty() || page >= total;
                    out.records.extend(batch);
                    if page % 20 == 0 && !done {
                        eprintln!("PNCP propostas abertas, modalidade {modality}: página {page} de {}", total.min(max_pages));
                    }
                    if done {
                        break;
                    }
                }
                Err(e) => {
                    // Mantém as páginas já recebidas; só a modalidade inteira conta como falha.
                    if page == 1 {
                        failed_modalities += 1;
                    }
                    out.failures.push(format!("modalidade {modality}, página {page}: {e}"));
                    eprintln!("PNCP propostas abertas, modalidade {modality}: falha na página {page}: {e}");
                    break;
                }
            }
        }
        let batch = &out.records[start..];
        eprintln!("PNCP propostas abertas, modalidade {modality}: {pages} página(s), {} registro(s).", batch.len());
        on_modality(batch);
    }
    if out.records.is_empty() && failed_modalities == modalities.len() {
        return Err(format!("PNCP indisponível para todas as consultas: {}", out.failures.join(" | ")));
    }
    Ok(out)
}

/// Complementa a fila de propostas abertas com publicações recentes. Alguns
/// entes publicam antes de o índice de propostas refletir a contratação; o
/// chamador mantém apenas prazos ainda válidos e marca datas ausentes para
/// conferência, nunca como abertura confirmada.
pub fn publication_search(
    f: &dyn Fetch, since: NaiveDate, until: NaiveDate, modalities: &[u32], page_size: u32, max_pages: u32,
    on_modality: &mut dyn FnMut(&[Value]),
) -> SearchResult {
    let mut out = SearchResult { records: Vec::new(), failures: Vec::new() };
    for &modality in modalities {
        let start = out.records.len();
        let mut pages = 0;
        for page in 1..=max_pages {
            if page > 1 {
                std::thread::sleep(PAGE_PAUSE);
            }
            let url = format!(
                "{API}/contratacoes/publicacao?dataInicial={}&dataFinal={}&codigoModalidadeContratacao={modality}&pagina={page}&tamanhoPagina={page_size}",
                since.format("%Y%m%d"), until.format("%Y%m%d")
            );
            match f.get_json(&url) {
                Ok(payload) => {
                    pages = page;
                    let total = total_pages(&payload, page);
                    let batch = records(payload, &["data", "content"]);
                    let done = batch.is_empty() || page >= total;
                    out.records.extend(batch);
                    if page % 20 == 0 && !done {
                        eprintln!("PNCP publicações recentes, modalidade {modality}: página {page} de {}", total.min(max_pages));
                    }
                    if done { break; }
                }
                Err(e) => {
                    out.failures.push(format!("publicações modalidade {modality}, página {page}: {e}"));
                    eprintln!("PNCP publicações recentes, modalidade {modality}: falha na página {page}: {e}");
                    break;
                }
            }
        }
        let batch = &out.records[start..];
        eprintln!("PNCP publicações recentes, modalidade {modality}: {pages} página(s), {} registro(s).", batch.len());
        on_modality(batch);
    }
    out
}

/// Cobertura de contingência do Compras.gov.br; não substitui o PNCP.
pub fn fallback_search(f: &dyn Fetch, since: NaiveDate, until: NaiveDate, modalities: &[u32], max_pages: u32) -> Vec<Value> {
    let mut out = Vec::new();
    for &modality in modalities {
        for page in 1..=max_pages {
            let url = format!(
                "{FALLBACK_API}{FALLBACK_PATH}?pagina={page}&tamanhoPagina=50&codigoModalidade={}&dataPublicacaoPncpInicial={since}&dataPublicacaoPncpFinal={until}",
                fallback_modality(modality)
            );
            let Ok(payload) = f.get_json(&url) else { break };
            let total = total_pages(&payload, page);
            let mut batch = records(payload, &["resultado", "data", "content"]);
            for r in &mut batch {
                if let Value::Object(map) = r {
                    map.insert("_fallback".into(), Value::Bool(true));
                }
            }
            let done = batch.is_empty() || page >= total;
            out.extend(batch);
            if done {
                break;
            }
        }
    }
    out
}

/// Documentos pertencem à API de detalhe do PNCP, não à API de consulta.
/// São enriquecimento: uma falha não invalida o edital.
pub fn documents(f: &dyn Fetch, cnpj: &str, year: u32, seq: u32) -> Vec<Value> {
    f.get_json(&format!("{DETAIL_API}/orgaos/{cnpj}/compras/{year}/{seq}/arquivos"))
        .map(|v| records(v, &["data", "content"]))
        .unwrap_or_default()
}

/// Texto de um anexo. PDFs passam pelo `pdftotext` (poppler) se instalado.
pub fn download_text(f: &dyn Fetch, url: &str) -> String {
    let Ok(raw) = f.get_bytes(url) else { return String::new() };
    let text = if raw.starts_with(b"%PDF") { pdf_to_text(&raw).unwrap_or_default() } else { String::from_utf8_lossy(&raw).into_owned() };
    text.chars().take(250_000).collect()
}

pub fn pdf_to_text(raw: &[u8]) -> Option<String> {
    let path = std::env::temp_dir().join(format!("licitascanner-{}.pdf", std::process::id()));
    std::fs::write(&path, raw).ok()?;
    let out = std::process::Command::new("pdftotext").args(["-q", "-enc", "UTF-8"]).arg(&path).arg("-").output();
    let _ = std::fs::remove_file(&path);
    let out = out.ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Campos normalizados de uma contratação, venha do PNCP ou do fallback.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub id: String,
    pub cnpj: String,
    pub year: u32,
    pub seq: u32,
    pub object: String,
    pub value: f64,
    pub modality: String,
    pub published: String,
    pub closes: String,
    pub agency: String,
    pub uf: String,
    pub city: String,
    pub fallback: bool,
}

impl Record {
    pub fn from_json(v: &Value) -> Option<Record> {
        let digits = |s: String| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let cnpj = digits(pick_str(v, &["orgaoEntidade.cnpj", "cnpjOrgao", "orgaoEntidadeCnpj"]));
        let year = pick_u64(v, &["anoCompra", "anoCompraPncp", "ano"]) as u32;
        let seq = pick_u64(v, &["sequencialCompra", "sequencialCompraPncp", "sequencial"]) as u32;
        let fallback = v.get("_fallback").and_then(Value::as_bool).unwrap_or(false);
        let has_key = !cnpj.is_empty() && year > 0 && seq > 0;
        let id = if has_key {
            format!("{cnpj}-{year}-{seq}")
        } else if fallback {
            format!("comprasgov-{}", pick_str(v, &["idCompra", "numeroControlePncp"]))
        } else {
            return None;
        };
        if id == "comprasgov-" {
            return None;
        }
        Some(Record {
            id,
            cnpj,
            year,
            seq,
            object: pick_str(v, &["objetoCompra", "objeto", "objetoContratacao"]),
            value: pick_f64(v, &["valorTotalEstimado", "valorEstimadoTotal"]),
            modality: pick_str(v, &["modalidadeNome", "modalidadeContratacao.nome", "modalidade"]),
            published: pick_str(v, &["dataPublicacaoPncp"]),
            closes: pick_str(v, &["dataEncerramentoProposta", "dataEncerramentoPropostaPncp", "dataEncerramento"]),
            agency: pick_str(v, &["orgaoEntidade.razaoSocial", "orgaoEntidadeRazaoSocial", "orgaoEntidade.nome"]),
            uf: pick_str(v, &["unidadeOrgao.ufSigla", "unidadeOrgaoUfSigla", "ufSigla"]).to_uppercase(),
            city: pick_str(v, &["unidadeOrgao.municipioNome", "unidadeOrgao.nomeMunicipio", "municipioNome", "nomeMunicipio"]),
            fallback,
        })
    }

    /// Mesmo na contingência, os campos PNCP permitem entregar o link oficial;
    /// só usamos o link do fallback se o identificador faltar.
    pub fn url(&self) -> String {
        if self.year > 0 {
            format!("{APP}/{}/{}/{}", self.cnpj, self.year, self.seq)
        } else {
            format!("{FALLBACK_API}{FALLBACK_PATH}")
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    type Reply = Box<dyn Fn(&str) -> Result<Value, String>>;

    /// Dublê de HTTP: responde conforme a URL e registra as chamadas.
    pub struct Fake {
        pub calls: RefCell<Vec<String>>,
        pub reply: Reply,
    }

    impl Fake {
        pub fn new(reply: impl Fn(&str) -> Result<Value, String> + 'static) -> Fake {
            Fake { calls: RefCell::new(Vec::new()), reply: Box::new(reply) }
        }
    }

    impl Fetch for Fake {
        fn get_json(&self, url: &str) -> Result<Value, String> {
            self.calls.borrow_mut().push(url.to_string());
            (self.reply)(url)
        }
        fn get_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
            self.calls.borrow_mut().push(url.to_string());
            Ok(Vec::new())
        }
        fn post_json(&self, url: &str, _: &str, body: &Value) -> Result<(u16, Value), String> {
            self.calls.borrow_mut().push(format!("POST {url} {body}"));
            (self.reply)(url).map(|v| (200, v))
        }
    }

    fn param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
        url.split(['?', '&']).find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
    }

    #[test]
    fn uses_open_proposal_endpoint() {
        let f = Fake::new(|_| Ok(json!({"data": [], "totalPaginas": 1})));
        search(&f, NaiveDate::from_ymd_opt(2026, 8, 30).unwrap(), &[8], 50, 10, &mut |_| {}).unwrap();
        let url = &f.calls.borrow()[0];
        assert!(url.contains("/contratacoes/proposta?"));
        assert_eq!(param(url, "dataFinal"), Some("20260830"));
        assert_eq!(param(url, "dataInicial"), None);
        assert_eq!(param(url, "codigoModalidadeContratacao"), Some("8"));
    }

    #[test]
    fn search_paginates_up_to_limit() {
        let f = Fake::new(|_| Ok(json!({"data": [{"x": 1}], "totalPaginas": 330})));
        let r = search(&f, NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), &[8], 50, 3, &mut |_| {}).unwrap();
        assert_eq!(r.records.len(), 3);
    }

    #[test]
    fn search_hands_over_each_modality_as_it_finishes() {
        let f = Fake::new(|url| Ok(json!({"data": [{"u": url}], "totalPaginas": 2})));
        let mut sizes = Vec::new();
        let r = search(&f, NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), &[8, 6], 50, 5, &mut |b| sizes.push(b.len())).unwrap();
        assert_eq!(sizes, vec![2, 2]);
        assert_eq!(r.records.len(), 4);
    }

    #[test]
    fn publication_search_uses_publication_endpoint_and_dates() {
        let f = Fake::new(|_| Ok(json!({"data": [], "totalPaginas": 1})));
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        publication_search(&f, d, d, &[6], 50, 1, &mut |_| {});
        let url = &f.calls.borrow()[0];
        assert!(url.contains("/contratacoes/publicacao?"));
        assert_eq!(param(url, "dataInicial"), Some("20261001"));
    }

    #[test]
    fn external_envelopes_and_arrays_are_accepted() {
        assert_eq!(external_records(json!({"results": [{"id": 1}]})).len(), 1);
        assert_eq!(external_records(json!([{"id": 1}])).len(), 1);
    }

    #[test]
    fn search_fails_only_when_every_modality_fails() {
        let f = Fake::new(|url| if url.contains("Contratacao=8") { Err("timeout".into()) } else { Ok(json!({"data": [{"x": 1}]})) });
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let r = search(&f, d, &[8, 6], 50, 5, &mut |_| {}).unwrap();
        assert_eq!(r.records.len(), 1);
        assert_eq!(r.failures.len(), 1);
        assert!(search(&f, d, &[8], 50, 5, &mut |_| {}).is_err());
    }

    #[test]
    fn fallback_uses_its_own_modality_table_and_paginates() {
        let f = Fake::new(|url| Ok(json!({"resultado": [{"idCompra": url.len()}], "totalPaginas": 2})));
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let rows = fallback_search(&f, d, d, &[8], 20);
        assert_eq!(param(&f.calls.borrow()[0], "codigoModalidade"), Some("6"));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["_fallback"], json!(true));
    }

    #[test]
    fn documents_accepts_list_response() {
        let f = Fake::new(|_| Ok(json!([{"titulo": "Edital", "url": "https://exemplo.test/e.pdf"}])));
        let docs = documents(&f, "123", 2026, 1);
        assert_eq!(docs[0]["titulo"], "Edital");
        assert!(f.calls.borrow()[0].starts_with(DETAIL_API));
    }

    #[test]
    fn record_reads_pncp_fields() {
        let v = json!({
            "orgaoEntidade": {"cnpj": "07.954.480/0001-79", "razaoSocial": "ESTADO DO CEARA"},
            "unidadeOrgao": {"ufSigla": "CE"}, "anoCompra": 2025, "sequencialCompra": 19451,
            "objetoCompra": "Material", "valorTotalEstimado": 2466.55, "modalidadeNome": "Dispensa",
            "dataEncerramentoProposta": "2026-10-02T14:00:00"
        });
        let r = Record::from_json(&v).unwrap();
        assert_eq!(r.id, "07954480000179-2025-19451");
        assert_eq!(r.uf, "CE");
        assert_eq!(r.url(), format!("{APP}/07954480000179/2025/19451"));
        assert_eq!(as_date(&r.closes), NaiveDate::from_ymd_opt(2026, 10, 2));
        assert!(Record::from_json(&json!({"objetoCompra": "sem chave"})).is_none());
    }
}
