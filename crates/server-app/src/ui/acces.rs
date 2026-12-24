//! Les pages du groupe ACCÈS : ordinateurs, accès à distance (feuilles « Activer » et « Adresse
//! et relais »), notifications et raccourcis du mode (feuille du code secret).

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, RichText};
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::controller::{Notice, State};
use ostal_server_app::dest::{Dest, Page, Sheet};
use ostal_server_app::overview::Level;
use ostal_server_app::system::{self, HelpPage};
use ostal_server_app::tailscale::WebAccess;
use ostal_theme as theme;

use super::pages::BUSY_NOTICE;
use super::sheet;
use super::widgets::{self, StepState};
use super::{App, Retry};

impl App {
    // ---- ordinateurs ---------------------------------------------------------------------------

    pub(super) fn computers_page(&mut self, ui: &mut egui::Ui, st: &State) {
        widgets::page_header(
            ui,
            "Ordinateurs",
            Some("Les Mac de la maison qui pilotent Ostal avec l'app de bureau."),
            None,
        );
        if self
            .computers
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(2))
        {
            let rows = st.auth.as_ref().map_or_else(Vec::new, |auth| {
                let users = ostal_server_app::accounts::list(&st.data_dir).unwrap_or_default();
                let (now, offset) = ostal_server_app::accounts::clock();
                ostal_server_app::accounts::connection_rows(&auth.0, &users, now, offset)
                    .into_iter()
                    .filter(|r| r.detail.starts_with("App Mac"))
                    .collect::<Vec<_>>()
            });
            self.computers = Some((std::time::Instant::now(), rows));
        }
        let mine = self
            .computers
            .as_ref()
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default();
        if !mine.is_empty() {
            widgets::section(ui, "Déjà connectés", |ui| {
                for row in &mine {
                    let seen =
                        format!("{} · dernier accès {}", row.person, row.seen.to_lowercase());
                    widgets::value_row(ui, &row.name, &seen, None);
                }
            });
        }
        let title = if mine.is_empty() {
            "Connecter un Mac de la maison"
        } else {
            "Connecter un autre Mac"
        };
        widgets::section(ui, title, |ui| {
            self.desktop_steps(ui, st);
            if ui
                .link("Mot de passe oublié ? Il se change dans Comptes.")
                .clicked()
            {
                self.go(Dest::page(Page::Accounts));
            }
        });
    }

    /// Les étapes pour connecter le client de bureau : l'adresse, le code de vérification, le
    /// compte. (Aussi sur l'écran de fin de la première installation.)
    pub(super) fn desktop_steps(&mut self, ui: &mut egui::Ui, st: &State) {
        widgets::step(ui, 1, StepState::Todo, |ui| {
            ui.label("Installez et ouvrez l'app Ostal sur votre Mac, branché sur le même réseau que ce Mac.");
        });
        widgets::step(ui, 2, StepState::Todo, |ui| {
            ui.label("Elle trouve ce Mac toute seule sur le réseau de la maison : choisissez-le dans la liste.");
            ui.label("Si elle ne le trouve pas, tapez cette adresse dans « Adresse du serveur » :");
            if let Some(url) = &st.url {
                self.copy_field(ui, "url", url);
            }
        });
        widgets::step(ui, 3, StepState::Todo, |ui| {
            ui.label("Entrez l'identifiant et le mot de passe du compte créé sur ce Mac, puis « Se connecter ».");
        });
        widgets::step(ui, 4, StepState::Todo, |ui| {
            ui.label("Elle affiche un code de vérification. Approuvez seulement s'il est identique à celui-ci : c'est la preuve que vous parlez bien à ce Mac.");
            if let Some(fingerprint) = &st.fingerprint {
                self.copy_field(ui, "fingerprint", fingerprint);
            }
        });
    }

    // ---- accès à distance ----------------------------------------------------------------------

    /// L'adresse de la page, quand l'accès est en place.
    fn web_address(&self) -> Option<(String, bool)> {
        match &self.public {
            Some(public) => Some((format!("{public}/app/"), true)),
            None => self.web.web_url().map(|u| (u, false)),
        }
    }

    pub(super) fn remote_page(&mut self, ui: &mut egui::Ui, st: &State) {
        self.refresh_public(st);
        self.refresh_relays(st);
        let address = self.web_address();
        let (sentence, action) = match &self.web {
            WebAccess::Funnel => ("Ce Mac est ouvert à tout Internet.", None),
            _ if self.public.is_some() => ("Actif, par votre adresse personnalisée.", None),
            WebAccess::On { .. } => ("Actif : l'iPhone joint la maison de partout.", None),
            WebAccess::Checking => ("Vérification de Tailscale…", None),
            WebAccess::NotInstalled => (
                "Pas configuré : Tailscale n'est pas installé.",
                Some("Activer l'accès à distance…"),
            ),
            WebAccess::Off { .. } => (
                "Tailscale est prêt sur ce Mac. Il reste à activer l'accès.",
                Some("Configurer l'accès à distance…"),
            ),
            WebAccess::NeedsAuth { .. } => (
                "Une autorisation reste à donner.",
                Some("Configurer l'accès à distance…"),
            ),
            WebAccess::Disconnected => (
                "Tailscale est déconnecté sur ce Mac.",
                Some("Activer l'accès à distance…"),
            ),
            WebAccess::PortBusy => ("Tailscale publie déjà autre chose.", Some("Voir comment…")),
            WebAccess::Unavailable => ("Tailscale ne répond pas.", Some("Vérifier…")),
        };
        if widgets::page_header(ui, "iPhone et accès à distance", Some(sentence), action) {
            self.sheet = Some(Sheet::EnableRemote);
        }
        if self.web == WebAccess::Funnel {
            widgets::card(ui, |ui| {
                widgets::error_line(ui, "Attention : Tailscale expose ce Mac à tout Internet (fonction « Funnel »). Ostal ne l'active ni ne le coupe jamais : coupez-le dans Tailscale, puis vérifiez.");
                if ui.button("Vérifier de nouveau").clicked() {
                    self.web_stale = true;
                }
            });
        }
        if let Some((url, is_public)) = address {
            let mut off = false;
            widgets::section(ui, "Sur l'iPhone", |ui| {
                ui.label("Ouvrez cette adresse dans Safari, puis entrez l'identifiant et le mot de passe de votre compte :");
                self.copy_field(ui, "web-url", &url);
                ui.horizontal(|ui| {
                    if ui.button("Ouvrir dans le navigateur de ce Mac").clicked() {
                        match (is_public, &self.public) {
                            (true, Some(public)) => system::open_public_url(&url, public),
                            _ => system::open_url(&url),
                        }
                    }
                    if matches!(self.web, WebAccess::On { .. }) {
                        off = ui.button("Désactiver l'accès à distance").clicked();
                    }
                });
                widgets::hint(ui, "Pour l'avoir comme une app : dans Safari, bouton Partager → « Sur l'écran d'accueil ».");
            });
            if off {
                self.toggle_web(st);
            }
        } else {
            widgets::card(ui, |ui| {
                widgets::hint(ui, "Ostal s'ouvre dans Safari sur l'iPhone, à la maison comme ailleurs. Rien n'est ouvert sur Internet : l'iPhone et ce Mac se retrouvent par Tailscale, un réseau privé gratuit pour un usage personnel.");
            });
        }
        let id = ui.make_persistent_id("remote_advanced");
        let public = self.public.clone().unwrap_or_else(|| "Aucune".into());
        let relays = if self.relays.is_empty() {
            "Aucun".to_string()
        } else {
            self.relays.join(", ")
        };
        let mut edit = false;
        egui::CollapsingHeader::new("Avancé : pour un réseau particulier")
            .id_salt(id)
            .show(ui, |ui| {
                widgets::card(ui, |ui| {
                    edit |=
                        widgets::value_row(ui, "Adresse personnalisée", &public, Some("Modifier…"));
                    widgets::hint(ui, "Votre propre nom de domaine, si vous en avez un.");
                    edit |=
                        widgets::value_row(ui, "Relais de confiance", &relays, Some("Modifier…"));
                    widgets::hint(ui, "Un ordinateur qui transmet les connexions à Ostal.");
                });
            });
        if let Some((ok, text)) = self
            .relays_message
            .clone()
            .or_else(|| self.public_message.clone())
        {
            if ok {
                widgets::hint(ui, &text);
            } else {
                widgets::error_line(ui, &text);
            }
        }
        if edit {
            self.public_message = None;
            self.relays_message = None;
            self.sheet = Some(Sheet::Relays);
        }
    }

    /// La feuille « Activer l'accès à distance ». Rend `true` quand elle se ferme.
    pub(super) fn remote_sheet(&mut self, ctx: &egui::Context, st: &State) -> bool {
        self.refresh_public(st);
        let spec = sheet::Sheet {
            cancel: Some("Fermer"),
            ..sheet::Sheet::new("Activer l'accès à distance")
        };
        sheet::show(ctx, spec, |ui| self.remote_steps(ui, st)) != sheet::Event::Open
    }

    /// L'accès à distance par Tailscale, pas à pas : chaque étape dit où on en est.
    fn remote_steps(&mut self, ui: &mut egui::Ui, st: &State) {
        let p = theme::palette(ui);
        ui.label("Ostal s'ouvre dans Safari sur l'iPhone, à la maison comme ailleurs. Rien n'est ouvert sur Internet : l'iPhone et ce Mac se retrouvent par Tailscale, un réseau privé gratuit pour un usage personnel.");
        if let Some(public) = &self.public {
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Une adresse publique est réglée ({public}) : c'est elle qu'il faut ouvrir sur l'iPhone, à l'étape 4. Elle se change dans « Avancé », plus bas.")).color(p.text_secondary));
        }
        ui.add_space(6.0);
        let web = self.web.clone();
        let busy = self.web_job.as_ref().is_some_and(|(toggled, _)| *toggled);
        let installed = !matches!(
            web,
            WebAccess::NotInstalled | WebAccess::Disconnected | WebAccess::Checking
        );
        // Une adresse publique réglée suffit pour la suite (étapes 3 et 4) : le relais est ailleurs.
        let on = matches!(web, WebAccess::On { .. }) || self.public.is_some();
        let mut recheck = false;
        let mut toggle = false;

        // 1. Tailscale sur ce Mac.
        let first = match web {
            WebAccess::Checking => StepState::Todo,
            _ if installed => StepState::Done,
            _ => StepState::Current,
        };
        widgets::step(ui, 1, first, |ui| {
            ui.label(RichText::new("Tailscale sur ce Mac").strong());
            match &web {
                WebAccess::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Vérification…");
                    });
                }
                WebAccess::NotInstalled => {
                    ui.label(format!(
                        "Tailscale n'est pas installé. Installez-le depuis {}, ouvrez-le et connectez-vous (un compte Google ou Apple suffit).",
                        HelpPage::TailscaleDownload.shown()
                    ));
                    ui.horizontal(|ui| {
                        if ui.button("Ouvrir le site de Tailscale").clicked() {
                            system::open_help(HelpPage::TailscaleDownload);
                        }
                        recheck = ui.button("C'est fait, vérifier").clicked();
                    });
                }
                WebAccess::Disconnected => {
                    ui.label("Tailscale est installé, mais déconnecté. Ouvrez Tailscale (son icône est dans la barre de menus) et connectez-vous.");
                    recheck = ui.button("C'est fait, vérifier").clicked();
                }
                WebAccess::Unavailable => {
                    ui.label("Tailscale ne répond pas pour l'instant.");
                    recheck = ui.button("Vérifier de nouveau").clicked();
                }
                _ => {
                    ui.label(RichText::new("Installé et connecté.").color(p.text_secondary));
                }
            }
        });

        // 2. L'accès à distance lui-même.
        let second = match (&web, on) {
            (_, true) => StepState::Done,
            (WebAccess::Off { .. } | WebAccess::NeedsAuth { .. }, _) => StepState::Current,
            _ => StepState::Todo,
        };
        widgets::step(ui, 2, second, |ui| {
            ui.label(RichText::new("Activer l'accès à distance").strong());
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Un instant…");
                });
                return;
            }
            match &web {
                WebAccess::On { .. } => {
                    ui.label(RichText::new("Actif : seuls les appareils connectés à votre compte Tailscale joignent ce Mac.").color(p.text_secondary));
                    toggle = ui.button("Désactiver l'accès à distance").clicked();
                }
                WebAccess::Off { .. } => {
                    ui.label("Un clic suffit. Ce réglage reste en place, même après un redémarrage du Mac.");
                    toggle = theme::primary_button(ui, "Activer l'accès à distance").clicked();
                }
                WebAccess::NeedsAuth { url } => {
                    ui.label("Tailscale demande une autorisation, une seule fois : ouvrez sa page, acceptez (« Enable HTTPS »), puis revenez activer.");
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Ouvrir la page d'autorisation").clicked() {
                            system::open_url(url);
                        }
                        toggle = ui.button("C'est fait, activer").clicked();
                    });
                }
                WebAccess::PortBusy => {
                    ui.colored_label(p.warn, "Tailscale publie déjà autre chose depuis ce Mac (un autre « serve » occupe le port 443). Ostal n'y touche pas : libérez-le dans Tailscale, puis vérifiez.");
                    recheck = ui.button("Vérifier de nouveau").clicked();
                }
                WebAccess::Funnel => {
                    ui.colored_label(p.error, "Attention : Tailscale expose ce Mac à tout Internet (fonction « Funnel »). Ostal ne l'active ni ne le coupe jamais : coupez-le dans Tailscale, puis vérifiez.");
                    recheck = ui.button("Vérifier de nouveau").clicked();
                }
                _ => {
                    ui.label(RichText::new("Après l'étape 1.").color(p.text_secondary));
                }
            }
        });

        // 3 et 4. Côté iPhone.
        let phone = if on {
            StepState::Current
        } else {
            StepState::Todo
        };
        widgets::step(ui, 3, phone, |ui| {
            ui.label(RichText::new("Tailscale sur l'iPhone").strong());
            ui.label("Installez l'app Tailscale depuis l'App Store et connectez-vous avec le même compte que sur ce Mac.");
        });
        widgets::step(ui, 4, phone, |ui| {
            ui.label(RichText::new("Ouvrir Ostal dans Safari").strong());
            let shown = match &self.public {
                Some(public) => Some((format!("{public}/app/"), true)),
                None => self.web.web_url().map(|u| (u, false)),
            };
            match shown {
                Some((url, is_public)) => {
                    ui.label("Sur l'iPhone, ouvrez cette adresse dans Safari, puis entrez l'identifiant et le mot de passe de votre compte :");
                    self.copy_field(ui, "web-url", &url);
                    ui.horizontal(|ui| {
                        if ui.button("Essayer sur ce Mac").clicked() {
                            match (is_public, &self.public) {
                                (true, Some(public)) => system::open_public_url(&url, public),
                                _ => system::open_url(&url),
                            }
                        }
                    });
                    widgets::hint(ui, "Pour l'avoir comme une app : dans Safari, bouton Partager → « Sur l'écran d'accueil ». Astuce : copiez l'adresse ici, elle arrive sur l'iPhone par le presse-papiers universel, ou envoyez-la-vous par message.");
                }
                None => {
                    ui.label(
                        RichText::new(
                            "L'adresse à ouvrir s'affichera ici une fois l'accès activé.",
                        )
                        .color(p.text_secondary),
                    );
                }
            }
        });
        if recheck {
            self.web_stale = true;
        }
        if toggle {
            self.toggle_web(st);
        }
    }

    // ---- adresse personnalisée et relais -------------------------------------------------------

    /// Relit l'adresse publique réglée (`serveur/reseau.json`) si on ne l'a pas déjà lue.
    pub(super) fn refresh_public(&mut self, st: &State) {
        if self.public_loaded {
            return;
        }
        let dir = st.data_dir.join(ostal_server::persistence::SERVER_DIR);
        self.public = ostal_server::security::network::read(&dir)
            .public
            .map(|p| p.origin().to_string());
        self.public_input = self.public.clone().unwrap_or_default();
        self.public_loaded = true;
    }

    /// Enregistre (ou efface, si la case est vide) l'adresse publique. Le serveur qui tourne la
    /// relit tout seul.
    fn save_public(&mut self, st: &State) {
        let result = ostal_server::security::server_dir(&st.data_dir).and_then(|dir| {
            ostal_server::security::network::set_public_address(
                &dir,
                Some(&self.public_input),
                &ostal_server::audit::Who::server_app(),
            )
        });
        match result {
            Ok(Some(address)) => {
                self.public_message =
                    Some((true, format!("Adresse publique enregistrée : {address}")));
            }
            Ok(None) => {
                self.public_message = Some((true, "Adresse publique effacée.".to_string()));
            }
            Err(e) => self.public_message = Some((false, format!("{e:#}"))),
        }
        self.public_loaded = false;
        self.refresh_public(st);
    }

    /// Relit les relais de confiance réglés (`serveur/reseau.json`) si on ne les a pas déjà lus.
    fn refresh_relays(&mut self, st: &State) {
        if self.relays_loaded {
            return;
        }
        let dir = st.data_dir.join(ostal_server::persistence::SERVER_DIR);
        self.relays = ostal_server_app::relays::current(&dir);
        self.relays_input = ostal_server_app::relays::to_input(&self.relays);
        self.relays_loaded = true;
    }

    /// Enregistre la liste tapée (vide : aucun relais). Le serveur qui tourne la relit tout seul.
    fn save_relays(&mut self, st: &State) {
        let result = ostal_server::security::server_dir(&st.data_dir)
            .and_then(|dir| ostal_server_app::relays::save(&dir, &self.relays_input));
        self.relays_message = Some(match result {
            Ok(list) => (true, ostal_server_app::relays::saved_message(&list)),
            Err(e) => (false, format!("{e:#}")),
        });
        self.relays_loaded = false;
        self.refresh_relays(st);
    }

    /// La feuille « Adresse et relais ». Rend `true` quand elle se ferme.
    pub(super) fn relays_sheet(&mut self, ctx: &egui::Context, st: &State) -> bool {
        self.refresh_public(st);
        self.refresh_relays(st);
        let changed_public = self.public_input.trim() != self.public.as_deref().unwrap_or("");
        let changed_relays =
            self.relays_input.trim() != ostal_server_app::relays::to_input(&self.relays);
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            dirty: changed_public || changed_relays,
            ..sheet::Sheet::new("Adresse et relais de confiance")
        };
        let public_error = self.public_message.clone().filter(|m| !m.0).map(|m| m.1);
        let relays_error = self.relays_message.clone().filter(|m| !m.0).map(|m| m.1);
        let current = if self.relays.is_empty() {
            "Actuellement : aucun relais.".to_string()
        } else {
            format!("Actuellement : {}", self.relays.join(", "))
        };
        let (public, relays) = (&mut self.public_input, &mut self.relays_input);
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            ui.horizontal_top(|ui| {
                widgets::state_icon(ui, Level::Warn, 14.0);
                ui.add(egui::Label::new(RichText::new("Réglages de sécurité : laissez-les vides si vous hésitez. Un relais mal choisi laisse n'importe qui se faire passer pour un appareil de la maison. Ne faites confiance qu'à une machine que vous contrôlez, jamais à tout un réseau.").color(p.warn)).wrap());
            });
            ui.add_space(8.0);
            widgets::field(
                ui,
                "Adresse personnalisée",
                public,
                false,
                "https://maison.exemple.fr",
                public_error.as_deref(),
            );
            widgets::hint(ui, "Seulement le nom, sans chemin ni numéro de port : celui sous lequel vos appareils joignent Ostal, si vous passez par votre propre nom de domaine.");
            ui.add_space(6.0);
            widgets::field(
                ui,
                "Relais de confiance",
                relays,
                false,
                "192.168.1.10",
                relays_error.as_deref(),
            );
            widgets::hint(
                ui,
                "Une adresse (10.0.0.5) ou plusieurs, séparées par une virgule ou un espace.",
            );
            widgets::hint(ui, &current);
        });
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.public_loaded = false;
                self.relays_loaded = false;
                self.public_message = None;
                self.relays_message = None;
                true
            }
            sheet::Event::Primary => {
                if changed_relays
                    && ostal_server_app::relays::is_wide(&self.relays_input)
                    && !confirm::ask(&Confirmation::TrustNetwork)
                {
                    return false;
                }
                let typed = self.relays_input.clone();
                self.public_message = None;
                self.relays_message = None;
                if changed_public {
                    self.save_public(st);
                }
                if changed_relays {
                    self.relays_input = typed;
                    self.save_relays(st);
                }
                let failed = [&self.public_message, &self.relays_message]
                    .iter()
                    .any(|m| m.as_ref().is_some_and(|m| !m.0));
                !failed
            }
        }
    }

    // ---- notifications -------------------------------------------------------------------------

    pub(super) fn notifications_page(&mut self, ui: &mut egui::Ui, st: &State) {
        let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) else {
            return;
        };
        let push = hub.push();
        let status = push.status();
        let count = match status.subscriptions.len() {
            0 => "Aucun appareil ne reçoit les notifications.".to_string(),
            1 => "1 appareil reçoit les notifications.".to_string(),
            n => format!("{n} appareils reçoivent les notifications."),
        };
        widgets::page_header(ui, "Notifications", Some(&count), None);
        if !matches!(self.web, WebAccess::On { .. }) && self.public.is_none() {
            widgets::card(ui, |ui| {
                ui.label("Hors de la maison, les notifications demandent l'accès à distance.");
                if ui.link("Configurer l'accès à distance…").clicked() {
                    self.go(Dest::page(Page::Remote));
                }
            });
        }
        let mut enabled = status.enabled;
        widgets::card(ui, |ui| {
            if widgets::switch_row(
                ui,
                "Envoyer les notifications",
                "Appareil qui ne répond plus, caméra qui détecte quelqu'un, pile faible, règle « Notifier ».",
                &mut enabled,
            ) {
                self.set_push(enabled, &hub);
            }
        });
        widgets::section(ui, "Appareils abonnés", |ui| {
            if status.subscriptions.is_empty() {
                widgets::hint(ui, "Aucun pour l'instant.");
            }
            for sub in &status.subscriptions {
                let mut value = sub.service.to_string();
                if let Some(error) = &sub.last_error {
                    value.push_str(&format!(" · dernier envoi : {error}"));
                }
                if widgets::value_row(ui, &sub.label, &value, Some("Retirer…"))
                    && confirm::ask(&Confirmation::RevokeSubscription {
                        label: sub.label.clone(),
                    })
                {
                    self.revoke_subscription(&sub.id, &hub);
                }
            }
            widgets::hint(ui, "Pour abonner un appareil : ouvrez Ostal sur l'iPhone depuis son icône de l'écran d'accueil (iOS 16.4 ou plus), puis Appareils › Notifications. L'abonnement ne se fait pas depuis ce Mac. Les messages passent chiffrés par le service de notifications d'Apple.");
        });
    }

    // ---- raccourcis du mode --------------------------------------------------------------------

    pub(super) fn shortcuts_page(&mut self, ui: &mut egui::Ui, st: &State) {
        let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) else {
            return;
        };
        self.refresh_public(st);
        let remote = matches!(self.web, WebAccess::On { .. }) || self.public.is_some();
        let has = hub.window_has_mode_token();
        let action = (remote && !has).then_some("Créer le code secret…");
        if widgets::page_header(
            ui,
            "Raccourcis du mode",
            Some("Changer le mode de la maison depuis un raccourci iPhone."),
            action,
        ) {
            self.generate_mode_token(&hub);
        }
        widgets::section(ui, "Le plus simple", |ui| {
            ui.label("Chaque personne installe ses raccourcis depuis l'app web, dans Réglages › Widgets et raccourcis. Il n'y a rien à copier ici.");
            widgets::hint(ui, "Le code secret ci-dessous sert aux automatismes faits à la main. Il ne permet que de changer le mode.");
        });
        widgets::section(ui, "Code secret", |ui| {
            if !remote {
                ui.label("Il faut d'abord l'accès à distance.");
                if ui.link("Configurer l'accès à distance…").clicked() {
                    self.go(Dest::page(Page::Remote));
                }
            }
            ui.label(if has {
                "Un code est en service."
            } else {
                "Aucun code."
            });
            widgets::hint(ui, "Le code est montré une seule fois, à sa création.");
            if has {
                ui.horizontal(|ui| {
                    if ui.button("Remplacer le code…").clicked()
                        && confirm::ask(&Confirmation::ReplaceModeCode)
                    {
                        self.generate_mode_token(&hub);
                    }
                    if theme::destructive_button(ui, "Supprimer le code…").clicked()
                        && confirm::ask(&Confirmation::DeleteModeToken)
                    {
                        self.delete_mode_token(&hub);
                    }
                });
            }
        });
        widgets::section(ui, "Widget de l'écran d'accueil", |ui| {
            let read = hub.window_has_read_token();
            let value = if read {
                "En lecture seule, actif."
            } else {
                "Aucun accès."
            };
            if widgets::value_row(
                ui,
                "Accès du widget",
                value,
                read.then_some("Retirer l'accès…"),
            ) && confirm::ask(&Confirmation::RevokeReadToken)
            {
                self.revoke_read(&hub);
            }
        });
        let url = match (&self.public, &self.web) {
            (Some(public), _) => Some(format!("{public}/api/mode")),
            (None, WebAccess::On { dns }) => Some(format!("https://{dns}/api/mode")),
            _ => None,
        };
        egui::CollapsingHeader::new("Configuration à la main (avancé)").show(ui, |ui| {
            widgets::card(ui, |ui| {
                let shown = url
                    .clone()
                    .unwrap_or_else(|| "https://adresse-de-la-maison/api/mode".into());
                egui::Grid::new("shortcut_fields")
                    .num_columns(2)
                    .show(ui, |ui| {
                        theme::detail_row(ui, "Adresse", shown);
                        theme::detail_row(ui, "Méthode", "PUT");
                        theme::detail_row(ui, "En-tête", "Authorization = Bearer, une espace, puis le code secret");
                        theme::detail_row(ui, "Corps (JSON)", "mode = absent (ou present, nuit, vacances)");
                    });
                ui.horizontal(|ui| {
                    if let Some(url) = &url {
                        ui.label("Copier l'adresse :");
                        self.copy_button(ui, "mode-url", url);
                    }
                    if ui.button("Ouvrir le guide illustré").clicked() {
                        system::open_help(HelpPage::ShortcutsGuide);
                    }
                });
                widgets::hint(ui, "Dans Raccourcis : Automatisation → « + » → action « Obtenir le contenu de l'URL ». Choisissez « Exécuter immédiatement », sinon l'iPhone attend votre confirmation à chaque fois.");
            });
        });
    }

    /// La feuille « Votre code secret » : elle ne se ferme que par ses boutons.
    pub(super) fn code_sheet(&mut self, ctx: &egui::Context) -> bool {
        let Some(token) = self.mode_token_shown.clone() else {
            return true;
        };
        let copied = self.code_copied;
        let spec = sheet::Sheet {
            cancel: (!copied).then_some("Fermer sans copier…"),
            primary: Some("J'ai copié le code"),
            // Échap ne ferme pas : le code ne se perd pas d'une touche.
            dirty: true,
            ..sheet::Sheet::new("Votre code secret")
        };
        let mut copy = false;
        let event = sheet::show(ctx, spec, |ui| {
            ui.label(
                "Copiez-le maintenant et gardez-le dans votre trousseau : il ne sera plus affiché.",
            );
            ui.add_space(6.0);
            widgets::value_box(ui, &token);
            copy = ui
                .button(if copied { "Copié" } else { "Copier le code" })
                .clicked();
        });
        if copy && system::copy_to_clipboard(&token).is_ok() {
            self.code_copied = true;
        }
        let close = match event {
            sheet::Event::Open => false,
            // Rien n'a été copié : on demande, Entrée comprise.
            sheet::Event::Primary => copied || confirm::ask(&Confirmation::CloseUncopied),
            sheet::Event::Cancel => confirm::ask(&Confirmation::CloseUncopied),
        };
        if close {
            self.mode_token_shown = None;
        }
        close
    }

    pub(super) fn generate_mode_token(&mut self, hub: &Arc<ostal_server::hub::Hub>) {
        match hub.window_generate_mode_token() {
            Ok(token) => {
                self.mode_token_shown = Some(token);
                self.code_copied = false;
                self.sheet = Some(Sheet::SecretCode);
            }
            Err(e) if e.code == protocol::wire::ErrorCode::Busy => {
                self.local_notice = Some(Notice::Err(BUSY_NOTICE.into()));
                self.local_retry = Some(Retry::GenerateModeToken);
            }
            Err(e) => self.fail(
                "Le code n'a pas été créé",
                e.code,
                Some(Retry::GenerateModeToken),
            ),
        }
    }
}
