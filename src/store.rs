//! Histórico local em SQLite: oportunidades e alertas já enviados.

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    // A espera evita falhar ao término de uma execução interrompida.
    db.busy_timeout(std::time::Duration::from_secs(30))?;
    init(&db)?;
    Ok(db)
}

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS opportunities (
          id TEXT PRIMARY KEY, title TEXT NOT NULL, agency TEXT NOT NULL, uf TEXT NOT NULL,
          city TEXT NOT NULL DEFAULT '', object_text TEXT NOT NULL, value REAL NOT NULL, modality TEXT NOT NULL, published TEXT NOT NULL,
          closes TEXT NOT NULL, url TEXT NOT NULL, sector TEXT NOT NULL,
          documents_json TEXT NOT NULL DEFAULT '[]', analysis TEXT NOT NULL DEFAULT '',
          score INTEGER NOT NULL, status TEXT NOT NULL, company_matches_json TEXT NOT NULL DEFAULT '[]', updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS notifications (
          opportunity_id TEXT NOT NULL, channel TEXT NOT NULL, recipient TEXT NOT NULL, sent_at TEXT NOT NULL,
          PRIMARY KEY (opportunity_id, channel, recipient)
        );
        CREATE TABLE IF NOT EXISTS pipeline (
          opportunity_id TEXT PRIMARY KEY, stage TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '', updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS company_status (
          opportunity_id TEXT NOT NULL, company TEXT NOT NULL, status TEXT NOT NULL, notes TEXT NOT NULL DEFAULT '',
          updated_at TEXT NOT NULL, PRIMARY KEY (opportunity_id, company)
        );
        CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS cnpj_cache (cnpj TEXT PRIMARY KEY, json TEXT NOT NULL, fetched_at TEXT NOT NULL);",
    )?;
    // Bancos criados em versões anteriores recebem os campos sem perder histórico.
    let mut stmt = db.prepare("PRAGMA table_info(opportunities)")?;
    let fields: Vec<String> = stmt.query_map([], |r| r.get(1))?.collect::<rusqlite::Result<_>>()?;
    if !fields.iter().any(|f| f == "city") {
        db.execute("ALTER TABLE opportunities ADD COLUMN city TEXT NOT NULL DEFAULT ''", [])?;
    }
    for (name, ddl) in [
        ("company_matches_json", "company_matches_json TEXT NOT NULL DEFAULT '[]'"),
        ("blockers_json", "blockers_json TEXT NOT NULL DEFAULT '[]'"),
        ("ai_json", "ai_json TEXT NOT NULL DEFAULT ''"),
        ("ai_meta", "ai_meta TEXT NOT NULL DEFAULT ''"),
    ] {
        if !fields.iter().any(|f| f == name) {
            db.execute(&format!("ALTER TABLE opportunities ADD COLUMN {ddl}"), [])?;
        }
    }
    // O funil passou a seguir o pipeline do manual operacional (seção 18.1):
    // o usuário é consultor, e a empresa cliente é quem disputa.
    db.execute_batch(
        "UPDATE pipeline SET stage='triada' WHERE stage='interesse';
         UPDATE pipeline SET stage='go' WHERE stage='preparando proposta';
         UPDATE pipeline SET stage='no-go' WHERE stage='descartada';
         UPDATE company_status SET status='qualificada' WHERE status='cotação recebida';
         UPDATE company_status SET status='assessoria contratada' WHERE status='parceira';
         UPDATE company_status SET status='sem interesse' WHERE status='descartada';",
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct Opportunity {
    pub id: String,
    pub title: String,
    pub agency: String,
    pub uf: String,
    pub city: String,
    pub object_text: String,
    pub value: f64,
    pub modality: String,
    pub published: String,
    pub closes: String,
    pub url: String,
    pub sector: String,
    pub documents: Vec<Doc>,
    pub analysis: String,
    pub score: u8,
    pub status: String,
    /// Impedimentos prováveis para uma empresa pequena, achados pelas regras.
    pub blockers: Vec<String>,
    pub company_matches: Vec<CompanyMatch>,
    /// Ficha de extração gerada pela IA (JSON), vazia se não analisada.
    pub ai_json: String,
    /// Modelo, data, hash dos documentos e erro da última análise (JSON).
    pub ai_meta: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompanyMatch {
    pub name: String,
    pub category: String,
    pub address: String,
    pub website: String,
    pub source: String,
    pub cnpj: String,
    pub score: u8,
    pub evidence: String,
    /// Pontos de validação que não apareceram em fontes públicas.
    pub gaps: String,
    /// Impedimentos confirmados em fonte pública (CNPJ inativo, porte...).
    pub blockers: String,
    /// Alta, média ou baixa: qualidade e quantidade das fontes, não a qualidade da empresa.
    pub confidence: String,
    /// Contratos públicos semelhantes que sustentam a indicação.
    pub contracts: Vec<Doc>,
}

pub fn matches_to_json(matches: &[CompanyMatch]) -> String {
    Value::Array(matches.iter().map(|m| json!({"name":m.name,"category":m.category,"address":m.address,"website":m.website,"source":m.source,"cnpj":m.cnpj,"score":m.score,"evidence":m.evidence,"gaps":m.gaps,"blockers":m.blockers,"confidence":m.confidence,"contracts":m.contracts.iter().map(|d| json!({"title": d.title, "url": d.url})).collect::<Vec<_>>()})).collect()).to_string()
}

pub fn matches_from_json(s: &str) -> Vec<CompanyMatch> {
    serde_json::from_str::<Value>(s).unwrap_or(Value::Null).as_array().into_iter().flatten().map(|m| CompanyMatch {
        name: m["name"].as_str().unwrap_or("Empresa sem nome").to_string(), category: m["category"].as_str().unwrap_or_default().to_string(),
        address: m["address"].as_str().unwrap_or_default().to_string(), website: m["website"].as_str().unwrap_or_default().to_string(),
        source: m["source"].as_str().unwrap_or_default().to_string(), cnpj: m["cnpj"].as_str().unwrap_or_default().to_string(),
        blockers: m["blockers"].as_str().unwrap_or_default().to_string(), score: m["score"].as_u64().unwrap_or(0) as u8, evidence: m["evidence"].as_str().unwrap_or_default().to_string(), gaps: m["gaps"].as_str().unwrap_or("CNPJ, atestados e requisitos do edital não confirmados").to_string(), confidence: m["confidence"].as_str().unwrap_or("baixa").to_string(),
        contracts: docs_from_json(&m["contracts"].to_string()),
    }).collect()
}

pub fn strings_to_json(items: &[String]) -> String {
    Value::from(items.to_vec()).to_string()
}

pub fn strings_from_json(s: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(s).unwrap_or_default()
}

pub fn docs_to_json(docs: &[Doc]) -> String {
    Value::Array(docs.iter().map(|d| json!({"title": d.title, "url": d.url})).collect()).to_string()
}

pub fn docs_from_json(s: &str) -> Vec<Doc> {
    let v: Value = serde_json::from_str(s).unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .map(|d| Doc {
            title: d["title"].as_str().unwrap_or("Documento").to_string(),
            url: d["url"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

/// Documentos e análise salvos antes, para execuções com `--no-documents`.
pub fn previous(db: &Connection, id: &str) -> rusqlite::Result<Option<(Vec<Doc>, String)>> {
    db.query_row("SELECT documents_json, analysis FROM opportunities WHERE id=?1", [id], |r| {
        Ok((docs_from_json(&r.get::<_, String>(0)?), r.get(1)?))
    })
    .optional()
}

/// Mantém a última descoberta se uma fonte externa estiver temporariamente fora.
pub fn company_matches(db: &Connection, id: &str) -> rusqlite::Result<Vec<CompanyMatch>> {
    db.query_row("SELECT company_matches_json FROM opportunities WHERE id=?1", [id], |r| {
        Ok(matches_from_json(&r.get::<_, String>(0)?))
    }).optional().map(|v| v.unwrap_or_default())
}

/// A ficha da IA não é tocada aqui: ela tem ciclo próprio ([`set_ai`]).
pub fn upsert(db: &Connection, o: &Opportunity, now: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO opportunities (id,title,agency,uf,city,object_text,value,modality,published,closes,url,sector,documents_json,analysis,score,status,company_matches_json,updated_at,blockers_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
         ON CONFLICT(id) DO UPDATE SET title=excluded.title, agency=excluded.agency, uf=excluded.uf,
           city=excluded.city, object_text=excluded.object_text, value=excluded.value, modality=excluded.modality,
           published=excluded.published, closes=excluded.closes, url=excluded.url, sector=excluded.sector,
           documents_json=excluded.documents_json, analysis=excluded.analysis, score=excluded.score,
           status=excluded.status, company_matches_json=excluded.company_matches_json, updated_at=excluded.updated_at,
           blockers_json=excluded.blockers_json",
        params![
            o.id, o.title, o.agency, o.uf, o.city, o.object_text, o.value, o.modality, o.published, o.closes, o.url,
            o.sector, docs_to_json(&o.documents), o.analysis, o.score, o.status, matches_to_json(&o.company_matches), now,
            strings_to_json(&o.blockers)
        ],
    )?;
    Ok(())
}

pub fn refresh_status(db: &Connection, today: NaiveDate) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE opportunities SET status='encerrada'
         WHERE status='aberta' AND closes <> '' AND substr(closes, 1, 10) < ?1",
        [today.to_string()],
    )?;
    Ok(())
}

pub fn update_company_matches(db: &Connection, id: &str, matches: &[CompanyMatch], now: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE opportunities SET company_matches_json=?1, updated_at=?2 WHERE id=?3", params![matches_to_json(matches), now, id])?;
    Ok(())
}

pub fn set_ai(db: &Connection, id: &str, ai_json: &str, ai_meta: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE opportunities SET ai_json=?1, ai_meta=?2 WHERE id=?3", params![ai_json, ai_meta, id])?;
    Ok(())
}

pub fn get(db: &Connection, id: &str) -> rusqlite::Result<Option<Opportunity>> {
    db.query_row(&format!("{SELECT} WHERE id=?1"), [id], row).optional()
}

const SELECT: &str = "SELECT id, title, agency, uf, city, object_text, value, modality, published, closes, url, sector,
    documents_json, analysis, score, status, company_matches_json, blockers_json, ai_json, ai_meta FROM opportunities";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Opportunity> {
    Ok(Opportunity {
        id: r.get(0)?,
        title: r.get(1)?,
        agency: r.get(2)?,
        uf: r.get(3)?,
        city: r.get(4)?, object_text: r.get(5)?, value: r.get(6)?, modality: r.get(7)?, published: r.get(8)?, closes: r.get(9)?, url: r.get(10)?, sector: r.get(11)?,
        documents: docs_from_json(&r.get::<_, String>(12)?), analysis: r.get(13)?, score: r.get(14)?, status: r.get(15)?, company_matches: matches_from_json(&r.get::<_, String>(16)?),
        blockers: strings_from_json(&r.get::<_, String>(17)?), ai_json: r.get(18)?, ai_meta: r.get(19)?,
    })
}

/// Abertas primeiro, depois por pontuação e encerramento mais próximo.
pub fn all(db: &Connection) -> rusqlite::Result<Vec<Opportunity>> {
    let sql = format!(
        "{SELECT} ORDER BY CASE status WHEN 'aberta' THEN 0 WHEN 'verificar abertura' THEN 1 ELSE 2 END,
         score DESC, closes ASC"
    );
    let mut stmt = db.prepare(&sql)?;
    stmt.query_map([], row)?.collect()
}

/// Oportunidades abertas acima da nota que ainda não foram enviadas a `recipient`.
pub fn pending_alerts(db: &Connection, channel: &str, recipient: &str, min_score: u8, limit: usize)
    -> rusqlite::Result<Vec<Opportunity>> {
    let sql = format!(
        "{SELECT} WHERE status='aberta' AND score >= ?1 AND id NOT IN
           (SELECT opportunity_id FROM notifications WHERE channel=?2 AND recipient=?3)
         ORDER BY score DESC, closes ASC LIMIT ?4"
    );
    let mut stmt = db.prepare(&sql)?;
    stmt.query_map(params![min_score, channel, recipient, limit as i64], row)?.collect()
}

pub fn mark_sent(db: &Connection, id: &str, channel: &str, recipient: &str, now: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO notifications VALUES (?1, ?2, ?3, ?4)",
        params![id, channel, recipient, now],
    )?;
    Ok(())
}

/// Etapa da oportunidade no funil de propostas, escolhida na interface web.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
    pub stage: String,
    pub notes: String,
    pub updated_at: String,
}

pub fn pipeline(db: &Connection) -> rusqlite::Result<std::collections::HashMap<String, Tracking>> {
    let mut stmt = db.prepare("SELECT opportunity_id, stage, notes, updated_at FROM pipeline")?;
    stmt.query_map([], |r| Ok((r.get(0)?, Tracking { stage: r.get(1)?, notes: r.get(2)?, updated_at: r.get(3)? })))?.collect()
}

pub fn set_pipeline(db: &Connection, id: &str, stage: &str, notes: &str, now: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO pipeline VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(opportunity_id) DO UPDATE SET stage=excluded.stage, notes=excluded.notes, updated_at=excluded.updated_at",
        params![id, stage, notes, now],
    )?;
    Ok(())
}

/// Contato com um possível fornecedor de uma licitação; a chave é o nome exibido.
pub fn company_status(db: &Connection) -> rusqlite::Result<Vec<(String, String, Tracking)>> {
    let mut stmt = db.prepare("SELECT opportunity_id, company, status, notes, updated_at FROM company_status")?;
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, Tracking { stage: r.get(2)?, notes: r.get(3)?, updated_at: r.get(4)? })))?.collect()
}

pub fn set_company_status(db: &Connection, id: &str, company: &str, status: &str, notes: &str, now: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO company_status VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(opportunity_id, company) DO UPDATE SET status=excluded.status, notes=excluded.notes, updated_at=excluded.updated_at",
        params![id, company, status, notes, now],
    )?;
    Ok(())
}

pub fn cnpj_cached(db: &Connection, cnpj: &str) -> rusqlite::Result<Option<(String, String)>> {
    db.query_row("SELECT json, fetched_at FROM cnpj_cache WHERE cnpj=?1", [cnpj], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

pub fn cache_cnpj(db: &Connection, cnpj: &str, json: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("INSERT INTO cnpj_cache VALUES (?1, ?2, ?3) ON CONFLICT(cnpj) DO UPDATE SET json=excluded.json, fetched_at=excluded.fetched_at", params![cnpj, json, at])?;
    Ok(())
}

pub fn setting(db: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional()
}

pub fn set_setting(db: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    db.execute("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
    Ok(())
}

#[cfg(test)]
pub mod tests_support {
    use super::Opportunity;

    pub fn opportunity() -> Opportunity {
        Opportunity { id: "1".into(), title: "Desenvolvimento de sistema".into(), agency: "Prefeitura".into(), uf: "SP".into(),
            city: "Campinas".into(), object_text: "Desenvolvimento de sistema".into(), value: 30_000.0, modality: "Dispensa".into(),
            published: String::new(), closes: "2026-10-20".into(), url: "https://pncp.gov.br/app/editais/1/2026/1".into(),
            sector: "software".into(), documents: Vec::new(), analysis: String::new(), score: 80, status: "aberta".into(),
            blockers: Vec::new(), company_matches: Vec::new(), ai_json: String::new(), ai_meta: String::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_and_company_status_are_upserted() {
        let db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        set_pipeline(&db, "a", "triada", "", "t1").unwrap();
        set_pipeline(&db, "a", "proposta enviada", "via e-mail", "t2").unwrap();
        let p = pipeline(&db).unwrap();
        assert_eq!(p["a"], Tracking { stage: "proposta enviada".into(), notes: "via e-mail".into(), updated_at: "t2".into() });
        set_company_status(&db, "a", "Loja X", "contatada", "", "t1").unwrap();
        set_company_status(&db, "a", "Loja X", "qualificada", "tem atestado", "t2").unwrap();
        let c = company_status(&db).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].2.stage, "qualificada");
        set_setting(&db, "profile", "{}").unwrap();
        assert_eq!(setting(&db, "profile").unwrap().as_deref(), Some("{}"));
        assert_eq!(setting(&db, "nada").unwrap(), None);
    }

    #[test]
    fn old_stages_are_migrated() {
        let db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        set_pipeline(&db, "a", "interesse", "", "t1").unwrap();
        set_company_status(&db, "a", "Loja X", "parceira", "", "t1").unwrap();
        init(&db).unwrap();
        assert_eq!(pipeline(&db).unwrap()["a"].stage, "triada");
        assert_eq!(company_status(&db).unwrap()[0].2.stage, "assessoria contratada");
    }
}
