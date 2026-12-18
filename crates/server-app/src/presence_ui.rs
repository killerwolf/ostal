//! Le dessin de la page « Présence et box », de la feuille « Relier la box » et des choix du
//! téléphone d'une personne. La logique est dans `ostal_server_app::presence` et dans
//! `ostal_server::wifi` : la box est lue et écrite uniquement par le serveur qui tourne. Le mot de
//! passe de la box est saisi ici, une fois, et n'est jamais réaffiché.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use ostal_server::audit::Who;
use ostal_server::extensions::bbox::DEFAULT_URL;
use ostal_server::hub::Hub;
use ostal_server::net::Auth;
use ostal_server::security::account::User;
use ostal_server::wifi::Link;
use ostal_server_app::accounts;
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::controller::Notice;
use ostal_server_app::overview::Level;
use ostal_server_app::presence::{self, Snapshot};
use ostal_theme as theme;

use crate::ui::{sheet, widgets};

const RELOAD_EVERY: Duration = Duration::from_secs(2);

/// La feuille « Téléphones de X » : ses appareils (chacun peut être retiré), et un appareil vu sur
/// le Wi-Fi à lui ajouter. Un iPhone a une adresse différente sur chaque réseau Wi-Fi de la box : on
/// l'ajoute depuis chacun.
#[derive(Default)]
pub struct PhonePicker {
    user_id: Option<String>,
    /// L'appareil libre à ajouter.
    choice: Option<String>,
    error: Option<String>,
}

impl PhonePicker {
    pub fn open(&mut self, user_id: &str) {
        self.user_id = Some(user_id.to_string());
        self.choice = None;
        self.error = None;
    }

    /// La feuille, si elle est ouverte pour cette personne.
    pub fn sheet(&mut self, ctx: &egui::Context, hub: &Hub, user: &User) {
        if self.user_id.as_deref() != Some(user.id.as_str()) {
            return;
        }
        let mine = hub.wifi().phones_of(&user.id);
        let names = hub.wifi().free_hosts(false);
        let full = mine.len() >= ostal_server::wifi::MAX_PHONES_PER_USER;
        let title = format!("Téléphones de {}", user.display_name);
        let spec = sheet::Sheet {
            primary: Some("Ajouter"),
            enabled: self.choice.is_some() && !full,
            dirty: self.choice.is_some(),
            ..sheet::Sheet::new(&title)
        };
        let (choice, error) = (&mut self.choice, self.error.clone());
        let mut remove: Option<String> = None;
        let event = sheet::show(ctx, spec, |ui| {
            if mine.is_empty() {
                ui.label("Aucun téléphone pour l'instant.");
            }
            for name in &mine {
                if widgets::value_row(ui, name, "", Some("Retirer")) {
                    remove = Some(name.clone());
                }
            }
            ui.separator();
            if full {
                widgets::hint(
                    ui,
                    "Nombre maximal de téléphones atteint : retirez-en un pour en ajouter un autre.",
                );
            } else {
                ui.label("Ajouter un appareil vu sur le Wi-Fi :");
                widgets::hint(
                    ui,
                    "Un iPhone change d'adresse et de nom sur chaque réseau Wi-Fi de la box : ajoutez-le une fois depuis chacun.",
                );
                if names.is_empty() {
                    widgets::hint(
                        ui,
                        "Aucun téléphone non attribué vu sur le Wi-Fi pour l'instant.",
                    );
                }
                for name in &names {
                    let selected = choice
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(name));
                    if ui.radio(selected, name).clicked() {
                        *choice = Some(name.clone());
                    }
                }
            }
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
        });
        if let Some(name) = remove {
            self.error = hub
                .wifi_remove_phone(&user.id, &name, &Who::server_app(), &user.display_name)
                .err()
                .map(|_| "Ce téléphone n'a pas pu être retiré.".to_string());
            return;
        }
        match event {
            sheet::Event::Open => {}
            sheet::Event::Cancel => *self = Self::default(),
            sheet::Event::Primary => {
                let Some(name) = self.choice.clone() else {
                    return;
                };
                match hub.wifi_add_phone(
                    &user.id,
                    &name,
                    false,
                    &Who::server_app(),
                    &user.display_name,
                ) {
                    Ok(_) => {
                        self.choice = None;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(phone_error(e).into()),
                }
            }
        }
    }
}

/// La phrase d'un téléphone qui n'a pas pu être attribué.
fn phone_error(e: ostal_server::wifi::AssignError) -> &'static str {
    use ostal_server::wifi::AssignError;
    match e {
        AssignError::TooMany => {
            "Cette personne a déjà le nombre maximal de téléphones : retirez-en un d'abord."
        }
        AssignError::Storage => "Le réglage n'a pas pu être enregistré.",
        _ => "Ce téléphone n'est plus libre ou plus vu sur le Wi-Fi.",
    }
}

enum Job {
    Link,
    Unlink,
    Poll,
}

struct Done {
    job: Job,
    result: Result<(), String>,
}

#[derive(Default)]
pub struct PresenceUi {
    users: Vec<User>,
    loaded_at: Option<Instant>,
    /// La saisie de la feuille « Relier la box ».
    url: String,
    password: String,
    job: Option<Receiver<Done>>,
    notice: Option<Notice>,
    picker: PhonePicker,
    /// La feuille de la box est ouverte, et la box vient d'être reliée.
    link_open: bool,
    linked_now: bool,
    /// Un téléphone non attribué qu'on veut attribuer : on choisit la personne.
    assigning: Option<String>,
}

impl PresenceUi {
    /// Une saisie est en cours (le mot de passe de la box).
    pub fn editing(&self) -> bool {
        !self.password.is_empty()
    }

    /// Efface le mot de passe saisi.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        run: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Done { job, result: run() });
            ctx.request_repaint();
        });
        self.notice = None;
        self.job = Some(rx);
    }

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
        match (done.job, done.result) {
            (Job::Link, Ok(())) => {
                self.password.clear();
                self.linked_now = true;
                self.notice = Some(Notice::Ok("Box reliée.".into()));
            }
            (Job::Unlink, Ok(())) => self.notice = Some(Notice::Ok("Box déliée.".into())),
            (Job::Poll, Ok(())) => self.notice = Some(Notice::Ok("Wi-Fi vérifié.".into())),
            (_, Err(e)) => self.notice = Some(Notice::Err(e)),
        }
        self.loaded_at = None;
    }

    fn box_url(&self, hub: &Hub) -> String {
        hub.extensions()
            .config(ostal_server::extensions::bbox::ID)
            .get("url")
            .and_then(|u| u.as_str())
            .unwrap_or(DEFAULT_URL)
            .to_string()
    }

    /// La page. Rend `true` si la personne demande « Relier la box » ou « Modifier… ».
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: Option<&Arc<Auth>>,
        hub: Option<&Arc<Hub>>,
    ) -> bool {
        self.poll();
        let Some(hub) = hub else {
            return false;
        };
        if self.loaded_at.is_none_or(|at| at.elapsed() > RELOAD_EVERY) && self.job.is_none() {
            if let Ok(users) = accounts::list(data_dir) {
                self.users = users;
            }
            self.loaded_at = Some(Instant::now());
        }
        let snap = presence::snapshot(hub, &self.users);
        ctx.request_repaint_after(RELOAD_EVERY);
        let busy = self.job.is_some();
        let linked = snap.status.linked;
        let mut link = widgets::page_header(
            ui,
            "Présence et box",
            Some(&snap.who_is_home),
            (!linked).then_some("Relier la box…"),
        );
        link |= self.box_card(ui, ctx, hub, auth, &snap, busy);
        self.auto_card(ui, hub, &snap, busy);
        self.phones_card(ui, ctx, hub, &snap);
        if busy {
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
        link
    }

    fn box_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        hub: &Arc<Hub>,
        auth: Option<&Arc<Auth>>,
        snap: &Snapshot,
        busy: bool,
    ) -> bool {
        let (level, line) = match (snap.status.linked, snap.status.link) {
            (false, _) | (_, Link::None) => (Level::Info, "Box pas reliée.".to_string()),
            (true, Link::Ok) => (
                Level::Ok,
                format!("{}.", presence::link_line(&snap.status).1),
            ),
            (true, _) => (Level::Warn, presence::link_line(&snap.status).1),
        };
        let (mut edit, mut unlink, mut poll) = (false, false, false);
        widgets::section(ui, "Box de la maison", |ui| {
            ui.horizontal_top(|ui| {
                widgets::state_icon(ui, level, 14.0);
                ui.add(egui::Label::new(line).wrap());
            });
            widgets::hint(
                ui,
                "Ostal lit la liste des appareils connectés à la box (extension Bbox) pour savoir quels téléphones sont à la maison. Il ne modifie rien sur la box. Elle se règle seulement ici, sur ce Mac.",
            );
            if snap.status.linked {
                ui.horizontal(|ui| {
                    edit = ui
                        .add_enabled(!busy, egui::Button::new("Modifier…"))
                        .clicked();
                    poll = ui
                        .add_enabled(
                            !busy && auth.is_some(),
                            egui::Button::new("Vérifier maintenant"),
                        )
                        .clicked();
                    unlink = ui
                        .add_enabled(!busy, egui::Button::new("Délier la box…"))
                        .clicked();
                });
            }
        });
        if unlink && confirm::ask(&Confirmation::UnlinkBox) {
            let hub = hub.clone();
            self.spawn(ctx, Job::Unlink, move || {
                hub.wifi_unlink(&Who::server_app())
                    .map_err(|e| e.message().to_string())
            });
        } else if poll {
            if let Some(auth) = auth {
                let (hub, auth) = (hub.clone(), auth.clone());
                self.spawn(ctx, Job::Poll, move || {
                    hub.wifi_poll(&auth.accounts, true);
                    Ok(())
                });
            }
        }
        edit
    }

    /// La feuille « Relier la box » (aussi « Modifier… »). Rend `true` quand elle se ferme.
    pub fn link_sheet(&mut self, ctx: &egui::Context, hub: &Arc<Hub>) -> bool {
        self.poll();
        if !self.link_open {
            self.link_open = true;
            self.linked_now = false;
            self.notice = None;
            self.url = self.box_url(hub);
        }
        let busy = self.job.is_some();
        let url_changed = self.url != self.box_url(hub);
        let linked = hub.wifi().status().linked;
        let spec = sheet::Sheet {
            primary: Some(if linked { "Enregistrer" } else { "Relier" }),
            enabled: !busy && !self.password.is_empty(),
            dirty: url_changed || !self.password.is_empty(),
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new(if linked {
                "Modifier la box"
            } else {
                "Relier la box"
            })
        };
        let (url, password, notice) = (&mut self.url, &mut self.password, self.notice.clone());
        let event = sheet::show(ctx, spec, |ui| {
            widgets::field(ui, "Adresse de la box", url, false, "", None);
            widgets::field(
                ui,
                "Mot de passe d'administration de la box",
                password,
                true,
                "",
                None,
            );
            widgets::hint(ui, "Celui de sa page d'administration (mabbox.bytel.fr), pas celui du Wi-Fi. Il reste sur ce Mac et n'est jamais réaffiché.");
            widgets::hint(ui, "Changer l'adresse demande de redonner le mot de passe.");
            if let Some(Notice::Err(e)) = &notice {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.spinner();
            }
        });
        if self.linked_now {
            self.linked_now = false;
            self.link_open = false;
            return true;
        }
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.password.clear();
                self.notice = None;
                self.link_open = false;
                true
            }
            sheet::Event::Primary => {
                let (url, password, hub) = (self.url.clone(), self.password.clone(), hub.clone());
                self.spawn(ctx, Job::Link, move || {
                    hub.wifi_link(&url, &password, &Who::server_app())
                        .map_err(|e| e.message().to_string())
                });
                false
            }
        }
    }

    fn auto_card(&mut self, ui: &mut egui::Ui, hub: &Arc<Hub>, snap: &Snapshot, busy: bool) {
        let mut on = snap.status.auto_mode;
        widgets::card(ui, |ui| {
            let changed = ui
                .add_enabled_ui(!busy, |ui| {
                    widgets::switch_row(
                        ui,
                        "Changer le mode selon la présence",
                        "Absent quand plus personne n'est là, Présent dès qu'une personne arrive. Nuit et Vacances restent à la main. Marche aussi sans box, avec les seuls raccourcis.",
                        &mut on,
                    )
                })
                .inner;
            if changed {
                if let Err(e) = hub.wifi_set_auto_mode(on, &Who::server_app()) {
                    self.notice = Some(Notice::Err(e.to_string()));
                }
            }
        });
    }

    /// Les téléphones par personne, puis ceux qui ne sont attribués à personne.
    fn phones_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        hub: &Arc<Hub>,
        snap: &Snapshot,
    ) {
        let p = theme::palette(ui);
        let mut change: Option<String> = None;
        let mut pick: Option<String> = None;
        widgets::section(ui, "Téléphones", |ui| {
            if snap.rows.is_empty() {
                ui.label(RichText::new("Aucun compte.").color(p.text_secondary));
            }
            for row in &snap.rows {
                let phones = if row.phones.is_empty() {
                    "pas de téléphone".to_string()
                } else {
                    row.phones.join(", ")
                };
                let value = format!("{phones} · {}", row.state);
                let action = snap.status.linked.then_some(if row.phones.is_empty() {
                    "Attribuer…"
                } else {
                    "Modifier…"
                });
                if widgets::value_row(ui, &row.name, &value, action) {
                    change = Some(row.user_id.clone());
                }
            }
            if !snap.free.is_empty() {
                ui.separator();
            }
            for name in &snap.free {
                if widgets::value_row(ui, name, "Non attribué", Some("Attribuer…")) {
                    pick = Some(name.clone());
                }
            }
            widgets::hint(ui, presence::PRIVACY_NOTE);
        });
        if let Some(id) = change {
            self.picker.open(&id);
        }
        if pick.is_some() {
            self.assigning = pick;
        }
        if let Some(user) = self
            .picker
            .user_id
            .clone()
            .and_then(|id| self.users.iter().find(|u| u.id == id).cloned())
        {
            self.picker.sheet(ctx, hub, &user);
        }
        self.assign_sheet(ctx, hub);
    }

    /// « À qui est ce téléphone ? » : il s'ajoute aux appareils de la personne choisie (le même
    /// téléphone vu sur l'autre réseau Wi-Fi de la box), sans retirer les autres.
    fn assign_sheet(&mut self, ctx: &egui::Context, hub: &Hub) {
        let Some(name) = self.assigning.clone() else {
            return;
        };
        let title = format!("À qui est « {name} » ?");
        let mut chosen = None;
        let users = &self.users;
        let event = sheet::show(ctx, sheet::Sheet::new(&title), |ui| {
            for user in users.iter().filter(|u| u.active) {
                if ui.button(&user.display_name).clicked() {
                    chosen = Some(user.clone());
                }
            }
        });
        if let Some(user) = chosen {
            if let Err(e) = hub.wifi_add_phone(
                &user.id,
                &name,
                false,
                &Who::server_app(),
                &user.display_name,
            ) {
                self.notice = Some(Notice::Err(phone_error(e).into()));
            }
            self.assigning = None;
        } else if event == sheet::Event::Cancel {
            self.assigning = None;
        }
    }
}
