//! Le squelette de la fenêtre : barre latérale de 212 px (l'état en tête, puis les pages en quatre
//! groupes), bande de démonstration, en-tête de page et pied de notice.

use eframe::egui::{self, FontId, Key, Modifiers, RichText, Sense, Stroke, Vec2};
use ostal_server_app::controller::{Cmd, State};
use ostal_server_app::dest::{Dest, Page, Sheet, GROUPS};
use ostal_server_app::overview::Level;
use ostal_server_app::status::Phase;
use ostal_server_app::todo;
use ostal_theme as theme;

use super::{icons, widgets, App};

/// 212 px : « Raccourcis du mode », le plus long libellé, tient à 15 px avec son icône et sa
/// pastille (essayé par `text::tests`).
pub(super) const SIDEBAR: f32 = 212.0;
/// La marge intérieure de la barre latérale, de chaque côté.
pub(super) const SIDEBAR_MARGIN: f32 = 8.0;
const ENTRY: f32 = 32.0;
/// La place du libellé d'une entrée : la barre, moins ses marges, l'icône (34 px) et la pastille
/// (22 px).
#[cfg(test)]
pub(super) const ENTRY_LABEL_ROOM: f32 = SIDEBAR - 2.0 * SIDEBAR_MARGIN - 34.0 - 22.0;
/// La place du titre d'état, en tête : la barre, moins ses marges et l'icône (36 px).
#[cfg(test)]
pub(super) const STATE_LABEL_ROOM: f32 = SIDEBAR - 2.0 * SIDEBAR_MARGIN - 36.0;

/// L'infobulle d'une entrée grisée.
const NEEDS_SERVER: &str = "Disponible quand le serveur tourne";

/// La pastille d'une entrée de la barre latérale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Watch,
    Wrong,
    /// Les agents IA sont allumés.
    Lit,
}

/// Le titre d'une feuille (aussi nommé par le menu pendant la saisie).
pub(super) fn sheet_title(sheet: Sheet) -> &'static str {
    match sheet {
        Sheet::AddDevice => "Ajouter un appareil",
        Sheet::AddCamera => "Ajouter une caméra",
        Sheet::ApiKey => "Clé Anthropic",
        Sheet::EnableRemote => "Activer l'accès à distance",
        Sheet::Relays => "Adresse et relais",
        Sheet::SecretCode => "Votre code secret",
        Sheet::AddAccount => "Ajouter un compte",
        Sheet::LinkBox => "Relier la box",
        Sheet::Protected => "Droits des agents",
        Sheet::NewAgent => "Créer un agent",
        Sheet::DemoAccess => "Accès à la démonstration",
        Sheet::Weather => "Météo extérieure",
        Sheet::Somfy => "Volets Somfy",
        Sheet::Linky => "Électricité (Linky)",
        Sheet::Gazpar => "Gaz (GRDF)",
    }
}

/// Les neuf premières entrées, ouvertes par ⌘1 à ⌘9.
const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

fn entry_pages() -> impl Iterator<Item = Page> {
    GROUPS.iter().flat_map(|(_, pages)| pages.iter().copied())
}

impl App {
    /// La page est accessible dans l'état actuel du serveur.
    pub(super) fn reachable(page: Page, st: &State) -> bool {
        !page.needs_server() || (st.phase == Phase::Running && st.hub.is_some())
    }

    /// ⌘1 à ⌘9 ouvrent les premières entrées, ⌘W cache la fenêtre.
    pub(super) fn shortcuts_keys(&mut self, ctx: &egui::Context, st: &State) {
        // Sous une feuille, le clavier est à elle.
        if self.sheet.is_some() || ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        let digit = ctx.input_mut(|i| {
            DIGITS
                .iter()
                .position(|key| i.consume_key(Modifiers::COMMAND, *key))
        });
        if let Some(page) = digit.and_then(|n| entry_pages().nth(n)) {
            if Self::reachable(page, st) {
                self.go(Dest::page(page));
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) {
            self.hide_window(ctx);
        }
    }

    fn marks(&self, st: &State) -> Vec<(Page, Mark)> {
        let mut marks = Vec::new();
        for t in &self.todos {
            let mark = match t.kind {
                todo::Kind::Settle(true) => Mark::Wrong,
                todo::Kind::Settle(false) => Mark::Watch,
                todo::Kind::Finish => continue,
            };
            let page = t.dest.page.entry();
            if page != Page::Overview {
                marks.push((page, mark));
            }
        }
        if st.auth.as_ref().is_some_and(|a| a.0.agents.enabled()) {
            marks.push((Page::Agents, Mark::Lit));
        }
        marks
    }

    /// L'état en tête de la barre latérale : le titre du résumé.
    fn state_title(&self, st: &State) -> (Level, String) {
        match &st.phase {
            Phase::Running => {
                let level = self.overview.level;
                (level, todo::headline(&self.todos))
            }
            Phase::Starting => (Level::Info, "Démarrage…".into()),
            Phase::Stopping => (Level::Info, "Arrêt en cours…".into()),
            Phase::NeedsSetup => (Level::Warn, "Installation à finir".into()),
            Phase::Blocked(_) | Phase::Problem(_) => (Level::Error, "Serveur à l'arrêt".into()),
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, st: &State) {
        let p = theme::palette(ui);
        let marks = self.marks(st);
        let (level, title) = self.state_title(st);
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().show(ui, |ui| {
            // L'état : un clic mène à la Vue d'ensemble.
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 6.0, p.surface_alt);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
            let icon = egui::Rect::from_center_size(
                rect.left_center() + Vec2::new(16.0, 0.0),
                Vec2::splat(16.0),
            );
            widgets::paint_state(ui.painter(), icon, level, widgets::level_color(ui, level));
            elided(
                ui,
                rect.left_center() + Vec2::new(32.0, 0.0),
                rect.width() - 36.0,
                &title,
                super::text::body(),
                p.text,
            );
            if response.on_hover_text(&title).clicked() {
                go = Some(Page::Overview);
            }
            for (group, pages) in GROUPS {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(group)
                            .small()
                            .strong()
                            .color(p.text_secondary),
                    );
                });
                ui.add_space(2.0);
                for page in pages {
                    let mark = marks.iter().find(|(m, _)| m == page).map(|(_, m)| *m);
                    if entry(
                        ui,
                        *page,
                        self.page.entry() == *page,
                        Self::reachable(*page, st),
                        mark,
                    ) {
                        go = Some(*page);
                    }
                }
            }
        });
        if let Some(page) = go {
            self.go(Dest::page(page));
        }
    }

    /// La bande de 24 px de la démonstration. Aucun mot de passe n'y est écrit.
    pub(super) fn demo_band(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui);
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("Démonstration · appareils simulés")
                    .small()
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(RichText::new("Quitter la démonstration").small())
                    .clicked()
                {
                    let _ = self.handle.tx.send(Cmd::Quit);
                }
                ui.label(RichText::new("·").small().color(p.text_secondary));
                if ui.link(RichText::new("Accès…").small()).clicked() {
                    self.sheet = Some(Sheet::DemoAccess);
                }
            });
        });
    }
}

/// Un texte sur une ligne, coupé par « … » au-delà de `width`.
fn elided(
    ui: &egui::Ui,
    left_center: egui::Pos2,
    width: f32,
    text: &str,
    size: f32,
    color: egui::Color32,
) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.painter().layout_job(job);
    let at = left_center - Vec2::new(0.0, galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
}

fn entry(ui: &mut egui::Ui, page: Page, selected: bool, enabled: bool, mark: Option<Mark>) -> bool {
    let p = theme::palette(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ENTRY), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, page.label())
    });
    if selected || (enabled && response.hovered()) {
        ui.painter().rect_filled(rect, 6.0, p.surface_alt);
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
            0.0,
            p.accent_text,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            6.0,
            Stroke::new(1.5, p.accent_text),
            egui::StrokeKind::Inside,
        );
    }
    let fade = |c: egui::Color32| {
        if enabled {
            c
        } else {
            c.gamma_multiply(0.55)
        }
    };
    let icon =
        egui::Rect::from_center_size(rect.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(16.0));
    icons::paint(
        ui.painter(),
        icon,
        page,
        fade(if selected {
            p.accent_text
        } else {
            p.text_secondary
        }),
    );
    let right = if mark.is_some() { 22.0 } else { 6.0 };
    elided(
        ui,
        rect.left_center() + Vec2::new(34.0, 0.0),
        rect.width() - 34.0 - right,
        page.label(),
        super::text::body(),
        fade(if enabled { p.text } else { p.text_secondary }),
    );
    let at = rect.right_center() - Vec2::new(12.0, 0.0);
    let small = egui::Rect::from_center_size(at, Vec2::splat(14.0));
    match mark {
        Some(Mark::Watch) => widgets::paint_state(ui.painter(), small, Level::Warn, p.warn),
        Some(Mark::Wrong) => widgets::paint_state(ui.painter(), small, Level::Error, p.error),
        Some(Mark::Lit) => {
            ui.painter().circle_filled(at, 4.0, p.lueur);
        }
        None => {}
    }
    let response = if enabled {
        response
    } else {
        response.on_hover_text(NEEDS_SERVER)
    };
    enabled && response.clicked()
}
