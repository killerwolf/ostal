//! Les droits d'un compte : **administrateur** ou **membre**.
//!
//! Chaque route qui modifie la maison demande `can(personne, capacité)` avant d'agir ; la table de
//! `tests/rights.rs` les liste toutes. Un administrateur a toutes les capacités. Un membre a celles de
//! tous les jours ([`Capability::for_member`]) ; tout le reste répond `forbidden`.
//!
//! Le rôle est relu dans `comptes.json` à chaque demande : le changer sur le Mac prend effet tout de
//! suite, sans couper les connexions. Un compte inconnu, désactivé ou illisible n'a aucun droit.
//!
//! Ne passent pas par ici ce qui ne concerne que la personne elle-même (ses connexions, ses
//! raccourcis, ses abonnements aux notifications), ni les lectures. Une lecture, pourtant, cache à un
//! membre les adresses de webhook des règles : elles portent souvent une clé ([`hide_webhooks`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::OnceLock;

use crate::security::account::{AccountStore, Role};

/// Ce qu'un compte peut faire dans la maison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Voir la maison (état, plan, caméras).
    View,
    /// Commander les équipements (allumer, éteindre, volets) et réessayer de les joindre.
    ControlDevices,
    /// Changer le mode de la maison (et déclarer sa présence, qui peut le changer).
    ChangeMode,
    /// Modifier le plan et la personnalisation des équipements.
    EditPlan,
    /// Modifier les automatisations (et le réglage commun des notifications).
    EditAutomations,
    /// Appairer ou retirer un équipement.
    Pair,
    /// Exporter ou importer une sauvegarde.
    ExportImport,
    /// Gérer les comptes (créer, désactiver, changer un mot de passe).
    ManageAccounts,
    /// Lire le journal d'audit.
    ReadJournal,
    /// Ancien droit de régler les extensions par l'API : gardé pour les droits enregistrés, il ne donne
    /// plus rien (les extensions se règlent seulement dans Ostal Server, sur le Mac).
    ManageExtensions,
    /// Effacer ce qui s'est passé : l'historique d'un équipement, un événement de caméra.
    EraseRecords,
    /// Nommer, corriger et oublier les visages des autres (chacun gère toujours le sien).
    ManageFaces,
    /// Avoir des agents d'IA : en créer, et que leurs jetons marchent.
    UseAgents,
}

impl Capability {
    /// Toutes les capacités.
    pub const ALL: [Capability; 13] = [
        Capability::View,
        Capability::ControlDevices,
        Capability::ChangeMode,
        Capability::EditPlan,
        Capability::EditAutomations,
        Capability::Pair,
        Capability::ExportImport,
        Capability::ManageAccounts,
        Capability::ReadJournal,
        Capability::ManageExtensions,
        Capability::EraseRecords,
        Capability::ManageFaces,
        Capability::UseAgents,
    ];

    /// Un membre a-t-il ce droit ? Liste fermée : une capacité ajoutée doit être rangée ici.
    pub fn for_member(self) -> bool {
        match self {
            Capability::View | Capability::ControlDevices | Capability::ChangeMode => true,
            Capability::EditPlan
            | Capability::EditAutomations
            | Capability::Pair
            | Capability::ExportImport
            | Capability::ManageAccounts
            | Capability::ReadJournal
            | Capability::ManageExtensions
            | Capability::EraseRecords
            | Capability::ManageFaces
            | Capability::UseAgents => false,
        }
    }

    fn bit(self) -> u16 {
        1 << Capability::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// D'où viennent les rôles.
#[derive(Default)]
enum Roles {
    /// Pas de comptes (essais d'un seul morceau) : tout est permis.
    #[default]
    Everyone,
    /// Le dossier `serveur/` : ses comptes, ouverts à la première question.
    Accounts(PathBuf, OnceLock<AccountStore>),
    /// Le dossier des comptes est inutilisable : personne n'a de droit.
    Nobody,
}

/// Les droits de la maison. Les tests peuvent en plus retirer une capacité à tout le monde (`deny`)
/// pour prouver qu'une route la demande ; rien en production ne s'en sert.
#[derive(Default)]
pub struct Rights {
    roles: Roles,
    denied: AtomicU16,
}

impl Rights {
    /// Tout est permis à tous : pour les essais sans comptes.
    pub fn new() -> Rights {
        Rights::default()
    }

    /// Les droits selon les comptes de `serveur/` ; `None` (dossier inutilisable) : aucun.
    pub fn of_accounts(server_dir: Option<&Path>) -> Rights {
        Rights {
            roles: server_dir.map_or(Roles::Nobody, |dir| {
                Roles::Accounts(dir.to_path_buf(), OnceLock::new())
            }),
            denied: AtomicU16::default(),
        }
    }

    /// Le rôle de cette personne. `None` : inconnue, désactivée, ou comptes illisibles.
    pub fn role(&self, user_id: &str) -> Option<Role> {
        let accounts = match &self.roles {
            Roles::Everyone => return Some(Role::Admin),
            Roles::Nobody => return None,
            Roles::Accounts(dir, opened) => match opened.get() {
                Some(accounts) => accounts,
                None => match AccountStore::open(dir) {
                    Ok(accounts) => opened.get_or_init(|| accounts),
                    Err(e) => {
                        log::error!("droits refusés, comptes non lus : {e:#}");
                        return None;
                    }
                },
            },
        };
        accounts.user(user_id).filter(|u| u.active).map(|u| u.role)
    }

    /// `true` si la personne (son identifiant de compte) peut faire cela.
    pub fn can(&self, user_id: &str, capability: Capability) -> bool {
        self.denied.load(Ordering::Relaxed) & capability.bit() == 0
            && self.role(user_id).is_some_and(|role| match role {
                Role::Admin => true,
                Role::Member => capability.for_member(),
            })
    }

    /// Cette personne voit-elle les adresses de webhook des règles ? Qui les modifie, seulement.
    pub fn sees_webhooks(&self, user_id: &str) -> bool {
        self.can(user_id, Capability::EditAutomations)
    }

    /// Pour les tests : refuse cette capacité à tout le monde.
    #[doc(hidden)]
    pub fn deny(&self, capability: Capability) {
        self.denied.fetch_or(capability.bit(), Ordering::Relaxed);
    }

    /// Pour les tests : refuse tout.
    #[doc(hidden)]
    pub fn deny_all(&self) {
        for capability in Capability::ALL {
            self.deny(capability);
        }
    }

    /// Pour les tests : rend tous les droits.
    #[doc(hidden)]
    pub fn allow_all(&self) {
        self.denied.store(0, Ordering::Relaxed);
    }
}

/// L'adresse montrée à la place d'un webhook caché. Une app qui la renverrait (gardée d'avant que son
/// compte devienne administrateur) effacerait la vraie : `PUT /api/rules` la refuse.
pub const HIDDEN_WEBHOOK: &str = "https://adresse-cachee.invalid/";

/// Cache l'adresse et le contenu de chaque webhook d'un JSON (état, règles, événement).
pub fn hide_webhooks(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Array(items) => items.iter_mut().for_each(hide_webhooks),
        Value::Object(fields) => {
            if fields.get("type").is_some_and(|t| t == "Webhook") {
                fields.insert("url".into(), HIDDEN_WEBHOOK.into());
                fields.insert("body".into(), "".into());
            }
            fields.values_mut().for_each(hide_webhooks);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::account;
    use protocol::automation::RuleSet;

    const PW: &str = "un-mot-de-passe-solide";

    #[test]
    fn a_member_has_the_everyday_rights_only_and_the_role_is_read_live() {
        let dir = std::env::temp_dir().join(format!("ostal-droits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        account::create(&dir, "anna", PW, false).unwrap();
        let anna = account::list(&dir).unwrap()[0].id.clone();
        let rights = Rights::of_accounts(Some(&dir));
        assert!(Capability::ALL.iter().all(|c| rights.can(&anna, *c)));
        // Créé après l'ouverture : connu aussitôt.
        let sam = account::add(&dir, "sam", None, PW).unwrap().id;
        for c in Capability::ALL {
            assert_eq!(rights.can(&sam, c), c.for_member(), "{c:?}");
        }
        account::set_role(&dir, &sam, Role::Admin).unwrap();
        assert!(rights.can(&sam, Capability::ExportImport));
        account::set_role(&dir, &sam, Role::Member).unwrap();
        assert!(!rights.can(&sam, Capability::ExportImport));
        account::set_active(&dir, &sam, false).unwrap();
        for c in Capability::ALL {
            assert!(!rights.can(&sam, c) && !rights.can("inconnu", c), "{c:?}");
            assert!(!Rights::of_accounts(None).can(&anna, c), "{c:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unreadable_accounts_give_no_right() {
        let dir = std::env::temp_dir().join(format!("ostal-droits-abimes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(account::USERS_FILE), "pas du json").unwrap();
        assert!(!Rights::of_accounts(Some(&dir)).can("anna", Capability::View));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_capability_has_its_own_bit() {
        let rights = Rights::new();
        rights.deny(Capability::EditPlan);
        for capability in Capability::ALL {
            assert_eq!(
                rights.can("x", capability),
                capability != Capability::EditPlan
            );
        }
        rights.allow_all();
        assert!(rights.can("x", Capability::EditPlan));
    }

    #[test]
    fn webhooks_are_hidden_wherever_they_are() {
        // Une vraie règle, sérialisée comme dans l'état complet : la forme du protocole fait foi.
        let rules: RuleSet = serde_json::from_value(serde_json::json!({"version": 1, "rules": [{
            "id": 1, "name": "A", "enabled": true,
            "trigger": {"type": "Time", "hour": 3, "minute": 0},
            "actions": [
                {"type": "Webhook", "url": "https://exemple.fr/CLE", "body": "SECRET"},
                {"type": "Delay", "seconds": 3},
            ],
        }]}))
        .unwrap();
        let mut v = serde_json::json!({"rules": rules});
        assert!(v.to_string().contains("CLE"));
        hide_webhooks(&mut v);
        let text = v.to_string();
        assert!(!text.contains("CLE") && !text.contains("SECRET"), "{text}");
        assert!(
            text.contains(HIDDEN_WEBHOOK) && text.contains("Delay"),
            "{text}"
        );
    }
}
