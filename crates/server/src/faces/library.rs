//! Ce que la reconnaissance garde : les signatures de chaque personne, les groupes d'inconnus, le
//! consentement de chaque compte et les vignettes. Tout dans `serveur/visages/` (dossiers 0700,
//! fichiers 0600), jamais dans la sauvegarde `.ostal` (comme tout `serveur/`).
//!
//! | Fichier | Contenu |
//! |---|---|
//! | `personnes/<compte>.bin` | signatures d'une personne (binaire, voir [`encode`]) |
//! | `vignettes/<signature>.jpg` | vignette 112 × 112 d'une signature gardée |
//! | `inconnus.json` | groupes d'inconnus : signatures, événement d'origine, dates |
//! | `consentements.json` | les comptes qui ont accepté d'être reconnus |
//! | `contacts.json` | les contacts sans compte (famille, aide à domicile) : nom, qui atteste leur accord |
//!
//! - **Rien n'est créé tant que rien n'est écrit** : lire un dossier absent ne le crée pas.
//! - **Aucun fichier orphelin** : une vignette part avec sa signature (groupe expiré, signature
//!   la plus redondante retirée, doublon refusé, visage oublié).
//! - **Les noms de fichiers** ne viennent que d'identifiants vérifiés ([`valid_account`],
//!   [`valid_id`]).
//! - Rien d'ici ne va aux journaux : ni signature, ni score ; les `Debug` cachent les vecteurs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use protocol::wire::{FaceGroupView, FacePersonView};

use super::engine::{Signature, DIM};
use super::FacesError;

/// Signatures gardées au plus par personne (les plus variées ; au-delà, la plus redondante part).
pub const MAX_PER_PERSON: usize = 50;
/// Signatures gardées au plus par groupe d'inconnus.
pub const MAX_PER_GROUP: usize = 50;
/// Une nouvelle signature aussi proche d'une signature déjà gardée n'apporte rien : refusée.
pub const REDUNDANT: f32 = 0.98;
/// Vignettes montrées au plus par groupe ou personne.
pub const THUMBS_SHOWN: usize = 6;
/// Vignettes montrées au plus par personne (pour corriger une erreur).
pub const PERSON_THUMBS_SHOWN: usize = 12;

pub const DIR: &str = "visages";
const PEOPLE_DIR: &str = "personnes";
const THUMBS_DIR: &str = "vignettes";
const GROUPS_FILE: &str = "inconnus.json";
const CONSENT_FILE: &str = "consentements.json";
const CONTACTS_FILE: &str = "contacts.json";
/// Les contacts sans compte portent un identifiant `c-` suivi de 16 chiffres hexadécimaux : il ne
/// peut pas se confondre avec celui d'un compte (32 chiffres hexadécimaux) et reste un nom de
/// fichier sûr ([`valid_account`]).
const CONTACT_PREFIX: &str = "c-";
/// Contacts sans compte gardés au plus.
pub const MAX_CONTACTS: usize = 20;
/// Longueur maximale du nom d'un contact (caractères).
pub const CONTACT_NAME_MAX: usize = 40;
const MAGIC: &[u8; 4] = b"OSF2";
/// L'ancien format (sans lien vers l'événement), toujours relu.
const MAGIC_V1: &[u8; 4] = b"OSF1";
/// Un plafond de lecture : un fichier `.bin` plus gros est une erreur, pas des visages.
const MAX_FILE_SIGNATURES: usize = 1000;

/// Un identifiant de signature ou de groupe : 16 chiffres hexadécimaux.
pub fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Un identifiant de compte acceptable comme nom de fichier.
pub fn valid_account(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Un identifiant de contact sans compte (`c-` et 16 chiffres hexadécimaux).
pub fn is_contact_id(id: &str) -> bool {
    id.strip_prefix(CONTACT_PREFIX).is_some_and(valid_id)
}

pub fn new_id() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Une signature gardée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sig {
    pub id: String,
    /// Vue de nuit (infrarouge).
    pub night: bool,
    pub vec: Signature,
    /// Quand (s Unix).
    pub at: f64,
    /// L'événement d'origine et le rang du visage dans sa fiche (pour corriger l'événement quand
    /// on corrige la signature). Perdu avec l'événement (7 jours).
    #[serde(default)]
    pub link: Option<(String, usize)>,
}

/// Une signature d'un groupe d'inconnus, avec le visage de l'événement qui l'a vue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub sig: Sig,
    /// L'événement d'origine (vide : pas de lien, la signature vient d'une correction).
    pub event_id: String,
    /// Le rang du visage dans `faces` de cet événement.
    pub slot: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    /// « Ne pas me le proposer » (affiche, télévision…).
    pub ignored: bool,
    pub created: f64,
    pub last_seen: f64,
    pub members: Vec<Member>,
}

impl Group {
    fn center(&self) -> Option<Signature> {
        Signature::center(self.members.iter().map(|m| &m.sig.vec))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct GroupsFile {
    #[serde(default)]
    groups: Vec<Group>,
}

#[derive(Default, Serialize, Deserialize)]
struct ConsentFile {
    #[serde(default)]
    accounts: BTreeSet<String>,
}

/// Un contact sans compte : une personne que la maison reconnaît sans qu'elle ait de compte
/// (famille, aide à domicile). Son accord est **attesté** par un compte de la maison (« La personne
/// a donné son accord »), qui reste écrit ici ; pour un enfant, l'accord est celui d'un parent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// Le compte qui atteste l'accord.
    pub agreed_by: String,
    pub agreed_at: f64,
    /// Un enfant : l'accord est celui d'un parent.
    #[serde(default)]
    pub child: bool,
    /// Compte parmi les gens de la maison (notification et filtre « quelqu'un de la maison »).
    #[serde(default = "yes")]
    pub counts_as_house: bool,
}

fn yes() -> bool {
    true
}

#[derive(Default, Serialize, Deserialize)]
struct ContactsFile {
    #[serde(default)]
    contacts: Vec<Contact>,
}

/// Le contenu de `serveur/visages/`, en mémoire et sur disque.
pub struct Library {
    /// Le dossier de données (`None` en démonstration : rien n'est lu ni écrit).
    data_dir: Option<PathBuf>,
    people: BTreeMap<String, Vec<Sig>>,
    groups: Vec<Group>,
    /// Les comptes qui ont accepté **et** les contacts (leur accord est attesté : ils sont aussi ici,
    /// en mémoire seulement ; `consentements.json` ne garde que les comptes).
    consent: BTreeSet<String>,
    contacts: BTreeMap<String, Contact>,
    /// Avance à chaque effacement (oubli, retrait d'accord, contact oublié, « Tout effacer ») : une
    /// analyse qui a commencé avant ne doit rien réécrire (voir `Faces::analyse_job`).
    epoch: u64,
}

// ---------------------------------------------------------------------------
// Le fichier binaire d'une personne
// ---------------------------------------------------------------------------

/// `OSF2`, le nombre de signatures (u32), puis pour chacune : identifiant (8 octets), nuit (1),
/// date (f64), 128 f32, puis le lien vers l'événement d'origine (longueur de l'identifiant sur
/// 1 octet, 0 : pas de lien ; l'identifiant ; le rang du visage sur 2 octets), tout en
/// petit-boutiste. `OSF1` (sans lien) se relit encore.
pub fn encode(sigs: &[Sig]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + sigs.len() * (20 + 4 * DIM));
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(sigs.len() as u32).to_le_bytes());
    for s in sigs {
        let mut id = [0u8; 8];
        if let Ok(bytes) = hex::decode(&s.id) {
            if bytes.len() == 8 {
                id.copy_from_slice(&bytes);
            }
        }
        out.extend_from_slice(&id);
        out.push(u8::from(s.night));
        out.extend_from_slice(&s.at.to_le_bytes());
        for v in s.vec.values() {
            out.extend_from_slice(&v.to_le_bytes());
        }
        match &s.link {
            Some((event, slot)) if event.len() <= 64 && !event.is_empty() => {
                out.push(event.len() as u8);
                out.extend_from_slice(event.as_bytes());
                out.extend_from_slice(&u16::try_from(*slot).unwrap_or(u16::MAX).to_le_bytes());
            }
            _ => out.push(0),
        }
    }
    out
}

/// Relit [`encode`]. `None` si le fichier est abîmé (jamais de panique sur un fichier piégé).
pub fn decode(bytes: &[u8]) -> Option<Vec<Sig>> {
    let (rest, v2) = match bytes.strip_prefix(MAGIC) {
        Some(rest) => (rest, true),
        None => (bytes.strip_prefix(MAGIC_V1)?, false),
    };
    let count = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let mut rest = &rest[4..];
    let fixed = 17 + 4 * DIM;
    if count > MAX_FILE_SIGNATURES || (!v2 && rest.len() != count * fixed) {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let chunk = rest.get(..fixed)?;
        rest = &rest[fixed..];
        let id = hex::encode(&chunk[..8]);
        let night = chunk[8] != 0;
        let at = f64::from_le_bytes(chunk[9..17].try_into().ok()?);
        let (floats, _) = chunk[17..].as_chunks::<4>();
        let values: Vec<f32> = floats.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let mut link = None;
        if v2 {
            let len = usize::from(*rest.first()?);
            if len > 64 {
                return None;
            }
            if len > 0 {
                let event = std::str::from_utf8(rest.get(1..1 + len)?).ok()?.to_string();
                let slot = u16::from_le_bytes(rest.get(1 + len..3 + len)?.try_into().ok()?);
                link = Some((event, usize::from(slot)));
                rest = &rest[3 + len..];
            } else {
                rest = &rest[1..];
            }
        }
        out.push(Sig {
            id,
            night,
            vec: Signature::new(values)?,
            at,
            link,
        });
    }
    if !rest.is_empty() {
        return None;
    }
    Some(out)
}

/// Celle des signatures qui ressemble le plus à une autre (la plus redondante).
fn most_redundant(sigs: &[&Signature]) -> usize {
    let mut worst = (0usize, f32::MIN);
    for (i, a) in sigs.iter().enumerate() {
        let nearest = sigs
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, b)| a.cosine(b))
            .fold(f32::MIN, f32::max);
        if nearest > worst.1 {
            worst = (i, nearest);
        }
    }
    worst.0
}

impl Library {
    /// Lit `serveur/visages/` s'il existe. Un fichier illisible est ignoré (et gardé), avec une
    /// ligne au journal qui ne cite que son nom.
    pub fn open(data_dir: Option<&Path>) -> Library {
        let mut lib = Library {
            data_dir: data_dir.map(Path::to_path_buf),
            people: BTreeMap::new(),
            groups: Vec::new(),
            consent: BTreeSet::new(),
            contacts: BTreeMap::new(),
            epoch: 0,
        };
        let Some(root) = lib.root() else { return lib };
        match crate::persistence::load_json::<GroupsFile>(&root.join(GROUPS_FILE)) {
            Ok(file) => {
                lib.groups = file
                    .unwrap_or_default()
                    .groups
                    .into_iter()
                    .filter(|g| valid_id(&g.id) && g.members.iter().all(|m| valid_id(&m.sig.id)))
                    .collect();
            }
            Err(_) => log::warn!("visages : {GROUPS_FILE} illisible, ignoré"),
        }
        match crate::persistence::load_json::<ConsentFile>(&root.join(CONSENT_FILE)) {
            Ok(file) => {
                lib.consent = file
                    .unwrap_or_default()
                    .accounts
                    .into_iter()
                    .filter(|a| valid_account(a) && !is_contact_id(a))
                    .collect();
            }
            Err(_) => log::warn!("visages : {CONSENT_FILE} illisible, ignoré"),
        }
        match crate::persistence::load_json::<ContactsFile>(&root.join(CONTACTS_FILE)) {
            Ok(file) => {
                for contact in file.unwrap_or_default().contacts {
                    if is_contact_id(&contact.id) && valid_account(&contact.agreed_by) {
                        lib.consent.insert(contact.id.clone());
                        lib.contacts.insert(contact.id.clone(), contact);
                    }
                }
            }
            Err(_) => log::warn!("visages : {CONTACTS_FILE} illisible, ignoré"),
        }
        if let Ok(entries) = std::fs::read_dir(root.join(PEOPLE_DIR)) {
            for path in entries.flatten().map(|e| e.path()) {
                let Some(person) = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_suffix(".bin"))
                    .filter(|p| valid_account(p))
                    .map(str::to_string)
                else {
                    continue;
                };
                match std::fs::read(&path).ok().and_then(|b| decode(&b)) {
                    Some(sigs) if lib.consent.contains(&person) => {
                        lib.people.insert(person, sigs);
                    }
                    // Sans consentement enregistré, les signatures ne servent pas (et restent sur
                    // disque : seul « oublier » ou « tout effacer » les supprime).
                    Some(_) => {}
                    None => log::warn!("visages : un fichier de personne est illisible, ignoré"),
                }
            }
        }
        lib
    }

    fn root(&self) -> Option<PathBuf> {
        self.data_dir
            .as_ref()
            .map(|d| d.join(crate::persistence::SERVER_DIR).join(DIR))
    }

    /// Le dossier (créé en 0700 s'il manque), ou `None` en démonstration.
    fn ensure(&self, sub: Option<&str>) -> Result<Option<PathBuf>> {
        let Some(data_dir) = &self.data_dir else {
            return Ok(None);
        };
        let server = crate::security::server_dir(data_dir)?;
        let root = server.join(DIR);
        crate::persistence::ensure_private_dir(&root)?;
        match sub {
            Some(sub) => {
                let dir = root.join(sub);
                crate::persistence::ensure_private_dir(&dir)?;
                Ok(Some(dir))
            }
            None => Ok(Some(root)),
        }
    }

    // --- Écriture -----------------------------------------------------------------------------

    fn persist_person(&self, person: &str) -> Result<()> {
        let Some(root) = self.root() else {
            return Ok(());
        };
        match self.people.get(person).filter(|s| !s.is_empty()) {
            Some(sigs) => {
                if let Some(dir) = self.ensure(Some(PEOPLE_DIR))? {
                    crate::security::write_secret(
                        &dir.join(format!("{person}.bin")),
                        &encode(sigs),
                    )?;
                }
            }
            None => {
                let _ = std::fs::remove_file(root.join(PEOPLE_DIR).join(format!("{person}.bin")));
            }
        }
        Ok(())
    }

    fn persist_groups(&self) -> Result<()> {
        let Some(root) = self.root() else {
            return Ok(());
        };
        if self.groups.is_empty() {
            let _ = std::fs::remove_file(root.join(GROUPS_FILE));
            return Ok(());
        }
        if let Some(dir) = self.ensure(None)? {
            crate::persistence::save_json(
                &dir.join(GROUPS_FILE),
                &GroupsFile {
                    groups: self.groups.clone(),
                },
            )?;
        }
        Ok(())
    }

    fn persist_consent(&self) -> Result<()> {
        let Some(root) = self.root() else {
            return Ok(());
        };
        let accounts: BTreeSet<String> = self
            .consent
            .iter()
            .filter(|p| !self.contacts.contains_key(*p))
            .cloned()
            .collect();
        if accounts.is_empty() {
            let _ = std::fs::remove_file(root.join(CONSENT_FILE));
            return Ok(());
        }
        if let Some(dir) = self.ensure(None)? {
            crate::persistence::save_json(&dir.join(CONSENT_FILE), &ConsentFile { accounts })?;
        }
        Ok(())
    }

    fn persist_contacts(&self) -> Result<()> {
        let Some(root) = self.root() else {
            return Ok(());
        };
        if self.contacts.is_empty() {
            let _ = std::fs::remove_file(root.join(CONTACTS_FILE));
            return Ok(());
        }
        if let Some(dir) = self.ensure(None)? {
            crate::persistence::save_json(
                &dir.join(CONTACTS_FILE),
                &ContactsFile {
                    contacts: self.contacts.values().cloned().collect(),
                },
            )?;
        }
        Ok(())
    }

    // --- Vignettes ----------------------------------------------------------------------------

    fn write_thumb(&self, id: &str, jpeg: &[u8]) -> Result<()> {
        if !valid_id(id) {
            return Ok(());
        }
        if let Some(dir) = self.ensure(Some(THUMBS_DIR))? {
            crate::security::write_secret(&dir.join(format!("{id}.jpg")), jpeg)?;
        }
        Ok(())
    }

    fn remove_thumb(&self, id: &str) {
        if let (true, Some(root)) = (valid_id(id), self.root()) {
            let _ = std::fs::remove_file(root.join(THUMBS_DIR).join(format!("{id}.jpg")));
        }
    }

    /// La vignette d'une signature (`None` : inconnue, ou pas de dossier).
    pub fn thumb(&self, id: &str) -> Option<Vec<u8>> {
        if !valid_id(id) {
            return None;
        }
        let path = self.root()?.join(THUMBS_DIR).join(format!("{id}.jpg"));
        std::fs::read(path).ok()
    }

    // --- Consentement ---------------------------------------------------------------------------

    /// Le numéro d'effacement (voir `epoch`).
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn has_consent(&self, person: &str) -> bool {
        self.consent.contains(person)
    }

    /// Les comptes (et contacts) dont l'accord est donné.
    pub fn consenting(&self) -> Vec<String> {
        self.consent.iter().cloned().collect()
    }

    /// Enregistre l'accord (ou son retrait) d'un compte. Le retrait **n'efface pas** ici : voir
    /// `Faces::set_consent`, qui oublie aussi le visage.
    pub fn set_consent(&mut self, person: &str, on: bool) -> Result<(), FacesError> {
        if !valid_account(person) {
            return Err(FacesError::Invalid("compte invalide"));
        }
        let changed = if on {
            self.consent.insert(person.to_string())
        } else {
            self.epoch += 1;
            self.consent.remove(person)
        };
        if changed {
            self.persist_consent()?;
        }
        Ok(())
    }

    // --- Contacts sans compte -------------------------------------------------------------------

    pub fn is_contact(&self, id: &str) -> bool {
        self.contacts.contains_key(id)
    }

    pub fn contact(&self, id: &str) -> Option<&Contact> {
        self.contacts.get(id)
    }

    pub fn contacts(&self) -> Vec<Contact> {
        self.contacts.values().cloned().collect()
    }

    /// Ce visage reconnu ne compte pas parmi les gens de la maison (contact à la case décochée).
    pub fn is_outside(&self, person: &str) -> bool {
        self.contacts
            .get(person)
            .is_some_and(|c| !c.counts_as_house)
    }

    /// Un nom de contact acceptable : 1 à [`CONTACT_NAME_MAX`] caractères, sans caractère de
    /// contrôle ni espace en bordure.
    fn clean_name(name: &str) -> Result<String, FacesError> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > CONTACT_NAME_MAX
            || name.chars().any(char::is_control)
        {
            return Err(FacesError::Invalid("nom invalide (1 à 40 caractères)"));
        }
        Ok(name.to_string())
    }

    /// Enregistre un contact dont `agreed_by` (un compte de la maison) atteste l'accord. Son accord
    /// compte comme un consentement : on peut le reconnaître tout de suite.
    pub fn add_contact(
        &mut self,
        name: &str,
        agreed_by: &str,
        child: bool,
        counts_as_house: bool,
        now: f64,
    ) -> Result<Contact, FacesError> {
        let name = Self::clean_name(name)?;
        if !valid_account(agreed_by) {
            return Err(FacesError::Invalid("compte invalide"));
        }
        if self.contacts.len() >= MAX_CONTACTS {
            return Err(FacesError::Invalid("trop de contacts"));
        }
        let id = loop {
            let id = format!("{CONTACT_PREFIX}{}", new_id());
            if !self.contacts.contains_key(&id) {
                break id;
            }
        };
        let contact = Contact {
            id: id.clone(),
            name,
            agreed_by: agreed_by.to_string(),
            agreed_at: now,
            child,
            counts_as_house,
        };
        self.contacts.insert(id.clone(), contact.clone());
        self.consent.insert(id.clone());
        if let Err(e) = self.persist_contacts() {
            self.contacts.remove(&id);
            self.consent.remove(&id);
            return Err(e.into());
        }
        Ok(contact)
    }

    /// Change le nom et/ou la case « Compter comme gens de la maison » d'un contact.
    pub fn update_contact(
        &mut self,
        id: &str,
        name: Option<&str>,
        counts_as_house: Option<bool>,
    ) -> Result<Contact, FacesError> {
        let name = name.map(Self::clean_name).transpose()?;
        let contact = self.contacts.get_mut(id).ok_or(FacesError::NotFound)?;
        if let Some(name) = name {
            contact.name = name;
        }
        if let Some(counts) = counts_as_house {
            contact.counts_as_house = counts;
        }
        let updated = contact.clone();
        self.persist_contacts()?;
        Ok(updated)
    }

    /// Oubli complet d'un contact : ses signatures, ses vignettes, son fichier, son accord et sa
    /// fiche. Rend le nombre de signatures effacées. Les passages où il figure se corrigent à part
    /// (`Faces::forget_contact`).
    pub fn forget_contact(&mut self, id: &str) -> Result<usize, FacesError> {
        if !self.contacts.contains_key(id) {
            return Err(FacesError::NotFound);
        }
        let count = self.forget(id)?;
        self.contacts.remove(id);
        self.consent.remove(id);
        self.persist_contacts()?;
        Ok(count)
    }

    // --- Personnes ----------------------------------------------------------------------------

    pub fn signature_count(&self, person: &str) -> usize {
        self.people.get(person).map_or(0, Vec::len)
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    /// La personne la plus proche (parmi celles qui ont donné leur accord) et sa similarité,
    /// même sous le seuil (c'est à l'appelant de comparer).
    ///
    /// `eligible` : la personne peut-elle être reconnue maintenant ? Un compte désactivé ne l'est pas
    /// (ses signatures restent gardées, et le deviennent de nouveau à la réactivation).
    pub fn best_person(
        &self,
        sig: &Signature,
        eligible: &dyn Fn(&str) -> bool,
    ) -> Option<(String, f32)> {
        self.people
            .iter()
            .filter(|(p, sigs)| {
                self.consent.contains(*p) && !sigs.is_empty() && eligible(p.as_str())
            })
            .map(|(p, sigs)| {
                let best = sigs
                    .iter()
                    .map(|s| s.vec.cosine(sig))
                    .fold(f32::MIN, f32::max);
                (p.clone(), best)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Range une signature chez une personne. `thumb` : la vignette à écrire (`None` : elle existe
    /// déjà). Rend `false` si la signature était un doublon (elle n'est pas gardée, sa vignette
    /// non plus).
    pub fn add_to_person(
        &mut self,
        person: &str,
        sig: Sig,
        thumb: Option<&[u8]>,
    ) -> Result<bool, FacesError> {
        if !valid_account(person) {
            return Err(FacesError::Invalid("compte invalide"));
        }
        if !self.consent.contains(person) {
            return Err(FacesError::NoConsent);
        }
        let sigs = self.people.entry(person.to_string()).or_default();
        if sigs.iter().any(|s| s.vec.cosine(&sig.vec) >= REDUNDANT) {
            self.remove_thumb(&sig.id);
            return Ok(false);
        }
        let id = sig.id.clone();
        sigs.push(sig);
        let mut evicted = None;
        if sigs.len() > MAX_PER_PERSON {
            let worst = most_redundant(&sigs.iter().map(|s| &s.vec).collect::<Vec<_>>());
            evicted = Some(sigs.remove(worst).id);
        }
        if let Some(gone) = &evicted {
            self.remove_thumb(gone);
        }
        if let (Some(jpeg), true) = (thumb, evicted.as_deref() != Some(id.as_str())) {
            self.write_thumb(&id, jpeg)?;
        }
        self.persist_person(person)?;
        Ok(evicted.as_deref() != Some(id.as_str()))
    }

    /// « Oublier mon visage » : toutes les signatures et vignettes de la personne. Rend leur nombre.
    pub fn forget(&mut self, person: &str) -> Result<usize, FacesError> {
        if !valid_account(person) {
            return Err(FacesError::Invalid("compte invalide"));
        }
        self.epoch += 1;
        let sigs = self.people.remove(person).unwrap_or_default();
        for s in &sigs {
            self.remove_thumb(&s.id);
        }
        // Le fichier aussi, même si on ne l'avait pas chargé (accord retiré avant un redémarrage).
        if let Some(root) = self.root() {
            let path = root.join(PEOPLE_DIR).join(format!("{person}.bin"));
            if let Some(old) = std::fs::read(&path).ok().and_then(|b| decode(&b)) {
                old.iter().for_each(|s| self.remove_thumb(&s.id));
            }
            let _ = std::fs::remove_file(path);
        }
        Ok(sigs.len())
    }

    /// Tout effacer : signatures, groupes, vignettes, accords. Les réglages restent.
    pub fn erase_all(&mut self) -> Result<usize, FacesError> {
        let count = self.people.values().map(Vec::len).sum::<usize>()
            + self.groups.iter().map(|g| g.members.len()).sum::<usize>();
        self.epoch += 1;
        self.people.clear();
        self.groups.clear();
        self.consent.clear();
        self.contacts.clear();
        if let Some(root) = self.root() {
            for sub in [PEOPLE_DIR, THUMBS_DIR] {
                let _ = std::fs::remove_dir_all(root.join(sub));
            }
            let _ = std::fs::remove_file(root.join(GROUPS_FILE));
            let _ = std::fs::remove_file(root.join(CONSENT_FILE));
            let _ = std::fs::remove_file(root.join(CONTACTS_FILE));
        }
        Ok(count)
    }

    // --- Groupes d'inconnus ---------------------------------------------------------------------

    /// Range un visage inconnu dans le groupe dont le centre est assez proche, sinon dans un
    /// nouveau. Rend l'identifiant du groupe.
    pub fn add_unknown(
        &mut self,
        member: Member,
        thumb: Option<&[u8]>,
        threshold: f32,
        now: f64,
    ) -> Result<String, FacesError> {
        let best = self
            .groups
            .iter()
            .enumerate()
            .filter_map(|(i, g)| Some((i, g.center()?.cosine(&member.sig.vec))))
            .filter(|(_, c)| *c >= threshold)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let index = match best {
            Some(i) => i,
            None => {
                self.groups.push(Group {
                    id: new_id(),
                    ignored: false,
                    created: now,
                    last_seen: now,
                    members: Vec::new(),
                });
                self.groups.len() - 1
            }
        };
        let id = member.sig.id.clone();
        let group = &mut self.groups[index];
        group.last_seen = group.last_seen.max(now);
        group.members.push(member);
        let mut evicted = None;
        if group.members.len() > MAX_PER_GROUP {
            let worst =
                most_redundant(&group.members.iter().map(|m| &m.sig.vec).collect::<Vec<_>>());
            evicted = Some(group.members.remove(worst).sig.id);
        }
        let group_id = group.id.clone();
        if let Some(gone) = &evicted {
            self.remove_thumb(gone);
        }
        if let (Some(jpeg), true) = (thumb, evicted.as_deref() != Some(id.as_str())) {
            self.write_thumb(&id, jpeg)?;
        }
        self.persist_groups()?;
        Ok(group_id)
    }

    /// Aucune signature d'inconnu ne dépasse `retention` secondes (comme les événements) : chaque
    /// signature a son âge, une signature trop vieille part avec sa vignette, et un groupe qui se vide
    /// disparaît. Rend le nombre de signatures retirées.
    pub fn prune(&mut self, now: f64, retention: f64) -> usize {
        let limit = now - retention;
        let mut dropped: Vec<String> = Vec::new();
        for g in &mut self.groups {
            let (old, kept): (Vec<Member>, Vec<Member>) = std::mem::take(&mut g.members)
                .into_iter()
                .partition(|m| m.sig.at < limit);
            g.members = kept;
            dropped.extend(old.into_iter().map(|m| m.sig.id));
        }
        // Un groupe sans signature ne sert plus ; un groupe vu récemment mais dont toutes les
        // signatures sont vieilles non plus.
        self.groups.retain(|g| !g.members.is_empty());
        for id in &dropped {
            self.remove_thumb(id);
        }
        if !dropped.is_empty() {
            if let Err(e) = self.persist_groups() {
                log::warn!("visages : groupes non enregistrés : {e:#}");
            }
        }
        dropped.len()
    }

    /// Un groupe est rattaché à une personne : ses signatures passent chez elle. Rend les
    /// signatures déplacées, avec leur lien vers l'événement d'origine.
    pub fn assign_group(&mut self, id: &str, person: &str) -> Result<Vec<Member>, FacesError> {
        if !valid_account(person) {
            return Err(FacesError::Invalid("compte invalide"));
        }
        if !self.consent.contains(person) {
            return Err(FacesError::NoConsent);
        }
        let at = self
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or(FacesError::NotFound)?;
        let group = self.groups.remove(at);
        for m in &group.members {
            let mut sig = m.sig.clone();
            sig.link = Some((m.event_id.clone(), m.slot)).filter(|(e, _)| !e.is_empty());
            self.add_to_person(person, sig, None)?;
        }
        self.persist_groups()?;
        Ok(group.members)
    }

    /// Réunit deux groupes (`b` entre dans `a`).
    pub fn merge(&mut self, a: &str, b: &str) -> Result<(), FacesError> {
        if a == b {
            return Err(FacesError::Invalid("deux groupes différents"));
        }
        let from = self
            .groups
            .iter()
            .position(|g| g.id == b)
            .ok_or(FacesError::NotFound)?;
        if !self.groups.iter().any(|g| g.id == a) {
            return Err(FacesError::NotFound);
        }
        let moved = self.groups.remove(from);
        let target = self
            .groups
            .iter_mut()
            .find(|g| g.id == a)
            .ok_or(FacesError::NotFound)?;
        target.created = target.created.min(moved.created);
        target.last_seen = target.last_seen.max(moved.last_seen);
        // Un groupe fusionné redevient proposé si l'un des deux l'était.
        target.ignored = target.ignored && moved.ignored;
        target.members.extend(moved.members);
        let mut evicted = Vec::new();
        while target.members.len() > MAX_PER_GROUP {
            let worst = most_redundant(
                &target
                    .members
                    .iter()
                    .map(|m| &m.sig.vec)
                    .collect::<Vec<_>>(),
            );
            evicted.push(target.members.remove(worst).sig.id);
        }
        evicted.iter().for_each(|id| self.remove_thumb(id));
        self.persist_groups()?;
        Ok(())
    }

    pub fn set_ignored(&mut self, id: &str, ignored: bool) -> Result<(), FacesError> {
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(FacesError::NotFound)?;
        group.ignored = ignored;
        self.persist_groups()?;
        Ok(())
    }

    /// Corrige une signature : chez une autre personne (`Some`) ou de nouveau parmi les inconnus
    /// (`None`). Rend le lien vers l'événement d'origine (pour corriger l'événement), qu'elle vienne
    /// d'un groupe ou de la fiche d'une personne.
    pub fn move_signature(
        &mut self,
        sig_id: &str,
        target: Option<&str>,
        threshold: impl Fn(bool) -> f32,
        now: f64,
    ) -> Result<Option<(String, usize)>, FacesError> {
        if !valid_id(sig_id) {
            return Err(FacesError::Invalid("signature invalide"));
        }
        if let Some(person) = target {
            if !valid_account(person) {
                return Err(FacesError::Invalid("compte invalide"));
            }
            if !self.consent.contains(person) {
                return Err(FacesError::NoConsent);
            }
        }
        // Chez une personne ?
        let owner = self
            .people
            .iter()
            .find(|(_, sigs)| sigs.iter().any(|s| s.id == sig_id))
            .map(|(p, _)| p.clone());
        if let Some(owner) = owner {
            if target == Some(owner.as_str()) {
                return Ok(None);
            }
            let sigs = self.people.get_mut(&owner).ok_or(FacesError::NotFound)?;
            let at = sigs
                .iter()
                .position(|s| s.id == sig_id)
                .ok_or(FacesError::NotFound)?;
            let sig = sigs.remove(at);
            let link = sig.link.clone();
            self.persist_person(&owner)?;
            match target {
                Some(person) => {
                    self.add_to_person(person, sig, None)?;
                }
                None => {
                    let limit = threshold(sig.night);
                    let (event_id, slot) = link.clone().unwrap_or_default();
                    let member = Member {
                        sig,
                        event_id,
                        slot,
                    };
                    self.add_unknown(member, None, limit, now)?;
                }
            }
            return Ok(link);
        }
        // Dans un groupe ?
        let found = self.groups.iter().enumerate().find_map(|(gi, g)| {
            g.members
                .iter()
                .position(|m| m.sig.id == sig_id)
                .map(|mi| (gi, mi))
        });
        let Some((gi, mi)) = found else {
            return Err(FacesError::NotFound);
        };
        let Some(person) = target else {
            // Déjà parmi les inconnus.
            return Ok(None);
        };
        let member = self.groups[gi].members.remove(mi);
        if self.groups[gi].members.is_empty() {
            self.groups.remove(gi);
        }
        self.persist_groups()?;
        let link = Some((member.event_id, member.slot)).filter(|(e, _)| !e.is_empty());
        let mut sig = member.sig;
        sig.link.clone_from(&link);
        self.add_to_person(person, sig, None)?;
        Ok(link)
    }

    /// Les signatures qui viennent du visage de rang `slot` de cet événement (chez une personne ou
    /// dans un groupe) : plusieurs quand deux visages ont été réunis en un seul.
    pub fn find_all_by_link(&self, event_id: &str, slot: usize) -> Vec<String> {
        let own = self
            .people
            .values()
            .flatten()
            .filter(|s| {
                s.link
                    .as_ref()
                    .is_some_and(|(e, n)| e == event_id && *n == slot)
            })
            .map(|s| s.id.clone());
        let grouped = self
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .filter(|m| m.event_id == event_id && m.slot == slot)
            .map(|m| m.sig.id.clone());
        own.chain(grouped).collect()
    }

    /// Une signature qui vient de ce visage (la première).
    pub fn find_by_link(&self, event_id: &str, slot: usize) -> Option<String> {
        self.find_all_by_link(event_id, slot).into_iter().next()
    }

    /// Le visage de rang `gone` d'un événement a été réuni au visage de rang `into` (rang **après**
    /// le retrait) : les liens vers `gone` passent à `into`, ceux des rangs suivants reculent d'un.
    pub fn merge_slot(&mut self, event_id: &str, gone: usize, into: usize) {
        let remap = |slot: &mut usize| {
            if *slot == gone {
                *slot = into;
            } else if *slot > gone {
                *slot -= 1;
            }
        };
        let mut people = Vec::new();
        for (person, sigs) in &mut self.people {
            for s in sigs.iter_mut() {
                if let Some((e, slot)) = &mut s.link {
                    if e == event_id {
                        let before = *slot;
                        remap(slot);
                        if *slot != before {
                            people.push(person.clone());
                        }
                    }
                }
            }
        }
        people.sort();
        people.dedup();
        for person in people {
            if let Err(e) = self.persist_person(&person) {
                log::warn!("visages : une personne n'a pas pu être enregistrée : {e:#}");
            }
        }
        let mut groups = false;
        for m in self
            .groups
            .iter_mut()
            .flat_map(|g| g.members.iter_mut())
            .filter(|m| m.event_id == event_id)
        {
            let before = m.slot;
            remap(&mut m.slot);
            groups |= m.slot != before;
        }
        if groups {
            if let Err(e) = self.persist_groups() {
                log::warn!("visages : groupes non enregistrés : {e:#}");
            }
        }
    }

    /// Des visages ont été retirés de la fiche d'un événement (rangs `removed`, croissants) : les
    /// rangs gardés par les groupes suivent.
    pub fn shift_slots(&mut self, event_id: &str, removed: &[usize]) {
        let mut changed = false;
        for m in self
            .groups
            .iter_mut()
            .flat_map(|g| g.members.iter_mut())
            .filter(|m| m.event_id == event_id)
        {
            let before = removed.iter().filter(|r| **r < m.slot).count();
            if before > 0 {
                m.slot -= before;
                changed = true;
            }
        }
        let mut moved_people = Vec::new();
        for (person, sigs) in &mut self.people {
            for s in sigs.iter_mut() {
                if let Some((e, slot)) = &mut s.link {
                    let before = removed.iter().filter(|r| **r < *slot).count();
                    if e == event_id && before > 0 {
                        *slot -= before;
                        moved_people.push(person.clone());
                    }
                }
            }
        }
        moved_people.sort();
        moved_people.dedup();
        for person in moved_people {
            if let Err(e) = self.persist_person(&person) {
                log::warn!("visages : une personne n'a pas pu être enregistrée : {e:#}");
            }
        }
        if changed {
            if let Err(e) = self.persist_groups() {
                log::warn!("visages : groupes non enregistrés : {e:#}");
            }
        }
    }

    // --- Vues -----------------------------------------------------------------------------------

    pub fn groups_view(&self) -> Vec<FaceGroupView> {
        let mut groups: Vec<FaceGroupView> = self
            .groups
            .iter()
            .map(|g| FaceGroupView {
                id: g.id.clone(),
                count: g.members.len(),
                ignored: g.ignored,
                first_seen: g.created,
                last_seen: g.last_seen,
                thumbs: g
                    .members
                    .iter()
                    .take(THUMBS_SHOWN)
                    .map(|m| m.sig.id.clone())
                    .collect(),
                cameras: {
                    // L'identifiant d'un événement est `<début en ms>-<caméra>`.
                    let mut cameras: Vec<String> = g
                        .members
                        .iter()
                        .filter_map(|m| m.event_id.rsplit_once('-'))
                        .map(|(_, camera)| camera.to_string())
                        .filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
                        .collect();
                    cameras.sort();
                    cameras.dedup();
                    cameras
                },
            })
            .collect();
        groups.sort_by(|a, b| b.last_seen.total_cmp(&a.last_seen).then(a.id.cmp(&b.id)));
        groups
    }

    pub fn person_view(&self, person: &str, display_name: String) -> FacePersonView {
        let sigs = self.people.get(person).map(Vec::as_slice).unwrap_or(&[]);
        FacePersonView {
            person: person.to_string(),
            display_name,
            count: sigs.len(),
            thumbs: sigs
                .iter()
                .take(PERSON_THUMBS_SHOWN)
                .map(|s| s.id.clone())
                .collect(),
            contact: self.contacts.contains_key(person),
        }
    }

    /// Les personnes qui ont des signatures.
    pub fn people(&self) -> Vec<String> {
        self.people
            .iter()
            .filter(|(_, s)| !s.is_empty())
            .map(|(p, _)| p.clone())
            .collect()
    }

    /// Pour les essais : toutes les signatures de toutes les personnes et groupes.
    #[cfg(test)]
    pub fn all_sig_ids(&self) -> BTreeSet<String> {
        let mut ids: BTreeSet<String> = self
            .people
            .values()
            .flatten()
            .map(|s| s.id.clone())
            .collect();
        ids.extend(
            self.groups
                .iter()
                .flat_map(|g| g.members.iter().map(|m| m.sig.id.clone())),
        );
        ids
    }

    #[cfg(test)]
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    #[cfg(test)]
    pub fn person_sigs(&self, person: &str) -> &[Sig] {
        self.people.get(person).map(Vec::as_slice).unwrap_or(&[])
    }
}

impl From<anyhow::Error> for FacesError {
    fn from(e: anyhow::Error) -> Self {
        FacesError::Io(e)
    }
}
