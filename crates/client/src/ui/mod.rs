//! Interface egui. Ne fait jamais d'entrée/sortie réseau : elle envoie des demandes à
//! `net::Backend` (qui rend la main aussitôt) et lit les `net::Event` à chaque image.
//!
//! Elle n'affiche que ce que le serveur lui a envoyé (état complet, puis événements) : pas de
//! cache, pas de mode local. Sans liaison, elle affiche « Plus de connexion à la maison » et n'autorise aucune
//! commande.

mod camera_text;
mod cameras;
mod connect;
mod connections;
mod customize;
mod devices;
mod events;
mod faces;
mod maison;
mod native_menu;
mod notify;
mod plan;
mod player;
mod requests;
mod rules;
mod sensors;
mod shell;
mod snapshot;
mod sync;
mod temperatures;
mod theme;
mod thermometer;
mod tile_icons;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use sync::Failure;

pub use ostal_client::model::Device;

/// Installe le thème (clair et sombre, celui du système) : à appeler une fois au démarrage.
pub fn apply_theme(ctx: &egui::Context) {
    theme::apply(ctx);
}
use ostal_client::affichage::{self, Affichage, Tri, Vue};
use ostal_client::model::{Change, Model};
use ostal_client::net::error::api_message;
use ostal_client::net::files::MAX_BACKUP_BYTES;
use ostal_client::net::{Backend, Body, Event, Link, NetError, Request, Response};
use ostal_client::series::{metrics_for, needs_fetch, DeviceSeries, TimeWindow};
use ostal_client::temperatures::{self as temps, TempFetch};
use protocol::automation::{CoverCommand, OnOffCommand};
use protocol::events::{now_unix, CoverMotion};
use protocol::home::{HomePlan, Symbol};
use protocol::mode::{HomeMode, ModeSource};
use protocol::wire::{
    CoverRequest, CustomizeRequest, ErrorCode, HistoryResponse, IdentityInfo, ImportIdentity,
    ImportResponse, ImportSummary, ModeRequest, OnOffRequest, PairRequest, Snapshot, TextIds,
    WireEvent, WireStatus, HISTORY_MAX_LIMIT,
};

/// Ce que les vues d'un appareil demandent à l'application (elles ne parlent pas au réseau).
#[derive(Default)]
pub struct ViewRequests {
    /// Relire l'historique après un échec.
    pub retry: bool,
    /// Exporter la température en CSV (fichier produit par le serveur).
    pub export_csv: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    /// Maison : la Liste (cartes par pièce) ou le Plan, selon `affichage.vue`.
    Maison,
    Temperatures,
    Cameras,
    /// Automatisations : hors de la barre d'onglets (Présentation › Automatisations, ⌥⌘A).
    Rules,
    /// Mes connexions : hors de la barre d'onglets (Fichier › Mes connexions…).
    Connections,
}

impl View {
    /// Les onglets, dans l'ordre de la barre (comme l'app web).
    const ALL: [View; 3] = [View::Maison, View::Temperatures, View::Cameras];

    /// Nom de l'onglet.
    fn title(self) -> &'static str {
        match self {
            View::Maison => "Maison",
            View::Rules => "Automatismes",
            View::Temperatures => "Températures",
            View::Cameras => "Caméras",
            View::Connections => "Mes connexions",
        }
    }
}

enum Pairing {
    Idle,
    InProgress(String),
    Success(String),
    Failed(String),
}

/// Ce dont dépendent les courbes : si rien n'a changé, elles ne sont pas recalculées.
#[derive(Clone, Copy, PartialEq)]
struct TempCacheKey {
    epoch: u64,
    window: TimeWindow,
    /// Instant arrondi à 2 s : la fenêtre glisse, sans recalcul à chaque image.
    second: i64,
    buckets: usize,
}

/// À quoi sert une requête en vol : la réponse est aiguillée d'après son numéro.
enum Pending {
    /// Qui est à la maison (`GET /api/presence/people`), toutes les minutes.
    People,
    /// Les demandes d'agents d'IA qui attendent un accord (`GET /api/agent-requests`).
    AgentRequests,
    /// Ce que ce compte peut faire (`GET /api/me`).
    Me,
    /// « Autoriser » ou « Refuser » une de ces demandes.
    AgentDecision {
        id: String,
    },
    History {
        node_id: u64,
    },
    /// Historique de température d'un appareil pour la page Températures (réduit par tranches).
    TempHistory {
        node_id: u64,
        window: TimeWindow,
        buckets: usize,
    },
    /// Commande dont seul l'échec compte (son effet arrive en événements).
    Command {
        what: &'static str,
        /// L'appareil commandé : s'il y a refus, on cesse de montrer ce qu'on attendait de lui.
        node: Option<u64>,
    },
    Pair,
    ClearHistory(u64),
    PlanSave,
    RulesSave,
    Csv {
        path: PathBuf,
    },
    Export {
        path: PathBuf,
    },
    /// Lecture de la sauvegarde choisie, dans un fil réseau.
    ReadBackup {
        path: PathBuf,
    },
    ImportCheck {
        path: PathBuf,
        bytes: Arc<Vec<u8>>,
    },
    ImportApply,
    /// La liste de « Mes connexions ».
    Connections,
    /// Couper une connexion (son nom, pour le dire).
    CutConnection {
        name: String,
    },
}

/// Fenêtre ouverte par le menu Fichier → Exporter / Importer.
enum DataDialog {
    /// Téléchargement ou vérification en cours.
    Busy(String),
    Message {
        ok: bool,
        text: String,
    },
    /// Sauvegarde choisie et validée par le serveur (`dry_run`), en attente de confirmation.
    ConfirmImport {
        path: PathBuf,
        summary: String,
        /// Lue une fois, partagée (jamais copiée) entre la vérification et l'import.
        bytes: Arc<Vec<u8>>,
        /// Le serveur qui a validé cette sauvegarde : elle ne part jamais vers un autre.
        server: Option<String>,
        /// Avertissement quand la sauvegarde porte une autre identité Matter que le serveur :
        /// l'import ne part alors qu'après une confirmation séparée (`replace_armed`) et avec
        /// `replace_identity=1`.
        identity_warning: Option<String>,
        /// La confirmation séparée de remplacement d'identité est affichée.
        replace_armed: bool,
    },
    /// Import accepté : le serveur redémarre pour l'appliquer.
    ImportStarted,
}

/// Notification d'une règle, affichée tant que le client est ouvert.
struct Toast {
    title: String,
    message: String,
    until: Instant,
}

/// Le temps d'attente avant de redemander des droits qui n'ont pas pu être lus.
const RIGHTS_RETRY: Duration = Duration::from_secs(5);

/// Pourquoi un élément est grisé pour un membre.
const ADMIN_ONLY: &str = "Réservé aux administrateurs de la maison";

const TOAST_LIFETIME: Duration = Duration::from_secs(20);
/// Au plus 5 toasts à l'écran : le plus ancien part quand un sixième arrive.
const MAX_TOASTS: usize = 5;
/// Attente maximale des réponses du plan et des règles à la fermeture de la fenêtre.
const EXIT_FLUSH: Duration = Duration::from_millis(1500);

pub struct MatterApp {
    backend: Backend,
    events: mpsc::Receiver<Event>,
    link: Link,
    connect: connect::ConnectScreen,
    model: Model,
    /// Historique lu à la demande, par appareil ; vidé à la déconnexion.
    series: HashMap<u64, DeviceSeries>,
    pending: HashMap<u64, Pending>,
    selected: Option<u64>,
    /// Commandes d'appareils qui viennent de partir : la tuile montre aussitôt ce qu'on attend.
    expect: HashMap<u64, devices::Expect>,
    /// Nom et icône à enregistrer à la fin de l'image (choisis dans le panneau de détail).
    pending_customize: Option<(u64, String, Option<Symbol>)>,
    code: String,
    pairing: Pairing,
    /// Fenêtre « Ajouter un appareil » (bouton « + Ajouter »).
    add_open: bool,
    /// Option `--add` : ouvrir la fenêtre dès la première arrivée de l'état complet.
    add_on_arrival: bool,
    /// Option `--import FICHIER` (essais, captures) : sauvegarde à lire dès l'arrivée de l'état,
    /// sans le sélecteur de fichiers du système.
    import_on_arrival: Option<std::path::PathBuf>,
    /// Option `--import-preview` (essais, captures) : confirmation d'import fictive à l'arrivée.
    import_preview_on_arrival: bool,
    /// Option `--error-preview` (essais, captures) : une commande vouée à l'échec dès l'arrivée.
    error_preview_on_arrival: bool,
    /// Option `--edit-plan` : passer en mode Modifier dès l'arrivée de l'état complet (le plan
    /// est remis à zéro à la connexion).
    edit_plan_on_arrival: bool,
    /// Option `--camera` : nom (en minuscules) de la caméra à ouvrir en grand.
    open_camera_on_arrival: Option<String>,
    window: TimeWindow,
    /// Page Températures : période choisie, lectures par appareil, courbes masquées.
    temp_window: TimeWindow,
    temp_series: HashMap<u64, TempFetch>,
    temp_hidden: HashSet<u64>,
    /// Nombre de tranches voulu, d'après la largeur du graphique à la dernière image ; 0 tant
    /// que le graphique n'a pas été dessiné (aucune lecture avant : pas de relecture au démarrage).
    temp_buckets: usize,
    /// Couleur (rang dans la palette) de chaque thermomètre, gardée tant que le client tourne.
    temp_colors: HashMap<u64, usize>,
    /// Compteur qui change à chaque événement ou réponse : invalide `temp_cache`.
    data_epoch: u64,
    /// Courbes calculées, avec la clé qui les a produites.
    temp_cache: Option<(TempCacheKey, Vec<temperatures::Curve>)>,
    export_message: Option<(bool, String)>,
    /// Barre de menus native (macOS) ; `None` ailleurs, le menu Fichier reste alors dans la fenêtre.
    native_menu: Option<native_menu::NativeMenu>,
    /// Événements du menu Édition, injectés dans la prochaine image d'egui.
    edit_events: Vec<egui::Event>,
    /// Dernière erreur, affichée sous les onglets jusqu'à ce qu'on la ferme (×).
    error_banner: Option<(Instant, String)>,
    /// La commande derrière l'erreur affichée, quand c'en est une : « Réessayer » la renvoie.
    error_retry: Option<(&'static str, Request)>,
    /// Les commandes en vol (de quoi les renvoyer si elles échouent), par numéro de requête.
    sent_commands: HashMap<u64, Request>,
    /// Le journal est déplié (replié sur une ligne par défaut).
    log_open: bool,
    log: VecDeque<String>,
    toasts: Vec<Toast>,
    view: View,
    /// Réglages de Maison sur ce Mac (Liste ou Plan, menu Affichage, Mon ordre), lus au
    /// lancement et écrits à chaque changement dans `affichage.json`.
    affichage: Affichage,
    /// Le mode « Modifier mon ordre… » de la Liste, quand il est ouvert.
    room_edit: Option<maison::RoomEdit>,
    plan: plan::PlanView,
    rules: rules::RulesView,
    /// Événements de détection (ticket n° 18), à côté de la mosaïque des caméras.
    events_view: events::EventsView,
    /// Reconnaissance des visages (page Visages, noms des événements, accord dans Mes connexions).
    faces_view: faces::FacesView,
    /// Appareil dont l'effacement d'historique attend confirmation.
    confirm_clear: Option<u64>,
    /// Appareil dont l'oubli attend une confirmation.
    confirm_forget: Option<u64>,
    /// Nom et icône en cours de modification sur la fiche.
    device_edit: Option<customize::DeviceEdit>,
    /// Option `--device` : appareil à sélectionner quand il apparaîtra.
    select_on_arrival: Option<String>,
    data_dialog: Option<DataDialog>,
    /// La page « Mes connexions ».
    connections: connections::Page,
    /// Qui est à la maison, lu toutes les minutes ; `None` : rien à montrer (pas de box, ou serveur
    /// plus ancien qui n'a pas la route : alors on ne redemande plus).
    people: Option<protocol::presence::PeopleView>,
    people_asked: Option<Instant>,
    people_pending: bool,
    people_unsupported: bool,
    requests: requests::AgentRequests,
    /// Quel serveur est joint (adresse et empreinte), connu à `Link::Connected`.
    server: Option<String>,
    /// Le compte ouvert (identifiant), lu à `Link::Connected` : montré dans le menu Fichier.
    account: Option<String>,
    /// Ce compte est administrateur (`GET /api/me`, relu à chaque liaison et après un refus) ; `true`
    /// tant qu'on ne sait pas, comme avec un serveur d'avant les droits. Le serveur décide toujours.
    admin: bool,
    /// Les droits n'ont pas pu être lus : quand les redemander.
    rights_retry: Option<Instant>,
    /// Adresse configurée (fichier de connexion), lue au lancement : la barre du haut l'affiche
    /// même si le serveur n'a jamais répondu.
    saved_address: Option<String>,
    /// Un serveur a répondu pendant cette session : sinon, « Plus de connexion à la maison »
    /// dit que l'adresse n'a jamais été jointe plutôt que « Liaison perdue ».
    ever_connected: bool,
    /// Serveur auquel appartient un brouillon gardé pendant une coupure : s'il change, le
    /// brouillon est abandonné plutôt qu'envoyé ailleurs.
    draft_server: Option<String>,
    /// Règle à tester dès que la dernière version des règles est enregistrée.
    test_after_save: Option<u64>,
    /// Notification macOS locale (remplacée dans les tests).
    notifier: notify::Notifier,
    /// Fermeture de la fenêtre demandée alors que des modifications seraient perdues : ce
    /// qui serait perdu, tant que la question est posée. Une seconde demande de fermeture
    /// pendant la question la laisse passer : la fenêtre ne reste jamais bloquée.
    close_prompt: Option<String>,
}

/// Réponse à une demande de fermeture de la fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CloseDecision {
    /// Rien ne serait perdu (ou ce qui reste part à la fermeture) : la fenêtre se ferme.
    Allow,
    /// Des modifications seraient perdues : on demande d'abord, texte = ce qui serait perdu.
    Ask(String),
}

/// Un brouillon ou un choix en attente, montré en permanence dans la barre du haut.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SyncAlert {
    view: View,
    /// Court, pour la barre.
    label: String,
    /// Complet, au survol.
    detail: String,
}

impl MatterApp {
    pub fn new(backend: Backend, events: mpsc::Receiver<Event>) -> Self {
        let saved_address = backend.saved_url();
        let affichage = backend.load_affichage();
        let mut plan = plan::PlanView::new();
        plan.remember_floor(affichage.dernier_etage.clone());
        Self {
            affichage,
            room_edit: None,
            saved_address,
            ever_connected: false,
            backend,
            events,
            link: Link::Connecting,
            connect: connect::ConnectScreen::new(),
            model: Model::default(),
            series: HashMap::new(),
            pending: HashMap::new(),
            selected: None,
            expect: HashMap::new(),
            pending_customize: None,
            code: String::new(),
            pairing: Pairing::Idle,
            add_open: false,
            add_on_arrival: false,
            import_on_arrival: None,
            import_preview_on_arrival: false,
            error_preview_on_arrival: false,
            edit_plan_on_arrival: false,
            open_camera_on_arrival: None,
            window: TimeWindow::Min15,
            temp_window: TimeWindow::Hour24,
            temp_series: HashMap::new(),
            temp_hidden: HashSet::new(),
            temp_buckets: 0,
            temp_colors: HashMap::new(),
            data_epoch: 0,
            temp_cache: None,
            export_message: None,
            native_menu: None,
            edit_events: Vec::new(),
            error_banner: None,
            error_retry: None,
            sent_commands: HashMap::new(),
            log_open: false,
            log: VecDeque::new(),
            toasts: Vec::new(),
            view: View::Maison,
            plan,
            rules: rules::RulesView::new(),
            events_view: events::EventsView::new(),
            faces_view: faces::FacesView::new(),
            confirm_clear: None,
            confirm_forget: None,
            device_edit: None,
            select_on_arrival: None,
            data_dialog: None,
            connections: connections::Page::new(),
            people: None,
            people_asked: None,
            people_pending: false,
            people_unsupported: false,
            requests: Default::default(),
            server: None,
            account: None,
            admin: true,
            rights_retry: None,
            draft_server: None,
            test_after_save: None,
            notifier: notify::system_notifier(),
            close_prompt: None,
        }
    }

    /// Sélectionne, dès qu'il est connu, le premier appareil dont le nom contient `filter`.
    pub fn select_device_named(&mut self, filter: String) {
        self.select_on_arrival = Some(filter);
        self.view = View::Maison;
    }

    /// Ouvre l'onglet « Automatisations ».
    pub fn show_rules(&mut self) {
        self.view = View::Rules;
    }

    /// Ouvre l'onglet « Températures ».
    pub fn show_temperatures(&mut self, period: Option<TimeWindow>) {
        self.view = View::Temperatures;
        if let Some(period) = period {
            self.temp_window = period;
        }
    }

    /// Ouvre la fenêtre « Ajouter un appareil ».
    pub fn show_add(&mut self) {
        self.add_on_arrival = true;
    }

    /// Lit la sauvegarde `path` dès que la liaison est établie, comme si on l'avait choisie dans
    /// Fichier → Importer (essais et captures : pas de sélecteur système).
    pub fn import_file_on_arrival(&mut self, path: std::path::PathBuf) {
        self.import_on_arrival = Some(path);
    }

    /// Essais et captures seulement : ouvre la confirmation d'import avec une sauvegarde d'une
    /// autre maison, sans fichier. Elle ne peut rien envoyer (aucun serveur ne l'a vérifiée).
    pub fn show_import_preview(&mut self) {
        self.import_preview_on_arrival = true;
    }

    /// Essais et captures seulement : demande au serveur de reconnecter un appareil qui n'existe
    /// pas. Le serveur refuse : le vrai bandeau d'erreur apparaît, avec « Réessayer ».
    pub fn show_error_preview(&mut self) {
        self.error_preview_on_arrival = true;
    }

    fn open_import_preview(&mut self) {
        self.data_dialog = Some(DataDialog::ConfirmImport {
            path: PathBuf::from("maison-2026-11-20.ostal"),
            summary: "10 appareils · 5 pièces · 3 règles · 2 caméras · sauvegardée le 20/11/2026"
                .into(),
            bytes: Arc::new(Vec::new()),
            server: None,
            identity_warning: Some(
                "Cette sauvegarde vient d'une autre maison. L'importer remplace l'identité du \
                 serveur : les appareils actuels ne seront plus reconnus."
                    .into(),
            ),
            replace_armed: false,
        });
    }

    /// Ouvre l'onglet « Caméras ».
    pub fn show_cameras(&mut self) {
        self.view = View::Cameras;
    }

    /// Ouvre en grand la première caméra dont le nom contient `filter`, dès qu'elle est connue
    /// (essais, captures).
    pub fn open_camera_named(&mut self, filter: String) {
        self.view = View::Cameras;
        self.open_camera_on_arrival = Some(filter.to_lowercase());
    }

    /// Ouvre Maison › Plan directement en mode Modifier (essais, captures).
    pub fn show_plan_editing(&mut self) {
        self.show_plan();
        self.edit_plan_on_arrival = true;
    }

    /// Installe la barre de menus du Mac (sans effet ailleurs) : à appeler une fois la fenêtre créée.
    pub fn install_native_menu(&mut self, ctx: &egui::Context) {
        self.native_menu = native_menu::NativeMenu::install(ctx);
    }

    /// Une session est ouverte : la barre du haut (et donc le menu Fichier) est affichée.
    fn session_open(&self) -> bool {
        !matches!(
            self.link,
            Link::LoggedOut { .. } | Link::CertificateChanged { .. } | Link::Incompatible { .. }
        )
    }

    /// Menu natif : grise les éléments selon la connexion, puis traite les clics reçus. Mêmes
    /// fonctions que l'ancien menu de la fenêtre.
    fn pump_native_menu(&mut self, ctx: &egui::Context) {
        let mode = (self.connected() && self.model.has_mode).then_some(self.model.mode);
        let state = native_menu::FileMenuState::new(self.connected(), self.session_open())
            .with_mode(mode)
            .for_admin(self.admin);
        let Some(menu) = self.native_menu.as_mut() else {
            return;
        };
        menu.set_state(state);
        menu.set_account(self.account.as_deref());
        let mut commands = Vec::new();
        while let Some(command) = menu.try_recv() {
            commands.push(command);
        }
        for command in commands {
            // Un clic arrivé juste après le grisage de l'élément est ignoré.
            if !state.allows(command) {
                continue;
            }
            match command {
                native_menu::MenuCommand::About => {
                    let server = match &self.link {
                        Link::Connected { server_version, .. } => Some(server_version.clone()),
                        _ => None,
                    };
                    let info = native_menu::AboutInfo::current(server.as_deref());
                    if let Some(menu) = &self.native_menu {
                        menu.show_about(&info);
                    }
                }
                native_menu::MenuCommand::AddDevice => self.open_add(),
                native_menu::MenuCommand::CopyAddress => {
                    if let Link::Connected { server, .. } = &self.link {
                        ctx.copy_text(server_address(server));
                    }
                }
                native_menu::MenuCommand::SetMode(mode) => {
                    if mode != self.model.mode {
                        self.set_mode(mode);
                    }
                }
                native_menu::MenuCommand::Export => self.export_data(),
                native_menu::MenuCommand::Import => self.import_data(),
                native_menu::MenuCommand::Connections => {
                    self.close_detail();
                    self.connections.notice = None;
                    self.view = View::Connections;
                    self.load_connections();
                }
                native_menu::MenuCommand::Logout => self.backend.logout(),
                native_menu::MenuCommand::Go(place) => self.go(place),
                native_menu::MenuCommand::Quit => {
                    // Fenêtre visible et au premier plan : la question « modifications non
                    // envoyées » doit pouvoir s'afficher.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                native_menu::MenuCommand::Edit(edit) => {
                    let clipboard = self.native_menu.as_ref().and_then(|m| m.clipboard_text());
                    self.edit_events
                        .extend(native_menu::edit_events(edit, clipboard));
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Ouvre Maison › Plan (option `--plan`) ; le choix n'est pas enregistré.
    pub fn show_plan(&mut self) {
        self.view = View::Maison;
        self.affichage.vue = Vue::Plan;
    }

    /// La fiche d'un appareil ne peut pas s'ouvrir : « Modifier mon ordre… » ou le plan en
    /// cours de modification, quel que soit l'onglet d'où l'on vient.
    fn detail_blocked(&self) -> bool {
        self.room_edit.is_some() || (self.affichage.vue == Vue::Plan && self.plan.is_editing())
    }

    /// Maison montre le Plan (et non la Liste).
    #[cfg(test)]
    fn on_plan(&self) -> bool {
        self.view == View::Maison && self.affichage.vue == Vue::Plan && self.room_edit.is_none()
    }

    /// Change les réglages de Maison et les écrit sur ce Mac s'ils ont changé (un disque qui
    /// refuse les laisse en mémoire, sans erreur).
    fn set_affichage(&mut self, change: impl FnOnce(&mut Affichage)) {
        let before = self.affichage.clone();
        change(&mut self.affichage);
        if self.affichage != before && !self.backend.save_affichage(&self.affichage) {
            log::warn!("réglages de Maison non enregistrés (disque)");
        }
    }

    /// Passe Maison en Liste ou en Plan (le segment, ⌘2) ; ouvre Maison d'abord si besoin.
    fn set_maison_vue(&mut self, vue: Vue) {
        if self.view != View::Maison {
            self.close_detail();
            self.view = View::Maison;
        }
        self.room_edit = None;
        self.set_affichage(|a| a.vue = vue);
    }

    /// Les raccourcis de la barre (menu Présentation) : ⌘1 Maison, ⌘2 Maison › Plan (bascule
    /// Liste · Plan quand Maison est déjà ouvert), ⌘3 Températures, ⌘4 Caméras, ⌥⌘A
    /// Automatisations.
    fn go(&mut self, place: native_menu::Place) {
        if !self.connected() {
            return;
        }
        match place {
            native_menu::Place::Maison => self.go_view(View::Maison),
            native_menu::Place::Plan => {
                let vue = if self.view == View::Maison && self.affichage.vue == Vue::Plan {
                    Vue::Liste
                } else {
                    Vue::Plan
                };
                self.set_maison_vue(vue);
            }
            native_menu::Place::Temperatures => self.go_view(View::Temperatures),
            native_menu::Place::Cameras => self.go_view(View::Cameras),
            native_menu::Place::Rules => self.go_view(View::Rules),
        }
    }

    /// Ouvre une vue comme un clic sur son onglet : la fiche ouverte se ferme si l'on change de vue.
    fn go_view(&mut self, view: View) {
        if view != self.view {
            self.close_detail();
        }
        self.view = view;
    }

    /// Sans barre de menus native (hors macOS, essais) : les mêmes raccourcis, lus par egui. Sur
    /// le Mac, la barre de menus les prend avant egui : ils ne sont lus qu'une fois.
    fn shortcut_keys(&mut self, ctx: &egui::Context) {
        if self.native_menu.is_some() {
            return;
        }
        let cmd = egui::Modifiers::COMMAND;
        let alt_cmd = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
        for (mods, key, place) in [
            (cmd, egui::Key::Num1, native_menu::Place::Maison),
            (cmd, egui::Key::Num2, native_menu::Place::Plan),
            (cmd, egui::Key::Num3, native_menu::Place::Temperatures),
            (cmd, egui::Key::Num4, native_menu::Place::Cameras),
            (alt_cmd, egui::Key::A, native_menu::Place::Rules),
        ] {
            if ctx.input_mut(|i| i.consume_key(mods, key)) {
                self.go(place);
            }
        }
    }

    /// Les commandes ne sont possibles que liés au serveur.
    fn connected(&self) -> bool {
        matches!(self.link, Link::Connected { .. } | Link::Resyncing)
    }

    fn push_log(&mut self, line: String) {
        let time = chrono::Local::now().format("%H:%M:%S");
        self.log.push_back(format!("{time}  {line}"));
        while self.log.len() > 50 {
            self.log.pop_front();
        }
    }

    /// Affiche une erreur : elle reste jusqu'à ce qu'on la ferme. Sans commande à renvoyer.
    fn show_error(&mut self, text: String) {
        self.push_log(text.clone());
        self.error_banner = Some((Instant::now(), text));
        self.error_retry = None;
    }

    // -----------------------------------------------------------------------
    // Requêtes
    // -----------------------------------------------------------------------

    /// Envoie une requête au serveur, sauf si la liaison est perdue : aucune commande n'est
    /// acceptée sur des données qui ne sont plus à jour.
    fn request(&mut self, pending: Pending, request: Request) -> Option<u64> {
        if !self.connected() {
            self.push_log("Plus de connexion : commande non envoyée.".into());
            return None;
        }
        let command = matches!(pending, Pending::Command { .. }).then(|| request.clone());
        let id = self.backend.call(request);
        if let (Some(request), Pending::Command { .. }) = (command, &pending) {
            self.sent_commands.insert(id, request);
        }
        self.pending.insert(id, pending);
        Some(id)
    }

    /// Comme [`MatterApp::request`], mais la réponse est écrite dans `dest` par le fil réseau.
    fn download(
        &mut self,
        pending: Pending,
        request: Request,
        dest: PathBuf,
        private: bool,
    ) -> Option<u64> {
        if !self.connected() {
            self.push_log("Plus de connexion : commande non envoyée.".into());
            return None;
        }
        let id = self.backend.download(request, dest, private);
        self.pending.insert(id, pending);
        Some(id)
    }

    fn command(&mut self, what: &'static str, request: Request) {
        self.request(Pending::Command { what, node: None }, request);
    }

    /// Demande au serveur de changer le mode de la maison. Le sélecteur n'affiche que le mode
    /// que le serveur confirme (`mode_changed`) : un refus passe par le message d'erreur habituel.
    fn set_mode(&mut self, mode: HomeMode) {
        self.command(
            "Changement de mode",
            Request::json(
                "PUT",
                "/api/mode",
                &ModeRequest {
                    mode,
                    source: Some(ModeSource::Desktop),
                },
            ),
        );
    }

    fn pair(&mut self, code: String) {
        let body = PairRequest { code };
        if self
            .request(Pending::Pair, Request::json("POST", "/api/pairing", &body))
            .is_some()
        {
            self.pairing = Pairing::InProgress("Démarrage…".into());
        }
    }

    fn retry_device(&mut self, id: u64) {
        self.command(
            "Reconnexion de l'appareil",
            Request::new("POST", format!("/api/devices/{id}/retry")),
        );
    }

    fn forget_device(&mut self, id: u64) {
        self.command(
            "Oubli de l'appareil",
            Request::new("DELETE", format!("/api/devices/{id}")),
        );
    }

    fn clear_history(&mut self, id: u64) {
        self.request(
            Pending::ClearHistory(id),
            Request::new("DELETE", format!("/api/devices/{id}/history")),
        );
    }

    fn customize(&mut self, id: u64, name: Option<String>, icon: Option<Symbol>) {
        let body = CustomizeRequest { name, icon };
        self.command(
            "Personnalisation de l'appareil",
            Request::json("PUT", format!("/api/devices/{id}/customization"), &body),
        );
    }

    fn set_cover(&mut self, id: u64, command: CoverCommand) {
        // Retour immédiat : la tuile montre le mouvement demandé, sans attendre le serveur.
        let motion = match command {
            CoverCommand::Open => Some(CoverMotion::Opening),
            CoverCommand::Close => Some(CoverMotion::Closing),
            _ => None,
        };
        // Un volet d'extension (Somfy RTS) n'annonce jamais de mouvement : rien à attendre.
        let motion = motion.filter(|_| !protocol::events::is_extension_id(id));
        match motion {
            Some(motion) => {
                self.expect.insert(id, devices::Expect::motion(motion));
            }
            // Stop ou Position : on n'attend plus de mouvement précis.
            None => {
                self.expect.remove(&id);
            }
        }
        let sent = self.request(
            Pending::Command {
                what: "Commande du volet",
                node: Some(id),
            },
            Request::json(
                "POST",
                format!("/api/devices/{id}/cover"),
                &CoverRequest { command },
            ),
        );
        self.note_request(id, sent);
    }

    /// Les attentes de commandes se purgent à chaque image : réalisées ou périmées, elles ne sont
    /// plus montrées (ni dans la grille, ni dans le panneau de détail).
    fn purge_expect(&mut self, now: Instant) {
        let known = &self.model.devices;
        self.expect
            .retain(|id, e| known.get(id).is_some_and(|d| e.pending(d, now)));
    }

    /// Retient le numéro de la requête dans l'attente de l'appareil (ou l'abandonne si la
    /// requête n'est pas partie).
    fn note_request(&mut self, id: u64, sent: Option<u64>) {
        match (sent, self.expect.get_mut(&id)) {
            (Some(request), Some(e)) => e.request = Some(request),
            (None, _) => {
                self.expect.remove(&id);
            }
            _ => {}
        }
    }

    /// Allume ou éteint une lumière ou une prise : l'état demandé est montré tout de suite ; un
    /// refus remet l'affichage et passe par le message d'erreur habituel.
    fn set_on(&mut self, id: u64, on: bool) {
        self.expect.insert(id, devices::Expect::on(on));
        let command = if on {
            OnOffCommand::On
        } else {
            OnOffCommand::Off
        };
        let sent = self.request(
            Pending::Command {
                what: "Commande de l'appareil",
                node: Some(id),
            },
            Request::json(
                "POST",
                format!("/api/devices/{id}/on-off"),
                &OnOffRequest { command },
            ),
        );
        self.note_request(id, sent);
    }

    /// Le clic sur une tuile de lumière : bascule l'état affiché.
    fn toggle_device(&mut self, id: u64) {
        let now = Instant::now();
        let shown = self.model.devices.get(&id).and_then(|d| {
            self.expect
                .get(&id)
                .filter(|e| e.pending(d, now))
                .and_then(|e| e.on)
                .or_else(|| d.on_off())
        });
        self.set_on(id, !shown.unwrap_or(false));
    }

    /// Ce que demande le clic sur une tuile.
    fn apply_tiles(&mut self, out: devices::Outcome) {
        if let Some(id) = out.toggle {
            self.toggle_device(id);
        }
        if let Some((id, command)) = out.cover {
            self.set_cover(id, command);
        }
        if let Some(id) = out.detail {
            self.select(id);
        }
    }

    /// « Tester » exécute la règle **enregistrée sur le serveur** : si des modifications ne sont
    /// pas encore parties, on les envoie d'abord et le test attend leur enregistrement. Sinon
    /// il testerait la version d'avant la modification.
    fn test_rule(&mut self, id: u64) {
        if !self.connected() {
            self.push_log("Plus de connexion : commande non envoyée.".into());
            return;
        }
        if !self.rules.editing() {
            self.test_rule_now(id);
            return;
        }
        if let Some(why) = self.rules.blocked() {
            self.show_error(format!(
                "Test impossible : les modifications ne sont pas enregistrées ({why})."
            ));
            return;
        }
        self.test_after_save = Some(id);
        self.rules.save_asap(Instant::now());
        self.save_documents(Instant::now(), false);
    }

    fn test_rule_now(&mut self, id: u64) {
        self.command(
            "Test de la règle",
            Request::new("POST", format!("/api/rules/{id}/test")),
        );
    }

    /// Envoie le plan et les règles modifiés, au rythme décidé par `SyncState` (un envoi à la
    /// fois, modifications regroupées). `holding` : le pointeur est enfoncé (glisser en cours).
    fn save_documents(&mut self, now: Instant, holding: bool) {
        if let Some(plan) = self.plan.poll_save(now, holding) {
            self.send_plan(plan);
        }
        if let Some(rules) = self.rules.poll_save(now, holding) {
            self.send_rules(rules);
        }
    }

    fn send_plan(&mut self, plan: HomePlan) {
        let body = TextIds(plan.clone());
        if let Some(id) = self.request(Pending::PlanSave, Request::json("PUT", "/api/plan", &body))
        {
            self.plan.sent(id, plan);
        }
    }

    fn send_rules(&mut self, rules: protocol::automation::RuleSet) {
        let body = TextIds(rules.clone());
        if let Some(id) = self.request(
            Pending::RulesSave,
            Request::json("PUT", "/api/rules", &body),
        ) {
            self.rules.sent(id, rules);
        }
    }

    /// Fermeture de la fenêtre : envoie sans attendre le délai de calme ce qui n'est pas encore
    /// parti, puis attend les réponses du plan et des règles pendant `cap` au plus. Au pire,
    /// quelques instants de travail sont perdus ; la fenêtre ne reste jamais bloquée.
    fn flush_on_exit(&mut self, cap: Duration) {
        // Cmd+Q (« terminate: » de macOS) arrive ici sans passer par la demande de fermeture de la
        // fenêtre, donc sans question possible : au moins le journal garde la trace.
        if let Some(lost) = self.unsaved_on_exit() {
            log::warn!("fermeture avec des modifications non enregistrées : {lost}");
        }
        if !self.connected() {
            return;
        }
        if let Some(plan) = self.plan.poll_save_now() {
            self.send_plan(plan);
        }
        if let Some(rules) = self.rules.poll_save_now() {
            self.send_rules(rules);
        }
        let waiting = |app: &MatterApp| {
            app.pending
                .values()
                .any(|p| matches!(p, Pending::PlanSave | Pending::RulesSave))
        };
        let end = Instant::now() + cap;
        while waiting(self) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match self.events.recv_timeout(left) {
                Ok(event) => self.on_event(event),
                Err(_) => break,
            }
        }
    }

    /// Ce que l'on perdrait en quittant maintenant, malgré l'envoi borné de `flush_on_exit` :
    /// des modifications qui ne peuvent pas partir (liaison coupée, adresse de webhook incomplète,
    /// refus du serveur, choix « modifié ailleurs » en attente). Un brouillon complet, lui, part
    /// à la fermeture : rien à demander.
    fn unsaved_on_exit(&self) -> Option<String> {
        let mut lost: Vec<String> = Vec::new();
        for (name, editing, blocked) in [
            ("le plan", self.plan.editing(), self.plan.blocked()),
            ("les règles", self.rules.editing(), self.rules.blocked()),
        ] {
            if !editing {
                continue;
            }
            if !self.connected() {
                lost.push(format!("{name} (la liaison avec le serveur est coupée)"));
            } else if let Some(why) = blocked {
                lost.push(format!("{name} ({why})"));
            }
        }
        (!lost.is_empty()).then(|| lost.join(" ; "))
    }

    /// Demande de fermeture de la fenêtre : on pose la question s'il reste des modifications
    /// qui seraient perdues. Une seconde demande pendant la question est une insistance : elle
    /// passe.
    fn on_close_requested(&mut self) -> CloseDecision {
        if self.close_prompt.is_some() {
            return CloseDecision::Allow;
        }
        match self.unsaved_on_exit() {
            Some(lost) => {
                self.close_prompt = Some(lost.clone());
                CloseDecision::Ask(lost)
            }
            None => CloseDecision::Allow,
        }
    }

    /// Brouillons et choix en attente, pour la barre du haut : visibles depuis toutes les vues.
    fn sync_alerts(&self) -> Vec<SyncAlert> {
        let mut alerts = Vec::new();
        // (vue, [« modifié ailleurs », « non enregistré »] accordés avec le nom, état)
        for (view, names, editing, conflict, notice) in [
            (
                View::Maison,
                ["Plan modifié ailleurs", "Plan non enregistré"],
                self.plan.editing(),
                self.plan.conflict_pending(),
                self.plan.notice(),
            ),
            (
                View::Rules,
                ["Règles modifiées ailleurs", "Règles non enregistrées"],
                self.rules.editing(),
                self.rules.conflict_pending(),
                self.rules.notice(),
            ),
        ] {
            if conflict {
                alerts.push(SyncAlert {
                    view,
                    label: format!("⚠ {}", names[0]),
                    detail: format!(
                        "Un autre client a modifié cette partie pendant votre édition : \
                         choisissez quelle version garder ({}).",
                        if view == View::Maison {
                            "Maison › Plan"
                        } else {
                            view.title()
                        }
                    ),
                });
            } else if let Some(detail) = notice {
                alerts.push(SyncAlert {
                    view,
                    label: format!("⚠ {}", names[1]),
                    detail,
                });
            } else if editing && !self.connected() {
                alerts.push(SyncAlert {
                    view,
                    label: format!("⚠ {}", names[1]),
                    detail: "La liaison avec le serveur est coupée : vos modifications sont \
                             gardées et repartiront à la reconnexion."
                        .into(),
                });
            }
        }
        alerts
    }

    /// Question posée à la fermeture de la fenêtre.
    fn close_prompt_window(&mut self, ctx: &egui::Context) {
        // Plus rien à perdre (la liaison est revenue, le brouillon est parti) : plus de question.
        if self.close_prompt.is_some() && self.unsaved_on_exit().is_none() {
            self.close_prompt = None;
        }
        let Some(lost) = self.close_prompt.clone() else {
            return;
        };
        let (mut quit, mut stay) = (false, false);
        // Quitter perd les modifications : Entrée ne le valide jamais, elle vaut « Rester ».
        let keys = dialog_window(ctx, "close_prompt", 420.0, true, |ui| {
            ui.label(
                RichText::new("Modifications non enregistrées")
                    .size(theme::tokens().font.size.heading)
                    .strong(),
            );
            ui.label(format!("Ces modifications seraient perdues : {lost}."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Rester").clicked() {
                    stay = true;
                }
                if ui.button("Quitter sans enregistrer").clicked() {
                    quit = true;
                }
            });
        });
        stay |= keys.escape || keys.enter;
        if stay {
            self.close_prompt = None;
        }
        if quit {
            // La demande de fermeture qui en découle trouve la question encore posée : elle passe.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Lit l'historique de l'appareil affiché quand la fiche s'ouvre ou que la fenêtre change.
    fn maintain_series(&mut self) {
        if !self.connected() || self.view != View::Maison {
            return;
        }
        let Some(id) = self.selected else { return };
        let Some(device) = self.model.devices.get(&id) else {
            return;
        };
        let metrics = metrics_for(&device.info.caps);
        if metrics.is_empty() {
            return;
        }
        let now = now_unix();
        let entry = self.series.entry(id).or_default();
        if entry.loading.is_some()
            || entry.error.is_some()
            || !needs_fetch(entry.fetched_since, self.window, now)
        {
            return;
        }
        let since = self.window.fetch_start(now);
        let list: Vec<&str> = metrics.iter().map(|m| m.key()).collect();
        let path = format!(
            "/api/devices/{id}/history?since={since:.0}&until={now:.0}&metrics={}&limit={HISTORY_MAX_LIMIT}",
            list.join(",")
        );
        if let Some(req_id) = self.request(Pending::History { node_id: id }, Request::get(path)) {
            if let Some(entry) = self.series.get_mut(&id) {
                entry.loading = Some(req_id);
            }
        }
    }

    /// Page Températures : lit l'historique de chaque thermomètre (une requête par appareil,
    /// réduite par tranches côté serveur) quand la page s'ouvre ou que la période change.
    fn maintain_temperatures(&mut self) {
        if self.view != View::Temperatures {
            // Le plan ou les noms ont pu changer pendant ce temps : courbes à refaire.
            self.temp_cache = None;
            return;
        }
        if !self.connected() || self.temp_buckets == 0 {
            return;
        }
        let ids: Vec<u64> = self
            .model
            .devices
            .iter()
            .filter(|(_, d)| d.info.caps.temperature)
            .map(|(id, _)| *id)
            .collect();
        self.temp_series.retain(|id, _| ids.contains(id));
        let now = now_unix();
        let window = self.temp_window;
        let buckets = self.temp_buckets;
        for id in ids {
            if !self
                .temp_series
                .entry(id)
                .or_default()
                .needs_fetch(window, buckets)
            {
                continue;
            }
            let path = temps::history_path(id, window, now, buckets);
            let pending = Pending::TempHistory {
                node_id: id,
                window,
                buckets,
            };
            if let Some(req_id) = self.request(pending, Request::get(path)) {
                if let Some(entry) = self.temp_series.get_mut(&id) {
                    entry.data.loading = Some(req_id);
                }
            }
        }
    }

    /// Les courbes de la page : un thermomètre, une courbe, dans l'ordre de leurs noms.
    fn temperature_curves(&mut self, now: f64) -> Vec<temperatures::Curve> {
        let window = self.temp_window;
        let buckets = self.temp_buckets;
        let start = window.start(now);
        let mut ids: Vec<u64> = self
            .model
            .devices
            .iter()
            .filter(|(_, d)| d.info.caps.temperature)
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        // Couleur stable : tirée de l'identifiant, décalée à la première couleur libre si un autre
        // appareil l'a déjà, puis gardée (une couleur ne change plus tant que le client tourne).
        for id in &ids {
            if !self.temp_colors.contains_key(id) {
                let taken: HashSet<usize> = self.temp_colors.values().copied().collect();
                let first = temperatures::preferred_color_index(*id);
                let pick = (0..temperatures::PALETTE_LEN)
                    .map(|k| (first + k) % temperatures::PALETTE_LEN)
                    .find(|i| !taken.contains(i))
                    // Plus de couleur libre : au-delà de la palette, des teintes calculées.
                    .unwrap_or(temperatures::PALETTE_LEN + self.temp_colors.len());
                self.temp_colors.insert(*id, pick);
            }
        }
        let mut curves: Vec<temperatures::Curve> = ids
            .iter()
            .filter_map(|id| {
                let device = self.model.devices.get(id)?;
                let series = self
                    .temp_series
                    .get(id)
                    .and_then(|f| f.data.get(protocol::wire::Metric::Temperature));
                let points = series
                    .map(|s| temps::curve_points(s, start, now, buckets))
                    .unwrap_or_default();
                let gap_s = temps::gap_threshold(device.mode.as_ref(), window, buckets);
                let line = series
                    .map(|s| temps::line_segments(s, start, now, buckets, gap_s))
                    .unwrap_or_default();
                Some(temperatures::Curve {
                    node_id: *id,
                    label: temps::short_label(
                        &device.info.name,
                        self.plan.plan().room_name_of(*id),
                    ),
                    color_index: self.temp_colors[id],
                    points,
                    line,
                    gap_s: temps::gap_threshold(device.mode.as_ref(), window, buckets),
                    current: device.temperature().map(|r| r.value),
                    stale: devices::is_stale(device),
                })
            })
            .collect();
        // Deux thermomètres dans la même pièce : le nom de l'appareil les distingue.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for c in &curves {
            *seen.entry(c.label.clone()).or_default() += 1;
        }
        for c in &mut curves {
            if seen[&c.label] > 1 {
                if let Some(d) = self.model.devices.get(&c.node_id) {
                    c.label = temps::display_label(&d.info.name, Some(&c.label));
                }
            }
        }
        curves.sort_by_key(|c| c.label.to_lowercase());
        curves
    }

    fn temperatures_page(&mut self, ui: &mut egui::Ui) {
        let now = now_unix();
        // Graphique moins la graduation de l'axe vertical : une tranche par pixel.
        let first_frame = self.temp_buckets == 0;
        self.temp_buckets = temps::buckets_for_width(ui.available_width() - 70.0);
        if first_frame {
            // La largeur est connue : les lectures peuvent partir à la prochaine passe.
            ui.ctx().request_repaint();
        }
        let key = TempCacheKey {
            epoch: self.data_epoch,
            window: self.temp_window,
            second: (now / 2.0).floor() as i64,
            buckets: self.temp_buckets,
        };
        if self.temp_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let curves = self.temperature_curves(now);
            self.temp_cache = Some((key, curves));
        }
        let (key, curves) = self.temp_cache.take().expect("calculé ci-dessus");
        let mut status = temperatures::Status::default();
        for f in self.temp_series.values() {
            status.loading += usize::from(f.data.loading.is_some());
            status.truncated |= f.data.truncated;
            if let Some(e) = &f.data.error {
                if !status.errors.contains(e) {
                    status.errors.push(e.clone());
                }
            }
        }
        let mut window = self.temp_window;
        let outcome = temperatures::show(
            ui,
            &curves,
            &mut self.temp_hidden,
            &mut window,
            &status,
            now,
        );
        self.temp_cache = Some((key, curves));
        self.temp_window = window;
        if outcome.retry {
            for f in self.temp_series.values_mut() {
                f.data.error = None;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Ce que le réseau remonte
    // -----------------------------------------------------------------------

    fn pump_network(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.on_event(event);
        }
    }

    fn on_event(&mut self, event: Event) {
        self.data_epoch += 1;
        match event {
            Event::Link(link) => self.on_link(link),
            Event::Snapshot(snapshot) => self.on_snapshot(*snapshot),
            Event::Live(event) => self.on_live(*event),
            Event::Reply { id, result } => self.on_reply(id, result),
            Event::FileRead { id, result } => self.on_file_read(id, result),
            Event::Probed { url, fingerprint } => self.connect.probed(url, fingerprint),
            Event::ProbeFailed(e) | Event::LoginFailed(e) => {
                self.connect.failed(&e);
            }
            Event::Notice(text) => self.push_log(text),
        }
    }

    /// Oublie tout ce qui venait du serveur : appareils, historique, journal, notifications,
    /// code d'appairage, fenêtres en attente d'une réponse. `keep_drafts` : la liaison est
    /// seulement coupée, le plan et les règles en cours d'édition sont gardés pour la reprise
    /// (voir `SyncState::suspend`) ; sinon tout est effacé, brouillons compris, pour qu'ils ne
    /// partent jamais vers un autre serveur.
    fn clear_data(&mut self, keep_drafts: bool, wipe_texts: bool) {
        self.model.clear();
        self.events_view.clear();
        self.faces_view.clear();
        self.series.clear();
        self.temp_series.clear();
        self.pending.clear();
        self.sent_commands.clear();
        let now = Instant::now();
        if keep_drafts {
            let had_draft = self.plan.editing() || self.rules.editing();
            self.plan.suspend(now);
            self.rules.suspend(now);
            if had_draft && self.draft_server.is_none() {
                self.draft_server = self.server.clone();
            }
        } else {
            self.plan.reset();
            self.rules.reset();
            self.draft_server = None;
        }
        self.pairing = Pairing::Idle;
        self.code.clear();
        self.confirm_clear = None;
        self.confirm_forget = None;
        self.device_edit = None;
        self.selected = None;
        self.expect.clear();
        self.export_message = None;
        // Le journal et les notifications partent avec la liaison, pas à chaque nouvel essai de
        // connexion (`Link::Connecting`) : ils porteraient sinon la raison de la coupure et les
        // avis du moteur (« la session reste ouverte, mais… ») pendant une fraction de seconde.
        if wipe_texts {
            self.log.clear();
            self.toasts.clear();
            self.error_banner = None;
            self.error_retry = None;
        }
        self.test_after_save = None;
        // Les demandes d'agents sont celles de cette liaison.
        self.requests = Default::default();
        // Une vérification ou une confirmation d'import ne vaut que pour le serveur qui l'a
        // faite : on les abandonne. Seul « import accepté » reste, il n'engage plus rien.
        if !matches!(self.data_dialog, Some(DataDialog::ImportStarted)) {
            self.data_dialog = None;
        }
    }

    /// Ce que dit l'écran de connexion quand un retour à cet écran abandonne des modifications
    /// non enregistrées (jeton expiré, certificat changé, autre serveur, déconnexion). À lire
    /// **avant** `clear_data`, qui les efface.
    fn lost_drafts_text(&self) -> Option<String> {
        let mut what = Vec::new();
        if self.plan.editing() {
            what.push("du plan");
        }
        if self.rules.editing() {
            what.push("des règles");
        }
        (!what.is_empty()).then(|| {
            format!(
                "Vos modifications non enregistrées {} ont été abandonnées.",
                what.join(" et ")
            )
        })
    }

    fn on_link(&mut self, link: Link) {
        if !matches!(link, Link::Resyncing) {
            self.add_open = false;
        }
        match &link {
            // Resynchronisation : on garde l'affichage, un nouvel état complet arrive aussitôt.
            Link::Resyncing => {}
            Link::Connected {
                server_version,
                server,
            } => {
                if self.server.as_ref().is_some_and(|known| known != server)
                    || self.draft_server.as_ref().is_some_and(|d| d != server)
                {
                    // Un autre serveur que celui des brouillons et des fenêtres en cours.
                    let lost = self.lost_drafts_text();
                    self.clear_data(false, true);
                    if let Some(lost) = lost {
                        self.push_log(format!("Autre serveur : {lost}"));
                    }
                }
                if !self.connected() {
                    self.push_log(format!("Connecté au serveur (version {server_version})."));
                }
                self.server = Some(server.clone());
                self.account = self.backend.account();
                self.ever_connected = true;
                self.draft_server = None;
                self.connect.connected();
            }
            Link::Reconnecting {
                reason, retry_in_s, ..
            } => {
                self.clear_data(true, true);
                // Après l'effacement du journal : c'est ce qu'il faut voir en premier.
                self.push_log(format!(
                    "Liaison perdue : {reason} Nouvel essai dans {retry_in_s} s."
                ));
            }
            Link::LoggedOut {
                url,
                pinned,
                reason,
            } => {
                let lost = self.lost_drafts_text();
                self.clear_data(false, true);
                self.server = None;
                self.account = None;
                self.set_admin(true);
                let reason = match (reason.clone(), lost) {
                    (Some(r), Some(l)) => Some(format!("{r} {l}")),
                    (r, l) => r.or(l),
                };
                self.connect.logged_out(url.clone(), *pinned, reason);
            }
            Link::Connecting => self.clear_data(true, false),
            Link::CertificateChanged { .. } | Link::Incompatible { .. } => {
                let lost = self.lost_drafts_text();
                self.clear_data(false, true);
                self.server = None;
                self.connect.note(lost);
            }
        }
        let linked = matches!(link, Link::Connected { .. });
        self.link = link;
        if linked {
            self.ask_rights();
        }
    }

    /// Demande au serveur ce que ce compte peut faire.
    fn ask_rights(&mut self) {
        if !self.pending.values().any(|p| matches!(p, Pending::Me)) {
            self.request(Pending::Me, Request::get("/api/me"));
        }
    }

    /// Un membre voit les règles, le plan et les visages sans pouvoir les modifier.
    fn set_admin(&mut self, admin: bool) {
        self.admin = admin;
        self.plan.set_locked(!admin);
        self.rules.locked = !admin;
        self.faces_view.locked = !admin;
        if !admin {
            self.add_open = false;
            self.faces_view.open = false;
            self.device_edit = None;
            self.confirm_clear = None;
            self.confirm_forget = None;
        }
    }

    fn on_snapshot(&mut self, snapshot: Snapshot) {
        let busy = snapshot.pairing_busy;
        let (plan, rules) = self.model.apply_snapshot(snapshot);
        self.plan.on_server(plan);
        self.rules.on_server(rules);
        if busy && matches!(self.pairing, Pairing::Idle) {
            self.pairing = Pairing::InProgress("Appairage en cours…".into());
        } else if !busy
            && matches!(self.pairing, Pairing::InProgress(_))
            && !self.pending.values().any(|p| matches!(p, Pending::Pair))
        {
            // Le serveur ne fait plus d'appairage et la demande est partie : la fin a été
            // manquée (resynchronisation). Sans cela, l'écran resterait figé sur « en cours ».
            self.pairing = Pairing::Idle;
            self.code.clear();
        }
        // Les séries lues avant ne tiennent plus compte de ce qui a pu se passer : relecture.
        for s in self.series.values_mut() {
            s.invalidate();
        }
        for s in self.temp_series.values_mut() {
            s.invalidate();
        }
        // Le panneau de détail ne s'ouvre jamais tout seul ; il se ferme si son appareil a disparu.
        if !self
            .selected
            .is_some_and(|id| self.model.devices.contains_key(&id))
        {
            self.close_detail();
        }
        if std::mem::take(&mut self.add_on_arrival) {
            self.add_open = true;
        }
        if std::mem::take(&mut self.error_preview_on_arrival) {
            self.retry_device(0x00ff_ffff_ffff);
        }
        if std::mem::take(&mut self.import_preview_on_arrival) {
            self.open_import_preview();
        }
        if let Some(path) = self.import_on_arrival.take() {
            self.import_path(path);
        }
        if std::mem::take(&mut self.edit_plan_on_arrival) {
            self.plan.start_editing();
        }
        self.try_select_on_arrival();
    }

    fn try_select_on_arrival(&mut self) {
        let Some(wanted) = self.select_on_arrival.as_deref().map(str::to_lowercase) else {
            return;
        };
        if let Some(id) = self
            .model
            .devices
            .iter()
            .find(|(_, d)| d.info.name.to_lowercase().contains(&wanted))
            .map(|(id, _)| *id)
        {
            self.select(id);
            self.select_on_arrival = None;
        }
    }

    fn on_live(&mut self, event: WireEvent) {
        match self.model.apply_event(event) {
            Change::Nothing => {}
            Change::DeviceUpdated(_) => self.try_select_on_arrival(),
            Change::DeviceRemoved(id) => {
                self.series.remove(&id);
                self.temp_series.remove(&id);
                self.temp_hidden.remove(&id);
                if self.selected == Some(id) {
                    self.close_detail();
                }
            }
            Change::Reading {
                node_id,
                metric,
                value,
                at,
            } => {
                let sample = ostal_client::series::Sample { t: at, value };
                if let Some(series) = self.series.get_mut(&node_id) {
                    series.push_live(metric, sample);
                }
                if metric == protocol::wire::Metric::Temperature {
                    if let Some(fetch) = self.temp_series.get_mut(&node_id) {
                        fetch.data.push_live(metric, sample);
                    }
                }
            }
            Change::Journal(line) | Change::Detection(line) => self.push_log(line),
            Change::PairingProgress(m) => self.pairing = Pairing::InProgress(m),
            Change::PairingDone { name, .. } => {
                self.push_log(format!("Appairé : {name}"));
                self.pairing = Pairing::Success(format!(
                    "« {name} » est appairé. Lecture de sa description en cours…"
                ));
                self.toast("Appairage terminé", format!("« {name} » est appairé."));
                self.code.clear();
            }
            Change::PairingFailed { code, detail } => {
                let text = api_message(code, detail.as_deref(), None, 0);
                self.push_log(format!("Échec d'appairage : {text}"));
                self.toast("Appairage échoué", text.clone());
                self.pairing = Pairing::Failed(text);
                self.code.clear();
            }
            Change::Notification { title, message } => {
                self.push_log(format!("Notification : {title} — {message}"));
                // Client ouvert : une vraie notification du système en plus du toast.
                (self.notifier)(&title, &message);
                self.toast(&title, message);
            }
            Change::RuleRun(run) => {
                self.push_log(format!(
                    "Règle « {} » {} : {}",
                    run.name,
                    if run.ok { "exécutée" } else { "en échec" },
                    run.detail
                ));
            }
            Change::PlanChanged(plan) => self.plan.on_server(*plan),
            Change::RulesChanged(rules) => self.rules.on_server(*rules),
            // `Model::cameras` est déjà à jour ; les pages caméras le relisent à chaque image.
            Change::CamerasChanged => {}
            // « Mode : Absent (raccourci iPhone) » ; un ancien serveur ne dit pas d'où il vient.
            Change::ModeChanged(mode, source) => {
                // Le mode a bougé (peut-être par la présence) : on relit qui est à la maison.
                self.people_asked = None;
                self.push_log(match source {
                    Some(source) => format!("Mode : {} ({})", mode.label(), source.label()),
                    None => format!("Mode : {}", mode.label()),
                });
            }
        }
    }

    fn on_reply(&mut self, id: u64, result: Result<Response, NetError>) {
        let Some(pending) = self.pending.remove(&id) else {
            return;
        };
        if matches!(pending, Pending::Me) {
            match result.and_then(|r| r.json::<protocol::wire::MeView>()) {
                Ok(me) => self.set_admin(me.admin),
                // Un serveur d'avant les droits n'a pas la route : tout y est permis.
                Err(e) if e.api_code() == Some(ErrorCode::NotFound) => self.set_admin(true),
                // Coupure : on garde ce qu'on savait, relu dans un instant.
                Err(_) => self.rights_retry = Some(Instant::now() + RIGHTS_RETRY),
            }
            return;
        }
        // Un refus : le compte est peut-être devenu membre.
        if matches!(&result, Err(e) if e.api_code() == Some(ErrorCode::Forbidden)) {
            self.ask_rights();
        }
        if matches!(pending, Pending::People) {
            // Cette lecture périodique n'invalide aucun cache de données (`data_epoch`).
            self.people_pending = false;
            match result.and_then(|r| r.json::<protocol::presence::PeopleView>()) {
                Ok(view) => self.people = Some(view),
                // Un serveur plus ancien n'a pas la route : rien à montrer, sans bruit.
                Err(e)
                    if matches!(
                        e.api_code(),
                        Some(ErrorCode::NotFound | ErrorCode::MethodNotAllowed)
                    ) =>
                {
                    self.people = None;
                    self.people_unsupported = true;
                }
                // Réseau coupé ou autre : on garde ce qu'on savait.
                Err(_) => {}
            }
            return;
        }
        if matches!(pending, Pending::AgentRequests) {
            self.on_requests(result);
            return;
        }
        self.data_epoch += 1;
        match pending {
            // Traités plus haut : ces lectures périodiques n'invalident aucun cache de données.
            Pending::People | Pending::AgentRequests | Pending::Me => {}
            Pending::AgentDecision { id } => self.on_decision(id, result),
            Pending::History { node_id } => {
                let Some(entry) = self.series.get_mut(&node_id) else {
                    return;
                };
                if entry.loading != Some(id) {
                    return;
                }
                entry.loading = None;
                match result.and_then(|r| r.json::<HistoryResponse>()) {
                    Ok(h) => entry.load(h.since, h.truncated, &h.points),
                    Err(e) => entry.error = Some(e.message()),
                }
            }
            Pending::TempHistory {
                node_id,
                window,
                buckets,
            } => {
                let Some(entry) = self.temp_series.get_mut(&node_id) else {
                    return;
                };
                if entry.data.loading != Some(id) {
                    return;
                }
                entry.data.loading = None;
                match result.and_then(|r| r.json::<HistoryResponse>()) {
                    Ok(h) => {
                        entry.data.load(h.since, h.truncated, &h.points);
                        entry.window = Some(window);
                        entry.buckets = buckets;
                    }
                    Err(e) => entry.data.error = Some(e.message()),
                }
            }
            Pending::Command { what, node } => {
                // Seule l'attente de CETTE requête est touchée : un vieux refus n'efface pas ce
                // qu'on attend d'une commande plus récente.
                let ours = |expect: &HashMap<u64, devices::Expect>| {
                    node.is_some_and(|n| expect.get(&n).is_some_and(|e| e.request == Some(id)))
                };
                let sent = self.sent_commands.remove(&id);
                match result {
                    Ok(_) => {
                        if let (true, Some(n)) = (ours(&self.expect), node) {
                            if let Some(e) = self.expect.get_mut(&n) {
                                e.acked = true;
                            }
                        }
                    }
                    Err(e) => {
                        if let (true, Some(n)) = (ours(&self.expect), node) {
                            self.expect.remove(&n);
                        }
                        self.show_error(format!("{what} : {}", e.message()));
                        // L'erreur vient d'une commande : « Réessayer » la renvoie telle quelle.
                        self.error_retry = sent.map(|request| (what, request));
                    }
                }
            }
            Pending::Pair => {
                if let Err(e) = result {
                    self.toast("Appairage échoué", e.message());
                    self.pairing = Pairing::Failed(e.message());
                    self.code.clear();
                }
            }
            Pending::ClearHistory(node_id) => match result {
                Ok(_) => {
                    self.series.remove(&node_id);
                    self.push_log("Historique effacé.".into());
                }
                Err(e) => self.show_error(format!("Effacement de l'historique : {}", e.message())),
            },
            Pending::PlanSave => match result {
                Ok(r) => {
                    let stored = r.json::<TextIds<HomePlan>>().ok().map(|p| p.0);
                    self.plan.saved(id, stored);
                }
                Err(e) => {
                    let failure = Failure::of(&e);
                    let kept = !matches!(failure, Failure::Rejected);
                    if self.plan.failed(id, failure, Instant::now()) {
                        self.show_error(if kept {
                            format!(
                                "Le plan n'a pas été enregistré (brouillon gardé) : {}",
                                e.message()
                            )
                        } else {
                            format!("Le plan n'a pas été enregistré : {}", e.message())
                        });
                    }
                }
            },
            Pending::RulesSave => match result {
                Ok(r) => {
                    let stored = r
                        .json::<TextIds<protocol::automation::RuleSet>>()
                        .ok()
                        .map(|p| p.0);
                    self.rules.saved(id, stored);
                    // Les dernières modifications sont enregistrées : le test peut partir.
                    if !self.rules.editing() {
                        if let Some(rule) = self.test_after_save.take() {
                            self.test_rule_now(rule);
                        }
                    }
                }
                Err(e) => {
                    let failure = Failure::of(&e);
                    let kept = !matches!(failure, Failure::Rejected);
                    if self.rules.failed(id, failure, Instant::now()) {
                        self.test_after_save = None;
                        self.show_error(if kept {
                            format!(
                                "Les règles n'ont pas été enregistrées (brouillon gardé) : {}",
                                e.message()
                            )
                        } else {
                            format!("Les règles n'ont pas été enregistrées : {}", e.message())
                        });
                    }
                }
            },
            Pending::Csv { path } => {
                // Le fil réseau a écrit le fichier : ici il ne reste qu'à le dire.
                self.export_message = Some(match result {
                    Ok(_) => (true, format!("CSV enregistré dans {}", path.display())),
                    Err(e) => (false, format!("Export impossible : {}", e.message())),
                });
            }
            Pending::Export { path } => {
                self.data_dialog = Some(match result {
                    Ok(_) => {
                        self.push_log(format!("Export enregistré dans {}", path.display()));
                        DataDialog::Message {
                            ok: true,
                            text: format!(
                                "Exporté dans {}\n\nCe fichier contient les clés privées de \
                                 votre maison, les mots de passe de vos caméras et les heures \
                                 d'ouverture des portes : \
                                 transférez-le par AirDrop ou clé USB, ne le partagez pas, et \
                                 supprimez-le une fois l'import fait.",
                                path.display()
                            ),
                        }
                    }
                    Err(e) => DataDialog::Message {
                        ok: false,
                        text: format!("Export impossible : {}", e.message()),
                    },
                });
            }
            Pending::ReadBackup { .. } => {}
            Pending::ImportCheck { path, bytes } => {
                self.data_dialog = Some(match result.and_then(|r| r.json::<ImportResponse>()) {
                    Ok(r) => DataDialog::ConfirmImport {
                        path,
                        summary: describe_backup(&r.summary),
                        bytes,
                        server: self.server.clone(),
                        identity_warning: r.identity.as_ref().and_then(describe_identity_warning),
                        replace_armed: false,
                    },
                    Err(e) => DataDialog::Message {
                        ok: false,
                        text: format!("Import impossible : {}", e.message()),
                    },
                });
            }
            Pending::ImportApply => {
                self.data_dialog = Some(match result {
                    Ok(_) => DataDialog::ImportStarted,
                    Err(e) => DataDialog::Message {
                        ok: false,
                        text: format!("Import impossible : {}", e.message()),
                    },
                });
            }
            Pending::Connections => {
                self.connections.loaded(
                    result
                        .and_then(|r| r.json::<protocol::wire::ConnectionsResponse>())
                        .map_err(|e| {
                            // Un serveur d'avant la version 4 ne connaît pas la route.
                            if e.api_code() == Some(ErrorCode::NotFound) {
                                "Ce serveur ne gère pas encore les connexions : mettez-le à jour."
                                    .to_string()
                            } else {
                                e.message()
                            }
                        }),
                );
            }
            Pending::CutConnection { name } => {
                match result {
                    Ok(_) => self
                        .connections
                        .say(true, format!("Connexion « {name} » coupée.")),
                    // Déjà coupée : la liste relue le montre.
                    Err(e) if e.api_code() == Some(ErrorCode::NotFound) => self
                        .connections
                        .say(false, "Cette connexion était déjà fermée.".into()),
                    Err(e) => self.connections.say(false, e.message()),
                }
                self.load_connections();
            }
        }
    }

    /// Relit la liste de « Mes connexions ».
    fn load_connections(&mut self) {
        self.connections.load = connections::Load::Loading;
        if self
            .request(Pending::Connections, Request::get("/api/me/installations"))
            .is_none()
        {
            self.connections.loaded(Err(
                "Plus de connexion : la liste n'a pas pu être lue.".into()
            ));
        }
    }

    /// Coupe une connexion de cette personne (déjà confirmée dans la page).
    fn cut_connection(&mut self, id: &str, name: String) {
        self.connections.notice = None;
        let path = format!("/api/me/installations/{id}");
        if self
            .request(
                Pending::CutConnection { name },
                Request::new("DELETE", path),
            )
            .is_none()
        {
            self.connections
                .say(false, "Plus de connexion : rien n'a été coupé.".into());
        }
    }

    /// La page « Mes connexions », à la place de la vue courante.
    fn connections_page(&mut self, ui: &mut egui::Ui) {
        let (now, offset) = connections::clock();
        let route = connections::Route {
            primary: self.backend.saved_url(),
            tailscale: self
                .backend
                .alt_urls()
                .into_iter()
                .filter(|u| ostal_client::net::ServerAddr::parse(u).is_ok_and(|a| a.is_tailscale()))
                .collect(),
            via_remote: self.backend.route().map(|(_, remote)| remote),
        };
        // Défilement : avec la carte des visages, la page dépasse la fenêtre (texte de consentement).
        egui::ScrollArea::vertical()
            .id_salt("connections-page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                match self.connections.show(ui, now, offset, &route) {
                    connections::Action::None => {}
                    connections::Action::Reload => self.load_connections(),
                    connections::Action::Cut { id, name } => self.cut_connection(&id, name),
                }
                self.faces_view.sync(ui.ctx(), self.model.faces_epoch);
                self.faces_view.account_card(ui);
            });
    }

    // -----------------------------------------------------------------------
    // Menu Fichier
    // -----------------------------------------------------------------------

    /// Menu Fichier → Exporter : choisit un fichier, le serveur produit la sauvegarde.
    fn export_data(&mut self) {
        let Some(dest) = rfd::FileDialog::new()
            .set_title("Exporter mes données")
            .set_file_name(format!(
                "ostal-{}.ostal",
                chrono::Local::now().format("%Y%m%d")
            ))
            .add_filter("Sauvegarde Ostal", &["ostal"])
            .save_file()
        else {
            return;
        };
        let request = Request::get("/api/export").with_timeout(Duration::from_secs(180));
        // Le fichier est écrit (en 0600) par le fil réseau, pas par l'interface.
        if self
            .download(Pending::Export { path: dest.clone() }, request, dest, true)
            .is_some()
        {
            self.data_dialog = Some(DataDialog::Busy("Téléchargement de la sauvegarde…".into()));
        }
    }

    /// Menu Fichier → Importer : choisit une sauvegarde, le serveur la valide, on confirme.
    fn import_data(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Importer des données")
            // « matterhome » : les sauvegardes faites avant le renommage en Ostal.
            .add_filter("Sauvegarde Ostal", &["ostal", "matterhome"])
            .pick_file()
        else {
            return;
        };
        self.import_path(path);
    }

    /// Lit la sauvegarde `path` ; le serveur la valide avant toute confirmation.
    fn import_path(&mut self, path: std::path::PathBuf) {
        if !self.connected() {
            self.push_log("Plus de connexion : commande non envoyée.".into());
            return;
        }
        // La lecture (jusqu'à 128 Mo) se fait dans un fil réseau ; le contenu revient partagé.
        let id = self.backend.read_file(path.clone(), MAX_BACKUP_BYTES);
        self.pending.insert(id, Pending::ReadBackup { path });
        self.data_dialog = Some(DataDialog::Busy("Lecture de la sauvegarde…".into()));
    }

    /// La sauvegarde choisie est lue : le serveur la valide (`dry_run`) avant toute confirmation.
    fn on_file_read(&mut self, id: u64, result: Result<Arc<Vec<u8>>, NetError>) {
        let Some(Pending::ReadBackup { path }) = self.pending.remove(&id) else {
            return;
        };
        let bytes = match result {
            Ok(b) => b,
            Err(e) => {
                self.data_dialog = Some(DataDialog::Message {
                    ok: false,
                    text: format!("Import impossible : {}", e.message()),
                });
                return;
            }
        };
        let request = Request {
            body: Body::Shared(bytes.clone()),
            timeout: Duration::from_secs(180),
            ..Request::new("POST", "/api/import?dry_run=1")
        };
        if self
            .request(Pending::ImportCheck { path, bytes }, request)
            .is_some()
        {
            self.data_dialog = Some(DataDialog::Busy("Vérification de la sauvegarde…".into()));
        } else {
            self.data_dialog = None;
        }
    }

    /// Fenêtre d'information ou de confirmation du menu Fichier.
    fn data_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.data_dialog else {
            return;
        };
        let mut close = false;
        let mut confirmed = false;
        let mut replace_confirmed = false;
        let mut set_armed: Option<bool> = None;
        // Remplacer les données du serveur est destructif : Entrée ne le valide jamais.
        let destructive = matches!(dialog, DataDialog::ConfirmImport { .. });
        let keys = dialog_window(ctx, "data_card", 420.0, destructive, |ui| {
            ui.label(
                RichText::new("Données")
                    .size(theme::tokens().font.size.heading)
                    .strong(),
            );
            match dialog {
                DataDialog::Busy(text) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(text);
                    });
                    close = ui.button("Fermer").clicked();
                }
                DataDialog::Message { ok, text } => {
                    let color = if *ok {
                        theme::palette(ui).ok
                    } else {
                        theme::palette(ui).error
                    };
                    ui.colored_label(color, text);
                    ui.add_space(6.0);
                    close = ui.button("OK").clicked();
                }
                DataDialog::ConfirmImport {
                    path,
                    summary,
                    identity_warning,
                    replace_armed,
                    ..
                } => {
                    ui.label(format!("Importer {} ?", path.display()));
                    ui.label(summary);
                    ui.add_space(4.0);
                    ui.label(
                        "Les données du serveur seront remplacées. Le serveur redémarre pour \
                             appliquer l'import (une copie de secours de ses données est gardée \
                             à côté) ; l'application se reconnecte toute seule.",
                    );
                    ui.add_space(6.0);
                    match (identity_warning, *replace_armed) {
                        (None, _) => {
                            (confirmed, close) = mac_confirm(ui, "Importer");
                        }
                        (Some(warning), armed) => {
                            // Une seule étape : la case à cocher arme le bouton
                            // destructif (Bureau-Donnees).
                            ui.colored_label(theme::palette(ui).error, warning);
                            let mut checked = armed;
                            ui.checkbox(&mut checked, "Remplacer l'identité du serveur");
                            if checked != armed {
                                set_armed = Some(checked);
                            }
                            if !armed {
                                ui.label(
                                    RichText::new("Cochez la case pour continuer.")
                                        .small()
                                        .color(theme::palette(ui).text_secondary),
                                );
                            }
                            ui.add_space(6.0);
                            let (yes, no) =
                                mac_confirm_if(ui, "Oui, remplacer l'identité et importer", armed);
                            replace_confirmed = yes;
                            close = no;
                        }
                    }
                }
                DataDialog::ImportStarted => {
                    ui.label(
                        "Import accepté. Le serveur redémarre pour l'appliquer : la \
                             connexion va se couper puis revenir d'elle-même.",
                    );
                    ui.add_space(6.0);
                    close = ui.button("OK").clicked();
                }
            }
        });
        // « Fermer », « OK » ou « Annuler », au clavier.
        let busy = matches!(self.data_dialog, Some(DataDialog::Busy(_)));
        close |= keys.escape || (keys.enter && !busy);
        if let Some(armed) = set_armed {
            if let Some(DataDialog::ConfirmImport { replace_armed, .. }) = &mut self.data_dialog {
                *replace_armed = armed;
            }
        } else if confirmed {
            self.confirm_import(false);
        } else if replace_confirmed {
            self.confirm_import(true);
        } else if close {
            self.data_dialog = None;
        }
    }

    /// « Importer » : envoie la sauvegarde vérifiée, mais seulement au serveur qui l'a vérifiée.
    ///
    /// `replace_identity` : l'utilisateur a confirmé séparément le remplacement de l'identité
    /// Matter. Sans lui, une sauvegarde d'une autre identité ne part pas du tout ; avec lui, le
    /// paramètre `replace_identity=1` est ajouté.
    fn confirm_import(&mut self, replace_identity: bool) {
        let Some(DataDialog::ConfirmImport {
            bytes,
            server,
            identity_warning,
            replace_armed,
            ..
        }) = self.data_dialog.take()
        else {
            return;
        };
        if identity_warning.is_some() && !(replace_identity && replace_armed) {
            self.data_dialog = Some(DataDialog::Message {
                ok: false,
                text: "Import annulé : l'identité Matter diffère, elle doit être remplacée par \
                       une confirmation séparée."
                    .into(),
            });
            return;
        }
        if server.is_none() || server != self.server {
            self.data_dialog = Some(DataDialog::Message {
                ok: false,
                text: "Import annulé : le serveur n'est plus celui qui a vérifié cette \
                       sauvegarde. Choisissez-la de nouveau."
                    .into(),
            });
            return;
        }
        let request = Request {
            body: Body::Shared(bytes),
            timeout: Duration::from_secs(180),
            ..Request::new("POST", import_path(identity_warning.is_some()))
        };
        self.data_dialog = if self.request(Pending::ImportApply, request).is_some() {
            Some(DataDialog::Busy("Envoi de la sauvegarde…".into()))
        } else {
            None
        };
    }

    /// Export CSV d'un appareil : le serveur produit le fichier pour la fenêtre affichée.
    fn export_csv(&mut self, id: u64) {
        let Some(device) = self.model.devices.get(&id) else {
            return;
        };
        let safe_name: String = device
            .info
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let Some(dest) = rfd::FileDialog::new()
            .set_title("Exporter en CSV")
            .set_file_name(format!(
                "matter-{}-{}.csv",
                safe_name,
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ))
            .add_filter("Fichier CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        let now = now_unix();
        let path = format!(
            "/api/devices/{id}/history.csv?since={:.0}&until={now:.0}",
            self.window.start(now)
        );
        if self
            .download(
                Pending::Csv { path: dest.clone() },
                Request::get(path).with_timeout(Duration::from_secs(120)),
                dest,
                false,
            )
            .is_some()
        {
            self.export_message = Some((true, "Export en cours…".into()));
        }
    }

    // -----------------------------------------------------------------------
    // Dessin
    // -----------------------------------------------------------------------

    /// Un appairage est en cours (d'ici ou d'un autre appareil) : pas de second.
    fn pairing_busy(&self) -> bool {
        matches!(self.pairing, Pairing::InProgress(_))
            || self.model.pairing_busy
            || self.pending.values().any(|p| matches!(p, Pending::Pair))
    }

    fn pairing_panel(&mut self, ui: &mut egui::Ui) {
        let p = *theme::palette(ui);
        let busy = self.pairing_busy();
        ui.label(
            RichText::new("Code de l'app Maison : 11 chiffres, ou code QR « MT:… ».")
                .color(p.text_secondary),
        );
        let response = ui.add_enabled(
            !busy,
            egui::TextEdit::singleline(&mut self.code)
                .hint_text("1234-567-8901")
                .desired_width(f32::INFINITY),
        );
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !busy && !self.code.trim().is_empty();
        let clicked = ui
            .add_enabled_ui(ready, |ui| theme::primary_button(ui, "Appairer"))
            .inner
            .clicked();
        if !ready && !busy {
            ui.label(
                RichText::new("Saisissez le code pour continuer.")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        }
        if (clicked || enter) && ready {
            let code = self.code.trim().to_string();
            self.pair(code);
        }
        match &self.pairing {
            Pairing::Idle => {
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Appairage en cours…").color(p.text_secondary));
                    });
                }
            }
            Pairing::InProgress(m) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(m).color(p.text_secondary));
                });
            }
            Pairing::Success(m) => {
                theme::state_word(ui, theme::StateWord::Ok, m);
            }
            Pairing::Failed(m) => {
                theme::state_word(ui, theme::StateWord::Error, m);
            }
        }
    }

    /// Entrer en mode Modifier ferme le détail : sélection, nom en cours, confirmation.
    fn sync_edit_mode(&mut self, was_editing: bool) {
        if !was_editing && self.plan.is_editing() {
            self.close_detail();
        }
    }

    /// Ferme le panneau de détail (et ce qui s'y préparait).
    fn close_detail(&mut self) {
        self.selected = None;
        self.device_edit = None;
        self.confirm_clear = None;
        self.confirm_forget = None;
        self.export_message = None;
    }

    /// Ouvre le détail d'un appareil. Si ce n'est pas celui déjà ouvert, le nom en cours de
    /// saisie, les confirmations (effacer, oublier) et le message d'export ne le suivent pas :
    /// ils concernaient l'autre appareil.
    fn select(&mut self, id: u64) {
        if self.selected != Some(id) {
            self.device_edit = None;
            self.confirm_clear = None;
            self.confirm_forget = None;
            self.export_message = None;
        }
        self.selected = Some(id);
    }

    /// Une notification dans l'application (pas celle du système).
    fn toast(&mut self, title: &str, message: String) {
        self.toasts.push(Toast {
            title: title.into(),
            message,
            until: Instant::now() + TOAST_LIFETIME,
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    /// L'appareil sélectionné, s'il existe encore.
    fn selected_device(&self) -> Option<u64> {
        self.selected
            .filter(|id| self.model.devices.contains_key(id))
    }

    /// Fenêtre ouverte par « + Ajouter » : l'appairage d'un appareil, dans une carte de 380 px
    /// centrée sur un voile. Entrée lance « Appairer », Échap ferme.
    fn add_window(&mut self, ctx: &egui::Context) {
        if !self.add_open {
            return;
        }
        let mut close = false;
        let keys = dialog_window(ctx, "add_card", 380.0, false, |ui| {
            let line = egui::Stroke::new(1.0, theme::palette(ui).line);
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.bg_stroke = line;
            w.hovered.bg_stroke = line;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Ajouter un appareil")
                        .size(theme::tokens().font.size.heading)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("×").frame(false))
                        .on_hover_text("Fermer")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            self.pairing_panel(ui);
        });
        close |= keys.escape;
        // Depuis le champ du code, Entrée est déjà prise par le champ (`pairing_panel`).
        if keys.enter && !self.code.trim().is_empty() && !self.pairing_busy() {
            let code = self.code.trim().to_string();
            self.pair(code);
        }
        if close {
            self.add_open = false;
        }
    }

    /// Échap ferme le panneau de détail. Pendant l'édition du nom (ou la confirmation
    /// d'effacement), elle annule cela sans fermer le panneau.
    fn detail_escape(&mut self, ctx: &egui::Context) {
        // Échap appartient d'abord au menu, à la liste ou à la fenêtre ouverte au premier plan.
        if self.selected_device().is_none()
            || egui::Popup::is_any_open(ctx)
            || self.add_open
            || self.data_dialog.is_some()
            || self.close_prompt.is_some()
            || self.plan.has_window()
            || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            return;
        }
        let editing = self.selected.is_some_and(|id| {
            self.device_edit.as_ref().is_some_and(|e| e.node_id == id)
                || self.confirm_clear == Some(id)
                || self.confirm_forget == Some(id)
        });
        if editing {
            self.device_edit = None;
            self.confirm_clear = None;
            self.confirm_forget = None;
        } else {
            self.close_detail();
        }
    }

    /// Le détail est-il assez à l'étroit pour remplacer la grille plutôt que de se mettre à côté ?
    fn detail_is_narrow(ctx: &egui::Context) -> bool {
        ctx.content_rect().width() < theme::tokens().size.detail_narrow
    }

    /// Le panneau de détail, à droite de la vue (inspecteur) : redimensionnable, de la largeur
    /// des tokens. Sur une fenêtre étroite il n'est pas dessiné ici : `detail_sheet` l'ouvre en
    /// feuille par-dessus la page.
    fn detail_panel(&mut self, ui: &mut egui::Ui, layout: &devices::Layout) {
        if self.selected_device().is_none() {
            return;
        }
        self.detail_escape(&ui.ctx().clone());
        if self.selected_device().is_none() || Self::detail_is_narrow(ui.ctx()) {
            return;
        }
        let size = theme::tokens().size;
        let surface = theme::palette(ui).surface;
        // Largeur fixe de 360 px, fond de carte : la Liste se resserre à côté.
        egui::Panel::right("device_detail")
            .resizable(false)
            .exact_size(size.detail_panel)
            .frame(
                egui::Frame::new()
                    .fill(surface)
                    .inner_margin(egui::Margin::symmetric(18, 16)),
            )
            .show(ui, |ui| {
                // 360 px moins les marges : rien ne doit élargir la fiche.
                ui.set_max_width(size.detail_panel - 36.0);
                self.details(ui, layout)
            });
    }

    /// Fenêtre étroite (sous `detail_narrow`) : la fiche s'ouvre en feuille, par-dessus la page,
    /// sur un voile ; le haut est arrondi (`radius.sheet`). Un clic sur le voile ou Échap la
    /// ferme. Rend `true` s'il l'a dessinée.
    #[allow(deprecated)]
    fn detail_sheet(&mut self, ui: &mut egui::Ui, layout: &devices::Layout) -> bool {
        if self.selected_device().is_none() || !Self::detail_is_narrow(ui.ctx()) {
            return false;
        }
        let ctx = ui.ctx().clone();
        let t = theme::tokens();
        let p = *theme::palette(ui);
        let screen = ctx.content_rect();
        let mut close = false;
        egui::Area::new(egui::Id::new("sheet_veil"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(&ctx, |ui| {
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_black_alpha(90));
                if ui.allocate_rect(screen, egui::Sense::click()).clicked() {
                    close = true;
                }
            });
        let width = (screen.width() - 32.0).clamp(280.0, 560.0);
        let height = (screen.height() * 0.85).max(200.0);
        let r = t.radius.sheet;
        egui::Area::new(egui::Id::new("sheet"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, 0.0])
            .show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.line))
                    .corner_radius(egui::CornerRadius {
                        nw: r,
                        ne: r,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin::symmetric(18, 16))
                    .show(ui, |ui| {
                        ui.set_width(width - 36.0);
                        ui.set_max_height(height - 32.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(egui::Button::new("OK").frame(false))
                                        .on_hover_text("Fermer la fiche")
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .show(ui, |ui| self.details(ui, layout));
                    });
            });
        if close {
            self.close_detail();
        }
        true
    }

    /// Le contenu du panneau : l'en-tête (icône, nom, pièce, valeur, commande principale), la
    /// courbe seulement si l'appareil en a une, les actions, puis les infos techniques repliées.
    fn details(&mut self, ui: &mut egui::Ui, layout: &devices::Layout) {
        let Some(id) = self.selected else {
            return;
        };
        // Appareils exposés par ce nœud, s'il est un pont (calculé avant d'emprunter la fiche).
        let children: Vec<(u64, String, String)> = self
            .model
            .devices
            .values()
            .filter(|d| d.info.bridge.is_some_and(|b| b.node_id == id))
            .map(|d| {
                (
                    d.info.node_id,
                    format!("{} {}", plan::glyph(plan::icon_of(d)), d.info.name),
                    d.summary(),
                )
            })
            .collect();
        let bridge_name = self.selected.and_then(|id| {
            let link = self.model.devices.get(&id)?.info.bridge?;
            Some(
                self.model
                    .devices
                    .get(&link.node_id)
                    .map_or_else(|| format!("{:016X}", link.node_id), |b| b.info.name.clone()),
            )
        });
        let room_name = layout.room_of(id);
        let expect = self.expect.get(&id).copied();
        let Some(device) = self.model.devices.get_mut(&id) else {
            return;
        };
        let fresh_edit = customize::DeviceEdit::from_info(&device.info);

        let mut retry = false;
        let mut forget = false;
        let mut clear = false;
        let mut customize = false;
        let mut close = false;
        let mut open_device = None;
        let mut cover_command = None;
        let mut switch_to = None;
        let mut requests = ViewRequests::default();
        let p = theme::palette(ui);
        let t = theme::tokens();
        let tile = devices::tile_of(device, expect.as_ref());
        let caps = device.info.caps;
        let has_curve = devices::has_curve(device);

        // 1. En-tête : grande icône, nom, pièce ; la valeur en grand quand aucune courbe ne la
        // montre déjà ; la commande principale (interrupteur) d'une lumière ou d'une prise.
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(46.0), egui::Sense::hover());
            tile_icons::paint(
                ui.painter(),
                rect.center(),
                40.0,
                tile.icon,
                p,
                if tile.dim { 0.5 } else { 1.0 },
            );
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(&device.info.name)
                        .size(t.font.size.heading + 2.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(&room_name)
                        .size(t.font.size.caption)
                        .color(p.text_secondary),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button("Fermer").clicked();
            });
        });
        if !has_curve {
            if let Some(value) = &tile.value {
                ui.label(
                    RichText::new(value)
                        .size(t.font.size.display)
                        .color(if tile.value_warn { p.warn } else { p.text }),
                );
            }
        }
        // Le petit texte (humidité, pile…) ne double pas ce que la courbe montre déjà ; seul
        // l'anormal reste.
        if let Some((severity, text)) = tile
            .small
            .as_ref()
            .filter(|(severity, _)| severity.is_some() || !has_curve)
        {
            let color = severity.map_or(p.text_secondary, |s| s.color(p));
            ui.label(RichText::new(text).size(t.font.size.body).color(color));
        }
        if caps.on_off && !tile.dim {
            let mut on = expect
                .and_then(|e| e.on)
                .or_else(|| device.on_off())
                .unwrap_or(false);
            ui.horizontal(|ui| {
                if theme::toggle_switch(ui, &mut on, "Allumée").changed() {
                    switch_to = Some(on);
                }
                ui.label(RichText::new("Allumer ou éteindre").color(p.text_secondary));
            });
        }
        ui.add_space(t.space.sm);

        // Tout ce qui est sous l'en-tête défile, dans la hauteur restante du panneau.
        let window = &mut self.window;
        let empty_series = DeviceSeries::default();
        let series = self.series.get(&id).unwrap_or(&empty_series);
        let export_message = &self.export_message;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Un appareil injoignable : la raison et le délai du nouvel essai, en tête, pas
                // repliés dans les infos techniques.
                if let WireStatus::Unreachable { retry_in_s, .. } = &device.status {
                    theme::banner_frame(ui, theme::Banner::Warn).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Cet appareil ne répond plus").strong());
                        if let Some(why) = unreachable_text(&device.status) {
                            ui.label(why);
                        }
                        if device.retrying {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RETRYING);
                            });
                        } else if *retry_in_s > 0 {
                            ui.label(format!("Nouvel essai automatique sous {retry_in_s} s."));
                        }
                    });
                    ui.add_space(t.space.sm);
                }

                // 2. La courbe et les périodes, seulement si l'appareil en a une.
                if caps.temperature {
                    thermometer::show(ui, device, series, window, export_message, &mut requests);
                    ui.separator();
                }
                if caps.contact {
                    sensors::door(ui, device, series, window, &mut requests);
                    ui.separator();
                }
                if caps.power || caps.energy {
                    sensors::power(ui, device, series, window, &mut requests);
                    ui.separator();
                }
                if caps.cover {
                    cover_command = sensors::cover(ui, device, series, window, &mut requests);
                    ui.separator();
                }
                if !children.is_empty() {
                    ui.heading("Appareils exposés par ce pont");
                    for (child_id, label, summary) in &children {
                        ui.horizontal(|ui| {
                            if ui.link(label).clicked() {
                                open_device = Some(*child_id);
                            }
                            if !summary.is_empty() {
                                ui.small(summary);
                            }
                        });
                    }
                    ui.separator();
                }
                if !caps.any()
                    && children.is_empty()
                    && (!device.info.device_types.is_empty() || device.last_seen.is_some())
                {
                    ui.label("Cet appareil n'expose aucune mesure suivie par cette application.");
                } else if !caps.any() && children.is_empty() {
                    ui.label(
                        "Description de l'appareil pas encore lue (il est peut-être endormi).",
                    );
                }
                // 3. Les actions de l'appareil.
                ui.horizontal_wrapped(|ui| {
                    retry = ui.button("Reconnecter").clicked();
                    let editing = self.device_edit.as_ref().is_some_and(|e| e.node_id == id);
                    if !editing
                        && self.admin
                        && ui
                            .button("Nom et icône")
                            .on_hover_text("Personnaliser le nom et l'icône")
                            .clicked()
                    {
                        customize = true;
                    }
                    if !self.admin {
                        // Effacer et oublier : administrateurs seulement.
                    } else if self.confirm_clear == Some(id) {
                        ui.label("Effacer tout l'historique de cet appareil ?");
                        clear = ui
                            .button(RichText::new("Oui, effacer").color(p.error))
                            .clicked();
                        if ui.button("Annuler").clicked() {
                            self.confirm_clear = None;
                        }
                    } else if ui
                        .button("Effacer l'historique")
                        .on_hover_text(
                            "Supprime les mesures enregistrées sur le serveur pour cet appareil.",
                        )
                        .clicked()
                    {
                        self.confirm_clear = Some(id);
                    }
                    if self.admin && device.info.bridge.is_none() {
                        if self.confirm_forget == Some(id) {
                            ui.label("Oublier cet appareil ?");
                            forget = ui
                                .button(RichText::new("Oui, oublier").color(p.error))
                                .clicked();
                            if ui.button("Annuler").clicked() {
                                self.confirm_forget = None;
                            }
                        } else if ui
                            .button("Oublier")
                            .on_hover_text(
                                "Retire l'appareil de cette application (il reste dans Apple Home).",
                            )
                            .clicked()
                        {
                            self.confirm_forget = Some(id);
                        }
                    }
                });
                let mut save = None;
                if let Some(edit) = self.device_edit.as_mut().filter(|e| e.node_id == id) {
                    match customize::editor(ui, edit, &device.info.device_name) {
                        Some(customize::EditResult::Save) => save = Some(edit.clone()),
                        Some(customize::EditResult::Cancel) => self.device_edit = None,
                        None => {}
                    }
                }
                if let Some(edit) = save {
                    self.device_edit = None;
                    self.pending_customize = Some((id, edit.name, edit.icon));
                }

                // 4. Infos techniques, repliées par défaut.
                egui::CollapsingHeader::new("Infos techniques")
                    .default_open(false)
                    .show(ui, |ui| {
                        let (status_color, status_text) = status_badge(p, &device.status);
                        let kind = if device.info.device_types.is_empty() {
                            "Type inconnu".to_string()
                        } else {
                            device.info.device_types.join(", ")
                        };
                        let now = now_unix();
                        egui::Grid::new(("detail_info", id))
                            .num_columns(2)
                            .spacing([t.space.md, 3.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("État").color(p.text_secondary));
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(status_color, format!("● {status_text}"));
                                    if let WireStatus::Unreachable { retry_in_s, .. } =
                                        &device.status
                                    {
                                        if device.retrying {
                                            ui.label(format!("— {RETRYING}"));
                                        } else if *retry_in_s > 0 {
                                            ui.label(format!(
                                                "— nouvel essai automatique sous {retry_in_s} s"
                                            ));
                                        }
                                    }
                                });
                                ui.end_row();
                                if let Some(why) = unreachable_text(&device.status) {
                                    ui.label("");
                                    ui.small(RichText::new(why).color(p.text_secondary));
                                    ui.end_row();
                                }
                                if let Some(b) = device.battery() {
                                    let low = device.battery_low();
                                    let color = if low || b < 20.0 { p.error } else { p.ok };
                                    let warn = if low {
                                        " — pile faible, à remplacer"
                                    } else {
                                        ""
                                    };
                                    ui.label(RichText::new("Pile").color(p.text_secondary));
                                    ui.colored_label(color, format!("{b:.0} %{warn}"));
                                    ui.end_row();
                                }
                                theme::detail_row(ui, "Type", kind);
                                theme::detail_row(ui, "Nœud", format!("{id:016X}"));
                                theme::detail_row(
                                    ui,
                                    "Dernière communication",
                                    device.last_seen.map_or("jamais".into(), |t| ago(now - t)),
                                );
                                let meta: Vec<String> =
                                    [device.info.vendor.clone(), device.info.product.clone()]
                                        .into_iter()
                                        .flatten()
                                        .collect();
                                if !meta.is_empty() {
                                    theme::detail_row(ui, "Fabricant", meta.join(" — "));
                                }
                                if device.info.custom_name.is_some() {
                                    theme::detail_row(
                                        ui,
                                        "Nom de l'appareil",
                                        device.info.device_name.clone(),
                                    );
                                }
                                if let (Some(link), Some(bridge_name)) =
                                    (device.info.bridge, &bridge_name)
                                {
                                    ui.label(RichText::new("Exposé par").color(p.text_secondary));
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(format!(
                                            "{bridge_name} (endpoint {})",
                                            link.endpoint
                                        ));
                                        if ui.small_button("Voir le pont").clicked() {
                                            open_device = Some(link.node_id);
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            });

        if let Some(on) = switch_to {
            self.set_on(id, on);
        }
        if requests.retry {
            if let Some(s) = self.series.get_mut(&id) {
                s.error = None;
            }
        }
        if requests.export_csv {
            self.export_csv(id);
        }
        if retry {
            self.retry_device(id);
        }
        if let Some(command) = cover_command {
            self.set_cover(id, command);
        }
        if let Some(other) = open_device {
            self.select(other);
        }
        if customize {
            self.device_edit = Some(fresh_edit);
        }
        if close {
            self.close_detail();
        }
        if let Some((node, name, icon)) = self.pending_customize.take() {
            self.customize(node, Some(name), icon);
        }
        if forget {
            self.confirm_forget = None;
            self.forget_device(id);
            self.close_detail();
        }
        if clear {
            self.confirm_clear = None;
            self.clear_history(id);
        }
    }

    /// Les notifications d'information : en haut à droite, sous les onglets, 320 px, 5 au plus.
    /// Elles s'effacent seules après `TOAST_LIFETIME` ; les erreurs, elles, restent (bandeau).
    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let mut dismissed = None;
        let top = 52.0 + 36.0 + 42.0 + 12.0;
        for (i, t) in self.toasts.iter().enumerate() {
            egui::Area::new(egui::Id::unique(("toast", i)))
                .anchor(egui::Align2::RIGHT_TOP, [-24.0, top + i as f32 * 76.0])
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    theme::card_frame(ui)
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .shadow(egui::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: Color32::from_black_alpha(46),
                        })
                        .show(ui, |ui| {
                            ui.set_width(296.0);
                            ui.horizontal_top(|ui| {
                                ui.label("🔔");
                                ui.vertical(|ui| {
                                    ui.set_width(236.0);
                                    ui.label(RichText::new(&t.title).strong());
                                    ui.label(
                                        RichText::new(&t.message)
                                            .color(theme::palette(ui).text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Min),
                                    |ui| {
                                        if ui
                                            .add(egui::Button::new("×").frame(false))
                                            .on_hover_text("Fermer")
                                            .clicked()
                                        {
                                            dismissed = Some(i);
                                        }
                                    },
                                );
                            });
                        });
                });
        }
        if let Some(i) = dismissed {
            self.toasts.remove(i);
        }
    }
}

/// Les touches qu'une fenêtre a reçues pour elle.
#[derive(Default, Clone, Copy)]
struct DialogKeys {
    /// Entrée : l'action par défaut de la fenêtre.
    enter: bool,
    /// Échap : annuler ou fermer.
    escape: bool,
}

/// Retire Entrée de cette image, avec ou sans ⌘, Ctrl ou Maj : egui « clique » le bouton qui a
/// le focus dès que la touche est là, quels que soient les modificateurs. Vrai s'il y en avait une.
fn take_enter(ctx: &egui::Context) -> bool {
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| {
            !matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    ..
                }
            )
        });
        i.events.len() != before
    })
}

/// Une fenêtre de l'app, posée sur un voile (`egui::Modal`, comme les feuilles d'Ostal Server) :
/// ni clic ni tabulation ne passent derrière. `destructive` : la fenêtre porte une action qui ne
/// se défait pas ; Entrée est alors retirée avant que les boutons ne la voient (egui cliquerait
/// celui qui a le focus) et vaut « Annuler ».
fn dialog_window(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    destructive: bool,
    contents: impl FnOnce(&mut egui::Ui),
) -> DialogKeys {
    let p = *theme::tokens().palette(ctx.global_style().visuals.dark_mode);
    let consume = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    let taken = destructive && take_enter(ctx);
    // Lu avant le dessin : un champ rend le focus à Entrée.
    let elsewhere = ctx.memory(|m| m.focused()).is_some();
    let out = egui::Modal::new(egui::Id::unique(id))
        .backdrop_color(Color32::from_rgba_unmultiplied(16, 35, 45, 107))
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .stroke(egui::Stroke::new(1.0, p.line))
                .corner_radius(egui::CornerRadius::same(theme::tokens().radius.card))
                .inner_margin(egui::Margin::same(22))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(64),
                }),
        )
        .show(ctx, |ui| {
            ui.set_width(width - 44.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            contents(ui);
        });
    if !out.is_top_modal || out.any_popup_open {
        return DialogKeys::default();
    }
    DialogKeys {
        enter: taken || (!destructive && !elsewhere && consume(egui::Key::Enter)),
        escape: consume(egui::Key::Escape),
    }
}

/// Les boutons d'une confirmation sur Mac : `[Destructif] [Annuler]` à droite, Annuler plein et
/// par défaut (kit §15). Rend (destructif cliqué, annulé).
fn mac_confirm(ui: &mut egui::Ui, destructive: &str) -> (bool, bool) {
    mac_confirm_if(ui, destructive, true)
}

/// Comme [`mac_confirm`], le bouton destructif étant grisé tant que `enabled` est faux.
fn mac_confirm_if(ui: &mut egui::Ui, destructive: &str, enabled: bool) -> (bool, bool) {
    let (mut yes, mut cancel) = (false, false);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cancel = theme::primary_button(ui, "Annuler").clicked();
        ui.add_enabled_ui(enabled, |ui| {
            yes = theme::destructive_button(ui, destructive).clicked();
        });
    });
    (yes, cancel)
}

/// Chemin de l'import réel : `replace_identity=1` seulement quand l'utilisateur a confirmé
/// séparément le remplacement de l'identité.
fn import_path(replace_identity: bool) -> &'static str {
    if replace_identity {
        "/api/import?replace_identity=1"
    } else {
        "/api/import"
    }
}

/// Avertissement quand la sauvegarde porte une autre identité Matter (fabric) que le serveur.
fn describe_identity_warning(identity: &ImportIdentity) -> Option<String> {
    if !identity.differs {
        return None;
    }
    let devices = |i: &IdentityInfo| {
        format!(
            "fabric {}, {} appareil{}",
            i.fabric_id,
            i.devices,
            if i.devices > 1 { "s" } else { "" }
        )
    };
    let current = match &identity.current {
        Some(c) => format!("celle du serveur ({})", devices(c)),
        None => "celle du serveur (illisible)".into(),
    };
    Some(format!(
        "ATTENTION : cette sauvegarde porte une AUTRE identité Matter ({}) que {current}. \
         Si vous continuez, les appareils appairés avec l'identité du serveur ne seront plus \
         reconnus : il faudra les réappairer un par un.",
        devices(&identity.incoming)
    ))
}

/// « 12 appareils, 7 pièces, 4 règles, sauvegarde du … ».
fn describe_backup(s: &ImportSummary) -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n > 1 { many } else { one });
    let when = chrono::DateTime::parse_from_rfc3339(&s.created)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d/%m/%Y à %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| s.created.clone());
    let mut text = format!(
        "{}, {}, {}, sauvegarde du {when}.",
        plural(s.devices, "appareil", "appareils"),
        plural(s.rooms, "pièce", "pièces"),
        plural(s.rules, "règle", "règles"),
    );
    if s.cameras > 0 {
        text.insert_str(
            text.find(", sauvegarde du").unwrap_or(text.len()),
            &format!(", {}", plural(s.cameras, "caméra", "caméras")),
        );
    }
    if !s.disabled_rules.is_empty() {
        let names: Vec<String> = s
            .disabled_rules
            .iter()
            .map(|n| format!("« {n} »"))
            .collect();
        text.push_str(&format!(
            " {} désactivée(s) à l'import, adresse de webhook incomplète (contenu conservé, à \
             corriger puis réactiver) : {}.",
            plural(s.disabled_rules.len(), "règle", "règles"),
            names.join(", ")
        ));
    }
    text
}

fn status_badge(p: &theme::Palette, status: &WireStatus) -> (Color32, &'static str) {
    match status {
        WireStatus::Online => (p.ok, "Répond"),
        WireStatus::Connecting => (p.warn, "Connexion…"),
        WireStatus::Unreachable { .. } => (p.error, "Ne répond plus"),
    }
}

/// Sur la fiche d'un appareil en panne, pendant que le serveur essaie de le joindre.
const RETRYING: &str = "Connexion… (nouvel essai en cours)";

/// Raison affichée pour un appareil injoignable.
fn unreachable_text(status: &WireStatus) -> Option<String> {
    match status {
        WireStatus::Unreachable { code, detail, .. } => {
            Some(api_message(*code, detail.as_deref(), None, 0))
        }
        _ => None,
    }
}

/// « il y a 12 s », « il y a 3 min », « il y a 2 h ».
pub fn ago(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    match s {
        0..=59 => format!("il y a {s} s"),
        60..=3599 => format!("il y a {} min", s / 60),
        _ => format!("il y a {} h", s / 3600),
    }
}

impl MatterApp {
    /// La page Maison : la rangée du haut (segment Liste · Plan, menu Affichage ou outils du
    /// plan), puis la Liste en cartes par pièce, le Plan, ou le mode Modifier mon ordre.
    fn maison_page(&mut self, ui: &mut egui::Ui, layout: &devices::Layout) {
        if let Some(mut edit) = self.room_edit.take() {
            let action =
                maison::show_edit(ui, &mut edit, self.plan.plan(), layout, &self.affichage);
            let (_, rooms) = maison::shown_rooms(self.plan.plan(), layout);
            match action {
                maison::EditAction::None => self.room_edit = Some(edit),
                maison::EditAction::Order(order) => {
                    let saved = affichage::order_to_save(&order, &rooms);
                    self.set_affichage(|a| a.ordre = saved);
                    self.room_edit = Some(edit);
                }
                maison::EditAction::Reset => {
                    self.set_affichage(|a| a.ordre = None);
                    self.room_edit = Some(edit);
                }
                maison::EditAction::Done => {}
            }
            return;
        }
        let vue = self.affichage.vue;
        let mut picked: Option<Vue> = None;
        let mut change = None;
        let mut lead = |ui: &mut egui::Ui| {
            let selected = usize::from(vue == Vue::Plan);
            if let Some(i) = maison::segment(ui, "maison-vue", &["Liste", "Plan"], selected) {
                picked = Some(if i == 1 { Vue::Plan } else { Vue::Liste });
            }
        };
        if vue == Vue::Plan {
            let action = self.plan.show(ui, &self.model, lead);
            if let Some(floor) = self.plan.take_floor_choice() {
                self.set_affichage(|a| a.dernier_etage = Some(floor));
            }
            match action {
                // La même fiche que dans la Liste, à côté du plan.
                plan::PlanAction::OpenDevice(id) => self.select(id),
                plan::PlanAction::Customize {
                    node_id,
                    name,
                    icon,
                } => self.customize(node_id, name, icon),
                plan::PlanAction::None => {}
            }
        } else {
            let (_, rooms) = maison::shown_rooms(self.plan.plan(), layout);
            ui.horizontal(|ui| {
                lead(ui);
                ui.add_space(theme::tokens().space.md);
                change = maison::affichage_menu(ui, &self.affichage, rooms.len() >= 2);
            });
            ui.add_space(theme::tokens().space.md);
            let arranged = maison::arranged(self.plan.plan(), layout, &self.affichage);
            let out = maison::show_list(
                ui,
                &self.model.devices,
                layout,
                &arranged,
                &self.expect,
                self.selected,
            );
            if out.temperatures {
                self.go_view(View::Temperatures);
            }
            self.apply_tiles(out.tiles);
        }
        match change {
            Some(maison::AffichageChange::Grouper(on)) => self.set_affichage(|a| a.grouper = on),
            Some(maison::AffichageChange::Tri(tri)) => self.set_affichage(|a| a.tri = tri),
            Some(maison::AffichageChange::EditOrder) => {
                // « Modifier mon ordre… » : on modifie Mon ordre, c'est donc lui qu'on voit ensuite.
                self.close_detail();
                self.set_affichage(|a| a.tri = Tri::Perso);
                self.room_edit = Some(maison::RoomEdit::default());
            }
            None => {}
        }
        if let Some(vue) = picked {
            self.set_maison_vue(vue);
        }
    }
}

impl eframe::App for MatterApp {
    /// Appelé avant chaque `ui`, et aussi fenêtre masquée dès que le réseau appelle
    /// `request_repaint` : les événements sont donc appliqués même quand macOS ne redessine
    /// pas la fenêtre (recouverte ou réduite).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pump_network();
        self.pump_native_menu(ctx);
        if ctx.input(|i| i.viewport().close_requested())
            && matches!(self.on_close_requested(), CloseDecision::Ask(_))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.tick(ctx, Instant::now());
        if self.plan_or_rules_pending() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    /// Commandes du menu Édition natif : rejouées comme des touches dans le champ qui a le focus.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.append(&mut self.edit_events);
    }

    /// Fermeture de la fenêtre : un dernier envoi borné de ce qui n'est pas encore parti.
    fn on_exit(&mut self) {
        self.flush_on_exit(EXIT_FLUSH);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Rafraîchit les « il y a X s » même sans événement.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));

        // Pas de session : l'écran de connexion prend toute la fenêtre.
        if matches!(
            self.link,
            Link::LoggedOut { .. } | Link::CertificateChanged { .. } | Link::Incompatible { .. }
        ) {
            self.connect.show(ui, &self.link, &self.backend);
            return;
        }

        self.chrome(ui);
        self.toasts_ui(&ui.ctx().clone());
        self.data_dialog_window(&ui.ctx().clone());
        self.close_prompt_window(&ui.ctx().clone());
        self.log_bar(ui);

        if !self.connected() {
            self.lost_panel(ui);
            return;
        }

        self.requests_band(ui);
        self.add_window(&ui.ctx().clone());
        if let Some(filter) = &self.open_camera_on_arrival {
            if let Some(c) = self
                .model
                .cameras
                .iter()
                .find(|c| c.name.to_lowercase().contains(filter))
            {
                cameras::open(ui.ctx(), c.id);
                self.open_camera_on_arrival = None;
            }
        }

        self.shortcut_keys(&ui.ctx().clone());

        // Maison : les pièces rangées sont calculées une fois par image, pour la Liste et pour la
        // fiche (au clic sur une rangée, ou sur un appareil du plan).
        self.purge_expect(Instant::now());
        // Sur le plan en mode Modifier, un clic sélectionne l'objet : pas de fiche. Pendant
        // « Modifier mon ordre… » non plus.
        let show_detail = self.view == View::Maison && !self.detail_blocked();
        let layout = if self.view == View::Maison {
            devices::groups(&self.model.devices, self.plan.plan())
        } else {
            devices::Layout::default()
        };

        let was_editing = self.plan.is_editing();
        if show_detail {
            self.detail_panel(ui, &layout);
        }
        let page = egui::Frame::new()
            .fill(theme::palette(ui).bg)
            .inner_margin(egui::Margin::symmetric(24, 16));
        egui::CentralPanel::default()
            .frame(page)
            .show(ui, |ui| match self.view {
                View::Maison => self.maison_page(ui, &layout),
                View::Temperatures => self.temperatures_page(ui),
                View::Connections => self.connections_page(ui),
                View::Cameras => {
                    self.faces_view.sync(ui.ctx(), self.model.faces_epoch);
                    // Les événements à droite, la mosaïque (ou la caméra ouverte, ou la page
                    // Visages) à gauche. Un trait les sépare, avec 20 px de chaque côté : rien ne
                    // touche le trait.
                    let p = *theme::palette(ui);
                    egui::Panel::right("events-panel")
                        .resizable(false)
                        .exact_size(360.0)
                        .show_separator_line(true)
                        .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin {
                            left: EVENTS_GAP,
                            ..Default::default()
                        }))
                        .show(ui, |ui| {
                            self.events_view.show(ui, &self.model, &mut self.faces_view);
                        });
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            right: EVENTS_GAP,
                            ..Default::default()
                        })
                        .show(ui, |ui| {
                            if self.faces_view.open {
                                let (now, offset) = connections::clock();
                                let cameras = &self.model.cameras;
                                let name = |id: &str| {
                                    cameras
                                        .iter()
                                        .find(|c| c.id.to_string() == id)
                                        .map(|c| c.name.clone())
                                };
                                self.faces_view.page(ui, now, offset, &name);
                            } else {
                                cameras::show(ui, &self.model, self.plan.plan());
                            }
                        });
                }
                View::Rules => {
                    self.rules.cameras = self
                        .model
                        .cameras
                        .iter()
                        .map(|c| (c.id, c.name.clone()))
                        .collect();
                    self.faces_view.sync(ui.ctx(), self.model.faces_epoch);
                    self.rules.people = self.faces_view.people();
                    if let rules::RulesAction::Test(id) =
                        self.rules
                            .show(ui, &self.model.devices, &self.model.rule_runs)
                    {
                        self.test_rule(id);
                    }
                }
            });
        // Fenêtre étroite : la fiche s'ouvre en feuille, par-dessus la page.
        if show_detail {
            self.detail_sheet(ui, &layout);
        }
        self.sync_edit_mode(was_editing);
    }
}

impl MatterApp {
    /// Un passage de logique : envois en attente, lecture d'historique. « Souris enfoncée » est
    /// relu ici à chaque passage (jamais gardé d'un dessin à l'autre) : un clic sur un onglet
    /// pendant le délai de calme ne doit pas bloquer l'envoi pour toujours.
    fn tick(&mut self, ctx: &egui::Context, now: Instant) {
        let holding = ctx.input(|i| i.pointer.any_down());
        self.save_documents(now, holding);
        self.maintain_series();
        self.maintain_temperatures();
        self.maintain_people(now);
        self.maintain_requests(ctx, now);
    }

    /// Relit qui est à la maison (et les droits qu'une coupure a empêché de lire) : à la connexion, toutes les minutes, et dès que le mode change.
    fn maintain_people(&mut self, now: Instant) {
        if self.connected() && self.rights_retry.is_some_and(|at| now >= at) {
            self.rights_retry = None;
            self.ask_rights();
        }
        const EVERY: Duration = Duration::from_secs(60);
        if !self.connected() || self.people_pending || self.people_unsupported {
            return;
        }
        if self
            .people_asked
            .is_some_and(|at| now.duration_since(at) < EVERY)
        {
            return;
        }
        self.people_asked = Some(now);
        if self
            .request(
                Pending::People,
                Request::get(protocol::presence::PEOPLE_PATH),
            )
            .is_some()
        {
            self.people_pending = true;
        }
    }

    /// Un envoi est à faire ou en vol : l'interface se réveille pour le déclencher à temps.
    fn plan_or_rules_pending(&self) -> bool {
        self.plan.needs_tick() || self.rules.needs_tick()
    }
}

/// L'écart entre la mosaïque des caméras et le trait du panneau Événements, de chaque côté.
const EVENTS_GAP: i8 = 20;

/// L'adresse à montrer pour un serveur (`Link::Connected::server` : « https://hôte:port#empreinte ») :
/// sans le schéma ni l'empreinte.
fn server_address(server: &str) -> String {
    let url = server.split('#').next().unwrap_or(server);
    url.strip_prefix("https://")
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string()
}

#[cfg(test)]
mod headless;
#[cfg(test)]
mod tests;
