//! La carte « À faire » de la Vue d'ensemble, en deux niveaux : **à régler** (une chose ne va
//! pas) et **à terminer** (un réglage resté à moitié). Calcul sans interface, tiré du résumé
//! (`overview`) : les deux ne peuvent pas se contredire.

use ostal_server::wifi::{Link, Status as WifiStatus};
use protocol::mode::HomeMode;
use protocol::status;

use crate::dest::{Dest, Page, Sheet};
use crate::overview::{sentence, CameraSummary, Level, Overview};
use crate::status::Health;
use crate::tailscale::WebAccess;

/// Le niveau d'un point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// À régler : `true` quand c'est grave (rouge).
    Settle(bool),
    /// À terminer (bleu).
    Finish,
}

/// Ce que fait le bouton d'un point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    Open(Dest),
    /// Relancer un appareil injoignable, sans quitter la page.
    RetryDevice(u64),
    /// Faire lire la box tout de suite.
    PollBox,
    /// Redemander le mode qui n'a pas pu être enregistré.
    RetryMode(HomeMode),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// La page de la rangée.
    pub dest: Dest,
    /// Le bouton, quand le point est le premier de la liste.
    pub label: String,
    pub fix: Fix,
}

pub struct Input<'a> {
    pub overview: &'a Overview,
    pub health: &'a Health,
    pub cameras: Option<&'a CameraSummary>,
    pub web: &'a WebAccess,
    pub presence: Option<&'a WifiStatus>,
    /// Une adresse publique est réglée.
    pub public: bool,
    /// Les données de l'ancienne app viennent d'être reprises.
    pub migrated: bool,
    /// Tous les comptes sont encore administrateurs, sans que personne ne l'ait choisi.
    pub roles_to_review: bool,
    /// Le dernier changement de mode demandé a échoué.
    pub mode_failed: Option<HomeMode>,
    /// L'heure (secondes depuis 1970).
    pub now: f64,
}

/// « 2 h », « 35 min », « 3 jours » : depuis combien de temps un appareil se tait.
pub fn duration(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0) as u64;
    match minutes {
        0 => "moins d'une minute".into(),
        1..=59 => format!("{minutes} min"),
        60..=2879 => format!("{} h", minutes / 60),
        _ => format!("{} jours", minutes / 1440),
    }
}

fn open(kind: Kind, title: String, detail: &str, dest: Dest, label: &str) -> Todo {
    Todo {
        kind,
        title,
        detail: detail.into(),
        dest,
        label: label.into(),
        fix: Fix::Open(dest),
    }
}

fn devices(i: &Input<'_>, out: &mut Vec<Todo>) {
    let down = i.health.unreachable.len();
    let page = Dest::page(Page::Devices);
    if down > 1 && status::dropped_together(down, i.health.total) {
        out.push(open(
            Kind::Settle(false),
            "Le réseau de la maison ne répond plus".into(),
            status::unreachable_advice(down, i.health.total),
            page,
            "Voir les appareils…",
        ));
        return;
    }
    for d in &i.health.unreachable_details {
        let since = d
            .last_seen
            .map(|at| format!("Depuis {}. ", duration(i.now - at)))
            .unwrap_or_default();
        out.push(Todo {
            kind: Kind::Settle(false),
            title: format!("{} ne répond plus", d.name),
            detail: format!("{since}Vérifiez la pile ou l'alimentation, puis réessayez."),
            dest: page,
            label: format!("Réessayer « {} »", d.name),
            fix: Fix::RetryDevice(d.id),
        });
    }
}

fn remote(i: &Input<'_>, text: &str, out: &mut Vec<Todo>) {
    let page = Dest::page(Page::Remote);
    let sheet = Dest::sheet(Sheet::EnableRemote);
    out.push(match i.web {
        WebAccess::Disconnected => open(
            Kind::Settle(false),
            "Tailscale est déconnecté".into(),
            "L'iPhone ne peut plus joindre la maison. Reconnectez Tailscale.",
            sheet,
            "Voir l'accès à distance…",
        ),
        WebAccess::NeedsAuth { .. } => open(
            Kind::Settle(false),
            "Une autorisation reste à donner".into(),
            "Tailscale attend votre accord avant d'activer l'accès à distance.",
            sheet,
            "Configurer l'accès à distance…",
        ),
        WebAccess::Funnel => open(
            Kind::Settle(true),
            "Ce Mac est ouvert à tout Internet".into(),
            "La fonction « Funnel » de Tailscale est active. Coupez-la dans Tailscale.",
            page,
            "Voir l'accès à distance…",
        ),
        _ => open(
            Kind::Settle(false),
            sentence(text),
            "",
            page,
            "Voir l'accès à distance…",
        ),
    });
}

/// Les points, les plus pressants d'abord : à régler (le grave en tête), puis à terminer.
pub fn list(i: &Input<'_>) -> Vec<Todo> {
    let mut out = Vec::new();
    if let Some(mode) = i.mode_failed {
        out.push(Todo {
            kind: Kind::Settle(false),
            title: "Le mode n'a pas pu changer".into(),
            detail: "Le serveur n'a pas pu enregistrer ce changement.".into(),
            dest: Dest::page(Page::Overview),
            label: format!("Réessayer : passer en {}", mode.label()),
            fix: Fix::RetryMode(mode),
        });
    }
    for check in i
        .overview
        .checks
        .iter()
        .filter(|c| c.level.needs_attention())
    {
        let grave = check.level == Level::Error;
        let before = out.len();
        match check.title {
            "Appareils" => devices(i, &mut out),
            "Caméras" => {
                if let Some(cameras) = i.cameras {
                    for name in &cameras.unreachable {
                        out.push(open(
                            Kind::Settle(false),
                            format!("La caméra {name} ne répond plus"),
                            "Testez la connexion.",
                            Dest::page(Page::Cameras),
                            &format!("Voir la caméra {name}…"),
                        ));
                    }
                    if let (true, Some(reason)) =
                        (cameras.detection.thermal, &cameras.detection.paused)
                    {
                        out.push(open(
                            Kind::Settle(false),
                            "La détection est suspendue".into(),
                            &sentence(reason),
                            Dest::page(Page::Cameras),
                            "Voir la détection…",
                        ));
                    }
                }
            }
            "Accès à distance" => remote(i, &check.text, &mut out),
            "Présence" => {
                let link = i.presence.map(|w| w.link);
                out.push(if link == Some(Link::NoSession) {
                    open(
                        Kind::Settle(false),
                        "La box n'ouvre pas de session".into(),
                        "La présence est figée : le mode de la maison ne change pas.",
                        Dest::sheet(Sheet::LinkBox),
                        "Vérifier le mot de passe…",
                    )
                } else if link == Some(Link::Refused) {
                    open(
                        Kind::Settle(false),
                        "La box refuse le mot de passe".into(),
                        "La présence est figée : le mode de la maison ne change pas.",
                        Dest::sheet(Sheet::LinkBox),
                        "Donner le nouveau mot de passe…",
                    )
                } else {
                    Todo {
                        fix: Fix::PollBox,
                        ..open(
                            Kind::Settle(false),
                            "La box ne répond pas".into(),
                            "La présence est figée : le mode de la maison ne change pas.",
                            Dest::page(Page::Presence),
                            "Vérifier maintenant",
                        )
                    }
                });
            }
            "Ancienne application" => out.push(open(
                Kind::Settle(false),
                "L'ancienne app de bureau tourne peut-être".into(),
                "Si c'est elle, fermez-la.",
                Dest::page(Page::ThisMac),
                "Voir le dépannage…",
            )),
            _ => {}
        }
        // Un point que ce détail ne sait pas nommer garde la phrase du résumé.
        if out.len() == before {
            out.push(open(
                Kind::Settle(grave),
                sentence(&check.text),
                "",
                Dest::for_check(check),
                "Voir…",
            ));
        }
    }
    out.sort_by_key(|t| t.kind != Kind::Settle(true));
    if i.roles_to_review {
        out.push(open(
            Kind::Finish,
            "Choisir qui est administrateur".into(),
            "Plusieurs comptes peuvent encore exporter les clés de la maison.",
            Dest::page(Page::Accounts),
            "Voir les comptes…",
        ));
    }
    if i.migrated {
        out.push(open(
            Kind::Finish,
            "Supprimer l'ancienne app « Matter Home Server »".into(),
            "Ses données sont reprises dans Ostal. Elle ne sert plus.",
            Dest::page(Page::ThisMac),
            "Voir dans Ce Mac",
        ));
    }
    if matches!(i.web, WebAccess::Off { .. }) && !i.public {
        out.push(open(
            Kind::Finish,
            "Configurer l'accès à distance".into(),
            "Tailscale est prêt sur ce Mac. Il reste à activer l'accès.",
            Dest::sheet(Sheet::EnableRemote),
            "Configurer l'accès à distance…",
        ));
    }
    out
}

/// Le titre de la Vue d'ensemble : le point prioritaire, leur nombre, ou « La maison va bien ».
pub fn headline(todos: &[Todo]) -> String {
    let settle: Vec<&Todo> = todos
        .iter()
        .filter(|t| matches!(t.kind, Kind::Settle(_)))
        .collect();
    match settle.as_slice() {
        [] => "La maison va bien".into(),
        [only] => only.title.clone(),
        several => format!("{} points à regarder", several.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview;
    use crate::status::{Phase, Unreachable};

    fn health(total: usize, down: &[&str]) -> Health {
        Health {
            total,
            online: total - down.len(),
            unreachable: down.iter().map(|s| s.to_string()).collect(),
            unreachable_details: down
                .iter()
                .enumerate()
                .map(|(n, s)| Unreachable {
                    id: n as u64 + 1,
                    name: s.to_string(),
                    room: None,
                    last_seen: Some(1_000.0),
                })
                .collect(),
            ..Health::default()
        }
    }

    fn todos(h: &Health, web: WebAccess, migrated: bool) -> Vec<Todo> {
        let cameras = CameraSummary::default();
        let o = overview::build(&Phase::Running, h, Some(&cameras), &web, false);
        list(&Input {
            overview: &o,
            health: h,
            cameras: Some(&cameras),
            web: &web,
            presence: None,
            public: false,
            migrated,
            roles_to_review: false,
            mode_failed: None,
            now: 1_000.0 + 7_300.0,
        })
    }

    #[test]
    fn choosing_the_administrators_is_left_to_finish_and_the_house_is_still_fine() {
        let h = health(3, &[]);
        let cameras = CameraSummary::default();
        let web = WebAccess::NotInstalled;
        let o = overview::build(&Phase::Running, &h, Some(&cameras), &web, false);
        let t = list(&Input {
            overview: &o,
            health: &h,
            cameras: Some(&cameras),
            web: &web,
            presence: None,
            public: false,
            migrated: false,
            roles_to_review: true,
            mode_failed: None,
            now: 0.0,
        });
        assert_eq!(t.len(), 1);
        assert_eq!(
            (t[0].kind, t[0].dest),
            (Kind::Finish, Dest::page(Page::Accounts))
        );
        assert_eq!(headline(&t), "La maison va bien");
    }

    #[test]
    fn nothing_to_do_says_the_house_is_fine() {
        let t = todos(&health(3, &[]), WebAccess::NotInstalled, false);
        assert!(t.is_empty());
        assert_eq!(headline(&t), "La maison va bien");
    }

    #[test]
    fn an_unreachable_device_is_named_and_retried_in_place() {
        let t = todos(&health(8, &["Chambre"]), WebAccess::NotInstalled, false);
        assert_eq!(headline(&t), "Chambre ne répond plus");
        assert_eq!(t[0].fix, Fix::RetryDevice(1));
        assert_eq!(t[0].label, "Réessayer « Chambre »");
        assert!(t[0].detail.starts_with("Depuis 2 h."), "{}", t[0].detail);
    }

    #[test]
    fn finishing_comes_after_settling_and_does_not_count_as_a_problem() {
        let web = WebAccess::Off { dns: None };
        let t = todos(&health(3, &[]), web.clone(), true);
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|t| t.kind == Kind::Finish));
        assert_eq!(headline(&t), "La maison va bien");
        let t = todos(&health(8, &["A", "B"]), web, false);
        assert_eq!(headline(&t), "2 points à regarder");
        assert_eq!(t.last().map(|t| t.kind), Some(Kind::Finish));
    }

    #[test]
    fn funnel_is_grave_and_leads() {
        let t = todos(&health(8, &["A"]), WebAccess::Funnel, false);
        assert_eq!(t[0].kind, Kind::Settle(true));
    }

    #[test]
    fn everything_down_is_one_point_about_the_network() {
        let t = todos(
            &health(5, &["A", "B", "C", "D", "E"]),
            WebAccess::NotInstalled,
            false,
        );
        assert_eq!(t.len(), 1);
        assert_eq!(headline(&t), "Le réseau de la maison ne répond plus");
    }

    #[test]
    fn durations_are_readable() {
        assert_eq!(duration(10.0), "moins d'une minute");
        assert_eq!(duration(35.0 * 60.0), "35 min");
        assert_eq!(duration(7_300.0), "2 h");
        assert_eq!(duration(3.0 * 86_400.0), "3 jours");
    }
}
