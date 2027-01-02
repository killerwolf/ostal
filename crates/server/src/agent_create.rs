//! La création d'un agent d'IA : **les mêmes limites et les mêmes refus** pour la route de l'app
//! web (`POST /api/agents`) et pour la fenêtre d'Ostal Server (Réglages › Agents IA). Une seule
//! validation, ici : l'une et l'autre appellent [`plan`], puis [`commit`].
//!
//! Chaque droit demandé doit être un droit du compte lui-même (on ne donne pas à un agent ce qu'on
//! n'a pas). Les appareils permis existent, sont des prises, des lampes ou des volets, et ne sont
//! pas dans la liste « jamais ». Les refus sont des phrases françaises sans secret. Le jeton n'est
//! ni écrit ni journalisé ici : il n'est rendu qu'à l'appelant de [`commit`].

use std::path::Path;

use protocol::wire::Snapshot;

use crate::audit::{Action, Entry, Who};
use crate::rights::{Capability, Rights};
use crate::security::agent_tokens::{
    self, AgentInfo, AgentStore, Scope, DEFAULT_DAYS, MAX_DAYS, MAX_DEVICES_PER_AGENT,
};

/// Le libellé d'un agent : 48 caractères, comme celui d'un jeton de raccourci (le fichier garde au
/// plus ces 48 : plus long, il serait coupé en silence, donc on le refuse).
pub const MAX_LABEL: usize = 48;

/// La durée proposée par défaut, en jours.
pub const DEFAULT: u32 = DEFAULT_DAYS;

/// Les durées proposées (jours) : 7, 30, 90, 180 jours et 1 an.
pub const DURATIONS: [u32; 5] = [7, 30, 90, 180, 365];

/// Ce que demande la personne.
#[derive(Debug, Clone)]
pub struct Request {
    pub label: String,
    pub days: u32,
    /// Les droits cochés (« lecture » est toujours donnée).
    pub scopes: Vec<Scope>,
    /// Les appareils permis (identifiants décimaux), avec le droit « commandes » seulement.
    pub devices: Vec<String>,
}

/// Pourquoi une création est refusée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// La demande est incorrecte (400).
    BadRequest,
    /// Le compte n'a pas ce droit, ou le serveur n'est pas prêt (403).
    Forbidden,
    /// Une panne qui ne se détaille pas (500).
    Internal,
}

/// Un refus : une phrase française, jamais de secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: Kind,
    pub text: String,
}

fn bad(text: impl Into<String>) -> Refusal {
    Refusal {
        kind: Kind::BadRequest,
        text: text.into(),
    }
}

fn forbidden(text: impl Into<String>) -> Refusal {
    Refusal {
        kind: Kind::Forbidden,
        text: text.into(),
    }
}

/// Une demande vérifiée, prête à s'écrire.
#[derive(Debug, Clone)]
pub struct Plan {
    label: String,
    days: u32,
    scopes: Vec<Scope>,
    devices: Vec<u64>,
}

/// Les appareils qu'un agent pourrait commander (prises, lampes, volets), d'après l'état de la maison.
pub fn commandable_ids(snapshot: &Snapshot) -> Vec<u64> {
    snapshot
        .devices
        .iter()
        .filter(|v| v.device.caps.on_off || v.device.caps.cover)
        .map(|v| v.device.node_id)
        .collect()
}

/// Vérifie une demande pour ce compte : durée, nom, droits du compte, appareils, listes de
/// l'interrupteur. N'écrit rien.
pub fn plan(
    request: &Request,
    user_id: &str,
    rights: &Rights,
    commandable: &[u64],
    store: &AgentStore,
) -> Result<Plan, Refusal> {
    let label = request.label.trim();
    if label.is_empty() || label.chars().count() > MAX_LABEL {
        return Err(bad(format!(
            "donnez un nom de {MAX_LABEL} caractères au plus à cet agent"
        )));
    }
    if request.days == 0 || request.days > MAX_DAYS {
        return Err(bad(format!("la durée va de 1 à {MAX_DAYS} jours")));
    }
    let scopes =
        agent_tokens::normalize_scopes(&request.scopes).map_err(|_| bad("droit inconnu"))?;
    // Le compte ne donne que ce qu'il a lui-même.
    let can = |c| rights.can(user_id, c);
    if !can(Capability::UseAgents) {
        return Err(forbidden(
            "les agents d'IA sont réservés aux administrateurs de la maison",
        ));
    }
    if scopes.contains(&Scope::Control) && !can(Capability::ControlDevices) {
        return Err(forbidden(
            "ce compte n'a pas le droit de commander la maison",
        ));
    }
    if scopes.contains(&Scope::Mode) && !can(Capability::ChangeMode) {
        return Err(forbidden("ce compte n'a pas le droit de changer le mode"));
    }
    if !can(Capability::View) {
        return Err(forbidden("ce compte n'a pas le droit de voir la maison"));
    }
    // Les appareils : identifiants canoniques, existants, prises, lampes ou volets.
    let mut devices: Vec<u64> = Vec::new();
    for text in &request.devices {
        let id =
            protocol::wire::parse_id(text).map_err(|_| bad("identifiant d'appareil invalide"))?;
        if !devices.contains(&id) {
            devices.push(id);
        }
    }
    if scopes.contains(&Scope::Control) {
        if devices.is_empty() {
            return Err(bad(
                "choisissez au moins un appareil que cet agent peut commander",
            ));
        }
    } else if !devices.is_empty() {
        return Err(bad(
            "des appareils permis n'ont de sens qu'avec le droit de commander",
        ));
    }
    if devices.len() > MAX_DEVICES_PER_AGENT {
        return Err(bad(format!(
            "{MAX_DEVICES_PER_AGENT} appareils permis au plus par agent"
        )));
    }
    // Le droit de commander n'est donné qu'une fois les listes « jamais » et « sensibles » choisies
    // dans Ostal Server (elles peuvent rester vides seulement si aucun appareil ne se commande).
    if scopes.contains(&Scope::Control) {
        let (never, sensitive) = store.lists();
        if never.is_empty() && sensitive.is_empty() && !commandable.is_empty() {
            return Err(forbidden(
                "Ostal Server n'a pas encore classé les appareils : demandez à la personne qui gère le serveur de régler les listes « jamais » et « sensibles » (Réglages › Agents IA)",
            ));
        }
    }
    for id in &devices {
        if !commandable.contains(id) {
            return Err(bad(
                "un des appareils n'existe pas ou ne se commande pas (prises, lampes et volets seulement)",
            ));
        }
        if store.never_commanded(*id) {
            return Err(bad(
                "un des appareils est dans la liste « jamais par un agent » d'Ostal Server",
            ));
        }
    }
    Ok(Plan {
        label: label.to_string(),
        days: request.days,
        scopes,
        devices,
    })
}

/// Écrit l'agent dans `agents.json` (`dir` : le dossier `serveur/`). Rend l'agent et son jeton en
/// clair, **cette seule fois**. Les refus du fichier (16 agents, libellé déjà pris, appareil
/// « jamais ») sont des phrases françaises sans secret ; une panne de disque ne se détaille pas.
///
/// `origin` : la session de l'app web qui le crée ; `None` depuis la fenêtre d'Ostal Server.
pub fn commit(
    dir: &Path,
    user_id: &str,
    plan: &Plan,
    origin: Option<agent_tokens::Origin<'_>>,
) -> Result<(AgentInfo, String), Refusal> {
    agent_tokens::add_from(
        dir,
        user_id,
        &plan.label,
        plan.days,
        &plan.scopes,
        &plan.devices,
        origin,
    )
    .map_err(|e| {
        let text = format!("{e:#}");
        if text == agent_tokens::ORIGIN_GONE {
            return forbidden(text);
        }
        log::warn!("agent d'IA non créé : {text}");
        if is_user_error(&text) {
            bad(text)
        } else {
            Refusal {
                kind: Kind::Internal,
                text: "le fichier des agents n'a pas pu être écrit".into(),
            }
        }
    })
}

/// La ligne du journal d'audit : le libellé de l'agent et le nom du compte, **jamais le jeton**.
pub fn audit_entry(who: &Who, agent: &AgentInfo, user_name: Option<&str>) -> Entry {
    Entry::new(Action::AgentCreated, who)
        .target(&agent.label)
        .detail(user_name.unwrap_or(""))
}

/// Les refus de `add_with` qui se disent à la personne.
fn is_user_error(text: &str) -> bool {
    text.contains("agents au plus par personne")
        || text.contains("a déjà un agent")
        || text.contains("liste « jamais")
        || text.contains("la durée va de")
        || text.contains("appareils permis")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::agent_tokens::AgentStore;

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ostal-agent-create-{tag}-{}-{}",
            std::process::id(),
            crate::events::now_unix() as u64
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn request(label: &str, scopes: &[Scope], devices: &[&str]) -> Request {
        Request {
            label: label.into(),
            days: DEFAULT,
            scopes: scopes.to_vec(),
            devices: devices.iter().map(|d| (*d).to_string()).collect(),
        }
    }

    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    fn plan_in(dir: &Path, r: &Request, rights: &Rights, devices: &[u64]) -> Result<Plan, Refusal> {
        plan(r, "u1", rights, devices, &AgentStore::open(dir))
    }

    #[test]
    fn limits_on_name_and_duration() {
        let dir = temp("limits");
        let rights = Rights::new();
        let ok = request("Claude Code", &[], &[]);
        assert!(plan_in(&dir, &ok, &rights, &[]).is_ok());
        for label in ["", "   ", &"x".repeat(MAX_LABEL + 1)] {
            let e = plan_in(&dir, &request(label, &[], &[]), &rights, &[]).unwrap_err();
            assert_eq!(e.kind, Kind::BadRequest, "{label:?}");
        }
        assert!(plan_in(
            &dir,
            &request(&"x".repeat(MAX_LABEL), &[], &[]),
            &rights,
            &[]
        )
        .is_ok());
        for days in [0, MAX_DAYS + 1] {
            let r = Request { days, ..ok.clone() };
            assert_eq!(
                plan_in(&dir, &r, &rights, &[]).unwrap_err().kind,
                Kind::BadRequest
            );
        }
        assert!(DURATIONS.iter().all(|d| *d >= 1 && *d <= MAX_DAYS));
        assert!(DURATIONS.contains(&DEFAULT));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_account_only_gives_the_rights_it_has() {
        let dir = temp("rights");
        agent_tokens::set_lists(&dir, &[], &[9]).unwrap();
        let rights = Rights::new();
        rights.deny(Capability::ControlDevices);
        let control = request("A", &[Scope::Control], &["1"]);
        let e = plan_in(&dir, &control, &rights, &[1]).unwrap_err();
        assert_eq!(e.kind, Kind::Forbidden);
        rights.allow_all();
        rights.deny(Capability::ChangeMode);
        let e = plan_in(&dir, &request("B", &[Scope::Mode], &[]), &rights, &[1]).unwrap_err();
        assert_eq!(e.kind, Kind::Forbidden);
        // « mode » suppose « occupation » ; « lecture » est toujours donnée.
        rights.allow_all();
        let p = plan_in(&dir, &request("B", &[Scope::Mode], &[]), &rights, &[1]).unwrap();
        assert_eq!(p.scopes, vec![Scope::Read, Scope::Occupation, Scope::Mode]);
        rights.deny(Capability::View);
        assert_eq!(
            plan_in(&dir, &request("C", &[], &[]), &rights, &[])
                .unwrap_err()
                .kind,
            Kind::Forbidden
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn devices_are_checked_against_the_house_the_lists_and_the_limit() {
        let dir = temp("devices");
        let rights = Rights::new();
        let known: Vec<u64> = (1..=30).collect();
        // Les listes ne sont pas encore classées : pas de droit de commander.
        let control = |devices: &[&str]| request("A", &[Scope::Control], devices);
        let e = plan_in(&dir, &control(&["1"]), &rights, &known).unwrap_err();
        assert_eq!(e.kind, Kind::Forbidden);
        agent_tokens::set_lists(&dir, &[2], &[3]).unwrap();
        assert!(plan_in(&dir, &control(&["1", "3", "1"]), &rights, &known).is_ok());
        // Aucun appareil, un appareil inconnu, un identifiant illisible, un appareil « jamais ».
        for devices in [&[][..], &["99"][..], &["x"][..], &["2"][..]] {
            let e = plan_in(&dir, &control(devices), &rights, &known).unwrap_err();
            assert_eq!(e.kind, Kind::BadRequest, "{devices:?}");
        }
        // Des appareils sans le droit de commander n'ont pas de sens.
        let e = plan_in(&dir, &request("B", &[], &["1"]), &rights, &known).unwrap_err();
        assert_eq!(e.kind, Kind::BadRequest);
        // Vingt appareils au plus.
        let many = |n: usize| -> Vec<String> {
            (1..=n as u64)
                .filter(|i| *i != 2)
                .map(|i| i.to_string())
                .collect()
        };
        let twenty: Vec<String> = many(21);
        assert_eq!(twenty.len(), MAX_DEVICES_PER_AGENT);
        assert!(plan_in(&dir, &control(&refs(&twenty)), &rights, &known).is_ok());
        let twenty_one = many(22);
        assert_eq!(twenty_one.len(), MAX_DEVICES_PER_AGENT + 1);
        assert_eq!(
            plan_in(&dir, &control(&refs(&twenty_one)), &rights, &known)
                .unwrap_err()
                .kind,
            Kind::BadRequest
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_refuses_a_duplicate_name_and_a_seventeenth_agent_and_the_token_goes_nowhere_else() {
        let dir = temp("commit");
        let rights = Rights::new();
        let plan = plan_in(&dir, &request("Claude Code", &[], &[]), &rights, &[]).unwrap();
        let (agent, token) = commit(&dir, "u1", &plan, None).unwrap();
        assert!(token.starts_with(agent_tokens::PREFIX));
        // Le même nom, la même personne : refusé en français.
        let e = commit(&dir, "u1", &plan, None).unwrap_err();
        assert_eq!(e.kind, Kind::BadRequest);
        assert!(!e.text.contains(&token));
        for i in 1..MAX_PER_USER_FOR_TEST {
            let p = plan_in(&dir, &request(&format!("A{i}"), &[], &[]), &rights, &[]).unwrap();
            commit(&dir, "u1", &p, None).unwrap();
        }
        let p = plan_in(&dir, &request("Une de trop", &[], &[]), &rights, &[]).unwrap();
        let e = commit(&dir, "u1", &p, None).unwrap_err();
        assert!(e.text.contains("agents au plus"), "{}", e.text);
        // Le journal : le nom de l'agent et du compte, jamais le jeton.
        let who = Who::server_app();
        let entry = audit_entry(&who, &agent, Some("Alex"));
        let text = format!("{entry:?}");
        assert!(!text.contains(&token), "{text}");
        assert!(text.contains("Claude Code") && text.contains("Alex"));
        // Le fichier ne garde que l'empreinte.
        let file = std::fs::read_to_string(dir.join(agent_tokens::FILE)).unwrap();
        assert!(!file.contains(&token));
        let _ = std::fs::remove_dir_all(dir);
    }

    const MAX_PER_USER_FOR_TEST: usize = agent_tokens::MAX_PER_USER;
}
