//! Le modèle du menu de la barre de menus, construit sans interface : `ui.rs` n'a plus qu'à le
//! transformer en menu natif.
//!
//! Le menu répond à « la maison va bien ? » en couleur normale : le titre qui nomme le problème,
//! une action par point (deux au plus), puis une ligne « Sujet : état » par sujet, chacune ouvrant
//! sa page. Deux sous-menus de tâches (Ajouter, Connecter), le mode, l'ouverture de la fenêtre.

use protocol::mode::HomeMode;

use crate::dest::{Dest, Page, Sheet};
use crate::labels::Line;
use crate::startup::Blocker;
use crate::status::Phase;
use crate::todo::{self, Fix, Kind, Todo};

/// Aucune ligne du menu n'est plus longue.
pub const MAX_LINE: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Ouvrir la fenêtre sur une destination.
    Open(Dest),
    Quit,
    /// Choisir le mode de la maison (sous-menu « Mode »).
    Mode(HomeMode),
    /// Relancer un appareil qui ne répond plus, sans ouvrir la fenêtre.
    RetryDevice(u64),
    /// Faire lire la box tout de suite.
    PollBox,
    /// Redemander le mode qui n'a pas pu être enregistré.
    RetryMode(HomeMode),
    /// Relancer le serveur arrêté.
    RetryServer,
    /// Ouvrir le journal technique.
    OpenLog,
    /// Ramener la fenêtre sur la saisie en cours.
    ShowInput,
}

impl Action {
    pub fn id(self) -> String {
        match self {
            Action::Open(Dest { sheet: Some(s), .. }) => format!("sheet:{}", s.key()),
            Action::Open(Dest { page, .. }) => format!("page:{}", page.key()),
            Action::Quit => "quit".into(),
            Action::Mode(m) => format!("mode:{}", m.key()),
            Action::RetryDevice(id) => format!("retry-device:{id}"),
            Action::PollBox => "poll-box".into(),
            Action::RetryMode(m) => format!("retry-mode:{}", m.key()),
            Action::RetryServer => "retry-server".into(),
            Action::OpenLog => "open-log".into(),
            Action::ShowInput => "show-input".into(),
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
        Some(match kind {
            "sheet" => Action::Open(Dest::sheet(
                Sheet::ALL.into_iter().find(|s| s.key() == rest)?,
            )),
            "page" => Action::Open(Dest::page(Page::all().find(|p| p.key() == rest)?)),
            "quit" => Action::Quit,
            "mode" => Action::Mode(HomeMode::from_key(rest)?),
            "retry-device" => Action::RetryDevice(rest.parse().ok()?),
            "poll-box" => Action::PollBox,
            "retry-mode" => Action::RetryMode(HomeMode::from_key(rest)?),
            "retry-server" => Action::RetryServer,
            "open-log" => Action::OpenLog,
            "show-input" => Action::ShowInput,
            _ => return None,
        })
    }

    /// L'action changerait la page sous une saisie : elle est grisée tant qu'une feuille est
    /// ouverte.
    fn changes_page(self) -> bool {
        matches!(self, Action::Open(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Ligne d'information, grisée (non cliquable).
    Info(String),
    Item {
        action: Action,
        label: String,
        enabled: bool,
        /// `Some` : élément à cocher.
        checked: Option<bool>,
    },
    /// Sous-menu : son titre et ses entrées (sans autre sous-menu).
    Submenu {
        label: String,
        entries: Vec<Entry>,
    },
    Separator,
}

/// Ce que le menu montre.
#[derive(Debug, Clone)]
pub struct MenuInput<'a> {
    pub phase: &'a Phase,
    /// Les points « À faire » (serveur en marche).
    pub todos: &'a [Todo],
    /// Les lignes d'état à montrer (serveur en marche).
    pub lines: &'a [Line],
    /// Le mode de la maison : `Some` tant que le serveur tourne (c'est lui qui le tient).
    pub mode: Option<HomeMode>,
    pub demo: bool,
    /// Le titre de la feuille ouverte : une saisie est en cours.
    pub input: Option<&'a str>,
    /// La cause courte de l'arrêt, quand on la connaît.
    pub cause: Option<&'a str>,
    /// Ce qui reste à faire à l'installation (« votre compte »).
    pub setup_left: Option<&'a str>,
    /// Le dernier essai fait depuis le menu (« Dernier essai à 14:02 : pas de réponse »).
    pub tried: Option<&'a str>,
}

/// Coupe à [`MAX_LINE`] caractères.
pub fn cut(text: &str) -> String {
    if text.chars().count() <= MAX_LINE {
        return text.to_string();
    }
    let mut out: String = text.chars().take(MAX_LINE - 1).collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

fn item(action: Action, label: &str) -> Entry {
    Entry::Item {
        action,
        label: cut(label),
        enabled: true,
        checked: None,
    }
}

/// La cause d'un arrêt, assez courte pour une ligne de menu.
pub fn cause(blocker: &Blocker) -> &'static str {
    match blocker {
        Blocker::OtherApp => "Ostal Server est déjà ouvert",
        Blocker::Service => "Le service utilise les données",
        Blocker::OtherServer => "Un autre serveur utilise les données",
        Blocker::OldApp => "L'ancienne app utilise les données",
        Blocker::Unknown => "Les données sont utilisées ailleurs",
        Blocker::DesktopV02 => "L'ancienne app de bureau tourne",
    }
}

fn info(text: &str) -> Entry {
    Entry::Info(cut(text))
}

/// Ce qu'un mode fait des caméras, en quelques mots.
fn mode_label(mode: HomeMode) -> &'static str {
    match mode {
        HomeMode::Present => "Présent : intérieures arrêtées",
        HomeMode::Absent => "Absent : surveillance partout",
        HomeMode::Nuit => "Nuit : surveillance à l'extérieur",
        HomeMode::Vacances => "Vacances : surveillance partout",
    }
}

fn action_of(todo: &Todo) -> (Action, String) {
    match todo.fix {
        Fix::Open(dest) => (Action::Open(dest), todo.label.clone()),
        Fix::RetryDevice(id) => (Action::RetryDevice(id), todo.label.clone()),
        Fix::PollBox => (Action::PollBox, todo.label.clone()),
        Fix::RetryMode(mode) => (Action::RetryMode(mode), todo.label.clone()),
    }
}

/// Le titre et les actions d'un serveur en marche.
fn running(i: &MenuInput<'_>, m: &mut Vec<Entry>) {
    let settle: Vec<&Todo> = i
        .todos
        .iter()
        .filter(|t| matches!(t.kind, Kind::Settle(_)))
        .collect();
    m.push(item(
        Action::Open(Dest::page(Page::Overview)),
        &todo::headline(i.todos),
    ));
    for t in settle.iter().take(2) {
        let (action, label) = action_of(t);
        m.push(item(action, &label));
    }
    if let Some(tried) = i.tried.filter(|_| !settle.is_empty()) {
        m.push(info(tried));
    }
    if settle.len() > 2 {
        m.push(item(
            Action::Open(Dest::page(Page::Overview)),
            &format!("Voir les {} points…", settle.len()),
        ));
    }
    m.push(Entry::Separator);
    m.extend(
        i.lines
            .iter()
            .map(|l| item(Action::Open(l.dest), &l.menu())),
    );
}

fn submenu(label: &str, entries: &[(Dest, &str)]) -> Entry {
    Entry::Submenu {
        label: label.into(),
        entries: entries
            .iter()
            .map(|(d, label)| item(Action::Open(*d), label))
            .collect(),
    }
}

pub fn build(i: &MenuInput<'_>) -> Vec<Entry> {
    let mut m = Vec::new();
    if i.demo {
        m.push(info("Démonstration : appareils simulés"));
        m.push(item(
            Action::Open(Dest::sheet(Sheet::DemoAccess)),
            "Accès à la démonstration…",
        ));
        m.push(Entry::Separator);
    }
    match i.phase {
        Phase::Running => running(i, &mut m),
        Phase::Starting => m.push(info("Démarrage en cours…")),
        Phase::Stopping => m.push(info("Arrêt en cours…")),
        Phase::NeedsSetup => {
            m.push(info("Installation à terminer"));
            if let Some(left) = i.setup_left {
                m.push(info(&format!("Il reste : {left}")));
            }
            m.push(item(
                Action::Open(Dest::page(Page::Overview)),
                "Reprendre l'installation…",
            ));
        }
        Phase::Blocked(_) | Phase::Problem(_) => {
            let overview = Action::Open(Dest::page(Page::Overview));
            m.push(item(overview, "Le serveur est à l'arrêt"));
            if let Some(cause) = i.cause {
                m.push(info(cause));
            }
            // Après un échec qui demande de quitter, rien à réessayer.
            if !matches!(i.phase, Phase::Problem(f) if !f.retry) {
                m.push(item(Action::RetryServer, "Réessayer maintenant"));
            }
            m.push(item(overview, "Voir comment le relancer…"));
            m.push(item(Action::OpenLog, "Ouvrir le journal technique"));
        }
    }
    let up = *i.phase == Phase::Running;
    if let Some(current) = i.mode.filter(|_| up) {
        m.push(Entry::Separator);
        m.push(Entry::Submenu {
            label: format!("Mode de la maison : {}", current.label()),
            entries: HomeMode::ALL
                .into_iter()
                .map(|mode| Entry::Item {
                    action: Action::Mode(mode),
                    label: mode_label(mode).into(),
                    enabled: true,
                    checked: Some(mode == current),
                })
                .collect(),
        });
        m.push(Entry::Separator);
        m.push(submenu(
            "Ajouter",
            &[
                (Dest::sheet(Sheet::AddDevice), "Un appareil…"),
                (Dest::sheet(Sheet::AddCamera), "Une caméra…"),
                (Dest::sheet(Sheet::AddAccount), "Un compte…"),
            ],
        ));
        m.push(submenu(
            "Connecter",
            &[
                (Dest::page(Page::Computers), "Un ordinateur…"),
                (
                    Dest::sheet(Sheet::EnableRemote),
                    "L'iPhone hors de la maison…",
                ),
            ],
        ));
    }
    if !m.is_empty() && !matches!(m.last(), Some(Entry::Separator)) {
        m.push(Entry::Separator);
    }
    let setting_up = matches!(i.phase, Phase::NeedsSetup);
    let busy = matches!(i.phase, Phase::Starting | Phase::Stopping);
    if !setting_up {
        m.push(item(
            Action::Open(Dest::page(Page::Overview)),
            "Ouvrir Ostal Server",
        ));
        if !busy {
            m.push(item(Action::Open(Dest::page(Page::ThisMac)), "Réglages…"));
        }
        m.push(Entry::Separator);
    }
    m.push(item(
        Action::Quit,
        if i.demo {
            "Quitter la démonstration"
        } else {
            "Quitter Ostal Server…"
        },
    ));
    if let Some(title) = i.input {
        grey_page_changes(&mut m);
        m.insert(
            0,
            item(Action::ShowInput, &format!("Saisie en cours : {title}")),
        );
        m.insert(1, Entry::Separator);
    }
    m
}

/// Pendant une saisie, ce qui changerait de page est grisé : plus aucun clic n'est ignoré en
/// silence.
fn grey_page_changes(entries: &mut [Entry]) {
    for entry in entries {
        match entry {
            Entry::Item {
                action, enabled, ..
            } if action.changes_page() => *enabled = false,
            Entry::Submenu { entries, .. } => grey_page_changes(entries),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(id: u64, name: &str) -> Todo {
        Todo {
            kind: Kind::Settle(false),
            title: format!("{name} ne répond plus"),
            detail: String::new(),
            dest: Dest::page(Page::Devices),
            label: format!("Réessayer « {name} »"),
            fix: Fix::RetryDevice(id),
        }
    }

    fn input<'a>(phase: &'a Phase, todos: &'a [Todo]) -> MenuInput<'a> {
        MenuInput {
            phase,
            todos,
            lines: &[],
            mode: Some(HomeMode::Present),
            demo: false,
            input: None,
            cause: None,
            setup_left: None,
            tried: None,
        }
    }

    fn labels(menu: &[Entry]) -> Vec<String> {
        menu.iter()
            .filter_map(|e| match e {
                Entry::Item { label, .. } => Some(label.clone()),
                Entry::Info(t) => Some(t.clone()),
                Entry::Submenu { label, .. } => Some(format!("{label} ▸")),
                Entry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn a_healthy_house_has_its_title_tasks_and_windows() {
        let menu = build(&input(&Phase::Running, &[]));
        assert_eq!(
            labels(&menu),
            [
                "La maison va bien",
                "Mode de la maison : Présent ▸",
                "Ajouter ▸",
                "Connecter ▸",
                "Ouvrir Ostal Server",
                "Réglages…",
                "Quitter Ostal Server…",
            ]
        );
    }

    #[test]
    fn one_point_has_one_action_and_three_have_two_and_a_link() {
        let one = [todo(1, "Chambre")];
        assert_eq!(
            labels(&build(&input(&Phase::Running, &one)))[..2],
            ["Chambre ne répond plus", "Réessayer « Chambre »"]
        );
        let three = [todo(1, "A"), todo(2, "B"), todo(3, "C")];
        assert_eq!(
            labels(&build(&input(&Phase::Running, &three)))[..4],
            [
                "3 points à regarder",
                "Réessayer « A »",
                "Réessayer « B »",
                "Voir les 3 points…"
            ]
        );
    }

    #[test]
    fn a_stopped_server_has_no_mode_and_a_direct_retry() {
        let phase = Phase::Blocked(Blocker::Service);
        let menu = build(&MenuInput {
            mode: None,
            cause: Some("Le service installé utilise encore les données."),
            ..input(&phase, &[])
        });
        let all = labels(&menu);
        assert_eq!(all[0], "Le serveur est à l'arrêt");
        assert_eq!(all[2], "Réessayer maintenant");
        assert!(all.iter().all(|l| l.chars().count() <= MAX_LINE), "{all:?}");
        assert!(!all.iter().any(|l| l.ends_with('▸')));
    }

    #[test]
    fn an_open_sheet_greys_what_would_change_the_page() {
        let one = [todo(1, "Chambre")];
        let menu = build(&MenuInput {
            input: Some("Ajouter une caméra"),
            ..input(&Phase::Running, &one)
        });
        assert_eq!(labels(&menu)[0], "Saisie en cours : Ajouter une caméra");
        for entry in &menu {
            if let Entry::Item {
                action, enabled, ..
            } = entry
            {
                assert_eq!(*enabled, !matches!(action, Action::Open(_)), "{action:?}");
            }
        }
    }

    #[test]
    fn retry_is_offered_only_when_it_can_help() {
        let offers = |failure| {
            let phase = Phase::Problem(failure);
            build(&input(&phase, &[])).iter().any(|e| {
                matches!(
                    e,
                    Entry::Item {
                        action: Action::RetryServer,
                        ..
                    }
                )
            })
        };
        assert!(offers(crate::startup::Failure::stopped()));
        assert!(!offers(crate::startup::Failure::relaunch()));
    }

    #[test]
    fn ids_round_trip() {
        let mut all = vec![
            Action::Quit,
            Action::RetryDevice(42),
            Action::PollBox,
            Action::RetryServer,
            Action::OpenLog,
            Action::ShowInput,
        ];
        all.extend(Page::all().map(|p| Action::Open(Dest::page(p))));
        all.extend(Sheet::ALL.map(|s| Action::Open(Dest::sheet(s))));
        all.extend(HomeMode::ALL.map(Action::Mode));
        all.extend(HomeMode::ALL.map(Action::RetryMode));
        for a in &all {
            assert_eq!(Action::from_id(&a.id()), Some(*a), "{}", a.id());
        }
        assert_eq!(Action::from_id("autre"), None);
    }
}
