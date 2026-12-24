//! Validation du plan et des règles reçus d'un client : tailles bornées, identifiants
//! uniques, valeurs plausibles. Le serveur écrit ces données sur disque et les exécute.

use std::collections::HashSet;

use protocol::automation::{Action, Condition, Rule, RuleSet, Trigger};
use protocol::home::{HomePlan, ItemKind, MAX_CAMERA_RANGE, MAX_FOV, MIN_CAMERA_RANGE, MIN_FOV};
use protocol::wire::{ApiError, ErrorCode};

pub const MAX_RULES: usize = 500;
const MAX_PARTS: usize = 50;
const MAX_NAME: usize = 200;
const MAX_TEXT: usize = 2_000;
const MAX_URL: usize = 2_048;
const MAX_BODY: usize = 8_192;
pub const MAX_DELAY_S: u64 = 3_600;
const MAX_FLOORS: usize = 20;
const MAX_ROOMS: usize = 200;
const MAX_ITEMS: usize = 1_000;
/// Coordonnées du plan : 100 km, largement assez pour une maison.
const MAX_COORD: f32 = 100_000.0;

fn bad(detail: &str) -> ApiError {
    ApiError::with_detail(ErrorCode::BadRequest, detail)
}

fn check_len(text: &str, max: usize, what: &str) -> Result<(), ApiError> {
    if text.chars().count() > max {
        return Err(bad(&format!("{what} trop long")));
    }
    Ok(())
}

/// Les règles, sans connaître les appareils : toute prise ou appareil est supposé être une lumière
/// (l'import d'une sauvegarde, les essais). `Hub::set_rules` connaît les appareils et appelle
/// [`rules_with`].
pub fn rules(set: &RuleSet) -> Result<(), ApiError> {
    rules_with(set, &|_| true)
}

/// Comme [`rules`], et une règle déclenchée par un visage reconnu (voir
/// [`protocol::automation::face_rule_refusal`]) ne peut ni changer le mode, ni ouvrir ou déverrouiller
/// quoi que ce soit. L'effet indirect compte : une lumière que cette règle allume ne doit pas
/// déclencher, de proche en proche, une règle qui ouvre ou change le mode (`is_light` : cet appareil est
/// une lumière).
pub fn rules_with(set: &RuleSet, is_light: &dyn Fn(u64) -> bool) -> Result<(), ApiError> {
    check_rules(set)?;
    face_rules(set, is_light)
}

/// Refuse une règle activée qui ne partirait jamais, sauf si elle était déjà ainsi dans `stored`. À part
/// de [`rules`], que l'import d'une sauvegarde emploie : une vieille règle ne fait pas tout refuser.
pub fn possible_rules(set: &RuleSet, stored: &RuleSet) -> Result<(), ApiError> {
    match set.impossible_rule(Some(stored)) {
        None => Ok(()),
        Some((rule, why)) => Err(bad(&format!(
            "la règle « {} » ne partirait jamais : {why}",
            rule.name
        ))),
    }
}

fn face_rules(set: &RuleSet, is_light: &dyn Fn(u64) -> bool) -> Result<(), ApiError> {
    use std::collections::HashSet;
    // Les règles « sous visage » : celles du filtre, puis celles qu'une lumière allumée par elles
    // déclenche, de proche en proche.
    let mut tainted: HashSet<u64> = set
        .rules
        .iter()
        .filter(|r| r.is_face_restricted())
        .map(|r| r.id)
        .collect();
    let mut lights: HashSet<u64> = HashSet::new();
    loop {
        let before = (tainted.len(), lights.len());
        for rule in set.rules.iter().filter(|r| tainted.contains(&r.id)) {
            for action in &rule.actions {
                if let Action::SetOnOff { node_id, .. } = action {
                    lights.insert(*node_id);
                }
            }
        }
        for rule in &set.rules {
            if matches!(rule.trigger, Trigger::Switch { node_id, .. } if lights.contains(&node_id))
            {
                tainted.insert(rule.id);
            }
        }
        if (tainted.len(), lights.len()) == before {
            break;
        }
    }
    for rule in set.rules.iter().filter(|r| tainted.contains(&r.id)) {
        for action in &rule.actions {
            if let Some(why) = protocol::automation::face_rule_refusal(action, is_light) {
                let cause = if rule.is_face_restricted() {
                    "est déclenchée par un visage reconnu".to_string()
                } else {
                    "est déclenchée par une lumière qu'une règle de reconnaissance des visages allume".to_string()
                };
                return Err(bad(&format!(
                    "la règle « {} » {cause} : elle ne peut pas {why}. Un visage n'est pas une clé (une photo suffirait à le tromper) : seules les notifications, les lumières et la fermeture d'un volet sont permises.",
                    rule.name
                )));
            }
        }
    }
    Ok(())
}

/// Une app d'avant la version 4 du protocole (2.0.0) ne connaît pas le filtre « qui » d'une détection :
/// elle renvoie la règle sans lui, et la règle partirait alors pour n'importe qui. Le serveur la
/// reconnaît à sa connexion, qui ne se nomme pas (`LoginRequest::installation`).
pub fn kept_by_old_client(new: &RuleSet, known: &RuleSet) -> Result<(), ApiError> {
    let filter = |r: &Rule| match &r.trigger {
        Trigger::Detection { faces, .. } => Some(faces.is_some()),
        _ => None,
    };
    for rule in &new.rules {
        let old = known.rules.iter().find(|r| r.id == rule.id);
        if filter(rule) == Some(false) && old.and_then(filter) == Some(true) {
            return Err(bad(&format!(
                "cette app Ostal est trop ancienne : elle effacerait le choix « qui » de la règle « {} ». Rien n'a été changé. Mettez l'app à jour ; si elle l'est déjà, déconnectez-vous puis reconnectez-vous.",
                old.map_or(&rule.name, |r| &r.name)
            )));
        }
    }
    Ok(())
}

fn check_rules(set: &RuleSet) -> Result<(), ApiError> {
    if set.version != 1 {
        return Err(bad("version des règles non prise en charge"));
    }
    if set.rules.len() > MAX_RULES {
        return Err(bad("trop de règles"));
    }
    let mut ids = HashSet::new();
    for rule in &set.rules {
        if !ids.insert(rule.id) {
            return Err(bad("identifiant de règle en double"));
        }
        check_len(&rule.name, MAX_NAME, "nom de règle")?;
        if rule.conditions.len() > MAX_PARTS || rule.actions.len() > MAX_PARTS {
            return Err(bad("trop de conditions ou d'actions"));
        }
        // Un type inconnu (client plus récent que ce serveur) : refusé, jamais enregistré.
        if matches!(rule.trigger, Trigger::Unknown)
            || rule
                .conditions
                .iter()
                .any(|c| matches!(c, Condition::Unknown))
            || rule.actions.iter().any(|a| matches!(a, Action::Unknown))
        {
            return Err(bad(
                "déclencheur, condition ou action inconnus de ce serveur",
            ));
        }
        if let Trigger::Time { hour, minute, .. } = rule.trigger {
            if hour > 23 || minute > 59 {
                return Err(bad("heure invalide"));
            }
        }
        // Le filtre « qui » d'un déclencheur de détection : un compte précis doit avoir un identifiant
        // acceptable (il ne sert qu'à être comparé, jamais comme nom de fichier).
        if let Trigger::Detection {
            faces: Some(protocol::automation::FaceFilter::Person { person }),
            ..
        } = &rule.trigger
        {
            if !crate::faces::library::valid_account(person) {
                return Err(bad("personne invalide dans le déclencheur de détection"));
            }
        }
        for cond in &rule.conditions {
            match cond {
                Condition::TimeBetween { from, to } => {
                    if [from, to].iter().any(|(h, m)| *h > 23 || *m > 59) {
                        return Err(bad("heure invalide"));
                    }
                }
                // Une condition de mode sans mode ne serait jamais vraie : on la refuse plutôt
                // que de laisser une règle muette sans explication.
                Condition::Mode { is } => {
                    if is.is_empty() {
                        return Err(bad("condition de mode sans aucun mode"));
                    }
                    let distinct: HashSet<_> = is.iter().collect();
                    if distinct.len() != is.len() {
                        return Err(bad("mode répété dans une condition"));
                    }
                }
                _ => {}
            }
        }
        for action in &rule.actions {
            match action {
                Action::Notify { title, message } => {
                    check_len(title, MAX_TEXT, "titre")?;
                    check_len(message, MAX_TEXT, "message")?;
                }
                Action::Webhook { url, body } => {
                    check_len(url, MAX_URL, "adresse")?;
                    check_len(body, MAX_BODY, "corps de requête")?;
                    // Une règle désactivée peut garder un brouillon d'adresse (vide, sans
                    // « http », avec un espace) : la v0.2.1 les enregistrait, et l'import les
                    // désactive au lieu de refuser toute la sauvegarde. Elle ne s'exécute jamais
                    // (le moteur ignore les règles désactivées, et l'appel `webhook` revérifie
                    // l'adresse, même pour « Tester »). Une règle activée, elle, doit être complète.
                    if rule.enabled && !crate::automation::is_webhook_url(url) {
                        return Err(bad(
                            "adresse de webhook invalide (http:// ou https:// attendu, sans espace)",
                        ));
                    }
                    // `curl` ne peut pas l'envoyer : l'appel échouerait à chaque fois.
                    if rule.enabled && body.contains('\0') {
                        return Err(bad(
                            "le corps du webhook contient un caractère nul : effacez-le et retapez le texte",
                        ));
                    }
                }
                // Anti-boucle : une règle « quand le mode devient X » qui change le mode garde un
                // délai minimal (deux règles se renvoyant la balle sont bornées par ce délai).
                Action::SetMode { .. }
                    if matches!(rule.trigger, Trigger::Mode { .. })
                        && rule.cooldown_s < protocol::automation::MIN_MODE_COOLDOWN_S =>
                {
                    return Err(bad(
                        "une règle qui change le mode quand le mode change doit attendre au moins 10 s entre deux exécutions",
                    ));
                }
                Action::Delay { seconds } if *seconds > MAX_DELAY_S => {
                    return Err(bad("attente trop longue (une heure au plus)"));
                }
                // Un volet d'extension (Somfy RTS) n'a ni arrêt ni position : refusé ici plutôt
                // que « réussi » par la règle et rejeté plus tard.
                Action::SetCover { node_id, command }
                    if protocol::events::is_extension_id(*node_id)
                        && !matches!(
                            command,
                            protocol::automation::CoverCommand::Open
                                | protocol::automation::CoverCommand::Close
                        ) =>
                {
                    return Err(bad("un volet Somfy (RTS) ne sait qu'ouvrir et fermer"));
                }
                Action::SetCover {
                    command: protocol::automation::CoverCommand::Position(p),
                    ..
                } if *p > 100 => return Err(bad("position de volet invalide")),
                _ => {}
            }
        }
    }
    Ok(())
}

pub fn plan(plan: &HomePlan) -> Result<(), ApiError> {
    if plan.version != 1 {
        return Err(bad("version du plan non prise en charge"));
    }
    if plan.floors.is_empty() {
        return Err(ApiError::with_detail(
            ErrorCode::PlanWithoutFloor,
            "le plan doit avoir au moins un étage",
        ));
    }
    if plan.floors.len() > MAX_FLOORS {
        return Err(bad("trop d'étages"));
    }
    let mut ids = HashSet::new();
    let mut cameras = HashSet::new();
    let mut unique = |id: u64| ids.insert(id);
    let coord_ok = |v: f32| v.is_finite() && v.abs() <= MAX_COORD;
    for floor in &plan.floors {
        if !unique(floor.id) {
            return Err(bad("identifiant en double dans le plan"));
        }
        check_len(&floor.name, MAX_NAME, "nom d'étage")?;
        if floor.rooms.len() > MAX_ROOMS || floor.items.len() > MAX_ITEMS {
            return Err(bad("trop de pièces ou d'objets"));
        }
        for room in &floor.rooms {
            if !unique(room.id) {
                return Err(bad("identifiant en double dans le plan"));
            }
            check_len(&room.name, MAX_NAME, "nom de pièce")?;
            if ![room.x, room.y, room.w, room.h].into_iter().all(coord_ok) {
                return Err(bad("dimensions de pièce invalides"));
            }
        }
        for item in &floor.items {
            if !unique(item.id) {
                return Err(bad("identifiant en double dans le plan"));
            }
            if !coord_ok(item.x) || !coord_ok(item.y) {
                return Err(bad("position d'objet invalide"));
            }
            if !item.rotation.is_finite() || !(0.0..360.0).contains(&item.rotation) {
                return Err(bad("orientation d'objet invalide (0 à 360 degrés)"));
            }
            match &item.kind {
                ItemKind::Decor { label, .. } => check_len(label, MAX_NAME, "libellé")?,
                // Plage de tirage seulement, **pas l'existence** : un plan envoyé juste avant la
                // suppression d'une caméra (ou par un client pas encore au courant) ne doit pas
                // être refusé. `Hub::delete_camera` retire l'objet orphelin, et le client grise
                // ceux qui subsistent (sauvegarde importée…).
                ItemKind::Camera {
                    camera_id,
                    fov,
                    range,
                    ..
                } => {
                    if !protocol::wire::is_camera_id(*camera_id) {
                        return Err(bad("identifiant de caméra invalide"));
                    }
                    if !fov.is_finite() || !(MIN_FOV..=MAX_FOV).contains(fov) {
                        return Err(bad("ouverture de caméra invalide (10 à 180 degrés)"));
                    }
                    if !range.is_finite() || !(MIN_CAMERA_RANGE..=MAX_CAMERA_RANGE).contains(range)
                    {
                        return Err(bad("portée de caméra invalide (0,5 à 50 m)"));
                    }
                    if !cameras.insert(*camera_id) {
                        return Err(bad("caméra placée deux fois sur le plan"));
                    }
                }
                ItemKind::Device { .. } => {}
            }
        }
    }
    // Les volets rattachés à une ouverture : seulement des appareils d'extension (plage de
    // tirage, pas l'existence : une extension éteinte ne doit pas faire refuser le plan). Un lien
    // dont l'objet n'existe pas, ou en double, est retiré par `Hub::set_plan`.
    if let Some(links) = &plan.shutters {
        if links.len() > MAX_ITEMS {
            return Err(bad("trop de volets sur le plan"));
        }
        if links
            .iter()
            .any(|l| !protocol::events::is_extension_id(l.node_id))
        {
            return Err(bad("volet invalide"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::automation::Rule;

    #[test]
    fn rejects_duplicates_and_bad_values() {
        let mut set = RuleSet::default();
        set.rules.push(Rule::new(1));
        assert!(rules(&set).is_ok());
        set.rules.push(Rule::new(1));
        assert!(rules(&set).is_err());
        set.rules.pop();
        set.rules[0].actions = vec![Action::Webhook {
            url: "file:///etc/passwd".into(),
            body: String::new(),
        }];
        assert!(rules(&set).is_err());
        for bad_url in ["http://a/ -K /etc/passwd", "http://a/\nb", "-K http://a"] {
            set.rules[0].actions = vec![Action::Webhook {
                url: bad_url.into(),
                body: String::new(),
            }];
            assert!(rules(&set).is_err(), "{bad_url:?}");
        }
        // Désactivée, la règle peut garder une adresse incomplète ; activée, jamais.
        set.rules[0].enabled = false;
        for draft in ["", "exemple.fr/hook", "http://a b"] {
            set.rules[0].actions = vec![Action::Webhook {
                url: draft.into(),
                body: String::new(),
            }];
            assert!(rules(&set).is_ok(), "{draft:?}");
        }
        // Les bornes de taille restent valables pour une règle désactivée.
        set.rules[0].actions = vec![Action::Webhook {
            url: "x".repeat(MAX_URL + 1),
            body: String::new(),
        }];
        assert!(rules(&set).is_err());
        set.rules[0].enabled = true;
        set.rules[0].actions = vec![Action::Unknown];
        assert!(rules(&set).is_err(), "action inconnue refusée");
        set.rules[0].actions = vec![Action::Delay { seconds: 99_999 }];
        assert!(rules(&set).is_err());
        let mut p = HomePlan::default();
        assert!(plan(&p).is_ok());
        // Un plan sans étage plante les clients : refusé, avec un code à part.
        let none = HomePlan {
            floors: vec![],
            ..HomePlan::default()
        };
        assert_eq!(plan(&none).unwrap_err().code, ErrorCode::PlanWithoutFloor);
        p.floors[0].name = "x".repeat(MAX_NAME + 1);
        assert!(plan(&p).is_err());
    }

    #[test]
    fn a_rule_that_can_never_run_is_refused_unless_it_was_already_there() {
        use protocol::automation::{Condition, Trigger};
        let days = |days| Trigger::Time {
            hour: 21,
            minute: 30,
            days,
        };
        let mut no_day = Rule::new(1);
        no_day.name = "Volets".into();
        no_day.trigger = days([false; 7]);
        let mut empty_range = Rule::new(2);
        empty_range.conditions = vec![Condition::TimeBetween {
            from: (22, 0),
            to: (22, 0),
        }];
        for (rule, word) in [(no_day, "jour"), (empty_range, "plage")] {
            let set = RuleSet {
                rules: vec![rule.clone()],
                ..RuleSet::default()
            };
            let none = RuleSet::default();
            let error = possible_rules(&set, &none).unwrap_err();
            let text = format!("{error:?}");
            assert!(text.contains(word) && text.contains(&rule.name), "{text}");
            // Une ancienne sauvegarde s'importe toujours.
            assert!(rules(&set).is_ok());
            // Déjà enregistrée ainsi : elle ne bloque ni les autres règles, ni son propre arrêt.
            let mut more = set.clone();
            more.rules.push(Rule::new(3));
            assert!(possible_rules(&more, &set).is_ok());
            more.rules[0].enabled = false;
            assert!(possible_rules(&more, &none).is_ok());
            // Désactivée ainsi, elle ne se réactive pas telle quelle.
            assert!(possible_rules(&set, &more).is_err());
        }
    }

    #[test]
    fn an_extension_shutter_only_opens_and_closes_in_a_rule() {
        use protocol::automation::CoverCommand;
        let shutter = protocol::events::EXTENSION_ID_MIN + 1;
        let mut set = RuleSet::default();
        set.rules.push(Rule::new(1));
        for (command, ok) in [
            (CoverCommand::Open, true),
            (CoverCommand::Close, true),
            (CoverCommand::Stop, false),
            (CoverCommand::Position(40), false),
        ] {
            set.rules[0].actions = vec![Action::SetCover {
                node_id: shutter,
                command,
            }];
            assert_eq!(rules(&set).is_ok(), ok, "{command:?}");
        }
        // Un volet Matter ordinaire garde toutes ses commandes.
        set.rules[0].actions = vec![Action::SetCover {
            node_id: 42,
            command: CoverCommand::Stop,
        }];
        assert!(rules(&set).is_ok());
    }

    #[test]
    fn mode_conditions_need_at_least_one_distinct_mode() {
        use protocol::mode::HomeMode;
        let mut set = RuleSet::default();
        set.rules.push(Rule::new(1));
        set.rules[0].trigger = Trigger::Mode {
            to: HomeMode::Absent,
        };
        set.rules[0].conditions = vec![Condition::Mode {
            is: vec![HomeMode::Nuit, HomeMode::Vacances],
        }];
        assert!(rules(&set).is_ok());
        set.rules[0].conditions = vec![Condition::Mode { is: vec![] }];
        assert!(rules(&set).is_err());
        set.rules[0].conditions = vec![Condition::Mode {
            is: vec![HomeMode::Nuit, HomeMode::Nuit],
        }];
        assert!(rules(&set).is_err());
    }

    #[test]
    fn a_mode_rule_that_sets_the_mode_needs_a_cooldown() {
        use protocol::mode::HomeMode;
        let mut set = RuleSet::default();
        let mut rule = Rule::new(1);
        rule.trigger = Trigger::Mode { to: HomeMode::Nuit };
        rule.actions = vec![Action::SetMode {
            mode: HomeMode::Absent,
        }];
        rule.cooldown_s = 0;
        set.rules.push(rule);
        assert!(rules(&set).is_err());
        set.rules[0].cooldown_s = 10;
        assert!(rules(&set).is_ok());
        // Une règle horaire qui change le mode n'a pas cette contrainte.
        set.rules[0].trigger = Trigger::Time {
            hour: 23,
            minute: 0,
            days: [true; 7],
        };
        set.rules[0].cooldown_s = 0;
        assert!(rules(&set).is_ok());
    }

    #[test]
    fn camera_items_are_checked() {
        let item = |camera_id: u64, rotation: f32| protocol::home::Item {
            id: 9,
            kind: ItemKind::camera(camera_id),
            x: 1.0,
            y: 1.0,
            rotation,
        };
        let with = |item| {
            let mut p = HomePlan::default();
            p.floors[0].items.push(item);
            p
        };
        let cam = protocol::wire::CAMERA_ID_MIN + 4;
        assert!(plan(&with(item(cam, 0.0))).is_ok());
        assert!(plan(&with(item(cam, 359.5))).is_ok());
        assert!(
            plan(&with(item(7, 0.0))).is_err(),
            "hors de la plage des caméras"
        );
        for bad_rotation in [-1.0, 360.0, f32::NAN, f32::INFINITY] {
            assert!(
                plan(&with(item(cam, bad_rotation))).is_err(),
                "{bad_rotation}"
            );
        }
    }

    #[test]
    fn camera_field_of_view_and_duplicates_are_checked() {
        use protocol::home::{FovShape, Item};
        let cam = protocol::wire::CAMERA_ID_MIN + 4;
        let item = |id: u64, camera_id: u64, fov: f32, range: f32| Item {
            id,
            kind: ItemKind::Camera {
                camera_id,
                fov,
                range,
                shape: FovShape::Rectangle,
            },
            x: 1.0,
            y: 1.0,
            rotation: 45.0,
        };
        let with = |items: Vec<Item>| {
            let mut p = HomePlan::default();
            p.floors[0].items = items;
            p
        };
        assert!(plan(&with(vec![item(9, cam, 10.0, 0.5)])).is_ok());
        assert!(plan(&with(vec![item(9, cam, 180.0, 50.0)])).is_ok());
        for (fov, range) in [
            (9.9, 3.0),
            (180.1, 3.0),
            (f32::NAN, 3.0),
            (90.0, 0.4),
            (90.0, 50.1),
            (90.0, f32::INFINITY),
            (90.0, f32::NAN),
        ] {
            assert!(
                plan(&with(vec![item(9, cam, fov, range)])).is_err(),
                "{fov} {range}"
            );
        }
        // Une même caméra posée deux fois est refusée ; deux caméras différentes, non.
        assert!(plan(&with(vec![
            item(9, cam, 90.0, 3.0),
            item(10, cam, 90.0, 3.0)
        ]))
        .is_err());
        assert!(plan(&with(vec![
            item(9, cam, 90.0, 3.0),
            item(10, cam + 1, 90.0, 3.0)
        ]))
        .is_ok());
    }

    #[test]
    fn a_camera_that_does_not_exist_is_not_refused_here() {
        // Décision du ticket n° 6 : `validate::plan` ne connaît pas la liste des caméras, et ne
        // doit pas : un plan envoyé avant une suppression passe. L'orphelin est grisé côté client.
        let mut p = HomePlan::default();
        p.floors[0].items.push(protocol::home::Item {
            id: 9,
            kind: ItemKind::camera(protocol::wire::CAMERA_ID_MIN + 123_456),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
        });
        assert!(plan(&p).is_ok());
    }

    use protocol::automation::{CoverCommand, FaceFilter, OnOffCommand};

    fn face_rule(id: u64, filter: Option<FaceFilter>, actions: Vec<Action>) -> Rule {
        let mut r = Rule::new(id);
        r.name = format!("règle {id}");
        r.trigger = Trigger::Detection {
            camera_id: None,
            classes: Vec::new(),
            faces: filter,
        };
        r.actions = actions;
        r
    }

    fn set_of(rules: Vec<Rule>) -> RuleSet {
        RuleSet { version: 1, rules }
    }

    #[test]
    fn a_rule_triggered_by_a_face_cannot_change_the_mode_or_open_anything() {
        let lamp = |n: u64| n == 7;
        let house = || Some(FaceFilter::House);
        let person = || {
            Some(FaceFilter::Person {
                person: "anna".into(),
            })
        };
        for filter in [house, person] {
            // Interdit : mode, adresse web, ouvrir / positionner / arrêter un volet, prise qui n'est pas une lumière.
            for action in [
                Action::SetMode {
                    mode: protocol::mode::HomeMode::Present,
                },
                Action::Webhook {
                    url: "https://example.org/ouvre".into(),
                    body: String::new(),
                },
                Action::SetCover {
                    node_id: 3,
                    command: CoverCommand::Open,
                },
                Action::SetCover {
                    node_id: 3,
                    command: CoverCommand::Position(50),
                },
                Action::SetCover {
                    node_id: 3,
                    command: CoverCommand::Stop,
                },
                Action::SetOnOff {
                    node_id: 9,
                    command: OnOffCommand::On,
                },
            ] {
                let err = rules_with(
                    &set_of(vec![face_rule(1, filter(), vec![action.clone()])]),
                    &lamp,
                )
                .expect_err(&format!("{action:?}"));
                let detail = format!("{err:?}");
                assert!(
                    detail.contains("visage") && detail.contains("règle 1"),
                    "{detail}"
                );
            }
            // Permis : notification, attente, lumière (toutes commandes), fermeture d'un volet.
            let ok = vec![
                Action::Notify {
                    title: "{qui}".into(),
                    message: "x".into(),
                },
                Action::Delay { seconds: 5 },
                Action::SetOnOff {
                    node_id: 7,
                    command: OnOffCommand::Toggle,
                },
                Action::SetCover {
                    node_id: 3,
                    command: CoverCommand::Close,
                },
            ];
            assert!(rules_with(&set_of(vec![face_rule(1, filter(), ok)]), &lamp).is_ok());
        }
        // Inchangés : filtre « inconnu » et règle sans filtre font ce qu'ils veulent.
        let anything = vec![
            Action::SetMode {
                mode: protocol::mode::HomeMode::Absent,
            },
            Action::SetCover {
                node_id: 3,
                command: CoverCommand::Open,
            },
            Action::SetOnOff {
                node_id: 9,
                command: OnOffCommand::On,
            },
        ];
        for filter in [Some(FaceFilter::Unknown), None] {
            assert!(
                rules_with(&set_of(vec![face_rule(1, filter, anything.clone())]), &lamp).is_ok()
            );
        }
        // Sans connaître les appareils (`rules`) : les actions interdites le restent.
        assert!(rules(&set_of(vec![face_rule(
            1,
            Some(FaceFilter::House),
            vec![Action::SetMode {
                mode: protocol::mode::HomeMode::Present
            }]
        )]))
        .is_err());
    }

    #[test]
    fn a_light_turned_on_by_a_face_rule_cannot_open_something_indirectly() {
        let lamp = |n: u64| n == 7;
        // Règle A (visage) allume la lampe 7 ; règle B (« la lampe 7 s'allume ») ouvre un volet.
        let a = face_rule(
            1,
            Some(FaceFilter::House),
            vec![Action::SetOnOff {
                node_id: 7,
                command: OnOffCommand::On,
            }],
        );
        let mut b = Rule::new(2);
        b.name = "ouvre le volet".into();
        b.trigger = Trigger::Switch {
            node_id: 7,
            on: true,
        };
        b.actions = vec![Action::SetCover {
            node_id: 3,
            command: CoverCommand::Open,
        }];
        let err = rules_with(&set_of(vec![a.clone(), b.clone()]), &lamp).unwrap_err();
        let detail = format!("{err:?}");
        assert!(
            detail.contains("ouvre le volet") && detail.contains("lumière"),
            "{detail}"
        );
        // De proche en proche : B allume la lampe 8, qui déclenche C (change le mode).
        let mut b2 = Rule::new(2);
        b2.name = "relais".into();
        b2.trigger = Trigger::Switch {
            node_id: 7,
            on: true,
        };
        b2.actions = vec![Action::SetOnOff {
            node_id: 8,
            command: OnOffCommand::On,
        }];
        let mut c = Rule::new(3);
        c.name = "change le mode".into();
        c.trigger = Trigger::Switch {
            node_id: 8,
            on: true,
        };
        c.actions = vec![Action::SetMode {
            mode: protocol::mode::HomeMode::Present,
        }];
        let lamps = |n: u64| n == 7 || n == 8;
        assert!(rules_with(&set_of(vec![a.clone(), b2, c]), &lamps).is_err());
        // Sans règle de visage, la même chaîne est permise.
        let mut plain = a;
        plain.trigger = Trigger::Time {
            hour: 7,
            minute: 0,
            days: [true; 7],
        };
        assert!(rules_with(&set_of(vec![plain, b]), &lamp).is_ok());
    }
}
