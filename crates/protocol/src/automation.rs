//! Modèle des automatisations « Quand… Si… Alors… » : règles, déclencheurs, conditions,
//! actions. Partagé entre le serveur (qui les exécute) et le client (qui les édite).
//! Le moteur d'exécution est dans le crate serveur.

use serde::{Deserialize, Serialize};

use crate::events::MeasureKind;
use crate::mode::HomeMode;
use crate::wire::DetectedClass;

/// Une adresse de webhook acceptable : http(s) seulement, sans espace ni caractère de contrôle.
/// Le serveur refuse les autres (`PUT /api/rules`) ; le client s'en sert pour ne pas envoyer
/// une règle dont l'adresse est encore à moitié saisie.
pub fn is_webhook_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnOffCommand {
    On,
    Off,
    Toggle,
}

impl OnOffCommand {
    pub const ALL: [OnOffCommand; 3] = [OnOffCommand::On, OnOffCommand::Off, OnOffCommand::Toggle];

    pub fn label(self) -> &'static str {
        match self {
            OnOffCommand::On => "Allumer",
            OnOffCommand::Off => "Éteindre",
            OnOffCommand::Toggle => "Inverser",
        }
    }

    /// Identifiant de commande du cluster On/Off (0x0006).
    pub fn command_id(self) -> u32 {
        match self {
            OnOffCommand::Off => 0x00,
            OnOffCommand::On => 0x01,
            OnOffCommand::Toggle => 0x02,
        }
    }
}

/// Commande d'un volet ou store ; `Position` : ouverture visée en % (100 = tout ouvert).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoverCommand {
    Open,
    Close,
    Stop,
    Position(u8),
}

impl CoverCommand {
    /// Une valeur par genre de commande, pour les sélecteurs de l'interface.
    pub const KINDS: [CoverCommand; 4] = [
        CoverCommand::Open,
        CoverCommand::Close,
        CoverCommand::Stop,
        CoverCommand::Position(50),
    ];

    pub fn label(self) -> String {
        match self {
            CoverCommand::Position(p) => format!("Ouvrir à {p} %"),
            other => other.kind_label().to_string(),
        }
    }

    /// Libellé du genre de commande, sans la valeur.
    pub fn kind_label(self) -> &'static str {
        match self {
            CoverCommand::Open => "Ouvrir",
            CoverCommand::Close => "Fermer",
            CoverCommand::Stop => "Arrêter",
            CoverCommand::Position(_) => "Ouvrir à…",
        }
    }

    pub fn same_kind(self, other: CoverCommand) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// Identifiant de commande du cluster Window Covering (0x0102).
    pub fn command_id(self) -> u32 {
        match self {
            CoverCommand::Open => 0x00,
            CoverCommand::Close => 0x01,
            CoverCommand::Stop => 0x02,
            CoverCommand::Position(_) => 0x05,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Trigger {
    /// Une porte ou fenêtre s'ouvre (`open = true`) ou se ferme.
    Contact { node_id: u64, open: bool },
    /// Une mesure dépasse (`above`) ou descend sous `value`, pendant au moins `for_s` secondes.
    Threshold {
        node_id: u64,
        measure: MeasureKind,
        above: bool,
        value: f64,
        #[serde(default)]
        for_s: u64,
    },
    /// Une prise ou lampe s'allume (`on = true`) ou s'éteint.
    Switch { node_id: u64, on: bool },
    /// Un appareil reste injoignable `for_s` secondes.
    Unreachable { node_id: u64, for_s: u64 },
    /// Tous les jours cochés (lundi = 0) à l'heure dite.
    Time {
        hour: u8,
        minute: u8,
        #[serde(default = "all_days")]
        days: [bool; 7],
    },
    /// Le mode de la maison devient `to` (un changement seulement : redemander le mode actuel
    /// ne déclenche rien).
    Mode { to: HomeMode },
    /// Une détection sur une caméra en Surveillance (ticket n° 18) : à la **fin** d'un passage
    /// (un passage = un événement). `camera_id` : `None` pour toutes les caméras ; `classes` vide :
    /// n'importe quelle classe. Variables : `{appareil}` = nom de la caméra, `{valeur}` = la classe.
    ///
    /// `faces` (reconnaissance des visages, `docs/reconnaissance-visages.md`) : ne garder que les
    /// passages où l'on a vu quelqu'un d'inconnu, quelqu'un de la maison, ou une personne précise.
    /// Absent : tous. Une règle avec ce filtre attend la fin du passage et le résultat de la
    /// reconnaissance, comme `{description}` attend la description.
    Detection {
        #[serde(default)]
        camera_id: Option<u64>,
        #[serde(default)]
        classes: Vec<DetectedClass>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        faces: Option<FaceFilter>,
    },
    /// Un déclencheur d'un serveur plus récent : lu sans faire échouer tout l'état complet, jamais
    /// exécuté, et refusé par la validation du serveur (`PUT /api/rules`).
    #[serde(other)]
    Unknown,
}

impl Trigger {
    /// Une détection de ces classes sur cette caméra fait-elle partir le déclencheur ?
    pub fn matches_detection(
        &self,
        camera: u64,
        seen: &[DetectedClass],
        faces: &[crate::wire::FaceMatch],
    ) -> bool {
        match self {
            Trigger::Detection {
                camera_id,
                classes,
                faces: filter,
            } => {
                camera_id.is_none_or(|c| c == camera)
                    && (classes.is_empty() || seen.iter().any(|s| classes.contains(s)))
                    && filter.as_ref().is_none_or(|f| f.matches(faces))
            }
            _ => false,
        }
    }
}

fn all_days() -> [bool; 7] {
    [true; 7]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Condition {
    /// Entre deux heures (la plage peut passer minuit : 22:00 → 07:00).
    TimeBetween {
        from: (u8, u8),
        to: (u8, u8),
    },
    Contact {
        node_id: u64,
        open: bool,
    },
    Switch {
        node_id: u64,
        on: bool,
    },
    Threshold {
        node_id: u64,
        measure: MeasureKind,
        above: bool,
        value: f64,
    },
    /// Le mode de la maison est l'un de ceux-là (au moins un ; « Absent ou Vacances »).
    Mode {
        is: Vec<HomeMode>,
    },
    /// Une condition d'un serveur plus récent (voir `Trigger::Unknown`) : jamais vraie.
    #[serde(other)]
    Unknown,
}

/// Le filtre « qui » d'un déclencheur de détection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FaceFilter {
    /// Quelqu'un d'inconnu : un visage non reconnu, **ou aucun visage exploitable** (dans le doute,
    /// la règle part).
    Unknown,
    /// Quelqu'un de la maison : au moins un visage, tous reconnus et comptés comme gens de la maison
    /// (un contact sans compte l'est, sauf si sa case « Compter comme gens de la maison » est décochée).
    House,
    /// Cette personne (l'identifiant de son compte) figure parmi les visages vus.
    Person { person: String },
}

impl FaceFilter {
    pub fn matches(&self, faces: &[crate::wire::FaceMatch]) -> bool {
        match self {
            FaceFilter::Unknown => faces.is_empty() || faces.iter().any(|f| f.person.is_none()),
            FaceFilter::House => {
                !faces.is_empty() && faces.iter().all(crate::wire::FaceMatch::is_house)
            }
            FaceFilter::Person { person } => faces
                .iter()
                .any(|f| f.person.as_deref() == Some(person.as_str())),
        }
    }
}

/// Ce qu'une règle déclenchée par un visage reconnu (« quelqu'un de la maison » ou « une personne
/// précise ») n'a pas le droit de faire, ou `None` si l'action est permise. **Un visage n'est pas une
/// clé** : une photo montrée à la caméra ne doit ni changer le mode, ni rien ouvrir ni déverrouiller
/// (volet, porte, serrure, garage, vanne…), ni appeler une adresse qui le ferait. Restent permis : les
/// notifications, l'attente, **allumer ou éteindre une lumière** (`is_light` : l'appareil est une
/// lumière) et **fermer** un volet. Le filtre « inconnu » et les règles sans filtre ne sont pas
/// concernés.
pub fn face_rule_refusal(action: &Action, is_light: &dyn Fn(u64) -> bool) -> Option<&'static str> {
    match action {
        Action::Notify { .. } | Action::Delay { .. } => None,
        Action::SetOnOff { node_id, .. } if is_light(*node_id) => None,
        Action::SetOnOff { .. } => Some(
            "piloter une prise ou un appareil qui n'est pas une lumière (il pourrait ouvrir une porte, un garage ou une vanne)",
        ),
        Action::SetCover {
            command: CoverCommand::Close,
            ..
        } => None,
        Action::SetCover { .. } => Some("ouvrir ou déplacer un volet (seule la fermeture est permise)"),
        Action::Webhook { .. } => Some(
            "appeler une adresse web (elle pourrait tout ouvrir ou déverrouiller)",
        ),
        Action::SetMode { .. } => Some("changer le mode de la maison"),
        Action::Unknown => Some("exécuter une action inconnue de ce serveur"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Action {
    /// Notification envoyée aux clients connectés (pas au Mac du serveur, où personne ne
    /// la verrait). Variables : {appareil}, {valeur}, {heure}, {regle}, et pour une détection
    /// {description}, {niveau} (ticket n° 19) et {qui} (visages).
    Notify {
        title: String,
        message: String,
    },
    SetOnOff {
        node_id: u64,
        command: OnOffCommand,
    },
    /// Ouvrir, fermer, arrêter un volet ou l'amener à une position.
    SetCover {
        node_id: u64,
        command: CoverCommand,
    },
    /// Appel HTTP : POST si `body` n'est pas vide, sinon GET. Mêmes variables.
    Webhook {
        url: String,
        #[serde(default)]
        body: String,
    },
    Delay {
        seconds: u64,
    },
    /// Change le mode de la maison (ticket n° 8). Le même mode : sans effet. Une règle de mode qui
    /// change le mode doit garder un délai anti-rafale d'au moins `MIN_MODE_COOLDOWN_S` (refusé sinon).
    SetMode {
        mode: HomeMode,
    },
    /// Une action d'un serveur plus récent (voir `Trigger::Unknown`) : jamais exécutée.
    #[serde(other)]
    Unknown,
}

/// Délai minimal d'une règle qui change le mode quand le mode change : sans lui, deux règles
/// « devient Nuit → Absent » et « devient Absent → Nuit » se relanceraient sans fin.
pub const MIN_MODE_COOLDOWN_S: u64 = 10;

fn default_cooldown() -> u64 {
    60
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub trigger: Trigger,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Délai minimal entre deux exécutions (anti-rafale).
    #[serde(default = "default_cooldown")]
    pub cooldown_s: u64,
}

/// La variable qui vient de la reconnaissance des visages : les noms vus, séparés par des virgules
/// (« Anna », « Hamdi, Inconnu »).
pub const FACE_VARIABLES: [&str; 1] = ["{qui}"];

/// Les variables qui viennent de la description d'un événement de détection (ticket n° 19).
pub const DESCRIPTION_VARIABLES: [&str; 2] = ["{description}", "{niveau}"];

impl Rule {
    /// Un texte de la règle (notification, adresse ou corps d'un webhook) emploie `{description}`
    /// ou `{niveau}` : le serveur attend alors la description avant de l'exécuter.
    pub fn uses_description(&self) -> bool {
        let has = |t: &str| DESCRIPTION_VARIABLES.iter().any(|v| t.contains(v));
        self.actions.iter().any(|a| match a {
            Action::Notify { title, message } => has(title) || has(message),
            Action::Webhook { url, body } => has(url) || has(body),
            _ => false,
        })
    }

    /// Le déclencheur filtre sur les visages, ou un texte emploie `{qui}` : le serveur attend la fin
    /// du passage et le résultat de la reconnaissance avant d'exécuter la règle.
    pub fn uses_faces(&self) -> bool {
        let has = |t: &str| FACE_VARIABLES.iter().any(|v| t.contains(v));
        matches!(&self.trigger, Trigger::Detection { faces: Some(_), .. })
            || self.actions.iter().any(|a| match a {
                Action::Notify { title, message } => has(title) || has(message),
                Action::Webhook { url, body } => has(url) || has(body),
                _ => false,
            })
    }

    /// Le déclencheur est une détection filtrée sur « quelqu'un de la maison » ou « une personne
    /// précise » : voir [`face_rule_refusal`] pour ce que la règle n'a pas le droit de faire.
    pub fn is_face_restricted(&self) -> bool {
        matches!(
            &self.trigger,
            Trigger::Detection {
                faces: Some(FaceFilter::House | FaceFilter::Person { .. }),
                ..
            }
        )
    }

    /// Pourquoi cette règle ne partirait jamais, même activée, ou `None`.
    pub fn never_fires(&self) -> Option<&'static str> {
        if matches!(self.trigger, Trigger::Time { days, .. } if days == [false; 7]) {
            return Some("aucun jour n'est coché");
        }
        self.conditions
            .iter()
            .any(|c| matches!(c, Condition::TimeBetween { from, to } if from == to))
            .then_some("sa plage horaire commence et finit à la même heure")
    }

    pub fn new(id: u64) -> Self {
        Self {
            id,
            name: "Nouvelle règle".into(),
            enabled: true,
            trigger: Trigger::Time {
                hour: 7,
                minute: 0,
                days: all_days(),
            },
            conditions: Vec::new(),
            actions: vec![Action::Notify {
                title: "{regle}".into(),
                message: "Déclenchée à {heure}".into(),
            }],
            cooldown_s: default_cooldown(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleSet {
    pub version: u32,
    pub rules: Vec<Rule>,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self {
            version: 1,
            rules: Vec::new(),
        }
    }
}

impl RuleSet {
    /// La première règle **activée** qui ne partirait jamais ([`Rule::never_fires`]), et pourquoi. Une
    /// règle déjà ainsi dans `stored` (enregistrée par une version qui laissait faire) passe : elle ne
    /// doit pas empêcher d'enregistrer les autres.
    pub fn impossible_rule(&self, stored: Option<&RuleSet>) -> Option<(&Rule, &'static str)> {
        self.rules.iter().filter(|r| r.enabled).find_map(|rule| {
            let why = rule.never_fires()?;
            let known = stored.is_some_and(|s| {
                s.rules
                    .iter()
                    .any(|o| o.id == rule.id && o.enabled && o.never_fires().is_some())
            });
            (!known).then_some((rule, why))
        })
    }

    pub fn next_id(&self) -> u64 {
        self.rules.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }
}
