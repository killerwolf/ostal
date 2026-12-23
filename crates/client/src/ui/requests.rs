//! La carte « Demandes à valider » : l'accord d'une personne pour un agent d'IA, visible depuis
//! toutes les vues tant que la liaison est là. Les mêmes mots que l'app web.
//!
//! L'accord porte sur la demande affichée (son identifiant), jamais par accident : ni bouton par
//! défaut, ni raccourci, ni focus donné d'office, Entrée n'autorise pas (Espace, exprès), et
//! « Autoriser » reste grisé un instant quand il vient d'apparaître ou de bouger sous la souris.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use eframe::egui::{self, RichText};
use ostal_client::net::{NetError, Request, Response};
use ostal_client::requests::{self, AgentRequest};
use protocol::events::now_unix;

use super::{theme, MatterApp, Pending};

/// La hauteur au-delà de laquelle les cartes défilent.
const MAX_H: f32 = 260.0;
/// Le temps, en secondes, pendant lequel « Autoriser » ne répond pas après être apparu ou avoir
/// bougé : un double clic ou un clic destiné à autre chose ne l'atteint pas.
const ARM_S: f64 = 1.0;

#[derive(Default)]
pub(super) struct AgentRequests {
    pub(super) cards: Vec<AgentRequest>,
    asked: Option<Instant>,
    pending: bool,
    /// Serveur plus ancien, sans la route.
    unsupported: bool,
    /// Décisions envoyées, sans réponse.
    /// Les décisions en route, avec « Demande de … » : la carte peut partir avant la réponse.
    busy: BTreeMap<String, String>,
    /// Déjà décidées : une liste demandée avant la décision ne les ramène pas.
    decided: BTreeSet<String>,
    /// Les décisions refusées, avec « Demande de … ». Le message reste quand la carte part
    /// (accord arrivé trop tard), jusqu'à « Fermer ».
    errors: BTreeMap<String, (String, String)>,
    /// Où est chaque bouton « Autoriser », et depuis quand.
    approve_at: BTreeMap<String, (egui::Rect, f64)>,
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
        let who = self.requests.cards.iter().find(|c| c.id == id).map_or_else(
            || "Demande d'un agent d'IA".to_string(),
            |c| format!("Demande {}", c.of_agent()),
        );
        // Une variante à part, jamais `Pending::Command` : une décision ne se rejoue pas depuis
        // le bandeau d'erreur.
        let request = Request::new("POST", requests::decision_path(&id, approve));
        if self
            .request(Pending::AgentDecision { id: id.clone() }, request)
            .is_some()
        {
            self.requests.busy.insert(id, who);
        }
    }

    pub(super) fn on_decision(&mut self, id: String, result: Result<Response, NetError>) {
        let who = self.requests.busy.remove(&id);
        match result {
            Ok(_) => {
                self.requests.cards.retain(|c| c.id != id);
                self.requests.decided.insert(id);
            }
            Err(e) => {
                let text = requests::decision_error(&e).to_string();
                let who = who.unwrap_or_else(|| "Demande d'un agent d'IA".to_string());
                self.requests.errors.insert(id, (who, text));
            }
        }
        // La liste se relit au prochain passage.
        self.requests.asked = None;
    }

    /// Le bandeau des demandes, sous les onglets.
    pub(super) fn requests_band(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        self.requests.cards.retain(|c| c.expires > now);
        let cards = self.requests.cards.clone();
        self.requests
            .approve_at
            .retain(|id, _| cards.iter().any(|c| &c.id == id));
        // Les messages dont la carte n'est plus là.
        let late: Vec<(String, String, String)> = self
            .requests
            .errors
            .iter()
            .filter(|(id, _)| !cards.iter().any(|c| &&c.id == id))
            .map(|(id, (who, text))| (id.clone(), who.clone(), text.clone()))
            .collect();
        if cards.is_empty() && late.is_empty() {
            return;
        }
        // egui « clique » le bouton qui a le focus sur Entrée, même si Tab vient de l'y mettre.
        let (time, enter) = ui.input(|i| (i.time, i.key_pressed(egui::Key::Enter)));
        let p = *theme::palette(ui);
        let mut decision = None;
        egui::Panel::top("agent_requests")
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.warn))
                    .inner_margin(egui::Margin::symmetric(24, 8)),
            )
            .show(ui, |ui| {
                if !cards.is_empty() {
                    ui.label(
                        RichText::new(if cards.len() > 1 {
                            "Demandes à valider"
                        } else {
                            "Demande à valider"
                        })
                        .strong(),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(MAX_H)
                    // Sans cela, le bandeau reste à la hauteur de sa première image et rogne les boutons.
                    .min_scrolled_height(MAX_H)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (id, who, text) in &late {
                            ui.push_id(id, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(p.error, format!("{who} : {text}"));
                                    if ui.button("Fermer").clicked() {
                                        self.requests.errors.remove(id);
                                    }
                                });
                            });
                        }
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
                                if let Some((_, error)) = self.requests.errors.get(&card.id) {
                                    ui.colored_label(p.error, error);
                                }
                                let free = !self.requests.busy.contains_key(&card.id);
                                ui.horizontal(|ui| {
                                    let known = self.requests.approve_at.get(&card.id).copied();
                                    let armed = known.is_some_and(|(_, t)| time - t >= ARM_S);
                                    let approve = ui
                                        .add_enabled_ui(free && armed, |ui| {
                                            theme::primary_button(ui, "Autoriser")
                                        })
                                        .inner;
                                    let refuse = ui
                                        .add_enabled_ui(free, |ui| {
                                            theme::secondary_button(ui, "Refuser")
                                        })
                                        .inner;
                                    for (button, verb, enabled) in [
                                        (&approve, "Autoriser", free && armed),
                                        (&refuse, "Refuser", free),
                                    ] {
                                        button.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::Role::Button,
                                                enabled,
                                                format!("{verb} la demande {}", card.of_agent()),
                                            )
                                        });
                                    }
                                    // Apparu ou déplacé : le délai repart.
                                    let still = known
                                        .filter(|(r, _)| r.min.distance(approve.rect.min) < 0.5);
                                    let since = still.map_or(time, |(_, t)| t);
                                    self.requests
                                        .approve_at
                                        .insert(card.id.clone(), (approve.rect, since));
                                    if time - since < ARM_S {
                                        ui.ctx().request_repaint_after(
                                            std::time::Duration::from_secs_f64(
                                                ARM_S - (time - since),
                                            ),
                                        );
                                    }
                                    if approve.clicked() && still.is_some() && !enter {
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
        if let Some((id, approve)) = decision {
            self.decide(id, approve);
        }
    }
}
