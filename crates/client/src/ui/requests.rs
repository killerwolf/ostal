//! La carte « Demandes à valider » : l'accord d'une personne pour un agent d'IA, visible depuis
//! toutes les vues tant que la liaison est là. Les mêmes mots que l'app web.
//!
//! L'accord porte sur la demande affichée (son identifiant), jamais par accident : ni bouton par
//! défaut, ni raccourci, ni focus donné d'office, et Entrée n'autorise pas (Espace, exprès).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use eframe::egui::{self, RichText};
use ostal_client::net::{NetError, Request, Response};
use ostal_client::requests::{self, AgentRequest};
use protocol::events::now_unix;

use super::{theme, MatterApp, Pending};

/// La hauteur au-delà de laquelle les cartes défilent.
const MAX_H: f32 = 260.0;

#[derive(Default)]
pub(super) struct AgentRequests {
    pub(super) cards: Vec<AgentRequest>,
    asked: Option<Instant>,
    pending: bool,
    /// Serveur plus ancien, sans la route.
    unsupported: bool,
    /// Décisions envoyées, sans réponse.
    busy: BTreeSet<String>,
    /// Déjà décidées : une liste demandée avant la décision ne les ramène pas.
    decided: BTreeSet<String>,
    errors: BTreeMap<String, String>,
    /// Les boutons « Autoriser » de la dernière image.
    approve_buttons: Vec<egui::Id>,
}

impl MatterApp {
    /// Relit les demandes : toutes les 5 s tant qu'il y en a une, 20 s sinon.
    pub(super) fn maintain_requests(&mut self, ctx: &egui::Context, now: Instant) {
        if !self.connected() || self.requests.pending || self.requests.unsupported {
            return;
        }
        let every = requests::refresh_delay(!self.requests.cards.is_empty());
        if self
            .requests
            .asked
            .is_some_and(|at| now.duration_since(at) < every)
        {
            return;
        }
        self.requests.asked = Some(now);
        // Fenêtre recouverte : la relecture suivante la réveille quand même.
        ctx.request_repaint_after(every);
        if self
            .request(Pending::AgentRequests, Request::get(requests::PATH))
            .is_some()
        {
            self.requests.pending = true;
        }
    }

    pub(super) fn on_requests(&mut self, result: Result<Response, NetError>) {
        self.requests.pending = false;
        match result.and_then(|r| r.json::<serde_json::Value>()) {
            Ok(body) => {
                let state = &mut self.requests;
                state.cards = requests::cards(&body, now_unix());
                state.cards.retain(|c| !state.decided.contains(&c.id));
                state
                    .errors
                    .retain(|id, _| state.cards.iter().any(|c| &c.id == id));
            }
            Err(e) if requests::is_missing_route(&e) => {
                self.requests.unsupported = true;
                self.requests.cards.clear();
            }
            // Réseau coupé ou autre : on garde ce qu'on savait.
            Err(_) => {}
        }
    }

    fn decide(&mut self, id: String, approve: bool) {
        self.requests.errors.remove(&id);
        // Une variante à part, jamais `Pending::Command` : une décision ne se rejoue pas depuis
        // le bandeau d'erreur.
        let request = Request::new("POST", requests::decision_path(&id, approve));
        if self
            .request(Pending::AgentDecision { id: id.clone() }, request)
            .is_some()
        {
            self.requests.busy.insert(id);
        }
    }

    pub(super) fn on_decision(&mut self, id: String, result: Result<Response, NetError>) {
        self.requests.busy.remove(&id);
        match result {
            Ok(_) => {
                self.requests.cards.retain(|c| c.id != id);
                self.requests.decided.insert(id);
            }
            Err(e) => {
                let text = requests::decision_error(&e).to_string();
                self.requests.errors.insert(id, text);
            }
        }
        // La liste se relit au prochain passage.
        self.requests.asked = None;
    }

    /// Le bandeau des demandes, sous les onglets.
    pub(super) fn requests_band(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        self.requests.cards.retain(|c| c.expires > now);
        // Entrée est retirée avant que le bouton « Autoriser » qui a le focus ne la voie.
        let focused = ui.ctx().memory(|m| m.focused());
        if focused.is_some_and(|id| self.requests.approve_buttons.contains(&id)) {
            ui.ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        }
        self.requests.approve_buttons.clear();
        if self.requests.cards.is_empty() {
            return;
        }
        let p = *theme::palette(ui);
        let cards = self.requests.cards.clone();
        let mut decision = None;
        let mut buttons = Vec::new();
        egui::Panel::top("agent_requests")
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.warn))
                    .inner_margin(egui::Margin::symmetric(24, 8)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new(if cards.len() > 1 {
                        "Demandes à valider"
                    } else {
                        "Demande à valider"
                    })
                    .strong(),
                );
                egui::ScrollArea::vertical()
                    .max_height(MAX_H)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (i, card) in cards.iter().enumerate() {
                            if i > 0 {
                                ui.separator();
                            }
                            // Les boutons sont propres à la demande : une carte qui disparaît ne
                            // donne ni son focus ni un clic commencé à la suivante.
                            ui.push_id(&card.id, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(card.title()).strong());
                                    ui.label(
                                        RichText::new(requests::remaining_text(card.expires, now))
                                            .size(12.0)
                                            .color(p.text_secondary),
                                    );
                                });
                                ui.label(RichText::new(&card.text).strong());
                                for why in &card.details {
                                    ui.label(
                                        RichText::new(format!("• {why}")).color(p.text_secondary),
                                    );
                                }
                                if let Some(rules) = requests::rules_text(&card.rules) {
                                    ui.label(RichText::new(rules).color(p.text_secondary));
                                }
                                if let Some(error) = self.requests.errors.get(&card.id) {
                                    ui.colored_label(p.error, error);
                                }
                                let free = !self.requests.busy.contains(&card.id);
                                ui.horizontal(|ui| {
                                    let approve = ui
                                        .add_enabled_ui(free, |ui| {
                                            theme::primary_button(ui, "Autoriser")
                                        })
                                        .inner;
                                    let refuse = ui
                                        .add_enabled_ui(free, |ui| {
                                            theme::secondary_button(ui, "Refuser")
                                        })
                                        .inner;
                                    for (button, verb) in
                                        [(&approve, "Autoriser"), (&refuse, "Refuser")]
                                    {
                                        button.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                free,
                                                format!("{verb} la demande de {}", card.agent),
                                            )
                                        });
                                    }
                                    buttons.push(approve.id);
                                    if approve.clicked() {
                                        decision = Some((card.id.clone(), true));
                                    }
                                    if refuse.clicked() {
                                        decision = Some((card.id.clone(), false));
                                    }
                                });
                            });
                        }
                    });
            });
        self.requests.approve_buttons = buttons;
        if let Some((id, approve)) = decision {
            self.decide(id, approve);
        }
    }
}
