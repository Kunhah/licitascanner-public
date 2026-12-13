use chrono::{Duration, Local};
use licitascanner::ai;
use licitascanner::classify::Sector;
use licitascanner::pncp::{self, Fetch, Http, Record};
use licitascanner::report;
use licitascanner::scan::{self, Context, Filters};
use licitascanner::store;
use licitascanner::text::norm;
use licitascanner::whatsapp;
use std::process::ExitCode;

const HELP: &str = "\
licitascanner — radar de licitações do PNCP

Uso: licitascanner [opções]

Busca:
  --days N              dias à frente para o encerramento das propostas (30)
  --pub-days N          dias para trás no índice de publicações recentes (30); reduza ao usar a modalidade 8
  --modalities L        códigos PNCP separados por vírgula (1–14, todas as modalidades)
  --max-pages N         páginas de 50 registros por modalidade e fonte PNCP (80)
  --timeout S           timeout por chamada, em segundos (20)
  --retries N           tentativas extras por chamada (0)
  --no-fallback         não consulta Dados Abertos do Compras.gov.br como fonte complementar
  --no-documents        não baixa nem analisa editais e termos de referência
  --extra-source URL    API JSON adicional no formato PNCP (repita para várias fontes)
  --no-companies        não procura empresas para as licitações
  --company-limit N     empresas por licitação (50)
  --match-top N         procura empresas só para as N melhores abertas sem bloqueio (40)
  --match ID            só procura empresas para esta licitação do banco (repita para várias)
  --no-history          não usa contratos anteriores do PNCP (quem já forneceu o mesmo objeto)
  --no-map              não usa o mapa (OpenStreetMap/Overture); por padrão ele só
                        complementa quando há menos de 5 empresas com histórico
  --map-always          usa o mapa sempre, para listar também quem ainda não vende ao governo

Análise por IA (Claude; exige ANTHROPIC_API_KEY, ver README):
  --ai                  lê edital/TR/minuta das melhores abertas e gera a ficha de extração
  --ai-max N            máximo de licitações analisadas por execução (10)
  --ai-min-score N      nota mínima para analisar (50)
  --analyze ID          só analisa esta licitação do banco, mesmo sem mudança (repita para várias)

Manutenção:
  --reclassify          aplica as regras de setor atuais ao banco, sem consultar o PNCP
                        (também roda no início de cada busca)

Filtros:
  --sectors L           setores separados por vírgula (software); --help-sectors lista todos
  --uf L                siglas de UF separadas por vírgula, ex.: SP,RJ (todas)
  --min-value R$        início da faixa de valor priorizada (5000)
  --max-value R$        fim da faixa de valor priorizada (60000)

Saída:
  --db ARQ              banco SQLite (licitascanner.sqlite3)
  --output ARQ          relatório Markdown (oportunidades.md)

Alertas no WhatsApp (ver README):
  --notify              envia as oportunidades abertas ainda não enviadas
  --notify-dry-run      mostra as mensagens sem enviar
  --notify-min-score N  nota mínima para alertar (70)
  --notify-max N        máximo de alertas por número em cada execução (10)
  --notify-only         não consulta o PNCP; só envia o que já está no banco

Interface web:
  --serve               abre a interface no navegador em vez de buscar
  --host H              endereço de escuta (127.0.0.1; use 0.0.0.0 no Docker)
  --port N              porta (8080)
                        LICITASCANNER_WEB_PASSWORD exige senha (HTTP Basic)

  -h, --help            mostra esta ajuda
";

fn sectors_help() -> String {
    Sector::ALL.iter().map(|s| format!("  {:<22}{}\n", s.slug(), s.label())).collect()
}

struct Args {
    days: i64,
    pub_days: i64,
    modalities: Vec<u32>,
    max_pages: u32,
    timeout: u64,
    retries: u32,
    fallback: bool,
    documents: bool,
    companies: bool,
    company_limit: usize,
    extra_sources: Vec<String>,
    filters: Filters,
    db: String,
    output: String,
    notify: bool,
    notify_dry_run: bool,
    notify_min_score: u8,
    notify_max: usize,
    notify_only: bool,
    serve: bool,
    host: String,
    port: u16,
    ai: bool,
    ai_max: usize,
    ai_min_score: u8,
    analyze: Vec<String>,
    reclassify: bool,
    match_top: usize,
    match_ids: Vec<String>,
    history: bool,
    map: bool,
    map_always: bool,
}

enum Parsed {
    Run(Box<Args>),
    Help,
    Sectors,
}

fn list<T>(value: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(parse).collect()
}

fn parse_args(mut it: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut a = Args {
        days: 30,
        pub_days: 30,
        modalities: (1..=14).collect(),
        max_pages: 80,
        timeout: 20,
        retries: 0,
        fallback: true,
        documents: true,
        companies: true,
        company_limit: 50,
        extra_sources: Vec::new(),
        filters: Filters::default(),
        db: "licitascanner.sqlite3".into(),
        output: "oportunidades.md".into(),
        notify: false,
        notify_dry_run: false,
        notify_min_score: 70,
        notify_max: 10,
        notify_only: false,
        serve: false,
        host: "127.0.0.1".into(),
        port: 8080,
        ai: false,
        ai_max: 10,
        ai_min_score: 50,
        analyze: Vec::new(),
        reclassify: false,
        match_top: 40,
        match_ids: Vec::new(),
        history: true,
        map: true,
        map_always: false,
    };
    while let Some(flag) = it.next() {
        let (name, inline) = match flag.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (flag.clone(), None),
        };
        let mut value = || inline.clone().or_else(|| it.next()).ok_or(format!("{name} precisa de um valor"));
        let bad = |name: &str| format!("valor inválido para {name}");
        match name.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "--help-sectors" => return Ok(Parsed::Sectors),
            "--ai" => a.ai = true,
            "--ai-max" => a.ai_max = value()?.parse().map_err(|_| bad(&name))?,
            "--ai-min-score" => a.ai_min_score = value()?.parse().map_err(|_| bad(&name))?,
            "--analyze" => a.analyze.push(value()?),
            "--reclassify" => a.reclassify = true,
            "--match-top" => a.match_top = value()?.parse().map_err(|_| bad(&name))?,
            "--match" => a.match_ids.push(value()?),
            "--no-history" => a.history = false,
            "--no-map" => a.map = false,
            "--map-always" => a.map_always = true,
            "--days" => a.days = value()?.parse().map_err(|_| bad(&name))?,
            "--pub-days" => a.pub_days = value()?.parse().map_err(|_| bad(&name))?,
            "--modalities" => a.modalities = list(&value()?, |s| s.parse().ok()).ok_or(bad(&name))?,
            "--max-pages" => a.max_pages = value()?.parse().map_err(|_| bad(&name))?,
            "--timeout" => a.timeout = value()?.parse().map_err(|_| bad(&name))?,
            "--retries" => a.retries = value()?.parse().map_err(|_| bad(&name))?,
            "--no-fallback" => a.fallback = false,
            "--no-documents" => a.documents = false,
            "--no-companies" => a.companies = false,
            "--company-limit" => a.company_limit = value()?.parse().map_err(|_| bad(&name))?,
            "--extra-source" => a.extra_sources.push(value()?),
            "--sectors" => a.filters.sectors = list(&value()?, Sector::from_slug).ok_or(bad(&name))?,
            "--uf" => a.filters.ufs = list(&value()?, |s| Some(s.to_uppercase())).ok_or(bad(&name))?,
            "--min-value" => a.filters.range.min = value()?.parse().map_err(|_| bad(&name))?,
            "--max-value" => a.filters.range.max = value()?.parse().map_err(|_| bad(&name))?,
            "--db" => a.db = value()?,
            "--output" => a.output = value()?,
            "--notify" => a.notify = true,
            "--notify-dry-run" => a.notify_dry_run = true,
            "--notify-min-score" => a.notify_min_score = value()?.parse().map_err(|_| bad(&name))?,
            "--notify-max" => a.notify_max = value()?.parse().map_err(|_| bad(&name))?,
            "--notify-only" => a.notify_only = true,
            "--serve" => a.serve = true,
            "--host" => a.host = value()?,
            "--port" => a.port = value()?.parse().map_err(|_| bad(&name))?,
            other => return Err(format!("opção desconhecida: {other} (use --help)")),
        }
    }
    if a.timeout == 0 || a.max_pages == 0 || a.company_limit == 0 || a.match_top == 0 {
        return Err("--timeout, --max-pages e --company-limit devem ser positivos".into());
    }
    if a.modalities.is_empty() || a.filters.sectors.is_empty() {
        return Err("--modalities e --sectors devem ter ao menos um item".into());
    }
    if a.filters.range.min > a.filters.range.max {
        return Err("--min-value não pode ser maior que --max-value".into());
    }
    if a.notify_only {
        a.notify = !a.notify_dry_run;
    }
    Ok(Parsed::Run(Box::new(a)))
}

fn criteria(f: &Filters) -> String {
    let sectors: Vec<_> = f.sectors.iter().map(|s| s.label()).collect();
    let ufs = if f.ufs.is_empty() { "todas as UFs".to_string() } else { f.ufs.join(", ") };
    format!(
        "setores {}; {ufs}; faixa {}–{}; dispensa, execução remota e ME/EPP somam pontos; bloqueios limitam a nota a 45",
        sectors.join(", "),
        report::money(f.range.min),
        report::money(f.range.max)
    )
}

/// Fichas da IA para `ids`. Falhas de uma licitação não param as demais.
#[allow(clippy::too_many_arguments)]
fn run_ai(db: &rusqlite::Connection, http: &Http, cfg: &ai::Config, ids: &[String], limit: usize, a: &Args, force: bool, now: &str) -> (Vec<String>, Vec<String>) {
    let llm = ai::Anthropic::new(cfg.clone());
    let target = ai::Target { min_value: a.filters.range.min, max_value: a.filters.range.max };
    let (mut analyzed, mut errors) = (Vec::new(), Vec::new());
    for id in ids {
        if analyzed.len() >= limit {
            break;
        }
        println!("IA: analisando {id}…");
        match ai::analyze(db, http, &llm, cfg, id, target, force, now) {
            Ok(ai::Outcome::Analyzed) => analyzed.push(id.clone()),
            Ok(ai::Outcome::Unchanged) => {}
            Err(e) => errors.push(format!("{id}: {e}")),
        }
    }
    (analyzed, errors)
}

const EXCLUSIVE_NOTE: &str = "exclusiva para ME/EPP: confirme o porte do cliente";

/// Empresas para as licitações: primeiro quem já tem contratos públicos do
/// mesmo objeto (histórico no PNCP), depois o mapa como complemento.
fn find_companies(db: &rusqlite::Connection, http: &Http, a: &Args, only: Option<&[String]>, now: &str, today: chrono::NaiveDate) -> Result<usize, String> {
    const ENOUGH_WITH_HISTORY: usize = 5;
    let current = store::all(db).map_err(|e| e.to_string())?;
    let mut targets: Vec<&store::Opportunity> = match only {
        Some(ids) => current.iter().filter(|o| ids.contains(&o.id)).collect(),
        None => current.iter().filter(|o| o.status == "aberta" && o.blockers.is_empty()).collect(),
    };
    if only.is_none() {
        targets.sort_by(|x, y| y.score.cmp(&x.score).then_with(|| x.closes.cmp(&y.closes)));
        targets.truncate(a.match_top);
    }
    let mut matched = 0;
    for (i, o) in targets.iter().enumerate() {
        let mut o = (*o).clone();
        // Pedido explícito: relê os documentos para não perder exigências que a
        // varredura não viu (ex.: exclusividade ME/EPP só no aviso).
        if only.is_some() {
            let text = licitascanner::ai::gather(http, &o.documents, 200_000).docs.iter().map(|d| d.text.as_str()).collect::<Vec<_>>().join("\n");
            let exclusive = licitascanner::score::me_epp_exclusive(&norm(&licitascanner::score::strip_unchecked(&text)));
            let noted = o.analysis.contains(EXCLUSIVE_NOTE);
            if exclusive && !noted {
                o.analysis.push_str(&format!(" {EXCLUSIVE_NOTE}."));
            } else if !exclusive && noted && !text.is_empty() {
                o.analysis = o.analysis.replace(&format!("; {EXCLUSIVE_NOTE}"), "").replace(&format!(" {EXCLUSIVE_NOTE}."), "");
            }
            if exclusive != noted {
                db.execute("UPDATE opportunities SET analysis=?1 WHERE id=?2", [&o.analysis, &o.id]).map_err(|e| e.to_string())?;
            }
        }
        let o = &o;
        let mut found = if a.history { licitascanner::history::find(db, http, o, a.company_limit, today) } else { Vec::new() };
        let with_history = found.len();
        if a.map && (a.map_always || with_history < ENOUGH_WITH_HISTORY) && !o.city.is_empty() {
            for m in licitascanner::suppliers::find(http, o, a.company_limit) {
                let same = |x: &store::CompanyMatch| (!m.cnpj.is_empty() && x.cnpj == m.cnpj) || norm(&x.name) == norm(&m.name);
                if !found.iter().any(same) {
                    found.push(m);
                }
            }
        }
        found.sort_by(|x, y| y.score.cmp(&x.score).then_with(|| x.name.cmp(&y.name)));
        // Com o mapa sempre ligado, as duas listas cabem inteiras.
        found.truncate(if a.map_always { a.company_limit * 2 } else { a.company_limit });
        println!("Empresas {}/{}: {} — {with_history} com contratos semelhantes, {} no total.", i + 1, targets.len(), o.id, found.len());
        if !found.is_empty() {
            store::update_company_matches(db, &o.id, &found, now).map_err(|e| e.to_string())?;
            matched += 1;
        }
    }
    Ok(matched)
}

fn run(a: &Args) -> Result<u8, String> {
    // Configuração incompleta falha antes da consulta, que pode levar minutos.
    let ai_cfg = if a.ai || !a.analyze.is_empty() {
        match ai::Config::from_env() {
            Ok(cfg) => Some(cfg),
            Err(e) => {
                eprintln!("{e}");
                return Ok(64);
            }
        }
    } else {
        None
    };
    let whatsapp = if a.notify && !a.notify_dry_run {
        match whatsapp::Config::from_env() {
            Ok(cfg) => Some(cfg),
            Err(e) => {
                eprintln!("{e} (veja whatsapp.env.example)");
                return Ok(64);
            }
        }
    } else {
        None
    };
    let db = store::open(&a.db).map_err(|e| format!("não foi possível abrir {}: {e}", a.db))?;
    let http = Http::new(a.timeout, a.retries);
    let now = Local::now();
    let today = now.date_naive();
    let stamp = now.format("%d/%m/%Y %H:%M").to_string();
    let now_iso = now.format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut code = 0;

    let (removed, changed) = scan::reclassify(&db).map_err(|e| e.to_string())?;
    if removed + changed > 0 {
        println!("Reclassificação: {removed} registro(s) removido(s), {changed} com setor atualizado.");
    }
    if a.reclassify {
        let rows = store::all(&db).map_err(|e| e.to_string())?;
        std::fs::write(&a.output, report::render(&rows, &stamp, &criteria(&a.filters)))
            .map_err(|e| format!("não foi possível gravar {}: {e}", a.output))?;
        return Ok(0);
    }

    if !a.match_ids.is_empty() {
        let matched = find_companies(&db, &http, a, Some(&a.match_ids), &now_iso, today)?;
        let rows = store::all(&db).map_err(|e| e.to_string())?;
        std::fs::write(&a.output, report::render(&rows, &stamp, &criteria(&a.filters)))
            .map_err(|e| format!("não foi possível gravar {}: {e}", a.output))?;
        println!("Empresas: candidatos associados a {matched} licitação(ões).");
        return Ok(0);
    }

    if !a.analyze.is_empty() {
        let cfg = ai_cfg.as_ref().expect("configurada acima");
        let (done, errors) = run_ai(&db, &http, cfg, &a.analyze, usize::MAX, a, true, &now_iso);
        for e in &errors {
            eprintln!("IA: falha em {e}");
        }
        if a.companies && !done.is_empty() {
            find_companies(&db, &http, a, Some(&done), &now_iso, today)?;
        }
        let rows = store::all(&db).map_err(|e| e.to_string())?;
        std::fs::write(&a.output, report::render(&rows, &stamp, &criteria(&a.filters)))
            .map_err(|e| format!("não foi possível gravar {}: {e}", a.output))?;
        println!("IA: {} ficha(s) gerada(s) com {}.", done.len(), cfg.model);
        return Ok(if errors.is_empty() { 0 } else { 5 });
    }

    if !a.notify_only {
        // Cada modalidade é gravada assim que termina: uma busca interrompida
        // (limite do PNCP, queda de rede, Ctrl-C) não perde o que já veio.
        store::refresh_status(&db, today).map_err(|e| e.to_string())?;
        let ctx = Context { fetch: &http, filters: &a.filters, include_docs: a.documents, today, now: &now_iso };
        let mut seen = std::collections::HashSet::new();
        let (mut received, mut saved) = (0usize, 0usize);
        let mut db_error: Option<String> = None;
        let mut ingest = |batch: &[serde_json::Value]| {
            if db_error.is_some() {
                return;
            }
            let fresh: Vec<Record> = batch.iter().filter_map(Record::from_json).filter(|r| seen.insert(r.id.clone())).collect();
            received += fresh.len();
            let before = saved;
            for rec in &fresh {
                match scan::process(&db, &ctx, rec) {
                    Ok(true) => saved += 1,
                    Ok(false) => {}
                    Err(e) => {
                        db_error = Some(e.to_string());
                        return;
                    }
                }
            }
            if !fresh.is_empty() {
                eprintln!("  {} novo(s), {} relevante(s) gravada(s); total {saved} de {received}.", fresh.len(), saved - before);
            }
        };
        let (mut failures, source) = match pncp::search(&http, today + Duration::days(a.days), &a.modalities, 50, a.max_pages, &mut ingest) {
            Ok(r) => (r.failures, "PNCP + publicações recentes + Compras.gov.br"),
            Err(e) if a.fallback => {
                let rows = pncp::fallback_search(&http, today - Duration::days(60), today, &[8, 6, 4], a.max_pages);
                if rows.is_empty() {
                    return Err(format!("{e} | Fallback Compras.gov.br também indisponível"));
                }
                ingest(&rows);
                (vec![format!("PNCP indisponível; usado fallback Compras.gov.br: {e}")], "Compras.gov.br (contingência)")
            }
            Err(e) => return Err(e),
        };
        // O índice de publicações cobre atrasos de indexação; a fonte não
        // confirma abertura se não trouxer data de encerramento.
        let published = pncp::publication_search(&http, today - Duration::days(a.pub_days), today, &a.modalities, 50, a.max_pages, &mut ingest);
        failures.extend(published.failures);
        // Compras.gov é complementar mesmo com PNCP no ar. Ele não recebe
        // modalidades sem equivalência conhecida, por isso usa somente 8/6/4.
        if a.fallback {
            let rows = pncp::fallback_search(&http, today - Duration::days(60), today, &[8, 6, 4], a.max_pages);
            eprintln!("Compras.gov.br: {} registro(s).", rows.len());
            ingest(&rows);
        }
        for url in &a.extra_sources {
            match http.get_json(url) {
                Ok(payload) => ingest(&pncp::external_records(payload)),
                Err(e) => failures.push(format!("fonte adicional {url}: {e}")),
            }
        }
        if let Some(e) = db_error {
            return Err(e);
        }
        // A IA vem antes dos fornecedores: os termos de busca que ela sugere
        // descrevem melhor quem fornece o objeto do que a lista fixa do setor.
        if let Some(cfg) = &ai_cfg {
            let ids = ai::candidates(&db, a.ai_min_score).map_err(|e| e.to_string())?;
            let (done, errors) = run_ai(&db, &http, cfg, &ids, a.ai_max, a, false, &now_iso);
            println!("IA: {} ficha(s) nova(s) ou atualizada(s) com {}.", done.len(), cfg.model);
            for e in &errors {
                eprintln!("IA: falha em {e}");
            }
            if !errors.is_empty() {
                code = 5;
            }
        }
        if a.companies {
            let matched = find_companies(&db, &http, a, None, &now_iso, today)?;
            if matched > 0 { println!("Fornecedores: candidatos públicos associados a {matched} licitação(ões)."); }
        }
        let rows = store::all(&db).map_err(|e| e.to_string())?;
        std::fs::write(&a.output, report::render(&rows, &stamp, &criteria(&a.filters)))
            .map_err(|e| format!("não foi possível gravar {}: {e}", a.output))?;
        let suffix = if failures.is_empty() { String::new() } else { format!(" Falhas parciais: {}", failures.join("; ")) };
        println!("Consulta concluída ({source}): {received} registros recebidos; {saved} oportunidades relevantes salvas.{suffix}");
    }

    if a.notify_dry_run {
        let msgs = whatsapp::preview(&db, a.notify_min_score, a.notify_max).map_err(|e| e.to_string())?;
        println!("{} alerta(s) seriam enviados a cada número:", msgs.len());
        for m in msgs {
            println!("\n---\n{m}");
        }
    } else if let Some(cfg) = whatsapp {
        let out = whatsapp::notify(&db, &http, &cfg, a.notify_min_score, a.notify_max, &now_iso).map_err(|e| e.to_string())?;
        println!("WhatsApp: {} alerta(s) enviados para {} número(s).", out.sent, cfg.recipients.len());
        for e in &out.errors {
            eprintln!("WhatsApp: falha ao enviar para {e}");
        }
        if !out.errors.is_empty() {
            code = 4;
        }
    }
    Ok(code)
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Parsed::Run(a)) => a,
        Ok(Parsed::Help) => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Sectors) => {
            print!("Setores disponíveis para --sectors:\n{}", sectors_help());
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(64);
        }
    };
    if args.serve {
        let password = std::env::var("LICITASCANNER_WEB_PASSWORD").ok().filter(|p| !p.is_empty());
        let local = matches!(args.host.as_str(), "127.0.0.1" | "localhost" | "::1");
        if !local && password.is_none() {
            eprintln!("aviso: interface exposta em {} sem senha; defina LICITASCANNER_WEB_PASSWORD", args.host);
        }
        let cfg = licitascanner::web::Config { host: args.host, port: args.port, db: args.db, output: args.output, password };
        return match licitascanner::web::serve(cfg) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(64)
            }
        };
    }
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            // O relatório anterior é preservado: só gravamos após uma consulta bem-sucedida.
            eprintln!("{e}");
            ExitCode::from(if e.contains("database is locked") { 3 } else { 2 })
        }
    }
}
