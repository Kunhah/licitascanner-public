//! Normalização e busca por termos com fronteira de palavra.
//!
//! A versão Python buscava substrings, então "api" casava com
//! "oxigenoter*api*a" e "c*api*na". Aqui todo texto vira uma sequência de
//! palavras ASCII separadas por um espaço (com espaços nas pontas), e os termos
//! só casam com palavras inteiras.

use unicode_normalization::UnicodeNormalization;

/// Texto em minúsculas, sem acentos, só com `[a-z0-9]` e espaços simples,
/// com um espaço no início e no fim: `" execucao remota me epp "`.
pub fn norm(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push(' ');
    for c in value.nfd() {
        if unicode_normalization::char::is_combining_mark(c) {
            continue;
        }
        for lc in c.to_lowercase() {
            if lc.is_ascii_alphanumeric() {
                out.push(lc);
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Posições (em palavras) onde `term` começa. Termos já vêm normalizados;
/// um `*` no fim de uma palavra aceita qualquer sufixo: `"licenca* de uso"`
/// casa com "licencas de uso", mas `"licenca"` não casa com "sublicenca".
fn positions<'a>(words: &'a [&'a str], term: &'a str) -> impl Iterator<Item = usize> + 'a {
    let pattern: Vec<&str> = term.split(' ').collect();
    (0..words.len().saturating_sub(pattern.len() - 1)).filter(move |&i| {
        pattern.iter().zip(&words[i..]).all(|(p, w)| match p.strip_suffix('*') {
            Some(stem) => w.starts_with(stem),
            None => p == w,
        })
    })
}

/// `text` deve ter passado por [`norm`].
pub fn has(text: &str, term: &str) -> bool {
    // Atalho barato antes de separar as palavras.
    let first = term.split(['*', ' ']).next().unwrap_or(term);
    if !text.contains(first) {
        return false;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    positions(&words, term).next().is_some()
}

pub fn has_any(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| has(text, t))
}

/// Como [`has`], mas ignora ocorrências negadas logo antes ("sem dedicação
/// exclusiva", "não será exigida graduação").
pub fn affirmed(text: &str, term: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    positions(&words, term).any(|i| !words[i.saturating_sub(3)..i].iter().any(|w| *w == "sem" || *w == "nao"))
}

/// `term` aparece com um número até `within` palavras antes: "10 (dez) licenças".
pub fn counted(text: &str, term: &str, within: usize) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    positions(&words, term).any(|i| words[i.saturating_sub(within)..i].iter().any(|w| w.parse::<u32>().is_ok()))
}

/// "equipe ... 5 profissionais": maior tamanho de equipe citado no texto.
pub fn team_size(text: &str) -> Option<u32> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut best = None;
    for (i, w) in words.iter().enumerate() {
        if *w != "equipe" {
            continue;
        }
        let window = &words[i + 1..words.len().min(i + 16)];
        for pair in window.windows(2) {
            let is_people = pair[1].starts_with("profissiona") || pair[1].starts_with("tecnico");
            if let (Ok(n), true) = (pair[0].parse::<u32>(), is_people) {
                best = best.max(Some(n));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_accents_and_punctuation() {
        assert_eq!(norm("Execução REMOTA. ME/EPP"), " execucao remota me epp ");
        assert_eq!(norm("Suporte 24/7 – T.I"), " suporte 24 7 t i ");
    }

    #[test]
    fn matches_whole_words_only() {
        let t = norm("Sessões de oxigenoterapia, capina e fisioterapia");
        assert!(!has(&t, "api"));
        assert!(has(&norm("Integração via API REST"), "api"));
        assert!(has(&norm("Licenças de uso"), "licenca*"));
        assert!(!has(&norm("Sublicenças"), "licenca*"));
        assert!(has(&norm("Licenças de softwares"), "licenca* de software*"));
        assert!(!has(&norm("Licenças de"), "licenca* de software*"));
    }

    #[test]
    fn negation_is_ignored() {
        let t = norm("Serviços de impressão, sem dedicação exclusiva de mão de obra.");
        assert!(has(&t, "dedicacao exclusiva"));
        assert!(!affirmed(&t, "dedicacao exclusiva"));
        assert!(affirmed(&norm("Exige dedicação exclusiva"), "dedicacao exclusiva"));
    }

    #[test]
    fn finds_counted_terms() {
        assert!(counted(&norm("assinatura anual de 10 (dez) licenças"), "licencas", 3));
        assert!(!counted(&norm("licenças de uso"), "licencas", 3));
    }

    #[test]
    fn finds_team_size() {
        assert_eq!(team_size(&norm("A equipe mínima terá 4 profissionais")), Some(4));
        assert_eq!(team_size(&norm("equipe de apoio")), None);
    }
}
