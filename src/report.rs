//! Relatório em Markdown e formatação compartilhada com os alertas.

use crate::classify::Sector;
use crate::store::Opportunity;

/// `R$ 1.234,56`
pub fn money(value: f64) -> String {
    if value <= 0.0 {
        return "não informado".into();
    }
    let cents = (value * 100.0).round() as u64;
    let int = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!("R$ {grouped},{:02}", cents % 100)
}

/// `2026-10-02T14:00:00` → `02/10/2026`
pub fn br_date(iso: &str) -> String {
    match crate::pncp::as_date(iso) {
        Some(d) => d.format("%d/%m/%Y").to_string(),
        None => "não informado".into(),
    }
}

pub fn sector_label(slug: &str) -> &str {
    Sector::from_slug(slug).map(Sector::label).unwrap_or(slug)
}

/// O Markdown é exibido em visualizadores que aceitam HTML; escapamos o texto
/// vindo do PNCP para não injetar marcação.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Decisão preliminar e resumo da ficha da IA, se houver.
fn ai_line(ai_json: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(ai_json).unwrap_or_default();
    match v["decisao_preliminar"].as_str() {
        Some(d) => format!("**{}** (rascunho; confira no edital) — {}", esc(d), esc(v["resumo"].as_str().unwrap_or_default())),
        None => "não gerada".into(),
    }
}

pub fn render(rows: &[Opportunity], last_update: &str, criteria: &str) -> String {
    let mut out = format!(
        "# Radar de oportunidades PNCP\n\nÚltima atualização: **{last_update}**. Critérios: {criteria}. \
         Pontuação é uma triagem, não substitui a leitura integral do edital.\n\n"
    );
    for r in rows {
        let link = if r.url.contains("pncp.gov.br") { "Página no PNCP" } else { "Consulta de contingência Compras.gov.br" };
        let docs: Vec<String> =
            r.documents.iter().filter(|d| !d.url.is_empty()).map(|d| format!("[{}]({})", esc(&d.title), d.url)).collect();
        let companies: Vec<String> = r.company_matches.iter().map(|m| {
            let site = if m.website.is_empty() { String::new() } else { format!(" · [site]({})", m.website) };
            format!("{} — **{}/100** (confiança {}) · {}{} · Evidências: {} · Validar: {}", esc(&m.name), m.score, esc(&m.confidence), esc(&m.source), site, esc(&m.evidence), esc(&m.gaps))
        }).collect();
        out += &format!(
            "## {}/100 — {}\n\n\
             - Status: **{}** | Setor: {} | Modalidade: {}\n\
             - Valor estimado: **{}** | Encerramento: {}\n\
             - Órgão: {}{}\n\
             - [{link}]({})\n\
             - Bloqueios: {}\n\
             - Ficha da IA: {}\n\
             - Riscos/sinais: {}\n\
             - Possíveis fornecedores (triagem): {}\n\
             - Documentos: {}\n\n",
            r.score,
            esc(&r.title),
            r.status,
            sector_label(&r.sector),
            esc(if r.modality.is_empty() { "não informada" } else { &r.modality }),
            money(r.value),
            br_date(&r.closes),
            esc(if r.agency.is_empty() { "não informado" } else { &r.agency }),
            if r.uf.is_empty() { String::new() } else { format!(" ({})", r.uf) },
            r.url,
            if r.blockers.is_empty() { "nenhum identificado pelas regras".into() } else { esc(&r.blockers.join("; ")) },
            ai_line(&r.ai_json),
            esc(&r.analysis),
            if companies.is_empty() { "nenhum candidato público encontrado; isso não indica ausência de fornecedores".into() } else { companies.join("<br>") },
            if docs.is_empty() { "não disponibilizados pela API".into() } else { docs.join(" · ") },
        );
    }
    if rows.is_empty() {
        out += "Nenhuma oportunidade relevante foi retornada nesta execução. O histórico será preservado nas próximas consultas.\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_brazilian_money() {
        assert_eq!(money(34725.47), "R$ 34.725,47");
        assert_eq!(money(1_234_567.0), "R$ 1.234.567,00");
        assert_eq!(money(99.0), "R$ 99,00");
        assert_eq!(money(0.0), "não informado");
    }

    #[test]
    fn formats_dates() {
        assert_eq!(br_date("2026-10-02T14:00:00"), "02/10/2026");
        assert_eq!(br_date(""), "não informado");
    }
}
