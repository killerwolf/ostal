//! Comptes nominatifs du serveur, rangés dans `comptes.json` (créés en ligne de commande ou
//! dans l'app Ostal Server). Les mots de passe sont hachés avec argon2id ; ils ne sont jamais
//! écrits ni journalisés.
//!
//! Migration : l'ancien compte unique (`compte.json`, version 2.0.0) devient le premier
//! utilisateur de `comptes.json`, avec le même identifiant interne, donc sans casser ses
//! sessions. `compte.json` n'est jamais modifié ni supprimé, et la migration ne se refait pas
//! une fois `comptes.json` écrit (elle est idempotente).
//!
//! Couper les sessions d'un utilisateur (nouveau mot de passe, désactivation) = augmenter son
//! « époque de session » : une session n'est valable que si elle porte l'époque actuelle de son
//! utilisateur. Le serveur relit `comptes.json` dès qu'il change, donc une commande lancée
//! pendant qu'il tourne (CLI, app) prend effet tout de suite.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::now;

/// Ancien fichier du compte unique (2.0.0) : lu pour la migration, jamais réécrit.
pub const FILE_NAME: &str = "compte.json";
/// Fichier des comptes nominatifs.
pub const USERS_FILE: &str = "comptes.json";
/// Longueur minimale d'un mot de passe.
pub const MIN_PASSWORD_LEN: usize = 10;
const MAX_PASSWORD_LEN: usize = 512;
const MAX_USERNAME_LEN: usize = 64;
const MAX_DISPLAY_NAME_LEN: usize = 64;

/// Rôle d'un utilisateur : ce qu'il ouvre est dans [`crate::rights`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Tout, y compris exporter les clés de la maison.
    Admin,
    /// L'usage de tous les jours : voir, commander, changer le mode.
    Member,
}

impl Role {
    /// En français, en minuscules : « administrateur », « membre ».
    pub fn label(self) -> &'static str {
        match self {
            Role::Admin => "administrateur",
            Role::Member => "membre",
        }
    }
}

/// Le champ `role` de `comptes.json`, écrit depuis la 2.0 et toujours « admin ». Les versions d'avant
/// les droits refusent tout autre mot, donc **tout le fichier** : personne ne pourrait plus se connecter
/// après un retour en arrière. Un membre se lit donc à côté, dans `member`, qu'elles ignorent.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum LegacyRole {
    #[default]
    Admin,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredUser {
    /// Identifiant interne aléatoire : les sessions s'y rattachent.
    id: String,
    /// Identifiant de connexion.
    username: String,
    #[serde(default)]
    display_name: String,
    /// Hachage argon2id au format PHC (sel et paramètres inclus).
    password_hash: String,
    #[serde(default)]
    role: LegacyRole,
    /// Un membre, pas un administrateur. Absent (tous les comptes d'avant les droits) : administrateur.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    member: bool,
    #[serde(default = "default_true")]
    active: bool,
    created: f64,
    /// Augmenté pour couper toutes les sessions de cet utilisateur.
    #[serde(default)]
    session_epoch: u64,
    /// Augmenté quand le mot de passe change : les jetons de raccourci et de widget et les agents
    /// d'IA portent la valeur de leur création, et ne valent plus dès qu'elle diffère. À part de
    /// `session_epoch`, qui bouge aussi à la désactivation (elle, réversible pour ces accès).
    #[serde(default)]
    access_epoch: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct UsersFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    users: Vec<StoredUser>,
    /// Quelqu'un a vu, sur le Mac, qui est administrateur (voir [`roles_to_review`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    roles_reviewed: bool,
}

impl StoredUser {
    fn is_active_admin(&self) -> bool {
        self.active && !self.member
    }
}

impl UsersFile {
    /// Un seul administrateur au plus : rien à revoir. Les suivants seront nommés exprès, la question
    /// ne se posera plus. À appeler avant de changer un rôle ou d'ajouter un compte. Les comptes
    /// désactivés comptent : réactivé, un ancien compte redeviendrait administrateur sans être choisi.
    fn settle_roles(&mut self) {
        if self.users.iter().filter(|u| !u.member).count() <= 1 {
            self.roles_reviewed = true;
        }
    }

    /// Ce compte est-il le seul administrateur actif ? Sans lui, plus personne n'aurait tous les droits.
    fn is_last_admin(&self, i: usize) -> bool {
        self.users[i].is_active_admin()
            && self.users.iter().filter(|u| u.is_active_admin()).count() <= 1
    }
}

/// Ancien format : `compte.json`.
#[derive(Deserialize)]
struct LegacyAccountFile {
    id: String,
    username: String,
    password_hash: String,
    created: f64,
}

/// Un utilisateur, sans son mot de passe.
#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub active: bool,
    pub created: f64,
    pub session_epoch: u64,
    pub access_epoch: u64,
}

impl From<&StoredUser> for User {
    fn from(u: &StoredUser) -> Self {
        User {
            id: u.id.clone(),
            username: u.username.clone(),
            display_name: if u.display_name.is_empty() {
                u.username.clone()
            } else {
                u.display_name.clone()
            },
            role: if u.member { Role::Member } else { Role::Admin },
            active: u.active,
            created: u.created,
            session_epoch: u.session_epoch,
            access_epoch: u.access_epoch,
        }
    }
}

/// Ce qu'une connexion réussie donne à la session qui s'ouvre.
#[derive(Clone, Debug, PartialEq)]
pub struct Granted {
    pub user_id: String,
    pub epoch: u64,
}

/// Résultat d'une vérification d'identifiants.
pub enum Verdict {
    /// Identifiants valides pour un compte actif.
    Valid(Granted),
    /// Mauvais identifiant, mauvais mot de passe, compte désactivé (ou aucun compte) : on ne
    /// distingue pas.
    Invalid,
}

fn hasher() -> Argon2<'static> {
    // argon2id, 19 Mio, 2 passes : le minimum conseillé par l'OWASP.
    Argon2::default()
}

fn new_salt() -> Result<SaltString> {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    SaltString::encode_b64(&bytes).map_err(|e| anyhow::anyhow!("sel invalide : {e}"))
}

fn hash_password(password: &str) -> Result<String> {
    Ok(hasher()
        .hash_password(password.as_bytes(), &new_salt()?)
        .map_err(|e| anyhow::anyhow!("hachage du mot de passe : {e}"))?
        .to_string())
}

/// Hachage factice pour vérifier un mot de passe même quand il n'y a pas de compte (ou que
/// l'identifiant est faux) : la réponse prend le même temps dans tous les cas.
fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        let mut secret = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut secret);
        hash_password(&hex::encode(secret)).unwrap_or_default()
    })
}

fn verify_hash(password: &str, phc: &str) -> bool {
    match PasswordHash::new(phc) {
        Ok(parsed) => hasher()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Égalité de deux textes en temps constant (on compare leurs empreintes, de même longueur).
fn same_text(a: &str, b: &str) -> bool {
    let (ha, hb) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    ha.ct_eq(&hb).into()
}

/// Clé de comparaison d'un identifiant : sans distinction de casse (un téléphone met souvent
/// une majuscule au premier caractère).
pub fn username_key(username: &str) -> String {
    username.to_lowercase()
}

fn new_id() -> String {
    let mut id = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut id);
    hex::encode(id)
}

/// Vérifie un nom d'utilisateur à la création.
pub fn check_username(username: &str) -> Result<()> {
    let ok = !username.is_empty()
        && username.chars().count() <= MAX_USERNAME_LEN
        && !username.chars().any(char::is_control)
        && username.trim() == username;
    if !ok {
        bail!("nom d'utilisateur invalide (1 à {MAX_USERNAME_LEN} caractères, sans espace en bordure ni caractère de contrôle)");
    }
    if looks_like_internal_id(username) {
        bail!("nom d'utilisateur invalide : 32 caractères hexadécimaux, la forme d'un identifiant interne");
    }
    Ok(())
}

/// Vérifie un nom affiché (le prénom que voient les autres dans la maison).
pub fn check_display_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.chars().count() <= MAX_DISPLAY_NAME_LEN
        && !name.chars().any(char::is_control)
        && name.trim() == name;
    if !ok {
        bail!("nom affiché invalide (1 à {MAX_DISPLAY_NAME_LEN} caractères, sans espace en bordure ni caractère de contrôle)");
    }
    Ok(())
}

/// Vérifie un mot de passe à la création ou au changement.
pub fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        bail!("mot de passe trop court ({MIN_PASSWORD_LEN} caractères au minimum)");
    }
    if password.len() > MAX_PASSWORD_LEN {
        bail!("mot de passe trop long");
    }
    Ok(())
}

/// Le verrou des modifications de `comptes.json`.
const LOCK_FILE: &str = "comptes.lock";

fn users_path(dir: &Path) -> PathBuf {
    dir.join(USERS_FILE)
}

fn legacy_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

/// Écrit `comptes.json` seulement s'il n'existe pas encore (lien dur : jamais d'écrasement,
/// même si un autre processus vient de l'écrire).
fn write_users_if_absent(dir: &Path, file: &UsersFile) -> Result<()> {
    let path = users_path(dir);
    let staged = dir.join("comptes.json.nouveau");
    let _ = std::fs::remove_file(&staged);
    super::write_secret(&staged, serde_json::to_string_pretty(file)?.as_bytes())?;
    let linked = std::fs::hard_link(&staged, &path);
    let _ = std::fs::remove_file(&staged);
    match linked {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e).with_context(|| format!("écriture de {}", path.display())),
    }
}

/// Lit les comptes. Sans `comptes.json`, migre l'ancien `compte.json` s'il existe (il reste en
/// place) ; sans l'un ni l'autre, la liste est vide.
fn read_users(dir: &Path) -> Result<UsersFile> {
    let path = users_path(dir);
    for _ in 0..2 {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                return serde_json::from_str(&text)
                    .with_context(|| format!("comptes illisibles dans {}", path.display()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("lecture de {}", path.display())),
        }
        let legacy = legacy_path(dir);
        let text = match std::fs::read_to_string(&legacy) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(UsersFile::default()),
            Err(e) => return Err(e).with_context(|| format!("lecture de {}", legacy.display())),
        };
        let old: LegacyAccountFile = serde_json::from_str(&text)
            .with_context(|| format!("compte illisible dans {}", legacy.display()))?;
        let migrated = UsersFile {
            version: 1,
            users: vec![StoredUser {
                id: old.id,
                display_name: old.username.clone(),
                username: old.username,
                password_hash: old.password_hash,
                role: LegacyRole::Admin,
                member: false,
                active: true,
                created: old.created,
                session_epoch: 0,
                access_epoch: 0,
            }],
            roles_reviewed: true,
        };
        write_users_if_absent(dir, &migrated)?;
        // On relit : si un autre processus a écrit `comptes.json` entre-temps, c'est lui qui fait foi.
    }
    bail!("comptes illisibles dans {}", path.display())
}

/// Verrou entre processus autour de chaque lecture-modification-écriture de `comptes.json`
/// (`serveur/comptes.lock`) : une commande `user add` lancée pendant qu'Ostal Server ajoute un
/// compte ne perd plus l'une des deux écritures. Le verrou tombe quand le fichier est fermé, même
/// si le processus s'arrête.
fn with_users_lock<T>(dir: &Path, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let path = dir.join(LOCK_FILE);
    let lock = options
        .open(&path)
        .with_context(|| format!("ouverture de {}", path.display()))?;
    lock.lock()
        .with_context(|| format!("verrou de {}", path.display()))?;
    let result = work();
    drop(lock);
    result
}

fn write_users(dir: &Path, file: &UsersFile) -> Result<()> {
    super::write_secret(
        &users_path(dir),
        serde_json::to_string_pretty(file)?.as_bytes(),
    )
}

fn find_index(file: &UsersFile, key: &str) -> Option<usize> {
    // L'identifiant interne d'abord : un identifiant de connexion ne peut pas lui ressembler (voir
    // `looks_like_internal_id`), donc jamais de collision.
    if let Some(i) = file.users.iter().position(|u| u.id == key) {
        return Some(i);
    }
    let wanted = username_key(key);
    file.users
        .iter()
        .position(|u| username_key(&u.username) == wanted)
}

/// Un identifiant interne est 32 caractères hexadécimaux : un identifiant de connexion qui en a la
/// forme est refusé à la création, pour ne jamais être pris pour l'identifiant d'un autre compte.
fn looks_like_internal_id(s: &str) -> bool {
    s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Les utilisateurs de `dir` (migre l'ancien compte au passage).
pub fn list(dir: &Path) -> Result<Vec<User>> {
    Ok(read_users(dir)?.users.iter().map(User::from).collect())
}

/// L'identifiant du premier utilisateur (le plus ancien : celui de l'ancien `compte.json` après
/// migration), **en lecture seule** : rien n'est migré ni écrit. Les jetons et abonnements d'avant
/// les comptes nominatifs lui reviennent.
pub fn first_user_id(dir: &Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(users_path(dir)) {
        let file: UsersFile = serde_json::from_str(&text).ok()?;
        return file.users.first().map(|u| u.id.clone());
    }
    let text = std::fs::read_to_string(legacy_path(dir)).ok()?;
    serde_json::from_str::<LegacyAccountFile>(&text)
        .ok()
        .map(|old| old.id)
}

/// L'époque d'accès actuelle de cette personne (augmentée par un nouveau mot de passe), **en
/// lecture seule**. `Ok(None)` : ce compte n'existe pas ; `Err` : les comptes ne se lisent pas, on
/// ne sait donc rien.
pub fn access_epoch_of(dir: &Path, user_id: &str) -> Result<Option<u64>> {
    let path = users_path(dir);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let file: UsersFile = serde_json::from_str(&text)
                .with_context(|| format!("comptes illisibles dans {}", path.display()))?;
            Ok(file
                .users
                .iter()
                .find(|u| u.id == user_id)
                .map(|u| u.access_epoch))
        }
        // Pas encore migré : l'ancien compte unique n'a jamais changé d'époque.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok((first_user_id(dir).as_deref() == Some(user_id)).then_some(0))
        }
        Err(e) => Err(e).with_context(|| format!("lecture de {}", path.display())),
    }
}

/// Un accès créé à l'époque `epoch` vaut-il encore ? Non si le mot de passe a changé depuis, et non
/// si les comptes ne se lisent pas. Un compte inconnu relève de [`AccountStore::is_active`].
pub fn access_is_current(dir: &Path, user_id: &str, epoch: u64) -> bool {
    match access_epoch_of(dir, user_id) {
        Ok(Some(now)) => now == epoch,
        Ok(None) => true,
        Err(e) => {
            log::error!("accès refusé, comptes non lus : {e:#}");
            false
        }
    }
}

/// Cet accès est-il **à coup sûr** périmé (comptes lus, compte trouvé, autre époque) ? Seule cette
/// preuve permet de l'effacer : un fichier illisible n'efface rien.
pub fn access_is_stale(dir: &Path, user_id: &str, epoch: u64) -> bool {
    matches!(access_epoch_of(dir, user_id), Ok(Some(now)) if now != epoch)
}

/// Un compte existe-t-il (comptes nominatifs ou ancien compte) ? Lecture seule.
pub fn any_account_file(dir: &Path) -> bool {
    users_path(dir).is_file() || legacy_path(dir).is_file()
}

/// Ajoute un membre. `display_name` vaut par défaut l'identifiant. Voir [`add_as`].
pub fn add(dir: &Path, username: &str, display_name: Option<&str>, password: &str) -> Result<User> {
    add_as(dir, username, display_name, password, Role::Member)
}

/// Ajoute un utilisateur avec ce rôle. S'il n'y a aucun administrateur actif (le tout premier
/// compte), il est administrateur quoi qu'on demande.
pub fn add_as(
    dir: &Path,
    username: &str,
    display_name: Option<&str>,
    password: &str,
    role: Role,
) -> Result<User> {
    check_username(username)?;
    let display_name = display_name.unwrap_or(username);
    check_display_name(display_name)?;
    check_password(password)?;
    let hash = hash_password(password)?;
    with_users_lock(dir, || {
        let mut file = read_users(dir)?;
        if find_index(&file, username).is_some() {
            bail!("l'identifiant « {username} » est déjà pris");
        }
        let first = !file.users.iter().any(StoredUser::is_active_admin);
        file.settle_roles();
        let user = StoredUser {
            id: new_id(),
            username: username.to_string(),
            display_name: display_name.to_string(),
            password_hash: hash,
            role: LegacyRole::Admin,
            member: role == Role::Member && !first,
            active: true,
            created: now(),
            session_epoch: 0,
            access_epoch: 0,
        };
        let out = User::from(&user);
        file.version = 1;
        file.users.push(user);
        write_users(dir, &file)?;
        Ok(out)
    })
}

/// Définit un nouveau mot de passe (`key` : identifiant de connexion ou identifiant interne) et
/// coupe tout ce qui avait été ouvert avec l'ancien : ses sessions, ses raccourcis, son widget et
/// ses agents d'IA. Une seule écriture coupe tout (les époques) ; le ménage des entrées mortes suit.
pub fn set_password(dir: &Path, key: &str, password: &str) -> Result<User> {
    check_password(password)?;
    let hash = hash_password(password)?;
    let user = with_users_lock(dir, || {
        let mut file = read_users(dir)?;
        let i = find_index(&file, key).with_context(|| format!("aucun compte « {key} »"))?;
        file.users[i].password_hash = hash;
        file.users[i].session_epoch += 1;
        file.users[i].access_epoch += 1;
        let out = User::from(&file.users[i]);
        write_users(dir, &file)?;
        Ok(out)
    })?;
    // Les jetons de `jetons.json`, eux, sont effacés par le serveur (il les garde en mémoire).
    if let Err(e) = super::agent_tokens::purge_stale(dir) {
        log::warn!("agents d'IA périmés (déjà refusés) non effacés : {e:#}");
    }
    Ok(user)
}

/// Donne un rôle à un compte. Le dernier administrateur actif ne peut pas devenir membre. Ses
/// connexions restent ouvertes : les droits sont relus à chaque demande.
pub fn set_role(dir: &Path, key: &str, role: Role) -> Result<User> {
    with_users_lock(dir, || {
        let mut file = read_users(dir)?;
        let i = find_index(&file, key).with_context(|| format!("aucun compte « {key} »"))?;
        let member = role == Role::Member;
        if file.users[i].member != member {
            if member && file.is_last_admin(i) {
                bail!("c'est le dernier administrateur actif : nommez-en un autre d'abord");
            }
            file.settle_roles();
            file.users[i].member = member;
            write_users(dir, &file)?;
        }
        Ok(User::from(&file.users[i]))
    })
}

/// Faut-il montrer sur le Mac qui est administrateur ? Oui après la mise à jour qui apporte les
/// droits, s'il y a plusieurs comptes : tous y restent administrateurs, pour n'enfermer personne
/// dehors. Non si le deuxième administrateur a été nommé exprès. Oui de nouveau si une version d'avant les droits a réécrit le fichier : elle efface les
/// rôles, et tout le monde redevient administrateur.
pub fn roles_to_review(dir: &Path) -> Result<bool> {
    let file = read_users(dir)?;
    let admins = file.users.iter().filter(|u| u.is_active_admin()).count();
    Ok(!file.roles_reviewed && admins > 1)
}

/// Quelqu'un a choisi, sur le Mac, qui est administrateur.
pub fn mark_roles_reviewed(dir: &Path) -> Result<()> {
    with_users_lock(dir, || {
        let mut file = read_users(dir)?;
        file.roles_reviewed = true;
        write_users(dir, &file)
    })
}

/// Désactive ou réactive un compte. Désactiver coupe toutes ses sessions ; le dernier compte
/// actif ne peut pas être désactivé (plus personne ne pourrait se connecter), ni le dernier
/// administrateur actif.
pub fn set_active(dir: &Path, key: &str, active: bool) -> Result<User> {
    with_users_lock(dir, || {
        let mut file = read_users(dir)?;
        let i = find_index(&file, key).with_context(|| format!("aucun compte « {key} »"))?;
        if file.users[i].active == active {
            return Ok(User::from(&file.users[i]));
        }
        if !active && file.users.iter().filter(|u| u.active).count() <= 1 {
            bail!("c'est le dernier compte actif : le désactiver empêcherait toute connexion");
        }
        if !active && file.is_last_admin(i) {
            bail!("c'est le dernier administrateur actif : nommez-en un autre d'abord");
        }
        file.users[i].active = active;
        if !active {
            file.users[i].session_epoch += 1;
        }
        let out = User::from(&file.users[i]);
        write_users(dir, &file)?;
        Ok(out)
    })
}

/// Crée le premier compte (première installation, `create-account`) ou, avec `replace`,
/// remplace **tous** les comptes par celui-là et annule toutes les sessions. Retourne `true`
/// si des comptes existaient déjà. Pour en ajouter d'autres : `add`.
pub fn create(dir: &Path, username: &str, password: &str, replace: bool) -> Result<bool> {
    check_username(username)?;
    check_password(password)?;
    let hash = hash_password(password)?;
    with_users_lock(dir, || {
        let existed = match read_users(dir) {
            Ok(file) => !file.users.is_empty(),
            // Un fichier abîmé ne doit pas empêcher de repartir de zéro avec --replace.
            Err(_) if replace => true,
            Err(e) => return Err(e),
        };
        if existed && !replace {
            bail!("un compte existe déjà ; ajoutez les suivants avec « ostal-server user add », ou utilisez --replace pour tout remplacer (les sessions ouvertes seront fermées)");
        }
        let file = UsersFile {
            version: 1,
            users: vec![StoredUser {
                id: new_id(),
                username: username.to_string(),
                display_name: username.to_string(),
                password_hash: hash,
                role: LegacyRole::Admin,
                member: false,
                active: true,
                created: now(),
                session_epoch: 0,
                access_epoch: 0,
            }],
            roles_reviewed: true,
        };
        write_users(dir, &file)?;
        // Les anciennes sessions ne correspondent plus à aucun compte : on les retire aussi du
        // disque.
        if existed {
            let _ = std::fs::remove_file(dir.join(super::sessions::FILE_NAME));
        }
        Ok(existed)
    })
}

/// Après un `--replace` : combien de jetons de raccourci et d'abonnements aux notifications
/// appartenaient aux anciens comptes (`old_ids`) et restent dans `jetons.json` et `push.json`.
/// Ils ne servent plus à rien : le serveur refuse tout jeton, et ignore tout abonnement, dont le
/// propriétaire n'existe plus. On ne les retire pas d'ici, car un serveur qui tourne garde ces
/// fichiers en mémoire et les réécrirait. Lecture seule.
pub fn orphans_of(dir: &Path, old_ids: &[String]) -> (usize, usize) {
    let count = |file: &str, key: &str| -> usize {
        std::fs::read_to_string(dir.join(file))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|json| json.get(key).and_then(|v| v.as_array()).cloned())
            .map(|items| {
                items
                    .iter()
                    .filter(|item| {
                        item.get("user_id")
                            .and_then(|u| u.as_str())
                            .is_some_and(|u| old_ids.iter().any(|old| old == u))
                    })
                    .count()
            })
            .unwrap_or(0)
    };
    (
        count(super::user_tokens::FILE, "tokens"),
        count(crate::push::store::FILE, "subscriptions"),
    )
}

/// (date de modification, taille, inode) : change à chaque écriture de `comptes.json`. Chaque
/// écriture renomme un fichier neuf, donc l'inode change même si la date et la taille restent.
type Stamp = (SystemTime, u64, u64);

fn stamp_of(path: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len(), meta.ino()))
}

#[derive(Default)]
struct Cache {
    users: Vec<StoredUser>,
    stamp: Option<Stamp>,
}

/// Accès aux comptes pour le serveur. `comptes.json` est relu dès qu'il change : un compte créé,
/// désactivé ou au mot de passe changé pendant que le serveur tourne est pris en compte tout de
/// suite.
pub struct AccountStore {
    dir: PathBuf,
    cache: Mutex<Cache>,
}

impl AccountStore {
    pub fn open(dir: &Path) -> Result<Self> {
        // L'empreinte d'abord : une écriture pendant la lecture fera relire, jamais garder l'ancien.
        let stamp = stamp_of(&users_path(dir));
        let file = read_users(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            cache: Mutex::new(Cache {
                users: file.users,
                stamp,
            }),
        })
    }

    fn with_users<T>(&self, f: impl FnOnce(&[StoredUser]) -> T) -> T {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = stamp_of(&users_path(&self.dir));
        if stamp.is_none() || stamp != cache.stamp {
            match read_users(&self.dir) {
                Ok(file) => {
                    cache.users = file.users;
                    // Celle d'avant la lecture (voir `open`).
                    cache.stamp = stamp;
                }
                // Fichier illisible : on garde les comptes connus plutôt que d'ouvrir ou de
                // fermer l'accès au hasard.
                Err(e) => log::error!("comptes non relus : {e:#}"),
            }
        }
        f(&cache.users)
    }

    /// Le dossier `serveur/` dont les comptes sont lus (les autres fichiers de sécurité y vivent aussi).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn exists(&self) -> bool {
        self.with_users(|users| !users.is_empty())
    }

    /// Les utilisateurs, mots de passe exclus.
    pub fn users(&self) -> Vec<User> {
        self.with_users(|users| users.iter().map(User::from).collect())
    }

    /// Ce compte, s'il existe.
    pub fn user(&self, user_id: &str) -> Option<User> {
        self.with_users(|users| users.iter().find(|u| u.id == user_id).map(User::from))
    }

    /// Ce compte existe-t-il et est-il actif ? (Les jetons de raccourci d'un compte désactivé
    /// cessent de marcher.)
    pub fn is_active(&self, user_id: &str) -> bool {
        self.with_users(|users| users.iter().any(|u| u.id == user_id && u.active))
    }

    /// Le compte qui porte cet identifiant de connexion : (identifiant interne, nom affiché). Pour
    /// le journal d'audit ; ni mot de passe ni état n'en sortent.
    pub fn find_by_username(&self, username: &str) -> Option<(String, String)> {
        let wanted = username_key(username);
        self.with_users(|users| {
            users
                .iter()
                .find(|u| username_key(&u.username) == wanted)
                .map(|u| (u.id.clone(), User::from(u).display_name))
        })
    }

    /// Le nom affiché d'un compte (pour le journal technique).
    pub fn display_name(&self, user_id: &str) -> Option<String> {
        self.with_users(|users| {
            users
                .iter()
                .find(|u| u.id == user_id)
                .map(|u| User::from(u).display_name)
        })
    }

    /// Cette session (utilisateur et époque) vaut-elle encore : compte existant, actif, et
    /// sessions non coupées depuis ?
    pub fn is_current(&self, user_id: &str, epoch: u64) -> bool {
        self.with_users(|users| {
            users
                .iter()
                .any(|u| u.id == user_id && u.active && u.session_epoch == epoch)
        })
    }

    /// Vérifie des identifiants. Opération coûteuse (argon2) : à lancer hors du runtime.
    /// Dans tous les cas, un hachage est calculé et les comparaisons sont à temps constant.
    pub fn verify(&self, username: &str, password: &str) -> Verdict {
        let wanted = username_key(username);
        let found = self.with_users(|users| {
            let mut found: Option<StoredUser> = None;
            for u in users {
                if same_text(&wanted, &username_key(&u.username)) {
                    found = Some(u.clone());
                }
            }
            found
        });
        let password_ok = match &found {
            Some(u) => verify_hash(password, &u.password_hash),
            None => verify_hash(password, dummy_hash()),
        };
        match found {
            Some(u) if password_ok && u.active => Verdict::Valid(Granted {
                user_id: u.id,
                epoch: u.session_epoch,
            }),
            _ => Verdict::Invalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW: &str = "un-mot-de-passe-solide";

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mhd-account-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn granted(v: Verdict) -> Granted {
        match v {
            Verdict::Valid(g) => g,
            Verdict::Invalid => panic!("identifiants refusés"),
        }
    }

    #[test]
    fn simultaneous_additions_do_not_lose_each_other() {
        let dir = temp("verrou");
        create(&dir, "hamdi", PW, false).unwrap();
        let workers: Vec<_> = (0..6)
            .map(|i| {
                let dir = dir.clone();
                std::thread::spawn(move || add(&dir, &format!("user{i}"), None, PW).unwrap())
            })
            .collect();
        for w in workers {
            w.join().unwrap();
        }
        assert_eq!(list(&dir).unwrap().len(), 7);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replacing_counts_what_the_old_accounts_leave_behind() {
        let dir = temp("orphelins");
        create(&dir, "hamdi", PW, false).unwrap();
        let old: Vec<String> = list(&dir).unwrap().into_iter().map(|u| u.id).collect();
        std::fs::write(
            dir.join(super::super::user_tokens::FILE),
            format!(
                "{{\"version\":1,\"tokens\":[{{\"user_id\":\"{}\"}},{{\"user_id\":\"autre\"}}]}}",
                old[0]
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join(crate::push::store::FILE),
            format!("{{\"subscriptions\":[{{\"user_id\":\"{}\"}}]}}", old[0]),
        )
        .unwrap();
        assert_eq!(orphans_of(&dir, &old), (1, 1));
        assert_eq!(orphans_of(&dir, &["rien".to_string()]), (0, 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn create_verify_and_replace() {
        let dir = temp("cr");
        let store = AccountStore::open(&dir).unwrap();
        assert!(!store.exists());
        assert!(matches!(
            store.verify("hamdi", "n'importe quoi"),
            Verdict::Invalid
        ));

        assert!(!create(&dir, "hamdi", PW, false).unwrap());
        // Le serveur déjà ouvert voit le compte créé après coup.
        assert!(store.exists());
        let first = granted(store.verify("hamdi", PW));
        assert!(matches!(
            store.verify("hamdi", "un-mot-de-passe-faux"),
            Verdict::Invalid
        ));
        assert!(matches!(store.verify("autre", PW), Verdict::Invalid));
        // Sans distinction de casse.
        assert!(matches!(store.verify("Hamdi", PW), Verdict::Valid(_)));

        // La création suivante est refusée sans --replace.
        assert!(create(&dir, "autre", "un-autre-mot-de-passe", false).is_err());
        assert!(create(&dir, "autre", "un-autre-mot-de-passe", true).unwrap());
        let fresh = AccountStore::open(&dir).unwrap();
        let second = granted(fresh.verify("autre", "un-autre-mot-de-passe"));
        assert_ne!(second.user_id, first.user_id);
        assert!(matches!(fresh.verify("hamdi", PW), Verdict::Invalid));
        assert!(!fresh.is_current(&first.user_id, first.epoch));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn password_is_hashed_and_file_private() {
        let dir = temp("hash");
        create(&dir, "hamdi", PW, false).unwrap();
        let text = std::fs::read_to_string(dir.join(USERS_FILE)).unwrap();
        assert!(!text.contains(PW));
        assert!(text.contains("$argon2id$"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(USERS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn weak_input_is_refused() {
        let dir = temp("weak");
        assert!(create(&dir, "hamdi", "court", false).is_err());
        assert!(create(&dir, "", PW, false).is_err());
        assert!(create(&dir, " hamdi", PW, false).is_err());
        assert!(add(&dir, "sam", Some(""), PW).is_err());
        assert!(!dir.join(USERS_FILE).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn several_users_each_with_their_own_password() {
        let dir = temp("multi");
        create(&dir, "hamdi", PW, false).unwrap();
        let sam = add(&dir, "sam", Some("Sam"), "le-mot-de-passe-de-sam").unwrap();
        assert_eq!(sam.display_name, "Sam");
        assert_eq!(sam.role, Role::Member);
        // Identifiant déjà pris, quelle que soit la casse.
        assert!(add(&dir, "SAM", None, PW).is_err());
        let store = AccountStore::open(&dir).unwrap();
        assert_eq!(store.users().len(), 2);
        assert_eq!(
            granted(store.verify("sam", "le-mot-de-passe-de-sam")).user_id,
            sam.id
        );
        assert!(matches!(store.verify("sam", PW), Verdict::Invalid));
        assert!(matches!(
            store.verify("hamdi", "le-mot-de-passe-de-sam"),
            Verdict::Invalid
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn password_change_and_disable_cut_sessions_of_that_user_only() {
        let dir = temp("cut");
        create(&dir, "hamdi", PW, false).unwrap();
        add(&dir, "sam", None, "le-mot-de-passe-de-sam").unwrap();
        let store = AccountStore::open(&dir).unwrap();
        let h = granted(store.verify("hamdi", PW));
        let s = granted(store.verify("sam", "le-mot-de-passe-de-sam"));
        assert!(store.is_current(&h.user_id, h.epoch));
        assert!(store.is_current(&s.user_id, s.epoch));

        // Le serveur ouvert voit le changement fait par une autre commande.
        set_password(&dir, "sam", "un-nouveau-mot-de-passe").unwrap();
        assert!(
            !store.is_current(&s.user_id, s.epoch),
            "sessions de Sam coupées"
        );
        assert!(
            store.is_current(&h.user_id, h.epoch),
            "celles de Hamdi intactes"
        );
        assert!(matches!(
            store.verify("sam", "le-mot-de-passe-de-sam"),
            Verdict::Invalid
        ));
        let s2 = granted(store.verify("sam", "un-nouveau-mot-de-passe"));
        assert!(store.is_current(&s2.user_id, s2.epoch));

        set_active(&dir, "sam", false).unwrap();
        assert!(!store.is_current(&s2.user_id, s2.epoch));
        assert!(
            matches!(
                store.verify("sam", "un-nouveau-mot-de-passe"),
                Verdict::Invalid
            ),
            "un compte désactivé ne se connecte plus"
        );
        set_active(&dir, "sam", true).unwrap();
        let s3 = granted(store.verify("sam", "un-nouveau-mot-de-passe"));
        assert_ne!(
            s3.epoch, s2.epoch,
            "la réactivation ne ressuscite pas les anciennes sessions"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_last_active_account_cannot_be_disabled() {
        let dir = temp("last");
        create(&dir, "hamdi", PW, false).unwrap();
        assert!(set_active(&dir, "hamdi", false).is_err());
        add_as(&dir, "sam", None, PW, Role::Admin).unwrap();
        set_active(&dir, "hamdi", false).unwrap();
        assert!(set_active(&dir, "sam", false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Données à la forme de la 2.0.0 (factices).
    fn write_legacy(dir: &Path, id: &str) {
        let file = serde_json::json!({
            "version": 1,
            "id": id,
            "username": "Hamdi",
            "password_hash": hash_password(PW).unwrap(),
            "created": 1_700_000_000.0,
        });
        std::fs::write(
            dir.join(FILE_NAME),
            serde_json::to_string_pretty(&file).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn legacy_account_becomes_the_first_user_without_touching_the_old_file() {
        let dir = temp("legacy");
        write_legacy(&dir, "0123456789abcdef0123456789abcdef");
        let before = std::fs::read(dir.join(FILE_NAME)).unwrap();
        assert!(!dir.join(USERS_FILE).exists());

        let store = AccountStore::open(&dir).unwrap();
        let g = granted(store.verify("hamdi", PW));
        // Même identifiant interne : les sessions existantes restent valables.
        assert_eq!(g.user_id, "0123456789abcdef0123456789abcdef");
        assert!(store.is_current(&g.user_id, 0));
        let users = store.users();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].display_name, "Hamdi");
        assert!(users[0].active && users[0].role == Role::Admin);

        // L'ancien fichier est intact ; le nouveau est écrit à côté, en 0600.
        assert_eq!(std::fs::read(dir.join(FILE_NAME)).unwrap(), before);
        assert!(dir.join(USERS_FILE).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(USERS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // Idempotente : rouvrir ne change rien, et une modification faite ensuite n'est pas
        // défaite par un retour au vieux fichier.
        add(&dir, "sam", None, PW).unwrap();
        let again = AccountStore::open(&dir).unwrap();
        assert_eq!(again.users().len(), 2);
        assert_eq!(std::fs::read(dir.join(FILE_NAME)).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_username_cannot_look_like_an_internal_id() {
        assert!(check_username("sam").is_ok());
        assert!(check_username(&"a1".repeat(16)).is_err());
        assert!(check_username(&"a1".repeat(15)).is_ok());
    }

    #[test]
    fn migration_works_when_a_cli_runs_first() {
        let dir = temp("legacy-cli");
        write_legacy(&dir, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        // `user add` lancé avant que le serveur ne démarre : migre puis ajoute.
        add(&dir, "sam", None, PW).unwrap();
        let users = list(&dir).unwrap();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].id, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `comptes.json` tel que la 2.2.0 l'écrit : trois comptes, tous « admin », dont un désactivé.
    fn write_v220(dir: &Path) {
        create(dir, "hamdi", PW, false).unwrap();
        let hash = read_users(dir).unwrap().users[0].password_hash.clone();
        let user = |id: &str, name: &str, active: bool| {
            serde_json::json!({
                "id": id, "username": name, "display_name": name, "password_hash": hash,
                "role": "admin", "active": active, "created": 1.0,
                "session_epoch": 0, "access_epoch": 0,
            })
        };
        let file = serde_json::json!({"version": 1, "users": [
            user("a1", "Hamdi", true), user("b2", "Lea", true), user("c3", "Tom", false),
        ]});
        std::fs::write(dir.join(USERS_FILE), file.to_string()).unwrap();
    }

    /// Deux personnes se retirent le rôle l'une à l'autre au même instant : une seule y arrive.
    #[test]
    fn simultaneous_demotions_leave_one_administrator() {
        let dir = temp("roles-ensemble");
        add(&dir, "a", None, PW).unwrap();
        add_as(&dir, "b", None, PW, Role::Admin).unwrap();
        let store = AccountStore::open(&dir).unwrap();
        for _ in 0..20 {
            let done = std::thread::scope(|s| {
                let run = |who: &'static str| {
                    let dir = &dir;
                    s.spawn(move || set_role(dir, who, Role::Member).is_ok())
                };
                let (a, b) = (run("a"), run("b"));
                while !(a.is_finished() && b.is_finished()) {
                    store.users();
                }
                [a.join().unwrap(), b.join().unwrap()]
            });
            assert_eq!(done.iter().filter(|ok| **ok).count(), 1);
            // Le serveur voit le même rôle que le fichier, sans attendre une autre écriture.
            let roles = |users: Vec<User>| users.iter().map(|u| u.role).collect::<Vec<_>>();
            assert_eq!(roles(store.users()), roles(list(&dir).unwrap()));
            set_role(&dir, "a", Role::Admin).unwrap();
            set_role(&dir, "b", Role::Admin).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn after_the_update_everybody_stays_an_administrator_until_someone_chooses() {
        let dir = temp("roles-220");
        write_v220(&dir);
        let store = AccountStore::open(&dir).unwrap();
        assert!(store.users().iter().all(|u| u.role == Role::Admin));
        granted(store.verify("Lea", PW));
        assert!(store.is_current("b2", 0), "les sessions ouvertes tiennent");
        assert!(roles_to_review(&dir).unwrap());

        assert_eq!(
            set_role(&dir, "lea", Role::Member).unwrap().role,
            Role::Member
        );
        assert_eq!(store.user("b2").unwrap().role, Role::Member);
        assert!(
            store.is_current("b2", 0),
            "changer de rôle ne déconnecte pas"
        );
        assert!(
            !roles_to_review(&dir).unwrap(),
            "un seul administrateur actif"
        );
        set_role(&dir, "lea", Role::Admin).unwrap();
        // Tom, désactivé, n'a pas été choisi : la question reste, jusqu'à « J'ai choisi ».
        assert!(roles_to_review(&dir).unwrap());
        mark_roles_reviewed(&dir).unwrap();
        assert!(
            !roles_to_review(&dir).unwrap(),
            "choix fait, même à plusieurs"
        );
        // Un compte ajouté ensuite ne repose pas la question.
        add_as(&dir, "ana", None, PW, Role::Admin).unwrap();
        assert!(!roles_to_review(&dir).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Un ancien compte désactivé n'a pas été choisi : le réactiver pose la question.
    #[test]
    fn an_old_disabled_administrator_is_still_to_review_when_reactivated() {
        let dir = temp("roles-reactive");
        write_v220(&dir);
        set_active(&dir, "lea", false).unwrap();
        assert!(!roles_to_review(&dir).unwrap(), "un seul actif");
        add(&dir, "sam", None, PW).unwrap();
        set_active(&dir, "tom", true).unwrap();
        assert!(roles_to_review(&dir).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Revenir à la 2.2.0 : elle lit le fichier (son `role` ne connaît que « admin »). Si elle le
    /// réécrit, les rôles s'effacent : tout le monde redevient administrateur, et on le redemande.
    #[test]
    fn version_2_2_0_still_reads_the_file_and_locks_nobody_out() {
        #[derive(Clone, Copy, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum OldRole {
            Admin,
        }
        #[derive(Serialize, Deserialize)]
        struct OldUser {
            id: String,
            username: String,
            display_name: String,
            password_hash: String,
            role: OldRole,
            active: bool,
            created: f64,
            session_epoch: u64,
            access_epoch: u64,
        }
        #[derive(Serialize, Deserialize)]
        struct OldFile {
            version: u32,
            users: Vec<OldUser>,
        }
        let dir = temp("roles-retour");
        write_v220(&dir);
        set_role(&dir, "lea", Role::Member).unwrap();
        add(&dir, "sam", None, PW).unwrap();
        mark_roles_reviewed(&dir).unwrap();
        let path = dir.join(USERS_FILE);
        let old: OldFile = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(old.users.len(), 4);
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(list(&dir).unwrap().iter().all(|u| u.role == Role::Admin));
        assert!(roles_to_review(&dir).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn there_is_always_an_active_administrator() {
        let dir = temp("roles-dernier");
        // Le premier compte est administrateur, même demandé « membre ».
        assert_eq!(add(&dir, "hamdi", None, PW).unwrap().role, Role::Admin);
        assert!(
            !roles_to_review(&dir).unwrap(),
            "rien à revoir sur une maison neuve"
        );
        assert_eq!(add(&dir, "sam", None, PW).unwrap().role, Role::Member);
        for refused in [
            set_role(&dir, "hamdi", Role::Member),
            set_active(&dir, "hamdi", false),
        ] {
            let why = format!("{:#}", refused.unwrap_err());
            assert!(why.contains("dernier administrateur"), "{why}");
        }
        // Un administrateur désactivé ne compte pas.
        set_role(&dir, "sam", Role::Admin).unwrap();
        set_active(&dir, "sam", false).unwrap();
        assert!(set_role(&dir, "hamdi", Role::Member).is_err());
        set_active(&dir, "sam", true).unwrap();
        assert_eq!(
            set_role(&dir, "hamdi", Role::Member).unwrap().role,
            Role::Member
        );
        assert!(set_role(&dir, "sam", Role::Member).is_err());
        // `create-account --replace` : un seul compte, administrateur.
        create(&dir, "neuf", PW, true).unwrap();
        assert_eq!(list(&dir).unwrap()[0].role, Role::Admin);
        assert!(set_role(&dir, "inconnu", Role::Admin).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
