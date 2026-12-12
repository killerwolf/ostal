//! Reconnaissance des visages de la maison : les corps de l'API (`docs/reconnaissance-visages.md`).
//!
//! Tout est ajouté sans relever le protocole. Aucune signature, aucun score par personne autre que
//! celui de l'événement : seulement des identifiants de signature (pour les vignettes) et des
//! comptes.

use serde::{Deserialize, Serialize};

/// `GET /api/faces/status`
pub const FACES_STATUS_PATH: &str = "/api/faces/status";
/// `GET /api/faces/groups`
pub const FACES_GROUPS_PATH: &str = "/api/faces/groups";
/// `GET /api/faces/thumb/{id}` : la vignette (`image/jpeg`) d'une signature.
pub const FACES_THUMB_PATH: &str = "/api/faces/thumb/{id}";
/// `POST /api/faces/contacts` (ajoute un contact sans compte) ; `GET` n'existe pas : la liste est
/// dans `GET /api/faces/groups` (`contacts`).
pub const FACES_CONTACTS_PATH: &str = "/api/faces/contacts";
/// `PUT` (nom, case « Compter comme gens de la maison ») et `DELETE` (oubli complet) d'un contact.
pub const FACES_CONTACT_PATH: &str = "/api/faces/contacts/{id}";
/// `DELETE` : oublier le visage d'un compte désactivé ou disparu (droit « commandes »).
pub const FACES_ACCOUNT_PATH: &str = "/api/faces/accounts/{id}";

/// Où en est la reconnaissance. L'interrupteur général est en lecture seule : il se règle dans
/// Ostal Server, sur le Mac.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FacesStatusView {
    /// L'interrupteur général (éteint par défaut).
    pub enabled: bool,
    /// Un moteur est chargé et la reconnaissance tourne (allumée **et** moteur prêt).
    pub available: bool,
    /// L'état en clair : « éteinte », « moteur indisponible », ou le nom du moteur.
    pub engine: String,
    /// Seuils de similarité (cosinus), de jour et de nuit (infrarouge).
    pub threshold_day: f32,
    pub threshold_night: f32,
    /// Combien de groupes d'inconnus (ignorés compris) sont en attente.
    pub unknown_groups: usize,
    /// Le compte qui interroge a accepté d'être reconnu.
    pub my_consent: bool,
    /// Combien de signatures de ce compte sont gardées.
    pub my_signatures: usize,
    /// L'identifiant du compte qui interroge (pour retrouver son visage dans un passage : l'écran de la
    /// question « Est-ce bien vous ? »). Vide si le serveur n'a pas de compte en face.
    #[serde(default)]
    pub me: String,
}

/// Un groupe de visages inconnus qui se ressemblent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceGroupView {
    pub id: String,
    /// Nombre de signatures.
    pub count: usize,
    /// « Ne pas me le proposer » (affiche, télévision…).
    pub ignored: bool,
    /// Premier et dernier passage (s Unix).
    pub first_seen: f64,
    pub last_seen: f64,
    /// Identifiants de signature des premières vignettes (au plus 6).
    pub thumbs: Vec<String>,
    /// Les caméras qui l'ont vu (identifiants en texte, comme `camera_id` des événements).
    #[serde(default)]
    pub cameras: Vec<String>,
}

/// Une personne reconnue (un compte qui a accepté).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FacePersonView {
    /// L'identifiant du compte.
    pub person: String,
    pub display_name: String,
    pub count: usize,
    pub thumbs: Vec<String>,
    /// Un contact sans compte (et non un compte de la maison).
    #[serde(default, skip_serializing_if = "is_false")]
    pub contact: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Un contact sans compte (famille, aide à domicile) : reconnu avec l'accord attesté par un compte
/// de la maison. Un contact ne reçoit jamais de notification ni de question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceContactView {
    /// Son identifiant (`c-` et 16 chiffres hexadécimaux), à employer comme `person`.
    pub person: String,
    pub display_name: String,
    /// Le nom du compte qui a attesté son accord.
    pub agreed_by: String,
    pub agreed_at: f64,
    /// Un enfant : l'accord est celui d'un parent.
    #[serde(default)]
    pub child: bool,
    /// Compte parmi les gens de la maison (notification, filtre « quelqu'un de la maison »).
    pub counts_as_house: bool,
    pub count: usize,
    pub thumbs: Vec<String>,
}

/// `POST /api/faces/contacts` : `agreed` doit être vrai (« La personne a donné son accord » ; pour un
/// enfant, celui d'un parent). Le compte de la session est celui qui atteste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceContactRequest {
    pub display_name: String,
    #[serde(default)]
    pub agreed: bool,
    #[serde(default)]
    pub child: bool,
    #[serde(default = "yes")]
    pub counts_as_house: bool,
}

/// `PUT /api/faces/contacts/{id}` : ce qui change.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FaceContactUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts_as_house: Option<bool>,
}

/// `GET /api/faces/groups`
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FaceGroupsResponse {
    pub groups: Vec<FaceGroupView>,
    pub people: Vec<FacePersonView>,
    /// Les comptes qui ont donné leur accord : ceux que « C'est… » propose.
    pub consenting: Vec<FacePersonView>,
    /// Les autres comptes actifs, qui n'ont pas donné leur accord : le menu « C'est… » les grise
    /// (« pas d'accord donné »).
    #[serde(default)]
    pub without_consent: Vec<FacePersonView>,
    /// Les contacts sans compte (aussi dans `consenting`, avec `contact: true`).
    #[serde(default)]
    pub contacts: Vec<FaceContactView>,
    /// Les comptes **désactivés ou disparus** dont le serveur garde encore un visage ou un accord : ils ne
    /// sont plus reconnus (ni comptés parmi les gens de la maison) ; on peut oublier leur visage
    /// (`DELETE /api/faces/accounts/{id}`).
    #[serde(default)]
    pub disabled: Vec<FacePersonView>,
}

/// `POST /api/events/{id}/faces/{rang}/assign` : corrige le visage de rang `rang` de l'événement
/// (« C'est… » avec `person`, « Ce n'est pas lui » avec `person: null`) ; la signature d'où il
/// vient change de fiche avec lui. Même corps que ci-dessous.
pub const FACES_EVENT_ASSIGN_PATH: &str = "/api/events/{id}/faces/{slot}/assign";

/// `POST /api/faces/groups/{id}/assign` et `POST /api/faces/{signature}/assign`. Pour une
/// signature, `person: null` la renvoie aux inconnus.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FaceAssignRequest {
    #[serde(default)]
    pub person: Option<String>,
}

/// `POST /api/faces/groups/{a}/merge`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceMergeRequest {
    pub b: String,
}

/// `POST /api/faces/groups/{id}/ignore`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceIgnoreRequest {
    #[serde(default = "yes")]
    pub ignored: bool,
}

fn yes() -> bool {
    true
}

/// `POST /api/me/faces/consent`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceConsentRequest {
    pub consent: bool,
}
