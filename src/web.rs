//! Interface web local: lista, filtra e acompanha oportunidades e fornecedores.
//!
//! O servidor só lê e anota o banco. Novas buscas rodam como um subprocesso do
//! próprio binário, com as mesmas opções da linha de comando, de modo que a
//! interface e o agendamento diário seguem exatamente o mesmo caminho.

use crate::classify::Sector;
use crate::store::{self, Opportunity, Tracking};
use chrono::Local;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Request, Response, Server};

const INDEX: &str = include_str!("web/index.html");
/// Cabe uma ficha da IA colada (dezenas de KB) com folga.
const MAX_BODY: u64 = 1024 * 1024;

/// Pipeline do manual operacional (seção 18.1). O consultor acompanha a
/// licitação; quem decide, propõe e executa é a empresa cliente.
pub const STAGES: &[&str] = &["", "triada", "match", "contatada", "qualificada", "contratada", "go", "no-go",
    "proposta enviada", "ganha", "perdida", "execução", "encerrada"];
/// "não contatar" registra a oposição do titular (LGPD) e vale para todas as
/// licitações em que a empresa aparecer.
pub const COMPANY_STATUSES: &[&str] = &["", "a contatar", "contatada", "reunião marcada", "qualificada",
    "assessoria contratada", "sem interesse", "não contatar"];

pub struct Config {
    pub host: String,
    pub port: u16,
    pub db: String,
    pub output: String,
    /// Senha do HTTP Basic; obrigatória quando o servidor fica exposto na rede.
    pub password: Option<String>,
}

#[derive(Default)]
struct Job {
    /// "scan" ou "analyze", para a interface descrever o que está rodando.
    kind: String,
    running: bool,
    started: String,
    finished: String,
    code: Option<i32>,
    log: Vec<String>,
}

type Shared = Arc<Mutex<Job>>;

pub fn serve(cfg: Config) -> Result<(), String> {
    // Falha cedo se o banco não abre, em vez de a cada requisição.
    store::open(&cfg.db).map_err(|e| format!("não foi possível abrir {}: {e}", cfg.db))?;
    let addr = format!("{}:{}", cfg.host, cfg.port);
    let server = Server::http(&addr).map_err(|e| format!("não foi possível escutar em {addr}: {e}"))?;
    let shown = if cfg.host == "0.0.0.0" { "localhost" } else { &cfg.host };
    println!("Interface em http://{shown}:{} (Ctrl+C para sair)", cfg.port);
    let job: Shared = Arc::default();
    for req in server.incoming_requests() {
        let reply = if authorized(&req, cfg.password.as_deref()) {
            route(req, &cfg, &job)
        } else {
            let r = Response::from_string("Senha necessária").with_status_code(401)
                .with_header(header("WWW-Authenticate", "Basic realm=\"licitascanner\", charset=\"UTF-8\""));
            req.respond(r)
        };
        if let Err(e) = reply {
            eprintln!("erro ao responder: {e}");
        }
    }
    Ok(())
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("cabeçalho ASCII")
}

fn get_header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn authorized(req: &Request, password: Option<&str>) -> bool {
    let Some(password) = password else { return true };
    let given = get_header(req, "Authorization")
        .and_then(|v| v.strip_prefix("Basic "))
        .and_then(|b| base64_decode(b.trim()))
        .and_then(|raw| String::from_utf8(raw).ok());
    // Qualquer usuário; só a senha importa.
    given.and_then(|s| s.split_once(':').map(|(_, p)| p == password)).unwrap_or(false)
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        acc = (acc << 6) | val(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn send(req: Request, status: u16, content_type: &str, body: String) -> std::io::Result<()> {
    let r = Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Content-Security-Policy",
            "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'"));
    req.respond(r)
}

fn send_json(req: Request, status: u16, v: Value) -> std::io::Result<()> {
    send(req, status, "application/json; charset=utf-8", v.to_string())
}

fn route(mut req: Request, cfg: &Config, job: &Shared) -> std::io::Result<()> {
    let path = req.url().split('?').next().unwrap_or("/").to_string();
    let method = req.method().clone();
    if method == Method::Get {
        return match path.as_str() {
            "/" | "/index.html" => send(req, 200, "text/html; charset=utf-8", INDEX.to_string()),
            "/api/data" => match data(&cfg.db) {
                Ok(v) => send_json(req, 200, v),
                Err(e) => send_json(req, 500, json!({"error": e})),
            },
            "/api/scan" => {
                let v = job_json(&job.lock().unwrap());
                send_json(req, 200, v)
            }
            "/api/prompt" => {
                let query = req.url().split_once('?').map(|(_, q)| q.to_string()).unwrap_or_default();
                match prompt(&cfg.db, &query) {
                    Ok(v) => send_json(req, 200, v),
                    Err(e) => send_json(req, 400, json!({"error": e})),
                }
            }
            _ => send_json(req, 404, json!({"error": "não encontrado"})),
        };
    }
    if method != Method::Post {
        return send_json(req, 405, json!({"error": "método não permitido"}));
    }
    // Exigir JSON obriga navegadores a um preflight CORS que não autorizamos,
    // então outra página aberta no navegador não consegue alterar o banco.
    if !get_header(&req, "Content-Type").is_some_and(|c| c.starts_with("application/json")) {
        return send_json(req, 415, json!({"error": "envie application/json"}));
    }
    let mut raw = String::new();
    if req.as_reader().take(MAX_BODY).read_to_string(&mut raw).is_err() {
        return send_json(req, 400, json!({"error": "corpo inválido"}));
    }
    let body: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let result = match path.as_str() {
        "/api/scan" => start_scan(&body, cfg, job),
        "/api/analyze" => start_analyze(&body, cfg, job),
        "/api/match" => start_match(&body, cfg, job),
        "/api/ai-import" => import_ai(&cfg.db, &body),
        "/api/pipeline" => save_pipeline(&cfg.db, &body),
        "/api/company" => save_company(&cfg.db, &body),
        "/api/profile" => save_object(&cfg.db, "profile", &body),
        _ => Err("não encontrado".into()),
    };
    match result {
        Ok(v) => send_json(req, 200, v),
        Err(e) => send_json(req, 400, json!({"error": e})),
    }
}

fn now() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn object_setting(db: &rusqlite::Connection, key: &str) -> Value {
    store::setting(db, key).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

fn data(path: &str) -> Result<Value, String> {
    let db = store::open(path).map_err(|e| e.to_string())?;
    let rows = store::all(&db).map_err(|e| e.to_string())?;
    let pipeline = store::pipeline(&db).map_err(|e| e.to_string())?;
    let mut contacts: HashMap<(String, String), Tracking> = HashMap::new();
    for (id, company, t) in store::company_status(&db).map_err(|e| e.to_string())? {
        contacts.insert((id, company), t);
    }
    let last_update: Option<String> = db
        .query_row("SELECT max(updated_at) FROM opportunities", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let opportunities: Vec<Value> = rows.iter().map(|o| opportunity_json(o, pipeline.get(&o.id), &contacts)).collect();
    Ok(json!({
        "opportunities": opportunities,
        "last_update": last_update,
        "profile": object_setting(&db, "profile"),
        "scan_prefs": object_setting(&db, "scan_prefs"),
        "sectors": Sector::ALL.iter().map(|s| json!({"slug": s.slug(), "label": s.label(), "tech": s.is_tech()})).collect::<Vec<_>>(),
        "ai_enabled": crate::ai::Config::available(),
        "stages": STAGES,
        "company_statuses": COMPANY_STATUSES,
    }))
}

fn opportunity_json(o: &Opportunity, t: Option<&Tracking>, contacts: &HashMap<(String, String), Tracking>) -> Value {
    let t = t.cloned().unwrap_or_default();
    let companies: Vec<Value> = o.company_matches.iter().map(|m| {
        let c = contacts.get(&(o.id.clone(), m.name.clone())).cloned().unwrap_or_default();
        json!({
            "name": m.name, "category": m.category, "address": m.address, "website": m.website,
            "source": m.source, "cnpj": m.cnpj, "score": m.score, "evidence": m.evidence, "gaps": m.gaps,
            "blockers": m.blockers, "confidence": m.confidence, "status": c.stage, "notes": c.notes,
            "contracts": m.contracts.iter().map(|d| json!({"title": d.title, "url": d.url})).collect::<Vec<_>>(),
        })
    }).collect();
    json!({
        "id": o.id, "title": o.title, "agency": o.agency, "uf": o.uf, "city": o.city,
        "object": o.object_text, "value": o.value, "modality": o.modality, "published": o.published,
        "closes": o.closes, "url": o.url, "sector": o.sector, "sector_label": crate::report::sector_label(&o.sector),
        "documents": o.documents.iter().map(|d| json!({"title": d.title, "url": d.url})).collect::<Vec<_>>(),
        "analysis": o.analysis, "score": o.score, "status": o.status, "blockers": o.blockers,
        "ai": serde_json::from_str::<Value>(&o.ai_json).unwrap_or(Value::Null),
        "ai_meta": serde_json::from_str::<Value>(&o.ai_meta).unwrap_or(Value::Null),
        "stage": t.stage, "notes": t.notes, "stage_updated": t.updated_at, "companies": companies,
    })
}

fn text<'a>(body: &'a Value, key: &str) -> &'a str {
    body[key].as_str().unwrap_or_default()
}

fn save_pipeline(path: &str, body: &Value) -> Result<Value, String> {
    let (id, stage) = (text(body, "id"), text(body, "stage"));
    if id.is_empty() || !STAGES.contains(&stage) {
        return Err("etapa inválida".into());
    }
    let db = store::open(path).map_err(|e| e.to_string())?;
    store::set_pipeline(&db, id, stage, text(body, "notes"), &now()).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

fn save_company(path: &str, body: &Value) -> Result<Value, String> {
    let (id, company, status) = (text(body, "id"), text(body, "company"), text(body, "status"));
    if id.is_empty() || company.is_empty() || !COMPANY_STATUSES.contains(&status) {
        return Err("status de empresa inválido".into());
    }
    let db = store::open(path).map_err(|e| e.to_string())?;
    store::set_company_status(&db, id, company, status, text(body, "notes"), &now()).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

fn save_object(path: &str, key: &str, body: &Value) -> Result<Value, String> {
    let Some(map) = body.as_object() else { return Err("esperado um objeto".into()) };
    // Só textos curtos: o perfil vira modelo de mensagem, não armazenamento genérico.
    let clean: serde_json::Map<String, Value> = map.iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.chars().take(40).collect(), Value::from(s.chars().take(2000).collect::<String>()))))
        .take(30)
        .collect();
    let db = store::open(path).map_err(|e| e.to_string())?;
    store::set_setting(&db, key, &Value::Object(clean).to_string()).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

fn job_json(j: &Job) -> Value {
    json!({"kind": j.kind, "running": j.running, "started": j.started, "finished": j.finished, "code": j.code, "log": j.log})
}

/// Converte as escolhas do formulário nas opções da linha de comando.
pub fn scan_args(body: &Value) -> Result<Vec<String>, String> {
    let sectors: Vec<&str> = body["sectors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if sectors.is_empty() || sectors.iter().any(|s| Sector::from_slug(s).is_none()) {
        return Err("escolha ao menos um setor válido".into());
    }
    let ufs: Vec<String> = body["ufs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_uppercase).collect();
    if ufs.iter().any(|u| u.len() != 2 || !u.chars().all(|c| c.is_ascii_uppercase())) {
        return Err("UF inválida".into());
    }
    let num = |k: &str, default: f64| body[k].as_f64().unwrap_or(default);
    let (min, max, days) = (num("min_value", 5000.0), num("max_value", 60000.0), num("days", 30.0));
    if min < 0.0 || min > max {
        return Err("a faixa de valor está invertida".into());
    }
    if !(1.0..=120.0).contains(&days) {
        return Err("prazo deve ficar entre 1 e 120 dias".into());
    }
    let mut args = vec![
        "--sectors".to_string(), sectors.join(","),
        "--min-value".into(), format!("{min}"),
        "--max-value".into(), format!("{max}"),
        "--days".into(), format!("{}", days as i64),
        "--max-pages".into(), if body["depth"] == "completa" { "80".into() } else { "10".into() },
        "--company-limit".into(), "20".into(),
        "--match-top".into(), "30".into(),
    ];
    if !ufs.is_empty() {
        args.extend(["--uf".to_string(), ufs.join(",")]);
    }
    if body["documents"] != Value::Bool(true) {
        args.push("--no-documents".into());
    }
    if body["companies"] != Value::Bool(true) {
        args.push("--no-companies".into());
    }
    if body["ai"] == Value::Bool(true) {
        // Só as melhores: cada ficha consome créditos da API.
        args.extend(["--ai".to_string(), "--ai-max".into(), "10".into()]);
    }
    Ok(args)
}

fn start_scan(body: &Value, cfg: &Config, job: &Shared) -> Result<Value, String> {
    let args = scan_args(body)?;
    if let Ok(db) = store::open(&cfg.db) {
        let _ = store::set_setting(&db, "scan_prefs", &body.to_string());
    }
    spawn_job(args, cfg, job)
}

/// Busca de empresas para uma licitação: histórico de contratos e mapa.
fn start_match(body: &Value, cfg: &Config, job: &Shared) -> Result<Value, String> {
    let id = text(body, "id");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Err("licitação inválida".into());
    }
    let db = store::open(&cfg.db).map_err(|e| e.to_string())?;
    if store::get(&db, id).map_err(|e| e.to_string())?.is_none() {
        return Err("licitação não encontrada".into());
    }
    spawn_job(vec!["--match".into(), id.into(), "--company-limit".into(), "20".into()], cfg, job)
}

fn query_param<'a>(query: &'a str, key: &str) -> &'a str {
    query.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default()
}

fn target(db: &rusqlite::Connection) -> crate::ai::Target {
    let prefs = object_setting(db, "scan_prefs");
    let num = |k: &str, default: f64| prefs[k].as_f64().unwrap_or(default);
    crate::ai::Target { min_value: num("min_value", 5000.0), max_value: num("max_value", 60000.0) }
}

/// Pedido de análise para colar numa conversa com o Claude. `docs=1` baixa os
/// anexos e inclui o texto (mais lento; útil quando a conversa não abre links).
fn prompt(path: &str, query: &str) -> Result<Value, String> {
    let id = query_param(query, "id");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Err("licitação inválida".into());
    }
    let db = store::open(path).map_err(|e| e.to_string())?;
    let o = store::get(&db, id).map_err(|e| e.to_string())?.ok_or("licitação não encontrada")?;
    let today = Local::now().format("%Y-%m-%d").to_string();
    let gathered = (query_param(query, "docs") == "1").then(|| {
        let http = crate::pncp::Http::new(60, 1);
        crate::ai::gather(&http, &o.documents, 400_000)
    });
    let text = crate::ai::chat_prompt(&o, gathered.as_ref(), target(&db), &today);
    Ok(json!({"text": text, "skipped": gathered.map(|g| g.skipped).unwrap_or_default()}))
}

fn import_ai(path: &str, body: &Value) -> Result<Value, String> {
    let db = store::open(path).map_err(|e| e.to_string())?;
    let ficha = crate::ai::import(&db, text(body, "id"), text(body, "text"), &now())?;
    Ok(json!({"ok": true, "ai": ficha}))
}

/// Ficha da IA para uma licitação, com a faixa de valor da última busca.
fn start_analyze(body: &Value, cfg: &Config, job: &Shared) -> Result<Value, String> {
    let id = text(body, "id");
    if id.is_empty() || id.starts_with('-') {
        return Err("licitação inválida".into());
    }
    if !crate::ai::Config::available() {
        return Err("defina ANTHROPIC_API_KEY no ambiente do servidor para usar a análise por IA".into());
    }
    let db = store::open(&cfg.db).map_err(|e| e.to_string())?;
    if store::get(&db, id).map_err(|e| e.to_string())?.is_none() {
        return Err("licitação não encontrada".into());
    }
    let prefs = object_setting(&db, "scan_prefs");
    let num = |k: &str, default: f64| prefs[k].as_f64().unwrap_or(default);
    let mut args = vec![
        "--analyze".to_string(), id.to_string(),
        "--min-value".into(), format!("{}", num("min_value", 5000.0)),
        "--max-value".into(), format!("{}", num("max_value", 60000.0)),
        "--company-limit".into(), "20".into(),
    ];
    if body["companies"] == Value::Bool(false) {
        args.push("--no-companies".into());
    }
    spawn_job(args, cfg, job)
}

fn spawn_job(mut args: Vec<String>, cfg: &Config, job: &Shared) -> Result<Value, String> {
    let kind = match args.first().map(String::as_str) {
        Some("--analyze") => "analyze",
        Some("--match") => "match",
        _ => "scan",
    };
    args.extend(["--db".to_string(), cfg.db.clone(), "--output".into(), cfg.output.clone()]);
    {
        let mut j = job.lock().unwrap();
        // Duas buscas simultâneas disputariam o banco; o README já pede uma por vez.
        if j.running {
            return Err("já existe uma busca ou análise em andamento".into());
        }
        *j = Job { kind: kind.into(), running: true, started: now(), ..Job::default() };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let child = Command::new(exe).args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            *job.lock().unwrap() = Job { finished: now(), code: Some(-1), log: vec![format!("não foi possível iniciar a busca: {e}")], ..Job::default() };
            return Err(e.to_string());
        }
    };
    let readers: Vec<_> = [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)]
        .into_iter()
        .flatten()
        .map(|stream| {
            let job = Arc::clone(job);
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    job.lock().unwrap().log.push(line);
                }
            })
        })
        .collect();
    let job = Arc::clone(job);
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        for r in readers {
            let _ = r.join();
        }
        let mut j = job.lock().unwrap();
        j.running = false;
        j.finished = now();
        j.code = Some(code);
    });
    Ok(json!({"ok": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_basic_auth() {
        assert_eq!(base64_decode("dXNlcjpzZWNyZXQ=").unwrap(), b"user:secret");
        assert!(base64_decode("***").is_none());
    }

    #[test]
    fn builds_scan_arguments() {
        let args = scan_args(&json!({"sectors": ["software", "hardware"], "ufs": ["sp", "MG"], "min_value": 1000,
            "max_value": 9000, "days": 15, "documents": true, "companies": false})).unwrap();
        let line = args.join(" ");
        assert!(line.contains("--sectors software,hardware"));
        assert!(line.contains("--uf SP,MG"));
        assert!(line.contains("--max-pages 10"));
        assert!(line.contains("--no-companies"));
        assert!(!line.contains("--no-documents"));
        assert!(!line.contains("--ai"));
        let with_ai = scan_args(&json!({"sectors": ["limpeza"], "ai": true})).unwrap().join(" ");
        assert!(with_ai.contains("--sectors limpeza") && with_ai.contains("--ai --ai-max 10"));
    }

    #[test]
    fn rejects_bad_scan_input() {
        assert!(scan_args(&json!({"sectors": []})).is_err());
        assert!(scan_args(&json!({"sectors": ["padaria"]})).is_err());
        assert!(scan_args(&json!({"sectors": ["software"], "ufs": ["S P"]})).is_err());
        assert!(scan_args(&json!({"sectors": ["software"], "min_value": 10, "max_value": 1})).is_err());
    }
}
