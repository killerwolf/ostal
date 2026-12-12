//! Le dessin des caméras : la liste (page Caméras), la fiche d'une caméra et la feuille
//! d'ajout en deux étapes. Les textes du formulaire sont dans `ostal_server_app::cameras`.
//!
//! Tout passe par le hub du serveur qui tourne (`Hub::add_camera` et les autres) : la liste est
//! enregistrée en 0600, diffusée aux clients, et surveillée. Le test d'une saisie fait un
//! `DESCRIBE` dans un fil à part (jusqu'à 8 s par flux) : la fenêtre ne se fige jamais.

use std::sync::Arc;

use eframe::egui::{self, Color32, RichText};
use ostal_server::cameras::{CameraAdmin, CameraDraft, CameraTest, StreamKind};
use ostal_server::hub::Hub;
use ostal_server_app::cameras::{
    test_lines_by_stream, Form, Tone, AQARA_HINT, AQARA_TITLE, BACKUP_NOTE, NO_SUB_NOTE, ZONES_HINT,
};
use ostal_server_app::confirm::{self, Confirmation, Leave};
use ostal_server_app::overview::Level;
use ostal_theme as theme;
use protocol::mode::HomeMode;
use protocol::wire::{CameraBehavior, CameraPlacement, CameraStatus, DetectedClass};

use crate::ui::{sheet, widgets};

/// Un test en cours ou fini : les lignes par flux et un message général.
#[derive(Default)]
struct Test {
    running: Option<CameraTest>,
    streams: Vec<(StreamKind, Tone, String)>,
    general: Option<String>,
    /// La saisie testée.
    of: Option<CameraDraft>,
}

impl Test {
    fn poll(&mut self) {
        let Some(test) = &self.running else { return };
        if let Some(outcome) = test.poll() {
            match outcome {
                Ok(results) if results.is_empty() => {
                    self.general = Some("Rien à tester.".into());
                }
                Ok(results) => self.streams = test_lines_by_stream(&results),
                Err(e) => self.general = Some(e.0),
            }
            self.running = None;
        }
    }

    /// Oublie le test (même en cours) dès que ce qui sert à se connecter a changé.
    fn drop_if_changed(&mut self, now: &CameraDraft) {
        let changed = self.of.as_ref().is_some_and(|d| {
            d.url != now.url
                || d.sub_url != now.sub_url
                || d.username != now.username
                || d.password != now.password
        });
        if changed {
            *self = Test::default();
        }
    }

    fn done(&self) -> bool {
        self.running.is_none() && (!self.streams.is_empty() || self.general.is_some())
    }

    fn passed(&self) -> bool {
        self.done() && self.general.is_none() && self.streams.iter().all(|s| s.1 == Tone::Good)
    }

    fn start(&mut self, ctx: &egui::Context, hub: &Hub, draft: &CameraDraft, editing: Option<u64>) {
        *self = Test {
            of: Some(draft.clone()),
            ..Test::default()
        };
        match hub.start_camera_test(draft, editing) {
            Ok(started) => {
                self.running = Some(started);
                ctx.request_repaint();
            }
            Err(e) => self.general = Some(e.0),
        }
    }
}

/// La fiche ouverte : sa saisie et ce qui était enregistré.
struct Fiche {
    form: Form,
    saved: CameraDraft,
}

/// La feuille d'ajout : l'adresse (étape 1), puis l'emplacement (étape 2).
struct Add {
    form: Form,
    step: usize,
    sub_open: bool,
}

#[derive(Default)]
pub struct CamerasUi {
    fiche: Option<Fiche>,
    add: Option<Add>,
    /// Refus de l'enregistrement (texte du serveur, sans adresse ni mot de passe).
    error: Option<String>,
    test: Test,
    /// La section « Reconnaissance des visages » (réglages, état du moteur, « Tout effacer »).
    faces: crate::faces_ui::FacesUi,
}

/// Ce que la page demande à la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Add,
    Descriptions,
}

/// Quelque chose a été tapé dans l'ajout d'une caméra.
fn typed(form: &Form) -> bool {
    [
        &form.name,
        &form.url,
        &form.sub_url,
        &form.username,
        &form.password,
    ]
    .iter()
    .any(|t| !t.is_empty())
}

fn tone_color(ui: &egui::Ui, tone: Tone) -> Color32 {
    let p = theme::palette(ui);
    match tone {
        Tone::Good => p.ok,
        Tone::Bad => p.error,
        Tone::Warn => p.warn,
        Tone::Neutral => p.text_secondary,
    }
}

/// Les mots du lexique pour l'emplacement et le comportement d'une caméra.
fn placement_label(p: CameraPlacement) -> &'static str {
    match p {
        CameraPlacement::Interieure => "À l'intérieur",
        CameraPlacement::Exterieure => "À l'extérieur",
    }
}

fn behavior_label(b: CameraBehavior) -> &'static str {
    match b {
        CameraBehavior::Eteinte => "Arrêtée",
        CameraBehavior::Diffusion => "En direct",
        CameraBehavior::Surveillance => "Surveillance",
    }
}

/// L'état d'une caméra en quelques mots, avec sa gravité.
fn state_of(camera: &CameraAdmin) -> (Level, &'static str) {
    match camera.status {
        CameraStatus::Online => (Level::Ok, "en service"),
        CameraStatus::Off => (Level::Info, "arrêtée dans ce mode"),
        CameraStatus::Unknown => (Level::Info, "pas encore vérifiée"),
        CameraStatus::Unreachable { .. } => (Level::Warn, "ne répond plus"),
    }
}

/// « 3 caméras, 2 en service. »
fn summary(cameras: &[CameraAdmin]) -> String {
    let on = cameras
        .iter()
        .filter(|c| c.status == CameraStatus::Online)
        .count();
    match cameras.len() {
        0 => "Aucune caméra pour l'instant.".into(),
        1 => format!("1 caméra, {on} en service."),
        n => format!("{n} caméras, {on} en service."),
    }
}

/// Le résultat du test d'un flux, sous son adresse.
fn test_result(ui: &mut egui::Ui, results: &[(StreamKind, Tone, String)], kind: StreamKind) {
    for (_, tone, line) in results.iter().filter(|(k, _, _)| *k == kind) {
        ui.colored_label(tone_color(ui, *tone), line);
    }
}

impl CamerasUi {
    /// Repart d'une page propre.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// La fiche porte des changements non enregistrés, ou un ajout est commencé.
    pub fn editing(&self) -> bool {
        self.fiche
            .as_ref()
            .is_some_and(|f| f.form.draft() != f.saved)
            || self.add.as_ref().is_some_and(|a| typed(&a.form))
    }

    /// Avant de quitter la fiche : « Enregistrer les changements ? ». `false` : on reste.
    pub fn may_leave(&mut self, hub: Option<&Arc<Hub>>) -> bool {
        let dirty = self
            .fiche
            .as_ref()
            .is_some_and(|f| f.form.draft() != f.saved);
        if !dirty {
            return true;
        }
        match confirm::ask_leave() {
            Leave::Discard => true,
            Leave::Stay => false,
            Leave::Save => hub.is_some_and(|hub| self.save(hub)),
        }
    }

    fn save(&mut self, hub: &Hub) -> bool {
        let Some(fiche) = &self.fiche else {
            return true;
        };
        let Some(id) = fiche.form.editing else {
            return true;
        };
        match hub.update_camera(id, &fiche.form.draft()) {
            Ok(()) => {
                self.close_fiche();
                true
            }
            Err(e) => {
                self.error = Some(e.0);
                false
            }
        }
    }

    fn close_fiche(&mut self) {
        self.fiche = None;
        self.error = None;
        self.test = Test::default();
    }

    /// La page : la liste, ou la fiche ouverte.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, hub: &Arc<Hub>) -> Option<Ask> {
        self.test.poll();
        if self.fiche.is_some() {
            self.fiche_page(ui, ctx, hub);
            return None;
        }
        self.list_page(ui, hub)
    }

    fn list_page(&mut self, ui: &mut egui::Ui, hub: &Arc<Hub>) -> Option<Ask> {
        let mut ask = None;
        let cameras = hub.camera_admin_list();
        if widgets::page_header(
            ui,
            "Caméras",
            Some(&summary(&cameras)),
            Some("Ajouter une caméra…"),
        ) {
            ask = Some(Ask::Add);
        }
        let mut open = None;
        if !cameras.is_empty() {
            widgets::section(ui, "Vos caméras", |ui| {
                for camera in &cameras {
                    let (level, state) = state_of(camera);
                    let value = format!("{} · {state}", placement_label(camera.emplacement));
                    if widgets::nav_row(ui, level, &camera.name, &value) {
                        open = Some(camera.clone());
                    }
                }
            });
        }
        let status = hub.detection().status();
        widgets::section(ui, "Détection", |ui| {
            let (level, line) = if !status.available {
                (
                    Level::Info,
                    ostal_server_app::cameras::detection_line(&status).1,
                )
            } else if status.paused {
                (
                    Level::Warn,
                    format!(
                        "Suspendue : {}.",
                        status.pause_reason.as_deref().unwrap_or("Mac surchargé")
                    ),
                )
            } else if status.watched.is_empty() {
                (Level::Info, "Inactive. Elle se règle dans la fiche de chaque caméra : une caméra n'est analysée que dans les modes en « Surveillance ».".to_string())
            } else {
                (
                    Level::Ok,
                    format!("Active sur {} caméra(s).", status.watched.len()),
                )
            };
            ui.horizontal_top(|ui| {
                widgets::state_icon(ui, level, 14.0);
                ui.add(egui::Label::new(line).wrap());
            });
        });
        widgets::card(ui, |ui| {
            let d = hub.detection().descriptions();
            let value = if d.settings().enabled && d.has_key() {
                "Actives"
            } else {
                "Inactives"
            };
            if widgets::nav_row(ui, Level::Info, "Descriptions par IA", value) {
                ask = Some(Ask::Descriptions);
            }
        });
        self.faces.section(ui, hub);
        if let Some(camera) = open {
            let form = Form::edit(&camera);
            let saved = form.draft();
            self.fiche = Some(Fiche { form, saved });
            self.error = None;
            self.test = Test::default();
        }
        ask
    }

    fn fiche_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, hub: &Arc<Hub>) {
        let Some(fiche) = self.fiche.as_mut() else {
            return;
        };
        let p = theme::palette(ui);
        let cameras = hub.camera_admin_list();
        let camera = fiche
            .form
            .editing
            .and_then(|id| cameras.iter().find(|c| c.id == id));
        // Supprimée ailleurs : retour à la liste.
        let Some(camera) = camera else {
            return self.close_fiche();
        };
        let (level, state) = state_of(camera);
        let back = widgets::fiche_header(
            ui,
            "Caméras",
            &camera.name,
            &format!("{}, {}.", placement_label(camera.emplacement), state),
        );
        let form = &mut fiche.form;
        let mut test = false;
        let streams = self.test.streams.clone();
        let busy = self.test.running.is_some();
        widgets::section(ui, "État", |ui| {
            ui.horizontal_top(|ui| {
                widgets::state_icon(ui, level, 14.0);
                let (_, line) = ostal_server_app::cameras::status_line(camera);
                ui.add(egui::Label::new(line).wrap());
            });
            ui.horizontal(|ui| {
                test = ui
                    .add_enabled(form.is_fillable() && !busy, egui::Button::new("Tester"))
                    .clicked();
                if busy {
                    ui.spinner();
                    ui.label("Connexion à la caméra…");
                }
            });
            if let Some(e) = &self.test.general {
                widgets::error_line(ui, e);
            }
        });
        widgets::section(ui, "Connexion", |ui| {
            widgets::field(ui, "Nom de la caméra", &mut form.name, false, "", None);
            let mut changed =
                widgets::field(ui, "Adresse vidéo", &mut form.url, false, "", None).changed();
            test_result(ui, &streams, StreamKind::Main);
            widgets::hint(ui, "Exemple : rtsp://192.168.1.50/stream1");
            changed |= widgets::field(
                ui,
                "Adresse vidéo allégée (facultatif)",
                &mut form.sub_url,
                false,
                "",
                None,
            )
            .changed();
            test_result(ui, &streams, StreamKind::Sub);
            if form.sub_url.trim().is_empty() {
                widgets::hint(ui, NO_SUB_NOTE);
            }
            if changed {
                form.absorb_credentials();
            }
            widgets::field(ui, "Nom d'utilisateur", &mut form.username, false, "", None);
            password_row(ui, form);
        });
        widgets::section(ui, "Emplacement", |ui| {
            placement_segment(ui, form);
            ui.add_space(6.0);
            modes_grid(ui, form);
        });
        widgets::section(ui, "Détection", |ui| detection_ui(ui, form, hub));
        egui::CollapsingHeader::new("En savoir plus : ce qui est sauvegardé").show(ui, |ui| {
            ui.label(RichText::new(BACKUP_NOTE).color(p.text_secondary));
        });
        egui::CollapsingHeader::new(AQARA_TITLE).show(ui, |ui| {
            ui.label(RichText::new(AQARA_HINT).color(p.text_secondary));
        });
        ui.add_space(8.0);
        let dirty = form.draft() != fiche.saved;
        let fillable = form.is_fillable();
        let name = camera.name.clone();
        let (mut delete, mut undo, mut save) = (false, false, false);
        ui.horizontal(|ui| {
            delete = theme::destructive_button(ui, "Supprimer cette caméra…").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                save =
                    theme::primary_button_wide(ui, "Enregistrer", dirty && fillable, 0.0).clicked();
                undo = ui
                    .add_enabled(dirty, egui::Button::new("Annuler les changements"))
                    .clicked();
            });
        });
        if let Some(e) = &self.error {
            widgets::error_line(ui, e);
        }
        let (draft, id) = (form.draft(), camera.id);
        self.test.drop_if_changed(&draft);
        if test {
            self.test.start(ctx, hub, &draft, Some(id));
        }
        if undo {
            let form = Form::edit(camera);
            let saved = form.draft();
            self.fiche = Some(Fiche { form, saved });
            self.error = None;
        }
        if save {
            self.save(hub);
        } else if delete && confirm::ask(&Confirmation::DeleteCamera { name }) {
            match hub.delete_camera(id) {
                Ok(()) => self.close_fiche(),
                Err(e) => self.error = Some(e.0),
            }
        } else if back && self.may_leave(Some(hub)) {
            self.close_fiche();
        }
    }

    /// La feuille « Ajouter une caméra ». Rend `true` quand elle se ferme.
    pub fn add_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.test.poll();
        if self.add.is_none() {
            self.test = Test::default();
            self.error = None;
        }
        let add = self.add.get_or_insert_with(|| Add {
            form: Form::new(),
            step: 1,
            sub_open: false,
        });
        let busy = self.test.running.is_some();
        let failed = self.test.done() && !self.test.passed();
        let primary = match (add.step, failed) {
            (1, false) => "Tester et continuer",
            (1, true) => "Continuer quand même",
            _ => "Ajouter",
        };
        let dirty = typed(&add.form);
        let spec = sheet::Sheet {
            step: Some((add.step, 2)),
            primary: Some(primary),
            enabled: add.form.is_fillable() && !busy,
            dirty,
            ..sheet::Sheet::new("Ajouter une caméra")
        };
        let streams = self.test.streams.clone();
        let general = self.test.general.clone();
        let error = self.error.clone();
        let mut previous = false;
        let event = sheet::show(ctx, spec, |ui| {
            if add.step == 1 {
                let form = &mut add.form;
                widgets::hint(
                    ui,
                    "Donnez l'adresse vidéo de la caméra. Ostal la teste avant de continuer.",
                );
                widgets::field(ui, "Nom de la caméra", &mut form.name, false, "", None);
                let mut changed =
                    widgets::field(ui, "Adresse vidéo", &mut form.url, false, "", None).changed();
                test_result(ui, &streams, StreamKind::Main);
                widgets::hint(ui, "Exemple : rtsp://192.168.1.50/stream1");
                egui::CollapsingHeader::new("Où trouver l'adresse de ma caméra ?").show(ui, |ui| {
                    ui.label("Dans l'app du fabricant de la caméra, réglages de l'appareil.");
                    ui.label(RichText::new(AQARA_TITLE).strong());
                    widgets::hint(ui, AQARA_HINT);
                });
                widgets::field(ui, "Nom d'utilisateur", &mut form.username, false, "", None);
                widgets::field(ui, "Mot de passe", &mut form.password, true, "", None);
                if ui.link("Adresse vidéo allégée (facultatif)").clicked() {
                    add.sub_open = !add.sub_open;
                }
                if add.sub_open {
                    changed |=
                        widgets::field(ui, "Adresse allégée", &mut form.sub_url, false, "", None)
                            .changed();
                    test_result(ui, &streams, StreamKind::Sub);
                }
                if changed {
                    form.absorb_credentials();
                }
                if let Some(reason) = form.missing_reason() {
                    widgets::hint(ui, reason);
                }
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Connexion à la caméra…");
                    });
                }
            } else {
                for (_, tone, line) in &streams {
                    ui.colored_label(tone_color(ui, *tone), line);
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Où est la caméra ?").strong());
                placement_segment(ui, &mut add.form);
                let outdoor = add.form.emplacement == CameraPlacement::Exterieure;
                widgets::hint(
                    ui,
                    if outdoor {
                        "En direct quand quelqu'un est là, en surveillance dans les autres modes."
                    } else {
                        "Arrêtée quand quelqu'un est là, en surveillance quand personne n'y est."
                    },
                );
                widgets::hint(ui, "Les quatre modes sont réglés d'après votre choix. Vous pourrez les ajuster dans la fiche de la caméra.");
                previous = ui.link("‹ Précédent").clicked();
            }
            if let Some(e) = &general {
                widgets::error_line(ui, e);
            }
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
        });
        if add.step == 1 {
            self.test.drop_if_changed(&add.form.draft());
        }
        let failed = self.test.done() && !self.test.passed();
        if previous {
            add.step = 1;
            self.test = Test::default();
            return false;
        }
        // Un test réussi passe tout seul à l'étape 2.
        if add.step == 1 && self.test.passed() {
            add.step = 2;
        }
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        match event {
            sheet::Event::Cancel => {
                self.add = None;
                self.test = Test::default();
                true
            }
            sheet::Event::Primary if add.step == 1 => {
                if failed {
                    add.step = 2;
                } else {
                    let draft = add.form.draft();
                    self.test.start(ctx, hub, &draft, None);
                }
                false
            }
            sheet::Event::Primary => match hub.add_camera(&add.form.draft()) {
                Ok(_) => {
                    self.add = None;
                    self.test = Test::default();
                    true
                }
                Err(e) => {
                    self.error = Some(e.0);
                    false
                }
            },
            sheet::Event::Open => false,
        }
    }
}

/// Le mot de passe n'est jamais montré : « Enregistré », « Changer… » ou « Retirer ».
fn password_row(ui: &mut egui::Ui, form: &mut Form) {
    if form.shows_saved_password() {
        ui.horizontal(|ui| {
            ui.label("Mot de passe : enregistré");
            if ui.button("Changer…").clicked() {
                form.start_password_change();
            }
            if ui.button("Retirer").clicked() {
                form.mark_password_cleared();
            }
        });
    } else if form.clear_password {
        ui.horizontal(|ui| {
            ui.label("Mot de passe : sera retiré à l'enregistrement");
            if ui.button("Annuler").clicked() {
                form.keep_saved_password();
            }
        });
    } else {
        let hint = form.password_hint();
        widgets::field(ui, "Mot de passe", &mut form.password, true, hint, None);
        if form.change_password && ui.button("Garder l'ancien").clicked() {
            form.keep_saved_password();
        }
    }
}

/// Choisir l'emplacement pré-remplit les quatre modes.
fn placement_segment(ui: &mut egui::Ui, form: &mut Form) {
    let all = CameraPlacement::ALL;
    let labels: Vec<&str> = all.iter().map(|p| placement_label(*p)).collect();
    let selected = all.iter().position(|p| *p == form.emplacement).unwrap_or(0);
    if let Some(i) = widgets::segmented(ui, &labels, selected) {
        form.set_emplacement(all[i]);
    }
}

/// Ce que fait la caméra dans chaque mode, modifiable à la main.
fn modes_grid(ui: &mut egui::Ui, form: &mut Form) {
    let space = theme::tokens().space;
    egui::Grid::new("camera_modes")
        .num_columns(4)
        .spacing([space.md, space.xs])
        .show(ui, |ui| {
            for mode in HomeMode::ALL {
                ui.label(RichText::new(mode.label()).strong());
            }
            ui.end_row();
            for mode in HomeMode::ALL {
                let mut behavior = form.modes.get(mode);
                egui::ComboBox::from_id_salt(("camera_mode", mode.key()))
                    .width(104.0)
                    .selected_text(behavior_label(behavior))
                    .show_ui(ui, |ui| {
                        for option in CameraBehavior::ALL {
                            ui.selectable_value(&mut behavior, option, behavior_label(option));
                        }
                    });
                form.modes.set(mode, behavior);
            }
            ui.end_row();
        });
    widgets::hint(
        ui,
        "Arrêtée : ni direct ni image. En direct : on peut la regarder. Surveillance : en direct, et Ostal cherche personnes, animaux et véhicules.",
    );
}

/// La détection : les types suivis, puis les réglages avancés (certitude et zones).
fn detection_ui(ui: &mut egui::Ui, form: &mut Form, hub: &Arc<Hub>) {
    let status = hub.detection().status();
    if let Some(id) = form.editing {
        if status.watched.contains(&id) {
            widgets::hint(ui, "Cette caméra est analysée en ce moment.");
        }
    }
    ui.horizontal(|ui| {
        for class in DetectedClass::ALL {
            let mut on = form.detection.classes.contains(&class);
            if ui.checkbox(&mut on, class.label()).changed() {
                if on {
                    form.detection.classes.push(class);
                    form.detection.classes.sort();
                } else {
                    form.detection.classes.retain(|c| *c != class);
                }
            }
        }
    });
    egui::CollapsingHeader::new("Réglages avancés : sensibilité par type et zones")
        .id_salt("camera_zones")
        .show(ui, |ui| {
            egui::Grid::new("camera_detection_classes")
                .num_columns(2)
                .show(ui, |ui| {
                    for class in DetectedClass::ALL {
                        ui.label(format!("{} : certitude minimale", class.label()));
                        let mut score = form.detection.min_score(class);
                        if ui
                            .add(egui::Slider::new(&mut score, 0.2..=0.95).step_by(0.05))
                            .changed()
                        {
                            form.detection.set_min_score(class, score);
                        }
                        ui.end_row();
                    }
                });
            widgets::hint(ui, "Plus la certitude minimale est haute, moins il y a de fausses alertes (et plus un passage lointain risque d'être manqué).");
            ui.label("Zones à surveiller (une par ligne)");
            ui.add(
                egui::TextEdit::multiline(&mut form.zones)
                    .desired_rows(2)
                    .hint_text("0,0.5 1,0.5 1,1 0,1"),
            );
            ui.label("Zones à ignorer (masques, une par ligne)");
            ui.add(
                egui::TextEdit::multiline(&mut form.masks)
                    .desired_rows(2)
                    .hint_text("0,0 1,0 1,0.2 0,0.2"),
            );
            widgets::hint(ui, ZONES_HINT);
        });
}
