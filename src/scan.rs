//! Filtra, enriquece e grava cada contratação recebida.

use crate::classify::{classify, Sector};
use crate::pncp::{self, as_date, pick_str, Fetch, Record};
use crate::score::{analyze, capability_signals, requirements, Tender, ValueRange};
use crate::store::{self, Doc, Opportunity};
use crate::text::{has_any, norm};
use chrono::NaiveDate;
use rusqlite::Connection;

#[derive(Clone, Debug)]
pub struct Filters {
    pub sectors: Vec<Sector>,
    /// Siglas de UF; vazio aceita todas.
    pub ufs: Vec<String>,
    pub range: ValueRange,
}

impl Default for Filters {
    fn default() -> Self {
        Filters { sectors: vec![Sector::Software], ufs: Vec::new(), range: ValueRange::default() }
    }
}

pub struct Context<'a> {
    pub fetch: &'a dyn Fetch,
    pub filters: &'a Filters,
    pub include_docs: bool,
    pub today: NaiveDate,
    pub now: &'a str,
}

/// Dispensas costumam receber propostas por poucos dias úteis. Um prazo de
/// meses depois da publicação quase sempre é erro de cadastro do órgão (ex.:
/// aviso com 22/10/2025 lançado no PNCP como 22/10/2026), e o prazo real já
/// passou. Credenciamentos ficam abertos de propósito e não entram.
const DISPENSA_MAX_DAYS: i64 = 90;

pub fn suspicious_deadline(modality: &str, object: &str, published: &str, closes: &str) -> bool {
    let (Some(p), Some(c)) = (as_date(published), as_date(closes)) else { return false };
    let m = norm(modality);
    has_any(&m, &["dispensa"]) && !has_any(&norm(object), &["credenciamento", "chamamento"]) && (c - p).num_days() > DISPENSA_MAX_DAYS
}

const SUSPICIOUS_NOTE: &str = " Prazo de propostas incomum para dispensa (meses após a publicação): provável erro de data no PNCP; confira o aviso.";

/// Aplica as regras de classificação atuais aos registros salvos: os que
/// deixaram de ser compra relevante saem do banco (salvo se estiverem no
/// funil), e os que mudaram de setor são atualizados. Retorna (removidos, alterados).
pub fn reclassify(db: &Connection) -> rusqlite::Result<(usize, usize)> {
    let tracked = store::pipeline(db)?;
    let (mut removed, mut changed) = (0, 0);
    for o in store::all(db)? {
        match classify(&o.object_text).sector {
            None if !tracked.contains_key(&o.id) => {
                db.execute("DELETE FROM opportunities WHERE id=?1", [&o.id])?;
                removed += 1;
            }
            Some(sector) if sector.slug() != o.sector => {
                db.execute("UPDATE opportunities SET sector=?1 WHERE id=?2", [sector.slug(), &o.id])?;
                changed += 1;
            }
            _ => {}
        }
        if o.status == "aberta" && suspicious_deadline(&o.modality, &o.object_text, &o.published, &o.closes) {
            db.execute("UPDATE opportunities SET status='verificar abertura', analysis=analysis || ?1 WHERE id=?2", [SUSPICIOUS_NOTE, &o.id])?;
            changed += 1;
        }
    }
    Ok((removed, changed))
}

/// Documentos lidos por contratação na varredura (a ficha da IA lê mais).
const DOCS_READ: usize = 3;

/// Retorna `true` se a contratação passou nos filtros e foi gravada.
pub fn process(db: &Connection, ctx: &Context, rec: &Record) -> rusqlite::Result<bool> {
    // Só o objeto: `informacaoComplementar` costuma ser texto padrão ("edital
    // disponível no site/portal da transparência") e gerava falsos positivos.
    let class = classify(&rec.object);
    let Some(sector) = class.sector.filter(|s| ctx.filters.sectors.contains(s)) else { return Ok(false) };
    if !ctx.filters.ufs.is_empty() && !ctx.filters.ufs.contains(&rec.uf) {
        return Ok(false);
    }
    let previous = store::previous(db, &rec.id)?;
    let prior_matches = store::company_matches(db, &rec.id)?;
    let fetch_docs = ctx.include_docs && rec.year > 0;
    let raw_docs = if fetch_docs { pncp::documents(ctx.fetch, &rec.cnpj, rec.year, rec.seq) } else { Vec::new() };
    let mut documents = Vec::new();
    let mut texts = Vec::new();
    if fetch_docs {
        for d in raw_docs.iter().take(12) {
            let url = pick_str(d, &["uri", "url", "urlDocumento"]);
            let title = pick_str(d, &["titulo", "tituloDocumento", "nomeArquivo"]);
            let title = if title.is_empty() { "Documento".to_string() } else { title };
            documents.push(Doc { title, url });
        }
        // Os mais relevantes pelo título (TR, edital/aviso, minuta), qualquer
        // que seja o nome: "DISPENSA_ELETRONICA_N_009" também é o aviso.
        let mut readable: Vec<&Doc> = documents.iter().filter(|d| !d.url.is_empty()).collect();
        readable.sort_by_key(|d| crate::ai::priority(&d.title));
        for d in readable.into_iter().take(DOCS_READ) {
            texts.push(pncp::download_text(ctx.fetch, &d.url));
        }
    } else if let Some((docs, _)) = &previous {
        documents = docs.clone();
    }
    let doc_text = texts.join("\n");
    let tender = Tender { object: &rec.object, value: rec.value, modality: &rec.modality };
    let result = analyze(&tender, &class, &doc_text, ctx.filters.range);
    let (score, risks) = (result.score, result.notes.clone());
    let suspicious = suspicious_deadline(&rec.modality, &rec.object, &rec.published, &rec.closes);
    let analysis = match &previous {
        Some((_, analysis)) if !ctx.include_docs && !analysis.is_empty() => analysis.clone(),
        _ => {
            let provenance = if rec.fallback {
                " Fonte de contingência Compras.gov.br; confirme no PNCP antes de participar."
            } else {
                ""
            };
            let all_text = format!("{} {doc_text}", rec.object);
            let signals = capability_signals(&all_text);
            let concrete = if signals.is_empty() { String::new() } else { format!(" Competências públicas a comparar: {}.", signals.join(", ")) };
            let warning = if suspicious { SUSPICIOUS_NOTE } else { "" };
            format!("{risks}. Requisitos identificados: {}.{concrete}{provenance}{warning}", requirements(&all_text))
        }
    };
    let closes = as_date(&rec.closes);
    let status = match closes {
        // Uma publicação sem prazo não é evidência suficiente de propostas
        // abertas, inclusive quando veio diretamente do PNCP.
        None => "verificar abertura",
        Some(_) if suspicious => "verificar abertura",
        Some(d) if d < ctx.today => "encerrada",
        _ => "aberta",
    };
    let title: String = rec.object.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(500).collect();
    let opp = Opportunity {
        id: rec.id.clone(),
        title: if title.is_empty() { "Contratação sem objeto informado".into() } else { title },
        agency: rec.agency.clone(),
        uf: rec.uf.clone(),
        city: rec.city.clone(),
        object_text: rec.object.clone(),
        value: rec.value,
        modality: rec.modality.clone(),
        published: rec.published.clone(),
        closes: rec.closes.clone(),
        url: rec.url(),
        sector: sector.slug().into(),
        documents,
        analysis,
        score,
        status: status.into(),
        blockers: result.blockers,
        // A descoberta de fornecedores roda em lote depois da coleta. Mantemos
        // o resultado anterior caso uma das fontes esteja temporariamente fora.
        company_matches: prior_matches,
        ai_json: String::new(),
        ai_meta: String::new(),
    };
    store::upsert(db, &opp, ctx.now)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pncp::tests::Fake;
    use serde_json::json;

    fn record(object: &str, uf: &str) -> Record {
        Record::from_json(&json!({
            "objetoCompra": object, "orgaoEntidade": {"cnpj": "123"}, "anoCompra": 2026,
            "sequencialCompra": 1, "unidadeOrgao": {"ufSigla": uf}, "valorTotalEstimado": 20000,
            "dataEncerramentoProposta": "2026-10-10T10:00:00"
        }))
        .unwrap()
    }

    fn ctx<'a>(fetch: &'a Fake, filters: &'a Filters, include_docs: bool) -> Context<'a> {
        Context { fetch, filters, include_docs, today: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), now: "now" }
    }

    #[test]
    fn no_documents_preserves_existing_document_links() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let fetch = Fake::new(|_| Ok(json!([{"titulo": "Edital", "url": "https://e.test"}])));
        let filters = Filters::default();
        let rec = record("Desenvolvimento de software", "SP");
        assert!(process(&db, &ctx(&fetch, &filters, true), &rec).unwrap());
        assert!(process(&db, &ctx(&fetch, &filters, false), &rec).unwrap());
        let json: String = db.query_row("SELECT documents_json FROM opportunities", [], |r| r.get(0)).unwrap();
        assert!(json.contains("https://e.test"));
    }

    #[test]
    fn boilerplate_complement_is_ignored() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let fetch = Fake::new(|_| Ok(json!([])));
        let filters = Filters::default();
        let rec = Record::from_json(&json!({
            "objetoCompra": "Aquisição de Materiais de Limpeza.", "orgaoEntidade": {"cnpj": "123"},
            "anoCompra": 2026, "sequencialCompra": 1,
            "informacaoComplementar": "Edital disponível no site e no Portal da Transparência, na internet."
        }))
        .unwrap();
        assert!(!process(&db, &ctx(&fetch, &filters, false), &rec).unwrap());
    }

    #[test]
    fn flags_dispensa_with_deadline_months_after_publication() {
        assert!(suspicious_deadline("Dispensa", "Medicamentos", "2025-11-10T15:26:41", "2026-10-22T12:00:00"));
        assert!(!suspicious_deadline("Dispensa", "Medicamentos", "2026-10-07", "2026-10-20"));
        assert!(!suspicious_deadline("Dispensa", "Credenciamento de restaurantes", "2026-09-01", "2027-09-17"));
        assert!(!suspicious_deadline("Pregão - Eletrônico", "Medicamentos", "2026-01-01", "2026-10-20"));
    }

    #[test]
    fn reclassify_drops_sales_and_keeps_tracked() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        for (id, object) in [("a", "Alienação de bens móveis inservíveis"), ("b", "Leilão de sucatas"), ("c", "Aquisição de material de limpeza")] {
            let mut o = store::tests_support::opportunity();
            o.id = id.into();
            o.object_text = object.into();
            store::upsert(&db, &o, "n").unwrap();
        }
        store::set_pipeline(&db, "b", "triada", "", "n").unwrap();
        assert_eq!(reclassify(&db).unwrap(), (1, 1));
        let ids: Vec<String> = store::all(&db).unwrap().into_iter().map(|o| format!("{}:{}", o.id, o.sector)).collect();
        assert!(ids.contains(&"c:limpeza".to_string()) && ids.iter().any(|i| i.starts_with("b:")) && !ids.iter().any(|i| i.starts_with("a:")), "{ids:?}");
    }

    #[test]
    fn filters_by_sector_and_uf() {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        let fetch = Fake::new(|_| Ok(json!([])));
        let mut filters = Filters { ufs: vec!["SP".into()], ..Filters::default() };
        assert!(!process(&db, &ctx(&fetch, &filters, false), &record("CONTRATAÇÃO DE SESSÕES DE OXIGENOTERAPIA", "SP")).unwrap());
        assert!(!process(&db, &ctx(&fetch, &filters, false), &record("Aquisição de Suprimentos de Informatica", "SP")).unwrap());
        assert!(!process(&db, &ctx(&fetch, &filters, false), &record("Desenvolvimento de software", "RJ")).unwrap());
        assert!(process(&db, &ctx(&fetch, &filters, false), &record("Desenvolvimento de software", "SP")).unwrap());
        filters.sectors = vec![Sector::Hardware];
        assert!(process(&db, &ctx(&fetch, &filters, false), &record("Aquisição de Suprimentos de Informatica", "SP")).unwrap());
    }
}
