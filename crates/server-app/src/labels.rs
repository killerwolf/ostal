//! La ligne de chaque sujet (« Appareils : 7 sur 8 répondent »), dite avec les mots du lexique.
//! Le menu et la carte « État » de la Vue d'ensemble les montrent ; la gravité vient du résumé
//! (`overview`), qui reste la seule source de ce qui est à regarder.

use ostal_server::wifi::{Link, Status as WifiStatus};

use crate::dest::{Dest, Page, Sheet};
use crate::overview::{CameraSummary, Level, Overview};
use crate::status::Health;
use crate::tailscale::WebAccess;

/// Ce qu'il faut pour écrire les lignes.
pub struct Facts<'a> {
    pub overview: &'a Overview,
    pub health: &'a Health,
    pub cameras: Option<&'a CameraSummary>,
    pub web: &'a WebAccess,
    /// Une adresse personnalisée est réglée.
    pub public: bool,
    pub wifi: Option<&'a WifiStatus>,
    /// Personnes à l'intérieur, d'après la présence déclarée.
    pub at_home: usize,
    /// Les agents IA : `None` si leur accès est inactif, sinon leur nombre.
    pub agents: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub subject: &'static str,
    pub level: Level,
    /// La valeur courte (menu), sans majuscule.
    pub value: String,
    /// Ce que la Vue d'ensemble ajoute à la valeur (« Chambre ne répond plus »).
    pub more: Option<String>,
    pub dest: Dest,
}

impl Line {
    /// « Sujet : valeur », le format du menu.
    pub fn menu(&self) -> String {
        format!("{} : {}", self.subject, self.value)
    }

    /// La valeur de la rangée de la Vue d'ensemble.
    pub fn row(&self) -> String {
        let mut letters = self.value.chars();
        let mut text: String = letters
            .next()
            .map(|c| c.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        if let Some(more) = &self.more {
            text.push_str(", ");
            text.push_str(more);
        }
        text
    }
}

fn level(o: &Overview, subject: &str) -> Level {
    o.checks
        .iter()
        .find(|c| c.title == subject)
        .map_or(Level::Info, |c| c.level)
}

/// « Chambre ne répond plus », « 3 ne répondent plus ».
fn silent(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} ne répond plus")),
        many => Some(format!("{} ne répondent plus", many.len())),
    }
}

fn devices(f: &Facts<'_>) -> Line {
    let h = f.health;
    let value = match h.total {
        0 => "aucun".to_string(),
        1 if h.online == 1 => "1 sur 1 répond".to_string(),
        n => format!("{} sur {n} répondent", h.online),
    };
    Line {
        subject: "Appareils",
        level: level(f.overview, "Appareils"),
        value,
        more: silent(&h.unreachable),
        dest: Dest::page(Page::Devices),
    }
}

fn cameras(f: &Facts<'_>, c: &CameraSummary) -> Line {
    let value = match c.total {
        0 => "aucune".to_string(),
        n if c.online == n => format!("{n} en service"),
        n => format!("{} sur {n} en service", c.online),
    };
    let more = silent(&c.unreachable).or_else(|| {
        c.detection
            .paused
            .as_ref()
            .filter(|_| c.detection.thermal)
            .map(|_| "détection suspendue".to_string())
    });
    Line {
        subject: "Caméras",
        level: level(f.overview, "Caméras"),
        value,
        more,
        dest: if c.total == 0 {
            Dest::sheet(Sheet::AddCamera)
        } else {
            Dest::page(Page::Cameras)
        },
    }
}

fn remote(f: &Facts<'_>) -> Line {
    let setup = Dest::sheet(Sheet::EnableRemote);
    let page = Dest::page(Page::Remote);
    let (value, dest) = match f.web {
        WebAccess::Funnel => ("ouvert à tout Internet", page),
        _ if f.public => ("actif", page),
        WebAccess::On { .. } => ("actif", page),
        WebAccess::Off { .. } | WebAccess::NotInstalled => ("pas configuré", setup),
        WebAccess::Disconnected => ("Tailscale déconnecté", setup),
        WebAccess::NeedsAuth { .. } => ("autorisation à donner", setup),
        WebAccess::PortBusy => ("indisponible", page),
        WebAccess::Checking => ("vérification…", page),
        WebAccess::Unavailable => ("état inconnu", page),
    };
    Line {
        subject: "Accès à distance",
        level: level(f.overview, "Accès à distance"),
        value: value.into(),
        more: None,
        dest,
    }
}

fn presence(f: &Facts<'_>, wifi: &WifiStatus) -> Line {
    let value = match (wifi.linked, wifi.link) {
        (false, _) | (_, Link::None) => "box pas reliée".to_string(),
        (true, Link::Unreachable) => "la box ne répond pas".to_string(),
        (true, Link::Refused) => "mot de passe refusé".to_string(),
        (true, Link::NoSession) => "mot de passe à vérifier".to_string(),
        (true, Link::Ok) => match f.at_home {
            0 => "personne à l'intérieur".to_string(),
            1 => "1 personne à l'intérieur".to_string(),
            n => format!("{n} personnes à l'intérieur"),
        },
    };
    Line {
        subject: "Présence",
        level: level(f.overview, "Présence"),
        value,
        more: None,
        dest: Dest::page(Page::Presence),
    }
}

fn agents(count: Option<usize>) -> Line {
    let value = match count {
        None => "inactifs".to_string(),
        Some(0) => "actifs · aucun agent".to_string(),
        Some(1) => "actifs · 1 agent".to_string(),
        Some(n) => format!("actifs · {n} agents"),
    };
    Line {
        subject: "Agents IA",
        level: if count.is_some() {
            Level::Ok
        } else {
            Level::Info
        },
        value,
        more: None,
        dest: Dest::page(Page::Agents),
    }
}

/// Les lignes dans l'ordre : appareils, caméras, accès à distance, présence, agents IA.
pub fn lines(f: &Facts<'_>) -> Vec<Line> {
    let mut out = vec![devices(f)];
    if let Some(c) = f.cameras {
        out.push(cameras(f, c));
    }
    out.push(remote(f));
    if let Some(wifi) = f.wifi {
        out.push(presence(f, wifi));
    }
    out.push(agents(f.agents));
    out
}

/// Les lignes du menu : la présence seulement avec une box reliée, les agents seulement actifs.
pub fn menu_lines(f: &Facts<'_>) -> Vec<Line> {
    let linked = f.wifi.is_some_and(|w| w.linked);
    lines(f)
        .into_iter()
        .filter(|l| match l.subject {
            "Présence" => linked,
            "Agents IA" => f.agents.is_some(),
            _ => true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview;
    use crate::status::Phase;

    fn health(total: usize, down: &[&str]) -> Health {
        Health {
            total,
            online: total - down.len(),
            unreachable: down.iter().map(|s| s.to_string()).collect(),
            ..Health::default()
        }
    }

    #[test]
    fn the_lines_use_the_agreed_words() {
        let h = health(8, &["Chambre"]);
        let cameras = CameraSummary {
            total: 3,
            online: 3,
            ..CameraSummary::default()
        };
        let web = WebAccess::Off { dns: None };
        let o = overview::build(&Phase::Running, &h, Some(&cameras), &web, false);
        let facts = Facts {
            overview: &o,
            health: &h,
            cameras: Some(&cameras),
            web: &web,
            public: false,
            wifi: None,
            at_home: 0,
            agents: Some(2),
        };
        let all = lines(&facts);
        let menu: Vec<String> = menu_lines(&facts).iter().map(Line::menu).collect();
        assert_eq!(
            menu,
            [
                "Appareils : 7 sur 8 répondent",
                "Caméras : 3 en service",
                "Accès à distance : pas configuré",
                "Agents IA : actifs · 2 agents",
            ]
        );
        assert!(menu.iter().all(|l| l.chars().count() <= 40));
        assert_eq!(all[0].row(), "7 sur 8 répondent, Chambre ne répond plus");
        assert_eq!(all[0].level, Level::Warn);
        assert_eq!(all[2].dest, Dest::sheet(Sheet::EnableRemote));
    }
}
