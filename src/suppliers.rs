//! Descoberta pública de possíveis fornecedores e triagem de aderência.
//!
//! Não conclui habilitação nem consulta dados pessoais. Overture e OpenStreetMap
//! fornecem apenas pistas de estabelecimentos; a confirmação continua sendo feita
//! pelo edital, CNPJ e documentação da empresa.

use crate::classify::Sector;
use crate::pncp::Fetch;
use crate::store::{CompanyMatch, Opportunity};
use crate::text::{has_any, norm};
use serde_json::Value;
use std::process::Command;

const NOMINATIM: &str = "https://nominatim.openstreetmap.org/search";
/// Instâncias públicas do Overpass, em ordem: a principal costuma ficar
/// sobrecarregada ou recusar conexões, então tentamos espelhos em seguida.
const OVERPASS: &[&str] = &[
    "https://overpass-api.de/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
];
const STAC: &str = "https://stac.overturemaps.org/catalog.json";

#[derive(Clone, Debug)]
struct Place {
    name: String,
    category: String,
    website: String,
    address: String,
    cnpj: String,
    source: String,
}

/// Como procurar e reconhecer fornecedores de um setor.
struct SectorProfile {
    /// Termos que indicam atuação no setor (nome, categoria, site, CNAE).
    terms: &'static [&'static str],
    /// Tags do OpenStreetMap: chave e expressão regular de valores.
    osm: &'static [(&'static str, &'static str)],
    /// Expressão regular sobre a categoria primária do Overture.
    overture: &'static str,
}

fn profile(sector: Option<Sector>) -> SectorProfile {
    use Sector::*;
    let (terms, osm, overture): (&[&str], &[(&str, &str)], &str) = match sector {
        Some(Software) => (&["software", "sistema*", "desenvolvimento", "tecnologia", "api", "nuvem", "programacao"],
            &[("office", "it|company|consulting"), ("shop", "computer")], "software|it_service|information_technology|web_design"),
        Some(Licencas) => (&["licenca*", "licenciamento", "microsoft", "antivirus", "software", "revenda", "certificado* digita*"],
            &[("office", "it|company"), ("shop", "computer")], "software|it_service|information_technology|computer"),
        Some(Hardware) => (&["computador*", "informatica", "hardware", "impress*", "rede*", "suprimento*"],
            &[("shop", "computer|electronics|copyshop"), ("office", "it")], "computer|electronics|it_service|office_equipment"),
        Some(Conectividade) => (&["internet", "telecom*", "fibra", "provedor", "rede*", "conectividade", "telefonia"],
            &[("office", "telecommunication|it"), ("shop", "mobile_phone|electronics"), ("telecom", ".*")], "internet_service|telecommunication"),
        Some(SegurancaEletronica) => (&["seguranca", "cftv", "alarme*", "monitoramento", "camera*", "controle de acesso"],
            &[("shop", "security|electronics"), ("office", "security|company"), ("craft", "electrician|electronics")], "security|alarm|locksmith|electronics"),
        Some(Consultoria) => (&["consultoria", "assessoria", "auditoria", "treinamento*", "capacitacao", "cursos", "gestao"],
            &[("office", "consulting|company|accountant|lawyer|educational_institution")], "consult|business_management|accountant|lawyer|education"),
        Some(Comunicacao) => (&["publicidade", "marketing", "comunicacao", "agencia", "propaganda", "audiovisual", "video*", "design"],
            &[("office", "advertising_agency|company"), ("craft", "photographer")], "advertising|marketing|media|photograph|video|graphic_design"),
        Some(Grafica) => (&["grafica", "impressao", "impressos", "comunicacao visual", "banner*", "adesivo*", "carimbo*"],
            &[("shop", "copyshop|stationery"), ("craft", "printer|signmaker")], "print|sign|copy_shop"),
        Some(Mobiliario) => (&["moveis", "mobiliario*", "cadeira*", "escritorio", "marcenaria", "planejados"],
            &[("shop", "furniture|office_supplies"), ("craft", "carpenter|cabinet_maker")], "furniture|carpenter|office_equipment"),
        Some(Expediente) => (&["papelaria", "escritorio", "expediente", "papel", "suprimento*"],
            &[("shop", "stationery|office_supplies|copyshop")], "office_supplies|stationery|print"),
        Some(Limpeza) => (&["limpeza", "higiene", "saneantes", "descartaveis", "dedetizacao", "conservacao"],
            &[("shop", "cleaning|chemist|hardware|doityourself"), ("craft", "cleaning"), ("office", "company")], "cleaning|janitorial|pest_control|chemical"),
        Some(Alimentacao) => (&["alimentos", "alimenticios", "distribuidora", "atacado", "restaurante", "refeicoes", "buffet", "hortifruti"],
            &[("shop", "supermarket|wholesale|greengrocer|butcher|bakery|convenience"), ("amenity", "restaurant")], "grocery|supermarket|wholesale|food|restaurant|catering|bakery"),
        Some(Saude) => (&["hospitalar", "medicamentos", "farmacia", "distribuidora", "odontologic*", "laboratorio", "cirurgic*"],
            &[("shop", "medical_supply|chemist"), ("amenity", "pharmacy"), ("healthcare", "pharmacy")], "pharmacy|medical_supply|medical|laboratory"),
        Some(Veiculos) => (&["veiculo*", "automotiv*", "pneu*", "auto pecas", "autopecas", "mecanica", "locadora", "combustive*"],
            &[("shop", "car_repair|car_parts|tyres|car"), ("amenity", "fuel|car_rental")], "auto|car|tire|gas_station|vehicle"),
        Some(ManutencaoPredial) => (&["manutencao", "eletrica", "climatizacao", "ar condicionado", "refrigeracao", "engenharia", "instalacoes"],
            &[("craft", "hvac|electrician|plumber|builder"), ("shop", "hardware|trade")], "hvac|electrician|plumb|contractor|air_conditioning"),
        Some(Uniformes) => (&["uniforme*", "confeccao", "confeccoes", "epi", "fardamento*", "vestuario"],
            &[("shop", "clothes|workwear|shoes"), ("craft", "tailor|dressmaker")], "clothing|uniform|apparel|shoe"),
        None => (&[], &[("office", "company")], "."),
    };
    SectorProfile { terms, osm, overture }
}

#[derive(Clone, Debug, Default)]
pub struct LegalProfile {
    pub status: String,
    pub activity: String,
    pub secondary_activities: String,
    pub started: String,
    pub size: String,
    pub simple: bool,
    pub legal_name: String,
    /// Capital social declarado na Receita; 0 quando ausente.
    pub capital: f64,
    /// "Cidade/UF" da sede.
    pub city: String,
}

/// Perfil a partir da resposta da BrasilAPI (`/api/cnpj/v1/{cnpj}`) ou da
/// ReceitaWS (`/v1/cnpj/{cnpj}`, usada quando a BrasilAPI está fora).
pub fn legal_from_json(v: &Value) -> LegalProfile {
    if v["situacao"].is_string() {
        let city = [str_at(v, &["municipio"]), str_at(v, &["uf"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("/");
        let first = |k: &str| v[k].as_array().and_then(|a| a.first()).and_then(|x| x["text"].as_str()).unwrap_or_default().to_string();
        let secondary = v["atividades_secundarias"].as_array().into_iter().flatten().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("; ");
        return LegalProfile {
            status: str_at(v, &["situacao"]), activity: first("atividade_principal"), secondary_activities: secondary,
            started: str_at(v, &["abertura"]), size: str_at(v, &["porte"]), simple: v["simples"]["optante"].as_bool().unwrap_or(false),
            legal_name: str_at(v, &["nome"]), capital: str_at(v, &["capital_social"]).parse().unwrap_or(0.0), city,
        };
    }
    let secondary_activities = v["cnaes_secundarios"].as_array().into_iter().flatten().filter_map(|x| x["descricao"].as_str()).collect::<Vec<_>>().join("; ");
    let city = [str_at(v, &["municipio"]), str_at(v, &["uf"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("/");
    LegalProfile {
        status: str_at(v, &["descricao_situacao_cadastral"]), activity: str_at(v, &["cnae_fiscal_descricao"]), secondary_activities,
        started: str_at(v, &["data_inicio_atividade"]), size: str_at(v, &["porte"]), simple: v["opcao_pelo_simples"].as_bool().unwrap_or(false),
        legal_name: str_at(v, &["razao_social"]),
        capital: v["capital_social"].as_f64().or_else(|| v["capital_social"].as_str().and_then(|c| c.parse().ok())).unwrap_or(0.0),
        city,
    }
}

/// Percent-encoding pequeno e deliberadamente sem dependência extra.
fn enc(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn str_at(v: &Value, path: &[&str]) -> String {
    path.iter().try_fold(v, |x, k| x.get(*k)).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn city_bbox(f: &dyn Fetch, city: &str, uf: &str) -> Option<(f64, f64, f64, f64)> {
    if city.trim().is_empty() { return None; }
    let url = format!("{NOMINATIM}?format=jsonv2&limit=1&q={}", enc(&format!("{city}, {uf}, Brasil")));
    let row = f.get_json(&url).ok()?.as_array()?.first()?.clone();
    let south = row["boundingbox"].get(0)?.as_str()?.parse().ok()?;
    let north = row["boundingbox"].get(1)?.as_str()?.parse().ok()?;
    let west = row["boundingbox"].get(2)?.as_str()?.parse().ok()?;
    let east = row["boundingbox"].get(3)?.as_str()?.parse().ok()?;
    Some((west, south, east, north))
}

fn valid_site(site: &str) -> bool {
    let low = site.to_ascii_lowercase();
    (low.starts_with("https://") || low.starts_with("http://"))
        && !["localhost", "127.", "10.", "192.168.", "172.16.", "172.17.", "172.18.", "169.254."].iter().any(|bad| low.contains(bad))
}

/// O Overture é consultado pela CLI DuckDB para que o filtro de bbox seja
/// executado no GeoParquet remoto — nunca baixamos a base mundial de Places.
fn overture(f: &dyn Fetch, bbox: (f64, f64, f64, f64), categories: &str, limit: usize) -> Vec<Place> {
    let release = f.get_json(STAC).ok().and_then(|v| v["latest"].as_str().map(str::to_string));
    let Some(release) = release else { return Vec::new() };
    let (west, south, east, north) = bbox;
    let path = format!("s3://overturemaps-us-west-2/release/{release}/theme=places/type=place/*");
    let sql = format!(
        "INSTALL httpfs; LOAD httpfs; INSTALL spatial; LOAD spatial; SET s3_region='us-west-2'; \
         SELECT names.primary AS name, taxonomy.primary AS category, websites[1] AS website, \
         addresses[1].freeform AS address FROM read_parquet('{path}', filename=true, hive_partitioning=1) \
         WHERE bbox.xmin BETWEEN {west} AND {east} AND bbox.ymin BETWEEN {south} AND {north} \
         AND regexp_matches(coalesce(taxonomy.primary, ''), '{categories}') LIMIT {limit}"
    );
    let Ok(out) = Command::new("duckdb").args(["-json", "-c", &sql]).output() else { return Vec::new() };
    if !out.status.success() { return Vec::new(); }
    serde_json::from_slice::<Value>(&out.stdout).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter()
        .map(|v| Place { name: str_at(&v, &["name"]), category: str_at(&v, &["category"]), website: str_at(&v, &["website"]), address: str_at(&v, &["address"]), cnpj: String::new(), source: "Overture Maps Places".into() })
        .filter(|p| !p.name.is_empty()).collect()
}

/// Fonte complementar: estabelecimentos com tags públicas no OpenStreetMap.
fn openstreetmap(f: &dyn Fetch, bbox: (f64, f64, f64, f64), tags: &[(&str, &str)], limit: usize) -> Vec<Place> {
    let (west, south, east, north) = bbox;
    // Valores ancorados: "cleaning" não pode casar com "dry_cleaning" (lavanderia).
    let parts: String = tags.iter().map(|(k, v)| format!("nwr[\"{k}\"~\"^({v})$\"]({south},{west},{north},{east});")).collect();
    let query = format!("[out:json][timeout:30];({parts});out center {limit};");
    let elements = OVERPASS.iter()
        .find_map(|base| f.get_json(&format!("{base}?data={}", enc(&query))).ok().and_then(|v| v["elements"].as_array().cloned()))
        .unwrap_or_default();
    elements.into_iter().filter_map(|v| {
        let tags = &v["tags"];
        let name = tags["name"].as_str()?.to_string();
        let cnpj = tags["ref:br:cnpj"].as_str().or_else(|| tags["cnpj"].as_str()).unwrap_or_default().chars().filter(char::is_ascii_digit).collect();
        let category = ["office", "shop", "craft", "amenity", "healthcare"].iter().filter_map(|k| tags[*k].as_str()).collect::<Vec<_>>().join(", ");
        Some(Place { name, category, website: tags["website"].as_str().unwrap_or_default().to_string(), address: tags["addr:full"].as_str().unwrap_or_default().to_string(), cnpj, source: "OpenStreetMap/Overpass".into() })
    }).take(limit).collect()
}

fn cnpj_in_text(raw: &str) -> String {
    // Aceita apenas a máscara usual; evita transformar qualquer sequência longa
    // de números de uma página em identificador de empresa.
    let mut token = String::new();
    for ch in raw.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() || matches!(ch, '.' | '/' | '-') {
            token.push(ch);
        } else {
            let digits: String = token.chars().filter(char::is_ascii_digit).collect();
            if digits.len() == 14 && token.contains('/') { return digits; }
            token.clear();
        }
    }
    String::new()
}

fn website_text(f: &dyn Fetch, url: &str) -> (String, String) {
    if !valid_site(url) { return (String::new(), String::new()); }
    let Ok(bytes) = f.get_bytes(url) else { return (String::new(), String::new()) };
    let html = String::from_utf8_lossy(&bytes);
    // Conteúdo visível é sinal de atuação; não guardamos telefones, e-mails nem dados pessoais.
    let cnpj = cnpj_in_text(&html);
    let visible = html.replace('<', " <").split('>').filter(|p| !p.trim_start().starts_with(['/', '!', '?'])).collect::<Vec<_>>().join(" ").chars().take(40_000).collect();
    (visible, cnpj)
}

/// Lei 14.133, art. 69, § 4º: o edital pode exigir capital mínimo ou
/// patrimônio líquido de até 10% do valor estimado.
const CAPITAL_SHARE: f64 = 0.10;

struct Scored {
    score: u8,
    evidence: String,
    gaps: String,
    blockers: String,
    confidence: String,
}

/// Bloqueios primeiro, depois pontuação: um impedimento confirmado zera a
/// aderência, por mais parecido que o texto seja (manual, seção 5.4).
fn score(place: &Place, tender: &Opportunity, site: &str, legal: &LegalProfile) -> Scored {
    let haystack = norm(&format!("{} {} {}", place.name, place.category, site));
    let prof = profile(Sector::from_slug(&tender.sector));
    let sector_terms = prof.terms;
    // A busca já filtrou por categoria do setor (em inglês, no OSM/Overture);
    // a categoria em si é evidência de atividade.
    let category_fits = place.category.split([',', ' ']).map(str::trim).filter(|c| !c.is_empty()).any(|c| {
        prof.osm.iter().any(|(_, values)| values.split('|').any(|v| v == c))
            || prof.overture.split('|').any(|part| part != "." && c.contains(part))
    });
    let mut value = 0i32;
    let mut notes = vec![format!("fonte: {}", place.source)];
    let mut gaps = vec!["atestados de capacidade técnica".to_string(), "certidões e habilitação do edital".to_string()];
    let mut blockers: Vec<String> = Vec::new();
    if category_fits || has_any(&haystack, sector_terms) { value += 30; notes.push("atividade compatível com o setor (+30)".into()); } else { gaps.push("atividade no setor não comprovada".into()); }
    let req = norm(&format!("{} {}", tender.object_text, tender.analysis));
    // Termos de busca sugeridos pela IA descrevem o que precisa ser entregue
    // melhor do que uma lista fixa; sem IA, usamos os sinais técnicos comuns.
    let ai_terms: Vec<String> = crate::ai::search_terms(&tender.ai_json).iter().map(|t| norm(t).trim().to_string()).filter(|t| !t.is_empty()).collect();
    let overlap = if ai_terms.is_empty() {
        let technical = ["api", "nuvem", "cloud", "seguranca", "banco de dados", "integracao", "licenca", "internet", "impressao"];
        technical.iter().filter(|term| crate::text::has(&req, term) && crate::text::has(&haystack, term)).count()
    } else {
        ai_terms.iter().filter(|term| crate::text::has(&haystack, term)).count()
    };
    if overlap > 0 { let pts = (overlap as i32 * 8).min(24); value += pts; notes.push(format!("{overlap} requisito(s) do objeto com evidência (+{pts})")); } else { gaps.push("fornecimento exato do item/serviço não evidenciado".into()); }
    if !site.is_empty() { value += 12; notes.push("site institucional consultado (+12)".into()); } else { gaps.push("portfólio/site institucional não localizado".into()); }
    if legal.status.eq_ignore_ascii_case("ATIVA") { value += 18; notes.push("CNPJ ativo (+18)".into()); }
    else if !legal.status.is_empty() { blockers.push(format!("CNPJ com situação {}", legal.status)); }
    else { gaps.push("situação cadastral/CNPJ não confirmada".into()); }
    let legal_haystack = norm(&format!("{} {} {}", legal.activity, legal.secondary_activities, legal.legal_name));
    if has_any(&legal_haystack, sector_terms) { value += 14; notes.push("CNAE compatível (+14; não prova capacidade)".into()); }
    let small = has_any(&norm(&legal.size), &["micro empresa", "microempresa", "pequeno porte", "me", "epp"]);
    if crate::score::me_epp_exclusive(&req) && !legal.size.is_empty() && !small {
        blockers.push(format!("licitação exclusiva para ME/EPP e porte cadastral {}", legal.size));
    } else if legal.simple && has_any(&req, &["microempresa*", "empresa de pequeno porte", "me epp"]) {
        value += 6; notes.push("regime Simples compatível com ME/EPP (+6)".into());
    }
    if legal.capital > 0.0 && tender.value > 0.0 {
        let capital = crate::report::money(legal.capital);
        if legal.capital >= tender.value * CAPITAL_SHARE {
            value += 8;
            notes.push(format!("capital social {capital} cobre 10% do valor estimado (+8)"));
        } else if legal.capital * 20.0 < tender.value {
            value -= 12;
            gaps.push(format!("valor estimado muito acima do capital social ({capital}); confirmar capacidade e capital de giro"));
        } else {
            gaps.push(format!("capital social {capital} abaixo de 10% do valor; verificar se o edital exige capital ou patrimônio mínimo"));
        }
    }
    if !legal.size.is_empty() { notes.push(format!("porte cadastral: {}", legal.size)); }
    if !legal.started.is_empty() { notes.push(format!("início de atividade: {}", legal.started)); }
    // Sem CNPJ, o máximo é 66: a posição no ranking não deve sugerir validação legal.
    if legal.status.is_empty() { value = value.min(66); }
    if !blockers.is_empty() { value = value.min(10); }
    let confidence = if !site.is_empty() && !legal.status.is_empty() && overlap >= 2 { "alta" }
        else if !site.is_empty() && (!legal.status.is_empty() || overlap > 0) { "média" }
        else { "baixa" };
    Scored { score: value.clamp(0, 100) as u8, evidence: notes.join("; "), gaps: gaps.join("; "), blockers: blockers.join("; "), confidence: confidence.into() }
}

fn cnpj_profile(f: &dyn Fetch, cnpj: &str) -> LegalProfile {
    if cnpj.len() != 14 { return LegalProfile::default(); }
    let url = format!("https://brasilapi.com.br/api/cnpj/v1/{cnpj}");
    f.get_json(&url).map(|v| legal_from_json(&v)).unwrap_or_default()
}

/// Descobre candidatos no município do órgão, deduplica e devolve somente os
/// melhores sinais. Falhas de uma fonte não impedem a consulta de licitações.
pub fn find(f: &dyn Fetch, tender: &Opportunity, limit: usize) -> Vec<CompanyMatch> {
    let Some(bbox) = city_bbox(f, &tender.city, &tender.uf) else { return Vec::new() };
    let p = profile(Sector::from_slug(&tender.sector));
    let mut places = overture(f, bbox, p.overture, limit).into_iter().chain(openstreetmap(f, bbox, p.osm, limit)).collect::<Vec<_>>();
    let mut seen = std::collections::HashSet::new();
    places.retain(|p| seen.insert(norm(&p.name)));
    // Buscamos o dobro por fonte e só então ordenamos: Overture/OSM não
    // garantem que os primeiros elementos de uma área sejam os mais aderentes.
    let mut matches: Vec<_> = places.into_iter().take(limit.saturating_mul(2)).map(|mut p| {
        let (site, page_cnpj) = website_text(f, &p.website);
        if p.cnpj.is_empty() { p.cnpj = page_cnpj; }
        let legal = cnpj_profile(f, &p.cnpj);
        let mut s = score(&p, tender, &site, &legal);
        if !p.cnpj.is_empty() { s.evidence.push_str(&format!("; CNPJ público: {}", p.cnpj)); }
        if !legal.legal_name.is_empty() { s.evidence.push_str(&format!("; razão social: {}", legal.legal_name)); }
        CompanyMatch { name: p.name, category: p.category, address: p.address, website: p.website, source: p.source, cnpj: p.cnpj, score: s.score, evidence: s.evidence, gaps: s.gaps, blockers: s.blockers, confidence: s.confidence, contracts: Vec::new() }
    }).collect();
    matches.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    matches.truncate(limit);
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_private_and_non_web_urls() {
        assert!(!valid_site("http://127.0.0.1/admin"));
        assert!(!valid_site("file:///tmp/a"));
        assert!(valid_site("https://empresa.example.br"));
    }
    #[test]
    fn falls_back_to_overpass_mirror() {
        let f = crate::pncp::tests::Fake::new(|url| {
            if url.starts_with(OVERPASS[0]) { return Err("connection refused".into()); }
            Ok(serde_json::json!({"elements": [{"tags": {"name": "Loja X", "shop": "computer", "ref:br:cnpj": "12.345.678/0001-90"}}]}))
        });
        let places = openstreetmap(&f, (-51.3, -30.3, -51.0, -29.9), profile(Some(Sector::Hardware)).osm, 5);
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, "Loja X");
        assert_eq!(places[0].cnpj, "12345678000190");
    }

    #[test]
    fn encodes_query_text() { assert_eq!(enc("São Paulo & TI"), "S%C3%A3o%20Paulo%20%26%20TI"); }

    fn tender(object: &str, value: f64) -> Opportunity {
        Opportunity { id: "x".into(), title: object.into(), agency: String::new(), uf: "SP".into(), city: "Campinas".into(),
            object_text: object.into(), value, modality: String::new(), published: String::new(), closes: String::new(),
            url: String::new(), sector: "limpeza".into(), documents: Vec::new(), analysis: String::new(), score: 80,
            status: "aberta".into(), blockers: Vec::new(), company_matches: Vec::new(), ai_json: String::new(), ai_meta: String::new() }
    }

    fn place(name: &str, category: &str) -> Place {
        Place { name: name.into(), category: category.into(), website: String::new(), address: String::new(), cnpj: String::new(), source: "teste".into() }
    }

    #[test]
    fn map_category_counts_as_sector_activity() {
        let legal = LegalProfile::default();
        let s = score(&place("Casa do Colegial", "stationery"), &Opportunity { sector: "expediente".into(), ..tender("Material de expediente", 9_000.0) }, "", &legal);
        assert!(s.evidence.contains("atividade compatível"), "{}", s.evidence);
    }

    #[test]
    fn inactive_cnpj_blocks_the_match() {
        let legal = LegalProfile { status: "BAIXADA".into(), ..LegalProfile::default() };
        let s = score(&place("Limpa Tudo", "cleaning"), &tender("Aquisição de material de limpeza", 20_000.0), "produtos de limpeza", &legal);
        assert!(s.blockers.contains("BAIXADA"), "{}", s.blockers);
        assert!(s.score <= 10);
    }

    #[test]
    fn exclusive_me_epp_blocks_large_company() {
        let legal = LegalProfile { status: "ATIVA".into(), size: "DEMAIS".into(), ..LegalProfile::default() };
        let t = tender("Material de limpeza. Participação exclusiva para microempresas e empresas de pequeno porte", 20_000.0);
        let s = score(&place("Limpa Tudo", "cleaning"), &t, "limpeza", &legal);
        assert!(s.blockers.contains("ME/EPP"), "{}", s.blockers);
    }

    #[test]
    fn capital_far_below_value_is_a_gap() {
        let rich = LegalProfile { status: "ATIVA".into(), capital: 50_000.0, ..LegalProfile::default() };
        let poor = LegalProfile { status: "ATIVA".into(), capital: 1_000.0, ..LegalProfile::default() };
        let t = tender("Aquisição de material de limpeza", 100_000.0);
        let a = score(&place("A", "cleaning"), &t, "limpeza", &rich);
        let b = score(&place("B", "cleaning"), &t, "limpeza", &poor);
        assert!(a.score > b.score);
        assert!(b.gaps.contains("capital social"), "{}", b.gaps);
    }

    #[test]
    fn extracts_only_masked_cnpj() {
        assert_eq!(cnpj_in_text("CNPJ: 12.345.678/0001-90"), "12345678000190");
        assert_eq!(cnpj_in_text("pedido 12345678901234"), "");
    }
}
