//! Le dessin de la page « Agents IA » (interrupteur, résumé des droits, agents, « Retirer tous les
//! agents »), de la feuille « Droits des agents sur vos appareils » et de la feuille « Créer un
//! agent » (formulaire, puis jeton montré une seule fois). La logique est dans
//! `ostal_server_app::agents`.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use ostal_server::hub::Hub;
use ostal_server::net::Auth;
use ostal_server_app::accounts;
use ostal_server_app::agents::{self, Created, NewAgent, Row};
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::controller::Notice;
use ostal_server_app::system;
use ostal_theme as theme;

use crate::ui::{sheet, widgets};

const RELOAD_EVERY: Duration = Duration::from_secs(2);

/// Les deux listes pendant qu'on les choisit.
struct ListsEdit {
    never: BTreeSet<u64>,
    sensitive: BTreeSet<u64>,
    /// Les cases viennent des propositions (d'après les noms), pas d'un choix déjà enregistré.
    from_suggestion: bool,
}

/// Ce que la page demande à la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Lists,
    History,
    Create,
}

/// Le jeton qu'on vient de créer, et ce qui a déjà été copié. Il n'existe que tant que la feuille
/// est ouverte : fermée, la valeur est jetée.
struct Shown {
    created: Created,
    token_copied: bool,
    /// Le texte du dernier bouton « Copier » cliqué (pour dire « Copié »).
    copied: Option<&'static str>,
}

#[derive(Default)]
pub struct AgentsUi {
    owners: Vec<(String, String)>,
    /// Les prises, lampes et volets de la maison : (identifiant, nom).
    devices: Vec<(u64, String)>,
    rows: Vec<Row>,
    enabled: bool,
    never: Vec<u64>,
    sensitive: Vec<u64>,
    /// Une entrée écrite à la main est illisible : tout est bloqué ou « sensible ».
    broken: bool,
    loaded_at: Option<Instant>,
    editing: Option<ListsEdit>,
    /// Le formulaire « Créer un agent », puis le jeton montré une seule fois.
    form: Option<NewAgent>,
    form_error: Option<String>,
    shown: Option<Shown>,
    notice: Option<Notice>,
}

impl AgentsUi {
    /// Un choix de droits est en cours : on ne le jette pas sans prévenir.
    pub fn editing(&self) -> bool {
        self.editing.is_some() || self.form.is_some() || self.shown.is_some()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn reload(&mut self, data_dir: &Path, auth: &Auth, hub: Option<&Arc<Hub>>) {
        self.owners = accounts::list(data_dir)
            .map(|users| users.into_iter().map(|u| (u.id, u.display_name)).collect())
            .unwrap_or_default();
        self.devices = hub.map(|h| agents::controllable(h)).unwrap_or_default();
        let now = ostal_server::events::now_unix();
        self.rows = agents::rows(&auth.agents, &self.owners, &self.devices, now);
        self.enabled = auth.agents.enabled();
        (self.never, self.sensitive) = auth.agents.lists();
        self.broken = auth.agents.lists_are_broken();
        self.loaded_at = Some(Instant::now());
    }

    fn refresh(
        &mut self,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: &Auth,
        hub: Option<&Arc<Hub>>,
    ) {
        if self.loaded_at.is_none_or(|at| at.elapsed() > RELOAD_EVERY) {
            self.reload(data_dir, auth, hub);
        }
        ctx.request_repaint_after(RELOAD_EVERY);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: Option<&Arc<Auth>>,
        hub: Option<&Arc<Hub>>,
    ) -> Option<Ask> {
        let auth = auth?;
        self.refresh(ctx, data_dir, auth, hub);
        let mut ask = None;
        let status = if self.enabled {
            "Les agents IA ont accès à la maison, dans les droits ci-dessous."
        } else {
            "Les agents IA n'ont pas accès à la maison."
        };
        if widgets::page_header(ui, "Agents IA", Some(status), Some("Créer un agent")) {
            ask = Some(Ask::Create);
        }
        let mut on = self.enabled;
        widgets::card(ui, |ui| {
            if widgets::switch_row(
                ui,
                "Accès des agents",
                agents::switch_text(self.enabled),
                &mut on,
            ) && (!on || confirm::ask(&Confirmation::EnableAgents))
            {
                self.notice = match agents::set_switch(data_dir, on, Some(&auth.confirmations)) {
                    Ok(_) => None,
                    Err(e) => Some(Notice::Err(e)),
                };
                self.enabled = auth.agents.enabled();
                self.loaded_at = None;
                // On allume : si les droits n'ont jamais été choisis, on les propose tout de suite.
                if self.enabled && self.never.is_empty() && self.sensitive.is_empty() {
                    ask = Some(Ask::Lists);
                }
            }
        });
        widgets::card(ui, |ui| {
            if self.broken {
                widgets::error_line(ui, "Une des listes a une entrée illisible (écrite à la main). Par prudence, aucune commande d'agent n'est permise et chaque commande demande votre accord. Enregistrez les droits pour réparer.");
            }
            let summary = format!(
                "{} jamais, {} avec votre accord",
                self.never.len(),
                self.sensitive.len()
            );
            if widgets::value_row(
                ui,
                "Droits des agents sur vos appareils",
                &summary,
                Some("Modifier…"),
            ) {
                ask = Some(Ask::Lists);
            }
        });
        let count = self.rows.len();
        self.agents_card(ui, data_dir);
        // Masqué quand il n'y a rien à couper : accès inactif et aucun agent.
        if (self.enabled || count > 0)
            && theme::destructive_button(ui, "Retirer tous les agents…").clicked()
            && confirm::ask(&Confirmation::CutAllAgents { count })
        {
            self.notice = Some(match agents::cut_all(data_dir, Some(&auth.confirmations)) {
                Ok(n) => Notice::Ok(agents::cut_notice(n)),
                Err(e) => Notice::Err(e),
            });
            self.editing = None;
            self.loaded_at = None;
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new("À savoir sur les agents").show(ui, |ui| {
            ui.add(egui::Label::new(agents::PROVIDER_WARNING).wrap());
            ui.add_space(4.0);
            ui.add(egui::Label::new(agents::SAME_MAC_WARNING).wrap());
        });
        if ui.link("Voir ce qu'ont fait les agents").clicked() {
            ask = Some(Ask::History);
        }
        match &self.notice {
            Some(Notice::Ok(t)) => widgets::hint(ui, t),
            Some(Notice::Err(t)) => widgets::error_line(ui, t),
            None => {}
        }
        ask
    }

    fn start_lists_edit(&mut self) {
        let empty = self.never.is_empty() && self.sensitive.is_empty();
        let (never, sensitive) = if empty {
            agents::suggestion(&self.devices)
        } else {
            (self.never.clone(), self.sensitive.clone())
        };
        self.editing = Some(ListsEdit {
            never: never.into_iter().collect(),
            sensitive: sensitive.into_iter().collect(),
            from_suggestion: empty,
        });
    }

    /// La feuille des droits : pour chaque appareil, sans demander, avec votre accord ou jamais.
    /// Rend `true` quand elle se ferme.
    pub fn lists_sheet(
        &mut self,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: &Arc<Auth>,
        hub: Option<&Arc<Hub>>,
    ) -> bool {
        self.refresh(ctx, data_dir, auth, hub);
        if self.editing.is_none() {
            self.start_lists_edit();
        }
        let Some(edit) = &mut self.editing else {
            return true;
        };
        let devices = &self.devices;
        let error = match &self.notice {
            Some(Notice::Err(e)) => Some(e.clone()),
            _ => None,
        };
        let mut ids: Vec<u64> = devices.iter().map(|(id, _)| *id).collect();
        // Un appareil retiré qui figure encore dans une liste reste visible, pour pouvoir l'ôter.
        for id in edit.never.iter().chain(edit.sensitive.iter()) {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        let spec = sheet::Sheet {
            primary: Some("Enregistrer"),
            dirty: edit.never != self.never.iter().copied().collect()
                || edit.sensitive != self.sensitive.iter().copied().collect(),
            ..sheet::Sheet::new("Droits des agents sur vos appareils")
        };
        let event = sheet::show(ctx, spec, |ui| {
            widgets::hint(ui, "Jamais : aucun agent ne le commande (congélateur, box, prise du Mac du serveur). Avec votre accord : chaque commande attend votre accord dans l'app (porte de garage, baie vitrée).");
            if edit.from_suggestion {
                widgets::hint(ui, "Propositions d'après le nom de vos appareils : vérifiez, corrigez, puis Enregistrer. Rien n'est écrit avant.");
            }
            if ids.is_empty() {
                widgets::hint(ui, "Aucune prise, lampe ou volet à classer pour l'instant.");
            }
            for id in &ids {
                let name = devices
                    .iter()
                    .find(|(i, _)| i == id)
                    .map_or_else(|| format!("appareil retiré ({id})"), |(_, n)| n.clone());
                // Le nom au-dessus, le choix sur toute la largeur : les trois mots tiennent à la
                // taille de texte d'Ostal Server, quel que soit le nom de l'appareil.
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                    let selected = if edit.never.contains(id) {
                        2
                    } else if edit.sensitive.contains(id) {
                        1
                    } else {
                        0
                    };
                    if let Some(i) = widgets::segmented(
                        ui,
                        &["Sans demander", "Avec votre accord", "Jamais"],
                        selected,
                    ) {
                        edit.never.remove(id);
                        edit.sensitive.remove(id);
                        match i {
                            1 => {
                                edit.sensitive.insert(*id);
                            }
                            2 => {
                                edit.never.insert(*id);
                            }
                            _ => {}
                        }
                    }
                    ui.add_space(4.0);
                });
            }
            if ui.link("Cocher les propositions").clicked() {
                let (never, sensitive) = agents::suggestion(devices);
                edit.never = never.into_iter().collect();
                edit.sensitive = sensitive.into_iter().collect();
                edit.from_suggestion = true;
            }
            if let Some(e) = &error {
                widgets::error_line(ui, e);
            }
        });
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.editing = None;
                true
            }
            sheet::Event::Primary => {
                let never: Vec<u64> = edit.never.iter().copied().collect();
                let sensitive: Vec<u64> = edit.sensitive.iter().copied().collect();
                match agents::save_lists(data_dir, &never, &sensitive) {
                    Ok(_) => {
                        self.notice = Some(Notice::Ok("Droits enregistrés.".into()));
                        self.editing = None;
                        self.loaded_at = None;
                        true
                    }
                    Err(e) => {
                        self.notice = Some(Notice::Err(e));
                        false
                    }
                }
            }
        }
    }

    /// Ouvre le formulaire : un formulaire neuf, le compte choisi s'il n'y en a qu'un.
    pub fn start_create(&mut self, data_dir: &Path) {
        let users = accounts::list(data_dir).unwrap_or_default();
        self.form = Some(NewAgent::new(&agents::active_owners(&users)));
        self.form_error = None;
        self.shown = None;
    }

    /// Ferme la feuille : le formulaire et le jeton sont oubliés.
    fn forget_create(&mut self) {
        self.form = None;
        self.form_error = None;
        self.shown = None;
        self.loaded_at = None;
    }

    /// La feuille « Créer un agent ». `remote_dns` : le nom de l'accès à distance quand il est
    /// actif ; `local_url` : l'adresse du serveur. Rien ici n'ouvre de connexion. Rend `true`
    /// quand elle se ferme.
    pub fn create_sheet(
        &mut self,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: &Arc<Auth>,
        hub: Option<&Arc<Hub>>,
        remote_dns: Option<&str>,
        local_url: Option<&str>,
    ) -> bool {
        self.refresh(ctx, data_dir, auth, hub);
        if self.form.is_none() && self.shown.is_none() {
            self.start_create(data_dir);
        }
        if self.shown.is_some() {
            return self.token_sheet(ctx, data_dir, auth, remote_dns, local_url);
        }
        let users = accounts::list(data_dir).unwrap_or_default();
        let active = agents::active_owners(&users);
        let (choices, hidden) = agents::device_choices(&self.devices, &self.never, &self.sensitive);
        let enabled = self.enabled;
        let unclassified =
            self.never.is_empty() && self.sensitive.is_empty() && !self.devices.is_empty();
        let error = self.form_error.clone();
        let mut turn_on = false;
        let Some(form) = &mut self.form else {
            return true;
        };
        let spec = sheet::Sheet {
            primary: Some("Créer l'agent"),
            enabled: form.ready(),
            dirty: !form.label.is_empty(),
            ..sheet::Sheet::new("Créer un agent")
        };
        let event = sheet::show(ctx, spec, |ui| {
            create_form(
                ui,
                form,
                &active,
                &choices,
                hidden,
                unclassified,
                enabled,
                error.as_deref(),
                &mut turn_on,
            );
        });
        if turn_on && confirm::ask(&Confirmation::EnableAgents) {
            self.notice = match agents::set_switch(data_dir, true, Some(&auth.confirmations)) {
                Ok(_) => None,
                Err(e) => Some(Notice::Err(e)),
            };
            self.enabled = auth.agents.enabled();
            self.loaded_at = None;
        }
        match event {
            sheet::Event::Open => false,
            sheet::Event::Cancel => {
                self.forget_create();
                true
            }
            sheet::Event::Primary => {
                let (Some(hub), Some(form)) = (hub, self.form.clone()) else {
                    self.form_error = Some("Le serveur ne tourne pas.".into());
                    return false;
                };
                let commandable =
                    ostal_server::agent_create::commandable_ids(&hub.current_snapshot());
                match agents::create_with(
                    data_dir,
                    &form,
                    &active,
                    hub.rights(),
                    &commandable,
                    &auth.agents,
                ) {
                    Ok(created) => {
                        self.form = None;
                        self.form_error = None;
                        self.loaded_at = None;
                        self.shown = Some(Shown {
                            created,
                            token_copied: false,
                            copied: None,
                        });
                    }
                    Err(e) => self.form_error = Some(e),
                }
                false
            }
        }
    }

    /// Le jeton, une seule fois, et les lignes pour brancher Claude Code ou Cursor. Elle ne se
    /// ferme que par ses boutons ; fermée, le jeton est oublié.
    fn token_sheet(
        &mut self,
        ctx: &egui::Context,
        data_dir: &Path,
        auth: &Arc<Auth>,
        remote_dns: Option<&str>,
        local_url: Option<&str>,
    ) -> bool {
        let Some(shown) = &mut self.shown else {
            return true;
        };
        let enabled = auth.agents.enabled();
        let address = agents::address(remote_dns, local_url);
        let lines = agents::snippets(&address.origin);
        let copied = shown.token_copied;
        let spec = sheet::Sheet {
            cancel: (!copied).then_some("Fermer sans copier…"),
            primary: Some("J'ai copié le jeton"),
            // Échap ne ferme pas : le jeton ne se perd pas d'une touche.
            dirty: true,
            ..sheet::Sheet::new("Votre agent est créé")
        };
        let mut copy: Option<(&'static str, String)> = None;
        let mut turn_on = false;
        let event = sheet::show(ctx, spec, |ui| {
            let p = theme::palette(ui);
            ui.add(
                egui::Label::new(format!(
                    "« {} » appartient à {}. Copiez le jeton maintenant : il ne sera plus affiché.",
                    shown.created.label, shown.created.owner
                ))
                .wrap(),
            );
            if !enabled {
                ui.add_space(4.0);
                widgets::error_line(ui, agents::SWITCH_OFF_ON_CREATE);
                if ui.link("Activer l'accès des agents…").clicked() {
                    turn_on = true;
                }
            }
            ui.add_space(6.0);
            widgets::value_box(ui, shown.created.token.expose());
            let label = if shown.copied == Some("token") {
                "Copié"
            } else {
                "Copier le jeton"
            };
            if ui.button(label).clicked() {
                copy = Some(("token", shown.created.token.expose().to_string()));
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Brancher l'outil").strong());
            ui.add(
                egui::Label::new(RichText::new(&address.note).small().color(p.text_secondary))
                    .wrap(),
            );
            widgets::value_box(ui, &format!("{}/mcp", address.origin));
            widgets::hint(ui, "Ces lignes ne contiennent pas le jeton : rangez-le dans le Trousseau du Mac de l'agent avec la première, puis l'outil le lit dans une variable.");
            for (key, title, text) in [
                (
                    "keychain",
                    "Copier : Trousseau et variable",
                    &lines.keychain,
                ),
                (
                    "claude",
                    "Copier : Claude Code (.mcp.json)",
                    &lines.claude_code,
                ),
                (
                    "cursor",
                    "Copier : Cursor (.cursor/mcp.json)",
                    &lines.cursor,
                ),
            ] {
                let label = if shown.copied == Some(key) {
                    "Copié"
                } else {
                    title
                };
                if ui.button(label).clicked() {
                    copy = Some((key, text.clone()));
                }
            }
            ui.add_space(6.0);
            widgets::hint(ui, agents::SAME_MAC_WARNING);
        });
        if turn_on && confirm::ask(&Confirmation::EnableAgents) {
            self.notice = match agents::set_switch(data_dir, true, Some(&auth.confirmations)) {
                Ok(_) => None,
                Err(e) => Some(Notice::Err(e)),
            };
            self.loaded_at = None;
        }
        if let (Some((key, text)), Some(shown)) = (copy, &mut self.shown) {
            if system::copy_to_clipboard(&text).is_ok() {
                shown.copied = Some(key);
                shown.token_copied |= key == "token";
            }
        }
        let close = match event {
            sheet::Event::Open => false,
            // Rien n'a été copié : on demande, Entrée comprise.
            sheet::Event::Primary => copied || confirm::ask(&Confirmation::CloseUncopiedAgent),
            sheet::Event::Cancel => confirm::ask(&Confirmation::CloseUncopiedAgent),
        };
        if close {
            self.forget_create();
        }
        close
    }

    fn agents_card(&mut self, ui: &mut egui::Ui, data_dir: &Path) {
        let p = theme::palette(ui);
        let mut revoke: Option<(String, String)> = None;
        widgets::section(ui, "Tous les agents", |ui| {
            if self.rows.is_empty() {
                ui.add(egui::Label::new(agents::EMPTY_PAGE).wrap());
                return;
            }
            for (i, row) in self.rows.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&row.label).strong());
                            if row.expired {
                                theme::state_word(ui, theme::StateWord::Neutral, "expiré");
                            }
                        });
                        ui.label(
                            RichText::new(format!("{} · {}", row.owner, row.rights))
                                .small()
                                .color(p.text_secondary),
                        );
                        if !row.devices.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&row.devices).small().color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                        ui.label(
                            RichText::new(format!("{} · {}", row.last_use, row.expires))
                                .small()
                                .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::secondary_button(ui, "Retirer l'accès").clicked() {
                            revoke = Some((row.id.clone(), row.label.clone()));
                        }
                    });
                });
            }
            ui.add_space(4.0);
            widgets::hint(
                ui,
                "La dernière utilisation et les utilisations du jour comptent depuis le démarrage du serveur.",
            );
        });
        if let Some((id, label)) = revoke {
            if confirm::ask(&Confirmation::RevokeAgent { label }) {
                self.notice = Some(match agents::revoke(data_dir, &id) {
                    Ok(Some(a)) => Notice::Ok(format!("Accès de « {} » retiré.", a.label)),
                    Ok(None) => Notice::Ok("Cet agent n'existe plus.".into()),
                    Err(e) => Notice::Err(e),
                });
                self.loaded_at = None;
            }
        }
    }
}

/// Le formulaire : le compte, le nom, la durée, les droits, les appareils.
#[allow(clippy::too_many_arguments)]
fn create_form(
    ui: &mut egui::Ui,
    form: &mut NewAgent,
    active: &[(String, String)],
    choices: &[agents::DeviceChoice],
    hidden: usize,
    unclassified: bool,
    enabled: bool,
    error: Option<&str>,
    turn_on: &mut bool,
) {
    let p = theme::palette(ui);
    if !enabled {
        widgets::error_line(ui, agents::SWITCH_OFF_ON_CREATE);
        if ui.link("Activer l'accès des agents…").clicked() {
            *turn_on = true;
        }
        ui.add_space(6.0);
    }
    match active {
        [] => widgets::error_line(
            ui,
            "Aucun compte actif : créez ou réactivez un compte d'abord.",
        ),
        [(_, name)] => {
            ui.label(format!("Pour le compte de {name}."));
        }
        many => {
            ui.label("Compte concerné");
            let selected = many
                .iter()
                .find(|(id, _)| *id == form.user_id)
                .map_or("Choisir un compte", |(_, n)| n.as_str());
            egui::ComboBox::from_id_salt("agent-owner")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, name) in many {
                        ui.selectable_value(&mut form.user_id, id.clone(), name);
                    }
                });
        }
    }
    ui.add_space(6.0);
    widgets::field(
        ui,
        "Nom de l'agent",
        &mut form.label,
        false,
        "Claude Code sur le portable",
        None,
    );
    ui.label("Durée de l'accès");
    let labels: Vec<String> = ostal_server::agent_create::DURATIONS
        .iter()
        .map(|d| agents::duration_label(*d))
        .collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let current = ostal_server::agent_create::DURATIONS
        .iter()
        .position(|d| *d == form.days)
        .unwrap_or(2);
    if let Some(i) = widgets::segmented(ui, &refs, current) {
        form.days = ostal_server::agent_create::DURATIONS[i];
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Droits").strong());
    ui.label(
        RichText::new("Lecture des appareils et de la maison : toujours.")
            .small()
            .color(p.text_secondary),
    );
    let mut occupation = form.occupation || form.mode;
    if ui
        .add_enabled(
            !form.mode,
            egui::Checkbox::new(&mut occupation, "Voir qui est à la maison et le mode"),
        )
        .changed()
    {
        form.occupation = occupation;
    }
    ui.label(RichText::new("Le mode « Vacances » dit que la maison est vide : à ne cocher que si l'agent en a besoin.").small().color(p.text_secondary));
    ui.checkbox(
        &mut form.control,
        "Commander des prises, des lampes et des volets",
    );
    if form.control {
        ui.label(
            RichText::new("Seulement ceux que vous cochez, et jamais ceux de la liste « jamais ».")
                .small()
                .color(p.text_secondary),
        );
        if unclassified {
            widgets::error_line(ui, "Classez d'abord vos appareils (page Agents IA, « Droits des agents sur vos appareils ») : sans cela, la création est refusée.");
        }
        if choices.is_empty() {
            widgets::hint(
                ui,
                "Aucune prise, lampe ou volet à permettre pour l'instant.",
            );
        }
        let full =
            form.devices.len() >= ostal_server::security::agent_tokens::MAX_DEVICES_PER_AGENT;
        for c in choices {
            let mut on = form.devices.contains(&c.id);
            let name = if c.sensitive {
                format!("{} (chaque commande attend votre accord)", c.name)
            } else {
                c.name.clone()
            };
            if ui
                .add_enabled(on || !full, egui::Checkbox::new(&mut on, name))
                .changed()
            {
                if on {
                    form.devices.insert(c.id);
                } else {
                    form.devices.remove(&c.id);
                }
            }
        }
        let max = ostal_server::security::agent_tokens::MAX_DEVICES_PER_AGENT;
        widgets::hint(
            ui,
            &format!("{} sur {max} appareils au plus.", form.devices.len()),
        );
        if hidden > 0 {
            widgets::hint(
                ui,
                &format!("{hidden} appareil(s) interdits aux agents ne sont pas proposés."),
            );
        }
    }
    ui.checkbox(&mut form.mode, "Changer le mode de la maison");
    if form.mode {
        ui.label(RichText::new("Chaque changement qui désarme les caméras ou part en Vacances attend votre accord.").small().color(p.text_secondary));
    }
    ui.add_space(6.0);
    widgets::hint(ui, agents::PROVIDER_WARNING);
    if let Some(e) = error {
        widgets::error_line(ui, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dessine le formulaire sans fenêtre (egui sans rendu) : aucun plantage, quel que soit l'état.
    #[test]
    fn the_form_draws_in_every_state_without_a_window() {
        let ctx = egui::Context::default();
        let one = vec![("u1".to_string(), "Hamdi".to_string())];
        let two = vec![
            ("u1".to_string(), "Hamdi".to_string()),
            ("u2".to_string(), "Sam".to_string()),
        ];
        let devices = vec![
            agents::DeviceChoice {
                id: 1,
                name: "Lampe".into(),
                sensitive: false,
            },
            agents::DeviceChoice {
                id: 3,
                name: "Porte de garage".into(),
                sensitive: true,
            },
        ];
        for (active, control, mode, enabled, error) in [
            (&one, false, false, true, None),
            (&two, true, false, false, Some("Refusé.")),
            (&Vec::new(), true, true, true, None),
        ] {
            let mut form = NewAgent::new(active);
            form.control = control;
            form.mode = mode;
            form.devices.insert(1);
            let mut turn_on = false;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                create_form(
                    ui,
                    &mut form,
                    active,
                    &devices,
                    1,
                    control,
                    enabled,
                    error,
                    &mut turn_on,
                );
            });
            out.textures_delta.clear();
            assert!(!turn_on);
        }
    }
}
