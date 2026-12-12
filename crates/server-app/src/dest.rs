//! Les destinations : la page de la barre latérale et, s'il y a lieu, la feuille à ouvrir dessus.
//! Le menu, la Vue d'ensemble, les liens dans un texte et `--open` passent tous par là.

use crate::overview::{Check, Tab};

/// Les pages de la barre latérale (et la fiche « Descriptions par IA » des caméras).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    Devices,
    Cameras,
    Descriptions,
    History,
    Computers,
    Remote,
    Notifications,
    Shortcuts,
    Accounts,
    Presence,
    Agents,
    Extensions,
    ThisMac,
}

/// Les quatre groupes de la barre latérale, avec leurs pages dans l'ordre.
pub const GROUPS: [(&str, &[Page]); 4] = [
    (
        "MAISON",
        &[Page::Overview, Page::Devices, Page::Cameras, Page::History],
    ),
    (
        "ACCÈS",
        &[
            Page::Computers,
            Page::Remote,
            Page::Notifications,
            Page::Shortcuts,
        ],
    ),
    (
        "FOYER",
        &[
            Page::Accounts,
            Page::Presence,
            Page::Agents,
            Page::Extensions,
        ],
    ),
    ("CE MAC", &[Page::ThisMac]),
];

impl Page {
    /// Le nom dans la barre latérale.
    pub fn label(self) -> &'static str {
        match self {
            Page::Overview => "Vue d'ensemble",
            Page::Devices => "Appareils",
            Page::Cameras => "Caméras",
            Page::Descriptions => "Descriptions par IA",
            Page::History => "Historique",
            Page::Computers => "Ordinateurs",
            Page::Remote => "Accès à distance",
            Page::Notifications => "Notifications",
            Page::Shortcuts => "Raccourcis du mode",
            Page::Accounts => "Comptes",
            Page::Presence => "Présence et box",
            Page::Agents => "Agents IA",
            Page::Extensions => "Extensions",
            Page::ThisMac => "Ce Mac",
        }
    }

    /// Le mot de la ligne de commande (`--open cameras`).
    pub fn key(self) -> &'static str {
        match self {
            Page::Overview => "vue",
            Page::Devices => "appareils",
            Page::Cameras => "cameras",
            Page::Descriptions => "descriptions",
            Page::History => "historique",
            Page::Computers => "ordinateurs",
            Page::Remote => "acces",
            Page::Notifications => "notifications",
            Page::Shortcuts => "raccourcis",
            Page::Accounts => "comptes",
            Page::Presence => "presence",
            Page::Agents => "agents",
            Page::Extensions => "extensions",
            Page::ThisMac => "ce-mac",
        }
    }

    pub fn all() -> impl Iterator<Item = Page> {
        GROUPS
            .iter()
            .flat_map(|(_, pages)| pages.iter().copied())
            .chain([Page::Descriptions])
    }

    /// L'entrée sélectionnée dans la barre latérale (une fiche garde celle de sa page).
    pub fn entry(self) -> Page {
        match self {
            Page::Descriptions => Page::Cameras,
            other => other,
        }
    }

    /// La page n'a de contenu que lorsque le serveur tourne.
    pub fn needs_server(self) -> bool {
        !matches!(self, Page::Overview | Page::History | Page::ThisMac)
    }
}

/// Les feuilles qu'une destination peut ouvrir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sheet {
    AddDevice,
    AddCamera,
    ApiKey,
    EnableRemote,
    Relays,
    SecretCode,
    AddAccount,
    LinkBox,
    Protected,
    /// Créer un agent d'IA (formulaire, puis jeton montré une fois).
    NewAgent,
    DemoAccess,
    /// Le lieu de la météo extérieure.
    Weather,
    /// Le compte Somfy et les volets montrés.
    Somfy,
    Linky,
    /// Le compte GRDF (gaz).
    Gazpar,
}

impl Sheet {
    pub const ALL: [Sheet; 15] = [
        Sheet::AddDevice,
        Sheet::AddCamera,
        Sheet::ApiKey,
        Sheet::EnableRemote,
        Sheet::Relays,
        Sheet::SecretCode,
        Sheet::AddAccount,
        Sheet::LinkBox,
        Sheet::Protected,
        Sheet::NewAgent,
        Sheet::DemoAccess,
        Sheet::Weather,
        Sheet::Somfy,
        Sheet::Linky,
        Sheet::Gazpar,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Sheet::AddDevice => "ajouter-appareil",
            Sheet::AddCamera => "ajouter-camera",
            Sheet::ApiKey => "cle-api",
            Sheet::EnableRemote => "activer-acces",
            Sheet::Relays => "relais",
            Sheet::SecretCode => "code-secret",
            Sheet::AddAccount => "ajouter-compte",
            Sheet::LinkBox => "relier-box",
            Sheet::Protected => "listes-agents",
            Sheet::NewAgent => "creer-agent",
            Sheet::DemoAccess => "acces-demo",
            Sheet::Weather => "meteo",
            Sheet::Somfy => "volets-somfy",
            Sheet::Linky => "electricite-linky",
            Sheet::Gazpar => "gaz-grdf",
        }
    }

    /// La page sur laquelle la feuille se pose.
    pub fn page(self) -> Page {
        match self {
            Sheet::AddDevice => Page::Devices,
            Sheet::AddCamera => Page::Cameras,
            Sheet::ApiKey => Page::Descriptions,
            Sheet::EnableRemote | Sheet::Relays => Page::Remote,
            Sheet::SecretCode => Page::Shortcuts,
            Sheet::AddAccount => Page::Accounts,
            Sheet::LinkBox => Page::Presence,
            Sheet::Protected | Sheet::NewAgent => Page::Agents,
            Sheet::DemoAccess => Page::Overview,
            Sheet::Weather | Sheet::Somfy | Sheet::Linky | Sheet::Gazpar => Page::Extensions,
        }
    }
}

/// Où aller : une page et, au besoin, la feuille posée dessus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dest {
    pub page: Page,
    pub sheet: Option<Sheet>,
}

impl Dest {
    pub const fn page(page: Page) -> Self {
        Dest { page, sheet: None }
    }

    pub fn sheet(sheet: Sheet) -> Self {
        Dest {
            page: sheet.page(),
            sheet: Some(sheet),
        }
    }

    /// Le mot de `--open` : une page, une feuille, ou un ancien nom d'onglet.
    pub fn from_key(key: &str) -> Option<Dest> {
        if let Some(page) = Page::all().find(|p| p.key() == key) {
            return Some(Dest::page(page));
        }
        if let Some(sheet) = Sheet::ALL.into_iter().find(|s| s.key() == key) {
            return Some(Dest::sheet(sheet));
        }
        Tab::from_key(key).map(Dest::from)
    }

    /// Où régler la ligne `check` du résumé.
    pub fn for_check(check: &Check) -> Dest {
        match check.title {
            "Appareils" => Dest::page(Page::Devices),
            "Caméras" => Dest::page(Page::Cameras),
            "Accès à distance" => Dest::page(Page::Remote),
            "Présence" => Dest::page(Page::Presence),
            _ => Dest::page(Page::Overview),
        }
    }
}

/// Les anciens onglets, gardés en alias.
impl From<Tab> for Dest {
    fn from(tab: Tab) -> Self {
        Dest::page(match tab {
            Tab::Overview => Page::Overview,
            Tab::Devices => Page::Devices,
            Tab::Cameras => Page::Cameras,
            Tab::Connect => Page::Computers,
            Tab::Journal => Page::History,
            Tab::Settings => Page::ThisMac,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_are_unique() {
        let mut keys: Vec<&str> = Page::all().map(Page::key).collect();
        keys.extend(Sheet::ALL.map(Sheet::key));
        for page in Page::all() {
            assert_eq!(Dest::from_key(page.key()), Some(Dest::page(page)));
        }
        for sheet in Sheet::ALL {
            assert_eq!(Dest::from_key(sheet.key()), Some(Dest::sheet(sheet)));
        }
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n);
        assert_eq!(Dest::from_key("autre"), None);
    }

    #[test]
    fn old_tab_names_still_open_something() {
        for tab in Tab::ALL {
            assert!(Dest::from_key(tab.key()).is_some(), "{tab:?}");
        }
        assert_eq!(
            Dest::from_key("connexion"),
            Some(Dest::page(Page::Computers))
        );
        assert_eq!(Dest::from_key("reglages"), Some(Dest::page(Page::ThisMac)));
    }

    #[test]
    fn the_sidebar_has_thirteen_entries() {
        let n: usize = GROUPS.iter().map(|(_, p)| p.len()).sum();
        assert_eq!(n, 13);
    }
}
