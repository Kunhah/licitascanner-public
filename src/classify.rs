//! Classificação do objeto da contratação por setor.
//!
//! Cada setor soma pesos de termos que aparecem no objeto; vence o maior
//! acima do limiar. Termos genéricos ("suporte técnico", "hospedagem",
//! "integração", "informática") valem pouco e sozinhos não classificam nada,
//! o que evita que hotel, estágio ou toner virem "software".
//!
//! Os setores de tecnologia vêm primeiro e vencem empates; os demais cobrem
//! compras comuns de pequenas empresas. Obras ficam de fora de propósito: o
//! manual operacional as exclui da triagem inicial.

use crate::text::{counted, has, has_any, norm};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sector {
    /// Desenvolvimento, sistemas, plataformas e SaaS sob medida.
    Software,
    /// Revenda/renovação de licenças e produtos prontos (Microsoft 365,
    /// antivírus, certificado digital, e-mail hospedado...).
    Licencas,
    /// Equipamentos, suprimentos e outsourcing de impressão.
    Hardware,
    /// Internet, links de dados, satélite e telefonia.
    Conectividade,
    /// CFTV, alarmes, controle de acesso.
    SegurancaEletronica,
    /// Consultoria, assessoria, auditoria, cursos e capacitação.
    Consultoria,
    /// Publicidade, audiovisual, redes sociais e design.
    Comunicacao,
    /// Impressos, banners, placas e carimbos.
    Grafica,
    /// Móveis e mobiliário de escritório.
    Mobiliario,
    /// Material de expediente e papelaria.
    Expediente,
    /// Produtos e serviços de limpeza, higiene e controle de pragas.
    Limpeza,
    /// Gêneros alimentícios, refeições e merenda.
    Alimentacao,
    /// Medicamentos e material médico-hospitalar, odontológico e laboratorial.
    Saude,
    /// Locação, manutenção, peças, pneus e combustível.
    Veiculos,
    /// Manutenção predial, climatização, elétrica e combate a incêndio.
    ManutencaoPredial,
    /// Uniformes, fardamento, calçados e EPI.
    Uniformes,
}

impl Sector {
    pub const ALL: [Sector; 16] = [
        Sector::Software, Sector::Licencas, Sector::Hardware, Sector::Conectividade, Sector::SegurancaEletronica,
        Sector::Consultoria, Sector::Comunicacao, Sector::Grafica, Sector::Mobiliario, Sector::Expediente,
        Sector::Limpeza, Sector::Alimentacao, Sector::Saude, Sector::Veiculos, Sector::ManutencaoPredial,
        Sector::Uniformes,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Sector::Software => "software",
            Sector::Licencas => "licencas",
            Sector::Hardware => "hardware",
            Sector::Conectividade => "conectividade",
            Sector::SegurancaEletronica => "seguranca_eletronica",
            Sector::Consultoria => "consultoria",
            Sector::Comunicacao => "comunicacao",
            Sector::Grafica => "grafica",
            Sector::Mobiliario => "mobiliario",
            Sector::Expediente => "expediente",
            Sector::Limpeza => "limpeza",
            Sector::Alimentacao => "alimentacao",
            Sector::Saude => "saude",
            Sector::Veiculos => "veiculos",
            Sector::ManutencaoPredial => "manutencao_predial",
            Sector::Uniformes => "uniformes",
        }
    }

    pub fn from_slug(s: &str) -> Option<Sector> {
        Sector::ALL.into_iter().find(|x| x.slug() == s.trim())
    }

    pub fn label(self) -> &'static str {
        match self {
            Sector::Software => "Software",
            Sector::Licencas => "Licenças",
            Sector::Hardware => "Hardware/informática",
            Sector::Conectividade => "Conectividade",
            Sector::SegurancaEletronica => "Segurança eletrônica",
            Sector::Consultoria => "Consultoria e capacitação",
            Sector::Comunicacao => "Comunicação e marketing",
            Sector::Grafica => "Gráfica e sinalização",
            Sector::Mobiliario => "Mobiliário",
            Sector::Expediente => "Material de expediente",
            Sector::Limpeza => "Limpeza e higiene",
            Sector::Alimentacao => "Alimentação",
            Sector::Saude => "Saúde (material e medicamentos)",
            Sector::Veiculos => "Veículos e frota",
            Sector::ManutencaoPredial => "Manutenção predial",
            Sector::Uniformes => "Uniformes e EPI",
        }
    }

    /// Setores de tecnologia, foco original do radar.
    pub fn is_tech(self) -> bool {
        matches!(self, Sector::Software | Sector::Licencas | Sector::Hardware | Sector::Conectividade)
    }
}

impl fmt::Display for Sector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

type Rules = &'static [(u32, &'static [&'static str])];

const SOFTWARE: Rules = &[
    (5, &["desenvolvimento de software*", "desenvolvimento de sistema*", "desenvolvimento de aplica*",
          "desenvolvimento de plataforma*", "desenvolvimento de site*", "desenvolvimento de portal",
          "fabrica de software", "solucao de software", "solucoes de software"]),
    (4, &["saas", "software como servico", "software as a service"]),
    (4, &["solucao informatizada", "sistema de informac*", "sistemas de informac*"]),
    // Serviços de combustível, frota e sinalização citam "sistema informatizado"
    // como meio; sozinho não basta.
    (3, &["sistema informatizado", "sistemas informatizados"]),
    (4, &["aplicacao web", "aplicacoes web", "website", "site institucional", "site oficial", "sitio eletronico",
          "portal web", "portal da transparencia", "portal institucional", "plataforma digital", "plataforma web",
          "plataforma online"]),
    (4, &["manutencao de software*", "api", "apis", "chatbot", "dashboard*", "business intelligence"]),
    (3, &["software*"]),
    (3, &["aplicativo*", "app"]),
    (3, &["inteligencia artificial"]),
    (3, &["site", "sites"]),
    // "mensageria" ficou de fora: no serviço público costuma ser motoboy/malote.
    (3, &["comunicacao instantanea", "mensagens instantaneas", "chat"]),
    (3, &["sistema digital", "customizacao", "migracao de dados"]),
    (2, &["manutencao de sistema*", "manutencao evolutiva", "evolutiva", "implantacao de sistema*"]),
    (2, &["sistema de gestao", "modulo*", "protocolo digital"]),
    (1, &["tecnologia da informacao", "ti", "t i"]),
    (1, &["nuvem", "cloud", "hospedagem"]),
    (1, &["integracao", "integracoes", "integrado"]),
    (1, &["implantacao", "implementacao", "configuracao"]),
    (1, &["automacao"]),
    (1, &["suporte tecnico"]),
    (1, &["transformacao digital", "solucao tecnologica", "solucao", "solucoes"]),
    (1, &["banco de dados", "backup", "protecao de dados"]),
    (1, &["plataforma*"]),
    (1, &["digital", "online", "internet"]),
    (1, &["treinamento"]),
    (1, &["usuarios"]),
];

const HARDWARE: Rules = &[
    (5, &["equipamento* de informatica", "material* de informatica", "materiais de informatica",
          "suprimento* de informatica", "acessorio* de informatica", "bens de consumo de informatica",
          "insumo* de informatica", "outsourcing de impressao"]),
    (5, &["computador*", "notebook*", "impressora*", "desktop*", "toner*", "cartucho*"]),
    (3, &["perifericos", "mouse", "teclado*", "monitores", "nobreak*", "memoria", "ssd", "tablet*", "impressao"]),
    (2, &["informatica"]),
    (1, &["aquisicao"]),
    (1, &["material*", "materiais"]),
    (1, &["equipamento*"]),
    (1, &["suprimento*", "insumo*"]),
];

const CONECTIVIDADE: Rules = &[
    (5, &["banda larga", "starlink", "link de dados", "link de internet", "links de internet", "link dedicado",
          "fibra optica", "acesso a internet", "internet via satelite", "telefonia"]),
    (3, &["satelite*"]),
    (2, &["internet", "conectividade"]),
    (2, &["antena*"]),
];

const SEGURANCA_ELETRONICA: Rules = &[
    (5, &["cftv", "videomonitoramento", "video monitoramento", "circuito fechado de televisao", "camera* de seguranca",
          "camera* de monitoramento", "alarme*", "controle de acesso", "monitoramento eletronico", "cerca eletrica",
          "catraca*"]),
    (3, &["fechadura* eletronica*", "fechadura* eletrica*", "interfone*", "videoporteiro*"]),
];

const CONSULTORIA: Rules = &[
    (5, &["servicos de consultoria", "consultoria especializada", "assessoria tecnica", "assessoria juridica",
          "assessoria contabil", "auditoria*", "curso* de", "capacitacao", "capacitacoes", "oficina* de formacao"]),
    (4, &["consultoria", "assessoria"]),
    (2, &["treinamento*", "qualificacao profissional", "palestra*"]),
];

const COMUNICACAO: Rules = &[
    (5, &["publicidade", "agencia de propaganda", "marketing", "assessoria de imprensa", "producao audiovisual",
          "producao de video*", "redes sociais", "midias sociais", "identidade visual", "design grafico", "fotografia",
          "filmagem", "cobertura fotografica"]),
    (2, &["comunicacao", "divulgacao", "campanha*"]),
];

const GRAFICA: Rules = &[
    (5, &["servicos graficos", "servico grafico", "material grafico", "materiais graficos", "impressos", "grafica",
          "banner*", "adesivo*", "cartaz*", "folder*", "panfleto*", "placas de identificacao", "placa* de sinalizacao",
          "carimbo*", "sinalizacao visual", "plaqueta*", "etiqueta* patrimonia*"]),
    (2, &["confeccao", "personalizad*"]),
];

const MOBILIARIO: Rules = &[
    // "bens móveis" é patrimônio, não mobília: só expressões de compra de móveis.
    (5, &["mobiliario*", "aquisicao de moveis", "fornecimento de moveis", "moveis planejados", "moveis sob medida",
          "moveis de escritorio", "moveis escolares", "moveis de aco", "moveis de madeira", "cadeira*", "armario*", "estacao de trabalho", "estacoes de trabalho",
          "mesa* de escritorio", "mesa* de reuniao", "poltrona*", "estante*", "arquivo* de aco", "longarina*", "sofa*"]),
    (1, &["mesa*"]),
];

const EXPEDIENTE: Rules = &[
    (5, &["material de expediente", "materiais de expediente", "material de escritorio", "materiais de escritorio",
          "papelaria", "papel a4", "papel sulfite", "resma*", "caneta*", "grampeador*", "clipes", "lapiseira*"]),
    (1, &["material de consumo"]),
];

const LIMPEZA: Rules = &[
    (5, &["material de limpeza", "materiais de limpeza", "produtos de limpeza", "material de higiene",
          "materiais de higiene", "higiene e limpeza", "saneantes", "desinfetante*", "detergente*", "papel higienico",
          "papel toalha", "servico* de limpeza", "limpeza e conservacao", "dedetizacao", "desinsetizacao",
          "desratizacao", "controle de pragas", "rocagem", "capina"]),
    (3, &["limpeza", "higienizacao"]),
];

const ALIMENTACAO: Rules = &[
    (5, &["generos alimenticios", "genero alimenticio", "alimentacao escolar", "merenda", "refeic*", "marmita*",
          "coffee break", "lanche*", "hortifrut*", "carne*", "agua mineral", "fornecimento de alimentacao",
          "cesta* basica*", "kit* lanche"]),
    (2, &["alimento*", "alimentacao", "cafe", "acucar"]),
];

const SAUDE: Rules = &[
    (5, &["medicamento*", "material medico*", "materiais medico*", "medico hospitalar", "medico hospitalares",
          "odontologic*", "insumos hospitalares", "material hospitalar", "materiais hospitalares",
          "equipamento* medico*", "laboratoriais", "reagente*", "ortese*", "protese*", "cateter*", "cateteres",
          "seringa*", "luva* de procedimento", "curativo*"]),
    (3, &["hospital*", "farmac*"]),
    // Mais forte que "cadeira*" do mobiliário: cadeira de rodas é equipamento de saúde.
    (6, &["cadeira* de roda*", "cadeira* de banho", "andador*", "muleta*", "cama* hospitalar*"]),
    // Mais forte que "caneta*" do expediente: kit de diabetes ("caneta de insulina", "caneta eletrônica").
    (6, &["glicosimetro*", "glicose", "glicemia", "insulina", "tiras reagentes", "tira reagente", "lanceta*"]),
];

const VEICULOS: Rules = &[
    (5, &["locacao de veiculo*", "manutencao de veiculo*", "manutencao preventiva e corretiva de veiculo*",
          "pecas automotivas", "autopecas", "pneu*", "combustive*", "lubrificante*", "frota", "veiculo* automotor*",
          "aquisicao de veiculo*", "transporte escolar", "fretamento", "locacao de onibus", "ambulancia*"]),
    (5, &["retroescavadeira*", "escavadeira*", "motoniveladora*", "trator*", "pa carregadeira", "maquinas pesadas",
          "caminhao", "caminhoes"]),
    (3, &["veiculo*", "automotiv*", "pecas"]),
];

const MANUTENCAO_PREDIAL: Rules = &[
    (5, &["manutencao predial", "inspecao* predia*", "inspecoes predia*", "ar condicionado", "climatizacao",
          "refrigeracao", "instalacoes eletricas", "manutencao eletrica", "eletrica predial", "instalacoes hidraulicas",
          "insumos de hidraulica", "material hidraulico", "materiais hidraulicos", "manutencao hidraulica",
          "pintura predial", "elevador*", "gerador* de energia", "grupo* gerador*", "subestacao",
          "combate a incendio", "extintor*", "spda", "para raios"]),
    (3, &["manutencao preventiva e corretiva", "reforma*"]),
    (1, &["eletric*"]),
];

const UNIFORMES: Rules = &[
    (5, &["uniforme*", "fardamento*", "vestuario", "camiseta*", "jaleco*", "epi", "epis",
          "equipamento* de protecao individual", "calcado*", "coturno*"]),
    (2, &["confeccao"]),
];

/// Produto pronto comprado por licença/assinatura. Se aparece e não há sinal
/// de trabalho sob medida ([`CUSTOM_WORK`]), o objeto é revenda de licença.
const LICENSE_PRODUCTS: &[&str] = &[
    "licenca* de software*", "licenciamento de software*", "licencas de usuario*", "licenca* anua*",
    "subscricao de licenca*", "licenca* do software*", "licenca* corporativa*", "assinatura anual", "licenca* de uso", "renovacao de licenca*",
    "renovacao das licencas", "assinatura de software*", "licencas microsoft", "microsoft 365", "office 365",
    "microsoft office", "google workspace", "adobe", "autocad", "canva", "antivirus", "bitwarden", "zimbra",
    "kaspersky", "windows server", "certificado* digital*", "certificacao digital", "e cpf", "e cnpj",
    "correio eletronico", "e mail corporativo",
];

const CUSTOM_WORK: &[&str] = &[
    "desenvolvimento", "customizacao", "migracao de dados", "evolutiva", "novos modulos", "sistema digital",
];

/// Setor, limiar mínimo e regras. Em empate vence o primeiro da lista: na
/// dúvida, não alertar como software; entre TI e os demais, vence TI.
const SCORED: [(Sector, u32, Rules); 15] = [
    (Sector::Hardware, 3, HARDWARE), (Sector::Conectividade, 4, CONECTIVIDADE), (Sector::Software, 4, SOFTWARE),
    (Sector::SegurancaEletronica, 4, SEGURANCA_ELETRONICA), (Sector::Consultoria, 4, CONSULTORIA),
    (Sector::Comunicacao, 4, COMUNICACAO), (Sector::Grafica, 4, GRAFICA), (Sector::Mobiliario, 4, MOBILIARIO),
    (Sector::Expediente, 4, EXPEDIENTE), (Sector::Limpeza, 4, LIMPEZA), (Sector::Alimentacao, 4, ALIMENTACAO),
    (Sector::Saude, 4, SAUDE), (Sector::Veiculos, 4, VEICULOS), (Sector::ManutencaoPredial, 4, MANUTENCAO_PREDIAL),
    (Sector::Uniformes, 4, UNIFORMES),
];
const LICENSE_STRENGTH: u32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub sector: Option<Sector>,
    /// Soma dos pesos que levaram ao setor; usada na pontuação.
    pub strength: u32,
    /// Termos que casaram, para explicar a decisão ao usuário.
    pub signals: Vec<&'static str>,
}

/// Soma dos pesos. Sem ao menos um termo específico (peso ≥ 2), termos
/// genéricos como "aquisição" e "suporte técnico" não classificam nada.
fn weigh(text: &str, rules: Rules) -> (u32, Vec<&'static str>) {
    let mut total = 0;
    let mut anchored = false;
    let mut signals = Vec::new();
    for (weight, terms) in rules {
        if let Some(term) = terms.iter().find(|t| has(text, t)) {
            total += weight;
            anchored |= *weight >= 2;
            signals.push(term.trim_end_matches('*'));
        }
    }
    (if anchored { total } else { 0 }, signals)
}

/// Venda de bens pelo próprio órgão: quem participa compra, não fornece.
const NOT_A_PURCHASE: &[&str] = &["alienacao", "leilao", "leiloes", "hasta publica"];

pub fn classify(raw: &str) -> Classification {
    let text = norm(raw);
    if has_any(&text, NOT_A_PURCHASE) {
        return Classification { sector: None, strength: 0, signals: Vec::new() };
    }
    if !has_any(&text, CUSTOM_WORK) {
        let mut signals: Vec<_> = LICENSE_PRODUCTS
            .iter()
            .filter(|t| has(&text, t))
            .map(|t| t.trim_end_matches('*'))
            .collect();
        // "05 (cinco) licenças": compra de assentos de um produto pronto.
        if counted(&text, "licencas", 3) {
            signals.push("N licencas");
        }
        if !signals.is_empty() {
            return Classification { sector: Some(Sector::Licencas), strength: LICENSE_STRENGTH, signals };
        }
    }
    let mut best = Classification { sector: None, strength: 0, signals: Vec::new() };
    for (sector, threshold, rules) in SCORED {
        let (strength, signals) = weigh(&text, rules);
        if strength >= threshold && strength > best.strength {
            best = Classification { sector: Some(sector), strength, signals };
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_relevance_cases() {
        assert_eq!(classify("Desenvolvimento e manutenção de aplicação web").sector, Some(Sector::Software));
        assert_eq!(classify("Compra de material de limpeza").sector, Some(Sector::Limpeza));
        assert_eq!(classify("Contratação de sessões de oxigenoterapia").sector, None);
    }

    #[test]
    fn slugs_round_trip() {
        for s in Sector::ALL {
            assert_eq!(Sector::from_slug(s.slug()), Some(s));
        }
    }
}
