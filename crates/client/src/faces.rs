//! Reconnaissance des visages côté client de bureau : les phrases, le tri des groupes d'inconnus, le
//! menu « C'est… » et les noms des événements. **Que de la logique pure**, les mêmes mots que l'app
//! web (`crates/server/web/faces.js`, essayée dans `faces.test.mjs`) : les essais d'ici reprennent
//! ses cas, pour qu'une phrase ne change pas d'un seul côté.
//!
//! Rien de biométrique ne passe ici : le serveur ne renvoie jamais de signature, seulement des
//! identifiants de vignette et des comptes.

use std::collections::HashMap;

use protocol::wire::{
    last_seen_label, DetectionEventView, FaceGroupView, FaceGroupsResponse, FaceMatch,
    FacesStatusView,
};

pub const ON_THE_MAC: &str = "La reconnaissance des visages se règle dans Ostal Server, sur le Mac";
pub const UNKNOWN: &str = "Inconnu";
pub const NO_CONSENT: &str = "pas d'accord donné";

/// Le texte de consentement de « Compte » (même texte que l'app web).
pub const CONSENT_TEXT: [&str; 4] = [
    "Si vous cochez cette case, la maison peut reconnaître votre visage sur ses caméras, pour ne plus vous signaler comme un inconnu.",
    "Ce qui est gardé : une empreinte numérique de votre visage (une suite de 128 nombres, pas une photo) et de petites vignettes, sur le Mac de la maison seulement.",
    "Rien ne part sur Internet, rien n'est envoyé à personne, et ces données ne sont jamais dans une sauvegarde.",
    "Vous pouvez tout effacer quand vous voulez avec « Oublier mon visage » ; décocher la case l'efface aussi.",
];

/// Les contacts sans compte (mêmes mots que l'app web).
pub const CONTACT_TEXT: [&str; 3] = [
    "Un contact sans compte (famille, aide à domicile…) est reconnu comme les gens de la maison, sans pouvoir se connecter.",
    "Sa personne doit être d'accord : vous l'attestez en cochant la case, et votre nom est gardé avec. Pour un enfant, c'est un parent qui donne l'accord.",
    "Ses photos et son nom restent sur le Mac de la maison ; « Oublier ce contact » efface tout, tout de suite. Un contact ne reçoit jamais de notification.",
];
pub const CONTACT_AGREED: &str = "La personne a donné son accord";
pub const CONTACT_CHILD: &str = "C'est un enfant : un parent a donné son accord";
pub const CONTACT_HOUSE: &str = "Compter comme gens de la maison";
pub const CONTACT_HOUSE_NOTE: &str = "Coché : en Présent ou Nuit, un passage où il est reconnu ne prévient pas (même avec des inconnus), et « quelqu'un de la maison » le compte. Décoché : il ne fait pas taire l'alerte. Ne vaut que pour les passages suivants.";
pub const CONTACT_TAG: &str = "sans compte";
/// Longueur maximale du nom d'un contact (caractères).
pub const CONTACT_NAME_MAX: usize = 40;

/// « Accord attesté par Anna », « Accord attesté par Anna · enfant : accord d'un parent ».
pub fn contact_line(contact: &protocol::wire::FaceContactView) -> String {
    let by = if contact.agreed_by.is_empty() {
        "?"
    } else {
        contact.agreed_by.as_str()
    };
    format!(
        "Accord attesté par {by}{}",
        if contact.child {
            " · enfant : accord d'un parent"
        } else {
            ""
        }
    )
}

/// Le formulaire d'ajout est-il complet ? Un nom, et l'accord coché (jamais sans).
pub fn contact_form_ready(name: &str, agreed: bool) -> bool {
    let n = name.trim().chars().count();
    agreed && (1..=CONTACT_NAME_MAX).contains(&n)
}

/// « Éteinte », « Moteur indisponible » ou « Active ».
pub fn status_value(status: &FacesStatusView) -> &'static str {
    if !status.enabled {
        "Éteinte"
    } else if status.available {
        "Active"
    } else {
        "Moteur indisponible"
    }
}

/// La phrase sous l'état : ce qui se passe, puis où se règle l'interrupteur.
pub fn status_note(status: &FacesStatusView) -> String {
    let what = if !status.enabled {
        "La reconnaissance est éteinte : les personnes vues par les caméras restent des inconnues."
            .to_string()
    } else if !status.available {
        let why = status
            .engine
            .strip_prefix("moteur indisponible : ")
            .or(Some(status.engine.as_str())
                .filter(|e| !e.is_empty() && *e != "moteur indisponible"));
        match why {
            Some(why) => {
                format!("La reconnaissance est allumée, mais son moteur n'est pas prêt ({why}) : rien ne tourne.")
            }
            None => {
                "La reconnaissance est allumée, mais son moteur n'est pas prêt : rien ne tourne."
                    .to_string()
            }
        }
    } else {
        format!("La reconnaissance est active ({}).", status.engine)
    };
    format!("{what} {ON_THE_MAC}.")
}

/// « 1 photo », « 12 photos ».
pub fn photos_text(n: usize) -> String {
    format!("{n} photo{}", if n > 1 { "s" } else { "" })
}

/// Les groupes à nommer (les plus récemment vus d'abord, puis les plus fournis) et les ignorés.
pub fn split_groups(groups: &[FaceGroupView]) -> (Vec<FaceGroupView>, Vec<FaceGroupView>) {
    let order = |a: &FaceGroupView, b: &FaceGroupView| {
        b.last_seen
            .total_cmp(&a.last_seen)
            .then(b.count.cmp(&a.count))
            .then(a.id.cmp(&b.id))
    };
    let mut pending: Vec<FaceGroupView> = groups.iter().filter(|g| !g.ignored).cloned().collect();
    let mut ignored: Vec<FaceGroupView> = groups.iter().filter(|g| g.ignored).cloned().collect();
    pending.sort_by(order);
    ignored.sort_by(order);
    (pending, ignored)
}

/// « 14 photos · Entrée, Garage · vu Hier, 09:12 » ; `camera_name` rend le nom d'une caméra.
pub fn group_caption(
    group: &FaceGroupView,
    camera_name: &dyn Fn(&str) -> Option<String>,
    now: f64,
    utc_offset_s: i64,
) -> String {
    let mut names: Vec<String> = Vec::new();
    for camera in &group.cameras {
        if let Some(name) = camera_name(camera) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let mut parts = vec![photos_text(group.count)];
    if !names.is_empty() {
        parts.push(names.join(", "));
    }
    if group.last_seen > 0.0 {
        parts.push(format!(
            "vu {}",
            last_seen_label(group.last_seen, now, utc_offset_s).to_lowercase()
        ));
    }
    parts.join(" · ")
}

/// Une entrée du menu « C'est… ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub person: String,
    pub label: String,
    pub enabled: bool,
    pub note: &'static str,
}

/// Les comptes (et contacts sans compte) qui ont accepté, puis les autres, grisés ; chaque série
/// triée par nom.
pub fn assign_menu(response: &FaceGroupsResponse) -> Vec<MenuEntry> {
    let entry = |p: &protocol::wire::FacePersonView, enabled: bool| MenuEntry {
        person: p.person.clone(),
        label: p.display_name.clone(),
        enabled,
        note: if !enabled {
            NO_CONSENT
        } else if p.contact {
            CONTACT_TAG
        } else {
            ""
        },
    };
    let mut yes: Vec<MenuEntry> = response.consenting.iter().map(|p| entry(p, true)).collect();
    let mut no: Vec<MenuEntry> = response
        .without_consent
        .iter()
        .map(|p| entry(p, false))
        .collect();
    yes.sort_by_key(|e| e.label.to_lowercase());
    no.sort_by_key(|e| e.label.to_lowercase());
    yes.into_iter().chain(no).collect()
}

/// Les autres groupes à nommer, avec lesquels on peut en fusionner un (les ignorés exclus).
pub fn merge_targets(groups: &[FaceGroupView], id: &str) -> Vec<FaceGroupView> {
    split_groups(groups)
        .0
        .into_iter()
        .filter(|g| g.id != id)
        .collect()
}

/// { id de compte → nom affiché }, d'où qu'il vienne dans la réponse.
pub fn names_from(response: &FaceGroupsResponse) -> HashMap<String, String> {
    response
        .people
        .iter()
        .chain(&response.consenting)
        .chain(&response.without_consent)
        .map(|p| (p.person.clone(), p.display_name.clone()))
        .collect()
}

pub fn name_of(person: &str, names: &HashMap<String, String>) -> String {
    names
        .get(person)
        .cloned()
        .unwrap_or_else(|| "Quelqu'un".to_string())
}

/// Le nom d'un visage d'événement : le compte reconnu, ou « Inconnu ».
pub fn face_name(face: &FaceMatch, names: &HashMap<String, String>) -> String {
    match &face.person {
        Some(person) => name_of(person, names),
        None => UNKNOWN.to_string(),
    }
}

/// « Personne · Anna », « Personnes · Hamdi, Inconnu » ; `None` sans visage (le titre reste celui
/// des classes). Un même nom n'est écrit qu'une fois.
pub fn event_title(event: &DetectionEventView, names: &HashMap<String, String>) -> Option<String> {
    let mut list: Vec<String> = Vec::new();
    for face in &event.faces {
        let name = face_name(face, names);
        if !list.contains(&name) {
            list.push(name);
        }
    }
    if list.is_empty() {
        return None;
    }
    Some(format!(
        "{} · {}",
        if list.len() > 1 {
            "Personnes"
        } else {
            "Personne"
        },
        list.join(", ")
    ))
}

/// Le filtre « qui » d'un déclencheur de détection en mots : « quelqu'un d'inconnu », « quelqu'un de
/// la maison », « Anna » (`name_of` rend le nom d'un compte ; inconnu : « une personne précise »).
pub fn face_filter_text(
    filter: &protocol::automation::FaceFilter,
    name_of: &dyn Fn(&str) -> Option<String>,
) -> String {
    use protocol::automation::FaceFilter;
    match filter {
        FaceFilter::Unknown => "quelqu'un d'inconnu".to_string(),
        FaceFilter::House => "quelqu'un de la maison".to_string(),
        FaceFilter::Person { person } => {
            name_of(person).unwrap_or_else(|| "une personne précise".to_string())
        }
    }
}

/// Les boutons de correction d'un visage : « Ce n'est pas Anna » (visage nommé seulement) et « C'est… ».
pub fn correction_labels(
    face: &FaceMatch,
    names: &HashMap<String, String>,
) -> (Option<String>, &'static str) {
    (
        face.person
            .as_ref()
            .map(|p| format!("Ce n'est pas {}", name_of(p, names))),
        "C'est…",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::wire::{DetectedClass, FacePersonView};

    fn names() -> HashMap<String, String> {
        [("u1", "Hamdi"), ("u2", "Anna")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn group(id: &str, count: usize, last_seen: f64, ignored: bool) -> FaceGroupView {
        FaceGroupView {
            id: id.into(),
            count,
            ignored,
            first_seen: 0.0,
            last_seen,
            thumbs: Vec::new(),
            cameras: Vec::new(),
        }
    }

    fn person(id: &str, name: &str) -> FacePersonView {
        FacePersonView {
            person: id.into(),
            display_name: name.into(),
            count: 0,
            thumbs: Vec::new(),
            contact: false,
        }
    }

    fn event(faces: &[(Option<&str>, f32)]) -> DetectionEventView {
        DetectionEventView {
            id: "1-1".into(),
            camera_id: 1,
            camera_name: "Entrée".into(),
            classes: vec![DetectedClass::Personne],
            score: 0.9,
            start: 0.0,
            end: 1.0,
            has_clip: false,
            clip_s: 0.0,
            in_progress: false,
            description: None,
            niveau: None,
            faces: faces
                .iter()
                .map(|(p, s)| FaceMatch {
                    person: p.map(str::to_string),
                    score: *s,
                    outside: false,
                })
                .collect(),
        }
    }

    fn status(enabled: bool, available: bool, engine: &str) -> FacesStatusView {
        FacesStatusView {
            enabled,
            available,
            engine: engine.into(),
            ..FacesStatusView::default()
        }
    }

    #[test]
    fn the_state_in_words_and_where_the_switch_is() {
        assert_eq!(status_value(&status(false, false, "éteinte")), "Éteinte");
        assert_eq!(
            status_value(&status(true, false, "moteur indisponible")),
            "Moteur indisponible"
        );
        assert_eq!(status_value(&status(true, true, "x")), "Active");
        assert!(status_note(&status(false, false, ""))
            .ends_with("éteinte : les personnes vues par les caméras restent des inconnues. La reconnaissance des visages se règle dans Ostal Server, sur le Mac."));
        assert!(status_note(&status(true, false, "moteur indisponible"))
            .contains("pas prêt : rien ne tourne. La reconnaissance"));
        assert!(status_note(&status(
            true,
            false,
            "moteur indisponible : face-detector.onnx refusé"
        ))
        .contains("(face-detector.onnx refusé)"));
        assert!(status_note(&status(true, true, "YuNet + SFace, CPU"))
            .contains("active (YuNet + SFace, CPU)"));
    }

    #[test]
    fn photos_are_counted_in_the_singular_and_plural() {
        assert_eq!(photos_text(0), "0 photo");
        assert_eq!(photos_text(1), "1 photo");
        assert_eq!(photos_text(14), "14 photos");
    }

    #[test]
    fn groups_to_name_come_newest_first_with_the_ignored_apart() {
        let groups = vec![
            group("a", 3, 100.0, false),
            group("b", 9, 300.0, false),
            group("c", 5, 300.0, false),
            group("d", 2, 400.0, true),
        ];
        let (pending, ignored) = split_groups(&groups);
        let ids = |l: &[FaceGroupView]| l.iter().map(|g| g.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&pending),
            ["b", "c", "a"],
            "même date : le plus fourni d'abord"
        );
        assert_eq!(ids(&ignored), ["d"]);
        assert_eq!(ids(&merge_targets(&groups, "b")), ["c", "a"]);
    }

    #[test]
    fn a_group_line_gives_photos_cameras_and_last_seen() {
        let now = 1_800_000_000.0;
        let mut g = group("a", 14, now - 3.0 * 86_400.0, false);
        g.cameras = vec!["7".into(), "8".into(), "99".into(), "7".into()];
        let camera = |id: &str| match id {
            "7" => Some("Entrée".to_string()),
            "8" => Some("Garage".to_string()),
            _ => None,
        };
        let text = group_caption(&g, &camera, now, 0);
        assert!(
            text.starts_with("14 photos · Entrée, Garage · vu "),
            "{text}"
        );
        g.cameras.clear();
        g.count = 1;
        g.last_seen = 0.0;
        assert_eq!(group_caption(&g, &camera, now, 0), "1 photo");
    }

    #[test]
    fn the_assign_menu_lists_those_who_agreed_then_the_greyed_others() {
        let response = FaceGroupsResponse {
            consenting: vec![person("u2", "Anna"), person("u1", "Hamdi")],
            without_consent: vec![person("u3", "Léa")],
            ..FaceGroupsResponse::default()
        };
        let menu = assign_menu(&response);
        let view: Vec<_> = menu
            .iter()
            .map(|m| (m.label.as_str(), m.enabled, m.note))
            .collect();
        assert_eq!(
            view,
            [
                ("Anna", true, ""),
                ("Hamdi", true, ""),
                ("Léa", false, "pas d'accord donné")
            ]
        );
        assert!(assign_menu(&FaceGroupsResponse::default()).is_empty());
        let found = names_from(&FaceGroupsResponse {
            people: vec![person("u1", "Hamdi")],
            consenting: vec![person("u2", "Anna")],
            without_consent: vec![person("u3", "Léa")],
            ..FaceGroupsResponse::default()
        });
        assert_eq!(found.len(), 3);
        assert_eq!(found["u3"], "Léa");
    }

    #[test]
    fn the_title_of_an_event_with_faces() {
        let n = names();
        assert_eq!(
            event_title(&event(&[(Some("u2"), 0.6)]), &n).as_deref(),
            Some("Personne · Anna")
        );
        assert_eq!(
            event_title(&event(&[(Some("u1"), 0.6), (None, 0.1)]), &n).as_deref(),
            Some("Personnes · Hamdi, Inconnu")
        );
        assert_eq!(
            event_title(&event(&[(None, 0.1)]), &n).as_deref(),
            Some("Personne · Inconnu")
        );
        assert_eq!(
            event_title(&event(&[(Some("u1"), 0.0), (Some("u1"), 0.0)]), &n).as_deref(),
            Some("Personne · Hamdi"),
            "un même nom une seule fois"
        );
        assert_eq!(event_title(&event(&[]), &n), None);
        assert_eq!(
            event_title(&event(&[(Some("zz"), 1.0)]), &n).as_deref(),
            Some("Personne · Quelqu'un"),
            "compte inconnu ou effacé"
        );
    }

    #[test]
    fn the_who_filter_of_a_rule_in_words() {
        use protocol::automation::FaceFilter;
        let name = |id: &str| (id == "u2").then(|| "Anna".to_string());
        assert_eq!(
            face_filter_text(&FaceFilter::Unknown, &name),
            "quelqu'un d'inconnu"
        );
        assert_eq!(
            face_filter_text(&FaceFilter::House, &name),
            "quelqu'un de la maison"
        );
        assert_eq!(
            face_filter_text(
                &FaceFilter::Person {
                    person: "u2".into()
                },
                &name
            ),
            "Anna"
        );
        assert_eq!(
            face_filter_text(
                &FaceFilter::Person {
                    person: "zz".into()
                },
                &name
            ),
            "une personne précise"
        );
    }

    #[test]
    fn the_correction_buttons_of_a_face() {
        let n = names();
        let named = FaceMatch {
            person: Some("u2".into()),
            score: 0.5,
            outside: false,
        };
        let unknown = FaceMatch {
            person: None,
            score: 0.1,
            outside: false,
        };
        assert_eq!(
            correction_labels(&named, &n),
            (Some("Ce n'est pas Anna".to_string()), "C'est…")
        );
        assert_eq!(correction_labels(&unknown, &n), (None, "C'est…"));
    }

    #[test]
    fn contacts_are_listed_in_the_menu_and_the_form_needs_the_agreement() {
        let mut marie = person("c-0123456789abcdef", "Marie");
        marie.contact = true;
        let response = FaceGroupsResponse {
            consenting: vec![person("u1", "Hamdi"), marie],
            ..FaceGroupsResponse::default()
        };
        let menu: Vec<_> = assign_menu(&response)
            .into_iter()
            .map(|m| (m.label, m.enabled, m.note))
            .collect();
        assert_eq!(
            menu,
            [
                ("Hamdi".to_string(), true, ""),
                ("Marie".to_string(), true, "sans compte"),
            ]
        );
        assert_eq!(
            names_from(&response)
                .get("c-0123456789abcdef")
                .map(String::as_str),
            Some("Marie")
        );
        assert!(contact_form_ready("Marie", true));
        assert!(!contact_form_ready("Marie", false), "jamais sans l'accord");
        assert!(!contact_form_ready("   ", true));
        assert!(!contact_form_ready(&"x".repeat(41), true));
        let view = protocol::wire::FaceContactView {
            person: "c-0123456789abcdef".into(),
            display_name: "Marie".into(),
            agreed_by: "Anna".into(),
            agreed_at: 1.0,
            child: false,
            counts_as_house: true,
            count: 0,
            thumbs: Vec::new(),
        };
        assert_eq!(contact_line(&view), "Accord attesté par Anna");
        let child = protocol::wire::FaceContactView {
            child: true,
            ..view
        };
        assert_eq!(
            contact_line(&child),
            "Accord attesté par Anna · enfant : accord d'un parent"
        );
    }
}
