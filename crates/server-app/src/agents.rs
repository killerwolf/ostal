//! Réglages › Agents IA : l'interrupteur général, la liste de tous les agents, « Tout couper » et
//! les listes « jamais par un agent » et « sensible ». Tout ce qui se décide sans interface, pour
//! que ce soit testable ; le dessin est dans `agents_ui.rs`.
//!
//! Tout vit dans `serveur/agents.json` (voir `ostal_server::security::agent_tokens`). La fenêtre
//! tourne **dans le même processus** que le serveur : elle écrit le fichier par les mêmes fonctions
//! que la ligne de commande et que l'app web, et le serveur le relit dès qu'il change (interrupteur
//! et révocations prennent effet à la requête suivante). Chaque geste écrit une ligne au journal
//! d'audit, au nom de la fenêtre (« Ostal Server »).
//!
//! **La création d'un agent** (formulaire, jeton montré une seule fois, lignes de branchement) se
//! fait ici aussi : la validation est celle de la route de l'app web (`ostal_server::agent_create`),
//! sans copie. Le jeton n'existe qu'entre sa création et la fermeture de la feuille : il n'est ni
//! écrit (le fichier ne garde que son empreinte), ni journalisé, ni dans un message d'erreur.
//!
//! **Ce qui ne se fait que d'ici** (ou en ligne de commande, c'est-à-dire devant le Mac du serveur) :
//! l'interrupteur général, « Tout couper » et les deux listes. L'app web montre l'interrupteur,
//! mais ne le change pas.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ostal_server::agent_create;
use ostal_server::audit::{Action, AuditLog, Entry, Who};
use ostal_server::confirmations::Confirmations;
use ostal_server::hub::Hub;
use ostal_server::persistence::SERVER_DIR;
use ostal_server::rights::Rights;
use ostal_server::security::account::{Role, User};
use ostal_server::security::agent_tokens::{self, AgentInfo, AgentStore, Scope};

/// Le dossier `serveur/` d'un dossier de données.
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(SERVER_DIR)
}

/// Ce que dit la page sur l'agent qui tourne sur ce Mac : la limite que Ostal ne peut pas lever.
pub const SAME_MAC_WARNING: &str = "Prévoyez l'agent sur un autre ordinateur. Un agent qui a un terminal sur ce Mac peut lancer « ostal-server », lire le dossier des données ou se créer un accès : Ostal ne peut pas l'en empêcher. Sinon, refusez-lui ces commandes et ce dossier dans ses propres règles.";

/// L'avertissement sur ce qui part chez le fournisseur de l'agent.
pub const PROVIDER_WARNING: &str = "Un agent d'IA envoie ce qu'il lit (appareils, pièces, historique, présence si vous l'avez permise) à son fournisseur, par exemple Anthropic pour Claude Code. N'autorisez que ce que vous acceptez de lui confier.";

/// L'interrupteur général : la phrase qui dit ce qu'il fait.
pub fn switch_text(enabled: bool) -> &'static str {
    if enabled {
        "Actif : un agent qui a un accès valide peut se connecter à ce serveur (local ou Tailscale, jamais en accès public)."
    } else {
        "Inactif : aucun agent ne peut se connecter, le serveur répond comme si cette fonction n'existait pas."
    }
}

// ---------------------------------------------------------------------------------------------
// Les propositions par défaut (décisions du 24/11/2026, point 7)
// ---------------------------------------------------------------------------------------------

/// Les noms sans majuscules ni accents, pour les comparer.
pub fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

/// Les mots d'un nom, sans accents ni majuscules.
fn words(name: &str) -> Vec<String> {
    plain(name).split_whitespace().map(str::to_string).collect()
}

/// « Jamais par un agent » : un congélateur, la box, la prise du Mac serveur.
pub fn suggests_never(name: &str) -> bool {
    let w = words(name);
    w.iter().any(|x| {
        x.starts_with("congel")
            || matches!(
                x.as_str(),
                "freezer" | "box" | "livebox" | "bbox" | "freebox" | "mac" | "serveur" | "ostal"
            )
    })
}

/// « Sensible » : la porte de garage, la baie vitrée.
pub fn suggests_sensitive(name: &str) -> bool {
    let w = words(name);
    w.iter().any(|x| matches!(x.as_str(), "garage" | "baie"))
}

/// Les listes proposées pour ces appareils (identifiant, nom), d'après leurs **noms** : des
/// propositions à cocher, jamais écrites toutes seules. « Jamais » l'emporte sur « sensible ».
/// Sans appareil du bon nom, les listes restent vides.
pub fn suggestion(devices: &[(u64, String)]) -> (Vec<u64>, Vec<u64>) {
    let never: Vec<u64> = devices
        .iter()
        .filter(|(_, n)| suggests_never(n))
        .map(|(id, _)| *id)
        .collect();
    let sensitive = devices
        .iter()
        .filter(|(id, n)| suggests_sensitive(n) && !never.contains(id))
        .map(|(id, _)| *id)
        .collect();
    (never, sensitive)
}

/// Les appareils qu'un agent pourrait commander (prises, lampes, volets) : (identifiant, nom),
/// par nom.
pub fn controllable(hub: &Hub) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = hub
        .current_snapshot()
        .devices
        .iter()
        .filter(|v| v.device.caps.on_off || v.device.caps.cover)
        .map(|v| (v.device.node_id, v.device.name.clone()))
        .collect();
    out.sort_by(|a, b| plain(&a.1).cmp(&plain(&b.1)).then(a.0.cmp(&b.0)));
    out
}

// ---------------------------------------------------------------------------------------------
// La liste des agents
// ---------------------------------------------------------------------------------------------

/// Une ligne de la liste : tout est déjà en phrases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub label: String,
    /// La personne à qui l'agent appartient.
    pub owner: String,
    /// « Lecture, Commandes ».
    pub rights: String,
    /// Les appareils permis, par nom (« 2 appareils : Frigo, Volet du salon ») ; vide sans droit de
    /// commander.
    pub devices: String,
    pub last_use: String,
    pub expires: String,
    pub expired: bool,
}

/// Les droits d'un agent en quelques mots.
pub fn rights_text(scopes: &[Scope]) -> String {
    let word = |s: &Scope| match s {
        Scope::Read => Some("Lecture"),
        Scope::Occupation => Some("Présence et mode"),
        Scope::Control => Some("Commandes"),
        Scope::Mode => Some("Changer le mode"),
        Scope::Unknown => None,
    };
    scopes
        .iter()
        .filter_map(word)
        .collect::<Vec<_>>()
        .join(", ")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n > 1 { many } else { one })
}

/// « Expire dans 29 jours », « Expire aujourd'hui ou demain », « Expiré ».
pub fn expiry_text(expires: f64, now: f64) -> String {
    let left = expires - now;
    if left <= 0.0 {
        return "Expiré".into();
    }
    let days = (left / 86_400.0).ceil() as u64;
    if days <= 1 {
        "Expire aujourd'hui ou demain".into()
    } else {
        format!("Expire dans {days} jours")
    }
}

/// Le dernier appel et les appels du jour, **depuis le démarrage du serveur** : on le dit, pour ne
/// pas faire croire qu'un agent muet n'a jamais servi.
pub fn usage_text(usage: Option<agent_tokens::Usage>, now: f64) -> String {
    let Some(u) = usage else {
        return "Pas encore utilisé depuis le démarrage".into();
    };
    let ago = (now - u.last).max(0.0) as u64;
    let when = match ago {
        0..=89 => "à l'instant".to_string(),
        90..=3599 => format!("il y a {} min", (ago + 30) / 60),
        3600..=86_399 => format!("il y a {} h", (ago + 1800) / 3600),
        _ => format!("il y a {} j", (ago + 43_200) / 86_400),
    };
    format!(
        "Dernière utilisation {when}, {} aujourd'hui",
        plural(u.today as usize, "utilisation", "utilisations")
    )
}

/// Les lignes de tous les agents, le plus récent d'abord. `owners` : (identifiant de compte, nom
/// affiché) ; `names` : les appareils (identifiant, nom).
pub fn rows(
    store: &AgentStore,
    owners: &[(String, String)],
    names: &[(u64, String)],
    now: f64,
) -> Vec<Row> {
    store
        .all_agents()
        .iter()
        .map(|a| row(a, store, owners, names, now))
        .collect()
}

fn row(
    agent: &AgentInfo,
    store: &AgentStore,
    owners: &[(String, String)],
    names: &[(u64, String)],
    now: f64,
) -> Row {
    let owner = owners
        .iter()
        .find(|(id, _)| *id == agent.user_id)
        .map_or_else(|| "Compte supprimé".to_string(), |(_, n)| n.clone());
    let devices = if agent.has(Scope::Control) {
        let list: Vec<String> = agent
            .devices
            .iter()
            .map(|text| {
                text.parse::<u64>()
                    .ok()
                    .and_then(|id| names.iter().find(|(i, _)| *i == id))
                    .map_or_else(|| "appareil retiré".to_string(), |(_, n)| n.clone())
            })
            .collect();
        if list.is_empty() {
            "Aucun appareil permis".to_string()
        } else {
            format!(
                "{} : {}",
                plural(list.len(), "appareil", "appareils"),
                list.join(", ")
            )
        }
    } else {
        String::new()
    };
    Row {
        id: agent.id.clone(),
        label: agent.label.clone(),
        owner,
        rights: rights_text(&agent.scopes),
        devices,
        last_use: usage_text(store.usage(&agent.id), now),
        expires: expiry_text(agent.expires, now),
        expired: agent.is_expired(),
    }
}

// ---------------------------------------------------------------------------------------------
// Les gestes (chacun écrit une ligne au journal, au nom de la fenêtre)
// ---------------------------------------------------------------------------------------------

fn record(data_dir: &Path, entry: Entry) {
    AuditLog::open(&dir(data_dir)).record(entry);
}

fn failed(what: &str, e: &anyhow::Error) -> String {
    log::warn!("agents d'IA : {what} : {e:#}");
    format!("{what} : le fichier des agents n'a pas pu être écrit.")
}

/// Allume ou éteint l'interrupteur général. Rend `true` si l'état a changé. En éteignant, les
/// demandes en attente ou autorisées sans avoir servi sont oubliées : rallumer l'interrupteur dans
/// les cinq minutes ne doit pas les rendre utilisables.
pub fn set_switch(
    data_dir: &Path,
    enabled: bool,
    confirmations: Option<&Confirmations>,
) -> Result<bool, String> {
    let changed = agent_tokens::set_enabled(&dir(data_dir), enabled)
        .map_err(|e| failed("Interrupteur", &e))?;
    if !enabled {
        if let Some(c) = confirmations {
            c.clear();
        }
    }
    if changed {
        record(
            data_dir,
            Entry::new(Action::AgentSwitch, &Who::server_app()).detail(if enabled {
                "on"
            } else {
                "off"
            }),
        );
    }
    Ok(changed)
}

/// Révoque un agent (tous les agents sont montrés ici, quelle que soit la personne).
pub fn revoke(data_dir: &Path, agent_id: &str) -> Result<Option<AgentInfo>, String> {
    let gone = agent_tokens::revoke_id(&dir(data_dir), agent_id)
        .map_err(|e| failed("Retrait de l'accès", &e))?;
    if let Some(a) = &gone {
        record(
            data_dir,
            Entry::new(Action::AgentRevoked, &Who::server_app()).target(&a.label),
        );
    }
    Ok(gone)
}

/// « Tout couper » : l'interrupteur s'éteint, **tous** les agents sont révoqués (une seule
/// écriture) et les demandes en attente ou autorisées sans avoir servi sont oubliées. Les listes
/// restent. Rend le nombre d'agents révoqués.
pub fn cut_all(data_dir: &Path, confirmations: Option<&Confirmations>) -> Result<usize, String> {
    let was_on = agent_tokens::list(&dir(data_dir))
        .map(|(on, _)| on)
        .unwrap_or(false);
    let gone = agent_tokens::cut_all(&dir(data_dir)).map_err(|e| failed("Coupure", &e))?;
    if let Some(c) = confirmations {
        c.clear();
    }
    let who = Who::server_app();
    if was_on {
        record(
            data_dir,
            Entry::new(Action::AgentSwitch, &who).detail("off"),
        );
    }
    for agent in &gone {
        record(
            data_dir,
            Entry::new(Action::AgentRevoked, &who).target(&agent.label),
        );
    }
    Ok(gone.len())
}

/// Écrit les deux listes. « Jamais » l'emporte sur « sensible » (un appareil des deux n'est que
/// « jamais »). Rend `true` si le fichier a changé.
pub fn save_lists(data_dir: &Path, never: &[u64], sensitive: &[u64]) -> Result<bool, String> {
    let changed = agent_tokens::set_lists(&dir(data_dir), never, sensitive)
        .map_err(|e| failed("Listes", &e))?;
    if changed {
        let unique = |ids: &[u64]| ids.iter().collect::<HashSet<_>>().len();
        let n = unique(never);
        let m = sensitive
            .iter()
            .filter(|id| !never.contains(id))
            .collect::<HashSet<_>>()
            .len();
        record(
            data_dir,
            Entry::new(Action::AgentLists, &Who::server_app()).detail(format!("{n}:{m}")),
        );
    }
    Ok(changed)
}

// ---------------------------------------------------------------------------------------------
// Créer un agent
// ---------------------------------------------------------------------------------------------

/// Les durées proposées (jours) et leur libellé.
pub fn duration_label(days: u32) -> String {
    match days {
        365 => "1 an".into(),
        d => format!("{d} jours"),
    }
}

/// Le formulaire « Créer un agent ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgent {
    /// L'identifiant du compte à qui l'agent appartiendra.
    pub user_id: String,
    pub label: String,
    pub days: u32,
    pub occupation: bool,
    pub control: bool,
    pub mode: bool,
    pub devices: BTreeSet<u64>,
}

impl NewAgent {
    /// Un formulaire vide ; le compte est présélectionné s'il n'y en a qu'un.
    pub fn new(active: &[(String, String)]) -> Self {
        NewAgent {
            user_id: match active {
                [(id, _)] => id.clone(),
                _ => String::new(),
            },
            label: String::new(),
            days: agent_create::DEFAULT,
            occupation: false,
            control: false,
            mode: false,
            devices: BTreeSet::new(),
        }
    }

    /// Ce que le serveur validera : « lecture » toujours, « mode » suppose « occupation ».
    pub fn request(&self) -> agent_create::Request {
        let mut scopes = vec![Scope::Read];
        if self.occupation || self.mode {
            scopes.push(Scope::Occupation);
        }
        if self.control {
            scopes.push(Scope::Control);
        }
        if self.mode {
            scopes.push(Scope::Mode);
        }
        agent_create::Request {
            label: self.label.clone(),
            days: self.days,
            scopes,
            devices: if self.control {
                self.devices.iter().map(u64::to_string).collect()
            } else {
                Vec::new()
            },
        }
    }

    /// Le bouton « Créer » est possible : un compte, un nom, et au moins un appareil si l'agent
    /// commande. Les autres refus viennent du serveur, en toutes lettres.
    pub fn ready(&self) -> bool {
        !self.user_id.is_empty()
            && !self.label.trim().is_empty()
            && (!self.control || !self.devices.is_empty())
    }
}

/// Un appareil qu'on peut permettre à un agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceChoice {
    pub id: u64,
    pub name: String,
    /// Chaque commande attend l'accord d'une personne.
    pub sensitive: bool,
}

/// Les appareils à cocher : ceux de la liste « jamais » n'y sont pas, ceux de la liste
/// « sensible » le disent. Le second nombre : combien sont cachés parce qu'interdits.
pub fn device_choices(
    devices: &[(u64, String)],
    never: &[u64],
    sensitive: &[u64],
) -> (Vec<DeviceChoice>, usize) {
    let hidden = devices.iter().filter(|(id, _)| never.contains(id)).count();
    let shown = devices
        .iter()
        .filter(|(id, _)| !never.contains(id))
        .map(|(id, name)| DeviceChoice {
            id: *id,
            name: name.clone(),
            sensitive: sensitive.contains(id),
        })
        .collect();
    (shown, hidden)
}

/// Le jeton, le temps de l'afficher : jamais dans un `Debug`, donc jamais dans un journal ni dans
/// un message d'erreur.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// Un agent qui vient d'être créé.
#[derive(Debug, Clone)]
pub struct Created {
    pub label: String,
    pub owner: String,
    pub token: Token,
}

/// Une phrase de refus : majuscule et point.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// Crée l'agent : mêmes limites et mêmes refus que la route de l'app web (`agent_create`), un
/// compte actif seulement, une ligne au journal (le compte, jamais le jeton).
pub fn create_with(
    data_dir: &Path,
    form: &NewAgent,
    active: &[(String, String)],
    rights: &Rights,
    commandable: &[u64],
    store: &AgentStore,
) -> Result<Created, String> {
    let Some((user_id, owner)) = active.iter().find(|(id, _)| *id == form.user_id) else {
        return Err("Choisissez le compte à qui l'agent appartient.".into());
    };
    let plan = agent_create::plan(&form.request(), user_id, rights, commandable, store)
        .map_err(|r| sentence(&r.text))?;
    let (agent, token) = agent_create::commit(&dir(data_dir), user_id, &plan, None)
        .map_err(|r| sentence(&r.text))?;
    record(
        data_dir,
        agent_create::audit_entry(&Who::server_app(), &agent, Some(owner)),
    );
    Ok(Created {
        label: agent.label,
        owner: owner.clone(),
        token: Token(token),
    })
}

/// Les comptes qui peuvent avoir un agent, les administrateurs actifs : (identifiant, nom affiché).
pub fn active_owners(users: &[User]) -> Vec<(String, String)> {
    users
        .iter()
        .filter(|u| u.active && u.role == Role::Admin)
        .map(|u| (u.id.clone(), u.display_name.clone()))
        .collect()
}

/// D'où vient l'adresse proposée : de ce que le serveur sait déjà (accès à distance, adresse du
/// serveur), sans aucune connexion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// « https://hôte » ou « https://hôte:port », sans `/mcp`.
    pub origin: String,
    /// Une phrase qui dit d'où elle vient et ce qu'il faut savoir.
    pub note: String,
    /// L'adresse est un exemple à remplacer.
    pub placeholder: bool,
}

/// L'adresse du serveur MCP : celle de l'accès à distance (`https://<nom>.ts.net`, certificat
/// valide) s'il est actif ; sinon l'adresse locale du serveur (certificat d'Ostal) ; sinon un
/// exemple à remplacer.
pub fn address(remote_dns: Option<&str>, local_url: Option<&str>) -> Address {
    if let Some(dns) = remote_dns {
        return Address {
            origin: format!("https://{dns}"),
            note: "Accès à distance actif : cette adresse marche depuis vos autres ordinateurs, avec un vrai certificat.".into(),
            placeholder: false,
        };
    }
    if let Some(url) = local_url {
        return Address {
            origin: url.trim_end_matches('/').to_string(),
            note: "L'accès à distance n'est pas actif : cette adresse est celle de ce Mac, avec le certificat d'Ostal (auto-signé). Activez l'accès à distance (page Accès à distance) pour un agent sur un autre ordinateur.".into(),
            placeholder: false,
        };
    }
    Address {
        origin: "https://<adresse>".into(),
        note: "L'accès à distance n'est pas actif et le serveur ne donne pas d'adresse : remplacez <adresse> par celle où vous ouvrez l'app web.".into(),
        placeholder: true,
    }
}

/// Les lignes à copier pour brancher un client. **Aucune ne contient le jeton** : il se range dans
/// le Trousseau du Mac de l'agent (la commande le demande au clavier : il ne passe ni par
/// l'historique du shell ni par la liste des processus) et le client le lit dans une variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippets {
    pub keychain: String,
    pub claude_code: String,
    pub cursor: String,
}

pub fn snippets(origin: &str) -> Snippets {
    let url = format!("{}/mcp", origin.trim_end_matches('/'));
    let pretty = |v: serde_json::Value| serde_json::to_string_pretty(&v).unwrap_or_default();
    Snippets {
        keychain: "security add-generic-password -U -s ostal-agent -a \"$USER\" -w\nexport OSTAL_AGENT_TOKEN=\"$(security find-generic-password -s ostal-agent -w)\"".into(),
        claude_code: pretty(serde_json::json!({"mcpServers": {"ostal": {
            "type": "http", "url": url,
            "headers": {"Authorization": "Bearer ${OSTAL_AGENT_TOKEN}"}}}})),
        cursor: pretty(serde_json::json!({"mcpServers": {"ostal": {
            "url": url,
            "headers": {"Authorization": "Bearer ${env:OSTAL_AGENT_TOKEN}"}}}})),
    }
}

/// Ce que dit la feuille quand l'interrupteur général est éteint.
pub const SWITCH_OFF_ON_CREATE: &str = "L'accès des agents est inactif : cet agent sera créé, mais aucun agent ne peut se connecter tant que l'accès n'est pas actif.";

/// Ce que dit la page quand il n'y a encore aucun agent.
pub const EMPTY_PAGE: &str = "Aucun agent pour l'instant. « Créer un agent » donne à un outil d'IA (Claude Code, Cursor) un accès limité à la maison, avec un jeton affiché une seule fois.";

/// La phrase d'un geste réussi.
pub fn cut_notice(count: usize) -> String {
    match count {
        0 => "Accès des agents inactif. Il n'y avait aucun agent à retirer.".into(),
        1 => "Accès des agents inactif : 1 agent retiré.".into(),
        n => format!("Accès des agents inactif : {n} agents retirés."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ostal-agents-ui-{tag}-{}-{}",
            std::process::id(),
            ostal_server::events::now_unix() as u64
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(SERVER_DIR)).unwrap();
        dir
    }

    fn log_lines(data_dir: &Path) -> Vec<Entry> {
        AuditLog::reader(&dir(data_dir)).read(&ostal_server::audit::Filter::default())
    }

    #[test]
    fn names_are_compared_without_accents_or_capitals() {
        assert_eq!(plain("Congélateur ÉTAGE"), "congelateur etage");
        assert!(suggests_never("Congélateur du garage"));
        assert!(suggests_never("Prise du Mac serveur"));
        assert!(suggests_never("Box Internet"));
        assert!(suggests_never("FREEZER"));
        assert!(!suggests_never("Boxe du salon"));
        assert!(!suggests_never("Macaron"));
        assert!(!suggests_never("Lampe du salon"));
        assert!(suggests_sensitive("Porte de garage"));
        assert!(suggests_sensitive("Baie vitrée"));
        assert!(!suggests_sensitive("Lampe du salon"));
    }

    #[test]
    fn the_suggestion_comes_from_names_and_never_wins() {
        let devices = vec![
            (1, "Lampe du salon".to_string()),
            (2, "Congélateur du garage".to_string()),
            (3, "Porte de garage".to_string()),
            (4, "Baie vitrée".to_string()),
            (5, "Prise Box".to_string()),
        ];
        let (never, sensitive) = suggestion(&devices);
        assert_eq!(never, vec![2, 5]);
        // « Congélateur du garage » est « jamais », pas « sensible ».
        assert_eq!(sensitive, vec![3, 4]);
        // Aucun appareil du bon nom : des listes vides à remplir.
        assert_eq!(
            suggestion(&[(1, "Lampe".into()), (2, "Volet".into())]),
            (vec![], vec![])
        );
        assert_eq!(suggestion(&[]), (vec![], vec![]));
    }

    #[test]
    fn the_switch_writes_the_file_and_one_journal_line_per_change() {
        let data = temp("switch");
        assert_eq!(set_switch(&data, true, None), Ok(true));
        assert_eq!(set_switch(&data, true, None), Ok(false));
        assert!(AgentStore::open(&dir(&data)).enabled());
        assert_eq!(set_switch(&data, false, None), Ok(true));
        let lines = log_lines(&data);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines.iter().all(|l| l.action == Action::AgentSwitch));
        assert!(lines
            .iter()
            .all(|l| l.connection.as_ref().is_some_and(|c| c.kind == "server")));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn turning_the_switch_off_forgets_requests_even_if_turned_back_on() {
        use ostal_server::confirmations::Draft;
        use ostal_server::rights::Capability;
        let data = temp("switch-clears");
        let confirmations = Confirmations::default();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let ticket = confirmations
            .request_at(
                Draft {
                    agent_id: "a1".into(),
                    user_id: "u1".into(),
                    label: "Claude Code".into(),
                    who: Who::default(),
                    tool: "set_mode",
                    capability: Capability::ChangeMode,
                    fingerprint: "f".into(),
                    text: "Mettre la maison en mode Vacances.".into(),
                    details: vec![],
                    rules: vec![],
                },
                now,
            )
            .unwrap();
        assert_eq!(set_switch(&data, true, Some(&confirmations)), Ok(true));
        assert!(confirmations.status_at("a1", &ticket.id, now).is_some());
        assert_eq!(set_switch(&data, false, Some(&confirmations)), Ok(true));
        assert_eq!(set_switch(&data, true, Some(&confirmations)), Ok(true));
        assert!(confirmations.status_at("a1", &ticket.id, now).is_none());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn cut_all_turns_off_revokes_everything_forgets_requests_and_keeps_the_lists() {
        let data = temp("cut");
        let d = dir(&data);
        agent_tokens::add(&d, "u1", "Claude Code", 30).unwrap();
        agent_tokens::add(&d, "u2", "Cursor", 30).unwrap();
        agent_tokens::set_enabled(&d, true).unwrap();
        agent_tokens::set_lists(&d, &[4], &[9]).unwrap();
        let confirmations = Confirmations::default();
        assert_eq!(cut_all(&data, Some(&confirmations)), Ok(2));
        let store = AgentStore::open(&d);
        assert!(!store.enabled());
        assert!(store.all_agents().is_empty());
        assert_eq!(store.lists(), (vec![4], vec![9]));
        let lines = log_lines(&data);
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.action == Action::AgentRevoked)
                .count(),
            2
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.action == Action::AgentSwitch)
                .count(),
            1
        );
        // Une seconde fois : rien à révoquer, rien d'écrit de plus.
        assert_eq!(cut_all(&data, Some(&confirmations)), Ok(0));
        assert_eq!(log_lines(&data).len(), lines.len());
        assert_eq!(
            cut_notice(0),
            "Accès des agents inactif. Il n'y avait aucun agent à retirer."
        );
        assert_eq!(cut_notice(1), "Accès des agents inactif : 1 agent retiré.");
        assert_eq!(
            cut_notice(3),
            "Accès des agents inactif : 3 agents retirés."
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn revoking_one_agent_leaves_the_others_and_is_journaled_with_the_label() {
        let data = temp("revoke");
        let d = dir(&data);
        let (a, _) = agent_tokens::add(&d, "u1", "Claude Code", 30).unwrap();
        agent_tokens::add(&d, "u1", "Cursor", 30).unwrap();
        assert_eq!(revoke(&data, &a.id).unwrap().unwrap().label, "Claude Code");
        assert!(revoke(&data, &a.id).unwrap().is_none());
        let left = AgentStore::open(&d).all_agents();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].label, "Cursor");
        let lines = log_lines(&data);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].target.as_deref(), Some("Claude Code"));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn the_lists_are_saved_canonical_and_journaled_as_counts_never_names() {
        let data = temp("lists");
        assert_eq!(save_lists(&data, &[3, 1, 1], &[1, 2]), Ok(true));
        assert_eq!(save_lists(&data, &[1, 3], &[2]), Ok(false));
        let store = AgentStore::open(&dir(&data));
        assert_eq!(store.lists(), (vec![1, 3], vec![2]));
        let lines = log_lines(&data);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].action, Action::AgentLists);
        assert_eq!(lines[0].detail.as_deref(), Some("2:1"));
        assert!(save_lists(&data, &(0..300).collect::<Vec<u64>>(), &[]).is_err());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn rows_say_who_what_and_until_when_without_any_token() {
        let data = temp("rows");
        let d = dir(&data);
        let (agent, token) = agent_tokens::add_with(
            &d,
            "u1",
            "Claude Code",
            30,
            &[Scope::Control],
            &[10, 11, 12],
        )
        .unwrap();
        agent_tokens::add(&d, "gone", "Orphelin", 1).unwrap();
        let store = AgentStore::open(&d);
        store.check_read(&agent.id).unwrap();
        let owners = vec![("u1".to_string(), "Hamdi".to_string())];
        let names = vec![
            (10, "Frigo".to_string()),
            (11, "Volet du salon".to_string()),
        ];
        let now = ostal_server::events::now_unix();
        let all = rows(&store, &owners, &names, now);
        assert_eq!(all.len(), 2);
        let mine = all.iter().find(|r| r.label == "Claude Code").unwrap();
        assert_eq!(mine.owner, "Hamdi");
        assert_eq!(mine.rights, "Lecture, Commandes");
        assert_eq!(
            mine.devices,
            "3 appareils : Frigo, Volet du salon, appareil retiré"
        );
        assert_eq!(mine.expires, "Expire dans 30 jours");
        assert!(
            mine.last_use.contains("à l'instant")
                && mine.last_use.contains("1 utilisation aujourd'hui")
        );
        let orphan = all.iter().find(|r| r.label == "Orphelin").unwrap();
        assert_eq!(orphan.owner, "Compte supprimé");
        assert_eq!(orphan.devices, "");
        assert_eq!(orphan.last_use, "Pas encore utilisé depuis le démarrage");
        let text = format!("{all:?}");
        assert!(!text.contains(&token));
        assert_eq!(expiry_text(10.0, 10.0), "Expiré");
        assert_eq!(expiry_text(100.0, 10.0), "Expire aujourd'hui ou demain");
        assert_eq!(
            rights_text(&[Scope::Read, Scope::Unknown, Scope::Mode]),
            "Lecture, Changer le mode"
        );
        let _ = std::fs::remove_dir_all(data);
    }

    fn one_account() -> Vec<(String, String)> {
        vec![("u1".to_string(), "Hamdi".to_string())]
    }

    fn form(active: &[(String, String)]) -> NewAgent {
        NewAgent {
            label: "Claude Code".into(),
            ..NewAgent::new(active)
        }
    }

    #[test]
    fn the_account_is_preselected_only_when_there_is_one() {
        assert_eq!(NewAgent::new(&one_account()).user_id, "u1");
        let two = vec![("u1".into(), "A".into()), ("u2".into(), "B".into())];
        assert_eq!(NewAgent::new(&two).user_id, "");
        assert_eq!(NewAgent::new(&[]).user_id, "");
        let f = NewAgent::new(&one_account());
        assert_eq!(f.days, 90);
        assert!(!f.ready());
        assert!(form(&one_account()).ready());
        // Un agent qui commande sans appareil n'est pas prêt.
        assert!(!NewAgent {
            control: true,
            ..form(&one_account())
        }
        .ready());
        assert_eq!(duration_label(7), "7 jours");
        assert_eq!(duration_label(365), "1 an");
    }

    #[test]
    fn the_request_always_reads_and_mode_implies_occupation() {
        let f = form(&one_account());
        assert_eq!(f.request().scopes, vec![Scope::Read]);
        let f2 = NewAgent {
            mode: true,
            ..f.clone()
        };
        assert_eq!(
            f2.request().scopes,
            vec![Scope::Read, Scope::Occupation, Scope::Mode]
        );
        // Les appareils cochés puis « commandes » décoché : ils ne partent pas.
        let f3 = NewAgent {
            devices: [5, 3].into_iter().collect(),
            ..f
        };
        assert!(f3.request().devices.is_empty());
        let f4 = NewAgent {
            control: true,
            ..f3
        };
        assert_eq!(f4.request().devices, vec!["3", "5"]);
    }

    #[test]
    fn device_choices_hide_never_and_mark_sensitive() {
        let devices = vec![
            (1, "Lampe".to_string()),
            (2, "Congélateur".to_string()),
            (3, "Porte de garage".to_string()),
        ];
        let (shown, hidden) = device_choices(&devices, &[2], &[3]);
        assert_eq!(hidden, 1);
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|c| c.id != 2));
        assert!(!shown[0].sensitive && shown[1].sensitive);
    }

    #[test]
    fn creating_an_agent_writes_the_file_and_a_journal_line_without_the_token() {
        let data = temp("create");
        let d = dir(&data);
        agent_tokens::set_lists(&d, &[2], &[3]).unwrap();
        let store = AgentStore::open(&d);
        let rights = Rights::new();
        let active = one_account();
        let f = NewAgent {
            control: true,
            devices: [1, 3].into_iter().collect(),
            days: 30,
            ..form(&active)
        };
        let made = create_with(&data, &f, &active, &rights, &[1, 2, 3], &store).unwrap();
        assert_eq!(made.label, "Claude Code");
        assert_eq!(made.owner, "Hamdi");
        let token = made.token.expose().to_string();
        assert!(token.starts_with(agent_tokens::PREFIX));
        // Le jeton ne sort ni d'un Debug, ni du fichier, ni du journal.
        assert!(!format!("{made:?}").contains(&token));
        let file = std::fs::read_to_string(d.join(agent_tokens::FILE)).unwrap();
        assert!(!file.contains(&token));
        let lines = log_lines(&data);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].action, Action::AgentCreated);
        assert_eq!(lines[0].target.as_deref(), Some("Claude Code"));
        assert_eq!(lines[0].detail.as_deref(), Some("Hamdi"));
        assert!(lines[0]
            .connection
            .as_ref()
            .is_some_and(|c| c.kind == "server"));
        assert!(!format!("{lines:?}").contains(&token));
        let stored = AgentStore::open(&d).all_agents();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].devices, vec!["1", "3"]);
        assert_eq!(
            stored[0].expires.round() - stored[0].created.round(),
            30.0 * 86_400.0
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn refusals_are_sentences_and_write_nothing() {
        let data = temp("refuse");
        let d = dir(&data);
        let store = AgentStore::open(&d);
        let rights = Rights::new();
        let active = one_account();
        let ask =
            |f: &NewAgent, known: &[u64]| create_with(&data, f, &active, &rights, known, &store);
        // Un compte désactivé ou absent.
        let e = ask(
            &NewAgent {
                user_id: "zz".into(),
                ..form(&active)
            },
            &[],
        )
        .unwrap_err();
        assert!(e.starts_with("Choisissez le compte"), "{e}");
        // Un nom trop long, une durée hors limites.
        let long = NewAgent {
            label: "x".repeat(49),
            ..form(&active)
        };
        assert!(ask(&long, &[]).unwrap_err().ends_with('.'));
        let days = NewAgent {
            days: 400,
            ..form(&active)
        };
        assert!(ask(&days, &[]).unwrap_err().contains("la durée") || ask(&days, &[]).is_err());
        // Commander sans avoir classé les appareils.
        let control = NewAgent {
            control: true,
            devices: [1].into_iter().collect(),
            ..form(&active)
        };
        assert!(ask(&control, &[1])
            .unwrap_err()
            .contains("classé les appareils"));
        // Un compte qui n'a pas le droit de commander.
        agent_tokens::set_lists(&d, &[], &[9]).unwrap();
        rights.deny(ostal_server::rights::Capability::ControlDevices);
        assert!(ask(&control, &[1])
            .unwrap_err()
            .contains("pas le droit de commander"));
        rights.allow_all();
        assert!(AgentStore::open(&d).all_agents().is_empty());
        assert!(log_lines(&data).is_empty());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn only_active_accounts_can_own_an_agent() {
        use ostal_server::security::account::Role;
        let user = |id: &str, active| User {
            id: id.into(),
            username: id.into(),
            display_name: id.to_uppercase(),
            role: Role::Admin,
            active,
            created: 0.0,
            session_epoch: 0,
            access_epoch: 0,
        };
        let owners = active_owners(&[user("a", true), user("b", false)]);
        assert_eq!(owners, vec![("a".to_string(), "A".to_string())]);
    }

    #[test]
    fn the_address_comes_from_what_the_server_knows_and_says_so() {
        let remote = address(
            Some("maison.tail1234.ts.net"),
            Some("https://mac.local:8443/"),
        );
        assert_eq!(remote.origin, "https://maison.tail1234.ts.net");
        assert!(!remote.placeholder);
        let local = address(None, Some("https://mac.local:8443/"));
        assert_eq!(local.origin, "https://mac.local:8443");
        assert!(local.note.contains("pas actif"));
        let none = address(None, None);
        assert!(none.placeholder && none.note.contains("remplacez <adresse>"));
    }

    #[test]
    fn the_connection_lines_never_contain_the_token() {
        let s = snippets("https://maison.tail1234.ts.net/");
        assert!(s
            .claude_code
            .contains("\"url\": \"https://maison.tail1234.ts.net/mcp\""));
        assert!(s.claude_code.contains("Bearer ${OSTAL_AGENT_TOKEN}"));
        assert!(s.cursor.contains("Bearer ${env:OSTAL_AGENT_TOKEN}"));
        assert!(s.keychain.contains("security add-generic-password"));
        for text in [&s.claude_code, &s.cursor, &s.keychain] {
            assert!(!text.contains(agent_tokens::PREFIX));
        }
        assert!(serde_json::from_str::<serde_json::Value>(&s.claude_code).is_ok());
    }

    #[test]
    fn the_texts_send_people_to_ostal_server_on_the_mac() {
        assert!(EMPTY_PAGE.contains("Créer un agent"));
        assert!(SWITCH_OFF_ON_CREATE.contains("inactif"));
        for text in [EMPTY_PAGE, SWITCH_OFF_ON_CREATE] {
            assert!(!text.contains("app web") && !text.contains("Mes agents"));
        }
    }
}
