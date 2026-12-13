//! Alertas pelo WhatsApp Business Cloud API (Meta).
//!
//! Mensagens iniciadas pela empresa fora da janela de 24 h só são entregues
//! como *template* aprovado. Com `WHATSAPP_TEMPLATE` definido usamos o
//! template; sem ele enviamos texto livre, que funciona para números de teste
//! e para quem falou com o número da empresa nas últimas 24 h.

use crate::pncp::Fetch;
use crate::report::{br_date, money, sector_label};
use crate::store::{self, Opportunity};
use rusqlite::Connection;
use serde_json::{json, Value};

pub const CHANNEL: &str = "whatsapp";

#[derive(Clone, Debug)]
pub struct Config {
    pub token: String,
    pub phone_number_id: String,
    pub recipients: Vec<String>,
    pub template: Option<String>,
    pub template_lang: String,
    pub api_version: String,
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        Config::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let get = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let need = |k: &str| get(k).ok_or_else(|| format!("defina {k} para enviar alertas no WhatsApp"));
        let recipients: Vec<String> = need("WHATSAPP_TO")?
            .split(',')
            .map(|n| n.chars().filter(char::is_ascii_digit).collect::<String>())
            .filter(|n| !n.is_empty())
            .collect();
        if recipients.is_empty() {
            return Err("WHATSAPP_TO deve ter ao menos um número com DDI, ex.: 5511999998888".into());
        }
        Ok(Config {
            token: need("WHATSAPP_TOKEN")?,
            phone_number_id: need("WHATSAPP_PHONE_NUMBER_ID")?,
            recipients,
            template: get("WHATSAPP_TEMPLATE"),
            template_lang: get("WHATSAPP_TEMPLATE_LANG").unwrap_or_else(|| "pt_BR".into()),
            api_version: get("WHATSAPP_API_VERSION").unwrap_or_else(|| "v23.0".into()),
        })
    }

    fn endpoint(&self) -> String {
        format!("https://graph.facebook.com/{}/{}/messages", self.api_version, self.phone_number_id)
    }
}

fn truncate(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        s
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
    }
}

fn place(o: &Opportunity) -> String {
    let agency = if o.agency.is_empty() { "Órgão não informado" } else { &o.agency };
    if o.uf.is_empty() { truncate(agency, 120) } else { format!("{} ({})", truncate(agency, 120), o.uf) }
}

/// Texto livre do alerta. Usa a formatação do WhatsApp (*negrito*).
pub fn text_message(o: &Opportunity) -> String {
    format!(
        "🔔 *Licitação {}/100* · {}\n\n{}\n\n💰 {}\n⏳ Propostas até {}\n🏛️ {}\n\n{}",
        o.score,
        sector_label(&o.sector),
        truncate(&o.title, 400),
        money(o.value),
        br_date(&o.closes),
        place(o),
        o.url
    )
}

/// Parâmetros de template não aceitam quebra de linha, tabulação nem mais de
/// quatro espaços seguidos; `truncate` já colapsa todo espaço em branco.
pub fn template_params(o: &Opportunity) -> Vec<String> {
    vec![
        o.score.to_string(),
        truncate(&o.title, 200),
        money(o.value),
        br_date(&o.closes),
        place(o),
        o.url.clone(),
    ]
}

pub fn payload(cfg: &Config, to: &str, o: &Opportunity) -> Value {
    match &cfg.template {
        Some(name) => json!({
            "messaging_product": "whatsapp",
            "to": to,
            "type": "template",
            "template": {
                "name": name,
                "language": {"code": cfg.template_lang},
                "components": [{
                    "type": "body",
                    "parameters": template_params(o).into_iter()
                        .map(|t| json!({"type": "text", "text": t})).collect::<Vec<_>>()
                }]
            }
        }),
        None => json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to,
            "type": "text",
            "text": {"preview_url": true, "body": text_message(o)}
        }),
    }
}

fn describe_error(status: u16, body: &Value) -> String {
    let err = &body["error"];
    let code = err["code"].as_i64().unwrap_or_default();
    let msg = err["message"].as_str().unwrap_or("resposta inesperada");
    let hint = match code {
        131047 => " (fora da janela de 24 h: configure WHATSAPP_TEMPLATE com um template aprovado)",
        190 => " (token inválido ou expirado)",
        131030 => " (número não está na lista de destinatários permitidos do app de teste)",
        _ => "",
    };
    format!("HTTP {status}, código {code}: {msg}{hint}")
}

pub struct Outcome {
    pub sent: usize,
    pub errors: Vec<String>,
}

/// Envia, para cada destinatário, as oportunidades abertas com nota ≥
/// `min_score` ainda não enviadas, no máximo `max_per_recipient` por execução.
/// Só marca como enviada a mensagem que a API aceitou, então falhas são
/// retentadas na próxima execução.
pub fn notify(db: &Connection, http: &dyn Fetch, cfg: &Config, min_score: u8, max_per_recipient: usize, now: &str)
    -> rusqlite::Result<Outcome> {
    let mut out = Outcome { sent: 0, errors: Vec::new() };
    for to in &cfg.recipients {
        for o in store::pending_alerts(db, CHANNEL, to, min_score, max_per_recipient)? {
            match http.post_json(&cfg.endpoint(), &cfg.token, &payload(cfg, to, &o)) {
                Ok((status, _)) if (200..300).contains(&status) => {
                    store::mark_sent(db, &o.id, CHANNEL, to, now)?;
                    out.sent += 1;
                }
                Ok((status, body)) => out.errors.push(format!("{to}: {}", describe_error(status, &body))),
                Err(e) => out.errors.push(format!("{to}: {e}")),
            }
        }
    }
    Ok(out)
}

/// Mostra o que seria enviado, sem chamar a API nem marcar como enviado.
pub fn preview(db: &Connection, min_score: u8, max: usize) -> rusqlite::Result<Vec<String>> {
    Ok(store::pending_alerts(db, CHANNEL, "", min_score, max)?.iter().map(text_message).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pncp::tests::Fake;
    use std::collections::HashMap;

    fn cfg(template: Option<&str>) -> Config {
        let mut env: HashMap<&str, String> = HashMap::from([
            ("WHATSAPP_TOKEN", "tok".to_string()),
            ("WHATSAPP_PHONE_NUMBER_ID", "123".to_string()),
            ("WHATSAPP_TO", "+55 (11) 99999-8888, 5521988887777".to_string()),
        ]);
        if let Some(t) = template {
            env.insert("WHATSAPP_TEMPLATE", t.to_string());
        }
        Config::from_lookup(|k| env.get(k).cloned()).unwrap()
    }

    fn opp(id: &str, score: u8, status: &str) -> Opportunity {
        Opportunity {
            id: id.into(),
            title: "Desenvolvimento de\nsistema web    com API".into(),
            agency: "Câmara Municipal".into(),
            uf: "PA".into(),
            city: "Belém".into(),
            object_text: String::new(),
            value: 43200.0,
            modality: "Dispensa".into(),
            published: String::new(),
            closes: "2026-10-10T10:00:00".into(),
            url: "https://pncp.gov.br/app/editais/1/2026/1".into(),
            sector: "software".into(),
            documents: Vec::new(),
            analysis: String::new(),
            score,
            status: status.into(),
            blockers: Vec::new(),
            company_matches: Vec::new(),
            ai_json: String::new(),
            ai_meta: String::new(),
        }
    }

    fn db_with(opps: &[Opportunity]) -> Connection {
        let db = Connection::open_in_memory().unwrap();
        store::init(&db).unwrap();
        for o in opps {
            store::upsert(&db, o, "now").unwrap();
        }
        db
    }

    #[test]
    fn config_normalizes_numbers_and_requires_credentials() {
        assert_eq!(cfg(None).recipients, vec!["5511999998888", "5521988887777"]);
        assert!(Config::from_lookup(|_| None).is_err());
    }

    #[test]
    fn text_payload() {
        let p = payload(&cfg(None), "5511999998888", &opp("a", 90, "aberta"));
        assert_eq!(p["type"], "text");
        let body = p["text"]["body"].as_str().unwrap();
        assert!(body.contains("90/100") && body.contains("R$ 43.200,00") && body.contains("10/10/2026"), "{body}");
        assert!(body.contains("Câmara Municipal (PA)"));
    }

    #[test]
    fn template_params_have_no_newlines_or_runs_of_spaces() {
        let p = payload(&cfg(Some("alerta_licitacao")), "5511999998888", &opp("a", 90, "aberta"));
        assert_eq!(p["template"]["name"], "alerta_licitacao");
        assert_eq!(p["template"]["language"]["code"], "pt_BR");
        let params = p["template"]["components"][0]["parameters"].as_array().unwrap();
        assert_eq!(params.len(), 6);
        for t in params {
            let s = t["text"].as_str().unwrap();
            assert!(!s.contains('\n') && !s.contains("  "), "{s:?}");
        }
    }

    #[test]
    fn sends_once_per_recipient_and_respects_filters() {
        let db = db_with(&[opp("good", 90, "aberta"), opp("low", 40, "aberta"), opp("closed", 95, "encerrada")]);
        let http = Fake::new(|_| Ok(json!({"messages": [{"id": "wamid"}]})));
        let c = cfg(None);
        let first = notify(&db, &http, &c, 70, 10, "now").unwrap();
        assert_eq!((first.sent, first.errors.len()), (2, 0)); // "good" para cada um dos 2 números
        assert!(http.calls.borrow()[0].starts_with("POST https://graph.facebook.com/v23.0/123/messages"));
        let again = notify(&db, &http, &c, 70, 10, "now").unwrap();
        assert_eq!(again.sent, 0);
    }

    #[test]
    fn failed_sends_are_retried_later() {
        struct Rejects;
        impl Fetch for Rejects {
            fn get_json(&self, _: &str) -> Result<Value, String> { unreachable!() }
            fn get_bytes(&self, _: &str) -> Result<Vec<u8>, String> { unreachable!() }
            fn post_json(&self, _: &str, _: &str, _: &Value) -> Result<(u16, Value), String> {
                Ok((400, json!({"error": {"code": 131047, "message": "Re-engagement message"}})))
            }
        }
        let db = db_with(&[opp("good", 90, "aberta")]);
        let out = notify(&db, &Rejects, &cfg(None), 70, 10, "now").unwrap();
        assert_eq!(out.sent, 0);
        assert!(out.errors[0].contains("WHATSAPP_TEMPLATE"), "{}", out.errors[0]);
        assert_eq!(store::pending_alerts(&db, CHANNEL, "5511999998888", 70, 10).unwrap().len(), 1);
    }

    #[test]
    fn respects_per_run_limit() {
        let db = db_with(&[opp("a", 90, "aberta"), opp("b", 80, "aberta"), opp("c", 75, "aberta")]);
        let http = Fake::new(|_| Ok(json!({})));
        let mut c = cfg(None);
        c.recipients.truncate(1);
        assert_eq!(notify(&db, &http, &c, 70, 2, "now").unwrap().sent, 2);
        assert_eq!(notify(&db, &http, &c, 70, 2, "now").unwrap().sent, 1);
    }
}
