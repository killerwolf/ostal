//! Tests de la reconnaissance des visages : uniquement des visages et signatures **factices**
//! ([`super::fake`]), aucune photo ; tout dans un dossier temporaire.

use std::sync::Mutex;
use std::time::Duration;

use protocol::wire::{DetectedClass, DetectionEventView};

use super::fake::{image, signature};
use super::library::{decode, encode, Library, Member, Sig, MAX_PER_PERSON};
use super::settings::Settings;
use super::*;

const ANNA: &str = "anna0123";
const HAMDI: &str = "hamdi456";

struct Fixture {
    hub: Arc<Hub>,
    dir: PathBuf,
}

fn fixture(tag: &str) -> Fixture {
    let dir = crate::hub::tests::temp(&format!("faces-{tag}"));
    let (hub, _rx) = crate::hub::tests::hub_with(&dir, 64);
    Fixture {
        hub: Arc::new(hub),
        dir,
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.faces().shutdown(&self.hub);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn faces(&self) -> &Faces {
        self.hub.detection().faces()
    }

    fn visages(&self) -> PathBuf {
        self.dir.join("serveur").join("visages")
    }

    /// Allumée, avec le moteur factice.
    fn enable(&self) {
        self.faces()
            .update(Settings {
                enabled: true,
                ..Settings::default()
            })
            .unwrap();
        self.faces().use_fake_engine();
    }

    fn consent(&self, person: &str) {
        self.faces().set_consent(&self.hub, person, true).unwrap();
    }

    fn event(&self, n: u64) -> DetectionEventView {
        DetectionEventView {
            id: format!("{}-7", 1_000_000 + n),
            camera_id: 7,
            camera_name: "Entrée".into(),
            classes: vec![DetectedClass::Personne],
            score: 0.9,
            start: 1000.0 + n as f64,
            end: 1005.0 + n as f64,
            has_clip: false,
            clip_s: 0.0,
            in_progress: false,
            description: None,
            niveau: None,
            faces: Vec::new(),
        }
    }

    /// Un événement enregistré, analysé tout de suite (sans passer par le fil).
    fn seen(&self, n: u64, spec: &str) -> DetectionEventView {
        self.seen_with(n, spec, 0)
    }

    /// Comme `seen`, le passage ayant vu `people` personnes en même temps.
    fn seen_with(&self, n: u64, spec: &str, people: usize) -> DetectionEventView {
        let event = self.event(n);
        let jpeg = image(spec);
        self.hub
            .detection()
            .store()
            .save(event.clone(), Some(&jpeg), None)
            .unwrap();
        let faces = self.faces();
        let job = Job {
            event_id: event.id.clone(),
            jpeg,
            people,
        };
        faces.process(&self.hub, &job);
        self.hub.detection().store().get(&event.id).unwrap()
    }

    fn group_of(&self, event: &DetectionEventView) -> String {
        let lib = self.faces().library();
        lib.groups()
            .iter()
            .find(|g| g.members.iter().any(|m| m.event_id == event.id))
            .map(|g| g.id.clone())
            .expect("groupe de l'événement")
    }

    fn files_in(&self, sub: &str) -> usize {
        std::fs::read_dir(self.visages().join(sub))
            .map(|d| d.count())
            .unwrap_or(0)
    }
}

fn wait(what: &str, mut condition: impl FnMut() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("délai dépassé : {what}");
}

#[test]
fn it_is_off_by_default_and_writes_nothing() {
    let f = fixture("off");
    assert!(!f.faces().settings().enabled);
    let status = f.faces().status(None);
    assert!(!status.enabled && !status.available);
    assert_eq!(status.engine, OFF);
    assert_eq!((status.threshold_day, status.threshold_night), (0.40, 0.55));

    // Même avec un moteur, éteinte : un passage ne fait rien.
    f.faces().use_fake_engine();
    let event = f.event(1);
    f.hub
        .detection()
        .store()
        .save(event.clone(), Some(&image("7")), None)
        .unwrap();
    f.faces().on_close(&f.hub, &event, &image("7"), 0);
    assert!(lock(&f.faces().shared.queue).jobs.is_empty());
    assert!(!*lock(&f.faces().worker_started), "aucun fil lancé");
    assert!(
        !f.dir.join("serveur").join("visages").exists(),
        "aucun fichier écrit, aucun dossier créé"
    );
}

#[test]
fn switched_on_without_a_real_engine_says_so_and_does_nothing() {
    let f = fixture("noengine");
    f.faces()
        .update(Settings {
            enabled: true,
            ..Settings::default()
        })
        .unwrap();
    let status = f.faces().status(None);
    assert!(status.enabled && !status.available);
    assert_eq!(status.engine, ENGINE_UNAVAILABLE);
    let event = f.event(1);
    f.hub
        .detection()
        .store()
        .save(event.clone(), Some(&image("7")), None)
        .unwrap();
    f.faces().on_close(&f.hub, &event, &image("7"), 0);
    assert!(lock(&f.faces().shared.queue).jobs.is_empty());
    assert!(!f.visages().join("inconnus.json").exists());
    assert!(!f.visages().join("personnes").exists());
}

#[test]
fn settings_are_kept_in_a_private_file_and_read_back() {
    let f = fixture("settings");
    f.faces()
        .update(Settings {
            enabled: true,
            threshold_day: 0.4,
            threshold_night: 0.6,
        })
        .unwrap();
    let again = Faces::new(&f.dir, &f.dir.join("models"), false);
    assert_eq!(again.settings().threshold_night, 0.6);
    assert!(again.settings().enabled);
    // Rien n'est jamais en démonstration.
    let demo = Faces::new(&f.dir, &f.dir.join("models"), true);
    assert!(!demo.settings().enabled);
}

#[test]
fn a_passage_is_analysed_by_the_worker_and_the_event_gets_its_faces() {
    let f = fixture("worker");
    f.enable();
    let event = f.event(1);
    let jpeg = image("7;8");
    f.hub
        .detection()
        .store()
        .save(event.clone(), Some(&jpeg), None)
        .unwrap();
    f.faces().on_close(&f.hub, &event, &jpeg, 0);
    wait("les visages de l'événement", || {
        f.hub
            .detection()
            .store()
            .get(&event.id)
            .is_some_and(|e| e.faces.len() == 2)
    });
    let faces = f.hub.detection().store().get(&event.id).unwrap().faces;
    assert!(
        faces.iter().all(|m| m.person.is_none()),
        "personne n'est nommé"
    );
    assert_eq!(f.faces().status(None).unknown_groups, 2);
    // Pas une personne (chien seul) : rien.
    let mut dog = f.event(2);
    dog.classes = vec![DetectedClass::Chien];
    f.faces().on_close(&f.hub, &dog, &image("9"), 0);
    assert!(lock(&f.faces().shared.queue).jobs.is_empty());
}

#[test]
fn faces_are_grouped_then_named_then_recognised_with_the_best_person() {
    let f = fixture("flow");
    f.enable();
    f.consent(ANNA);
    f.consent(HAMDI);
    // Trois passages de la personne 7, un de la personne 8.
    let a = f.seen(1, "7");
    let b = f.seen(2, "7~1");
    let c = f.seen(3, "7~2");
    let d = f.seen(4, "8");
    assert_eq!(a.faces.len(), 1);
    assert_eq!(
        f.faces().status(None).unknown_groups,
        2,
        "7 ensemble, 8 à part"
    );
    let group = f.group_of(&a);
    assert_eq!(group, f.group_of(&b));
    assert_eq!(group, f.group_of(&c));
    assert_ne!(group, f.group_of(&d));

    // « C'est Anna » : le groupe passe chez elle et les trois événements prennent son nom.
    f.faces().assign_group(&f.hub, &group, ANNA).unwrap();
    let store = f.hub.detection().store();
    for id in [&a.id, &b.id, &c.id] {
        let event = store.get(id).unwrap();
        assert_eq!(event.faces[0].person.as_deref(), Some(ANNA));
    }
    assert_eq!(store.get(&d.id).unwrap().faces[0].person, None);
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 3);

    // Un nouveau passage de 7, autre vue : reconnue, signature ajoutée.
    let e = f.seen(5, "7~1;8");
    assert_eq!(e.faces.len(), 2);
    assert_eq!(e.faces[0].person.as_deref(), Some(ANNA));
    assert!(e.faces[0].score >= 0.40);
    assert_eq!(e.faces[1].person, None, "8 reste inconnu");
    // Une autre vue de 7 (variante inédite) est gardée ; la même (doublon) ne l'est pas.
    f.seen(6, "7~3");
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 4);
    f.seen(7, "7~3");
    assert_eq!(
        f.faces().status(Some(ANNA)).my_signatures,
        4,
        "doublon refusé"
    );
}

#[test]
fn the_best_person_wins_and_each_person_is_listed_once() {
    let f = fixture("best");
    f.enable();
    f.consent(ANNA);
    f.consent(HAMDI);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    let b = f.seen(2, "8");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&b), HAMDI)
        .unwrap();
    let event = f.seen(3, "8~1;7~1;7~2");
    let who: Vec<_> = event.faces.iter().map(|m| m.person.as_deref()).collect();
    assert_eq!(who, vec![Some(HAMDI), Some(ANNA)], "Anna une seule fois");
}

#[test]
fn thresholds_differ_by_day_and_night() {
    let f = fixture("night");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    // Une vue assez différente : on mesure sa similarité et on place les seuils autour.
    let cosine = signature(7, 0).cosine(&signature(7, 5));
    f.faces()
        .update(Settings {
            enabled: true,
            threshold_day: cosine - 0.02,
            threshold_night: cosine + 0.02,
        })
        .unwrap();
    // De nuit d'abord (une vue reconnue est apprise : la même vue ensuite serait un doublon exact).
    let night = f.seen(2, "7~5!n");
    assert_eq!(night.faces[0].person, None, "de nuit : plus strict");
    let day = f.seen(3, "7~5");
    assert_eq!(day.faces[0].person.as_deref(), Some(ANNA), "{cosine}");
}

#[test]
fn unusable_faces_count_as_unknown_but_leave_nothing_behind() {
    let f = fixture("quality");
    f.enable();
    // Un seul visage, trop flou : il figure comme inconnu, sans signature, vignette ni groupe.
    let event = f.seen(1, "7@0.3");
    assert_eq!(event.faces.len(), 1);
    assert_eq!(event.faces[0].person, None);
    assert_eq!(f.faces().status(None).unknown_groups, 0);
    assert!(!f.visages().join("vignettes").exists() || f.files_in("vignettes") == 0);
    assert!(f.faces().library().all_sig_ids().is_empty());
    // Un flou et un net : les deux comptent, seul le net est rangé (rang 1).
    let two = f.seen(2, "7@0.3;8");
    assert_eq!(two.faces.len(), 2, "le flou compte aussi");
    assert!(two.faces.iter().all(|m| m.person.is_none()));
    assert_eq!(
        f.faces().library().all_sig_ids().len(),
        1,
        "une seule signature"
    );
}

#[test]
fn an_unusable_face_next_to_a_recognised_one_keeps_the_alert_and_cannot_be_named() {
    let f = fixture("unusable-mixed");
    f.enable();
    named_anna(&f);
    f.consent(HAMDI);
    // Anna (7) nette, un inconnu (8) de profil (qualité 0,3) : le passage n'est pas « tout reconnu ».
    let event = f.seen(1, "7~1;8@0.3");
    assert_eq!(event.faces.len(), 2);
    assert_eq!(event.faces[0].person.as_deref(), Some(ANNA));
    assert_eq!(event.faces[1].person, None);
    // Décision d'Hamdi : avec quelqu'un de la maison reconnu, l'inconnu qui l'accompagne ne déclenche pas d'alerte
    // en Présent et Nuit ; `faces` le compte quand même (filtre « inconnu » vrai, « maison » faux).
    assert!(event.has_house_member());
    assert!(protocol::automation::FaceFilter::Unknown.matches(&event.faces));
    assert!(!protocol::automation::FaceFilter::House.matches(&event.faces));
    // « C'est… » sur ce visage sans signature : une erreur claire, et rien n'est modifié.
    let before = f.faces().library().all_sig_ids();
    let err = f
        .faces()
        .correct_event_face(&f.hub, &event.id, 1, Some(HAMDI))
        .unwrap_err();
    assert!(
        matches!(&err, FacesError::Invalid(why) if why.contains("inexploitable")),
        "{err:?}"
    );
    assert_eq!(f.faces().library().all_sig_ids(), before);
    // Le rang 0 (Anna, avec signature) se corrige toujours.
    f.faces()
        .correct_event_face(&f.hub, &event.id, 0, None)
        .unwrap();
}

#[test]
fn more_people_seen_than_faces_found_adds_unknowns() {
    let f = fixture("people-count");
    f.enable();
    named_anna(&f);
    // Le passage a vu deux personnes à la fois, l'image ne montre qu'Anna : l'autre est un inconnu.
    let event = f.seen_with(1, "7~1", 2);
    assert_eq!(event.faces.len(), 2);
    assert_eq!(event.faces[0].person.as_deref(), Some(ANNA));
    assert_eq!(event.faces[1].person, None);
    assert!(event.has_house_member());
    // Autant de personnes que de visages : rien de plus.
    let one = f.seen_with(2, "7~1", 1);
    assert_eq!(one.faces.len(), 1);
    assert!(one.has_house_member());
    // Deux visages de l'image rattachés à la même personne fusionnent en une entrée, mais deux
    // personnes vues en même temps ne sont pas la même : l'autre compte comme inconnue.
    let twin = f.seen_with(4, "7~1;7~2", 2);
    assert_eq!(twin.faces.len(), 2, "{:?}", twin.faces);
    assert_eq!(
        twin.faces[0].person.as_deref(),
        Some(ANNA),
        "le rang d'Anna ne bouge pas"
    );
    assert_eq!(twin.faces[1].person, None);
    assert!(twin.has_house_member());
    {
        let lib = f.faces().library();
        assert!(!lib.find_all_by_link(&twin.id, 0).is_empty());
        assert!(
            lib.find_all_by_link(&twin.id, 1).is_empty(),
            "l'inconnu en trop n'a pas de signature"
        );
    }
    // Personne de reconnu : on ne rajoute rien (aucune alerte n'était coupée).
    let nobody = f.seen_with(3, "", 2);
    assert!(nobody.faces.is_empty());
}

#[test]
fn a_person_without_consent_cannot_be_named() {
    let f = fixture("consent");
    f.enable();
    let a = f.seen(1, "7");
    let group = f.group_of(&a);
    assert!(matches!(
        f.faces().assign_group(&f.hub, &group, ANNA),
        Err(FacesError::NoConsent)
    ));
    assert!(matches!(
        f.faces()
            .assign_signature(&f.hub, "0123456789abcdef", Some(ANNA)),
        Err(FacesError::NoConsent)
    ));
    assert!(matches!(
        f.faces().assign_group(&f.hub, &group, "../x"),
        Err(FacesError::Invalid(_)) | Err(FacesError::NoConsent)
    ));
    f.consent(ANNA);
    f.faces().assign_group(&f.hub, &group, ANNA).unwrap();
    assert!(f.faces().status(Some(ANNA)).my_consent);
    // Un groupe inconnu : introuvable.
    assert!(matches!(
        f.faces().assign_group(&f.hub, "0123456789abcdef", ANNA),
        Err(FacesError::NotFound)
    ));
}

#[test]
fn forgetting_erases_everything_and_old_events_go_back_to_person() {
    let f = fixture("forget");
    f.enable();
    f.consent(ANNA);
    f.consent(HAMDI);
    let a = f.seen(1, "7;8");
    // Anna (7) est nommée, 8 reste inconnu au rang 1.
    let group7 = f.faces().library().groups()[0].id.clone();
    let named = {
        let lib = f.faces().library();
        let g = lib
            .groups()
            .iter()
            .find(|g| g.members.iter().any(|m| m.slot == 0))
            .unwrap();
        g.id.clone()
    };
    assert_eq!(group7.len(), 16);
    f.faces().assign_group(&f.hub, &named, ANNA).unwrap();
    f.seen(2, "7~1");
    assert!(f.files_in("personnes") == 1 && f.files_in("vignettes") >= 3);
    let before = f.hub.detection().store().get(&a.id).unwrap();
    assert_eq!(before.faces[0].person.as_deref(), Some(ANNA));

    let erased = f.faces().forget(&f.hub, ANNA).unwrap();
    assert!(erased >= 2);
    assert_eq!(f.files_in("personnes"), 0, "plus de fichier de la personne");
    // Il ne reste que la vignette de l'inconnu 8.
    assert_eq!(f.files_in("vignettes"), 1);
    let store = f.hub.detection().store();
    let after = store.get(&a.id).unwrap();
    assert_eq!(after.faces.len(), 1, "l'entrée d'Anna a disparu");
    assert_eq!(after.faces[0].person, None, "l'inconnu 8 est resté");
    assert!(
        store.get(&f.event(2).id).unwrap().faces.is_empty(),
        "« Personne »"
    );
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 0);
    // Le rang de l'inconnu a suivi : le nommer corrige bien l'événement.
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), HAMDI)
        .unwrap();
    assert_eq!(
        store.get(&a.id).unwrap().faces[0].person.as_deref(),
        Some(HAMDI)
    );
}

#[test]
fn withdrawing_consent_forgets_the_face() {
    let f = fixture("withdraw");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    f.faces().set_consent(&f.hub, ANNA, false).unwrap();
    assert!(!f.faces().status(Some(ANNA)).my_consent);
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 0);
    assert!(f
        .hub
        .detection()
        .store()
        .get(&a.id)
        .unwrap()
        .faces
        .is_empty());
    assert_eq!(f.files_in("personnes"), 0);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!f.visages().join("consentements.json").exists());
}

#[test]
fn forgetting_works_when_switched_off_and_without_engine() {
    let f = fixture("forget-off");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    f.faces().update(Settings::default()).unwrap();
    f.faces().set_engine(None);
    f.faces().forget(&f.hub, ANNA).unwrap();
    assert_eq!(f.files_in("personnes"), 0);
    assert_eq!(f.files_in("vignettes"), 0);
}

#[test]
fn a_correction_moves_a_signature_between_people_and_unknowns() {
    let f = fixture("correct");
    f.enable();
    f.consent(ANNA);
    f.consent(HAMDI);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    let sig = f.faces().library().person_sigs(ANNA)[0].id.clone();
    // « Ce n'est pas Anna » : la signature retourne aux inconnus.
    f.faces().assign_signature(&f.hub, &sig, None).unwrap();
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 0);
    assert_eq!(f.faces().status(None).unknown_groups, 1);
    assert!(f.faces().thumb(&sig).is_some(), "la vignette a suivi");
    // « C'est Hamdi » : elle entre dans sa fiche.
    f.faces()
        .assign_signature(&f.hub, &sig, Some(HAMDI))
        .unwrap();
    assert_eq!(f.faces().status(Some(HAMDI)).my_signatures, 1);
    assert_eq!(f.faces().status(None).unknown_groups, 0);
    assert!(matches!(
        f.faces().assign_signature(&f.hub, "ffffffffffffffff", None),
        Err(FacesError::NotFound)
    ));
}

#[test]
fn an_unknown_group_can_be_merged_ignored_and_expires_with_its_thumbnails() {
    let f = fixture("groups");
    f.enable();
    let a = f.seen(1, "7");
    let b = f.seen(2, "8");
    let (ga, gb) = (f.group_of(&a), f.group_of(&b));
    f.faces().ignore_group(&f.hub, &ga, true).unwrap();
    let view = f.faces().groups(&|_| None);
    assert!(view.groups.iter().find(|g| g.id == ga).unwrap().ignored);
    f.faces().merge_groups(&f.hub, &ga, &gb).unwrap();
    let view = f.faces().groups(&|_| None);
    assert_eq!(view.groups.len(), 1);
    assert_eq!(view.groups[0].count, 2);
    assert!(
        !view.groups[0].ignored,
        "proposé dès que l'un des deux l'était"
    );
    assert!(matches!(
        f.faces().merge_groups(&f.hub, &ga, &ga),
        Err(FacesError::Invalid(_))
    ));
    assert_eq!(f.files_in("vignettes"), 2);
    // 7 jours plus tard : le groupe et ses vignettes ont disparu.
    let week = crate::detection::store::RETENTION.as_secs_f64();
    assert_eq!(f.faces().library().prune(now() + week + 10.0, week), 2);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!f.visages().join("inconnus.json").exists());
}

#[test]
fn a_person_keeps_at_most_fifty_signatures_and_the_most_redundant_goes() {
    let f = fixture("cap");
    let mut lib = Library::open(Some(&f.dir));
    lib.set_consent(ANNA, true).unwrap();
    let sig = |seed: u64, variant: u64| Sig {
        id: library::new_id(),
        night: false,
        vec: signature(seed, variant),
        at: 0.0,
        link: None,
    };
    for seed in 100..150 {
        assert!(lib.add_to_person(ANNA, sig(seed, 0), Some(b"v")).unwrap());
    }
    assert_eq!(lib.person_sigs(ANNA).len(), MAX_PER_PERSON);
    // Une 51e : presque la même que la 100e (similarité < 0,98 mais la plus proche d'une autre).
    lib.add_to_person(ANNA, sig(100, 1), Some(b"v")).unwrap();
    assert_eq!(lib.person_sigs(ANNA).len(), MAX_PER_PERSON);
    let twins = lib
        .person_sigs(ANNA)
        .iter()
        .filter(|s| s.vec.cosine(&signature(100, 0)) > 0.8)
        .count();
    assert_eq!(twins, 1, "des deux sosies, un seul est resté");
    // Pas d'orphelin : autant de vignettes que de signatures.
    let thumbs = std::fs::read_dir(f.dir.join("serveur/visages/vignettes"))
        .unwrap()
        .count();
    assert_eq!(thumbs, MAX_PER_PERSON);
}

#[test]
fn files_are_private_and_the_binary_format_round_trips() {
    let f = fixture("perms");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7;8");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();

    use std::os::unix::fs::PermissionsExt;
    let mut checked = 0;
    let mut stack = vec![f.visages()];
    while let Some(path) = stack.pop() {
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        if path.is_dir() {
            assert_eq!(mode, 0o700, "{}", path.display());
            stack.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path()),
            );
        } else {
            assert_eq!(mode, 0o600, "{}", path.display());
            checked += 1;
        }
    }
    assert!(
        checked >= 4,
        "réglages, consentements, personne, inconnus, vignettes"
    );

    // Rouvert : mêmes personnes, mêmes groupes.
    let reopened = Library::open(Some(&f.dir));
    assert_eq!(reopened.person_sigs(ANNA).len(), 1);
    assert_eq!(reopened.groups().len(), 1);
    assert!(reopened.has_consent(ANNA));

    let sigs = vec![Sig {
        id: "0123456789abcdef".into(),
        night: true,
        vec: signature(3, 0),
        at: 12.5,
        link: Some(("1700-9".into(), 3)),
    }];
    let bytes = encode(&sigs);
    assert_eq!(decode(&bytes).unwrap(), sigs);
    // Fichiers abîmés ou piégés : jamais de panique, simplement refusés.
    assert!(decode(&bytes[..bytes.len() - 1]).is_none());
    assert!(decode(b"OSF1\xff\xff\xff\xff").is_none());
    assert!(decode(b"").is_none());
    assert!(decode(b"XXXX\0\0\0\0").is_none());
}

#[test]
fn nothing_secret_shows_in_debug_output() {
    let sig = Sig {
        id: "0123456789abcdef".into(),
        night: false,
        vec: signature(5, 0),
        link: None,
        at: 0.0,
    };
    let member = Member {
        sig: sig.clone(),
        event_id: "1-2".into(),
        slot: 0,
    };
    for text in [format!("{sig:?}"), format!("{member:?}")] {
        let number = format!("{:.4}", sig.vec.values()[0]);
        assert!(!text.contains(&number), "{text}");
        assert!(text.contains("Signature(…)"), "{text}");
    }
    let found = fake::FakeEngine.analyse(&image("5")).unwrap();
    assert!(!format!("{:?}", found[0]).contains("Signature"));
}

#[test]
fn erase_all_removes_the_whole_folder_but_the_settings() {
    let f = fixture("erase");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7;8");
    f.faces().assign_group(&f.hub, &f.group_of(&a), ANNA).ok();
    let erased = f.faces().erase_all(&f.hub).unwrap();
    assert!(erased >= 2);
    assert!(f
        .hub
        .detection()
        .store()
        .get(&a.id)
        .unwrap()
        .faces
        .is_empty());
    assert_eq!(f.files_in("personnes"), 0);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!f.visages().join("inconnus.json").exists());
    assert!(f.visages().join("reglages.json").exists());
}

#[test]
fn bad_files_are_ignored_not_fatal() {
    let f = fixture("badfiles");
    let root = f.visages();
    std::fs::create_dir_all(root.join("personnes")).unwrap();
    std::fs::write(root.join("inconnus.json"), "{pas du json").unwrap();
    std::fs::write(root.join("personnes").join("anna0123.bin"), b"abc").unwrap();
    std::fs::write(root.join("personnes").join("../evil.bin"), b"abc").ok();
    let lib = Library::open(Some(&f.dir));
    assert!(lib.groups().is_empty() && lib.person_sigs(ANNA).is_empty());
}

#[test]
fn correcting_an_event_face_moves_its_signature_and_teaches_the_server() {
    let f = fixture("event-face");
    f.enable();
    f.consent(ANNA);
    f.consent(HAMDI);
    let a = f.seen(1, "7;8");
    // 7 est au rang 0, 8 au rang 1 : on nomme les deux groupes.
    let named = |slot: usize| {
        let lib = f.faces().library();
        lib.groups()
            .iter()
            .find(|g| g.members.iter().any(|m| m.slot == slot))
            .unwrap()
            .id
            .clone()
    };
    let (g7, g8) = (named(0), named(1));
    f.faces().assign_group(&f.hub, &g7, ANNA).unwrap();
    f.faces().assign_group(&f.hub, &g8, HAMDI).unwrap();
    let store = f.hub.detection().store();
    let who = |id: &str| -> Vec<Option<String>> {
        store
            .get(id)
            .unwrap()
            .faces
            .iter()
            .map(|m| m.person.clone())
            .collect()
    };
    assert_eq!(who(&a.id), vec![Some(ANNA.into()), Some(HAMDI.into())]);

    // « Ce n'est pas Anna » : le rang 0 redevient inconnu et sa signature retourne aux inconnus,
    // avec son lien (le groupe sait encore de quel événement elle vient).
    // Hamdi ne peut pas le dire à la place d'Anna, même si les rangs ont bougé entre-temps.
    assert!(matches!(
        f.faces().not_me(&f.hub, &a.id, 0, HAMDI),
        Err(FacesError::NotFound)
    ));
    assert_eq!(who(&a.id), vec![Some(ANNA.into()), Some(HAMDI.into())]);
    f.faces().not_me(&f.hub, &a.id, 0, ANNA).unwrap();
    assert_eq!(who(&a.id), vec![None, Some(HAMDI.into())]);
    assert_eq!(f.faces().status(Some(ANNA)).my_signatures, 0);
    assert_eq!(f.faces().library().groups().len(), 1);
    assert_eq!(f.faces().library().groups()[0].members[0].event_id, a.id);

    // « C'est Hamdi » : Hamdi figure déjà dans l'événement, les deux entrées n'en font qu'une.
    f.faces()
        .correct_event_face(&f.hub, &a.id, 0, Some(HAMDI))
        .unwrap();
    assert_eq!(who(&a.id), vec![Some(HAMDI.into())]);
    assert_eq!(f.faces().status(Some(HAMDI)).my_signatures, 2);
    // Sans accord, ou un rang qui n'existe pas : refusé, rien ne change.
    assert!(matches!(
        f.faces().correct_event_face(&f.hub, &a.id, 5, None),
        Err(FacesError::NotFound)
    ));
    assert!(matches!(
        f.faces().correct_event_face(&f.hub, "1-1", 0, None),
        Err(FacesError::NotFound)
    ));
    f.faces().set_consent(&f.hub, ANNA, false).unwrap();
    f.faces().set_consent(&f.hub, HAMDI, true).unwrap();
}

#[test]
fn a_recognised_face_can_be_unnamed_after_a_restart_and_groups_list_their_cameras() {
    let f = fixture("event-face-restart");
    f.enable();
    f.consent(ANNA);
    let a = f.seen(1, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
    // Un second passage reconnu : sa signature garde le lien avec son événement, sur disque.
    let b = f.seen(2, "7~1");
    assert_eq!(b.faces[0].person.as_deref(), Some(ANNA));
    let reopened = Library::open(Some(&f.dir));
    assert!(reopened.find_by_link(&b.id, 0).is_some());
    assert!(reopened.find_by_link(&a.id, 0).is_some());
    assert!(reopened.find_by_link(&b.id, 1).is_none());

    // Les caméras d'un groupe viennent des identifiants de ses événements (`<ms>-<caméra>`).
    let c = f.seen(3, "9");
    let view = f
        .faces()
        .groups(&|id| (id == ANNA).then(|| "Anna".to_string()));
    let group = view.groups.iter().find(|g| g.id == f.group_of(&c)).unwrap();
    assert_eq!(group.cameras, vec!["7".to_string()]);
    assert_eq!(view.people[0].count, 2);
}

#[test]
fn the_old_binary_format_without_links_is_still_read() {
    // OSF1 : 17 octets d'en-tête de signature et 128 f32, sans lien.
    let sig = signature(4, 0);
    let mut old = b"OSF1".to_vec();
    old.extend_from_slice(&1u32.to_le_bytes());
    old.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    old.push(1);
    old.extend_from_slice(&5.5f64.to_le_bytes());
    for v in sig.values() {
        old.extend_from_slice(&v.to_le_bytes());
    }
    let read = decode(&old).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(
        (read[0].id.as_str(), read[0].night, read[0].link.clone()),
        ("0102030405060708", true, None)
    );
    assert!(decode(&old[..old.len() - 1]).is_none());
}

#[test]
fn merging_two_faces_of_an_event_keeps_every_signature_reachable() {
    let f = fixture("event-merge");
    f.enable();
    f.consent(HAMDI);
    // Rang 0 : la personne 8, nommée Hamdi ; rang 1 : la personne 7, encore inconnue.
    let a = f.seen(1, "8;7");
    let group8 = {
        let lib = f.faces().library();
        lib.groups()
            .iter()
            .find(|g| g.members.iter().any(|m| m.slot == 0))
            .unwrap()
            .id
            .clone()
    };
    f.faces().assign_group(&f.hub, &group8, HAMDI).unwrap();
    // « C'est Hamdi » sur le rang 1 : les deux entrées n'en font plus qu'une (rang 0).
    f.faces()
        .correct_event_face(&f.hub, &a.id, 1, Some(HAMDI))
        .unwrap();
    let store = f.hub.detection().store();
    assert_eq!(store.get(&a.id).unwrap().faces.len(), 1);
    assert_eq!(f.faces().status(Some(HAMDI)).my_signatures, 2);
    // Les deux signatures sont encore liées au visage restant : « Ce n'est pas Hamdi » les renvoie
    // toutes les deux aux inconnus, aucune ne reste chez lui.
    f.faces()
        .correct_event_face(&f.hub, &a.id, 0, None)
        .unwrap();
    assert_eq!(f.faces().status(Some(HAMDI)).my_signatures, 0);
    assert_eq!(store.get(&a.id).unwrap().faces[0].person, None);
    let lib = f.faces().library();
    assert_eq!(
        lib.groups().iter().map(|g| g.members.len()).sum::<usize>(),
        2
    );
    assert!(lib
        .groups()
        .iter()
        .flat_map(|g| &g.members)
        .all(|m| m.event_id == a.id && m.slot == 0));
}

#[test]
fn the_engine_state_never_waits_and_follows_the_switch() {
    let f = fixture("engine-state");
    assert_eq!(f.faces().engine_state(), EngineState::Off);
    f.faces()
        .update(Settings {
            enabled: true,
            ..Settings::default()
        })
        .unwrap();
    assert_eq!(f.faces().engine_state(), EngineState::NotLoaded);
    // Pas de modèles dans ce dossier : le chargement dit « indisponible », sans raison.
    f.faces().load_engine();
    assert_eq!(f.faces().engine_state(), EngineState::Unavailable(None));
    f.faces().use_fake_engine();
    assert!(
        matches!(f.faces().engine_state(), EngineState::Ready(name) if name.contains("factice"))
    );
    // Éteinte : le moteur est lâché ; rallumée : à recharger.
    f.faces().update(Settings::default()).unwrap();
    assert_eq!(f.faces().engine_state(), EngineState::Off);
    f.faces()
        .update(Settings {
            enabled: true,
            ..Settings::default()
        })
        .unwrap();
    assert_eq!(f.faces().engine_state(), EngineState::NotLoaded);
}

// ---------------------------------------------------------------------------
// Notifications : la fin du passage attend les visages (au plus FACES_WAIT)
// ---------------------------------------------------------------------------

/// Un faux service de push qui compte les messages (jamais le réseau).
#[derive(Default)]
struct CountingPush {
    sent: Mutex<usize>,
}

impl crate::push::transport::Transport for CountingPush {
    fn post(
        &self,
        _request: &crate::push::transport::PushRequest,
    ) -> Result<crate::push::transport::PushReply, crate::push::transport::SendError> {
        *self.sent.lock().unwrap() += 1;
        Ok(crate::push::transport::PushReply {
            status: 201,
            retry_after: None,
        })
    }
}

impl CountingPush {
    fn count(&self) -> usize {
        *self.sent.lock().unwrap()
    }
}

/// Un moteur lent : il met `delay` à répondre (le délai des notifications se dépasse).
struct SlowEngine(Duration);

impl FaceEngine for SlowEngine {
    fn name(&self) -> String {
        "moteur lent (essais)".into()
    }

    fn analyse(&self, jpeg: &[u8]) -> Result<Vec<FoundFace>, String> {
        std::thread::sleep(self.0);
        fake::FakeEngine.analyse(jpeg)
    }
}

/// Une maison avec un appareil abonné (vecteurs de test publics de la RFC 8291 : aucune vraie
/// clé), un faux service de push, Anna reconnue sur le visage « 7 ».
fn house(tag: &str) -> (Fixture, Arc<CountingPush>) {
    let f = fixture(tag);
    let service = Arc::new(CountingPush::default());
    f.hub.push().set_transport(service.clone());
    f.hub
        .push()
        .subscribe(
            protocol::wire::PushSubscribeRequest {
                endpoint: "https://web.push.apple.com/QGuQyavXutnMH".into(),
                keys: protocol::wire::PushKeys {
                    p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
                    auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
                },
                label: "iPhone de test".into(),
                categories: None,
        explicit: false,
            },
            "",
        )
        .unwrap();
    f.hub
        .set_account_names(Arc::new(|id| (id == ANNA).then(|| "Anna".to_string())));
    (f, service)
}

/// La fin d'un passage, comme le fait l'écriture des événements : la reconnaissance, puis le message.
fn passage_ends(f: &Fixture, n: u64, spec: &str) -> DetectionEventView {
    let event = f.event(n);
    let jpeg = image(spec);
    let saved = f
        .hub
        .detection()
        .store()
        .save(event, Some(&jpeg), None)
        .unwrap();
    f.faces().on_close(&f.hub, &saved, &jpeg, 0);
    f.hub.push_detection_closed(&saved);
    saved
}

fn named_anna(f: &Fixture) {
    f.consent(ANNA);
    let a = f.seen(900, "7");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), ANNA)
        .unwrap();
}

fn settle(what: &str, mut condition: impl FnMut() -> bool) {
    wait(what, &mut condition);
}

#[test]
fn a_recognised_person_is_not_notified_at_home_but_is_when_away() {
    let (f, service) = house("push-house");
    f.enable();
    named_anna(&f);
    let before = service.count();
    // Présent (par défaut) : Anna reconnue, aucune notification.
    let at_home = passage_ends(&f, 1, "7~1");
    settle("les visages", || {
        f.hub
            .detection()
            .store()
            .get(&at_home.id)
            .is_some_and(|e| !e.faces.is_empty())
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        service.count(),
        before,
        "reconnue en Présent : pas de notification"
    );
    // Absent : elle part quand même.
    f.hub
        .set_mode(
            protocol::mode::HomeMode::Absent,
            protocol::mode::ModeSource::ServerApp,
        )
        .unwrap();
    passage_ends(&f, 2, "7~1");
    settle("la notification en Absent", || {
        service.count() == before + 1
    });
    // Un inconnu, en Présent : comme aujourd'hui, elle part.
    f.hub
        .set_mode(
            protocol::mode::HomeMode::Present,
            protocol::mode::ModeSource::ServerApp,
        )
        .unwrap();
    passage_ends(&f, 3, "8");
    settle("la notification d'un inconnu", || {
        service.count() == before + 2
    });
}

#[test]
fn a_slow_recognition_does_not_hold_the_alert_back_and_it_leaves_without_a_name() {
    let (f, service) = house("push-slow");
    f.enable();
    named_anna(&f);
    // Le moteur met 1,5 s ; la maison n'attend que 0,2 s.
    f.faces()
        .set_engine(Some(Arc::new(SlowEngine(Duration::from_millis(1500)))));
    f.faces().set_wait(Duration::from_millis(200));
    let before = service.count();
    let started = std::time::Instant::now();
    let saved = passage_ends(&f, 1, "7~1");
    // Anna serait reconnue (donc silence en Présent), mais l'attente est dépassée : dans le doute,
    // l'alerte part, sans nom, bien avant la fin de l'analyse.
    settle("l'alerte sans nom", || service.count() == before + 1);
    assert!(
        started.elapsed() < Duration::from_millis(1400),
        "{:?}",
        started.elapsed()
    );
    assert!(
        f.hub
            .detection()
            .store()
            .get(&saved.id)
            .unwrap()
            .faces
            .is_empty(),
        "les visages ne sont pas encore là"
    );
    // L'analyse finit ensuite : la fiche prend son nom, mais aucun second message ne part.
    settle("les visages enfin", || {
        f.hub
            .detection()
            .store()
            .get(&saved.id)
            .is_some_and(|e| !e.faces.is_empty())
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(service.count(), before + 1);
}

#[test]
fn recognition_off_means_no_delay_at_all() {
    let (f, service) = house("push-off");
    // Éteinte (par défaut) : la maison ne doit rien attendre, même avec un délai de 3 s.
    f.faces().set_wait(Duration::from_secs(3));
    let started = std::time::Instant::now();
    let saved = f.event(1);
    let saved = f
        .hub
        .detection()
        .store()
        .save(saved, Some(&image("7")), None)
        .unwrap();
    f.faces().on_close(&f.hub, &saved, &image("7"), 0);
    assert!(!f.faces().is_awaiting(&saved.id));
    f.hub.push_detection_closed(&saved);
    settle("la notification", || service.count() == 1);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // Allumée mais sans moteur (modèles absents) : pas d'attente non plus.
    f.faces()
        .update(Settings {
            enabled: true,
            ..Settings::default()
        })
        .unwrap();
    // Bien après le premier : un autre événement, donc un autre message.
    let mut again = f.event(2);
    again.start = saved.end + 1000.0;
    again.end = again.start + 10.0;
    let again = f
        .hub
        .detection()
        .store()
        .save(again, Some(&image("7")), None)
        .unwrap();
    f.faces().on_close(&f.hub, &again, &image("7"), 0);
    assert!(!f.faces().is_awaiting(&again.id));
    f.hub.push_detection_closed(&again);
    settle("la seconde notification", || service.count() == 2);
}

// ---------------------------------------------------------------------------
// « Est-ce bien vous ? » : la reconnaissance n'agit jamais sur le mode ni sur la présence
// ---------------------------------------------------------------------------

/// Un faux service de push qui garde les messages, déchiffrés (clés de test publiques de la RFC 8291).
#[derive(Default)]
struct RecordingPush {
    sent: Mutex<Vec<(String, protocol::wire::PushPayload)>>,
}

impl crate::push::transport::Transport for RecordingPush {
    fn post(
        &self,
        request: &crate::push::transport::PushRequest,
    ) -> Result<crate::push::transport::PushReply, crate::push::transport::SendError> {
        use crate::push::tests::{d, decrypt, AUTH, UA_PRIVATE};
        let plain = decrypt(UA_PRIVATE, &d(AUTH), &request.body).unwrap();
        self.sent.lock().unwrap().push((
            request.endpoint.clone(),
            serde_json::from_slice(&plain).unwrap(),
        ));
        Ok(crate::push::transport::PushReply {
            status: 201,
            retry_after: None,
        })
    }
}

impl RecordingPush {
    fn to(&self, endpoint: &str) -> Vec<protocol::wire::PushPayload> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == endpoint)
            .map(|(_, m)| m.clone())
            .collect()
    }
}

const APPLE: &str = "https://web.push.apple.com/QGuQyavXutnMH";
const GOOGLE: &str = "https://fcm.googleapis.com/fcm/send/abc123";

/// Deux téléphones, un par compte (Anna, Hamdi) ; les deux comptes sont actifs.
fn two_people(tag: &str) -> (Fixture, Arc<RecordingPush>) {
    let f = fixture(tag);
    let service = Arc::new(RecordingPush::default());
    f.hub.push().set_transport(service.clone());
    for (owner, endpoint) in [(ANNA, APPLE), (HAMDI, GOOGLE)] {
        f.hub
            .push()
            .subscribe_for(
                owner,
                protocol::wire::PushSubscribeRequest {
                    endpoint: endpoint.into(),
                    keys: protocol::wire::PushKeys {
                        p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
                        auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
                    },
                    label: "téléphone de test".into(),
                    categories: None,
        explicit: false,
                },
                "",
            )
            .unwrap();
    }
    f.hub.set_account_names(Arc::new(|id| match id {
        ANNA => Some("Anna".to_string()),
        HAMDI => Some("Hamdi".to_string()),
        _ => None,
    }));
    (f, service)
}

#[test]
fn recognition_asks_the_person_but_never_moves_the_mode_or_the_presence() {
    let (f, service) = two_people("ask-mode");
    f.enable();
    named_anna(&f);
    f.hub
        .set_mode(
            protocol::mode::HomeMode::Absent,
            protocol::mode::ModeSource::ServerApp,
        )
        .unwrap();
    let presence_before = f.hub.declared_presence();
    let saved = passage_ends(&f, 1, "7~1");
    settle("la question", || !service.to(APPLE).is_empty());
    settle("l'alerte d'Hamdi", || !service.to(GOOGLE).is_empty());
    assert_eq!(service.to(APPLE).len(), 1);
    assert_eq!(service.to(APPLE)[0].title, "Est-ce bien vous ? · Entrée");
    assert_eq!(service.to(GOOGLE)[0].title, "Personne · Anna · Entrée");
    // La reconnaissance seule ne change rien : ni le mode, ni ce que chacun a déclaré.
    assert_eq!(f.hub.mode(), protocol::mode::HomeMode::Absent);
    assert_eq!(f.hub.declared_presence(), presence_before);
    assert!(
        f.hub
            .detection()
            .store()
            .get(&saved.id)
            .is_some_and(|e| e.faces.iter().any(|m| m.person.as_deref() == Some(ANNA))),
        "Anna est bien reconnue"
    );
    // Même une seconde reconnaissance, ou en Vacances : le mode reste celui qu'un humain a choisi.
    f.hub
        .set_mode(
            protocol::mode::HomeMode::Vacances,
            protocol::mode::ModeSource::ServerApp,
        )
        .unwrap();
    passage_ends(&f, 2, "7~1");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(f.hub.mode(), protocol::mode::HomeMode::Vacances);
    assert_eq!(f.hub.declared_presence(), presence_before);
}

#[test]
fn a_contact_is_named_in_the_alert_and_never_asked() {
    let (f, service) = two_people("ask-contact");
    f.enable();
    let id = f
        .faces()
        .add_contact(&f.hub, "Marie", ANNA, false, true)
        .unwrap();
    let a = f.seen(1, "9");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&a), &id)
        .unwrap();
    f.hub
        .set_mode(
            protocol::mode::HomeMode::Absent,
            protocol::mode::ModeSource::ServerApp,
        )
        .unwrap();
    passage_ends(&f, 2, "9~1");
    settle("l'alerte à Anna", || !service.to(APPLE).is_empty());
    settle("l'alerte à Hamdi", || !service.to(GOOGLE).is_empty());
    for endpoint in [APPLE, GOOGLE] {
        let messages = service.to(endpoint);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].title, "Personne · Marie · Entrée", "{endpoint}");
    }
}

// ---------------------------------------------------------------------------
// Contacts sans compte
// ---------------------------------------------------------------------------

fn file_exists(f: &Fixture, name: &str) -> bool {
    f.visages().join(name).exists()
}

#[test]
fn a_contact_is_attested_recognised_and_forgotten_without_leaving_a_file_or_a_link() {
    let f = fixture("contact");
    f.enable();
    f.consent(ANNA);
    let id = f
        .faces()
        .add_contact(&f.hub, "Marie", ANNA, false, true)
        .unwrap();
    assert!(library::is_contact_id(&id), "{id}");
    // Le registre garde qui atteste l'accord ; les comptes restent à part (pas son identifiant).
    assert!(file_exists(&f, "contacts.json"));
    let registry = std::fs::read_to_string(f.visages().join("contacts.json")).unwrap();
    assert!(registry.contains(ANNA) && registry.contains("Marie"));
    let consents = std::fs::read_to_string(f.visages().join("consentements.json")).unwrap();
    assert!(
        !consents.contains(&id),
        "un contact n'est pas un compte consentant"
    );
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(f.visages().join("contacts.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    // Un visage inconnu devient Marie : l'événement porte son identifiant, la fiche son nom.
    let first = f.seen(1, "9");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&first), &id)
        .unwrap();
    let store = f.hub.detection().store();
    assert_eq!(
        store.get(&first.id).unwrap().faces[0].person.as_deref(),
        Some(id.as_str())
    );
    assert!(!store.get(&first.id).unwrap().faces[0].outside);
    assert!(store.get(&first.id).unwrap().has_house_member());
    let again = f.seen(2, "9~1");
    assert_eq!(
        again.faces[0].person.as_deref(),
        Some(id.as_str()),
        "reconnue"
    );
    let view = f
        .faces()
        .groups(&|a| (a == ANNA).then(|| "Anna".to_string()));
    assert_eq!(view.contacts.len(), 1);
    assert_eq!(view.contacts[0].display_name, "Marie");
    assert_eq!(view.contacts[0].agreed_by, "Anna");
    assert!(view.contacts[0].counts_as_house && view.contacts[0].count >= 1);
    let proposed = view.consenting.iter().find(|p| p.person == id).unwrap();
    assert!(
        proposed.contact,
        "« C'est… » la propose, marquée sans compte"
    );
    assert_eq!(f.hub.account_name(&id), "Marie");
    assert!(!f.hub.is_account(&id));

    // Il survit à un redémarrage (relecture du dossier).
    let reopened = Library::open(Some(&f.dir));
    assert!(reopened.is_contact(&id) && reopened.has_consent(&id));
    assert!(reopened.signature_count(&id) >= 1);

    // Case décochée : les passages suivants ne comptent plus Marie comme gens de la maison.
    f.faces()
        .update_contact(&f.hub, &id, None, Some(false))
        .unwrap();
    let outside = f.seen(3, "9~1");
    assert_eq!(outside.faces[0].person.as_deref(), Some(id.as_str()));
    assert!(outside.faces[0].outside && !outside.has_house_member());
    assert!(!protocol::automation::FaceFilter::House.matches(&outside.faces));
    assert!(
        protocol::automation::FaceFilter::Person { person: id.clone() }.matches(&outside.faces)
    );
    // Les passages d'avant gardent ce qu'ils avaient.
    assert!(store.get(&first.id).unwrap().has_house_member());
    // Une correction à la main prend la case du moment.
    f.faces()
        .correct_event_face(&f.hub, &first.id, 0, None)
        .unwrap();
    f.faces()
        .correct_event_face(&f.hub, &first.id, 0, Some(&id))
        .unwrap();
    assert!(store.get(&first.id).unwrap().faces[0].outside);
    f.faces()
        .update_contact(&f.hub, &id, Some("Marie D."), Some(true))
        .unwrap();
    assert_eq!(f.hub.account_name(&id), "Marie D.");

    // Oubli complet : aucun fichier, aucun lien, plus d'accord, plus de nom dans les passages.
    assert!(f.files_in("personnes") == 1 && f.files_in("vignettes") >= 2);
    let erased = f.faces().forget_contact(&f.hub, &id).unwrap();
    assert!(erased >= 2);
    assert_eq!(f.files_in("personnes"), 0);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!file_exists(&f, "contacts.json"));
    {
        let lib = f.faces().library();
        assert!(!lib.is_contact(&id) && !lib.has_consent(&id));
        assert_eq!(lib.signature_count(&id), 0);
        for event in [&first, &again, &outside] {
            for slot in 0..2 {
                assert!(lib.find_all_by_link(&event.id, slot).is_empty());
            }
        }
        assert!(lib.all_sig_ids().is_empty());
    }
    for event in [&first, &again, &outside] {
        assert!(
            store.get(&event.id).unwrap().faces.is_empty(),
            "le nom a disparu des passages"
        );
    }
    let view = f.faces().groups(&|_| None);
    assert!(view.contacts.is_empty() && view.people.is_empty());
    assert!(view.consenting.iter().all(|p| p.person != id));
    // Il n'existe plus : on ne peut ni le nommer, ni l'oublier deux fois.
    assert!(matches!(
        f.faces().forget_contact(&f.hub, &id),
        Err(FacesError::NotFound)
    ));
    let next = f.seen(4, "9~2");
    assert_eq!(next.faces[0].person, None, "redevenu inconnu");
    assert!(matches!(
        f.faces().assign_group(&f.hub, &f.group_of(&next), &id),
        Err(FacesError::NoConsent)
    ));
}

#[test]
fn a_contact_needs_a_clean_name_a_valid_account_and_is_limited() {
    let f = fixture("contact-names");
    for bad in ["", "   ", &"x".repeat(41), "Ma\nrie"] {
        assert!(
            matches!(
                f.faces().add_contact(&f.hub, bad, ANNA, false, true),
                Err(FacesError::Invalid(_))
            ),
            "{bad:?}"
        );
    }
    assert!(matches!(
        f.faces()
            .add_contact(&f.hub, "Marie", "../etc", false, true),
        Err(FacesError::Invalid(_))
    ));
    assert!(!file_exists(&f, "contacts.json"), "rien d'écrit pour rien");
    for n in 0..library::MAX_CONTACTS {
        f.faces()
            .add_contact(&f.hub, &format!("Contact {n}"), ANNA, n % 2 == 0, true)
            .unwrap();
    }
    assert!(matches!(
        f.faces()
            .add_contact(&f.hub, "Un de trop", ANNA, false, true),
        Err(FacesError::Invalid(_))
    ));
    // Un enfant est noté comme tel.
    let view = f.faces().groups(&|_| None);
    assert!(view.contacts.iter().any(|c| c.child) && view.contacts.iter().any(|c| !c.child));
    // « Tout effacer » emporte aussi les contacts.
    f.faces().erase_all(&f.hub).unwrap();
    assert!(!file_exists(&f, "contacts.json"));
    assert!(f.faces().groups(&|_| None).contacts.is_empty());
}

#[test]
fn a_contact_file_with_bad_ids_is_ignored() {
    let f = fixture("contact-bad");
    f.faces()
        .add_contact(&f.hub, "Marie", ANNA, false, true)
        .unwrap();
    let path = f.visages().join("contacts.json");
    let text = std::fs::read_to_string(&path).unwrap();
    // Un identifiant qui n'est pas celui d'un contact (ni sûr comme nom de fichier) n'est pas relu.
    let id = f.faces().library().contacts()[0].id.clone();
    std::fs::write(&path, text.replace(&id, "../../dehors")).unwrap();
    let reopened = Library::open(Some(&f.dir));
    assert!(reopened.contacts().is_empty());
}

// ---------------------------------------------------------------------------
// Revue de la PR : compte désactivé, course oubli / analyse, moteur, conservation, attentes
// ---------------------------------------------------------------------------

use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn a_disabled_account_is_not_recognised_until_it_is_reactivated_and_its_face_can_be_forgotten() {
    let f = fixture("disabled");
    f.enable();
    named_anna(&f);
    let active = Arc::new(AtomicBool::new(true));
    let flag = active.clone();
    f.hub.set_account_names(Arc::new(move |id| {
        (id == ANNA && flag.load(Ordering::SeqCst)).then(|| "Anna".to_string())
    }));
    let known = f.seen(1, "7~1");
    assert_eq!(known.faces[0].person.as_deref(), Some(ANNA));
    let signatures = f.faces().library().person_sigs(ANNA).len();
    // Désactivée : inconnue, pas comptée comme la maison, et rien n'est ajouté à sa fiche.
    active.store(false, Ordering::SeqCst);
    let unknown = f.seen(2, "7~1");
    assert_eq!(unknown.faces[0].person, None);
    assert!(!unknown.has_house_member());
    assert_eq!(f.faces().library().person_sigs(ANNA).len(), signatures);
    // Elle sort des gens de la maison et du menu « C'est… », et apparaît parmi les comptes désactivés.
    let names =
        |id: &str| (id == ANNA && active.load(Ordering::SeqCst)).then(|| "Anna".to_string());
    let view = f.faces().groups(&names);
    assert!(view.people.iter().all(|p| p.person != ANNA));
    assert!(view.consenting.iter().all(|p| p.person != ANNA));
    assert_eq!(view.disabled.len(), 1);
    assert_eq!(view.disabled[0].person, ANNA);
    // Réactivée : reconnue de nouveau (ses signatures étaient gardées).
    active.store(true, Ordering::SeqCst);
    let back = f.seen(3, "7~1");
    assert_eq!(back.faces[0].person.as_deref(), Some(ANNA));
    // Désactivée de nouveau : un membre efface son visage à sa place.
    active.store(false, Ordering::SeqCst);
    let erased = f.faces().forget_account(&f.hub, ANNA).unwrap();
    assert!(erased >= 1);
    assert_eq!(f.files_in("personnes"), 0);
    // Il ne reste que la vignette du passage où elle était inconnue (désactivée), pas la sienne.
    assert_eq!(f.files_in("vignettes"), 1);
    assert!(!f.faces().library().has_consent(ANNA));
    assert!(f
        .hub
        .detection()
        .store()
        .get(&known.id)
        .unwrap()
        .faces
        .is_empty());
    assert!(f.faces().groups(&names).disabled.is_empty());
    // Un contact a son propre oubli.
    let contact = f
        .faces()
        .add_contact(&f.hub, "Marie", HAMDI, false, true)
        .unwrap();
    assert!(matches!(
        f.faces().forget_account(&f.hub, &contact),
        Err(FacesError::Invalid(_))
    ));
}

#[test]
fn a_vanished_account_is_erased_by_the_periodic_purge() {
    let f = fixture("vanished");
    f.enable();
    named_anna(&f);
    // Sans lien avec les comptes : rien ne s'efface.
    f.faces().purge(&f.hub);
    assert_eq!(f.files_in("personnes"), 1);
    // Le compte n'existe plus : son visage et son accord s'en vont.
    f.hub.set_account_known(Arc::new(|id| id != ANNA));
    f.faces().purge(&f.hub);
    assert_eq!(f.files_in("personnes"), 0);
    assert!(!f.faces().library().has_consent(ANNA));
}

/// Un moteur qui attend le feu vert pendant l'analyse (pour effacer au milieu).
struct GateEngine {
    started: Mutex<std::sync::mpsc::Sender<()>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl FaceEngine for GateEngine {
    fn name(&self) -> String {
        "moteur à barrière (essais)".into()
    }

    fn analyse(&self, jpeg: &[u8]) -> Result<Vec<FoundFace>, String> {
        let _ = self.started.lock().unwrap().send(());
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        fake::FakeEngine.analyse(jpeg)
    }
}

/// Lance l'analyse d'un passage, fait `action` **pendant** `engine.analyse`, laisse finir, rend la fiche.
fn erase_during_analysis(
    f: &Fixture,
    spec: &str,
    action: impl FnOnce(&Fixture),
) -> DetectionEventView {
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    f.faces().set_engine(Some(Arc::new(GateEngine {
        started: Mutex::new(started_tx),
        release: Mutex::new(release_rx),
    })));
    let event = f.event(50);
    let jpeg = image(spec);
    f.hub
        .detection()
        .store()
        .save(event.clone(), Some(&jpeg), None)
        .unwrap();
    let hub = f.hub.clone();
    let id = event.id.clone();
    let worker = std::thread::spawn(move || {
        let job = Job {
            event_id: id,
            jpeg,
            people: 0,
        };
        hub.detection().faces().process(&hub, &job);
    });
    started_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("l'analyse a commencé");
    action(f);
    release_tx.send(()).unwrap();
    worker.join().unwrap();
    f.hub.detection().store().get(&event.id).unwrap()
}

#[test]
fn nothing_is_written_back_when_a_person_is_forgotten_during_the_analysis() {
    // Oubli de son visage.
    let f = fixture("race-forget");
    f.enable();
    named_anna(&f);
    let event = erase_during_analysis(&f, "7~1", |f| {
        f.faces().forget(&f.hub, ANNA).unwrap();
    });
    assert!(event.faces.is_empty(), "{:?}", event.faces);
    assert_eq!(f.faces().library().signature_count(ANNA), 0);
    assert_eq!(f.files_in("personnes"), 0);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(f.faces().library().all_sig_ids().is_empty());

    // Retrait de l'accord.
    let f = fixture("race-consent");
    f.enable();
    named_anna(&f);
    let event = erase_during_analysis(&f, "7~1", |f| {
        f.faces().set_consent(&f.hub, ANNA, false).unwrap();
    });
    assert!(event.faces.is_empty());
    assert_eq!(f.files_in("personnes"), 0);
    assert!(f.faces().library().all_sig_ids().is_empty());

    // Oubli d'un contact.
    let f = fixture("race-contact");
    f.enable();
    let id = f
        .faces()
        .add_contact(&f.hub, "Marie", ANNA, false, true)
        .unwrap();
    let first = f.seen(1, "9");
    f.faces()
        .assign_group(&f.hub, &f.group_of(&first), &id)
        .unwrap();
    let event = erase_during_analysis(&f, "9~1", |f| {
        f.faces().forget_contact(&f.hub, &id).unwrap();
    });
    assert!(event.faces.is_empty());
    assert_eq!(f.files_in("personnes"), 0);
    assert!(f.faces().library().all_sig_ids().is_empty());

    // « Tout effacer ».
    let f = fixture("race-erase");
    f.enable();
    named_anna(&f);
    let event = erase_during_analysis(&f, "7~1;8", |f| {
        f.faces().erase_all(&f.hub).unwrap();
    });
    assert!(event.faces.is_empty());
    assert!(f.faces().library().all_sig_ids().is_empty());
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!f.visages().join("inconnus.json").exists());

    // Interrupteur éteint.
    let f = fixture("race-off");
    f.enable();
    named_anna(&f);
    let before = f.faces().library().all_sig_ids();
    let event = erase_during_analysis(&f, "7~1;8", |f| {
        f.faces().update(Settings::default()).unwrap();
    });
    assert!(event.faces.is_empty());
    assert_eq!(
        f.faces().library().all_sig_ids(),
        before,
        "rien n'a été gardé"
    );
}

#[test]
fn the_engine_loads_in_its_own_thread_and_alerts_do_not_wait_for_it() {
    let (f, service) = house("preload");
    f.faces()
        .update(Settings {
            enabled: true,
            ..Settings::default()
        })
        .unwrap();
    f.faces().set_loader(|| {
        std::thread::sleep(Duration::from_millis(1200));
        Some(Arc::new(fake::FakeEngine) as Arc<dyn FaceEngine>)
    });
    f.faces().set_wait(Duration::from_secs(3));
    // Le moteur n'est pas chargé : le fil d'écriture ne l'attend pas, l'alerte part tout de suite.
    let started = std::time::Instant::now();
    let saved = passage_ends(&f, 1, "7");
    assert!(
        started.elapsed() < Duration::from_millis(600),
        "le fil d'écriture a attendu le moteur : {:?}",
        started.elapsed()
    );
    assert!(!f.faces().is_awaiting(&saved.id));
    settle("l'alerte sans attente", || service.count() == 1);
    assert!(
        started.elapsed() < Duration::from_millis(1100),
        "l'alerte a attendu le moteur : {:?}",
        started.elapsed()
    );
    // Le moteur se charge à part ; une fois prêt, les passages sont reconnus.
    settle("le moteur", || {
        matches!(f.faces().engine_state(), EngineState::Ready(_))
    });
    assert!(f.faces().will_analyse(&[DetectedClass::Personne]));
}

#[test]
fn an_unknown_signature_never_outlives_seven_days_each_by_its_own_age() {
    let f = fixture("retention");
    f.enable();
    let week = crate::detection::store::RETENTION.as_secs_f64();
    let at = now();
    {
        let mut lib = f.faces().library();
        let member = |age_days: f64, variant: u64| Member {
            sig: Sig {
                id: library::new_id(),
                night: false,
                vec: signature(8, variant),
                at: at - age_days * 86_400.0,
                link: None,
            },
            event_id: String::new(),
            slot: 0,
        };
        // Un même groupe : une signature de 8 jours, une de 2 jours (le groupe a été revu aujourd'hui).
        lib.add_unknown(member(8.0, 0), Some(b"vignette".as_slice()), 0.4, at)
            .unwrap();
        lib.add_unknown(member(2.0, 1), Some(b"vignette".as_slice()), 0.4, at)
            .unwrap();
        assert_eq!(lib.groups().len(), 1);
        assert_eq!(lib.groups()[0].members.len(), 2);
    }
    assert_eq!(f.files_in("vignettes"), 2);
    // La purge périodique (sans aucun passage) retire la vieille signature et sa vignette.
    assert_eq!(f.faces().purge(&f.hub), 1);
    assert_eq!(f.files_in("vignettes"), 1);
    {
        let lib = f.faces().library();
        assert_eq!(lib.groups().len(), 1);
        assert!(lib.groups()[0]
            .members
            .iter()
            .all(|m| m.sig.at >= at - week));
    }
    // Plus tard : la dernière part aussi, le groupe et le fichier avec.
    assert_eq!(f.faces().library().prune(at + week + 60.0, week), 1);
    assert_eq!(f.files_in("vignettes"), 0);
    assert!(!f.visages().join("inconnus.json").exists());
}

#[test]
fn an_event_erased_while_waiting_still_sends_its_alert_without_a_name() {
    let (f, service) = house("erased-wait");
    f.enable();
    named_anna(&f);
    f.faces()
        .set_engine(Some(Arc::new(SlowEngine(Duration::from_millis(1200)))));
    f.faces().set_wait(Duration::from_millis(200));
    let before = service.count();
    let saved = passage_ends(&f, 1, "7~1");
    assert!(f.faces().is_awaiting(&saved.id));
    // L'événement est effacé à la main pendant l'attente.
    assert!(f.hub.detection().store().delete(&saved.id));
    settle("l'alerte malgré l'événement effacé", || {
        service.count() == before + 1
    });
    assert!(
        !f.faces().is_awaiting(&saved.id),
        "plus d'attente en suspens"
    );
}

#[test]
fn an_event_that_could_not_be_saved_still_alerts_when_the_passage_is_over() {
    let (f, service) = house("unsaved");
    let event = f.event(1);
    // Fin de passage : l'alerte part sans nom ni capture.
    crate::detection::watcher::on_save_failed(&f.hub, &event, false);
    settle("l'alerte d'un événement non enregistré", || {
        service.count() == 1
    });
    // Ouverture de passage : rien ne part (l'alerte est celle de la fin).
    crate::detection::watcher::on_save_failed(&f.hub, &f.event(2), true);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(service.count(), 1);
}

/// La reconnaissance demande si un compte est actif en tenant la bibliothèque des visages : chercher le
/// nom d'un contact (qui attend cette bibliothèque) ne doit pas l'en empêcher.
#[test]
fn looking_for_a_contact_name_never_holds_the_account_names() {
    let f = fixture("verrous-contact");
    let (asked, reached) = std::sync::mpsc::channel();
    let asked = std::sync::Mutex::new(asked);
    f.hub.set_account_names(Arc::new(move |id| {
        if id == ANNA {
            return Some("Anna".to_string());
        }
        let _ = asked.lock().unwrap().send(());
        None
    }));
    let library = f.faces().library();
    let hub = f.hub.clone();
    let name = std::thread::spawn(move || hub.account_name("c-0123456789abcdef"));
    reached.recv_timeout(Duration::from_secs(10)).unwrap();
    let (done, active) = std::sync::mpsc::channel();
    let hub = f.hub.clone();
    std::thread::spawn(move || done.send(hub.account_active(ANNA)));
    let answer = active.recv_timeout(Duration::from_secs(5));
    drop(library);
    assert_eq!(answer, Ok(true), "les deux fils s'attendent l'un l'autre");
    assert_eq!(name.join().unwrap(), "Quelqu'un");
}
