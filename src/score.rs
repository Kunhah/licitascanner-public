//! Pontuação de viabilidade para uma empresa pequena e resumo de requisitos.

use crate::classify::Classification;
use crate::text::{affirmed, has_any, norm, team_size};

#[derive(Clone, Debug)]
pub struct Tender<'a> {
    pub object: &'a str,
    pub value: f64,
    pub modality: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct ValueRange {
    pub min: f64,
    pub max: f64,
}

impl Default for ValueRange {
    fn default() -> Self {
        ValueRange { min: 5_000.0, max: 60_000.0 }
    }
}

/// Penalidades de mão de obra: o radar nasceu para serviços remotos de TI
/// feitos por equipes pequenas. Em compras de bens ou serviços de outros
/// setores, "24 horas por dia" ou "presencial" descrevem o órgão ou o
/// próprio serviço, não um obstáculo, e não contam.
const LABOR_PENALTIES: &[(&[&str], i32, &str)] = &[
    (&["graduacao", "nivel superior"], 25, "exige graduação"),
    // "prazo de 24 (vinte e quatro) horas" é comum em qualquer edital; só o
    // regime ininterrupto conta.
    (&["24 7", "24x7", "24 horas por dia", "vinte e quatro horas por dia", "sete dias por semana"], 35, "prevê suporte 24/7"),
    (&["dedicacao exclusiva"], 35, "exige dedicação exclusiva"),
    (&["presencial", "in loco"], 15, "indica trabalho presencial"),
    (&["presenca continua"], 30, "exige presença contínua"),
    (&["equipe minima"], 15, "define equipe mínima"),
];

/// Exigências de habilitação que pesam em qualquer setor.
const PENALTIES: &[(&[&str], i32, &str)] = &[
    (&["certificacao profissional", "certificacoes profissionais", "profissional certificado",
       "certificacao do fabricante", "iso 9001", "iso 27001"], 12, "pede certificação"),
    (&["patrimonio liquido"], 30, "exige patrimônio líquido"),
    (&["atestado*"], 10, "pede atestado técnico"),
    (&["vistoria obrigatoria", "vistoria tecnica obrigatoria", "obrigatoria a vistoria", "obrigatoriedade de vistoria"], 10, "exige vistoria técnica"),
    (&["garantia de proposta"], 8, "pede garantia de proposta"),
];

/// Exigências que, para a empresa pequena e remota de tecnologia que o radar
/// priorizava, costumam inviabilizar a participação. Em limpeza, saúde ou
/// manutenção predial, mão de obra dedicada é o próprio serviço, então lá
/// elas são só penalidade. Além da penalidade, limitam a nota a
/// [`BLOCKED_CAP`]: uma média boa não pode esconder um impedimento (manual,
/// seção 5.4). Continuam visíveis para quem atende empresas maiores.
const TECH_BLOCKERS: &[(&[&str], &str)] = &[
    (&["dedicacao exclusiva"], "dedicação exclusiva de mão de obra"),
    (&["presenca continua"], "presença contínua no local"),
    (&["24 7", "24x7", "24 horas por dia", "vinte e quatro horas por dia", "sete dias por semana"], "atendimento 24/7"),
];
pub const BLOCKED_CAP: i32 = 45;
/// Acima de tantas vezes o teto da faixa, o valor é incompatível com a
/// capacidade-alvo e vira bloqueio, não só penalidade. Registro de preços
/// fica de fora: o total soma itens disputados um a um e não garante compra.
const VALUE_BLOCK_FACTOR: f64 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub score: u8,
    pub notes: String,
    pub blockers: Vec<String>,
}

/// Remove opções de formulário não marcadas ("( ) Participação exclusiva de
/// ME/EPP"), comuns nas folhas de dados de editais: só a marcada vale.
pub fn strip_unchecked(raw: &str) -> String {
    raw.lines()
        .filter(|l| {
            let t = l.trim_start();
            let unchecked = ["( )", "(  )", "(   )", "[ ]", "[  ]"].iter().any(|p| t.starts_with(p));
            !unchecked
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "participação exclusiva para microempresas...": porte vira impedimento.
pub fn me_epp_exclusive(normalized: &str) -> bool {
    let words: Vec<&str> = normalized.split_whitespace().collect();
    words.iter().enumerate().any(|(i, w)| {
        // "caso a dispensa se destine exclusivamente a ME/EPP" é hipótese, não regra.
        let hypothetical = words[i.saturating_sub(10)..i].iter().any(|p| matches!(*p, "caso" | "quando" | "hipotese" | "nao"));
        !hypothetical
            && w.starts_with("exclusiv")
            && words[i + 1..words.len().min(i + 8)].iter().any(|n| {
                // "exclusivo para empresas beneficiárias da LC 123/06"
                n.starts_with("microempresa") || n.starts_with("beneficiari") || matches!(*n, "me" | "epp" | "mei" | "lc" | "123")
            })
    })
}

pub fn analyze(t: &Tender, class: &Classification, doc_text: &str, range: ValueRange) -> Analysis {
    let all = norm(&format!("{}\n{}", t.object, strip_unchecked(doc_text)));
    let modality = norm(t.modality);
    let mut score: i32 = 40;
    let mut notes: Vec<String> = Vec::new();

    let fit = (class.strength as i32 * 2).min(15);
    score += fit;
    if !class.signals.is_empty() {
        let shown: Vec<_> = class.signals.iter().take(4).copied().collect();
        notes.push(format!("sinais: {}", shown.join(", ")));
    }
    if has_any(&modality, &["dispensa"]) {
        score += 15;
        notes.push("dispensa priorizada".into());
    }
    if t.value > 0.0 {
        if (range.min..=range.max).contains(&t.value) {
            score += 15;
            notes.push("faixa de valor adequada".into());
        } else {
            score -= 12;
            notes.push("valor fora da faixa prioritária".into());
        }
    }
    if has_any(&all, &["me epp", "microempresa*", "empresa de pequeno porte", "empresas de pequeno porte"]) {
        score += 10;
        notes.push("há menção a ME/EPP".into());
    }
    let tech = class.sector.is_some_and(|s| s.is_tech());
    if tech && has_any(&all, &["remot*", "a distancia", "teletrabalho", "home office"]) {
        score += 10;
        notes.push("há sinal de execução remota".into());
    }
    let labor: &[_] = if tech { LABOR_PENALTIES } else { &[] };
    for (terms, amount, reason) in labor.iter().chain(PENALTIES) {
        if terms.iter().any(|term| affirmed(&all, term)) {
            score -= amount;
            notes.push((*reason).into());
        }
    }
    if let Some(n) = team_size(&all).filter(|n| tech && *n >= 3) {
        score -= 25;
        notes.push(format!("equipe extensa ({n} pessoas)"));
    }
    let mut blockers: Vec<String> = TECH_BLOCKERS.iter()
        .filter(|(terms, _)| tech && terms.iter().any(|term| affirmed(&all, term)))
        .map(|(_, reason)| (*reason).to_string())
        .collect();
    if t.value > range.max * VALUE_BLOCK_FACTOR && !has_any(&all, &["registro de preco*", "registros de preco*", "ata de registro"]) {
        blockers.push(format!("valor estimado mais de {VALUE_BLOCK_FACTOR:.0}× acima da faixa atendida"));
    }
    if me_epp_exclusive(&all) {
        notes.push("exclusiva para ME/EPP: confirme o porte do cliente".into());
    }
    if !blockers.is_empty() {
        score = score.min(BLOCKED_CAP);
    }
    let notes = if notes.is_empty() { "revisar documentos e prazos".into() } else { notes.join("; ") };
    Analysis { score: score.clamp(0, 100) as u8, notes, blockers }
}

/// Resumo rastreável: só afirma que um requisito existe quando há termo no texto.
pub fn requirements(text: &str) -> String {
    let t = norm(text);
    let groups: &[(&str, &[&str])] = &[
        ("Escopo", &["desenvolvimento", "manutencao", "sistema*", "integracao", "hospedagem", "licenciamento"]),
        ("Prazo", &["prazo", "vigencia", "dias", "meses"]),
        ("Técnico", &["api", "nuvem", "cloud", "banco de dados", "seguranca"]),
        ("Graduação", &["graduacao", "nivel superior"]),
        ("Atestados", &["atestado*", "capacidade tecnica"]),
        ("Equipe", &["equipe minima", "profissionais", "tecnicos"]),
        ("Presencial", &["presencial", "in loco"]),
        ("Certificações", &["certificacao", "certificacoes"]),
        ("Pagamento", &["pagamento", "nota fiscal", "medicao"]),
    ];
    let found: Vec<&str> = groups.iter().filter(|(_, terms)| has_any(&t, terms)).map(|(name, _)| *name).collect();
    if found.is_empty() {
        "não identificado automaticamente; confira os documentos".into()
    } else {
        found.join(", ")
    }
}

/// Termos concretos para comparar escopo do edital com evidências públicas da
/// empresa. Não são requisitos jurídicos: servem apenas para a ordenação.
pub fn capability_signals(text: &str) -> Vec<&'static str> {
    let t = norm(text);
    let signals = [
        "api", "nuvem", "cloud", "lgpd", "seguranca", "banco de dados", "integracao",
        "migracao de dados", "inteligencia artificial", "business intelligence", "microsoft",
        "antivirus", "internet", "fibra optica", "impressao", "certificado digital",
    ];
    signals.into_iter().filter(|term| crate::text::has(&t, term)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::classify;

    fn run(object: &str, value: f64, modality: &str, docs: &str) -> (u8, String) {
        let a = full(object, value, modality, docs);
        (a.score, a.notes)
    }

    fn full(object: &str, value: f64, modality: &str, docs: &str) -> Analysis {
        let t = Tender { object, value, modality };
        analyze(&t, &classify(object), docs, ValueRange::default())
    }

    #[test]
    fn blockers_cap_the_score() {
        let a = full("Desenvolvimento de software", 20_000.0, "Dispensa eletrônica", "Execução remota. ME/EPP. Exige dedicação exclusiva.");
        assert_eq!(a.blockers, vec!["dedicação exclusiva de mão de obra".to_string()]);
        assert!(a.score as i32 <= BLOCKED_CAP, "{}", a.score);
    }

    #[test]
    fn huge_value_is_a_blocker() {
        assert!(full("Desenvolvimento de software", 2_000_000.0, "", "").blockers[0].contains("valor"));
        assert!(full("Desenvolvimento de software", 200_000.0, "", "").blockers.is_empty());
        assert!(full("Registro de preços de material médico hospitalar", 9_000_000.0, "", "").blockers.is_empty());
    }

    #[test]
    fn labor_blockers_only_apply_to_tech() {
        let docs = "Serviços com dedicação exclusiva de mão de obra.";
        assert!(!full("Desenvolvimento de software", 20_000.0, "", docs).blockers.is_empty());
        assert!(full("Serviços de limpeza e conservação", 20_000.0, "", docs).blockers.is_empty());
    }

    #[test]
    fn goods_are_not_penalized_for_labor_terms() {
        let docs = "Hospital em funcionamento 24 horas por dia. Entrega presencial no almoxarifado.";
        let (_, notes) = run("Aquisição de material de expediente", 20_000.0, "", docs);
        assert!(!notes.contains("24/7") && !notes.contains("presencial"), "{notes}");
        let (_, notes) = run("Desenvolvimento de software", 20_000.0, "", docs);
        assert!(notes.contains("24/7"), "{notes}");
    }

    #[test]
    fn deadline_in_hours_is_not_24_7() {
        let (_, notes) = run("Desenvolvimento de software", 20_000.0, "", "substituir no prazo de 24 (vinte e quatro) horas");
        assert!(!notes.contains("24/7"), "{notes}");
        assert!(!full("Desenvolvimento de software", 20_000.0, "", "suporte 24x7").blockers.is_empty());
    }

    #[test]
    fn unchecked_options_are_ignored() {
        let form = "(X) Participação preferencial de Microempresa e Empresa de Pequeno Porte.\n( ) Participação exclusiva de Microempresa e Empresa de Pequeno Porte.";
        assert!(!me_epp_exclusive(&norm(&strip_unchecked(form))));
        assert!(me_epp_exclusive(&norm(&strip_unchecked("(X) Participação exclusiva de Microempresa e EPP"))));
    }

    #[test]
    fn detects_exclusive_me_epp() {
        assert!(me_epp_exclusive(&norm("Participação exclusiva para microempresas e EPP")));
        assert!(me_epp_exclusive(&norm("itens exclusivos a ME/EPP")));
        assert!(me_epp_exclusive(&norm("menor preço global, EXCLUSIVO PARA EMPRESAS BENEFICIÁRIAS DA LC 123/06")));
        assert!(!me_epp_exclusive(&norm("tratamento diferenciado a microempresas; cota não exclusiva")));
        assert!(!me_epp_exclusive(&norm("caso a dispensa de licitação se destine exclusivamente à participação de microempresas")));
    }

    #[test]
    fn rewards_small_remote_dispensa() {
        let (score, notes) = run("Desenvolvimento de software", 20_000.0, "Dispensa eletrônica",
            "Execução remota. Benefício para ME/EPP.");
        assert!(score >= 95, "{score} {notes}");
        assert!(notes.contains("dispensa"));
        assert!(notes.contains("remota"));
    }

    #[test]
    fn penalizes_incompatible_requirements() {
        let (score, notes) = run("Manutenção de software", 20_000.0, "",
            "Graduação, dedicação exclusiva e suporte 24/7; patrimônio líquido.");
        assert!(score < 20, "{score} {notes}");
        assert!(notes.contains("graduação"));
    }

    #[test]
    fn negated_requirement_is_not_penalized() {
        let (_, notes) = run("Outsourcing de impressão", 20_000.0, "", "sem dedicação exclusiva de mão de obra");
        assert!(!notes.contains("dedicação exclusiva"), "{notes}");
    }

    #[test]
    fn penalties_are_not_counted_twice() {
        let (with_both, _) = run("Desenvolvimento de software", 20_000.0, "", "dedicação exclusiva; dedicacao exclusiva");
        let (with_one, _) = run("Desenvolvimento de software", 20_000.0, "", "dedicação exclusiva");
        assert_eq!(with_both, with_one);
    }

    #[test]
    fn large_team_is_penalized() {
        let (small, _) = run("Desenvolvimento de software", 20_000.0, "", "equipe com 2 profissionais");
        let (large, notes) = run("Desenvolvimento de software", 20_000.0, "", "equipe com 6 profissionais");
        assert_eq!(small - large, 25, "{notes}");
    }

    #[test]
    fn stronger_software_match_scores_higher() {
        let (weak, _) = run("Plataforma com inteligência artificial", 20_000.0, "Dispensa", "");
        let (strong, _) = run("Desenvolvimento de sistema web com API e migração de dados", 20_000.0, "Dispensa", "");
        assert!(strong > weak);
    }

    #[test]
    fn extracts_requirement_categories() {
        let r = requirements("Prazo de 12 meses. Atestado de capacidade técnica e pagamento mediante nota fiscal.");
        assert!(r.contains("Prazo") && r.contains("Atestados") && r.contains("Pagamento"), "{r}");
    }

    #[test]
    fn extracts_concrete_capability_signals() {
        assert_eq!(capability_signals("API, nuvem e migração de dados"), vec!["api", "nuvem", "migracao de dados"]);
    }
}
