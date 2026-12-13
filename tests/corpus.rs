//! Contratações reais do PNCP (agosto/2026) com o setor esperado.
//!
//! Gerado a partir do histórico da versão Python, em que todas estas
//! receberam 85/100 como "software". Códigos: S software, L licenças,
//! H hardware, C conectividade, N nenhum setor de TI (sem setor ou um dos
//! setores não tecnológicos); `A|B` aceita qualquer um; `!S` aceita tudo
//! menos software.

use licitascanner::classify::{classify, Sector};

const CASES: &[(&str, &str)] = &[
    ("L", "Contratação de solução corporativa de Inteligência Artificial Generativa em nuvem (Software as a Service – SaaS), contemplando 05 (cinco) licenças de usuários, administração centralizada, compartilhamento de projetos, suporte técnico e faturamento nacional mediante emissão de Nota Fiscal eletrônica brasileira."),
    ("C", "Serviço de acesso à internet banda larga via satélite, para utilização em equipamentos previamente disponibilizados pela Administração, compreendendo a ativação do serviço, suporte técnico, manutenção e garantia de níveis mínimos de qualidade (SLA)."),
    ("H", "Aquisição de material e equipamento de informática para Câmara Municipal de Juara - MT."),
    ("S", "Contratação de serviços técnicos e especializados para a implantação, treinamento, suporte técnico e manutenção de solução de comunicação instantânea para o atendimento dos profissionais"),
    ("L", "Contratação de licenças de softwares para edição de arquivos PDF e de ferramentas de inteligência artificial, a exemplo de plataformas baseadas em modelos avançados de processamento de linguagem natural e assistentes virtuais inteligentes, destinadas ao atendimento das demandas administrativas, técnicas e operacionais dos setores da Fundação Paulistana de Educação, Tecnologia e Cultura, mediante prestação continuada de serviços durante a vigência contratual."),
    ("H", "Aquisição de equipamentos de informática, para fortalecimento institucional da EMATER/RN no município de Santana dos Matos/RN, em consonância com a Emenda Parlamentar nº 41630016"),
    ("C", "Contratação de serviço de acesso à internet via satélite, por meio da rede de satélites interconectados em órbita baixa (LEO), equivalente ou compatível com a tecnologia Starlink, compreendendo o fornecimento de antena adequada para utilização em veículos, bem como todos os equipamentos necessários, serviços de suporte técnico e manutenção, conforme as condições estabelecidas no Termo de Referência."),
    ("H", "Materiais diversos de informática"),
    ("H", "Aquisição de materiais e acessórios de informática, destinada a atender às demandas operacionais da Secretaria de Estado de Transporte e Desenvolvimento Urbano – SETRAND/AL, visando garantir o adequado funcionamento, manutenção e modernização dos equipamentos de tecnologia da informação utilizados nas atividades administrativas, operacionais e de suporte relacionadas ao transporte, à mobilidade urbana e ao desenvolvimento urbano."),
    ("L", "Contratação de serviço de correio eletrônico institucional (e-mail corporativo) em nuvem, com suporte técnico e hospedagem externa, baseado na plataforma Zimbra, com quantitativo estimado em 500 (quinhentas) contas de e-mail institucional, nos termos da tabela abaixo, conforme condições e exigências estabelecidas neste instrumento."),
    ("!S", "Aquisição de materiais de cozinha e informática para o Submarino Humaitá."),
    ("N", "Contratação de empresa especializada para o fornecimento e a instalação de novo sistema de automação eletromecânica para a porta blindex da portaria 31 - Edifício Sede da Procuradoria da República no Estado do Rio de Janeiro, com aproveitamento da estrutura física e dos vidros já existentes (Retrofit),"),
    ("N", "CONTRATAÇÃO DE SESSÕES DE OXIGENOTERAPIA EM CAMARA HIPERBARICA"),
    ("H", "Aquisição de Suprimentos de Informatica"),
    ("L", "Contratação de empresa para fornecimento de solução de antivírus corporativo, com licenciamento, instalação, treinamento, suporte técnico, garantia e atualização, conforme condições e exigências estabelecidas no anexo I do instrumento convocatório."),
    ("N", "Aquisição de maleta contendo 5 modelos diferentes de pessários e um molde pélvico, para a Clínica de Fisioterapia, em atendimento ao Instituto de Ciências da Motricidade - ICM/UNIFAL-MG. Todos os encargos e frete deverão estar inclusos. Todas as informações e descrição detalhada dos itens/serviços encontram-se no Termo de Referência e Aviso de Dispensa Eletrônica publicados na página de licitações da Unifal-MG, www.unifal-mg.edu.br/licitacoes, link Dispensa de Licitação Eletrônica em andamento."),
    ("N", "Materiais diversos - Ponteiras, limpeza e outros para diferentes departamentos da Capitania Fluvial de Minas Gerais"),
    ("S", "Contrato de Software como Serviço - SaaS - para processamento das eleições do CREF17/MT, e envio de comunicações às partes interessadas a respeito do processo eleitoral, a votação realizada pela internet, com início às 09h00min e término às 17:00 horas do dia 18/11/2026"),
    ("H", "Contratação de empresa especializada para a prestação de serviços de locação de 12 (doze) unidades completas de computadores, incluindo periféricos, sistema operacional devidamente licenciado, pacote de aplicativos de escritório e suporte técnico contínuo, conforme especificações mínimas estabelecidas neste Termo de Referência, visando atender às necessidades da Secretaria Municipal de Economia do Município de Anápolis."),
    ("S", "Contratação de empresa especializada para serviços de solução de T.I junto a Câmara Municipal de Monte Alegre/PA, incluindo sistema digital de presença, sistema digital de votação, controle de tempo de uso da palavra, sistema de processo legislativo, protocolo digital, módulo integrado ao executivo, criação e cadastro de pautas, atas e matérias, quantidade de usuários ilimitada, hospedagem em nuvem, proteção de dados e backup das informações da Câmara, serviço de manutenção: corretiva, evolutiva"),
    ("N", "Chamamento público para seleção e contratação de entidades sem fins Lucrativos: ASSOCIAÇÃO DE DESENVOLVIMENTO COMUNITÁRIO DOS PEQUENOS PRODUTORES RURAIS DA COMUNIDADE BAIXA DOS MORROS, do município de FARTURA DO PIAUÍ, território SERRA DA CAPIVARA, com vistas à execução do Programa de Alimentação Saudável - PAS"),
    ("L", "Renovação, por 12 (doze) meses, das licenças Bitwarden Password Manager Enterprise e Bitwarden Secrets Manager Enterprise. As soluções fornecem recursos para armazenamento, gerenciamento e auditoria de acessos e permissões, com suporte multiplataforma para Windows, Linux, macOS, Android e iOS, por meio de aplicativos nativos. Permitem integração com os navegadores Chrome, Firefox, Edge, Safari e Opera, bem como sincronização automática entre dispositivos e plataformas. Contemplam aplicação de políticas de login multifator, integração nativa com LDAP e Active Directory para autenticação e autorização de usuários e grupos, criação de políticas para controle de acessos e permissões, criptografia SSL AES de 256 bits, preenchimento automático de credenciais, suporte a múltiplos logins em um mesmo site, registro de logs para auditoria, compartilhamento de dados do cofre de senhas, Admin Password Reset e Single Sign-On. A licença Bitwarden Secrets Manager Enterprise inclui ainda solução de gerenciamento centralizado de segredos e suporte para até 200 contas de serviço."),
    ("N", "Contratação de agente de integração prestadora de serviços para administração do programa de concessão de vagas de estágio remuneradas a estudantes regularmente matriculados e com frequência efetiva nos cursos vinculados à estrutura de ensino superior, público e particular, oficiais ou reconhecidas pelo MEC, para o preenchimento do número de vagas de oportunidade de estágio curricular supervisionado, cujas áreas de conhecimento estejam diretamente relacionadas com as atividades da Câmara."),
    ("N", "Contratação de serviços de hospedagem para atender as demandas das Sessões do Tribunal do Júri da Comarca de Araguaína, a serem realizadas de junho de 2026 a novembro de 2026."),
    ("N", "Aquisição de material de consumo, colas bastão, clipes de papel, caixas de arquivo, canetas, grampo, borrachas, clipes, fitas adesivas, lapiseiras, grafites, xícaras, bobinas de senha etc. para a Delegacia Seccional de Polícia de Bauru e unidades subordinadas."),
    ("H", "Aquisição de equipamento de informática"),
    ("S", "Dispensa nº 064/2026. Proc. Administrativo 7.790/2026. Prestação de serviços técnicos especializados de tecnologia da informação para desenvolvimento, implantação, integração, customização, treinamento e evolução de soluções de software. SELICON"),
    ("H", "Contratação de empresa especializada para a prestação de serviços contínuos de solução de impressão corporativa - outsourcing de impressão, abrangendo instalação e montagem, fornecimento de materiais e suprimentos, manutenção preventiva e corretiva, suporte técnico e assistência técnica e garantia dos equipamentos dados em comodato/aluguel, sistema de gestão de impressões - softwares de gerenciamento, sem fornecimento de papel."),
    ("N", "Por lidar com assuntos de caráter reservado e sigiloso, possui documentos arquivados e de uso corrente, com conteúdos sensíveis. O controle de acesso do pessoal do setor e de pessoas estranhas às dependências da Agência, torna-se imperioso para a segurança orgânica das informações, materiais e equipamentos, a aquisição da central de automação para operar junto com as fechaduras eletrônicas (já existentes) através da qual ficará documentado e controlado todos que acessam o local."),
    ("N", "Contratação de serviços de fundação de apoio para gestão administrativa e financeira necessária à execução do Projeto Ecossistema de Pesquisa do IFB: Integração para o Fomento da Iniciação Científica e Tecnológica"),
    ("H", "Aquisição de materiais de informática: memória, mouse, adaptador, cabeça impressão, filamento, etc.."),
    ("S|L", "contratação de serviços de Infraestrutura e Licenciamento do PROCON-SP DIGITAL (ITO) - Expansão dos serviços de processamento em Nuvem Pública, Plataforma como Serviço – PaaS Middleware com Gestão Avançada, ferramenta de monitoramento de aplicações, envio de mensagens SMTP e SMS, Certificado Digital com conectividade para nuvens públicas, conforme detalhamento e especificações técnicas deste instrumento, do Termo de Referência."),
    ("N", "Contratação de serviço de engenharia de empresa para emissão de laudo de avaliação de custo de locação dos 15° e 16° pavimentos localizados no Edifício Bloco N do Setor Bancário Norte, Quadra 02, Asa Norte, Brasília Distrito Federal, para fins de integração ao contrato vigente da SEDE da ANM em Brasília/DF"),
    ("!S", "Contratação dos serviços de locação de equipamentos de áudio, vídeo, informática e box Truss para serem utilizados durante a realização do Seminário de Desenvolvimento e Capacitação Profissional da Zona da Mata, em Juiz de Fora, no dia 25.06.2026, montagem das 14 às 17 horas e a realização das 18 às 22 horas no auditório do Victory Business Hotel, localizado na Av. Presidente Itamar Franco, 1.850, São Mateus, Juiz de Fora - MG"),
    ("H", "DISPENSA DE LICITAÇÃO EM RAZÃO DO VALOR, de empresa especializada para o fornecimento de equipamentos de informática, eletrodomésticos, eletroeletrônicos e equipamentos de climatização, destinados ao aparelhamento, estruturação e melhoria das condições de funcionamento das Unidades de Acolhimento Institucional vinculadas à Secretaria Municipal de Assistência Social e Combate à Fome."),
    ("L", "07 licenças Microsoft 365 com OneDrive de 1TB, incluindo implantação, suporte técnico e manutenção."),
    ("N", "Contratação de Fundação de Apoio para Gestão Administrativa e Financeira do projeto Contratação intitulado \" Desenvolvimento de metodologias analíticas para a caracterização de fitoterápicos\""),
    ("N", "Contratação de pessoa jurídica especializada para Serviço de limpeza (roçagem / capina / retirada de entulho) do terreno da Unidade Armazenadora da Companhia Nacional de Abastecimento de Boa Vista/RR, compreendendo uma área de 28.300 m², localizado na Av. Venezuela, nº 1120, Bairro Mecejana, Boa Vista - RR."),
    ("N", "Contratação de empresa especializada para prestação de serviços técnicos especializados de engenharia, visando a realização de inspeções prediais, elaboração de laudos técnicos, diagnósticos estruturais e construtivos, levantamentos técnicos, estudos preliminares, memoriais descritivos, planilhas orçamentárias referenciais com base no SINAPI, cronogramas físico-financeiros, projetos básicos e respectivas Anotações de Responsabilidade Técnica (ART), destinados a subsidiar futura contratação de serviços de recuperação/manutenção das instalações do 22º Batalhão Logístico Aeromóvel, organizados em grupo único composto pelos seguintes itens: 1.Estudo estrutural do Pavilhão de Alojamento de Cabos e Soldados, incluindo alojamentos e sistemas de cobertura/telhados. 2.Estudo técnico das instalações elétricas de todo o 22 o Batalhão Logístico Aeromóvel. 3.Estudo técnico do Pavilhão da Guarda, compreendendo Corpo da Guarda, Cadeia e Relações Públicas."),
    ("N", "a aquisição de materiais de segurança e ferragens, compreendendo fechaduras elétricas, molas aéreas para portas e cabos PP, visando atender às necessidades de manutenção, controle de acesso e adequação das instalações da Capitania dos Portos do Rio Grande do Norte."),
    ("N", "Aquisição de halteres para atender para atender as necessidades da Departamento de Prevenção e Reabilitação em Fisioterapia da Universidade Federal do Paraná. Sendo: 8 (Oito) Halter com Acabamento: Emborrachado e Peso: 0,5kg; e 8 (Oito) Halter com Acabamento: Emborrachado e Peso: 1,0kg."),
    ("H", "Aquisição de bens de consumo de Informática para atender a Decania do CFCH e suas Unidades."),
    ("L|N", "Contratação, por meio de Dispensa Eletrônica, de licenciamento de 3 meses de acesso à cartas náuticas eletrônicas vetoriais estrangeiras, da Fragata União, nos termos do Termo de Referência"),
    ("S", "AQUISIÇÃO DE PLATAFORMA DE ACOMPANHAMENTO LEGISLATIVO COM INTELIGÊNCIA ARTIFICIAL INTEGRADA PARA FINS DE MONITORAMENTO CONTÍNUO DE PROJETOS DE LEI DE INTERESSE DA CLASSE MÉDICA"),
    ("N", "Serviço de confecção e fornecimento de patches emborrachados personalizados destinados aos integrantes do Grupo de Intervenção Rápida (GIR) e da Célula de Intervenção Rápida (CIR)"),
    ("S", "Contratação da Fundação Guamá Ciência, Tecnologia, Inovação e Desenvolvimento Sustentável para criação de plataforma de Multiagente de Inteligência Artificial (AI), referente a projeto de pesquisa, desenvolvimento e inovação para a implementação da plataforma MURAL (IA)"),
    ("L", "Aquisição de Solução de tecnologia da Informação, SOftware Canva PRO."),
    ("H", "Material de informática"),
    ("S", "Contratação de empresa especializada para cessão de uso de solução informatizada de gestão de ponto eletrônico, em ambiente de nuvem (SaaS), destinada ao controle de frequência de até 40 (quarenta) servidores da Câmara Municipal de Casimiro de Abreu, incluindo implantação, configuração, migração de dados, treinamento, hospedagem, suporte técnico, manutenção, atualização contínua e integração com o equipamento de ponto biométrico Info Henry Prisma SF ADV R2 Bio-Prox existente."),
    ("S", "Constitui objeto do presente contrato a prestação de Serviços Técnicos Especializados de Tecnologia da Informação para o desenvolvimento e implantação de soluções de software necessárias à execução das iniciativas previstas no Plano de Atualização dos Sistemas da Dívida Ativa (PASDA), incluindo a modernização do Sistema da Dívida Ativa (SDA) e do Sistema de Execução Fiscal Digital (SEF-d), a implementação de novos módulos funcionais, a realização de integrações com sistemas externos e a entrega"),
    ("N", "Contratação de empresa especializada para prestação de serviço de locação, instalação, operação e suporte técnico de gerador de energia elétrica em regime de stand by, destinado ao atendimento da Solenidade de Posse da Nova Diretoria do Tribunal Regional Federal da 6ª Região, a realizar-se em 20 de agosto de 2026, incluindo disponibilização de equipamentos, abastecimento, testes operacionais e demais serviços necessários ao pleno funcionamento da infraestrutura elétrica durante o evento, para acionamento imediato em caso de eventual interrupção no fornecimento regular de energia elétrica. Horas de uso: 6h."),
    ("N", "AQUISIÇÃO DE PORTA CAPILAR PARA BILIRRUBINOMETRO PARA ATENDER O HOSPITAL UNIVERSITÁRIO DE LONDRINA"),
    ("L", "O objeto será a contratação de empresa especializada para fornecimento de certificação digital padrão ICP-Brasil, do tipo e-CPF A3, com validade de 30 (trinta) meses, incluindo o fornecimento de dispositivos criptográficos (token USB), compatíveis com os sistemas utilizados pela Administração Pública, bem como suporte técnico para emissão e instalação. A escolha pela emissão de certificados vinculados ao CPF dos servidores, e não ao CNPJ da Prefeitura, justifica-se pela necessidade de descentralização das atividades, permitindo que múltiplos agentes públicos realizem, simultaneamente, o envio das informações ao sistema da ONR. Ademais, optou-se pela contratação de certificados com validade de 30 meses por representar alternativa mais vantajosa sob o ponto de vista econômico, reduzindo custos com renovações e minimizando interrupções."),
    ("H", "Contratação de serviços continuados de outsourcing de impressão, compreendendo a disponibilização de equipamentos (impressoras monocromáticas e policromáticas), fornecimento de insumos (exceto papel), manutenção preventiva e corretiva, suporte técnico e gestão de impressão, sem dedicação exclusiva de mão de obra."),
];

fn code(s: Option<Sector>) -> &'static str {
    match s {
        Some(Sector::Software) => "S",
        Some(Sector::Licencas) => "L",
        Some(Sector::Hardware) => "H",
        Some(Sector::Conectividade) => "C",
        _ => "N",
    }
}

fn accepts(expected: &str, got: &str) -> bool {
    match expected.strip_prefix('!') {
        Some(rejected) => rejected != got,
        None => expected.split('|').any(|e| e == got),
    }
}

/// Setores além de TI: slug esperado (ou "-" para nenhum setor).
const OTHER_SECTORS: &[(&str, &str)] = &[
    ("limpeza", "Aquisição de Materiais de Limpeza."),
    ("limpeza", "Contratação de pessoa jurídica especializada para Serviço de limpeza (roçagem / capina / retirada de entulho) do terreno"),
    ("saude", "Aquisição de Cateteres Oxigenoterapia e Outros. ( PROCESSO: 25410.021189/2025-30 )"),
    ("saude", "Registro de preços para aquisição de medicamentos da farmácia básica municipal"),
    ("expediente", "Aquisição de material de consumo, colas bastão, clipes de papel, caixas de arquivo, canetas, grampo, borrachas"),
    ("expediente", "Aquisição de material de expediente para as escolas municipais"),
    ("seguranca_eletronica", "Contratação de empresa para instalação e manutenção de sistema de CFTV e alarme monitorado"),
    ("seguranca_eletronica", "O controle de acesso do pessoal do setor, a aquisição da central de automação para operar junto com as fechaduras eletrônicas"),
    ("manutencao_predial", "Manutenção preventiva e corretiva de sistema de ar condicionado"),
    ("manutencao_predial", "Contratação de empresa especializada para prestação de serviço de locação, instalação, operação e suporte técnico de gerador de energia elétrica em regime de stand by"),
    ("veiculos", "Licenciamento anual de veículos da frota municipal"),
    ("veiculos", "Aquisição de pneus para a frota da Secretaria de Saúde"),
    ("veiculos", "Aquisição de peças e serviços para manutenção da retroescavadeira placa IZL8G65, Escavadeira Hidráulica"),
    ("manutencao_predial", "Aquisição de Insumos de Hidráulica para a FAYS"),
    ("alimentacao", "Aquisição de gêneros alimentícios para a alimentação escolar"),
    ("alimentacao", "Contratação de empresa para fornecimento de coffee break em eventos institucionais"),
    ("mobiliario", "Aquisição de cadeiras giratórias e armários de aço para a Câmara Municipal"),
    ("saude", "Aquisição de Cadeiras de Rodas Elétricas"),
    ("saude", "AQUISIÇÃO DE GLICOSÍMETRO (MONITOR DE GLICOSE) , TIRAS REAGENTES, CANETA ELETRÔNICA PARA ACUPUNTURA E SERINGA PARA INSULINA, CONFORME TERMO DE REFERÊNCIA."),
    ("consultoria", "Contratação de consultoria especializada para elaboração do plano municipal de saneamento"),
    ("consultoria", "Contratação de curso de capacitação em licitações para servidores"),
    ("comunicacao", "Contratação de agência de publicidade para campanhas institucionais"),
    ("grafica", "Contratação de serviços gráficos para confecção de banners, folders e cartazes"),
    ("uniformes", "Aquisição de uniformes e EPIs para os servidores da limpeza urbana"),
    ("mobiliario", "aquisição de móveis planejados e confeccionados sob medida, destinados ao atendimento das demandas"),
    ("mobiliario", "Aquisição de estações de trabalho, conforme especificações e condições contidas no Termo de Referência"),
    ("-", "Alienação de Bens Móveis Inservíveis do Município de Garopaba/SC."),
    ("-", "II LEILAO DE BENS MOVEIS INSERVIVEIS PERTENCENTES A PREFEITURA MUNICIPAL DE IBITURUNA"),
    ("-", "Alienação de veículo automotor pertencente ao patrimônio do Consórcio Intermunicipal de Saúde"),
    ("-", "Contratação de Seguro Predial e Patrimonial para os prédios Histórico e Anexo da Câmara Municipal de Batatais, bem como para o conteúdo (móveis e equipamentos)"),
    ("!consultoria", "A aquisição em questão – materiais de cozinha - utensílios de cozinha listados e sua constante necessidade quando da realização de eventos como: reuniões, recepção de autoridades, palestras e outros"),
    ("grafica", "AQUISIÇÃO DE PLAQUETAS DE IDENTIFICAÇÃO PATRIMONIAL PARA UTILIZAÇÃO NOS BENS MÓVEIS E DEMAIS BENS"),
    ("-", "CONTRATAÇÃO DE SESSÕES DE OXIGENOTERAPIA EM CAMARA HIPERBARICA"),
    ("-", "Contratação de serviço de engenharia de empresa para emissão de laudo de avaliação de custo de locação"),
    ("-", "Contratação de empresa seguradora para cobertura total de veículos, conforme tabela FIPE disponível no site"),
    ("-", "Contratação de hospedagem e alimentação para servidores em viagem"),
];

#[test]
fn other_sectors_are_classified() {
    let wrong: Vec<String> = OTHER_SECTORS
        .iter()
        .filter_map(|(expected, object)| {
            let c = classify(object);
            let got = c.sector.map(Sector::slug).unwrap_or("-");
            let ok = match expected.strip_prefix('!') { Some(no) => got != no, None => got == *expected };
            (!ok).then(|| format!("esperado {expected}, obtido {got} {:?}: {object}", c.signals))
        })
        .collect();
    assert!(wrong.is_empty(), "{} errados:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn real_tenders_are_classified_by_sector() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|(expected, object)| {
            let c = classify(object);
            let got = code(c.sector);
            (!accepts(expected, got)).then(|| format!("esperado {expected}, obtido {got} {:?}: {object}", c.signals))
        })
        .collect();
    assert!(wrong.is_empty(), "{} de {} errados:\n{}", wrong.len(), CASES.len(), wrong.join("\n"));
}

/// Do PNCP e do Compras.gov.br em 01/10/2026, revisados à mão.
const LIVE_CASES: &[(&str, &str)] = &[
    ("L", "Contratação de Licença de Software Autodesk® Autocad LT-Single User 3 Year Subscription Renewal WIN/MAC, licença de 36 meses"),
    ("L", "Contratação de solução de inteligência artificial do tipo modelo de linguagem generativa (ChatGPT ou equivalente), mediante a aquisição de 8 (oito) licenças anuais"),
    ("L", "Contratação de Serviço de Subscrição de Licenças ADOBE Creative Cloud VIP Teams, Governamental All Apps"),
    ("L", "Contratação de Serviços de upgrade de subscrição de licenças Jira Software Cloud Premium, Confluence Cloud Premium"),
    ("L", "Aquisição de Licenciamento de software de controle de ponto eletrônico Secullum Ponto Offline e pacote de serviços de suporte técnico remoto"),
    ("L", "Aquisição de 02 (duas) licenças de uso do software de edição de vídeo CapCut Pro, pelo período de 12 (doze) meses."),
    ("L", "Contratação de empresa especializada para a cessão de direito de uso / assinatura anual de 10 (dez) licenças do software SketchUp Pro, incluindo serviços de suporte técnico"),
    ("L", "Licença corporativa individual de solução de Inteligência Artificial Generativa (IA Generativa). Sendo 05 (cinco) licenças/mês, pelo período de 12 meses."),
    ("S", "CONTRATAÇÃO DE EMPRESA ESPECIALIZADA PARA LOCAÇÃO DE SOFTWARE DE SISTEMA LEGISLATIVO E ADMINISTRATIVO INTEGRADO, EM PLATAFORMA WEB, DESTINADO À CÂMARA"),
    ("S", "Prestação de serviços de informática, fornecimento de licença de uso SaaS, instalação, migração de dados, treinamento, suporte técnico"),
    ("C", "Contratação EMERGENCIAL de serviço de acesso à internet com fornecimento de 1 (um) Link dedicado, na velocidade mínima de 200 Mbps"),
    ("C", "SERVIÇOS DE COMUNICAÇÃO DE DADOS, link de internet dedicado e com redundância."),
    ("H", "TABLET; TELA 13 POLEGADAS; RESOLUCAO 3540 X 2190 (3.5K); TOUCH SCREEN SIM; PROCESSADOR OCTA CORE; CONECTIVIDADE WI-FI E BLUETOOTH"),
    ("H", "Aquisição de 15 nobreaks com potência nominal de 600VA"),
    ("S", "MUSEU DA UFPA - Manutenção de redes sociais, Manutenção do site oficial do MUFPA e Criação e edição"),
    ("S", "prestação de serviços de desenvolvimento, implantação, migração e integração de dados, Portal da Transparência e atendimento à Legislação, hospedagem e infraestrutura"),
    ("S", "Contratação de serviços especializados na modalidade SaaS, compreendendo uma Solução de Plataforma Única e Integrada de Negócios"),
    ("N", "Aquisição de Materiais de Limpeza."),
    ("N", "Aquisição de Cateteres Oxigenoterapia e Outros. ( PROCESSO: 25410.021189/2025-30 )"),
    ("N", "Contratação de empresa seguradora para cobertura total de veículos, conforme tabela FIPE disponível no site"),
    ("N", "SINALIZAÇÃO VIÁRIA - contratação de empresa especializada em sinalização viária horizontal, com controle por sistema informatizado"),
    ("N", "Contratação de serviço de mensageria (motoboy) para entrega de documentos"),
    ("N", "Mesa de Tênis de Mesa (Ping Pong) / Mesa oficial dobrável com rodízios"),
];

#[test]
fn live_tenders_are_classified_by_sector() {
    let wrong: Vec<String> = LIVE_CASES
        .iter()
        .filter_map(|(expected, object)| {
            let c = classify(object);
            let got = code(c.sector);
            (!accepts(expected, got)).then(|| format!("esperado {expected}, obtido {got} {:?}: {object}", c.signals))
        })
        .collect();
    assert!(wrong.is_empty(), "{} errados:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_two_reported_false_positives_are_not_software() {
    assert_eq!(classify("CONTRATAÇÃO DE SESSÕES DE OXIGENOTERAPIA EM CAMARA HIPERBARICA").sector, None);
    assert_eq!(classify("Aquisição de Suprimentos de Informatica").sector, Some(Sector::Hardware));
}

#[test]
fn more_software_tenders() {
    for object in [
        "Contratação de empresa para desenvolvimento de aplicativo móvel para agendamento de consultas",
        "Criação e manutenção do site institucional da Câmara Municipal",
        "Contratação de empresa especializada em desenvolvimento de portal da transparência",
        "Licença de uso de sistema de gestão escolar com implantação, migração de dados e treinamento",
        "Contratação de plataforma web de ouvidoria com integração via API ao sistema existente",
    ] {
        assert_eq!(classify(object).sector, Some(Sector::Software), "{object}");
    }
}

#[test]
fn more_non_software_tenders() {
    for object in [
        "Manutenção preventiva e corretiva de sistema de ar condicionado",
        "Contratação de hospedagem e alimentação para servidores em viagem",
        "Licenciamento anual de veículos da frota municipal",
        "Aquisição de plataforma elevatória para acessibilidade",
        "Serviço de terapia ocupacional e fisioterapia domiciliar",
        "Contratação de agente de integração para programa de estágio",
    ] {
        assert_ne!(classify(object).sector, Some(Sector::Software), "{object}");
    }
}
