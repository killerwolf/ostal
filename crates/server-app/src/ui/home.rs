//! La Vue d'ensemble : le titre qui nomme le problème, la carte « À faire », l'état des sujets et
//! le mode de la maison. Serveur absent : pourquoi, et quoi faire.

use eframe::egui::{self, RichText};
use ostal_server_app::controller::{Cmd, State};
use ostal_server_app::dest::Dest;
use ostal_server_app::overview::Level;
use ostal_server_app::status::Phase;
use ostal_server_app::system;
use ostal_server_app::todo::{self, Fix, Kind, Todo};
use ostal_theme as theme;
use protocol::mode::HomeMode;

use super::widgets::StepState;
use super::{widgets, App};

/// La cadence de relecture de « Qui est administrateur ? ».
const ROLES_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Les points montrés avant « et N autres ».
const SHOWN: usize = 3;

impl App {
    /// Recalcule les points « À faire » depuis le résumé.
    pub(super) fn refresh_todos(&mut self, st: &State) {
        if st.phase != Phase::Running {
            self.todos.clear();
            return;
        }
        let wifi = st.hub.as_ref().map(|h| h.0.wifi().status());
        let mode_failed = match self.local_retry {
            Some(super::Retry::Mode(mode)) => Some(mode),
            _ => None,
        };
        self.refresh_public(st);
        // Pas un fichier lu à chaque image.
        if self
            .roles_checked
            .is_none_or(|at| at.elapsed() > ROLES_EVERY)
        {
            self.roles_checked = Some(std::time::Instant::now());
            self.roles_to_review = ostal_server_app::accounts::roles_to_review(&st.data_dir);
        }
        self.todos = todo::list(&todo::Input {
            overview: &self.overview,
            health: &st.health,
            cameras: self.camera_summary.as_ref(),
            web: &self.web,
            presence: wifi.as_ref(),
            public: self.public.is_some(),
            migrated: st.migrated.is_some(),
            roles_to_review: self.roles_to_review,
            mode_failed,
            now: ostal_server::events::now_unix(),
        });
    }

    fn do_fix(&mut self, st: &State, fix: Fix) {
        match fix {
            Fix::Open(dest) => self.go(dest),
            Fix::PollBox => {
                if let (Some(hub), Some(auth)) = (&st.hub, &st.auth) {
                    let (hub, auth) = (hub.0.clone(), auth.0.clone());
                    std::thread::spawn(move || hub.wifi_poll(&auth.accounts, true));
                }
            }
            Fix::RetryDevice(id) => {
                if let Some(hub) = st.hub.as_ref().map(|h| h.0.clone()) {
                    self.tried = Some((id, ostal_server::events::now_unix()));
                    self.retry_device(id, &hub);
                }
            }
            Fix::RetryMode(mode) => {
                self.local_notice = None;
                self.local_retry = None;
                self.set_mode(st, mode);
            }
        }
    }

    pub(super) fn overview_page(&mut self, ui: &mut egui::Ui, st: &State) {
        match &st.phase {
            Phase::Running => self.overview_running(ui, st),
            Phase::Blocked(_) | Phase::Problem(_) => self.stopped_page(ui, st),
            Phase::Starting | Phase::Stopping | Phase::NeedsSetup => {
                widgets::page_header(ui, &self.overview.headline, None, None);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Un instant…");
                });
            }
        }
    }

    /// Le serveur est à l'arrêt : un seul titre quelle que soit la cause, la cause en une phrase,
    /// des étapes numérotées et « Réessayer maintenant ».
    fn stopped_page(&mut self, ui: &mut egui::Ui, st: &State) {
        let (cause, advice, commands, retry, auto) = match &st.phase {
            Phase::Blocked(b) => (b.short(), b.advice().to_string(), b.commands(), true, false),
            Phase::Problem(f) => (
                f.cause.as_str(),
                f.advice.to_string(),
                Vec::new(),
                f.retry,
                f.auto,
            ),
            _ => return,
        };
        let clicked = widgets::page_header(
            ui,
            "Le serveur est à l'arrêt",
            Some(cause),
            Some(if retry {
                "Réessayer maintenant"
            } else {
                "Quitter Ostal Server"
            }),
        );
        widgets::section(ui, "Pourquoi", |ui| {
            ui.add(egui::Label::new(advice).wrap());
            widgets::hint(
                ui,
                "Rien n'est démarré en attendant. Les automatismes et l'accès à distance reprennent au démarrage.",
            );
        });
        widgets::section(ui, "Quoi faire", |ui| {
            widgets::step(ui, 1, StepState::Current, |ui| {
                ui.label(if !retry {
                    "Retenez ce que dit « Pourquoi » : le journal technique donne aussi le détail."
                } else if commands.is_empty() {
                    "Faites ce que dit « Pourquoi » ; au besoin, lisez le journal technique."
                } else {
                    "Copiez ces commandes et collez-les dans Terminal."
                });
                for (i, command) in commands.iter().enumerate() {
                    if i == 1 {
                        widgets::hint(ui, "Si le dossier de l'archive n'existe plus, ces commandes font la même chose :");
                    }
                    let key: &'static str = ["cmd-0", "cmd-1", "cmd-2", "cmd-3", "cmd-4"]
                        .get(i)
                        .copied()
                        .unwrap_or("cmd-n");
                    self.copy_field(ui, key, command);
                }
            });
            widgets::step(ui, 2, StepState::Todo, |ui| {
                ui.label(if auto {
                    "Attendez : Ostal Server réessaie tout seul. « Réessayer maintenant » évite d'attendre."
                } else if retry {
                    "Réessayez : Ostal Server démarre sans fermer cette fenêtre."
                } else {
                    "Quittez Ostal Server, suivez ce conseil, puis rouvrez-le."
                });
            });
        });
        ui.horizontal(|ui| {
            if ui.button("Ouvrir le journal technique").clicked() {
                system::open_file(&st.log_path);
            }
        });
        widgets::hint(ui, "L'Historique et Ce Mac restent ouverts.");
        let enter =
            !super::button_focused(ui.ctx()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if let Some(cmd) = stopped_command(retry, clicked, enter) {
            let _ = self.handle.tx.send(cmd);
        }
    }

    fn overview_running(&mut self, ui: &mut egui::Ui, st: &State) {
        let todos = self.todos.clone();
        let subtitle = match todos.first() {
            None => "Le serveur tourne. Vous pouvez fermer cette fenêtre.".to_string(),
            Some(t) if t.kind == Kind::Finish => {
                "Le serveur tourne. Vous pouvez fermer cette fenêtre.".to_string()
            }
            Some(t)
                if todos
                    .iter()
                    .filter(|t| matches!(t.kind, Kind::Settle(_)))
                    .count()
                    > 1 =>
            {
                format!("Commencez par le premier : {}.", t.title)
            }
            Some(t) => t.detail.clone(),
        };
        let action = todos.first().map(|t| t.label.clone());
        let mut fix = None;
        if widgets::page_header(
            ui,
            &todo::headline(&todos),
            (!subtitle.is_empty()).then_some(subtitle.as_str()),
            action.as_deref(),
        ) {
            fix = todos.first().map(|t| t.fix);
        }
        if !todos.is_empty() {
            let mut open = None;
            widgets::section(ui, "À faire", |ui| {
                let all = self.all_todos || todos.len() <= SHOWN + 1;
                let shown = if all { todos.len() } else { SHOWN };
                for t in &todos[..shown] {
                    if todo_row(ui, t) {
                        open = Some(t.dest);
                    }
                }
                if !all {
                    let more = todos.len() - shown;
                    if ui.link(format!("et {more} autres")).clicked() {
                        self.all_todos = true;
                    }
                }
            });
            if let Some(dest) = open {
                fix = Some(Fix::Open(dest));
            }
        }

        let mut go: Option<Dest> = None;
        let lines = self.state_lines(st, false);
        let extensions = st.hub.as_ref().map(|h| {
            h.0.extensions()
                .list(false)
                .iter()
                .filter(|e| e.enabled)
                .map(|e| e.name)
                .collect::<Vec<_>>()
        });
        widgets::section(ui, "État", |ui| {
            for line in &lines {
                if widgets::nav_row(ui, line.level, line.subject, &line.row()) {
                    // La rangée mène à la page ; les feuilles restent aux actions.
                    go = Some(Dest::page(line.dest.page));
                }
            }
            if let Some(active) = &extensions {
                let value = if active.is_empty() {
                    "Inactives".to_string()
                } else {
                    format!("Actives : {}", active.join(", "))
                };
                if widgets::nav_row(ui, Level::Info, "Extensions", &value) {
                    go = Some(Dest::page(ostal_server_app::dest::Page::Extensions));
                }
            }
        });

        if let Some(hub) = &st.hub {
            let current = hub.0.mode();
            let mut chosen = None;
            widgets::section(ui, "Mode de la maison", |ui| {
                let labels: Vec<&str> = HomeMode::ALL.iter().map(|m| m.label()).collect();
                let selected = HomeMode::ALL.iter().position(|m| *m == current);
                if let Some(i) = widgets::segmented(ui, &labels, selected.unwrap_or(0)) {
                    chosen = HomeMode::ALL.get(i).copied().filter(|m| *m != current);
                }
                ui.add_space(4.0);
                widgets::hint(
                    ui,
                    &format!("{} {}", super::pages::mode_hint(current), current.effect()),
                );
            });
            if let Some(mode) = chosen {
                self.set_mode(st, mode);
            }
        }
        if let Some(dest) = go {
            self.go(dest);
        }
        if let Some(fix) = fix {
            self.do_fix(st, fix);
        }
    }
}

/// Ce que fait la page d'arrêt. Entrée vaut « Réessayer maintenant », jamais « Quitter » : un
/// bouton qui ferme l'application demande un clic.
fn stopped_command(retry: bool, clicked: bool, enter: bool) -> Option<Cmd> {
    match retry {
        true if clicked || enter => Some(Cmd::Retry),
        false if clicked => Some(Cmd::Quit),
        _ => None,
    }
}

/// Une rangée de « À faire » : le niveau, le titre et le détail, un chevron.
fn todo_row(ui: &mut egui::Ui, t: &Todo) -> bool {
    let p = theme::palette(ui);
    let (level, word) = match t.kind {
        Kind::Settle(true) => (Level::Error, "À régler"),
        Kind::Settle(false) => (Level::Warn, "À régler"),
        Kind::Finish => (Level::Info, "À terminer"),
    };
    let color = if t.kind == Kind::Finish {
        p.accent_text
    } else {
        widgets::level_color(ui, level)
    };
    let id = ui.next_auto_id();
    let top = ui.cursor().min;
    let hover = ui
        .ctx()
        .read_response(id)
        .is_some_and(|r| r.hovered() || r.has_focus());
    let background = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
        widgets::paint_state(ui.painter(), rect, level, color);
        ui.allocate_ui_with_layout(
            egui::vec2(84.0, 16.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(84.0);
                ui.label(RichText::new(word).small().color(p.text_secondary));
            },
        );
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 18.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(&t.title).strong()).wrap());
            if !t.detail.is_empty() {
                widgets::hint(ui, &t.detail);
            }
        });
    });
    let rect = egui::Rect::from_min_max(
        top,
        egui::pos2(top.x + ui.available_width(), inner.response.rect.bottom()),
    );
    let response = ui.interact(rect, id, egui::Sense::click());
    ui.skip_ahead_auto_ids(1);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{word} : {}", t.title))
    });
    if hover {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(rect.expand2(egui::vec2(6.0, 3.0)), 6.0, p.surface_alt),
        );
    }
    widgets::chevron(
        ui,
        egui::pos2(rect.right() - 6.0, rect.center().y),
        false,
        p.text_secondary,
    );
    ui.add_space(8.0);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_retries_but_never_quits() {
        assert!(matches!(
            stopped_command(true, false, true),
            Some(Cmd::Retry)
        ));
        assert!(stopped_command(false, false, true).is_none());
        assert!(matches!(
            stopped_command(false, true, false),
            Some(Cmd::Quit)
        ));
    }
}
