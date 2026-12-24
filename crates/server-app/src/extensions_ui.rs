//! Le dessin de la page « Extensions » et de ses feuilles « Météo extérieure », « Volets
//! Somfy », « Électricité (Linky) » et « Gaz (GRDF) ». Les extensions s'activent et se règlent **seulement ici**, sur le Mac : l'app web ne
//! fait que les montrer. Les phrases d'état sont dans `ostal_server_app::extensions`, le travail
//! dans `ostal_server::hub` (`extension_update`, `weather_search`, `somfy_*`, `wifi_*`). Tout ce
//! qui peut appeler Internet (premier relevé, recherche de lieu, liste des appareils) part dans un
//! fil, jamais dans celui du dessin. Le mot de passe TaHoma, le jeton Conso API et le mot de passe
//! GRDF sont saisis ici et ne sont jamais réaffichés.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, RichText};
use ostal_server::audit::Who;
use ostal_server::extensions::somfy::{self, Choices, RefreshError};
use ostal_server::extensions::weather::{self, Place};
use ostal_server::extensions::{bbox, SearchError, Update, UpdateError, View};
use ostal_server::extensions::{gazpar, linky};
use ostal_server::hub::Hub;
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::controller::Notice;
use ostal_server_app::extensions as text;
use ostal_server_app::overview::Level;
use ostal_server_app::system::{self, HelpPage};
use ostal_theme as theme;

use crate::ui::{sheet, widgets};

const RELOAD_EVERY: Duration = Duration::from_secs(2);

/// Ce que la page demande à la fenêtre : ouvrir une feuille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    LinkBox,
    Weather,
    Somfy,
    Linky,
    Gazpar,
}

/// Le résultat d'un travail parti dans un fil.
enum Done {
    /// Interrupteur, compte, lieu, délier : la phrase à montrer. `then` : la feuille à ouvrir ensuite.
    Saved {
        result: Result<String, String>,
        then: Option<Ask>,
        closes: bool,
    },
    Places(Result<Vec<Place>, String>),
    Choices(Result<Choices, String>),
}

fn update_error(e: UpdateError) -> String {
    match e {
        UpdateError::Invalid(why) => why.to_string(),
        UpdateError::Unknown => "Extension inconnue.".into(),
        UpdateError::Storage => {
            "Réglage non enregistré : le disque refuse d'écrire (voir le journal technique).".into()
        }
    }
}

fn refresh_error(e: RefreshError) -> String {
    match e {
        RefreshError::Disabled => {
            "Activez l'extension et saisissez le compte TaHoma d'abord.".into()
        }
        RefreshError::Rejected => {
            "Somfy refuse l'identifiant ou le mot de passe : corrigez-les d'abord.".into()
        }
        RefreshError::Limited => {
            "Somfy reçoit trop de demandes : réessayez dans quelques minutes.".into()
        }
        RefreshError::TooSoon => "Patientez quelques secondes avant d'actualiser.".into(),
    }
}

#[derive(Default)]
pub struct ExtensionsUi {
    job: Option<Receiver<Done>>,
    notice: Option<Notice>,
    // Feuille « Météo extérieure ».
    weather_open: bool,
    query: String,
    searched: String,
    places: Option<Vec<Place>>,
    chosen: Option<usize>,
    weather_error: Option<String>,
    // Feuille « Volets Somfy ».
    somfy_open: bool,
    email: String,
    password: String,
    /// Le choix des volets montrés : `None`, les volets roulants du compte (le choix d'office).
    exposed: Option<Vec<String>>,
    choices: Option<Choices>,
    somfy_error: Option<String>,
    // Feuille « Électricité (Linky) ».
    linky_open: bool,
    prm: String,
    token: String,
    linky_error: Option<String>,
    // Feuille « Gaz (GRDF) ».
    gazpar_open: bool,
    grdf_login: String,
    grdf_pce: String,
    grdf_password: String,
    gazpar_error: Option<String>,
    /// La feuille à ouvrir quand le travail en cours a fini.
    then: Option<Ask>,
    /// La feuille ouverte a été enregistrée : elle se ferme.
    close_sheet: bool,
}

impl ExtensionsUi {
    /// Une saisie est en cours (le mot de passe TaHoma, le jeton Conso API, le mot de passe GRDF,
    /// un lieu cherché).
    pub fn editing(&self) -> bool {
        !self.password.is_empty()
            || !self.token.is_empty()
            || !self.grdf_password.is_empty()
            || (self.weather_open && !self.query.is_empty())
    }

    /// Efface la saisie (le mot de passe d'abord).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn spawn(&mut self, ctx: &egui::Context, run: impl FnOnce() -> Done + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run());
            ctx.request_repaint();
        });
        self.notice = None;
        self.job = Some(rx);
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Le résultat du travail en cours, s'il est arrivé.
    fn poll(&mut self) {
        let Some(rx) = &self.job else { return };
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                return;
            }
        };
        self.job = None;
        match done {
            Done::Saved {
                result,
                then,
                closes,
            } => match result {
                Ok(line) => {
                    self.notice = Some(Notice::Ok(line));
                    self.then = then;
                    if closes {
                        self.password.clear();
                        self.token.clear();
                        self.grdf_password.clear();
                        self.close_sheet = true;
                    }
                }
                Err(e) => {
                    if self.gazpar_open {
                        self.gazpar_error = Some(e);
                    } else if self.linky_open {
                        self.linky_error = Some(e);
                    } else if self.somfy_open {
                        self.somfy_error = Some(e);
                    } else if self.weather_open {
                        self.weather_error = Some(e);
                    } else {
                        self.notice = Some(Notice::Err(e));
                    }
                }
            },
            Done::Places(Ok(places)) => {
                self.weather_error = places.is_empty().then(|| {
                    "Aucun lieu trouvé : essayez le code postal ou l'orthographe complète.".into()
                });
                self.chosen = (places.len() == 1).then_some(0);
                self.places = Some(places);
            }
            Done::Places(Err(e)) => self.weather_error = Some(e),
            Done::Choices(Ok(choices)) => {
                self.choices = Some(choices);
                self.somfy_error = None;
            }
            Done::Choices(Err(e)) => self.somfy_error = Some(e),
        }
    }

    /// Change l'interrupteur d'une extension (Météo, Somfy) dans un fil.
    fn switch(&mut self, ctx: &egui::Context, hub: &Arc<Hub>, view: &View, on: bool) {
        let (hub, id, name) = (hub.clone(), view.id, view.name);
        // Allumée sans réglage : sa feuille s'ouvre aussitôt.
        let then = if !on {
            None
        } else if id == weather::ID && weather::place_of(&view.config).is_none() {
            Some(Ask::Weather)
        } else if id == somfy::ID && !view.secrets.iter().any(|s| s.set) {
            Some(Ask::Somfy)
        } else if id == linky::ID && !view.secrets.iter().any(|s| s.set) {
            Some(Ask::Linky)
        } else if id == gazpar::ID && !view.secrets.iter().any(|s| s.set) {
            Some(Ask::Gazpar)
        } else {
            None
        };
        self.spawn(ctx, move || {
            let update = Update {
                enabled: Some(on),
                ..Update::default()
            };
            Done::Saved {
                result: hub
                    .extension_update(id, update, &Who::server_app())
                    .map(|_| format!("{name} {}.", if on { "activée" } else { "désactivée" }))
                    .map_err(update_error),
                then,
                closes: false,
            }
        });
    }

    /// La page. Rend la feuille à ouvrir, s'il y en a une.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, hub: &Arc<Hub>) -> Option<Ask> {
        self.poll();
        ctx.request_repaint_after(RELOAD_EVERY);
        widgets::page_header(
            ui,
            "Extensions",
            Some("Ce qui se connecte à d'autres services. Toutes sont inactives tant que vous ne les activez pas, et elles se règlent seulement ici, sur ce Mac."),
            None,
        );
        let mut ask = self.then.take();
        let busy = self.busy();
        let linked = hub.wifi().status().linked;
        for view in hub.extensions().list(true) {
            let (level, line, error) = match view.id {
                weather::ID => {
                    let (enabled, status) = hub.extensions().weather_status();
                    let (l, t) = text::weather_line(enabled, &status);
                    (l, t, None)
                }
                somfy::ID => {
                    let (l, t) = text::somfy_line(&view.status);
                    (l, t, text::somfy_last_error(&view.status))
                }
                linky::ID => {
                    let (l, t) = text::linky_line(&view.status);
                    (l, t, None)
                }
                gazpar::ID => {
                    let (l, t) = text::gazpar_line(&view.status);
                    (l, t, None)
                }
                _ => {
                    let (l, t) = text::bbox_line(&view.status);
                    (l, t, None)
                }
            };
            let is_box = view.id == bbox::ID;
            // La box est « active » quand elle est reliée (mot de passe essayé et gardé).
            let mut on = if is_box { linked } else { view.enabled };
            let was = on;
            let (mut settings, mut refresh, mut unlink) = (false, false, false);
            widgets::card(ui, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    widgets::switch_row(ui, view.name, view.description, &mut on);
                });
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    widgets::state_icon(ui, level, 14.0);
                    ui.add(egui::Label::new(line).wrap());
                });
                if let Some(e) = &error {
                    widgets::error_line(ui, e);
                }
                widgets::hint(ui, view.disclosure);
                ui.horizontal(|ui| {
                    let label = match (view.id, linked) {
                        (bbox::ID, false) => "Relier la box…",
                        (bbox::ID, true) => "Modifier la box…",
                        _ => "Régler…",
                    };
                    settings = ui
                        .add_enabled(!busy && (is_box || view.enabled), egui::Button::new(label))
                        .clicked();
                    if view.id == somfy::ID {
                        let live = matches!(
                            view.status["state"].as_str(),
                            Some("ok" | "offline" | "waiting")
                        );
                        if view.enabled && live {
                            refresh = ui
                                .add_enabled(!busy, egui::Button::new("Actualiser"))
                                .clicked();
                        }
                        let account = view.secrets.iter().any(|s| s.set)
                            || view.config["email"].as_str().is_some_and(|e| !e.is_empty());
                        if account {
                            unlink = ui
                                .add_enabled(!busy, egui::Button::new("Délier le compte…"))
                                .clicked();
                        }
                    }
                    if view.id == linky::ID {
                        let account = view.secrets.iter().any(|s| s.set)
                            || view.config["prm"].as_str().is_some_and(|p| !p.is_empty());
                        if account {
                            unlink = ui
                                .add_enabled(!busy, egui::Button::new("Délier le compteur…"))
                                .clicked();
                        }
                    }
                    if view.id == gazpar::ID {
                        let account = view.secrets.iter().any(|s| s.set)
                            || view.config["login"].as_str().is_some_and(|l| !l.is_empty());
                        if account {
                            unlink = ui
                                .add_enabled(!busy, egui::Button::new("Délier le compte…"))
                                .clicked();
                        }
                    }
                    if is_box && linked {
                        unlink = ui
                            .add_enabled(!busy, egui::Button::new("Délier la box…"))
                            .clicked();
                    }
                });
            });
            if on != was {
                if is_box {
                    if on {
                        ask = Some(Ask::LinkBox);
                    } else if confirm::ask(&Confirmation::UnlinkBox) {
                        self.unlink_box(ctx, hub);
                    }
                } else if !on
                    || confirm::ask(&Confirmation::EnableExtension {
                        name: view.name.to_string(),
                        disclosure: view.disclosure.to_string(),
                    })
                {
                    self.switch(ctx, hub, &view, on);
                }
            } else if settings {
                ask = Some(match view.id {
                    weather::ID => Ask::Weather,
                    somfy::ID => Ask::Somfy,
                    linky::ID => Ask::Linky,
                    gazpar::ID => Ask::Gazpar,
                    _ => Ask::LinkBox,
                });
            } else if refresh {
                let hub = hub.clone();
                self.spawn(ctx, move || Done::Saved {
                    result: hub
                        .somfy_refresh()
                        .map(|c| {
                            format!(
                                "Liste lue chez Somfy : {} appareil{}.",
                                c.devices.len(),
                                if c.devices.len() > 1 { "s" } else { "" }
                            )
                        })
                        .map_err(refresh_error),
                    then: None,
                    closes: false,
                });
            } else if unlink {
                if is_box {
                    if confirm::ask(&Confirmation::UnlinkBox) {
                        self.unlink_box(ctx, hub);
                    }
                } else if view.id == gazpar::ID {
                    if confirm::ask(&Confirmation::UnlinkGazpar) {
                        let hub = hub.clone();
                        self.spawn(ctx, move || Done::Saved {
                            result: hub
                                .gazpar_unlink(&Who::server_app())
                                .map(|_| "Compte GRDF délié.".to_string())
                                .map_err(update_error),
                            then: None,
                            closes: false,
                        });
                    }
                } else if view.id == linky::ID {
                    if confirm::ask(&Confirmation::UnlinkLinky) {
                        let hub = hub.clone();
                        self.spawn(ctx, move || Done::Saved {
                            result: hub
                                .linky_unlink(&Who::server_app())
                                .map(|_| "Compteur Linky délié.".to_string())
                                .map_err(update_error),
                            then: None,
                            closes: false,
                        });
                    }
                } else if confirm::ask(&Confirmation::UnlinkSomfy) {
                    let hub = hub.clone();
                    self.spawn(ctx, move || Done::Saved {
                        result: hub
                            .somfy_unlink(&Who::server_app())
                            .map(|_| "Compte Somfy délié.".to_string())
                            .map_err(update_error),
                        then: None,
                        closes: false,
                    });
                }
            }
        }
        if self.busy()
            && !self.weather_open
            && !self.somfy_open
            && !self.linky_open
            && !self.gazpar_open
        {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Un instant…");
            });
        }
        match &self.notice {
            Some(Notice::Ok(t)) => widgets::hint(ui, t),
            Some(Notice::Err(t)) => widgets::error_line(ui, t),
            None => {}
        }
        ask
    }

    fn unlink_box(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) {
        let hub = hub.clone();
        self.spawn(ctx, move || Done::Saved {
            result: hub
                .wifi_unlink(&Who::server_app())
                .map(|_| "Box déliée.".to_string())
                .map_err(|e| e.message().to_string()),
            then: None,
            closes: false,
        });
    }

    // ---- la feuille « Météo extérieure » ------------------------------------------------------

    /// La feuille du lieu. Rend `true` quand elle se ferme.
    pub fn weather_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.poll();
        if std::mem::take(&mut self.close_sheet) {
            self.weather_open = false;
            self.query.clear();
            return true;
        }
        if !self.weather_open {
            self.weather_open = true;
            self.query.clear();
            self.searched.clear();
            self.places = None;
            self.chosen = None;
            self.weather_error = None;
        }
        let busy = self.busy();
        let enabled = hub.extensions().is_enabled(weather::ID);
        let (_, status) = hub.extensions().weather_status();
        let mut search = false;
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            enabled: !busy && self.chosen.is_some(),
            dirty: !self.query.is_empty(),
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new("Météo extérieure")
        };
        let (query, places, chosen, error) = (
            &mut self.query,
            &self.places,
            &mut self.chosen,
            self.weather_error.clone(),
        );
        let searched = self.searched.clone();
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            ui.label(match &status.place {
                Some(place) => format!("Lieu actuel : {place}."),
                None => "Aucun lieu choisi.".into(),
            });
            ui.add_space(6.0);
            if !enabled {
                widgets::hint(ui, "Activez d'abord la météo : tant qu'elle est inactive, aucune recherche ne part.");
                return;
            }
            let before = query.clone();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(query)
                            .desired_width(ui.available_width() - 90.0)
                            .char_limit(100)
                            .hint_text("Ville ou code postal"),
                    );
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    search = ui.button("Chercher").clicked() || entered;
                });
            });
            if *query != before && *query != searched {
                *chosen = None;
            }
            widgets::hint(ui, "Le texte tapé part chez Open-Meteo pour trouver le lieu. Une ville ou un code postal : une adresse précise n'est pas reconnue.");
            if let Some(places) = places {
                ui.add_space(4.0);
                for (i, place) in places.iter().enumerate() {
                    if ui.radio(*chosen == Some(i), &place.name).clicked() {
                        *chosen = Some(i);
                    }
                }
            }
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Un instant…").color(p.text_secondary));
                });
            }
        });
        if search && !busy {
            let q = self.query.trim().to_string();
            if q.chars().count() < 2 {
                self.weather_error =
                    Some("Tapez au moins deux caractères : une ville ou un code postal.".into());
            } else {
                self.weather_error = None;
                self.places = None;
                self.chosen = None;
                self.searched = self.query.clone();
                let hub = hub.clone();
                self.spawn(ctx, move || {
                    Done::Places(hub.weather_search(&q).map_err(|e| match e {
                        SearchError::Disabled => "Activez d'abord la météo.".into(),
                        SearchError::Failed => {
                            "Open-Meteo ne répond pas : réessayez dans un instant.".into()
                        }
                    }))
                });
            }
        }
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.weather_open = false;
                self.query.clear();
                true
            }
            sheet::Event::Primary => {
                let Some(place) = self
                    .chosen
                    .and_then(|i| self.places.as_ref()?.get(i).cloned())
                else {
                    return false;
                };
                let hub = hub.clone();
                self.weather_error = None;
                self.spawn(ctx, move || Done::Saved {
                    result: hub
                        .weather_set_place(Some(&place), &Who::server_app())
                        .map(|_| format!("Lieu enregistré : {}.", place.name))
                        .map_err(update_error),
                    then: None,
                    closes: true,
                });
                false
            }
        }
    }

    // ---- la feuille « Volets Somfy » ----------------------------------------------------------

    /// La feuille du compte et des volets. Rend `true` quand elle se ferme.
    pub fn somfy_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.poll();
        if std::mem::take(&mut self.close_sheet) {
            self.somfy_open = false;
            self.password.clear();
            return true;
        }
        let config = hub.extensions().config(somfy::ID);
        let saved_email = config["email"].as_str().unwrap_or("").to_string();
        let saved_exposed: Option<Vec<String>> = config["exposed"].as_array().map(|l| {
            l.iter()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect()
        });
        if !self.somfy_open {
            self.somfy_open = true;
            self.email = saved_email.clone();
            self.password.clear();
            self.exposed = saved_exposed.clone();
            self.choices = Some(hub.somfy_choices());
            self.somfy_error = None;
        }
        let busy = self.busy();
        let enabled = hub.extensions().is_enabled(somfy::ID);
        let password_set = hub.extensions().secret_is_set(somfy::ID, somfy::PASSWORD);
        let email_changed = self.email.trim() != saved_email;
        // Un autre identifiant demande le mot de passe : il ne part jamais pour un autre compte.
        let needs_password = email_changed || !password_set;
        let changed = email_changed || !self.password.is_empty() || self.exposed != saved_exposed;
        let ready = !self.email.trim().is_empty() && (!needs_password || !self.password.is_empty());
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            enabled: !busy && enabled && changed && ready,
            dirty: changed,
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new("Volets Somfy")
        };
        let mut refresh = false;
        let (email, password, exposed, choices, error) = (
            &mut self.email,
            &mut self.password,
            &mut self.exposed,
            &self.choices,
            self.somfy_error.clone(),
        );
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            if !enabled {
                widgets::hint(ui, "Activez d'abord les volets Somfy : tant que l'extension est inactive, rien ne part chez Somfy.");
                return;
            }
            widgets::section_title(ui, "Compte TaHoma");
            ui.add_enabled_ui(!busy, |ui| {
                widgets::field(ui, "Identifiant (e-mail)", email, false, "", None);
                let hint = if password_set && !email_changed {
                    "Défini : laissez vide pour le garder"
                } else {
                    ""
                };
                widgets::field(ui, "Mot de passe", password, true, hint, None);
            });
            widgets::hint(ui, "Celui de l'app TaHoma by Somfy, qui pilote votre Kit de connectivité. Il reste sur ce Mac et n'est jamais réaffiché. Changer l'identifiant demande de redonner le mot de passe.");
            ui.add_space(8.0);
            widgets::section_title(ui, "Volets montrés dans Ostal");
            match choices {
                Some(c) if !c.devices.is_empty() => {
                    if let Some(at) = c.synced_at {
                        widgets::hint(
                            ui,
                            &format!(
                                "Liste lue chez Somfy à {}.",
                                ostal_server_app::presence::clock_text(at)
                            ),
                        );
                    }
                    let mut devices = c.devices.clone();
                    devices.sort_by(|a, b| {
                        b.commandable
                            .cmp(&a.commandable)
                            .then_with(|| a.name.cmp(&b.name))
                    });
                    for d in &devices {
                        let mut checked = match exposed {
                            Some(list) => d.commandable && list.contains(&d.key),
                            None => d.selected,
                        };
                        let kind = kind_label(&d.kind);
                        let response = ui
                            .add_enabled_ui(!busy && d.commandable, |ui| {
                                ui.checkbox(&mut checked, format!("{} · {kind}", d.name))
                            })
                            .inner;
                        if response.changed() {
                            // Le premier changement fige le choix d'office en une liste.
                            let mut list: Vec<String> = exposed.clone().unwrap_or_else(|| {
                                devices
                                    .iter()
                                    .filter(|d| d.selected && d.commandable)
                                    .map(|d| d.key.clone())
                                    .collect()
                            });
                            list.retain(|k| k != &d.key);
                            if checked {
                                list.push(d.key.clone());
                            }
                            *exposed = Some(list);
                        }
                    }
                    widgets::hint(ui, "Les volets roulants sont cochés d'office. Ce qui ne sait pas s'ouvrir et se fermer (le voyant du Kit) ne se choisit pas.");
                }
                _ => widgets::hint(
                    ui,
                    "La liste des appareils du compte arrive une fois le compte enregistré.",
                ),
            }
            refresh = ui
                .add_enabled(!busy && password_set, egui::Button::new("Actualiser"))
                .clicked();
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Un instant…").color(p.text_secondary));
                });
            }
        });
        if refresh {
            let hub = hub.clone();
            self.somfy_error = None;
            self.spawn(ctx, move || {
                Done::Choices(hub.somfy_refresh().map_err(refresh_error))
            });
        }
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.somfy_open = false;
                self.password.clear();
                true
            }
            sheet::Event::Primary => {
                let (email, exposed, hub) = (
                    self.email.trim().to_string(),
                    self.exposed.clone(),
                    hub.clone(),
                );
                let password = std::mem::take(&mut self.password);
                self.somfy_error = None;
                self.spawn(ctx, move || {
                    let password = (!password.is_empty()).then_some(password);
                    let result = hub
                        .somfy_set_account(&email, password.as_deref(), exposed, &Who::server_app())
                        .map_err(update_error)
                        .and_then(|view| {
                            let (level, line) = text::somfy_line(&view.status);
                            if level == Level::Error {
                                Err(line)
                            } else {
                                Ok(format!("Enregistré. {line}"))
                            }
                        });
                    Done::Saved {
                        result,
                        then: None,
                        closes: true,
                    }
                });
                false
            }
        }
    }
}

impl ExtensionsUi {
    // ---- la feuille « Électricité (Linky) » ---------------------------------------------------

    /// La feuille du compteur et du jeton. Rend `true` quand elle se ferme.
    pub fn linky_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.poll();
        if std::mem::take(&mut self.close_sheet) {
            self.linky_open = false;
            self.token.clear();
            return true;
        }
        let saved_prm = hub.extensions().config(linky::ID)["prm"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if !self.linky_open {
            self.linky_open = true;
            self.prm = saved_prm.clone();
            self.token.clear();
            self.linky_error = None;
        }
        let busy = self.busy();
        let enabled = hub.extensions().is_enabled(linky::ID);
        let token_set = hub.extensions().secret_is_set(linky::ID, linky::TOKEN);
        let prm: String = self.prm.chars().filter(|c| !c.is_whitespace()).collect();
        let prm_changed = prm != saved_prm;
        // Un autre compteur demande le jeton : il ne part jamais pour un autre PRM.
        let needs_token = prm_changed || !token_set;
        let changed = prm_changed || !self.token.is_empty();
        let prm_ok = prm.len() == 14 && prm.chars().all(|c| c.is_ascii_digit());
        let ready = prm_ok && (!needs_token || !self.token.trim().is_empty());
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            enabled: !busy && enabled && changed && ready,
            dirty: changed,
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new("Électricité (Linky)")
        };
        let prm_error = (!prm.is_empty() && !prm_ok)
            .then_some("14 chiffres, sur votre facture ou dans votre espace Enedis.");
        let (prm_field, token, error) = (&mut self.prm, &mut self.token, self.linky_error.clone());
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            if !enabled {
                widgets::hint(ui, "Activez d'abord l'électricité : tant que l'extension est inactive, rien ne part chez Conso API.");
                return;
            }
            ui.label("Ostal lit votre consommation chez Enedis par Conso API, un service gratuit et indépendant. Donnez-y d'abord votre accord depuis votre espace client Enedis : vous obtenez un jeton à coller ici.");
            widgets::hint(
                ui,
                &format!("Sur {} : « Commencer », connexion à votre espace Enedis, accord, puis copiez le jeton.", HelpPage::ConsoApi.shown()),
            );
            if ui.button("Ouvrir Conso API").clicked() {
                system::open_help(HelpPage::ConsoApi);
            }
            ui.add_space(8.0);
            widgets::section_title(ui, "Compteur");
            ui.add_enabled_ui(!busy, |ui| {
                widgets::field(
                    ui,
                    "Numéro de compteur (PRM)",
                    prm_field,
                    false,
                    "14 chiffres",
                    prm_error,
                );
                let hint = if token_set && !prm_changed {
                    "Défini : laissez vide pour le garder"
                } else {
                    ""
                };
                widgets::field(ui, "Jeton Conso API", token, true, hint, None);
            });
            widgets::hint(ui, "Le jeton reste sur ce Mac et n'est jamais réaffiché. Changer de compteur demande de redonner le jeton. La courbe à la demi-heure demande d'activer sa collecte dans votre espace Enedis.");
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Un instant…").color(p.text_secondary));
                });
            }
        });
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.linky_open = false;
                self.token.clear();
                true
            }
            sheet::Event::Primary => {
                let token = std::mem::take(&mut self.token);
                let hub = hub.clone();
                self.linky_error = None;
                self.spawn(ctx, move || {
                    let token = (!token.trim().is_empty()).then_some(token);
                    let result = hub
                        .linky_set_account(&prm, token.as_deref(), &Who::server_app())
                        .map_err(update_error)
                        .and_then(|view| {
                            let (level, line) = text::linky_line(&view.status);
                            if level == Level::Error {
                                Err(line)
                            } else {
                                Ok(format!("Enregistré. {line}"))
                            }
                        });
                    Done::Saved {
                        result,
                        then: None,
                        closes: true,
                    }
                });
                false
            }
        }
    }
}

impl ExtensionsUi {
    // ---- la feuille « Gaz (GRDF) » ------------------------------------------------------------

    /// La feuille du compte GRDF (identifiant, mot de passe, PCE facultatif). Rend `true` quand
    /// elle se ferme.
    pub fn gazpar_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.poll();
        if std::mem::take(&mut self.close_sheet) {
            self.gazpar_open = false;
            self.grdf_password.clear();
            return true;
        }
        let config = hub.extensions().config(gazpar::ID);
        let saved_login = config["login"].as_str().unwrap_or("").to_string();
        let saved_pce = config["pce"].as_str().unwrap_or("").to_string();
        if !self.gazpar_open {
            self.gazpar_open = true;
            self.grdf_login = saved_login.clone();
            self.grdf_pce = saved_pce.clone();
            self.grdf_password.clear();
            self.gazpar_error = None;
        }
        let busy = self.busy();
        let enabled = hub.extensions().is_enabled(gazpar::ID);
        let password_set = hub.extensions().secret_is_set(gazpar::ID, gazpar::PASSWORD);
        let login = self.grdf_login.trim().to_string();
        let pce: String = self
            .grdf_pce
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let login_changed = login != saved_login;
        // Un autre identifiant demande le mot de passe : il ne part jamais pour un autre compte.
        let needs_password = login_changed || !password_set;
        let changed = login_changed || pce != saved_pce || !self.grdf_password.is_empty();
        let pce_ok = pce.is_empty() || gazpar::pce_ok(&pce);
        let ready =
            !login.is_empty() && pce_ok && (!needs_password || !self.grdf_password.is_empty());
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            enabled: !busy && enabled && changed && ready,
            dirty: changed,
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new("Gaz (GRDF)")
        };
        let pce_error =
            (!pce_ok).then_some("14 chiffres (ou GI et 6 chiffres), sur votre facture de gaz.");
        let (login_field, pce_field, password, error) = (
            &mut self.grdf_login,
            &mut self.grdf_pce,
            &mut self.grdf_password,
            self.gazpar_error.clone(),
        );
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            if !enabled {
                widgets::hint(ui, "Activez d'abord le gaz : tant que l'extension est inactive, Ostal ne se connecte pas à GRDF.");
                return;
            }
            ui.label("Ostal lit votre consommation de gaz dans votre espace client GRDF (monespace.grdf.fr), avec l'identifiant et le mot de passe que vous y utilisez. GRDF est le distributeur : c'est le même compte quel que soit votre fournisseur.");
            widgets::hint(ui, "GRDF n'offre pas d'accès officiel aux particuliers : Ostal se connecte comme le ferait votre navigateur, une fois par jour. Si GRDF change sa page ou demande un CAPTCHA, Ostal s'arrête et vous le dit ici.");
            ui.add_space(8.0);
            widgets::section_title(ui, "Compte GRDF");
            ui.add_enabled_ui(!busy, |ui| {
                widgets::field(
                    ui,
                    "Identifiant (adresse e-mail)",
                    login_field,
                    false,
                    "",
                    None,
                );
                let hint = if password_set && !login_changed {
                    "Défini : laissez vide pour le garder"
                } else {
                    ""
                };
                widgets::field(ui, "Mot de passe GRDF", password, true, hint, None);
                widgets::field(
                    ui,
                    "Numéro de PCE (facultatif)",
                    pce_field,
                    false,
                    "Vide : le seul compteur du compte",
                    pce_error,
                );
            });
            widgets::hint(ui, "Le mot de passe reste sur ce Mac et n'est jamais réaffiché. Changer d'identifiant demande de redonner le mot de passe. Le PCE n'est utile que si le compte a plusieurs compteurs.");
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Un instant…").color(p.text_secondary));
                });
            }
        });
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.gazpar_open = false;
                self.grdf_password.clear();
                true
            }
            sheet::Event::Primary => {
                let password = std::mem::take(&mut self.grdf_password);
                let hub = hub.clone();
                self.gazpar_error = None;
                self.spawn(ctx, move || {
                    let password = (!password.is_empty()).then_some(password);
                    let result = hub
                        .gazpar_set_account(&login, &pce, password.as_deref(), &Who::server_app())
                        .map_err(update_error)
                        .and_then(|view| {
                            let (level, line) = text::gazpar_line(&view.status);
                            if level == Level::Error {
                                Err(line)
                            } else {
                                Ok(format!("Enregistré. {line}"))
                            }
                        });
                    Done::Saved {
                        result,
                        then: None,
                        closes: true,
                    }
                });
                false
            }
        }
    }
}

/// Le type d'un appareil du compte, en français (la classe Overkiz sinon).
fn kind_label(kind: &str) -> &str {
    match kind {
        "RollerShutter" => "volet roulant",
        "Shutter" => "volet",
        "Light" => "lumière",
        "Pod" => "Kit",
        "ExteriorScreen" => "store extérieur",
        "Awning" => "store banne",
        "GarageDoor" => "porte de garage",
        "Window" => "fenêtre",
        "" => "appareil",
        other => other,
    }
}
