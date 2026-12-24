//! Les pages de la fenêtre (voir `docs/ux-serveur.md`).
//!
//! - Première installation : quatre étapes (la maison, le compte, ce Mac, « c'est prêt »).
//! - Ensuite, six onglets : **Vue d'ensemble** (la maison va bien ?), **Appareils**,
//!   **Caméras**, **Connexion** (Mac ou PC de la maison, iPhone à distance, Raccourcis),
//!   **Activité** (qui a fait quoi) et **Réglages** (compte, démarrage, sauvegarde, dépannage).
//!
//! Les mots sont ceux de l'utilisateur ; le terme technique, quand il aide à se repérer dans la
//! documentation, suit entre parenthèses. Aucun secret n'est affiché, sauf le jeton de mode à sa
//! création (une seule fois).

use super::sheet;
use super::widgets::{self, StepState};
use super::*;
use crate::{accounts_ui, agents_ui, cameras_ui, descriptions_ui, extensions_ui};
use ostal_server_app::controller::Notice;
use ostal_server_app::dest::{Dest, Page, Sheet};
use protocol::mode::HomeMode;

pub(super) fn notice_label(ui: &mut egui::Ui, notice: &Notice) {
    let p = theme::palette(ui);
    match notice {
        Notice::Ok(t) => ui.colored_label(p.ok, t),
        Notice::Err(t) => ui.colored_label(p.error, t),
    };
}

/// La feuille « Ajouter un appareil » : l'ajout ne se fait pas ici, mais dans Ostal.
fn add_device_steps(ui: &mut egui::Ui) {
    widgets::step(ui, 1, StepState::Todo, |ui| {
        ui.label("Dans l'app Maison (iPhone, iPad ou Mac) : appui long sur l'appareil, puis Réglages (la roue dentée).");
    });
    widgets::step(ui, 2, StepState::Todo, |ui| {
        ui.label("Tout en bas : « Activer le mode jumelage ». Maison affiche un code à 11 chiffres, valable quelques minutes.");
    });
    widgets::step(ui, 3, StepState::Todo, |ui| {
        ui.label("Dans Ostal : « + Ajouter », collez le code, puis « Appairer ».");
    });
    widgets::hint(ui, "L'appareil reste aussi dans Maison. Un capteur sur pile doit être réveillé (appui sur son bouton) juste avant l'ajout.");
}

/// Ce que fait chaque mode, en une phrase.
pub(super) fn mode_hint(mode: HomeMode) -> &'static str {
    match mode {
        HomeMode::Present => "Présent : quelqu'un est à la maison.",
        HomeMode::Absent => "Absent : la maison est vide pour la journée.",
        HomeMode::Nuit => "Nuit : tout le monde dort.",
        HomeMode::Vacances => "Vacances : la maison est vide pour plusieurs jours.",
    }
}

/// Une préparation de raccourcis (ou du widget) lancée depuis l'iPhone tient le jeton quelques
/// secondes : la fenêtre ne l'attend pas, elle le dit.
pub(super) const BUSY_NOTICE: &str =
    "Une préparation est en cours depuis l'iPhone (raccourcis ou widget) : réessayez dans un instant.";

/// Les trois pannes courantes, avec ce qu'il faut faire (voir aussi `docs/depannage.md`).
pub(super) const TROUBLESHOOTING: [(&str, &str); 3] = [
    (
        "Tous les appareils ne répondent plus en même temps",
        "Le Mac n'est sans doute plus sur le réseau de la maison (Wi-Fi, IPv6). Vérifiez le Wi-Fi du Mac : les appareils reviennent tout seuls dès qu'il est de nouveau sur le réseau.",
    ),
    (
        "Un seul appareil ne répond plus",
        "Vérifiez son alimentation, puis « Réessayer » dans la page Appareils. Un capteur sur pile se réveille par un appui sur son bouton.",
    ),
    (
        "L'iPhone ou l'ordinateur dit « La maison ne répond pas »",
        "Le Mac est éteint, en veille, ou n'est plus sur le Wi-Fi de la maison. Réveillez-le ; hors de la maison, vérifiez aussi que Tailscale est connecté sur le Mac et sur l'iPhone.",
    ),
];

impl App {
    /// La barre latérale ne s'affiche qu'une fois la première installation finie.
    pub(super) fn sidebar_visible(&self, st: &State) -> bool {
        st.busy.is_none() && st.phase != Phase::NeedsSetup && !self.show_done
    }

    /// Un bouton « Copier » qui dit « Copié » deux secondes. `key` distingue les boutons ; la
    /// valeur copiée n'est gardée nulle part.
    pub(super) fn copy_button(&mut self, ui: &mut egui::Ui, key: &'static str, value: &str) {
        let done = self
            .copied
            .is_some_and(|(k, at)| k == key && at.elapsed() < Duration::from_secs(2));
        if ui.button(if done { "Copié" } else { "Copier" }).clicked()
            && system::copy_to_clipboard(value).is_ok()
        {
            self.copied = Some((key, std::time::Instant::now()));
        }
    }

    /// Une valeur à recopier ailleurs, avec son bouton « Copier ».
    pub(super) fn copy_field(&mut self, ui: &mut egui::Ui, key: &'static str, value: &str) {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.copy_button(ui, key, value);
                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    widgets::value_box(ui, value);
                });
            });
        });
    }

    pub(super) fn content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, st: &State) {
        if let Some(busy) = &st.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(busy);
            });
            return;
        }
        match (&st.phase, &st.setup) {
            (Phase::NeedsSetup, Some(SetupNeed::Identity { unreadable })) => {
                self.identity_page(ui, st, unreadable.as_deref())
            }
            (Phase::NeedsSetup, Some(SetupNeed::Account)) => self.account_page(ui, st),
            (Phase::Running, _) if self.show_done => self.done_page(ui, st),
            _ => self.page_content(ui, ctx, st),
        }
    }

    /// La page de la barre latérale. Une page qui a besoin du serveur, alors qu'il ne tourne
    /// pas, montre pourquoi (Vue d'ensemble).
    fn page_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, st: &State) {
        let page = if Self::reachable(self.page, st) {
            self.page
        } else {
            Page::Overview
        };
        match page {
            Page::Overview => self.overview_page(ui, st),
            Page::Devices => self.devices_page(ui, st),
            Page::Cameras | Page::Descriptions => self.cameras_page(ui, ctx, st),
            Page::History => self.journal.show(ui, ctx, &st.data_dir),
            Page::Computers => self.computers_page(ui, st),
            Page::Remote => self.remote_page(ui, st),
            Page::Notifications => self.notifications_page(ui, st),
            Page::Shortcuts => self.shortcuts_page(ui, st),
            Page::Accounts => {
                if let Some(n) = &st.notice {
                    notice_label(ui, n);
                }
                match self.accounts.show(
                    ui,
                    ctx,
                    &st.data_dir,
                    st.auth.as_ref().map(|a| &a.0),
                    st.hub.as_ref().map(|h| &h.0),
                ) {
                    Some(accounts_ui::Ask::Add) => self.sheet = Some(Sheet::AddAccount),
                    Some(accounts_ui::Ask::LinkBox) => self.go(Dest::sheet(Sheet::LinkBox)),
                    None => {}
                }
            }
            Page::Presence => {
                if self.presence.show(
                    ui,
                    ctx,
                    &st.data_dir,
                    st.auth.as_ref().map(|a| &a.0),
                    st.hub.as_ref().map(|h| &h.0),
                ) {
                    self.sheet = Some(Sheet::LinkBox);
                }
            }
            Page::Agents => match self.agents.show(
                ui,
                ctx,
                &st.data_dir,
                st.auth.as_ref().map(|a| &a.0),
                st.hub.as_ref().map(|h| &h.0),
            ) {
                Some(agents_ui::Ask::Lists) => self.sheet = Some(Sheet::Protected),
                Some(agents_ui::Ask::Create) => {
                    self.agents.start_create(&st.data_dir);
                    self.sheet = Some(Sheet::NewAgent);
                }
                Some(agents_ui::Ask::History) => {
                    self.go(Dest::page(Page::History));
                    self.journal.only_agents();
                }
                None => {}
            },
            Page::Extensions => {
                if let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) {
                    self.sheet = match self.extensions.show(ui, ctx, &hub) {
                        Some(extensions_ui::Ask::LinkBox) => Some(Sheet::LinkBox),
                        Some(extensions_ui::Ask::Weather) => Some(Sheet::Weather),
                        Some(extensions_ui::Ask::Somfy) => Some(Sheet::Somfy),
                        Some(extensions_ui::Ask::Linky) => Some(Sheet::Linky),
                        Some(extensions_ui::Ask::Gazpar) => Some(Sheet::Gazpar),
                        None => self.sheet,
                    };
                }
            }
            Page::ThisMac => self.this_mac_page(ui, st),
        }
    }

    /// Une erreur : sa cause, « Réessayer » quand on peut reprendre, « ✕ » pour la fermer. Une
    /// info (« Code supprimé ») reste une ligne. Le détail technique va au journal.
    pub(super) fn show_local_notice(&mut self, ui: &mut egui::Ui, st: &State) {
        let Some(notice) = self.local_notice.clone() else {
            return;
        };
        ui.add_space(8.0);
        match notice {
            Notice::Ok(_) => notice_label(ui, &notice),
            Notice::Err(text) => {
                let (again, close) = widgets::error_notice(ui, &text, self.local_retry.is_some());
                if close {
                    self.local_notice = None;
                    self.local_retry = None;
                } else if again {
                    let retry = self.local_retry.take();
                    self.local_notice = None;
                    if let Some(Retry::Login(on)) = retry {
                        self.set_login(on);
                    } else if let (Some(retry), Some(hub)) =
                        (retry, st.hub.as_ref().map(|h| h.0.clone()))
                    {
                        self.run_retry(retry, &hub);
                    }
                }
            }
        }
    }

    /// Signale un échec : la cause en une phrase (le détail est écrit au journal), et ce que
    /// « Réessayer » refera.
    pub(super) fn fail(&mut self, what: &str, detail: impl std::fmt::Debug, retry: Option<Retry>) {
        log::warn!("{what} : {detail:?}");
        self.local_notice = Some(Notice::Err(format!(
            "{what} : le serveur n'a pas pu enregistrer ce changement."
        )));
        self.local_retry = retry;
    }

    fn run_retry(&mut self, retry: Retry, hub: &Arc<ostal_server::hub::Hub>) {
        match retry {
            Retry::Device(id) => self.retry_device(id, hub),
            Retry::PushEnabled(on) => self.set_push(on, hub),
            Retry::RevokeSubscription(id) => self.revoke_subscription(&id, hub),
            Retry::RevokeReadToken => self.revoke_read(hub),
            Retry::DeleteModeToken => self.delete_mode_token(hub),
            Retry::GenerateModeToken => self.generate_mode_token(hub),
            Retry::Login(on) => self.set_login(on),
            Retry::Mode(mode) => self.set_mode_on(hub, mode),
        }
    }

    pub(super) fn retry_device(&mut self, id: u64, hub: &Arc<ostal_server::hub::Hub>) {
        if let Err(e) = hub.retry(id) {
            self.local_notice = Some(Notice::Err(
                "L'appareil n'a pas répondu à cet essai. Vérifiez son alimentation, puis réessayez."
                    .into(),
            ));
            log::warn!("nouvel essai d'un appareil : {:?}", e.code);
            self.local_retry = Some(Retry::Device(id));
        }
    }

    pub(super) fn set_push(&mut self, on: bool, hub: &Arc<ostal_server::hub::Hub>) {
        if let Err(e) = hub.push().set_enabled(on) {
            self.fail(
                "Le réglage n'a pas été enregistré",
                e,
                Some(Retry::PushEnabled(on)),
            );
        }
    }

    pub(super) fn revoke_subscription(&mut self, id: &str, hub: &Arc<ostal_server::hub::Hub>) {
        if let Err(e) = hub.push().remove(id) {
            self.fail(
                "L'appareil n'a pas été retiré",
                e,
                Some(Retry::RevokeSubscription(id.to_string())),
            );
        }
    }

    pub(super) fn revoke_read(&mut self, hub: &Arc<ostal_server::hub::Hub>) {
        match hub.window_revoke_read_tokens() {
            Ok(()) => {
                self.local_notice = Some(Notice::Ok(
                    "Accès du widget retiré : il ne lit plus rien.".into(),
                ))
            }
            Err(e) if e.code == protocol::wire::ErrorCode::Busy => {
                self.local_notice = Some(Notice::Err(BUSY_NOTICE.into()));
                self.local_retry = Some(Retry::RevokeReadToken);
            }
            Err(e) => self.fail(
                "L'accès du widget n'a pas été retiré",
                e.code,
                Some(Retry::RevokeReadToken),
            ),
        }
    }

    pub(super) fn delete_mode_token(&mut self, hub: &Arc<ostal_server::hub::Hub>) {
        match hub.window_revoke_mode_token() {
            Ok(()) => {
                self.local_notice = Some(Notice::Ok(
                    "Code secret supprimé : Raccourcis ne peut plus changer le mode.".into(),
                ))
            }
            Err(e) if e.code == protocol::wire::ErrorCode::Busy => {
                self.local_notice = Some(Notice::Err(BUSY_NOTICE.into()));
                self.local_retry = Some(Retry::DeleteModeToken);
            }
            Err(e) => self.fail(
                "Le code n'a pas été supprimé",
                e.code,
                Some(Retry::DeleteModeToken),
            ),
        }
    }

    // ---- feuilles ------------------------------------------------------------------------------

    /// La feuille posée sur la page, s'il y en a une.
    pub(super) fn show_sheet(&mut self, ctx: &egui::Context, st: &State) {
        let Some(sheet) = self.sheet else {
            return;
        };
        // Une feuille de page qui a besoin du serveur ne s'ouvre pas sans lui.
        // Le code secret n'a plus besoin du serveur : sa feuille reste.
        if sheet != Sheet::SecretCode && !Self::reachable(sheet.page(), st) {
            self.sheet = None;
            // La saisie part avec la feuille, et on le dit.
            self.cameras.reset();
            self.descriptions.reset();
            self.accounts.reset();
            self.presence.reset();
            self.extensions.reset();
            self.agents.reset();
            self.local_notice = Some(Notice::Err(
                "Le serveur s'est arrêté : la saisie en cours est abandonnée.".into(),
            ));
            self.local_retry = None;
            return;
        }
        let hub = st.hub.as_ref().map(|h| h.0.clone());
        let auth = st.auth.as_ref().map(|a| a.0.clone());
        let closed = match (sheet, hub, auth) {
            (Sheet::AddDevice, ..) => {
                sheet::show(
                    ctx,
                    sheet::Sheet {
                        cancel: Some("Fermer"),
                        ..sheet::Sheet::new("Ajouter un appareil")
                    },
                    add_device_steps,
                ) != sheet::Event::Open
            }
            (Sheet::AddCamera, Some(hub), _) => self.cameras.add_sheet(ctx, &hub),
            (Sheet::ApiKey, Some(hub), _) => self.descriptions.key_sheet(ctx, &hub),
            (Sheet::EnableRemote, ..) => self.remote_sheet(ctx, st),
            (Sheet::Relays, ..) => self.relays_sheet(ctx, st),
            (Sheet::SecretCode, ..) => self.code_sheet(ctx),
            (Sheet::AddAccount, ..) => self.accounts.add_sheet(ctx, &st.data_dir),
            (Sheet::LinkBox, Some(hub), _) => self.presence.link_sheet(ctx, &hub),
            (Sheet::Weather, Some(hub), _) => self.extensions.weather_sheet(ctx, &hub),
            (Sheet::Somfy, Some(hub), _) => self.extensions.somfy_sheet(ctx, &hub),
            (Sheet::Linky, Some(hub), _) => self.extensions.linky_sheet(ctx, &hub),
            (Sheet::Gazpar, Some(hub), _) => self.extensions.gazpar_sheet(ctx, &hub),
            (Sheet::Protected, hub, Some(auth)) => {
                self.agents
                    .lists_sheet(ctx, &st.data_dir, &auth, hub.as_ref())
            }
            (Sheet::NewAgent, hub, Some(auth)) => {
                // L'adresse vient de ce que l'app sait déjà (Tailscale lu en local) : aucune
                // connexion n'est ouverte pour la proposer.
                let remote = match &self.web {
                    tailscale::WebAccess::On { dns } => Some(dns.clone()),
                    _ => None,
                };
                self.agents.create_sheet(
                    ctx,
                    &st.data_dir,
                    &auth,
                    hub.as_ref(),
                    remote.as_deref(),
                    st.url.as_deref(),
                )
            }
            (Sheet::DemoAccess, ..) => self.demo_access_sheet(ctx, st) != sheet::Event::Open,
            _ => true,
        };
        // Une feuille qui en ouvre une autre (ou change de page) n'est pas refermée ici.
        if closed && self.sheet == Some(sheet) {
            self.sheet = None;
        }
    }

    fn demo_access_sheet(&mut self, ctx: &egui::Context, st: &State) -> sheet::Event {
        sheet::show(
            ctx,
            sheet::Sheet {
                cancel: Some("Fermer"),
                ..sheet::Sheet::new("Accès à la démonstration")
            },
            |ui| {
                ui.label("Rien de votre maison n'est lu ni modifié, et rien n'est gardé : tout disparaît quand vous quittez la démonstration.");
                ui.add_space(8.0);
                if let Some(url) = &st.url {
                    ui.label("Adresse");
                    self.copy_field(ui, "demo-url", url);
                }
                ui.label("Compte : demo");
                // Le mot de passe n'est pas écrit : il se copie.
                if let Some(password) = &st.demo_password {
                    ui.horizontal(|ui| {
                        ui.label("Mot de passe : copiez-le");
                        self.copy_button(ui, "demo-password", password);
                    });
                }
                if let Some(url) = &st.url {
                    if ui.button("Ouvrir dans le navigateur").clicked() {
                        system::open_url(url);
                    }
                }
            },
        )
    }

    // ---- appareils -----------------------------------------------------------------------------

    fn devices_page(&mut self, ui: &mut egui::Ui, st: &State) {
        let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) else {
            return;
        };
        let health = &st.health;
        let down = health.unreachable_details.len();
        let sentence = match health.total {
            0 => "Aucun appareil pour l'instant.".to_string(),
            n if health.online == n => format!("{n} appareils, tous répondent."),
            n => format!("{} appareils sur {n} répondent.", health.online),
        };
        if widgets::page_header(
            ui,
            "Appareils",
            Some(&sentence),
            Some("Ajouter un appareil…"),
        ) {
            self.sheet = Some(Sheet::AddDevice);
        }
        if down > 0 {
            let mut retry = None;
            let mut retry_all = false;
            let tried = self.tried;
            let together = protocol::status::dropped_together(down, health.total);
            let title = if together {
                "Le réseau de la maison ne répond plus"
            } else {
                "Ne répondent plus en ce moment"
            };
            widgets::section(ui, title, |ui| {
                let now = ostal_server::events::now_unix();
                for d in &health.unreachable_details {
                    let since = d.last_seen.map_or_else(
                        || "Ne répond plus.".to_string(),
                        |at| {
                            format!(
                                "Ne répond plus depuis {}.",
                                ostal_server_app::todo::duration(now - at)
                            )
                        },
                    );
                    let since = match tried
                        .filter(|(id, _)| *id == d.id)
                        .and_then(|(_, at)| ostal_server_app::status::clock(at))
                    {
                        Some(at) => format!("{since} Essai demandé à {at}."),
                        None => since,
                    };
                    if widgets::value_row(ui, &d.name, &since, Some("Réessayer")) {
                        retry = Some(d.id);
                    }
                }
                if together {
                    retry_all = ui.button("Tout réessayer").clicked();
                }
                widgets::hint(ui, protocol::status::unreachable_advice(down, health.total));
                if !together {
                    widgets::hint(
                        ui,
                        "Un capteur sur pile se réveille par un appui sur son bouton.",
                    );
                }
            });
            if let Some(id) = retry {
                self.tried = Some((id, ostal_server::events::now_unix()));
                self.retry_device(id, &hub);
            }
            if retry_all {
                for d in &health.unreachable_details {
                    self.retry_device(d.id, &hub);
                }
            }
        }
        // Par pièce, sur une colonne : le nom prend toute la largeur, seuls les problèmes
        // s'écrivent.
        let any_room = health.listed.iter().any(|d| d.room.is_some());
        let mut start = 0;
        while start < health.listed.len() {
            let room = health.listed[start].room.as_deref();
            let end = health.listed[start..]
                .iter()
                .position(|d| d.room.as_deref() != room)
                .map_or(health.listed.len(), |n| start + n);
            let title = match room {
                Some(room) => room,
                None if any_room => "Sans pièce",
                None => "Vos appareils",
            };
            widgets::section(ui, title, |ui| {
                for d in &health.listed[start..end] {
                    ui.horizontal(|ui| {
                        ui.set_min_height(22.0);
                        ui.add(egui::Label::new(&d.name).wrap());
                        if !d.reachable {
                            let p = theme::palette(ui);
                            widgets::state_icon(ui, ostal_server_app::overview::Level::Warn, 13.0);
                            ui.label(RichText::new("ne répond plus").color(p.text_secondary));
                        }
                    });
                }
            });
            start = end;
        }
        widgets::hint(ui, "Pour piloter vos appareils : l'app Ostal.");
    }

    // ---- caméras -------------------------------------------------------------------------------

    fn cameras_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, st: &State) {
        let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) else {
            return;
        };
        if self.page == Page::Descriptions {
            match self.descriptions.show(ui, &hub) {
                Some(descriptions_ui::Ask::Back) => self.go(Dest::page(Page::Cameras)),
                Some(descriptions_ui::Ask::Key) => self.sheet = Some(Sheet::ApiKey),
                None => {}
            }
            return;
        }
        match self.cameras.show(ui, ctx, &hub) {
            Some(cameras_ui::Ask::Add) => self.sheet = Some(Sheet::AddCamera),
            Some(cameras_ui::Ask::Descriptions) => self.go(Dest::page(Page::Descriptions)),
            None => {}
        }
    }
}
