//! La page « Ce Mac ». (La page « Extensions » est dans `extensions_ui.rs`.)

use eframe::egui::{self, RichText};
use ostal_server_app::controller::State;
use ostal_server_app::status::Phase;
use ostal_server_app::{system, version};
use ostal_theme as theme;

use super::pages::TROUBLESHOOTING;
use super::{widgets, App, SLEEP_NOTE};

impl App {
    pub(super) fn this_mac_page(&mut self, ui: &mut egui::Ui, st: &State) {
        let version = format!("Ostal Server, version {}", version::display_version());
        widgets::page_header(ui, "Ce Mac", Some(&version), None);
        if let Some(migrated) = &st.migrated {
            widgets::section(ui, "Ancienne app", |ui| {
                ui.label(migrated);
            });
        }
        // À l'arrêt, le dépannage passe en tête.
        let stopped = st.phase != Phase::Running;
        if stopped {
            self.troubleshooting(ui, st);
        }
        widgets::section(ui, "Démarrage et veille", |ui| {
            self.login_choice(ui);
            ui.add_space(4.0);
            widgets::hint(ui, SLEEP_NOTE);
        });
        widgets::section(ui, "Sauvegarde", |ui| {
            ui.label("La sauvegarde se fait depuis l'app Mac Ostal (pas depuis cette fenêtre) : menu Fichier → « Exporter mes données… ». Elle produit un fichier « .ostal » à garder comme un secret (il contient les clés de la maison et les mots de passe des caméras).");
            widgets::hint(ui, "Pour la reprendre sur un nouveau Mac : installez Ostal Server, et choisissez « Reprendre une sauvegarde » au premier lancement.");
        });
        if !stopped {
            self.troubleshooting(ui, st);
        }
    }

    fn troubleshooting(&mut self, ui: &mut egui::Ui, st: &State) {
        let p = theme::palette(ui);
        widgets::section(ui, "Dépannage", |ui| {
            ui.label("Trois pannes courantes, puis le journal technique.");
            ui.add_space(4.0);
            for (title, text) in TROUBLESHOOTING {
                ui.label(RichText::new(title).strong());
                widgets::hint(ui, text);
                ui.add_space(4.0);
            }
            ui.label(RichText::new("Dans tous les cas").strong());
            widgets::hint(ui, "Le journal technique est le fichier où le serveur note ce qu'il fait. Si rien de ce qui précède ne suffit, c'est lui qu'on vous demandera.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Ouvrir le journal technique").clicked() {
                    system::open_file(&st.log_path);
                }
                if ui.button("Montrer le dossier des données").clicked() {
                    system::open_folder(&st.data_dir);
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("about").num_columns(2).show(ui, |ui| {
                theme::detail_row(ui, "Version", version::display_version());
                ui.label(RichText::new("Données").color(p.text_secondary));
                ui.add(egui::Label::new(st.data_dir.display().to_string()).wrap());
                ui.end_row();
            });
        });
    }
}
