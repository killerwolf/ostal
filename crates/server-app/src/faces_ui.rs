//! La section « Reconnaissance des visages » de la page Caméras : l'interrupteur (éteint par défaut), le
//! curseur « Plus prudent · Plus tolérant », l'état du moteur et « Tout effacer ». Les réglages
//! s'enregistrent dès qu'on les change. Les textes et le calcul des seuils sont dans
//! `ostal_server_app::faces`. **Seule cette fenêtre règle la reconnaissance** : l'API refuse.

use std::sync::Arc;

use eframe::egui::{self, RichText};
use ostal_server::faces::settings::Settings;
use ostal_server::faces::EngineState;
use ostal_server::hub::Hub;
use ostal_server_app::confirm::{self, Confirmation};
use ostal_server_app::faces as words;
use ostal_theme as theme;

use crate::ui::widgets;

/// Entre deux groupes de réglages : l'espace les sépare, sans cadre dans le cadre de la section.
const GAP: f32 = 12.0;

#[derive(Default)]
pub struct FacesUi {
    error: Option<String>,
}

impl FacesUi {
    pub fn section(&mut self, ui: &mut egui::Ui, hub: &Arc<Hub>) {
        let faces = hub.detection().faces();
        let saved = faces.settings();
        let mut draft = saved;
        let state = faces.engine_state();
        // Allumée sans moteur cherché : le chargement des modèles peut prendre des secondes, il se fait
        // dans un fil à part ; la fenêtre ne l'attend jamais.
        match state {
            EngineState::NotLoaded => {
                let hub = hub.clone();
                let ctx = ui.ctx().clone();
                let _ = std::thread::Builder::new()
                    .name("visages-moteur".into())
                    .spawn(move || {
                        hub.detection().faces().load_engine();
                        ctx.request_repaint();
                    });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
            EngineState::Loading => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
            _ => {}
        }
        let names = |_: &str| -> Option<String> { None };
        let stored = words::stored_photos(&faces.groups(&names));
        widgets::section(ui, "Reconnaissance des visages", |ui| {
            ui.scope(|ui| {
                widgets::switch_row(
                    ui,
                    "Reconnaître les visages de la maison",
                    words::SWITCH_HELP,
                    &mut draft.enabled,
                );
                widgets::hint(ui, words::PRIVACY_NOTE);
            });
            ui.add_space(GAP);
            let (level, line) = words::engine_line(&state);
            ui.horizontal_top(|ui| {
                widgets::state_icon(ui, level, 14.0);
                ui.add(egui::Label::new(line).wrap());
            });
            ui.add_space(GAP);
            ui.scope(|ui| {
                ui.add_enabled_ui(saved.enabled, |ui| {
                    ui.label(RichText::new("Prudence").strong());
                    let mut position = words::position(saved.threshold_day);
                    let before = position;
                    ui.horizontal(|ui| {
                        ui.label("Plus prudent");
                        ui.spacing_mut().slider_width = 180.0;
                        ui.add(
                            egui::Slider::new(&mut position, -1.0..=1.0)
                                .step_by(0.25)
                                .show_value(false),
                        );
                        ui.label("Plus tolérant");
                    });
                    if (position - before).abs() > f32::EPSILON {
                        let (day, night) = words::thresholds(position);
                        draft.threshold_day = day;
                        draft.threshold_night = night;
                    }
                    let (day, night) = (draft.threshold_day, draft.threshold_night);
                    ui.label(
                        RichText::new(words::thresholds_line(day, night))
                            .color(theme::palette(ui).text_secondary),
                    );
                });
                widgets::hint(ui, words::SLIDER_NOTE);
                widgets::hint(ui, &words::quality_note());
            });
            ui.add_space(GAP);
            ui.scope(|ui| {
                ui.horizontal(|ui| {
                    ui.label(words::stored_line(stored));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let erase = ui
                            .add_enabled_ui(stored > 0 || saved.enabled, |ui| {
                                theme::destructive_button(ui, "Tout effacer…")
                            })
                            .inner;
                        if erase.clicked()
                            && confirm::ask(&Confirmation::EraseFaces { photos: stored })
                        {
                            self.error = faces.erase_all(hub).err().map(|e| e.to_string());
                        }
                    });
                });
            });
            if let Some(e) = &self.error {
                widgets::error_line(ui, e);
            }
        });
        self.apply(hub, saved, draft, stored);
    }

    /// Enregistre le changement dès qu'il a lieu ; éteindre propose d'effacer ce qui a été appris.
    fn apply(&mut self, hub: &Arc<Hub>, saved: Settings, draft: Settings, stored: usize) {
        if draft == saved {
            return;
        }
        let faces = hub.detection().faces();
        match faces.update(draft) {
            Ok(()) => self.error = None,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        }
        if saved.enabled
            && !draft.enabled
            && stored > 0
            && confirm::ask(&Confirmation::EraseFacesOnOff { photos: stored })
        {
            self.error = faces.erase_all(hub).err().map(|e| e.to_string());
        }
    }
}
