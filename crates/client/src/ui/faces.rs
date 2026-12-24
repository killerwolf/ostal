//! Reconnaissance des visages de la maison, côté app de bureau : mêmes écrans et mêmes mots que l'app
//! web (`crates/server/web`, lot 3). **L'interrupteur ne se règle que sur le Mac** (Ostal Server) :
//! l'app le dit, sans le proposer.
//!
//! - la page **Visages** (dans la vue Caméras, à la place de la mosaïque, par le bouton « Visages »
//!   du panneau Événements) : l'état, « Les gens de la maison » (vignettes, « Ce n'est pas X »),
//!   « À nommer » (« C'est… », « Fusionner avec… », « Ne pas me le proposer »), « Ignorés » ;
//! - sur chaque événement : le nom des visages et « Ce n'est pas X » / « C'est… » (le serveur apprend) ;
//! - dans « Mes connexions » : « M'enregistrer pour la reconnaissance » et « Oublier mon visage ».
//!
//! Tout est mis à jour par `faces_changed` (le numéro `Model::faces_epoch` avance). Aucune empreinte
//! ici : des vignettes et des comptes.

use std::collections::HashMap;

use eframe::egui::{self, RichText};
use protocol::wire::{
    DetectionEventView, FaceAssignRequest, FaceConsentRequest, FaceContactRequest,
    FaceContactUpdate, FaceContactView, FaceGroupView, FaceIgnoreRequest, FaceMergeRequest,
};

use super::theme;
use ostal_client::faces as words;
use ostal_client::net::faces::{FacesFeed, State};
use ostal_client::net::http::Request;

/// Un menu ouvert sous un groupe : « C'est… » ou « Fusionner avec… ».
#[derive(Debug, Clone, PartialEq, Eq)]
enum Menu {
    Assign(String),
    Merge(String),
}

/// Une confirmation qui attend : la phrase, et ce qu'elle fera.
#[derive(Debug, Clone)]
enum Confirm {
    /// « Ce n'est pas Anna » sur une vignette (identifiant de signature, nom).
    NotThem {
        signature: String,
        name: String,
    },
    Forget,
    WithdrawConsent,
    /// « Oublier son visage » d'un compte désactivé ou disparu (identifiant, nom, nombre de photos).
    ForgetAccount {
        person: String,
        name: String,
        photos: usize,
    },
    /// « Oublier ce contact » (identifiant, nom, nombre de photos).
    ForgetContact {
        person: String,
        name: String,
        photos: usize,
    },
}

/// Le formulaire « Ajouter un contact sans compte ».
#[derive(Debug, Clone)]
struct ContactForm {
    name: String,
    agreed: bool,
    child: bool,
    house: bool,
}

impl ContactForm {
    fn new() -> Self {
        Self {
            name: String::new(),
            agreed: false,
            child: false,
            house: true,
        }
    }
}

pub struct FacesView {
    feed: Option<FacesFeed>,
    textures: HashMap<String, egui::TextureHandle>,
    /// La page Visages est affichée (dans la vue Caméras).
    pub open: bool,
    /// Un membre ne nomme ni ne corrige les visages : il garde le sien (`account_card`).
    pub locked: bool,
    last_epoch: u64,
    menu: Option<Menu>,
    confirm: Option<Confirm>,
    ignored_open: bool,
    contact_form: Option<ContactForm>,
}

impl FacesView {
    pub fn new() -> Self {
        Self {
            feed: None,
            textures: HashMap::new(),
            open: false,
            locked: false,
            last_epoch: u64::MAX,
            menu: None,
            confirm: None,
            ignored_open: false,
            contact_form: None,
        }
    }

    /// Déconnexion : tout est oublié.
    pub fn clear(&mut self) {
        if let Some(feed) = &self.feed {
            feed.clear();
        }
        self.textures.clear();
        self.menu = None;
        self.confirm = None;
        self.contact_form = None;
        self.open = false;
        self.last_epoch = u64::MAX;
    }

    /// Une fois par image : relit quand le serveur a dit `faces_changed` (ou à la première fois).
    pub fn sync(&mut self, ctx: &egui::Context, epoch: u64) {
        let feed = self.feed.get_or_insert_with(|| {
            let ctx = ctx.clone();
            FacesFeed::new(move || ctx.request_repaint())
        });
        if self.last_epoch != epoch {
            self.last_epoch = epoch;
            feed.refresh();
        }
    }

    fn state(&self) -> State {
        self.feed.as_ref().map(FacesFeed::state).unwrap_or_default()
    }

    /// { compte → nom } pour les titres d'événements.
    pub fn names(&self) -> HashMap<String, String> {
        self.state()
            .groups
            .as_ref()
            .map(words::names_from)
            .unwrap_or_default()
    }

    /// Pour les essais : branche un état tout fait, sans réseau.
    #[cfg(test)]
    pub(super) fn with_state(state: State) -> Self {
        let mut view = Self::new();
        let feed = FacesFeed::new(|| {});
        feed.set_state(state);
        view.feed = Some(feed);
        view.last_epoch = 0;
        view
    }

    /// Pour les essais : ouvre le formulaire d'ajout d'un contact.
    #[cfg(test)]
    pub(super) fn open_contact_form(&mut self) {
        self.contact_form = Some(ContactForm::new());
    }

    /// Pour les essais : le formulaire d'ajout est-il ouvert ?
    #[cfg(test)]
    pub(super) fn contact_form_open(&self) -> bool {
        self.contact_form.is_some()
    }

    /// Les comptes qui ont donné leur accord (identifiant, nom), pour le filtre des règles.
    pub fn people(&self) -> Vec<(String, String)> {
        self.state()
            .groups
            .map(|g| {
                g.consenting
                    .into_iter()
                    .map(|p| (p.person, p.display_name))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Le serveur sait-il reconnaître des visages (sinon rien n'est montré) ?
    pub fn available(&self) -> bool {
        let st = self.state();
        !(st.loaded && st.missing)
    }

    fn send(&self, request: Request) {
        if let Some(feed) = &self.feed {
            feed.send(request);
        }
    }

    fn assign_request(path: String, person: Option<&str>) -> Request {
        Request::json(
            "POST",
            path,
            &FaceAssignRequest {
                person: person.map(str::to_string),
            },
        )
    }

    /// La texture d'une vignette (chargée à la demande depuis l'image en mémoire).
    fn texture(&mut self, ctx: &egui::Context, st: &State, id: &str) -> Option<egui::TextureId> {
        let image = st.thumbs.get(id)?;
        let texture = self.textures.entry(id.to_string()).or_insert_with(|| {
            let color = egui::ColorImage::from_rgb(
                [image.width as usize, image.height as usize],
                &image.rgb,
            );
            ctx.load_texture(format!("visage-{id}"), color, egui::TextureOptions::LINEAR)
        });
        Some(texture.id())
    }

    /// Une vignette ; un bouton si `clickable`. Rend `true` au clic.
    fn thumb(
        &mut self,
        ui: &mut egui::Ui,
        st: &State,
        id: &str,
        size: f32,
        clickable: bool,
        hover: &str,
    ) -> bool {
        let sense = if clickable {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
        match self.texture(ui.ctx(), st, id) {
            Some(texture) => {
                egui::Image::new((texture, egui::vec2(size, size)))
                    .corner_radius(6)
                    .paint_at(ui, rect);
            }
            None => {
                ui.painter()
                    .rect_filled(rect, 6.0, theme::palette(ui).surface_alt);
            }
        }
        if clickable {
            response.on_hover_text(hover).clicked()
        } else {
            false
        }
    }

    // -----------------------------------------------------------------------
    // La page
    // -----------------------------------------------------------------------

    /// La page Visages : état, gens de la maison, groupes à nommer, ignorés.
    pub fn page(
        &mut self,
        ui: &mut egui::Ui,
        now: f64,
        utc_offset_s: i64,
        camera_name: &dyn Fn(&str) -> Option<String>,
    ) {
        let st = self.state();
        let p = *theme::palette(ui);
        ui.horizontal(|ui| {
            ui.heading("Visages");
            if ui.small_button("Fermer").clicked() {
                self.open = false;
            }
            if ui.small_button("Actualiser").clicked() {
                if let Some(feed) = &self.feed {
                    feed.refresh();
                }
            }
        });
        if !st.loaded {
            ui.label("Chargement…");
            return;
        }
        if st.missing {
            ui.label(
                "Ce serveur ne gère pas encore la reconnaissance des visages : mettez-le à jour.",
            );
            return;
        }
        if let Some(error) = &st.error {
            ui.colored_label(p.error, error);
        }
        let (Some(status), Some(groups)) = (&st.status, &st.groups) else {
            return;
        };
        ui.label(RichText::new(words::status_note(status)).color(p.text_secondary));
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("faces-page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.people_card(ui, &st, groups);
                ui.add_space(12.0);
                self.groups_card(ui, &st, groups, now, utc_offset_s, camera_name);
            });
        self.confirm_bar(ui);
    }

    fn people_card(
        &mut self,
        ui: &mut egui::Ui,
        st: &State,
        groups: &protocol::wire::FaceGroupsResponse,
    ) {
        let p = *theme::palette(ui);
        theme::card_frame(ui)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Les gens de la maison")
                        .size(theme::tokens().font.size.heading)
                        .strong(),
                );
                let mut people: Vec<&protocol::wire::FacePersonView> =
                    groups.consenting.iter().collect();
                people.sort_by_key(|x| x.display_name.to_lowercase());
                if people.is_empty() {
                    ui.label(
                        RichText::new(
                            "Personne n'a encore donné son accord. Chacun le fait dans Mes connexions.",
                        )
                        .color(p.text_secondary),
                    );
                }
                for person in people {
                    let own = groups
                        .people
                        .iter()
                        .find(|x| x.person == person.person)
                        .unwrap_or(person);
                    let contact = groups.contacts.iter().find(|c| c.person == person.person);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&person.display_name).strong());
                        if contact.is_some() {
                            ui.label(
                                RichText::new(words::CONTACT_TAG)
                                    .small()
                                    .color(p.text_secondary),
                            );
                        }
                        ui.label(
                            RichText::new(words::photos_text(own.count)).color(p.text_secondary),
                        );
                    });
                    if own.thumbs.is_empty() {
                        ui.label(
                            RichText::new("Aucune photo pour l'instant : nommez un groupe ci-dessous.")
                                .small()
                                .color(p.text_secondary),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            for id in &own.thumbs {
                                let hover = format!(
                                    "Ce n'est pas {} : retirer cette photo",
                                    person.display_name
                                );
                                if self.thumb(ui, st, id, 44.0, true, &hover) {
                                    self.confirm = Some(Confirm::NotThem {
                                        signature: id.clone(),
                                        name: person.display_name.clone(),
                                    });
                                }
                            }
                        });
                        ui.label(
                            RichText::new("Touchez une photo qui n'est pas la bonne.")
                                .small()
                                .color(p.text_secondary),
                        );
                    }
                    if let Some(contact) = contact {
                        self.contact_controls(ui, st, contact);
                    }
                }
                ui.add_space(8.0);
                self.contact_adder(ui, st);
                if !groups.disabled.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Comptes désactivés").strong());
                    ui.label(
                        RichText::new(
                            "Ces comptes ne sont plus reconnus (ni comptés parmi les gens de la maison). Leur personne ne peut plus se connecter : vous pouvez oublier son visage à sa place.",
                        )
                        .small()
                        .color(p.text_secondary),
                    );
                    for account in &groups.disabled {
                        ui.horizontal(|ui| {
                            ui.label(&account.display_name);
                            ui.label(
                                RichText::new(words::photos_text(account.count))
                                    .small()
                                    .color(p.text_secondary),
                            );
                            if ui
                                .add_enabled(!st.busy, egui::Button::new("Oublier son visage"))
                                .clicked()
                            {
                                self.confirm = Some(Confirm::ForgetAccount {
                                    person: account.person.clone(),
                                    name: account.display_name.clone(),
                                    photos: account.count,
                                });
                            }
                        });
                    }
                }
            });
    }

    /// Sous un contact sans compte : qui a attesté son accord, la case « gens de la maison », l'oubli.
    fn contact_controls(&mut self, ui: &mut egui::Ui, st: &State, contact: &FaceContactView) {
        let p = *theme::palette(ui);
        ui.label(
            RichText::new(words::contact_line(contact))
                .small()
                .color(p.text_secondary),
        );
        let mut house = contact.counts_as_house;
        ui.add_enabled_ui(!st.busy, |ui| {
            ui.horizontal(|ui| {
                if theme::toggle_switch(ui, &mut house, words::CONTACT_HOUSE).changed() {
                    self.send(Request::json(
                        "PUT",
                        format!("/api/faces/contacts/{}", contact.person),
                        &FaceContactUpdate {
                            display_name: None,
                            counts_as_house: Some(house),
                        },
                    ));
                }
                ui.label(words::CONTACT_HOUSE);
            });
        });
        ui.label(
            RichText::new(words::CONTACT_HOUSE_NOTE)
                .small()
                .color(p.text_secondary),
        );
        if ui
            .add_enabled(!st.busy, egui::Button::new("Oublier ce contact"))
            .clicked()
        {
            self.confirm = Some(Confirm::ForgetContact {
                person: contact.person.clone(),
                name: contact.display_name.clone(),
                photos: contact.count,
            });
        }
    }

    /// « Ajouter un contact sans compte » : le bouton, puis le formulaire (nom, accord attesté, enfant,
    /// case « gens de la maison »). Le bouton « Ajouter » reste grisé sans nom ni accord.
    fn contact_adder(&mut self, ui: &mut egui::Ui, st: &State) {
        let p = *theme::palette(ui);
        let Some(form) = self.contact_form.as_mut() else {
            if ui
                .add_enabled(
                    !st.busy,
                    egui::Button::new("Ajouter un contact sans compte"),
                )
                .clicked()
            {
                self.contact_form = Some(ContactForm::new());
            }
            return;
        };
        ui.label(RichText::new("Nom (40 caractères au plus)").small());
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .char_limit(words::CONTACT_NAME_MAX)
                .desired_width(f32::INFINITY),
        );
        ui.checkbox(&mut form.agreed, words::CONTACT_AGREED);
        ui.checkbox(&mut form.child, words::CONTACT_CHILD);
        ui.checkbox(&mut form.house, words::CONTACT_HOUSE);
        for line in words::CONTACT_TEXT {
            ui.label(RichText::new(line).small().color(p.text_secondary));
        }
        let ready = words::contact_form_ready(&form.name, form.agreed);
        let body = FaceContactRequest {
            display_name: form.name.trim().to_string(),
            agreed: form.agreed,
            child: form.child,
            counts_as_house: form.house,
        };
        let (mut add, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(ready && !st.busy, |ui| {
                add = theme::primary_button(ui, "Ajouter").clicked();
            });
            cancel = theme::secondary_button(ui, "Annuler").clicked();
        });
        if add && ready {
            self.send(Request::json("POST", "/api/faces/contacts", &body));
            self.contact_form = None;
        } else if cancel {
            self.contact_form = None;
        }
    }

    fn groups_card(
        &mut self,
        ui: &mut egui::Ui,
        st: &State,
        groups: &protocol::wire::FaceGroupsResponse,
        now: f64,
        utc_offset_s: i64,
        camera_name: &dyn Fn(&str) -> Option<String>,
    ) {
        let p = *theme::palette(ui);
        let (pending, ignored) = words::split_groups(&groups.groups);
        theme::card_frame(ui)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("À nommer")
                        .size(theme::tokens().font.size.heading)
                        .strong(),
                );
                if pending.is_empty() {
                    ui.label(RichText::new("Aucun visage à nommer.").color(p.text_secondary));
                }
                for g in &pending {
                    ui.separator();
                    self.group_row(ui, st, groups, &pending, g, now, utc_offset_s, camera_name);
                }
            });
        if ignored.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("{}.", words::ON_THE_MAC))
                    .small()
                    .color(p.text_secondary),
            );
            return;
        }
        ui.add_space(8.0);
        let header = egui::CollapsingHeader::new(format!("Ignorés ({})", ignored.len()))
            .open(Some(self.ignored_open))
            .show(ui, |ui| {
                for g in &ignored {
                    ui.horizontal(|ui| {
                        for id in g.thumbs.iter().take(4) {
                            self.thumb(ui, st, id, 40.0, false, "");
                        }
                    });
                    ui.label(
                        RichText::new(words::group_caption(g, camera_name, now, utc_offset_s))
                            .small()
                            .color(p.text_secondary),
                    );
                    if ui
                        .add_enabled(!st.busy, egui::Button::new("Proposer de nouveau"))
                        .clicked()
                    {
                        self.send(Request::json(
                            "POST",
                            format!("/api/faces/groups/{}/ignore", g.id),
                            &FaceIgnoreRequest { ignored: false },
                        ));
                    }
                    ui.add_space(6.0);
                }
            });
        if header.header_response.clicked() {
            self.ignored_open = !self.ignored_open;
        }
        ui.label(
            RichText::new(format!("{}.", words::ON_THE_MAC))
                .small()
                .color(p.text_secondary),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn group_row(
        &mut self,
        ui: &mut egui::Ui,
        st: &State,
        groups: &protocol::wire::FaceGroupsResponse,
        pending: &[FaceGroupView],
        g: &FaceGroupView,
        now: f64,
        utc_offset_s: i64,
        camera_name: &dyn Fn(&str) -> Option<String>,
    ) {
        let p = *theme::palette(ui);
        ui.horizontal(|ui| {
            for id in g.thumbs.iter().take(4) {
                self.thumb(ui, st, id, 52.0, false, "");
            }
        });
        ui.label(
            RichText::new(words::group_caption(g, camera_name, now, utc_offset_s))
                .color(p.text_secondary),
        );
        ui.horizontal(|ui| {
            let assign_open = self.menu == Some(Menu::Assign(g.id.clone()));
            let merge_open = self.menu == Some(Menu::Merge(g.id.clone()));
            ui.add_enabled_ui(!st.busy, |ui| {
                if theme::primary_button(ui, "C'est…").clicked() {
                    self.menu = (!assign_open).then(|| Menu::Assign(g.id.clone()));
                }
                if theme::secondary_button(ui, "Fusionner avec…").clicked() {
                    self.menu = (!merge_open).then(|| Menu::Merge(g.id.clone()));
                }
                if theme::secondary_button(ui, "Ne pas me le proposer").clicked() {
                    self.send(Request::json(
                        "POST",
                        format!("/api/faces/groups/{}/ignore", g.id),
                        &FaceIgnoreRequest { ignored: true },
                    ));
                }
            });
        });
        match self.menu.clone() {
            Some(Menu::Assign(id)) if id == g.id => {
                let path = format!("/api/faces/groups/{}/assign", g.id);
                if let Some(person) = self.account_menu(ui, groups, st.busy) {
                    self.menu = None;
                    self.send(Self::assign_request(path, Some(&person)));
                }
            }
            Some(Menu::Merge(id)) if id == g.id => {
                let targets = words::merge_targets(pending, &g.id);
                if targets.is_empty() {
                    ui.label(RichText::new("Aucun autre groupe.").color(p.text_secondary));
                }
                for other in targets {
                    ui.horizontal(|ui| {
                        if let Some(first) = other.thumbs.first() {
                            self.thumb(ui, st, first, 32.0, false, "");
                        }
                        let label = words::group_caption(&other, camera_name, now, utc_offset_s);
                        if ui.add_enabled(!st.busy, egui::Button::new(label)).clicked() {
                            self.menu = None;
                            self.send(Request::json(
                                "POST",
                                format!("/api/faces/groups/{}/merge", g.id),
                                &FaceMergeRequest {
                                    b: other.id.clone(),
                                },
                            ));
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// Le menu des comptes : ceux qui ont accepté, puis les autres grisés « pas d'accord donné ».
    fn account_menu(
        &self,
        ui: &mut egui::Ui,
        groups: &protocol::wire::FaceGroupsResponse,
        busy: bool,
    ) -> Option<String> {
        let mut picked = None;
        let entries = words::assign_menu(groups);
        if entries.is_empty() {
            ui.label("Aucun compte.");
        }
        for entry in entries {
            let label = if entry.note.is_empty() {
                entry.label.clone()
            } else {
                format!("{} · {}", entry.label, entry.note)
            };
            if ui
                .add_enabled(entry.enabled && !busy, egui::Button::new(label))
                .clicked()
            {
                picked = Some(entry.person);
            }
        }
        picked
    }

    /// La confirmation sur place (comme « Couper » dans Mes connexions) : [action] rouge, [Annuler].
    fn confirm_bar(&mut self, ui: &mut egui::Ui) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let p = *theme::palette(ui);
        let (question, action) = match &confirm {
            Confirm::NotThem { name, .. } => (
                format!("Ce n'est pas {name} ? Cette photo est retirée de sa fiche et rangée parmi les inconnus."),
                format!("Ce n'est pas {name}"),
            ),
            Confirm::Forget => (
                "Oublier mon visage ? Empreinte et vignettes sont effacées tout de suite, et vos anciens événements repassent à « Personne ». Votre accord reste donné.".to_string(),
                "Oublier mon visage".to_string(),
            ),
            Confirm::WithdrawConsent => (
                "Retirer votre accord ? Votre visage est effacé en même temps : empreinte, vignettes et nom sur les anciens événements.".to_string(),
                "Retirer et effacer".to_string(),
            ),
            Confirm::ForgetAccount { name, photos, .. } => (
                format!(
                    "Oublier le visage de {name} ? {} gardées sur le Mac de la maison sont effacées tout de suite, avec son accord et son nom sur les anciens passages. Cela ne peut pas être annulé.",
                    words::photos_text(*photos)
                ),
                "Oublier son visage".to_string(),
            ),
            Confirm::ForgetContact { name, photos, .. } => (
                format!(
                    "Oublier {name} ? {} gardées sur le Mac de la maison sont effacées tout de suite, avec son nom, et ses anciens passages repassent à « Personne ». Cela ne peut pas être annulé.",
                    words::photos_text(*photos)
                ),
                "Oublier ce contact".to_string(),
            ),
        };
        ui.add_space(8.0);
        ui.colored_label(p.error, question);
        ui.horizontal(|ui| {
            if theme::destructive_button(ui, &action).clicked() {
                match &confirm {
                    Confirm::NotThem { signature, .. } => {
                        self.send(Self::assign_request(
                            format!("/api/faces/{signature}/assign"),
                            None,
                        ));
                    }
                    Confirm::Forget => self.send(Request::new("DELETE", "/api/me/faces")),
                    Confirm::WithdrawConsent => self.send(Request::json(
                        "POST",
                        "/api/me/faces/consent",
                        &FaceConsentRequest { consent: false },
                    )),
                    Confirm::ForgetAccount { person, .. } => self.send(Request::new(
                        "DELETE",
                        format!("/api/faces/accounts/{person}"),
                    )),
                    Confirm::ForgetContact { person, .. } => self.send(Request::new(
                        "DELETE",
                        format!("/api/faces/contacts/{person}"),
                    )),
                }
                self.confirm = None;
            }
            if theme::secondary_button(ui, "Annuler").clicked() {
                self.confirm = None;
            }
        });
    }

    // -----------------------------------------------------------------------
    // Les événements
    // -----------------------------------------------------------------------

    /// Les visages d'un événement, sous son titre : le nom, et « Ce n'est pas X » / « C'est… ».
    pub fn event_faces(&mut self, ui: &mut egui::Ui, ev: &DetectionEventView) {
        if ev.faces.is_empty() {
            return;
        }
        let st = self.state();
        let Some(groups) = st.groups.clone() else {
            return;
        };
        let names = words::names_from(&groups);
        let p = *theme::palette(ui);
        for (slot, face) in ev.faces.iter().enumerate() {
            let (not, pick) = words::correction_labels(face, &names);
            // Deux lignes (le panneau fait 360 px) : le nom, puis les boutons sans retour à la ligne.
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(words::face_name(face, &names))
                        .small()
                        .strong(),
                );
                ui.label(
                    RichText::new(if face.person.is_some() {
                        format!("reconnu à {} %", (face.score * 100.0).round())
                    } else {
                        "pas reconnu".to_string()
                    })
                    .small()
                    .color(p.text_secondary),
                );
            });
            // Un membre ne retire que son propre nom.
            let mine =
                face.person.is_some() && face.person.as_ref() == st.status.as_ref().map(|s| &s.me);
            if self.locked && !mine {
                ui.add_space(2.0);
                continue;
            }
            let path = format!("/api/events/{}/faces/{slot}/assign", ev.id);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!st.busy, |ui| {
                    if let Some(not) = not {
                        let button = egui::Button::new(RichText::new(not).small())
                            .wrap_mode(egui::TextWrapMode::Extend);
                        if ui.add(button).clicked() {
                            self.send(Self::assign_request(path.clone(), None));
                        }
                    }
                    if self.locked {
                        return;
                    }
                    ui.menu_button(RichText::new(pick).small(), |ui| {
                        if let Some(person) = self.account_menu(ui, &groups, st.busy) {
                            ui.close();
                            self.send(Self::assign_request(path.clone(), Some(&person)));
                        }
                    });
                });
            });
            ui.add_space(2.0);
        }
        if let Some(error) = &st.error {
            ui.colored_label(p.error, error);
        }
    }

    // -----------------------------------------------------------------------
    // Mes connexions : l'accord et « Oublier mon visage »
    // -----------------------------------------------------------------------

    pub fn account_card(&mut self, ui: &mut egui::Ui) {
        let st = self.state();
        let (Some(status), true) = (st.status.clone(), self.available()) else {
            return;
        };
        let p = *theme::palette(ui);
        ui.add_space(12.0);
        theme::card_frame(ui)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Reconnaissance des visages")
                        .size(theme::tokens().font.size.heading)
                        .strong(),
                );
                ui.add_space(6.0);
                let mut consent = status.my_consent;
                ui.add_enabled_ui(!st.busy, |ui| {
                    ui.horizontal(|ui| {
                        if theme::toggle_switch(
                            ui,
                            &mut consent,
                            "M'enregistrer pour la reconnaissance",
                        )
                        .changed()
                        {
                            if !consent && status.my_signatures > 0 {
                                self.confirm = Some(Confirm::WithdrawConsent);
                            } else {
                                self.send(Request::json(
                                    "POST",
                                    "/api/me/faces/consent",
                                    &FaceConsentRequest { consent },
                                ));
                            }
                        }
                        ui.label("M'enregistrer pour la reconnaissance");
                    });
                });
                if status.my_consent || status.my_signatures > 0 {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!st.busy, egui::Button::new("Oublier mon visage"))
                            .clicked()
                        {
                            self.confirm = Some(Confirm::Forget);
                        }
                        ui.label(
                            RichText::new(words::photos_text(status.my_signatures))
                                .small()
                                .color(p.text_secondary),
                        );
                    });
                }
                self.confirm_bar(ui);
                for line in words::CONSENT_TEXT {
                    ui.add_space(4.0);
                    ui.label(RichText::new(line).small().color(p.text_secondary));
                }
                if let Some(error) = &st.error {
                    ui.colored_label(p.error, error);
                }
            });
    }
}
