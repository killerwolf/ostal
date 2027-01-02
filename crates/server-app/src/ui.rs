//! L'interface : icône de la barre de menus (tray-icon) et fenêtre egui, toutes deux sur le fil
//! principal, dans la boucle d'événements d'eframe. La fenêtre est cachée tant qu'on ne la
//! demande pas. Ce fichier tient l'icône, le menu et la vie de la fenêtre ; ses pages sont dans
//! `ui/pages.rs` et leurs briques dans `ui/widgets.rs` (voir `docs/ux-serveur.md`).
//!
//! Tout ce qui ne dessine pas (clics du menu, icône, infobulle, ligne d'état, phases du serveur,
//! ouverture à la connexion, croix de la fenêtre) se fait dans `App::logic`, pas dans `App::ui` :
//! tant que la fenêtre est cachée après son premier affichage, eframe 0.37 n'appelle que `logic()`
//! (passe « logique seule », sans egui), réveillée par les clics du menu (`request_repaint`) et
//! par un minuteur lent. Une fenêtre jamais montrée n'en profite pas : elle reçoit une passe
//! complète (`ui()` compris, qui ne dessine rien) à chaque réveil.

mod acces;
mod capture;
mod cemac;
mod home;
mod icons;
mod install;
mod pages;
pub(crate) mod sheet;
mod shell;
pub(crate) mod text;
pub(crate) mod widgets;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use crate::accounts_ui::AccountsUi;
use crate::agents_ui::AgentsUi;
use crate::cameras_ui::CamerasUi;
use crate::descriptions_ui::DescriptionsUi;
use crate::extensions_ui::ExtensionsUi;
use crate::journal_ui::JournalUi;
use crate::presence_ui::PresenceUi;
use eframe::egui::{self, RichText};
use ostal_server::backup;
use ostal_server::setup::{self, IdentityComparison};
use ostal_server_app::confirm;
use ostal_server_app::controller::{Cmd, Handle, Notice, State};
use ostal_server_app::dest::{Dest, Page, Sheet};
use ostal_server_app::labels;
use ostal_server_app::menu::{self, Action, Entry, MenuInput};
use ostal_server_app::overview::{self, CameraSummary, Overview};
use ostal_server_app::startup::SetupNeed;
use ostal_server_app::status::{icon_kind, tooltip, IconKind, Phase};
use ostal_server_app::tailscale::{self, WebAccess};
use ostal_server_app::todo::{self, Kind, Todo};
use ostal_server_app::{agent, icon, system};
use ostal_theme as theme;
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Attente maximale de l'arrêt propre du serveur à la fermeture.
const EXIT_WAIT: Duration = Duration::from_secs(20);

/// Délai entre deux passes de `logic()` : fenêtre cachée, deux secondes suffisent pour tenir
/// l'icône à jour (les clics du menu réveillent tout de suite) ; visible, on reste réactif.
const HIDDEN_TICK: Duration = Duration::from_millis(2000);
const VISIBLE_TICK: Duration = Duration::from_millis(500);

const SLEEP_NOTE: &str = "Tant que Ostal Server est ouvert, ce Mac ne se met pas en veille tout seul (l'écran peut s'éteindre). Si vous fermez le capot d'un portable, il s'endort quand même : laissez le capot ouvert, ou branchez-le sur secteur avec un écran externe.";

/// La hauteur de la barre de titre de macOS, comprise dans la hauteur de la fenêtre.
const TITLE_BAR: f32 = 28.0;

/// La largeur du contenu, à droite de la barre latérale : les 596 px des maquettes agrandis
/// comme le texte (+2 px sur 13, soit 15/13), arrondis.
const CONTENT_WIDTH: f32 = 688.0;
/// La hauteur à l'ouverture, barre de titre comprise : les 640 px des maquettes, agrandis.
const HEIGHT: f32 = 720.0;
/// La hauteur se règle de 680 à 900 px, barre de titre comprise (la barre latérale tient sans défiler,
/// bande de démonstration comprise).
const MIN_HEIGHT: f32 = 680.0;
const MAX_HEIGHT: f32 = 900.0;

/// `open` : la destination sur laquelle ouvrir la fenêtre dès le lancement (`--open`, pour les essais).
pub fn run(handle: Handle, demo: bool, open: Option<Dest>) -> eframe::Result {
    // 900 × 720 : la barre latérale (212 px) et le contenu (688 px), agrandis avec le texte.
    let (width, height) = (shell::SIDEBAR + CONTENT_WIDTH, HEIGHT - TITLE_BAR);
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ostal Server")
            // La barre de titre de macOS (28 px) fait partie de la hauteur. La largeur est fixe
            // (barre latérale de 212 px, contenu de 688 px) ; la hauteur se règle.
            .with_inner_size([width, height])
            .with_min_inner_size([width, MIN_HEIGHT - TITLE_BAR])
            .with_max_inner_size([width, MAX_HEIGHT - TITLE_BAR])
            .with_maximize_button(false)
            .with_visible(false),
        // Pas d'icône dans le Dock : l'application ne vit que dans la barre de menus (la clé
        // LSUIElement de l'Info.plist fait la même chose pour l'application installée).
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            builder.with_activation_policy(ActivationPolicy::Accessory);
            // Pas le menu par défaut de winit : son ⌘Q arrête l'application sans rien demander
            // (voir `app_menu`).
            builder.with_default_menu(false);
        })),
        ..Default::default()
    };
    // Portable allumé jour et nuit : le GPU intégré suffit à dessiner une petite fenêtre, le GPU
    // discret (choix par défaut d'egui-wgpu, « haute performance ») resterait allumé en permanence.
    low_power_gpu(&mut options.wgpu_options);
    eframe::run_native(
        "Ostal Server",
        options,
        Box::new(move |cc| {
            // L'icône doit être créée sur le fil principal, une fois la boucle d'événements lancée.
            let (tx, rx) = mpsc::channel::<Action>();
            let ctx = cc.egui_ctx.clone();
            // Le design system partagé avec le client (crate `ostal-theme`).
            ostal_theme::apply(&ctx);
            // Les textes du serveur : +2 px sur les tailles du design system (voir `ui/text.rs`).
            text::apply(&ctx);
            control_outlines(&ctx);
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                if let Some(action) = Action::from_id(&event.id.0) {
                    let _ = tx.send(action);
                    ctx.request_repaint();
                }
            }));
            let tray = TrayIconBuilder::new()
                .with_icon_templated(tray_image(IconKind::Starting))
                .with_tooltip("Ostal Server")
                .build()
                .map_err(|e| format!("icône de la barre de menus : {e}"))?;
            let app_menu = app_menu().map_err(|e| format!("menu de l'application : {e}"))?;
            Ok(Box::new(App::new(handle, demo, tray, app_menu, rx, open)))
        }),
    )
}

/// Le menu de l'application. Ostal Server n'ayant pas d'icône dans le Dock, il ne se voit pas,
/// mais ses raccourcis répondent quand la fenêtre est au premier plan. ⌘Q y porte la même action
/// que « Quitter » dans le menu de l'icône, donc la même question. La fermeture de session et
/// l'extinction du Mac ne passent pas par ce menu : rien ne les retient.
fn app_menu() -> tray_icon::menu::Result<Menu> {
    let quit = MenuItem::with_id(
        Action::Quit.id(),
        "Quitter Ostal Server…",
        true,
        shortcut(&Action::Quit),
    );
    let items = Submenu::with_items(
        "Ostal Server",
        true,
        &[
            &PredefinedMenuItem::hide(Some("Masquer Ostal Server")),
            &PredefinedMenuItem::hide_others(Some("Masquer les autres")),
            &PredefinedMenuItem::show_all(Some("Tout afficher")),
            &PredefinedMenuItem::separator(),
            &quit,
        ],
    )?;
    let bar = Menu::with_items(&[&items])?;
    bar.init_for_nsapp();
    Ok(bar)
}

/// Le focus est sur un bouton (ou une case) : Entrée est pour lui, pas pour l'action principale.
fn button_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused().is_some()) && !ctx.text_edit_focused()
}

/// Champs et cases ont un contour à 3:1 (`control_line`) ; les boutons secondaires gardent leur
/// trait fin, leur libellé les identifie.
fn control_outlines(ctx: &egui::Context) {
    for (kind, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        let line = theme::tokens().palette(dark).control_line;
        let mut visuals = theme::visuals(dark);
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, line);
        ctx.set_visuals_of(kind, visuals);
    }
}

/// Demande l'adaptateur graphique économe (le GPU intégré).
fn low_power_gpu(config: &mut eframe::egui_wgpu::WgpuConfiguration) {
    use eframe::egui_wgpu::{wgpu, WgpuSetup};
    if let WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
}

/// Ce qu'un changement de phase du serveur déclenche.
#[derive(Debug, Default, PartialEq, Eq)]
struct PhaseEffects {
    /// Une configuration commence dans cette session.
    start_setup_session: bool,
    /// Le serveur tourne : ouverture à la connexion par défaut.
    apply_login_default: bool,
    /// La configuration vient de se terminer : écran de fin.
    show_done: bool,
    /// La fenêtre doit s'ouvrir toute seule.
    open_window: bool,
}

/// La configuration s'ouvre toute seule ; sa fin active l'ouverture à la connexion (par défaut)
/// et montre l'écran de fin.
fn phase_effects(now: &Phase, setup_session: bool) -> PhaseEffects {
    let mut e = PhaseEffects::default();
    if *now == Phase::NeedsSetup {
        e.start_setup_session = true;
        e.open_window = true;
    }
    if *now == Phase::Running {
        e.apply_login_default = true;
        if setup_session {
            e.show_done = true;
            e.open_window = true;
        }
    }
    e
}

/// Où aller quand le menu demande `wanted`. Une saisie en cours (formulaire de caméra, clé
/// Anthropic, nouveau mot de passe) n'est jamais jetée par un clic dans le menu : la fenêtre
/// revient au premier plan là où elle en était.
fn menu_target(current: Dest, wanted: Dest, unsaved: bool) -> Dest {
    if unsaved {
        current
    } else {
        wanted
    }
}

/// Comment passer du menu affiché au menu voulu.
#[derive(Debug, PartialEq, Eq)]
enum MenuPlan {
    /// Identique : rien à faire.
    Keep,
    /// Même structure (mêmes lignes, mêmes actions, mêmes cases) : on change textes, états et
    /// coches des éléments existants, sans toucher au menu natif (donc sans le refermer).
    InPlace,
    /// Structure différente (ligne ajoutée ou retirée) : il faut un nouveau menu natif.
    Rebuild,
}

/// Deux entrées ont la même forme si un élément natif existant peut passer de l'une à l'autre
/// par `set_text` / `set_enabled` / `set_checked`.
fn same_shape(a: &Entry, b: &Entry) -> bool {
    match (a, b) {
        (Entry::Info(_), Entry::Info(_)) | (Entry::Separator, Entry::Separator) => true,
        (Entry::Submenu { entries: x, .. }, Entry::Submenu { entries: y, .. }) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_shape(a, b))
        }
        (
            Entry::Item {
                action: x,
                checked: cx,
                ..
            },
            Entry::Item {
                action: y,
                checked: cy,
                ..
            },
        ) => x == y && cx.is_some() == cy.is_some(),
        _ => false,
    }
}

fn plan_menu(shown: &[Entry], wanted: &[Entry]) -> MenuPlan {
    if shown == wanted {
        MenuPlan::Keep
    } else if shown.len() == wanted.len() && shown.iter().zip(wanted).all(|(a, b)| same_shape(a, b))
    {
        MenuPlan::InPlace
    } else {
        MenuPlan::Rebuild
    }
}

/// Un élément du menu natif, gardé pour être mis à jour sur place.
enum Native {
    Info(MenuItem),
    Separator,
    Item(MenuItem),
    Check(CheckMenuItem),
    Sub(Submenu, Vec<Native>),
}

/// Le raccourci clavier d'une action du menu : ⌘, pour les Réglages, ⌘Q pour quitter.
fn shortcut(action: &Action) -> Option<Accelerator> {
    match action {
        Action::Open(d) if *d == Dest::page(Page::ThisMac) => {
            Some(Accelerator::new(Modifiers::META, Code::Comma))
        }
        Action::Quit => Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
        _ => None,
    }
}

/// Ajoute une entrée à un menu ou à un sous-menu natif et rend l'élément gardé pour les mises à
/// jour sur place.
fn append_entry(parent: &dyn Appendable, entry: &Entry) -> Native {
    match entry {
        Entry::Info(text) => {
            let item = MenuItem::new(text, false, None);
            parent.append_item(&item);
            Native::Info(item)
        }
        Entry::Separator => {
            parent.append_item(&PredefinedMenuItem::separator());
            Native::Separator
        }
        Entry::Item {
            action,
            label,
            enabled,
            checked: None,
        } => {
            let item = MenuItem::with_id(action.id(), label, *enabled, shortcut(action));
            parent.append_item(&item);
            Native::Item(item)
        }
        Entry::Item {
            action,
            label,
            enabled,
            checked: Some(c),
        } => {
            let item = CheckMenuItem::with_id(action.id(), label, *enabled, *c, None);
            parent.append_item(&item);
            Native::Check(item)
        }
        Entry::Submenu { label, entries } => {
            let sub = Submenu::new(label, true);
            let children = entries.iter().map(|e| append_entry(&sub, e)).collect();
            parent.append_item(&sub);
            Native::Sub(sub, children)
        }
    }
}

/// Un menu ou un sous-menu natif auquel on ajoute des éléments.
trait Appendable {
    fn append_item(&self, item: &dyn tray_icon::menu::IsMenuItem);
}

impl Appendable for Menu {
    fn append_item(&self, item: &dyn tray_icon::menu::IsMenuItem) {
        let _ = self.append(item);
    }
}

impl Appendable for Submenu {
    fn append_item(&self, item: &dyn tray_icon::menu::IsMenuItem) {
        let _ = self.append(item);
    }
}

/// Met à jour un élément natif existant (même forme) depuis son entrée.
fn update_native(old: &Entry, new: &Entry, native: &Native) {
    if old == new {
        return;
    }
    match (new, native) {
        (Entry::Info(text), Native::Info(item)) => item.set_text(text),
        (
            Entry::Item {
                label,
                enabled,
                checked,
                ..
            },
            Native::Item(item),
        ) => {
            item.set_text(label);
            item.set_enabled(*enabled);
            debug_assert!(checked.is_none());
        }
        (
            Entry::Item {
                label,
                enabled,
                checked,
                ..
            },
            Native::Check(item),
        ) => {
            item.set_text(label);
            item.set_enabled(*enabled);
            item.set_checked(checked.unwrap_or(false));
        }
        (
            Entry::Submenu {
                label,
                entries: new_entries,
            },
            Native::Sub(sub, children),
        ) => {
            sub.set_text(label);
            if let Entry::Submenu {
                entries: old_entries,
                ..
            } = old
            {
                for ((o, n), c) in old_entries.iter().zip(new_entries).zip(children) {
                    update_native(o, n, c);
                }
            }
        }
        _ => {}
    }
}

fn tray_image(kind: IconKind) -> Icon {
    Icon::from_rgba(icon::rgba(kind), icon::SIZE, icon::SIZE).expect("icône valide")
}

#[derive(Default)]
enum Setup {
    #[default]
    Start,
    Restore(Box<Restore>),
    NewHome,
}

struct Restore {
    file: PathBuf,
    summary: String,
    comparison: IdentityComparison,
    replace_ack: bool,
    stopped_ack: bool,
}

#[derive(Default)]
struct AccountForm {
    username: String,
    password: String,
    confirm: String,
}

/// La cause affichée quand un fichier choisi n'est pas une sauvegarde (le détail va au journal).
const BACKUP_UNUSABLE: &str = "Ce fichier n'est pas une sauvegarde Ostal utilisable.";

/// La cause affichée quand l'ouverture à la connexion ne peut pas être modifiée.
const LOGIN_FAILED: &str = "Le démarrage à l'ouverture de session n'a pas pu être modifié.";

/// Lit et compare une sauvegarde (hors du fil principal).
fn inspect_backup(data_dir: &std::path::Path, file: PathBuf) -> Result<Restore, String> {
    let inspected = backup::inspect(&file).map(|s| s.describe());
    let comparison = setup::compare_identities(data_dir, &file);
    match (inspected, comparison) {
        (Ok(summary), Ok(comparison)) => Ok(Restore {
            file,
            summary,
            comparison,
            replace_ack: false,
            stopped_ack: false,
        }),
        (Err(e), _) | (_, Err(e)) => {
            log::warn!("sauvegarde illisible : {e:#}");
            Err(BACKUP_UNUSABLE.into())
        }
    }
}

impl AccountForm {
    fn check(&self) -> Result<(), String> {
        // Champs vides : une phrase simple plutôt que la règle complète du serveur.
        if self.username.trim().is_empty() {
            return Err("Choisissez un identifiant pour continuer.".into());
        }
        setup::check_credentials(&self.username, &self.password)?;
        if self.password != self.confirm {
            return Err("Les deux mots de passe sont différents.".into());
        }
        Ok(())
    }
}

/// Ce que « Réessayer » refait après une erreur de la fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Retry {
    Device(u64),
    PushEnabled(bool),
    RevokeSubscription(String),
    RevokeReadToken,
    DeleteModeToken,
    GenerateModeToken,
    Login(bool),
    Mode(protocol::mode::HomeMode),
}

/// Ce que le menu dit de la maison et qui ne vient pas du résumé.
#[derive(Default)]
struct House {
    at_home: usize,
    agents: Option<usize>,
    read_at: Option<std::time::Instant>,
}

struct App {
    handle: Handle,
    demo: bool,
    /// Dernier débordement mesuré du contenu, en px (démo seulement).
    last_overflow: i32,
    tray: TrayIcon,
    /// Le menu de l'application (voir `app_menu`) : gardé en vie tant qu'il est en place.
    _app_menu: Menu,
    actions: Receiver<Action>,
    shown_menu: Vec<Entry>,
    /// Les éléments du menu natif en place, dans l'ordre de `shown_menu`.
    native_menu: Vec<Native>,
    shown_icon: Option<IconKind>,
    shown_tooltip: String,
    visible: bool,
    /// L'ordre « cacher » a déjà été donné à la fenêtre (il ne faut pas le répéter à chaque passe :
    /// chaque ordre réveille eframe et ferait boucler `ui()` à 10 Hz).
    hide_sent: bool,
    last_phase: Option<Phase>,
    setup_page: Setup,
    form: AccountForm,
    /// Réglages › Comptes (liste, ajout, fiche d'un compte).
    accounts: AccountsUi,
    journal: JournalUi,
    /// Réglages › Présence (box, interrupteur, téléphones).
    presence: PresenceUi,
    extensions: ExtensionsUi,
    /// Réglages › Agents IA (interrupteur, agents, « Tout couper », listes).
    agents: AgentsUi,
    /// La configuration a été faite dans cette session : on montre l'écran de fin.
    setup_session: bool,
    show_done: bool,
    login_enabled: bool,
    login_checked_at: std::time::Instant,
    local_notice: Option<Notice>,
    /// Ce que « Réessayer » refait pour l'erreur affichée (`None` : rien à reprendre).
    local_retry: Option<Retry>,
    /// Analyse d'une sauvegarde en cours (fil d'arrière-plan).
    picking: Option<Receiver<Result<Restore, String>>>,
    // Interrupteur : l'écran de fin a déjà activé l'ouverture à la connexion.
    login_defaulted: bool,
    /// La page affichée, et la feuille posée dessus.
    page: Page,
    sheet: Option<Sheet>,
    /// À ouvrir dès que le serveur a fini de démarrer (`--open`).
    open_at_start: Option<Dest>,
    /// Les points « À faire » et, après un clic sur « et N autres », la liste entière.
    todos: Vec<Todo>,
    all_todos: bool,
    camera_summary: Option<CameraSummary>,
    /// Présence et agents, relus toutes les deux secondes pour le menu et la Vue d'ensemble.
    house: House,
    /// Le dernier essai lancé depuis le menu ou la Vue d'ensemble, et quand.
    tried: Option<(u64, f64)>,
    /// Une feuille est à l'écran (y compris celles qu'une page ouvre elle-même).
    modal: bool,
    /// Les ordinateurs connectés, relus toutes les deux secondes.
    computers: Option<(
        std::time::Instant,
        Vec<ostal_server_app::accounts::ConnectionRow>,
    )>,
    capture: Option<capture::Capture>,
    /// Le résumé « la maison va bien ? » : menu, icône et vue d'ensemble le partagent.
    overview: Overview,
    cameras: CamerasUi,
    descriptions: DescriptionsUi,
    /// Le dernier bouton « Copier » cliqué : il affiche « Copié » deux secondes.
    copied: Option<(&'static str, std::time::Instant)>,
    /// La confirmation « Quitter » est à l'écran : un second clic n'en ouvre pas une autre.
    quit_dialog_open: Arc<AtomicBool>,
    /// L'accès web par Tailscale, tel que Tailscale le dit (rien n'est gardé sur disque).
    web: WebAccess,
    /// Lecture (`false`) ou activation/coupure (`true`) en cours, dans un fil à part.
    web_job: Option<(bool, Receiver<WebAccess>)>,
    /// Le menu a été ouvert ou refermé depuis la dernière lecture : relire l'état.
    web_stale: bool,
    menu_was_open: bool,
    /// L'adresse publique réglée sur le serveur (`serveur/reseau.json`), `None` si aucune. Relue à
    /// chaque changement d'onglet et après chaque enregistrement.
    public: Option<String>,
    public_loaded: bool,
    /// Il reste à choisir qui est administrateur (relu de temps en temps).
    roles_to_review: bool,
    roles_checked: Option<std::time::Instant>,
    /// Ce qui est tapé dans la case de l'adresse publique, et le dernier message (vrai : réussi).
    public_input: String,
    public_message: Option<(bool, String)>,
    /// Les relais de confiance réglés (réseaux, forme normale), relus comme l'adresse publique, et
    /// ce qui est tapé dans leur case avec le dernier message (vrai : réussi).
    relays: Vec<String>,
    relays_loaded: bool,
    relays_input: String,
    relays_message: Option<(bool, String)>,
    /// Le lien d'autorisation de Serve, gardé jusqu'à la prochaine tentative d'activation.
    web_auth_url: Option<String>,
    /// Le jeton de mode qui vient d'être généré, en clair : montré une seule fois (il disparaît
    /// quand on le valide ou qu'on cache la fenêtre ; le serveur n'en garde que l'empreinte).
    mode_token_shown: Option<String>,
    /// Le code a été copié : la feuille peut se fermer sans question.
    code_copied: bool,
    /// Installation : l'étape « C'est prêt » est atteinte.
    setup_ready: bool,
    /// Le hub du serveur qui tourne, pour enregistrer avant de changer de page.
    hub: Option<Arc<ostal_server::hub::Hub>>,
    /// La démonstration lancée depuis la première installation (processus à part).
    demo_session: ostal_server_app::welcome::DemoSession,
    /// Le lancement de la démonstration a échoué : la phrase à montrer.
    demo_error: Option<String>,
}

impl App {
    fn new(
        handle: Handle,
        demo: bool,
        tray: TrayIcon,
        app_menu: Menu,
        actions: Receiver<Action>,
        open_at_start: Option<Dest>,
    ) -> Self {
        let app = Self {
            handle,
            demo,
            last_overflow: i32::MIN,
            tray,
            _app_menu: app_menu,
            actions,
            shown_menu: Vec::new(),
            native_menu: Vec::new(),
            shown_icon: None,
            shown_tooltip: String::new(),
            visible: false,
            hide_sent: false,
            last_phase: None,
            setup_page: Setup::Start,
            form: AccountForm::default(),
            accounts: AccountsUi::default(),
            journal: JournalUi::default(),
            presence: PresenceUi::default(),
            extensions: ExtensionsUi::default(),
            agents: AgentsUi::default(),
            setup_session: false,
            show_done: false,
            login_enabled: false,
            login_checked_at: std::time::Instant::now() - Duration::from_secs(60),
            local_notice: None,
            local_retry: None,
            login_defaulted: false,
            picking: None,
            page: Page::Overview,
            sheet: None,
            todos: Vec::new(),
            all_todos: false,
            camera_summary: None,
            house: House::default(),
            tried: None,
            modal: false,
            computers: None,
            capture: capture::Capture::from_env(demo),
            open_at_start,
            overview: Overview::default(),
            copied: None,
            descriptions: DescriptionsUi::default(),
            cameras: CamerasUi::default(),
            quit_dialog_open: Arc::new(AtomicBool::new(false)),
            web: WebAccess::Checking,
            web_job: None,
            web_stale: true,
            menu_was_open: false,
            public: None,
            public_loaded: false,
            roles_to_review: false,
            roles_checked: None,
            public_input: String::new(),
            public_message: None,
            relays: Vec::new(),
            relays_loaded: false,
            relays_input: String::new(),
            relays_message: None,
            web_auth_url: None,
            mode_token_shown: None,
            code_copied: false,
            setup_ready: false,
            hub: None,
            demo_session: Default::default(),
            demo_error: None,
        };
        if !app.demo {
            if let (Some(dir), Ok(exe)) = (agent::default_dir(), std::env::current_exe()) {
                // Premier lancement après le renommage en Ostal : l'ouverture à la connexion de
                // « Matter Home Server » est reprise, avant le choix par défaut.
                if let (Some(marker), Some(old_marker)) =
                    (agent::default_marker_dir(), agent::legacy_marker_dir())
                {
                    let legacy_data = ostal_server::persistence::legacy_dirs()
                        .iter()
                        .any(|d| d.exists());
                    match agent::adopt_legacy(
                        &dir,
                        &marker,
                        &old_marker,
                        &exe,
                        app.demo,
                        legacy_data,
                    ) {
                        agent::LegacyOutcome::Adopted => {
                            log::info!("ouverture à la connexion reprise de Matter Home Server")
                        }
                        agent::LegacyOutcome::Failed(e) => {
                            log::warn!("ouverture à la connexion de Matter Home Server : {e}")
                        }
                        _ => {}
                    }
                }
                // Application déplacée : l'agent pointait ailleurs, on le réécrit.
                agent::rewrite_if_stale(&dir, &exe);
            }
        }
        app
    }

    fn login_available(&self) -> bool {
        !self.demo
            && agent::default_dir().is_some()
            && std::env::current_exe().is_ok_and(|e| agent::is_installable(&e))
    }

    /// Première fois que le serveur tourne sans choix enregistré (fin de la configuration, ou
    /// passage du service à l'application avec des données déjà là) : ouverture à la connexion
    /// activée par défaut. Un choix déjà enregistré, même « non », est respecté.
    fn apply_login_default(&mut self) {
        if self.login_defaulted || self.demo {
            return;
        }
        let (Some(dir), Some(marker), Ok(exe)) = (
            agent::default_dir(),
            agent::default_marker_dir(),
            std::env::current_exe(),
        ) else {
            return;
        };
        self.login_defaulted = true;
        match agent::apply_default(&dir, &marker, &exe, self.demo) {
            agent::DefaultOutcome::Failed(e) => {
                log::warn!("ouverture à la connexion non activée : {e}");
                self.local_notice = Some(Notice::Err(LOGIN_FAILED.into()));
                self.local_retry = Some(Retry::Login(true));
            }
            agent::DefaultOutcome::Enabled => {
                log::info!("ouverture à la connexion activée par défaut");
                self.login_checked_at = std::time::Instant::now() - Duration::from_secs(60);
            }
            _ => {}
        }
    }

    fn refresh_login(&mut self) {
        if self.login_checked_at.elapsed() > Duration::from_secs(2) {
            self.login_checked_at = std::time::Instant::now();
            self.login_enabled = agent::default_dir().is_some_and(|d| agent::is_enabled(&d));
        }
    }

    fn set_login(&mut self, on: bool) {
        let (Some(dir), Ok(exe)) = (agent::default_dir(), std::env::current_exe()) else {
            return;
        };
        let result = if on {
            agent::enable(&dir, &exe)
        } else {
            agent::disable(&dir)
        };
        match result {
            Ok(()) => {
                // Le choix de l'utilisateur est enregistré : il sera respecté aux lancements suivants.
                self.local_notice = match agent::default_marker_dir()
                    .map(|d| agent::record_choice(&d, on))
                    .transpose()
                {
                    Ok(_) => None,
                    Err(e) => {
                        log::warn!("choix de démarrage non enregistré : {e:#}");
                        Some(Notice::Err(LOGIN_FAILED.into()))
                    }
                };
                self.local_retry = self.local_notice.as_ref().map(|_| Retry::Login(on));
            }
            Err(e) => {
                log::warn!("démarrage à l'ouverture de session non modifié : {e:#}");
                self.local_notice = Some(Notice::Err(LOGIN_FAILED.into()));
                self.local_retry = Some(Retry::Login(on));
            }
        }
        self.login_checked_at = std::time::Instant::now() - Duration::from_secs(60);
        self.refresh_login();
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.visible = true;
        self.hide_sent = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        // Fenêtre cachée jusque-là : une passe complète doit dessiner le contenu tout de suite.
        ctx.request_repaint();
    }

    /// Une saisie est en cours dans la fenêtre : formulaire de caméra, page de la clé Anthropic,
    /// changement de mot de passe.
    fn has_unsaved_input(&self) -> bool {
        self.cameras.editing()
            || self.descriptions.typing()
            || self.accounts.editing()
            || self.presence.editing()
            || self.extensions.editing()
            || self.agents.editing()
            || self.mode_token_shown.is_some()
    }

    /// Le menu demande la fenêtre sur une destination : on l'amène au premier plan, sans jeter
    /// une saisie en cours (voir `menu_target`).
    fn open_from_menu(&mut self, ctx: &egui::Context, wanted: Dest) {
        let here = Dest {
            page: self.page,
            sheet: self.sheet,
        };
        let dest = menu_target(here, wanted, self.has_unsaved_input());
        if dest != here {
            self.go(dest);
        } else if matches!(dest.page, Page::Remote) {
            self.web_stale = true;
        }
        self.show_window(ctx);
    }

    /// La seule façon de changer de page : barre latérale, menu, lien ou `--open`.
    fn go(&mut self, dest: Dest) {
        // Une fiche de caméra modifiée demande d'abord « Enregistrer les changements ? ».
        if dest.page != self.page && !self.cameras.may_leave(self.hub.as_ref()) {
            return;
        }
        if dest.page != self.page {
            // On repart d'une page propre : ni formulaire de caméra, ni saisie de clé, ni mot de
            // passe à moitié faits.
            self.cameras.reset();
            self.descriptions.reset();
            self.accounts.reset();
            self.presence.reset();
            self.agents.reset();
            self.form = AccountForm::default();
            // Le code secret n'est montré qu'une fois : il disparaît avec sa page.
            self.mode_token_shown = None;
            self.all_todos = false;
        }
        self.page = dest.page;
        self.sheet = dest.sheet;
        self.public_loaded = false;
        self.public_message = None;
        self.relays_loaded = false;
        self.relays_message = None;
        // La page montre l'état de Tailscale : on le relit.
        if matches!(dest.page, Page::Remote | Page::Shortcuts) {
            self.web_stale = true;
        }
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        // Quel que soit le moyen de cacher l'écran de fin (« Terminer » ou la croix), la
        // configuration de cette session est finie : un `Running` ultérieur (après un blocage
        // par exemple) ne doit pas le rouvrir sur une machine sans personne.
        if self.show_done {
            self.show_done = false;
            self.setup_session = false;
        }
        // Cacher la fenêtre ne ferme pas la feuille du code secret : il ne se perd pas.
        self.visible = false;
        self.hide_sent = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// Quitte, après confirmation s'il y a quelque chose à interrompre. rfd fait afficher l'alerte par le fil
    /// principal (`CFUserNotificationDisplayAlert`, synchrone) : tant qu'elle est ouverte, ce fil
    /// est bloqué, donc ni menu, ni icône, ni `logic()` ne tournent ; les clics arrivés entre-temps
    /// sont traités à sa fermeture. Le fil à part ne fait qu'attendre la réponse pendant que le fil
    /// principal affiche l'alerte ; le garde `quit_dialog_open` (pas de seconde alerte) est donc
    /// sans effet réel ici, mais inoffensif : on le laisse.
    fn ask_quit(&self) {
        // La démonstration n'a rien à protéger, un serveur à l'arrêt non plus : pas de
        // confirmation, on en sort d'un clic.
        let question = confirm::quit_question(&self.handle.snapshot().phase).filter(|_| !self.demo);
        let Some(question) = question else {
            let _ = self.handle.tx.send(Cmd::Quit);
            return;
        };
        if self.quit_dialog_open.swap(true, Ordering::SeqCst) {
            return;
        }
        let (tx, open) = (self.handle.tx.clone(), self.quit_dialog_open.clone());
        std::thread::spawn(move || {
            let confirmed = confirm::ask(&question);
            open.store(false, Ordering::SeqCst);
            if confirmed {
                let _ = tx.send(Cmd::Quit);
            }
        });
    }

    /// Relit l'état de Tailscale à l'ouverture et à la fermeture du menu (jamais sur le fil
    /// principal : un fil à part, 3 s au plus), puis range le résultat.
    fn poll_web(&mut self, st: &State) {
        if let Some((toggled, rx)) = &self.web_job {
            match rx.try_recv() {
                Ok(state) => {
                    let toggled = *toggled;
                    self.web_job = None;
                    if let WebAccess::NeedsAuth { url } = &state {
                        self.web_auth_url = Some(url.clone());
                    }
                    self.web = match (state, &self.web_auth_url) {
                        // Une simple lecture ne fait pas oublier qu'il reste à autoriser Serve.
                        (WebAccess::Off { .. }, Some(url)) if !toggled => {
                            WebAccess::NeedsAuth { url: url.clone() }
                        }
                        (state, _) => state,
                    };
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.web_job = None,
            }
        }
        // `run_loop_is_default_mode` est faux pendant qu'un menu de la barre de menus est suivi.
        let open = !system::run_loop_is_default_mode();
        if open != self.menu_was_open {
            self.menu_was_open = open;
            self.web_stale = true;
        }
        let port = st.url.as_deref().and_then(tailscale::port_of_url);
        if self.web_stale && self.web_job.is_none() {
            if let Some(port) = port {
                self.web_stale = false;
                self.web_job = Some((false, tailscale::spawn_read(self.demo, port)));
            }
        }
    }

    fn toggle_web(&mut self, st: &State) {
        let Some(port) = st.url.as_deref().and_then(tailscale::port_of_url) else {
            return;
        };
        let enable = match self.web {
            WebAccess::Off { .. } | WebAccess::NeedsAuth { .. } => true,
            WebAccess::On { .. } => false,
            _ => return,
        };
        self.web_auth_url = None;
        self.web = WebAccess::Checking;
        self.web_job = Some((true, tailscale::spawn_toggle(self.demo, port, enable)));
    }

    fn do_action(&mut self, ctx: &egui::Context, action: Action, st: &State) {
        let hub = st.hub.as_ref().map(|h| h.0.clone());
        match action {
            Action::Open(dest) => self.open_from_menu(ctx, dest),
            Action::Quit => self.ask_quit(),
            Action::Mode(mode) => {
                self.set_mode(st, mode);
                // Un clic sur le mode déjà coché le décoche côté système sans que le modèle
                // change : on redessine le menu pour remettre la coche.
                self.shown_menu.clear();
            }
            Action::RetryMode(mode) => {
                self.local_notice = None;
                self.local_retry = None;
                self.set_mode(st, mode);
            }
            Action::RetryDevice(id) => {
                if let Some(hub) = hub {
                    self.tried = Some((id, ostal_server::events::now_unix()));
                    self.retry_device(id, &hub);
                }
            }
            Action::PollBox => self.poll_box(ctx, st),
            Action::RetryServer => {
                let _ = self.handle.tx.send(Cmd::Retry);
            }
            Action::OpenLog => system::open_file(&st.log_path),
            Action::ShowInput => self.show_window(ctx),
        }
    }

    /// Fait lire la box tout de suite, hors du fil principal.
    fn poll_box(&mut self, ctx: &egui::Context, st: &State) {
        let (Some(hub), Some(auth)) = (&st.hub, &st.auth) else {
            return;
        };
        let (hub, auth, ctx) = (hub.0.clone(), auth.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            hub.wifi_poll(&auth.accounts, true);
            ctx.request_repaint();
        });
    }

    fn refresh_house(&mut self, st: &State) {
        if self
            .house
            .read_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.house.read_at = Some(std::time::Instant::now());
        self.house.at_home = st.hub.as_ref().map_or(0, |h| {
            h.0.declared_presence()
                .iter()
                .filter(|d| d.state == ostal_server::presence::Whereabouts::Home)
                .count()
        });
        self.house.agents = st.auth.as_ref().filter(|a| a.0.agents.enabled()).map(|a| {
            ostal_server_app::agents::rows(&a.0.agents, &[], &[], ostal_server::events::now_unix())
                .len()
        });
    }

    /// Les lignes d'état, pour le menu (`menu_only`) ou la Vue d'ensemble.
    fn state_lines(&self, st: &State, menu_only: bool) -> Vec<labels::Line> {
        let wifi = st.hub.as_ref().map(|h| h.0.wifi().status());
        let facts = labels::Facts {
            overview: &self.overview,
            health: &st.health,
            cameras: self.camera_summary.as_ref(),
            web: &self.web,
            public: self.public.is_some(),
            wifi: wifi.as_ref(),
            at_home: self.house.at_home,
            agents: self.house.agents,
        };
        if menu_only {
            labels::menu_lines(&facts)
        } else {
            labels::lines(&facts)
        }
    }

    /// La saisie en cours, nommée par le menu.
    fn input_title(&self) -> Option<String> {
        match self.sheet {
            Some(Sheet::DemoAccess) => {}
            Some(sheet) => return Some(shell::sheet_title(sheet).into()),
            None => {}
        }
        (self.has_unsaved_input() || self.modal).then(|| self.page.label().to_string())
    }

    /// Change le mode de la maison (menu ou vue d'ensemble).
    fn set_mode(&mut self, st: &State, mode: protocol::mode::HomeMode) {
        if let Some(hub) = &st.hub {
            self.set_mode_on(&hub.0.clone(), mode);
        }
    }

    /// Change le mode sur le hub ; en cas d'échec, une cause et « Réessayer ».
    fn set_mode_on(&mut self, hub: &Arc<ostal_server::hub::Hub>, mode: protocol::mode::HomeMode) {
        let result = hub.set_mode(mode, protocol::mode::ModeSource::ServerApp);
        // Réussi : l'échec précédent n'est plus d'actualité.
        if result.is_ok() && matches!(self.local_retry, Some(Retry::Mode(_))) {
            self.local_notice = None;
            self.local_retry = None;
        }
        if let Err(e) = result {
            log::warn!("mode non changé : {e:?}");
            self.local_notice = Some(Notice::Err(
                "Le mode n'a pas pu être enregistré : le serveur n'a pas pu enregistrer ce changement.".into(),
            ));
            self.local_retry = Some(Retry::Mode(mode));
        }
    }

    /// Recalcule le résumé depuis l'état du serveur (caméras et détection lues dans le hub).
    fn refresh_overview(&mut self, st: &State) {
        let cameras = st
            .hub
            .as_ref()
            .map(|hub| CameraSummary::new(&hub.0.camera_admin_list(), &hub.0.detection().status()));
        let wifi = st.hub.as_ref().map(|hub| hub.0.wifi().status());
        self.camera_summary = cameras.clone();
        self.overview = overview::build_with_presence(
            &st.phase,
            &st.health,
            cameras.as_ref(),
            &self.web,
            st.desktop_doubt,
            wifi.as_ref(),
        );
    }

    /// Nouveau menu natif complet (la structure a changé) ; garde les éléments pour les mises à
    /// jour sur place. Les identifiants des actions restent ceux de `Action::id`.
    fn rebuild_menu(&mut self, model: &[Entry]) {
        let menu = Menu::new();
        let native = model.iter().map(|e| append_entry(&menu, e)).collect();
        self.tray.set_menu(Some(Box::new(menu)));
        self.native_menu = native;
    }

    /// Même structure : on ne touche qu'à ce qui a changé, sur les éléments déjà en place (le
    /// menu natif, éventuellement ouvert, n'est pas remplacé ; les identifiants ne bougent pas).
    fn update_menu_in_place(&self, model: &[Entry]) {
        for ((old, new), native) in self.shown_menu.iter().zip(model).zip(&self.native_menu) {
            update_native(old, new, native);
        }
    }

    /// Met à jour l'icône, l'infobulle et le menu quand ils ont changé.
    fn sync_tray(&mut self, st: &State) {
        let settle: Vec<String> = self
            .todos
            .iter()
            .filter(|t| matches!(t.kind, Kind::Settle(_)))
            .map(|t| t.title.clone())
            .collect();
        let mut kind = icon_kind(&st.phase, &self.overview);
        // Un changement de mode raté se voit aussi à l'icône.
        if kind == IconKind::Running && !settle.is_empty() {
            kind = IconKind::Attention;
        }
        if self.shown_icon != Some(kind) {
            self.shown_icon = Some(kind);
            let _ = self.tray.set_icon_templated(Some(tray_image(kind)));
        }
        let headline = match st.phase {
            Phase::Running => todo::headline(&self.todos),
            Phase::Blocked(_) | Phase::Problem(_) => "Le serveur est à l'arrêt".into(),
            _ => self.overview.headline.clone(),
        };
        let mut points = settle.clone();
        match &st.phase {
            Phase::Blocked(b) => points.push(menu::cause(b).to_string()),
            Phase::Problem(f) => points.push(f.menu.clone()),
            _ => {}
        }
        let tip = tooltip(&headline, &points);
        if tip != self.shown_tooltip {
            let _ = self.tray.set_tooltip(Some(&tip));
            self.shown_tooltip = tip;
        }
        let lines = if st.phase == Phase::Running {
            self.state_lines(st, true)
        } else {
            Vec::new()
        };
        let input = self.input_title();
        let now = ostal_server::events::now_unix();
        let tried = self
            .tried
            .filter(|(id, at)| {
                now - at > 10.0 && st.health.unreachable_details.iter().any(|d| d.id == *id)
            })
            .and_then(|(_, at)| ostal_server_app::status::clock(at))
            .map(|at| format!("Dernier essai à {at} : sans réponse"));
        let model = menu::build(&MenuInput {
            phase: &st.phase,
            todos: &self.todos,
            lines: &lines,
            mode: st.hub.as_ref().map(|h| h.0.mode()),
            demo: self.demo,
            input: input.as_deref(),
            cause: match &st.phase {
                Phase::Blocked(b) => Some(menu::cause(b)),
                Phase::Problem(f) => Some(&f.menu),
                _ => None,
            },
            setup_left: match &st.setup {
                Some(SetupNeed::Account) => Some("votre compte"),
                Some(SetupNeed::Identity { .. }) => Some("votre maison"),
                None => None,
            },
            tried: tried.as_deref(),
        });
        match plan_menu(&self.shown_menu, &model) {
            MenuPlan::Keep => {}
            MenuPlan::InPlace => {
                self.update_menu_in_place(&model);
                self.shown_menu = model;
            }
            MenuPlan::Rebuild => {
                // `set_menu` détruit l'ancien menu natif, et muda y met fin au suivi en cours
                // (`cancelTrackingWithoutAnimation`) : le menu ouvert disparaîtrait sous la souris.
                // `logic()` tourne pendant ce suivi (toutes les 2 s) : on attend donc que la boucle
                // soit revenue à son mode normal, c'est-à-dire que le menu soit refermé. La
                // structure ne change que rarement (l'action corrective apparaît ou disparaît).
                if !system::run_loop_is_default_mode() {
                    log::debug!("menu : changement de structure différé (menu ouvert)");
                    return;
                }
                self.rebuild_menu(&model);
                self.shown_menu = model;
            }
        }
    }
}

impl eframe::App for App {
    /// Couleur d'effacement de la fenêtre : le fond du thème actif, jamais le gris sombre d'eframe.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        // La démonstration lancée d'ici ne survit pas à cette application.
        self.demo_session.stop();
        // Fin de session ou extinction du Mac : arrêt propre du serveur avant de sortir. (⌘Q ne
        // vient pas ici directement : il passe par la question de « Quitter », voir `app_menu`.)
        let _ = self.handle.tx.send(Cmd::Quit);
        // L'arrêt du serveur peut durer environ 17 s : on attend le signal du chef d'orchestre,
        // borné à 20 s.
        if !self.handle.exited.wait(EXIT_WAIT) {
            log::warn!(
                "arrêt propre non confirmé en {} s : sortie",
                EXIT_WAIT.as_secs()
            );
        }
    }

    /// Le travail qui ne dessine pas. eframe l'appelle avant chaque `ui()` et aussi, fenêtre
    /// cachée après son premier affichage, à chaque `request_repaint` / `request_repaint_after`
    /// (passe logique seule, sans egui). C'est le fil principal : icône, menu et fenêtre se
    /// manipulent ici.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // La croix cache la fenêtre : le serveur continue, seul « Quitter » l'arrête. Cela se
        // traite ici et non dans `ui()` : dans une passe logique seule, l'évènement de fermeture
        // est consommé, et un `CancelClose` manquant serait pris par eframe pour une fermeture
        // définitive (`on_exit`, `Cmd::Quit`, sortie sans confirmation). Le même code sert les
        // deux types de passe (`ctx.input` voit `viewports` dans les deux ; les commandes
        // envoyées sont exécutées dans les deux). La déconnexion et l'extinction ne passent pas
        // par là : ce sont des arrêts de l'application, qui finissent dans `on_exit`.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }
        let st = self.handle.snapshot();
        self.hub = st.hub.as_ref().map(|h| h.0.clone());
        self.refresh_login();
        self.poll_picking();
        self.poll_web(&st);
        self.refresh_overview(&st);
        self.refresh_house(&st);
        self.refresh_todos(&st);
        while let Ok(action) = self.actions.try_recv() {
            self.do_action(ctx, action, &st);
        }

        if self.last_phase.as_ref() != Some(&st.phase) {
            let effects = phase_effects(&st.phase, self.setup_session);
            if effects.start_setup_session {
                self.setup_session = true;
            }
            if effects.apply_login_default {
                self.apply_login_default();
            }
            if effects.show_done {
                self.show_done = true;
            }
            if effects.open_window {
                self.show_window(ctx);
            }
            // `--open` : la fenêtre s'ouvre sur la destination demandée dès que le serveur tourne (ou
            // qu'il est à l'arrêt : état Arrêt des captures).
            let ready = match st.phase {
                Phase::Running => !self.show_done,
                Phase::Blocked(_) | Phase::Problem(_) => true,
                _ => false,
            };
            if ready {
                if let Some(dest) = self.open_at_start.take() {
                    self.go(dest);
                    self.show_window(ctx);
                }
            }
            self.last_phase = Some(st.phase.clone());
        }
        self.sync_tray(&st);

        ctx.request_repaint_after(if self.visible {
            VISIBLE_TICK
        } else {
            HIDDEN_TICK
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.visible {
            // eframe montre la fenêtre après sa première image, même créée cachée : on la recache,
            // une seule fois.
            if !self.hide_sent {
                self.hide_sent = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            return;
        }
        self.capture(&ctx);
        let st = self.handle.snapshot();
        let sidebar = self.sidebar_visible(&st);
        if sidebar {
            self.shortcuts_keys(&ctx, &st);
            let p = theme::palette(ui);
            let bar = |fill| {
                egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0, p.line))
            };
            if self.demo {
                egui::Panel::top("demo")
                    .exact_size(24.0)
                    .frame(bar(p.banner_info).inner_margin(egui::Margin::symmetric(12, 0)))
                    .show(ui, |ui| self.demo_band(ui));
            }
            egui::Panel::left("nav")
                .exact_size(shell::SIDEBAR)
                .resizable(false)
                .frame(
                    bar(p.surface)
                        .inner_margin(egui::Margin::symmetric(shell::SIDEBAR_MARGIN as i8, 10)),
                )
                .show(ui, |ui| self.sidebar(ui, &st));
            // Le pied de notice : visible sans défiler.
            if self.local_notice.is_some() {
                egui::Panel::bottom("notice")
                    .frame(
                        egui::Frame::new()
                            .fill(p.bg)
                            .inner_margin(egui::Margin::symmetric(24, 4)),
                    )
                    .show_separator_line(false)
                    .show(ui, |ui| self.show_local_notice(ui, &st));
            }
        }
        // Le corps : 20 px en haut, 24 px sur les côtés, 12 px en bas (maquettes).
        // Le fond est celui du thème : un cadre sans remplissage laisserait voir la couleur
        // d'effacement de la fenêtre (gris très sombre), invisible en sombre mais noir en clair.
        let bg = theme::palette(ui).bg;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bg)
                    .inner_margin(egui::Margin {
                        left: 24,
                        right: 24,
                        top: 20,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                let out = egui::ScrollArea::vertical()
                    .id_salt(("page", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.content(ui, &ctx, &st);
                        if !sidebar {
                            self.show_local_notice(ui, &st);
                        }
                    });
                // Le défilement masquerait un débordement : en démo, on le mesure et on le journalise.
                if self.demo {
                    let overflow = (out.content_size.y - out.inner_rect.height()).round() as i32;
                    if overflow != self.last_overflow {
                        self.last_overflow = overflow;
                        log::info!(
                            "mesure : contenu {:.0} px pour {:.0} px visibles (débordement {overflow} px)",
                            out.content_size.y,
                            out.inner_rect.height()
                        );
                    }
                }
            });
        if sidebar {
            self.show_sheet(&ctx, &st);
        }
        self.modal = ctx.memory(|m| m.top_modal_layer().is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui_wgpu::{wgpu, WgpuConfiguration, WgpuSetup};
    use ostal_server_app::startup::Failure;
    use protocol::mode::HomeMode;

    fn connect_menu(address: &str, with_submenu: bool) -> Vec<Entry> {
        let mut m = vec![
            Entry::Info("Appareils : 8 sur 8 répondent".into()),
            Entry::Separator,
        ];
        if with_submenu {
            m.push(Entry::Submenu {
                label: "Connecter un client".into(),
                entries: vec![
                    Entry::Info(format!("Adresse : {address}")),
                    Entry::Item {
                        action: Action::Open(Dest::page(Page::Computers)),
                        label: "Copier l'adresse".into(),
                        enabled: true,
                        checked: None,
                    },
                ],
            });
        }
        m.push(Entry::Item {
            action: Action::Quit,
            label: "Quitter".into(),
            enabled: true,
            checked: None,
        });
        m
    }

    #[test]
    fn a_changed_submenu_text_is_updated_in_place() {
        let shown = connect_menu("https://a.local:8443", true);
        assert_eq!(plan_menu(&shown, &shown), MenuPlan::Keep);
        let wanted = connect_menu("https://b.local:8443", true);
        assert_eq!(plan_menu(&shown, &wanted), MenuPlan::InPlace);
    }

    #[test]
    fn a_submenu_that_appears_or_changes_size_rebuilds_the_menu() {
        let without = connect_menu("https://a.local:8443", false);
        let with = connect_menu("https://a.local:8443", true);
        assert_eq!(plan_menu(&without, &with), MenuPlan::Rebuild);
        assert_eq!(plan_menu(&with, &without), MenuPlan::Rebuild);
        let mut longer = connect_menu("https://a.local:8443", true);
        if let Entry::Submenu { entries, .. } = &mut longer[2] {
            entries.push(Entry::Separator);
        }
        assert_eq!(plan_menu(&with, &longer), MenuPlan::Rebuild);
    }

    #[test]
    fn the_menu_never_discards_a_form_being_filled() {
        // Formulaire de caméra ouvert (mot de passe saisi) : « Ouvrir Ostal Server… » ou
        // l'action corrective ramènent la fenêtre telle quelle.
        let page = Dest::page;
        assert_eq!(
            menu_target(page(Page::Cameras), page(Page::Overview), true),
            page(Page::Cameras)
        );
        assert_eq!(
            menu_target(page(Page::Accounts), page(Page::Devices), true),
            page(Page::Accounts)
        );
        // Rien en cours : le menu mène où il le dit.
        assert_eq!(
            menu_target(page(Page::Cameras), page(Page::Overview), false),
            page(Page::Overview)
        );
        assert_eq!(
            menu_target(page(Page::Overview), Dest::sheet(Sheet::AddDevice), false),
            Dest::sheet(Sheet::AddDevice)
        );
    }

    #[test]
    fn gpu_preference_is_low_power() {
        let mut config = WgpuConfiguration::default();
        low_power_gpu(&mut config);
        let WgpuSetup::CreateNew(setup) = &config.wgpu_setup else {
            panic!("configuration inattendue");
        };
        assert_eq!(setup.power_preference, wgpu::PowerPreference::LowPower);
    }

    #[test]
    fn needs_setup_opens_the_window_by_itself() {
        let e = phase_effects(&Phase::NeedsSetup, false);
        assert!(e.start_setup_session && e.open_window);
        assert!(!e.apply_login_default && !e.show_done);
    }

    #[test]
    fn running_after_a_setup_shows_the_done_page() {
        let e = phase_effects(&Phase::Running, true);
        assert!(e.apply_login_default && e.show_done && e.open_window);
    }

    #[test]
    fn running_without_setup_only_applies_the_login_default() {
        let e = phase_effects(&Phase::Running, false);
        assert_eq!(
            e,
            PhaseEffects {
                apply_login_default: true,
                ..PhaseEffects::default()
            }
        );
    }

    #[test]
    fn other_phases_do_not_touch_the_window() {
        for p in [
            Phase::Starting,
            Phase::Stopping,
            Phase::Problem(Failure::stopped()),
        ] {
            assert_eq!(phase_effects(&p, true), PhaseEffects::default());
        }
    }

    fn running_menu(unreachable: &[&str], mode: protocol::mode::HomeMode) -> Vec<Entry> {
        let todos: Vec<Todo> = unreachable
            .iter()
            .enumerate()
            .take(1)
            .map(|(n, name)| Todo {
                kind: Kind::Settle(false),
                title: format!("{name} ne répond plus"),
                detail: String::new(),
                dest: Dest::page(Page::Devices),
                label: format!("Réessayer « {name} »"),
                fix: todo::Fix::RetryDevice(n as u64),
            })
            .collect();
        menu::build(&MenuInput {
            phase: &Phase::Running,
            todos: &todos,
            lines: &[],
            mode: Some(mode),
            demo: false,
            input: None,
            cause: None,
            setup_left: None,
            tried: None,
        })
    }

    #[test]
    fn identical_menus_are_kept() {
        let m = running_menu(&["Salon"], HomeMode::Present);
        assert_eq!(plan_menu(&m, &m.clone()), MenuPlan::Keep);
    }

    #[test]
    fn text_and_check_changes_are_updated_in_place() {
        // Un autre appareil injoignable, un autre mode : mêmes lignes, autres textes et coches.
        let (a, b) = (
            running_menu(&["Salon"], HomeMode::Present),
            running_menu(&["Cuisine", "Entrée"], HomeMode::Nuit),
        );
        assert_ne!(a, b);
        assert_eq!(plan_menu(&a, &b), MenuPlan::InPlace);
    }

    #[test]
    fn a_line_added_or_removed_rebuilds() {
        // L'action corrective n'existe que lorsque quelque chose ne va pas.
        let (none, one) = (
            running_menu(&[], HomeMode::Present),
            running_menu(&["Salon"], HomeMode::Present),
        );
        assert_eq!(plan_menu(&none, &one), MenuPlan::Rebuild);
        assert_eq!(plan_menu(&one, &none), MenuPlan::Rebuild);
        assert_eq!(plan_menu(&[], &none), MenuPlan::Rebuild);
    }

    #[test]
    fn a_swapped_action_or_kind_rebuilds() {
        let a = vec![Entry::Info("a".into()), Entry::Separator];
        let b = vec![Entry::Separator, Entry::Info("a".into())];
        assert_eq!(plan_menu(&a, &b), MenuPlan::Rebuild);
    }

    #[test]
    fn an_unreadable_backup_is_reported_without_a_panic() {
        let dir = std::env::temp_dir().join(format!("mh-ui-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("faux.ostal");
        std::fs::write(&file, "ce n'est pas une sauvegarde").unwrap();
        let err = inspect_backup(&dir, file).err().expect("refusé");
        // Une phrase en français : ni chemin ni erreur système (le détail va au journal).
        assert_eq!(err, BACKUP_UNUSABLE);
        assert!(!err.contains("faux.ostal") && !err.contains(':'), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
