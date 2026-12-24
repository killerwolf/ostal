//! Le dessin des comptes : la page (liste du foyer), la fiche d'un compte, « Toutes les
//! connexions » et les feuilles « Ajouter un compte », « Nouveau mot de passe » et « Téléphone ».
//! La logique est dans `ostal_server_app::accounts`.
//!
//! Le calcul d'un mot de passe (argon2) se fait dans un fil à part : la fenêtre ne se fige pas.
//!
//! Les connexions ouvertes se lisent dans les sessions du serveur qui tourne ; chacune se coupe.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use ostal_server::hub::Hub;
use ostal_server::net::Auth;
use ostal_server::security::account::{Role, User};
use ostal_server_app::accounts::{self, ConnectionRow, NewAccount};
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::controller::Notice;
use ostal_server_app::overview::Level;
use ostal_theme as theme;

use crate::presence_ui::PhonePicker;
use crate::ui::{sheet, widgets};

/// Les comptes sont relus à cette cadence tant que la page est ouverte : une commande lancée
/// dans le Terminal (`ostal-server user …`) apparaît toute seule.
const RELOAD_EVERY: Duration = Duration::from_secs(2);

#[derive(Default, Clone, PartialEq, Eq)]
enum View {
    #[default]
    List,
    /// La fiche d'un compte (son identifiant interne).
    Detail(String),
    /// Toutes les connexions de la maison.
    Connections,
}

/// Ce que fait le fil d'arrière-plan en cours.
enum Job {
    Add,
    Password,
    Active(bool),
    Role,
}

struct Done {
    job: Job,
    result: Result<User, String>,
}

#[derive(Default)]
struct PasswordForm {
    open: bool,
    password: String,
    confirm: String,
}

#[derive(Default)]
pub struct AccountsUi {
    view: View,
    users: Vec<User>,
    loaded_at: Option<Instant>,
    load_error: Option<String>,
    /// Personne n'a encore choisi, sur ce Mac, qui est administrateur.
    review: bool,
    add: NewAccount,
    password: PasswordForm,
    job: Option<Receiver<Done>>,
    notice: Option<Notice>,
    /// Les connexions ouvertes, relues à chaque image (les sessions sont en mémoire).
    rows: Vec<ConnectionRow>,
    /// « Couper » demandé pendant le dessin : (nom, identifiant), traité à la fin de l'image.
    cut: Option<(String, String)>,
    /// Coupure en cours sur un fil à part (elle peut attendre jusqu'à une minute une signature de
    /// raccourcis : la fenêtre ne doit pas se figer) : nom de la connexion et résultat à venir.
    cutting: Option<(String, Receiver<Notice>)>,
    /// La feuille du téléphone d'un compte.
    phone: PhonePicker,
    /// La feuille d'ajout est ouverte, et son compte vient d'être créé.
    add_open: bool,
    added: bool,
}

/// Ce que la page demande à la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Add,
    LinkBox,
}

impl AccountsUi {
    /// Une saisie est en cours : on ne la jette pas sans prévenir.
    pub fn editing(&self) -> bool {
        self.password.open
            || !self.add.display_name.is_empty()
            || !self.add.username.is_empty()
            || !self.add.password.is_empty()
    }

    /// Efface toute saisie (aucun mot de passe ne reste en mémoire) et revient à la liste.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn reload(&mut self, data_dir: &Path) {
        match accounts::list(data_dir) {
            Ok(users) => {
                self.users = users;
                self.load_error = None;
                self.review = accounts::roles_to_review(data_dir);
            }
            Err(e) => self.load_error = Some(e),
        }
        self.loaded_at = Some(Instant::now());
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        data_dir: &Path,
        job: Job,
        run: impl FnOnce(PathBuf) -> Result<User, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let (ctx, data_dir) = (ctx.clone(), data_dir.to_path_buf());
        std::thread::spawn(move || {
            let _ = tx.send(Done {
                job,
                result: run(data_dir),
            });
            ctx.request_repaint();
        });
        self.notice = None;
        self.job = Some(rx);
    }

    fn poll(&mut self, data_dir: &Path) {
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
        self.reload(data_dir);
        match (done.job, done.result) {
            (Job::Add, Ok(user)) => {
                self.add = NewAccount::default();
                self.added = true;
                self.notice = Some(Notice::Ok(format!(
                    "Compte de {} créé. Donnez-lui son identifiant et son mot de passe.",
                    user.display_name
                )));
            }
            (Job::Password, Ok(user)) => {
                self.password = PasswordForm::default();
                self.notice = Some(Notice::Ok(format!(
                    "Mot de passe de {} changé. Ses connexions ouvertes sont fermées.",
                    user.display_name
                )));
            }
            (Job::Active(false), Ok(user)) => {
                self.notice = Some(Notice::Ok(format!(
                    "Compte de {} désactivé. Ses connexions sont fermées.",
                    user.display_name
                )));
            }
            (Job::Active(true), Ok(user)) => {
                self.notice = Some(Notice::Ok(format!(
                    "Compte de {} réactivé.",
                    user.display_name
                )));
            }
            (Job::Role, Ok(user)) => {
                self.notice = Some(Notice::Ok(match user.role {
                    Role::Admin => format!("{} est administrateur.", user.display_name),
                    Role::Member => format!("{} est membre.", user.display_name),
                }));
            }
            (_, Err(e)) => self.notice = Some(Notice::Err(e)),
        }
    }

    fn refresh(&mut self, ctx: &egui::Context, data_dir: &Path, auth: Option<&Arc<Auth>>) {
        self.poll(data_dir);
        self.poll_cut();
        let (now, offset) = accounts::clock();
        self.rows = auth
            .map(|a| accounts::connection_rows(a, &self.users, now, offset))
            .unwrap_or_default();
        if self.loaded_at.is_none_or(|at| at.elapsed() > RELOAD_EVERY) && self.job.is_none() {
            self.reload(data_dir);
        }
        ctx.request_repaint_after(RELOAD_EVERY);
    }

    /// La page : la liste, la fiche d'un compte ou toutes les connexions.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: Option<&Arc<Auth>>,
        hub: Option<&Arc<Hub>>,
    ) -> Option<Ask> {
        self.refresh(ctx, data_dir, auth);
        let busy = self.job.is_some();
        let ask = match self.view.clone() {
            View::List => self.list(ui, data_dir, busy),
            View::Detail(id) => self.detail(ui, ctx, data_dir, hub, &id, busy),
            View::Connections => {
                self.connections_page(ui);
                None
            }
        };
        if let Some((name, id)) = self.cut.take() {
            self.cut_connection(ctx, auth, hub, &name, &id);
        }
        if busy {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Un instant…");
            });
        }
        if let Some((name, _)) = &self.cutting {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Coupure de « {name} »…"));
            });
        }
        ask
    }

    fn show_notice(&self, ui: &mut egui::Ui) {
        if let Some(notice) = &self.notice {
            ui.add_space(6.0);
            let p = theme::palette(ui);
            match notice {
                Notice::Ok(t) => ui.colored_label(p.ok, t),
                Notice::Err(t) => ui.colored_label(p.error, t),
            };
        }
    }

    /// Coupe une connexion après confirmation, sur un fil à part, et le dit quand c'est fini.
    fn cut_connection(
        &mut self,
        ctx: &egui::Context,
        auth: Option<&Arc<Auth>>,
        hub: Option<&Arc<Hub>>,
        name: &str,
        id: &str,
    ) {
        let Some(auth) = auth else { return };
        if self.cutting.is_some() {
            return;
        }
        let reopen = hub.map_or_else(Vec::new, |hub| accounts::to_reopen(auth, hub, id));
        if !confirm::ask(&Confirmation::CutConnection {
            name: name.into(),
            reopen,
        }) {
            return;
        }
        let (auth, hub, ctx) = (auth.clone(), hub.cloned(), ctx.clone());
        let (name_owned, id) = (name.to_string(), id.to_string());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let name = name_owned;
            let notice = match accounts::cut_connection(&auth, hub.as_deref(), &id) {
                Ok(true) => Notice::Ok(format!("Connexion « {name} » coupée.")),
                Ok(false) => Notice::Err("Cette connexion était déjà fermée.".into()),
                Err(e) => Notice::Err(format!("Connexion « {name} » : {e}.")),
            };
            let _ = tx.send(notice);
            ctx.request_repaint();
        });
        self.notice = None;
        self.cutting = Some((name.to_string(), rx));
    }

    /// Reprend le résultat d'une coupure terminée.
    fn poll_cut(&mut self) {
        let Some((_, rx)) = &self.cutting else { return };
        match rx.try_recv() {
            Ok(notice) => {
                self.notice = Some(notice);
                self.cutting = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.notice = Some(Notice::Err(
                    "La coupure s'est interrompue : vérifiez la liste des connexions.".into(),
                ));
                self.cutting = None;
            }
        }
    }

    // ---- la liste --------------------------------------------------------------------------

    fn list(&mut self, ui: &mut egui::Ui, data_dir: &Path, busy: bool) -> Option<Ask> {
        let p = theme::palette(ui);
        let mut ask = None;
        let count = match self.users.len() {
            0 => "Aucun compte pour l'instant.".to_string(),
            1 => "1 compte.".to_string(),
            n => format!("{n} comptes."),
        };
        if widgets::page_header(ui, "Comptes", Some(&count), Some("Ajouter un compte…")) && !busy
        {
            ask = Some(Ask::Add);
        }
        if let Some(e) = &self.load_error {
            widgets::error_line(ui, e);
        }
        let mut reviewed = false;
        if self.review {
            widgets::card(ui, |ui| {
                ui.label(RichText::new("Qui est administrateur ?").strong());
                let admins = self
                    .users
                    .iter()
                    .filter(|u| u.active && u.role == Role::Admin)
                    .count();
                ui.label(format!("{admins} comptes sont administrateurs : chacun peut exporter les clés de la maison. La mise à jour n'a enlevé ce droit à personne. Ouvrez un compte pour en faire un membre."));
                let asleep = self
                    .users
                    .iter()
                    .filter(|u| !u.active && u.role == Role::Admin)
                    .count();
                if asleep > 0 {
                    ui.label("Un compte désactivé garde son rôle : vérifiez aussi les comptes désactivés.");
                }
                ui.add_space(6.0);
                reviewed = ui
                    .add_enabled(!busy, egui::Button::new("J'ai choisi"))
                    .clicked();
            });
        }
        if reviewed {
            self.notice = accounts::mark_roles_reviewed(data_dir)
                .err()
                .map(Notice::Err);
            self.reload(data_dir);
        }
        let mut open: Option<String> = None;
        if !self.users.is_empty() {
            widgets::section(ui, "Chacun a son identifiant et son mot de passe", |ui| {
                for user in &self.users {
                    let n = self.rows.iter().filter(|r| r.user_id == user.id).count();
                    let state = if user.active {
                        user.role.label()
                    } else if user.role == Role::Admin {
                        "désactivé, administrateur"
                    } else {
                        "désactivé"
                    };
                    let value = format!("{state} · {}", accounts::count_label(n));
                    let level = if user.active { Level::Ok } else { Level::Info };
                    if widgets::nav_row(ui, level, &user.display_name, &value) {
                        open = Some(user.id.clone());
                    }
                }
            });
        }
        let mut all = false;
        if !self.users.is_empty() {
            all = ui
                .link(
                    RichText::new(format!("Toutes les connexions ({})", self.rows.len()))
                        .color(p.accent_text),
                )
                .clicked();
        }
        self.show_notice(ui);
        if all {
            self.notice = None;
            self.view = View::Connections;
        }
        if let Some(id) = open {
            self.password = PasswordForm::default();
            self.notice = None;
            self.view = View::Detail(id);
        }
        ask
    }

    /// La feuille « Ajouter un compte ». Rend `true` quand elle se ferme.
    pub fn add_sheet(&mut self, ctx: &egui::Context, data_dir: &Path) -> bool {
        self.poll(data_dir);
        if !self.add_open {
            // Un message d'un geste précédent ne concerne pas cette feuille.
            self.add_open = true;
            self.added = false;
            self.notice = None;
        }
        let busy = self.job.is_some();
        let check = self.add.check();
        let dirty = self.editing();
        let spec = sheet::Sheet {
            primary: Some("Créer le compte"),
            enabled: check.is_ok() && !busy,
            dirty,
            // Rien ne s'annule pendant le calcul : le compte serait créé quand même.
            cancel: (!busy).then_some("Annuler"),
            ..sheet::Sheet::new("Ajouter un compte")
        };
        let add = &mut self.add;
        let notice = self.notice.clone();
        let event = sheet::show(ctx, spec, |ui| {
            ui.label("Vous créez le compte ici, puis vous donnez l'identifiant et le mot de passe à la personne.");
            ui.add_space(6.0);
            widgets::field(
                ui,
                "Nom affiché",
                &mut add.display_name,
                false,
                "Le prénom",
                None,
            );
            widgets::field(ui, "Identifiant", &mut add.username, false, "", None);
            widgets::field(
                ui,
                "Mot de passe",
                &mut add.password,
                true,
                "10 caractères au minimum",
                None,
            );
            widgets::field(
                ui,
                "Confirmez le mot de passe",
                &mut add.confirm,
                true,
                "",
                None,
            );
            ui.checkbox(&mut add.admin, "Administrateur de la maison");
            widgets::hint(
                ui,
                if add.admin {
                    accounts::ADMIN_HELP
                } else {
                    accounts::MEMBER_HELP
                },
            );
            if let Err(e) = &check {
                if dirty {
                    widgets::error_line(ui, e);
                } else {
                    widgets::hint(ui, e);
                }
            }
            if let Some(Notice::Err(e)) = &notice {
                widgets::error_line(ui, e);
            }
            if busy {
                ui.spinner();
            }
        });
        // Créé : le fil a rendu le compte et vidé la saisie.
        if self.added {
            self.added = false;
            self.add_open = false;
            return true;
        }
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.add = NewAccount::default();
                self.notice = None;
                self.add_open = false;
                true
            }
            sheet::Event::Primary => {
                let form = self.add.clone();
                self.spawn(ctx, data_dir, Job::Add, move |dir| {
                    accounts::add(&dir, &form)
                });
                false
            }
        }
    }

    // ---- la fiche d'un compte --------------------------------------------------------------

    fn detail(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        data_dir: &Path,
        hub: Option<&Arc<Hub>>,
        id: &str,
        busy: bool,
    ) -> Option<Ask> {
        let Some(user) = self.users.iter().find(|u| u.id == id).cloned() else {
            // Le compte a disparu (fichier remplacé pendant ce temps) : retour à la liste.
            self.view = View::List;
            return None;
        };
        let mut ask = None;
        let subtitle = format!("Identifiant : {}", user.username);
        if widgets::fiche_header(ui, "Comptes", &user.display_name, &subtitle) {
            self.password = PasswordForm::default();
            self.notice = None;
            self.view = View::List;
            return None;
        }
        let mut enable = false;
        if !user.active {
            widgets::card(ui, |ui| {
                widgets::error_line(
                    ui,
                    "Ce compte est désactivé : ses connexions et ses raccourcis ne marchent plus.",
                );
                enable = ui
                    .add_enabled(!busy, egui::Button::new("Réactiver"))
                    .clicked();
            });
        }
        self.connections_section(ui, &user);
        if let Some(hub) = hub {
            widgets::card(ui, |ui| {
                let linked = hub.wifi().status().linked;
                let phones = hub.wifi().phones_of(&user.id);
                let value = match (phones.is_empty(), linked) {
                    (false, _) => phones.join(", "),
                    (true, true) => "Non attribué".into(),
                    (true, false) => "Reliez une box pour attribuer un téléphone.".into(),
                };
                let action = if linked {
                    "Modifier…"
                } else {
                    "Relier la box…"
                };
                if widgets::value_row(ui, "Téléphone", &value, Some(action)) {
                    if linked {
                        self.phone.open(&user.id);
                    } else {
                        ask = Some(Ask::LinkBox);
                    }
                }
            });
            self.phone.sheet(ctx, hub, &user);
        }

        let last_active = accounts::is_last_active(&self.users, &user.id);
        let last_admin = accounts::is_last_admin(&self.users, &user.id);
        let (mut new_password, mut disable, mut change_role) = (false, false, false);
        widgets::section(ui, "Gérer le compte", |ui| {
            let (help, action) = match user.role {
                Role::Admin => (accounts::ADMIN_HELP, "Rendre membre…"),
                Role::Member => (accounts::MEMBER_HELP, "Rendre administrateur…"),
            };
            let value = format!("{}. {help}", accounts::role_label(user.role));
            change_role =
                widgets::value_row(ui, "Rôle", &value, (!last_admin).then_some(action)) && !busy;
            if last_admin {
                widgets::hint(
                    ui,
                    "C'est le seul administrateur : nommez-en un autre avant de changer son rôle.",
                );
            }
            ui.separator();
            new_password = widgets::value_row(
                ui,
                "Mot de passe",
                "Quand il change, ses connexions se ferment ; les raccourcis, le widget et les agents seront à réinstaller.",
                Some("Changer le mot de passe…"),
            ) && !busy;
            if user.active {
                ui.separator();
                ui.label("Désactivé, le compte reste là : ses connexions, ses raccourcis et son widget cessent de marcher jusqu'à sa réactivation.");
                disable = ui
                    .add_enabled(
                        !busy && !last_active && !last_admin,
                        egui::Button::new("Désactiver le compte…"),
                    )
                    .clicked();
                // Un bouton grisé dit toujours pourquoi.
                if last_active {
                    widgets::hint(
                        ui,
                        "C'est le seul compte actif : le désactiver empêcherait toute connexion.",
                    );
                } else if last_admin {
                    widgets::hint(
                        ui,
                        "C'est le seul administrateur : nommez-en un autre avant de le désactiver.",
                    );
                }
            }
        });
        self.show_notice(ui);

        if new_password {
            self.notice = None;
            self.password.open = true;
        } else if change_role {
            let name = user.display_name.clone();
            let (role, question) = match user.role {
                Role::Admin => (Role::Member, Confirmation::MakeMember { name }),
                Role::Member => (Role::Admin, Confirmation::MakeAdmin { name }),
            };
            if confirm::ask(&question) {
                let id = user.id.clone();
                self.spawn(ctx, data_dir, Job::Role, move |dir| {
                    accounts::set_role(&dir, &id, role)
                });
            }
        } else if disable
            && confirm::ask(&Confirmation::DisableAccount {
                name: user.display_name.clone(),
            })
        {
            let id = user.id.clone();
            self.spawn(ctx, data_dir, Job::Active(false), move |dir| {
                accounts::set_active(&dir, &id, false)
            });
        } else if enable {
            let id = user.id.clone();
            self.spawn(ctx, data_dir, Job::Active(true), move |dir| {
                accounts::set_active(&dir, &id, true)
            });
        }
        if self.password.open {
            self.password_sheet(ctx, data_dir, &user);
        }
        ask
    }

    fn password_sheet(&mut self, ctx: &egui::Context, data_dir: &Path, user: &User) {
        let busy = self.job.is_some();
        let check = accounts::check_passwords(&self.password.password, &self.password.confirm);
        let typed = !self.password.password.is_empty();
        let title = format!("Nouveau mot de passe de {}", user.display_name);
        let spec = sheet::Sheet {
            primary: Some("Enregistrer le mot de passe"),
            enabled: check.is_ok() && !busy,
            dirty: typed,
            ..sheet::Sheet::new(&title)
        };
        let form = &mut self.password;
        let event = sheet::show(ctx, spec, |ui| {
            widgets::field(
                ui,
                "Nouveau mot de passe",
                &mut form.password,
                true,
                "10 caractères au minimum",
                None,
            );
            widgets::field(
                ui,
                "Confirmez le mot de passe",
                &mut form.confirm,
                true,
                "",
                None,
            );
            if let Err(e) = &check {
                if typed {
                    widgets::error_line(ui, e);
                } else {
                    widgets::hint(ui, e);
                }
            }
            widgets::hint(
                ui,
                "Ses connexions ouvertes se ferment : il faudra se reconnecter. Les raccourcis, le widget et les agents seront à réinstaller.",
            );
        });
        match event {
            sheet::Event::Open => {}
            sheet::Event::Cancel => self.password = PasswordForm::default(),
            sheet::Event::Primary => {
                let password = std::mem::take(&mut self.password.password);
                self.password = PasswordForm::default();
                let id = user.id.clone();
                self.spawn(ctx, data_dir, Job::Password, move |dir| {
                    accounts::change_password(&dir, &id, &password)
                });
            }
        }
    }

    /// « Connexions de … » : les téléphones et ordinateurs où le compte est ouvert, avec « Couper ».
    fn connections_section(&mut self, ui: &mut egui::Ui, user: &User) {
        let p = theme::palette(ui);
        let mine: Vec<ConnectionRow> = self
            .rows
            .iter()
            .filter(|r| r.user_id == user.id)
            .cloned()
            .collect();
        let mut cut = None;
        widgets::section(ui, &format!("Connexions de {}", user.display_name), |ui| {
            if mine.is_empty() {
                ui.label(
                    RichText::new("Aucune connexion ouverte pour l'instant.")
                        .color(p.text_secondary),
                );
            }
            for row in &mine {
                let value = format!(
                    "{} · dernier accès {} · {}",
                    row.detail,
                    row.seen.to_lowercase(),
                    row.via
                );
                if widgets::value_row(ui, &row.name, &value, Some("Couper")) {
                    cut = Some((row.name.clone(), row.id.clone()));
                }
            }
        });
        if cut.is_some() {
            self.cut = cut;
        }
    }

    // ---- toutes les connexions -------------------------------------------------------------

    fn connections_page(&mut self, ui: &mut egui::Ui) {
        if widgets::fiche_header(
            ui,
            "Comptes",
            "Toutes les connexions",
            &accounts::summary(&self.rows),
        ) {
            self.notice = None;
            self.view = View::List;
            return;
        }
        let rows = self.rows.clone();
        let mut cut = None;
        widgets::card(ui, |ui| {
            if rows.is_empty() {
                ui.label("Aucune connexion ouverte pour l'instant.");
            }
            for row in &rows {
                let value = format!(
                    "{} · {} · dernier accès {} · {}",
                    row.person,
                    row.detail,
                    row.seen.to_lowercase(),
                    row.via
                );
                if widgets::value_row(ui, &row.name, &value, Some("Couper")) {
                    cut = Some((row.name.clone(), row.id.clone()));
                }
            }
        });
        widgets::hint(
            ui,
            "Couper ferme la connexion tout de suite. Ce téléphone ou cet ordinateur devra se reconnecter avec son identifiant et son mot de passe.",
        );
        self.show_notice(ui);
        if cut.is_some() {
            self.cut = cut;
        }
    }
}
