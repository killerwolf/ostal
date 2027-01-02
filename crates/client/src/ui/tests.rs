//! L'interface sans fenêtre : événements du serveur (fabriqués à la main) → état affiché.
//! Le pendant côté réseau, contre le vrai serveur, est dans `tests/connection.rs`.

use super::*;
use ostal_client::net::Response;
use ostal_client::net::Store;
use protocol::events::{BridgeLink, Capabilities, CoverMotion};
use protocol::wire::{
    CameraView, DeviceView, ErrorCode, HistoryPoint, LatestReading, Metric, RuleRunView,
    WireBridge, WireNode,
};

fn node(node_id: u64, name: &str, caps: Capabilities) -> WireNode {
    WireNode {
        node_id,
        name: name.into(),
        device_name: name.into(),
        custom_name: None,
        icon: None,
        vendor: None,
        product: None,
        device_types: vec![],
        caps,
        bridge: None,
    }
}

fn view(node: WireNode, latest: Vec<LatestReading>) -> DeviceView {
    DeviceView {
        device: node,
        status: WireStatus::Online,
        last_seen: Some(10.0),
        mode: None,
        latest,
        open_since: None,
        cover_motion: None,
    }
}

fn reading(metric: Metric, value: f64, at: f64) -> LatestReading {
    LatestReading { metric, value, at }
}

fn snapshot(seq: u64, devices: Vec<DeviceView>) -> Snapshot {
    Snapshot {
        seq,
        server_time: 100.0,
        devices,
        plan: TextIds(HomePlan::default()),
        rules: TextIds(protocol::automation::RuleSet::default()),
        rule_runs: vec![],
        pairing_busy: false,
        cameras: vec![],
        mode: Some(Default::default()),
    }
}

struct Fixture {
    app: MatterApp,
    tx: mpsc::Sender<Event>,
}

impl Fixture {
    fn new() -> Fixture {
        // Le moteur réseau n'a aucune session (fichier de connexion inexistant, dossier
        // temporaire) : il ne contacte personne. Les événements viennent de `tx`.
        // Un dossier par essai (les réglages de Maison y sont écrits : jamais partagés).
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir()
            .join(format!(
                "mhd-ui-test-{}-{}-{}",
                std::process::id(),
                now_unix() as u64,
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ))
            .join("connexion.json");
        let (backend, _backend_events) =
            Backend::start(Store::at(path), std::sync::Arc::new(|| {}));
        let (tx, events) = mpsc::channel();
        let mut app = MatterApp::new(backend, events);
        // Jamais de vraie notification du système pendant les tests.
        app.notifier = Box::new(|_, _| {});
        Fixture { app, tx }
    }

    fn send(&self, event: Event) {
        self.tx.send(event).unwrap();
    }

    fn live(&mut self, event: WireEvent) {
        self.send(Event::Live(Box::new(event)));
        self.app.pump_network();
    }

    /// Relié, et les droits déjà lus (administrateur) : aucune requête en attente.
    fn connect(&mut self, snapshot: Snapshot) {
        self.connect_asking_rights(snapshot);
        self.app.pending.retain(|_, p| !matches!(p, Pending::Me));
    }

    fn connect_asking_rights(&mut self, snapshot: Snapshot) {
        self.send(Event::Link(Link::Connected {
            server_version: "0.1.0".into(),
            server: "https://127.0.0.1:8443#AA".into(),
        }));
        self.send(Event::Snapshot(Box::new(snapshot)));
        self.app.pump_network();
    }

    fn pending_ids(&self) -> Vec<u64> {
        self.app.pending.keys().copied().collect()
    }
}

/// Sans serveur : l'interface est sans liaison et n'envoie aucune commande.
#[test]
fn starts_disconnected_and_refuses_commands() {
    let mut f = Fixture::new();
    assert!(!f.app.connected());
    f.app.retry_device(1);
    f.app.pair("12345678901".into());
    f.app.test_rule(1);
    assert!(f.app.pending.is_empty(), "aucune requête en vol");
    assert!(matches!(f.app.pairing, Pairing::Idle));
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.contains("Plus de connexion")));
    assert!(f.app.model.devices.is_empty());
}

/// État complet puis événements → liste, résumés, appairage ; le tout vient du protocole.
#[test]
fn snapshot_then_events_drive_the_interface_state() {
    let mut f = Fixture::new();
    let bridge_id = 5;
    let shutter_id = u64::MAX - 0xFF;
    let plug_id = 4;
    let plug_caps = Capabilities {
        power: true,
        energy: true,
        on_off: true,
        ..Default::default()
    };
    let cover = Capabilities {
        cover: true,
        cover_position: true,
        ..Default::default()
    };
    let mut shutter = node(shutter_id, "Volet", cover);
    shutter.bridge = Some(WireBridge {
        node_id: bridge_id,
        endpoint: 2,
    });
    f.connect(snapshot(
        10,
        vec![
            view(
                node(
                    1,
                    "Salon",
                    Capabilities {
                        temperature: true,
                        humidity: true,
                        battery: true,
                        ..Default::default()
                    },
                ),
                vec![
                    reading(Metric::Temperature, 21.0, 90.0),
                    reading(Metric::Battery, 87.0, 90.0),
                    reading(Metric::BatteryLow, 1.0, 90.0),
                ],
            ),
            view(
                node(
                    3,
                    "Porte",
                    Capabilities {
                        contact: true,
                        ..Default::default()
                    },
                ),
                vec![reading(Metric::Open, 0.0, 90.0)],
            ),
            view(
                node(plug_id, "GRILLPLATS Plug", plug_caps),
                vec![
                    reading(Metric::Power, 85.0, 90.0),
                    reading(Metric::OnOff, 1.0, 90.0),
                ],
            ),
            view(node(bridge_id, "TaHoma", Capabilities::default()), vec![]),
            view(shutter, vec![reading(Metric::Position, 100.0, 90.0)]),
        ],
    ));
    assert!(f.app.connected());
    assert_eq!(f.app.model.devices.len(), 5);
    assert_eq!(
        f.app.selected, None,
        "le panneau de détail ne s'ouvre pas tout seul"
    );
    assert!(f.app.model.devices[&1]
        .summary()
        .contains("pile 87 % (faible)"));
    assert_eq!(f.app.model.devices[&shutter_id].summary(), "Ouvert");
    assert!(f.app.model.devices[&plug_id].summary().contains(" W"));

    // Mesures en direct : retenues si récentes, ignorées si plus anciennes que la valeur connue.
    f.live(WireEvent::Reading {
        node_id: 1,
        metric: Metric::Temperature,
        value: 22.5,
        at: 95.0,
    });
    f.live(WireEvent::Reading {
        node_id: 1,
        metric: Metric::Temperature,
        value: 10.0,
        at: 50.0,
    });
    assert_eq!(f.app.model.devices[&1].temperature().unwrap().value, 22.5);

    // Un volet se ferme.
    f.live(WireEvent::CoverMotion {
        node_id: shutter_id,
        motion: CoverMotion::Closing,
    });
    f.live(WireEvent::Reading {
        node_id: shutter_id,
        metric: Metric::Position,
        value: 0.0,
        at: 96.0,
    });
    f.live(WireEvent::CoverMotion {
        node_id: shutter_id,
        motion: CoverMotion::Stopped,
    });
    assert_eq!(f.app.model.devices[&shutter_id].summary(), "Fermé");

    // Appairage : progression, échec traduit, réussite, puis oubli.
    f.live(WireEvent::PairingProgress {
        message: "Recherche…".into(),
    });
    assert!(matches!(f.app.pairing, Pairing::InProgress(_)));
    f.live(WireEvent::PairingFailed {
        code: ErrorCode::PairingFailed,
        detail: Some("code invalide".into()),
    });
    match &f.app.pairing {
        Pairing::Failed(m) => assert_eq!(m, "L'appairage a échoué (code invalide)"),
        _ => panic!("échec attendu"),
    }
    f.live(WireEvent::PairingDone {
        node_id: 9,
        name: "Nouveau".into(),
    });
    f.live(WireEvent::DeviceUpdated {
        device: node(9, "Nouveau", Capabilities::default()),
    });
    assert!(matches!(f.app.pairing, Pairing::Success(_)));
    assert_eq!(f.app.selected, None, "l'appairage n'ouvre pas le détail");
    assert_eq!(f.app.toasts.len(), 2, "échec puis réussite, annoncés");
    assert_eq!(f.app.model.devices.len(), 6);
    f.live(WireEvent::DeviceRemoved { node_id: 9 });
    assert_eq!(f.app.model.devices.len(), 5);
    assert_eq!(f.app.selected, None);

    // Nom et icône choisis : le serveur renvoie la fiche, les dernières valeurs restent.
    let mut renamed = node(plug_id, "GRILLPLATS Plug", plug_caps);
    renamed.name = "Lampe du salon".into();
    renamed.custom_name = Some("Lampe du salon".into());
    renamed.icon = Some(Symbol::Light);
    f.live(WireEvent::DeviceUpdated { device: renamed });
    let p = &f.app.model.devices[&plug_id];
    assert_eq!(p.info.name, "Lampe du salon");
    assert_eq!(p.info.device_name, "GRILLPLATS Plug");
    assert_eq!(plan::icon_of(p), Some(Symbol::Light));
    assert_eq!(p.power().unwrap().value, 85.0);

    // Journal des règles : l'exécution arrive en événement.
    f.live(WireEvent::RuleRun(RuleRunView {
        rule_id: 1,
        name: "Porte ouverte".into(),
        at: 97.0,
        ok: true,
        detail: "ok".into(),
    }));
    assert_eq!(f.app.model.rule_runs.len(), 1);
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.contains("Porte ouverte") && l.contains("exécutée")));
}

#[test]
fn losing_the_link_wipes_every_piece_of_data_and_blocks_commands() {
    let mut f = Fixture::new();
    f.connect(snapshot(
        1,
        vec![view(
            node(
                1,
                "Salon",
                Capabilities {
                    temperature: true,
                    ..Default::default()
                },
            ),
            vec![reading(Metric::Temperature, 21.0, 90.0)],
        )],
    ));
    // Une série est en mémoire, une requête en vol.
    f.app.series.entry(1).or_default().load(0.0, false, &[]);
    f.app.maintain_series();
    f.app.confirm_clear = Some(1);
    assert!(f.app.series.contains_key(&1));

    f.send(Event::Link(Link::Reconnecting {
        attempt: 1,
        retry_in_s: 1,
        reason: "connexion coupée".into(),
    }));
    f.app.pump_network();
    assert!(!f.app.connected());
    assert!(f.app.model.devices.is_empty(), "plus aucune donnée périmée");
    assert!(f.app.series.is_empty(), "les séries sont vidées");
    assert!(f.app.pending.is_empty());
    assert!(f.app.confirm_clear.is_none());
    f.app.retry_device(1);
    f.app.set_cover(1, CoverCommand::Open);
    assert!(
        f.app.pending.is_empty(),
        "aucune commande sur des données périmées"
    );

    // Une réponse tardive à une requête d'avant la coupure est ignorée sans dégât.
    f.send(Event::Reply {
        id: 1,
        result: Ok(Response {
            status: 202,
            headers: vec![],
            body: vec![],
        }),
    });
    f.app.pump_network();
    assert!(f.app.model.devices.is_empty());

    // Retour : l'état complet est celui du serveur, rien d'ancien ne subsiste.
    f.connect(snapshot(
        7,
        vec![view(node(2, "Cuisine", Capabilities::default()), vec![])],
    ));
    assert_eq!(
        f.app.model.devices.keys().copied().collect::<Vec<_>>(),
        vec![2]
    );
}

#[test]
fn a_resync_keeps_the_display_but_asks_for_fresh_series() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        temperature: true,
        ..Default::default()
    };
    f.connect(snapshot(1, vec![view(node(1, "Salon", caps), vec![])]));
    f.app.series.entry(1).or_default().load(5.0, false, &[]);
    f.send(Event::Link(Link::Resyncing));
    f.app.pump_network();
    assert!(
        f.app.connected(),
        "pas de « Plus de connexion » pour une simple resynchronisation"
    );
    assert_eq!(f.app.model.devices.len(), 1);
    f.send(Event::Snapshot(Box::new(snapshot(
        9,
        vec![view(node(1, "Salon", caps), vec![])],
    ))));
    f.app.pump_network();
    assert_eq!(f.app.series[&1].fetched_since, None, "à relire");
}

#[test]
fn history_is_read_on_demand_filled_live_and_errors_are_shown() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        temperature: true,
        humidity: true,
        ..Default::default()
    };
    f.connect(snapshot(1, vec![view(node(1, "Salon", caps), vec![])]));
    // Le plan est l'onglet d'ouverture : l'historique se lit quand l'onglet Appareils est ouvert.
    f.app.view = View::Maison;
    f.app.selected = Some(1); // un clic sur la ligne
                              // Aucune lecture avant qu'une fiche ne la demande.
    assert!(f.app.series.is_empty());
    f.app.maintain_series();
    assert_eq!(f.pending_ids().len(), 1, "une lecture, pas plus");
    f.app.maintain_series();
    assert_eq!(
        f.pending_ids().len(),
        1,
        "pas de seconde lecture en même temps"
    );
    let id = f.pending_ids()[0];
    assert_eq!(f.app.series[&1].loading, Some(id));

    // Une mesure en direct pendant la lecture n'est pas ajoutée (la lecture la contiendra).
    f.live(WireEvent::Reading {
        node_id: 1,
        metric: Metric::Temperature,
        value: 20.0,
        at: 100.0,
    });
    assert_eq!(f.app.series[&1].len(Metric::Temperature), 0);

    let body = serde_json::to_vec(&HistoryResponse {
        node_id: 1,
        since: 10.0,
        until: 120.0,
        truncated: true,
        points: vec![
            HistoryPoint {
                at: 50.0,
                metric: Metric::Temperature,
                value: 19.0,
            },
            HistoryPoint {
                at: 100.0,
                metric: Metric::Temperature,
                value: 20.0,
            },
        ],
    })
    .unwrap();
    f.send(Event::Reply {
        id,
        result: Ok(Response {
            status: 200,
            headers: vec![],
            body,
        }),
    });
    f.app.pump_network();
    let s = &f.app.series[&1];
    assert_eq!(
        (s.len(Metric::Temperature), s.truncated, s.loading),
        (2, true, None)
    );

    // Ensuite les mesures en direct complètent la série ; une plus ancienne est ignorée.
    for (value, at) in [(21.0, 110.0), (5.0, 60.0)] {
        f.live(WireEvent::Reading {
            node_id: 1,
            metric: Metric::Temperature,
            value,
            at,
        });
    }
    assert_eq!(f.app.series[&1].len(Metric::Temperature), 3);

    // Échec de lecture : message en français, pas de relecture en boucle.
    f.app.series.get_mut(&1).unwrap().fetched_since = None;
    f.app.maintain_series();
    let id = f.pending_ids()[0];
    f.send(Event::Reply {
        id,
        result: Err(NetError::Api {
            status: 404,
            code: Some(ErrorCode::NotFound),
            detail: None,
            retry_after_s: None,
        }),
    });
    f.app.pump_network();
    assert!(f.app.series[&1]
        .error
        .as_deref()
        .is_some_and(|e| e.starts_with("Introuvable")));
    f.app.maintain_series();
    assert!(
        f.pending_ids().is_empty(),
        "pas de relecture automatique après un échec"
    );
}

#[test]
fn command_failures_are_translated_and_shown() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.pair("00000000000".into());
    assert!(matches!(f.app.pairing, Pairing::InProgress(_)));
    let id = f.pending_ids()[0];
    f.send(Event::Reply {
        id,
        result: Err(NetError::Api {
            status: 409,
            code: Some(ErrorCode::PairingBusy),
            detail: None,
            retry_after_s: None,
        }),
    });
    f.app.pump_network();
    match &f.app.pairing {
        Pairing::Failed(m) => assert_eq!(m, "Un appairage est déjà en cours."),
        _ => panic!(),
    }

    f.app.retry_device(42);
    let id = f.pending_ids()[0];
    f.send(Event::Reply {
        id,
        result: Err(NetError::Timeout),
    });
    f.app.pump_network();
    let banner = f.app.error_banner.as_ref().unwrap();
    assert!(banner.1.contains("Reconnexion de l'appareil") && banner.1.contains("pas répondu"));
}

#[test]
fn other_clients_changes_arrive_without_overwriting_an_edit() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let renamed = |name: &str| {
        let mut p = HomePlan::default();
        p.floors[0].name = name.into();
        p
    };
    // Rien en cours d'édition : la version d'un autre client est adoptée.
    f.live(WireEvent::PlanChanged {
        plan: TextIds(renamed("Vu d'ailleurs")),
    });
    assert_eq!(f.app.plan.show_name(), "Vu d'ailleurs");

    // Édition locale en cours : la version d'ailleurs est retenue à part, rien n'est écrasé.
    f.app.plan.edit_name("Mon édition");
    f.live(WireEvent::PlanChanged {
        plan: TextIds(renamed("Encore ailleurs")),
    });
    assert_eq!(f.app.plan.show_name(), "Mon édition");
    assert!(f.app.plan.has_remote_banner());

    // Tant que l'utilisateur n'a pas choisi, son édition ne part pas écraser l'autre version.
    let later = Instant::now() + Duration::from_secs(5);
    assert!(f.app.plan.poll_save(later, false).is_none());
    f.app.plan.keep_mine();
    // Les modifications sont envoyées une à la fois, après un délai de calme.
    assert!(f.app.plan.poll_save(later, false).is_some());
    f.app.save_documents(later, false);
    assert!(f
        .app
        .pending
        .values()
        .any(|p| matches!(p, Pending::PlanSave)));
    assert!(
        f.app.plan.poll_save(later, false).is_none(),
        "un seul envoi en vol"
    );
}

#[test]
fn server_notifications_are_shown_in_the_interface() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.live(WireEvent::Notification {
        title: "Porte".into(),
        message: "La porte est ouverte".into(),
        at: 1.0,
    });
    assert_eq!(f.app.toasts.len(), 1);
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.contains("La porte est ouverte")));
    // Elles disparaissent d'elles-mêmes.
    f.app.toasts[0].until = Instant::now() - Duration::from_secs(1);
    let ctx = egui::Context::default();
    f.app.toasts_ui(&ctx);
    assert!(f.app.toasts.is_empty());
}

#[test]
fn backup_summary_reads_naturally() {
    let s = ImportSummary {
        created: "2026-11-09T10:00:00+01:00".into(),
        devices: 12,
        rooms: 7,
        rules: 1,
        cameras: 0,
        history_files: 12,
        has_plan: true,
        has_rules: true,
        disabled_rules: Vec::new(),
    };
    let text = describe_backup(&s);
    assert!(
        text.starts_with("12 appareils, 7 pièces, 1 règle, sauvegarde du "),
        "{text}"
    );
    assert!(!text.contains("désactivée"), "{text}");
    // Les caméras sont comptées quand il y en a.
    let with_cameras = ImportSummary {
        cameras: 2,
        ..s.clone()
    };
    assert!(
        describe_backup(&with_cameras)
            .starts_with("12 appareils, 7 pièces, 1 règle, 2 caméras, sauvegarde du "),
        "{}",
        describe_backup(&with_cameras)
    );
    // Les brouillons désactivés par l'import sont nommés.
    let with_drafts = ImportSummary {
        disabled_rules: vec!["Alerte porte".into(), "Test".into()],
        ..s
    };
    let text = describe_backup(&with_drafts);
    assert!(
        text.contains("2 règles désactivée(s)") && text.contains("« Alerte porte », « Test »"),
        "{text}"
    );
}

#[test]
fn files_from_the_server_are_written_privately_when_they_hold_keys() {
    let dir = std::env::temp_dir().join(format!("mhd-ui-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sauvegarde.ostal");
    // Un fichier existant aux droits larges est resserré.
    std::fs::write(&path, "ancien").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    ostal_client::net::files::write_file(&path, b"{}", true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"{}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ago_formatting() {
    assert_eq!(ago(5.4), "il y a 5 s");
    assert_eq!(ago(125.0), "il y a 2 min");
    assert_eq!(ago(7300.0), "il y a 2 h");
    assert_eq!(ago(-3.0), "il y a 0 s");
}

#[test]
fn bridge_link_type_is_the_wire_one() {
    // Le client n'a plus de double état : le pont vient tel quel du protocole.
    let link = WireBridge {
        node_id: 1,
        endpoint: 2,
    };
    let _: Option<WireBridge> = Some(link);
    let _ = BridgeLink {
        node_id: 1,
        endpoint: 2,
    };
}

// ---------------------------------------------------------------------------
// Brouillons, coupures, essais : plan et règles
// ---------------------------------------------------------------------------

fn api_error(status: u16, code: ErrorCode) -> NetError {
    NetError::Api {
        status,
        code: Some(code),
        detail: None,
        retry_after_s: None,
    }
}

fn ok_reply(id: u64, body: Vec<u8>) -> Event {
    Event::Reply {
        id,
        result: Ok(Response {
            status: 200,
            headers: vec![],
            body,
        }),
    }
}

fn err_reply(id: u64, error: NetError) -> Event {
    Event::Reply {
        id,
        result: Err(error),
    }
}

fn pending_of(f: &Fixture, wanted: impl Fn(&Pending) -> bool) -> Option<u64> {
    f.app
        .pending
        .iter()
        .find(|(_, p)| wanted(p))
        .map(|(id, _)| *id)
}

fn disconnect(f: &mut Fixture) {
    f.send(Event::Link(Link::Reconnecting {
        attempt: 1,
        retry_in_s: 1,
        reason: "connexion coupée".into(),
    }));
    f.app.pump_network();
}

/// Un webhook sans adresse n'est pas envoyé : le serveur répondrait 400 et l'action
/// disparaîtrait avec toute l'édition. Le brouillon reste visible, puis part une fois complet.
#[test]
fn a_rule_with_an_empty_webhook_stays_a_visible_draft_until_it_is_complete() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    let later = Instant::now() + Duration::from_secs(5);
    assert!(f.app.rules.poll_save(later, false).is_none());
    f.app.save_documents(later, false);
    assert!(pending_of(&f, |p| matches!(p, Pending::RulesSave)).is_none());
    let notice = f.app.rules.notice().expect("brouillon visible");
    assert!(
        notice.contains("Brouillon non envoyé") && notice.contains("adresse"),
        "{notice}"
    );
    assert_eq!(f.app.rules.rule_count(), 1);
    // À moitié saisie, ce n'est toujours pas une adresse.
    f.app.rules.set_webhook_url("htt");
    assert!(f.app.rules.poll_save(later, false).is_none());
    // Complète, elle part.
    f.app.rules.set_webhook_url("https://exemple.fr/hook");
    assert!(f.app.rules.notice().is_none());
    f.app.save_documents(later, false);
    assert!(pending_of(&f, |p| matches!(p, Pending::RulesSave)).is_some());
}

/// Un 400 garde le brouillon et dit pourquoi : ni retour en arrière, ni renvoi en boucle.
#[test]
fn a_400_keeps_the_draft_shows_the_error_and_is_not_resent_in_a_loop() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("https://exemple.fr/a");
    let later = Instant::now() + Duration::from_secs(5);
    f.app.save_documents(later, false);
    let id = pending_of(&f, |p| matches!(p, Pending::RulesSave)).unwrap();
    f.send(err_reply(id, api_error(400, ErrorCode::BadRequest)));
    f.app.pump_network();
    assert_eq!(f.app.rules.rule_count(), 1, "le brouillon n'est pas écrasé");
    assert!(f.app.rules.editing());
    assert!(f.app.rules.notice().unwrap().contains("refusé"));
    let banner = f.app.error_banner.as_ref().expect("erreur affichée");
    assert!(banner.1.contains("brouillon gardé"), "{}", banner.1);
    // Pas de boucle de 400.
    f.app.save_documents(later + Duration::from_secs(60), false);
    assert!(pending_of(&f, |p| matches!(p, Pending::RulesSave)).is_none());
    // Une nouvelle modification relance l'envoi.
    f.app.rules.set_webhook_url("https://exemple.fr/b");
    f.app
        .save_documents(later + Duration::from_secs(120), false);
    assert!(pending_of(&f, |p| matches!(p, Pending::RulesSave)).is_some());
}

/// Délai dépassé ou 503 : le document reste à envoyer ; un refus définitif (4xx) revient en arrière.
#[test]
fn only_a_4xx_rolls_back_a_timeout_or_503_keeps_the_document_dirty() {
    let renamed = |f: &mut Fixture| {
        f.app.plan.edit_name("Mon édition");
        let later = Instant::now() + Duration::from_secs(5);
        f.app.save_documents(later, false);
        (
            pending_of(f, |p| matches!(p, Pending::PlanSave)).unwrap(),
            later,
        )
    };
    for transient in [
        NetError::Timeout,
        api_error(503, ErrorCode::Unavailable),
        NetError::Unreachable("coupée".into()),
    ] {
        let mut f = Fixture::new();
        f.connect(snapshot(1, vec![]));
        let (id, later) = renamed(&mut f);
        f.send(err_reply(id, transient));
        f.app.pump_network();
        assert_eq!(
            f.app.plan.show_name(),
            "Mon édition",
            "pas de retour en arrière"
        );
        assert!(f.app.plan.editing());
        let soon = Instant::now() + Duration::from_secs(1);
        assert!(
            f.app.plan.poll_save(soon, false).is_none(),
            "pas tout de suite"
        );
        assert!(
            f.app
                .plan
                .poll_save(later + Duration::from_secs(10), false)
                .is_some(),
            "nouvel essai plus tard"
        );
    }
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let (id, _) = renamed(&mut f);
    f.send(err_reply(id, api_error(404, ErrorCode::NotFound)));
    f.app.pump_network();
    assert_eq!(
        f.app.plan.show_name(),
        "Rez-de-chaussée",
        "refus définitif : retour au serveur"
    );
    assert!(!f.app.plan.editing());
}

/// Un clic d'onglet pendant le délai de calme ne doit pas laisser « souris enfoncée » en mémoire.
#[test]
fn holding_is_read_at_each_pass_not_remembered_from_the_last_drawing() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Mon édition");
    let later = Instant::now() + Duration::from_secs(5);
    let ctx = egui::Context::default();
    let pass = |f: &mut Fixture, pressed: Option<bool>| {
        let mut input = egui::RawInput::default();
        if let Some(pressed) = pressed {
            input.events.push(egui::Event::PointerButton {
                pos: egui::pos2(5.0, 5.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        ctx.begin_pass(input);
        f.app.tick(&ctx, later);
        ctx.end_pass().textures_delta.clear();
    };
    pass(&mut f, Some(true));
    assert!(
        pending_of(&f, |p| matches!(p, Pending::PlanSave)).is_none(),
        "glisser en cours : rien n'est envoyé"
    );
    pass(&mut f, Some(false));
    assert!(
        pending_of(&f, |p| matches!(p, Pending::PlanSave)).is_some(),
        "relâché : l'envoi part, sans autre dessin du plan"
    );
}

/// Une coupure ne perd pas l'édition : elle repart à la reprise si le serveur n'a pas changé.
#[test]
fn an_edit_survives_a_reconnection_and_is_sent_on_resume() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Mon édition");
    disconnect(&mut f);
    assert_eq!(f.app.plan.show_name(), "Mon édition", "brouillon gardé");
    assert!(f.app.model.devices.is_empty());
    let later = Instant::now() + Duration::from_secs(5);
    assert!(
        f.app.plan.poll_save(later, false).is_none(),
        "rien avant la reprise"
    );
    f.connect(snapshot(9, vec![]));
    assert_eq!(f.app.plan.show_name(), "Mon édition");
    assert!(!f.app.plan.has_remote_banner());
    f.app.save_documents(later, false);
    assert!(pending_of(&f, |p| matches!(p, Pending::PlanSave)).is_some());
}

#[test]
fn a_server_that_changed_during_the_outage_warns_instead_of_being_overwritten() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Mon édition");
    disconnect(&mut f);
    let mut other = snapshot(9, vec![]);
    other.plan.0.floors[0].name = "Modifié ailleurs".into();
    f.connect(other);
    assert_eq!(f.app.plan.show_name(), "Mon édition");
    assert!(f.app.plan.has_remote_banner(), "l'utilisateur est prévenu");
    f.app
        .save_documents(Instant::now() + Duration::from_secs(5), false);
    assert!(pending_of(&f, |p| matches!(p, Pending::PlanSave)).is_none());
}

/// Déconnexion volontaire, certificat changé, autre serveur : jamais de brouillon vers un autre serveur.
#[test]
fn a_draft_is_dropped_when_the_session_ends_or_the_server_is_not_the_same() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Mon édition");
    f.send(Event::Link(Link::LoggedOut {
        url: None,
        pinned: false,
        reason: None,
    }));
    f.app.pump_network();
    assert!(!f.app.plan.editing());

    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("https://exemple.fr/a");
    disconnect(&mut f);
    assert!(f.app.rules.editing());
    // La liaison revient, mais vers un autre serveur.
    f.send(Event::Link(Link::Connected {
        server_version: "0.1.0".into(),
        server: "https://127.0.0.1:9999#BB".into(),
    }));
    f.send(Event::Snapshot(Box::new(snapshot(1, vec![]))));
    f.app.pump_network();
    assert!(
        !f.app.rules.editing(),
        "le brouillon de l'autre serveur est abandonné"
    );
    assert_eq!(f.app.rules.rule_count(), 0);
}

#[test]
fn closing_the_window_sends_what_is_pending_and_never_blocks() {
    // Rien ne répond : l'attente est bornée.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Dernier mot");
    let started = Instant::now();
    f.app.flush_on_exit(Duration::from_millis(150));
    assert!(started.elapsed() >= Duration::from_millis(140));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(
        pending_of(&f, |p| matches!(p, Pending::PlanSave)).is_some(),
        "l'envoi est parti sans attendre le délai de calme"
    );

    // Le serveur répond vite : on repart aussitôt, l'édition est enregistrée.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Dernier mot");
    let mut stored = HomePlan::default();
    stored.floors[0].name = "Dernier mot".into();
    let body = serde_json::to_vec(&TextIds(stored)).unwrap();
    let tx = f.tx.clone();
    // Le moteur numérote ses requêtes à partir de 1, et la première a lu les droits.
    let answer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        tx.send(ok_reply(2, body)).unwrap();
    });
    let started = Instant::now();
    f.app.flush_on_exit(Duration::from_secs(5));
    answer.join().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "reparti dès la réponse"
    );
    assert!(!f.app.plan.editing());
}

/// Un brouillon incomplet, un autre client qui a modifié : rien n'est envoyé à la fermeture.
#[test]
fn closing_the_window_never_sends_an_incomplete_draft() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    f.app.flush_on_exit(Duration::from_millis(50));
    assert!(f.app.pending.is_empty());
}

/// « Tester » juste après une modification attend que la dernière version soit enregistrée.
#[test]
fn testing_a_rule_waits_for_the_latest_version_to_be_saved() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("https://exemple.fr/a");
    f.app.test_rule(1);
    let save = pending_of(&f, |p| matches!(p, Pending::RulesSave)).expect("envoi immédiat");
    assert!(
        pending_of(&f, |p| matches!(p, Pending::Command { .. })).is_none(),
        "le test n'a pas encore le droit de partir"
    );
    // Le serveur a gardé la nouvelle version : le test part.
    let stored = f.app.rules.poll_save(Instant::now(), false);
    assert!(stored.is_none());
    f.send(ok_reply(save, b"{}".to_vec()));
    f.app.pump_network();
    let test = pending_of(
        &f,
        |p| matches!(p, Pending::Command { what, .. } if *what == "Test de la règle"),
    );
    assert!(test.is_some(), "le test part une fois la règle enregistrée");
}

#[test]
fn testing_is_refused_while_the_edit_cannot_be_saved() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    f.app.test_rule(1);
    assert!(
        f.app.pending.is_empty(),
        "ni envoi ni test d'une version périmée"
    );
    assert!(f
        .app
        .error_banner
        .as_ref()
        .unwrap()
        .1
        .contains("Test impossible"));
    // Sans modification en attente, le test part tout de suite.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.test_rule(1);
    assert!(pending_of(&f, |p| matches!(p, Pending::Command { .. })).is_some());
}

// ---------------------------------------------------------------------------
// Plan sans étage, appairage, fenêtre Données, mémoire à la déconnexion, notifications
// ---------------------------------------------------------------------------

/// Un plan sans étage (jamais envoyé par ce serveur, mais l'interface ne doit pas en dépendre)
/// est remplacé par le plan par défaut ; il ne fait pas paniquer l'affichage.
#[test]
fn a_plan_without_floors_never_reaches_the_drawing_code() {
    let mut f = Fixture::new();
    let mut empty = snapshot(1, vec![]);
    empty.plan.0.floors.clear();
    f.connect(empty);
    assert_eq!(f.app.plan.show_name(), "Rez-de-chaussée");
    let mut none = HomePlan::default();
    none.floors.clear();
    f.live(WireEvent::PlanChanged {
        plan: TextIds(none),
    });
    assert_eq!(f.app.plan.show_name(), "Rez-de-chaussée");
    // Dessin réel du plan, sans fenêtre : ne panique pas.
    let ctx = egui::Context::default();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let _ = f.app.plan.show(ui, &f.app.model, |_| {});
    })
    .textures_delta
    .clear();
    // Et même si un plan vide atteignait l'affichage (garde obligatoire, au lieu d'une panique).
    f.app.plan.force_no_floor();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        assert!(matches!(
            f.app.plan.show(ui, &f.app.model, |_| {}),
            plan::PlanAction::None
        ));
    })
    .textures_delta
    .clear();
}

#[test]
fn a_pairing_stuck_in_progress_is_released_by_a_snapshot_that_says_it_is_over() {
    let mut f = Fixture::new();
    let mut busy = snapshot(1, vec![]);
    busy.pairing_busy = true;
    f.connect(busy);
    assert!(matches!(f.app.pairing, Pairing::InProgress(_)));
    // Resynchronisation : la fin de l'appairage a été manquée.
    f.send(Event::Snapshot(Box::new(snapshot(5, vec![]))));
    f.app.pump_network();
    assert!(matches!(f.app.pairing, Pairing::Idle));

    // Mais une demande d'appairage encore en vol n'est pas interrompue par un état complet.
    f.app.pair("12345678901".into());
    assert!(matches!(f.app.pairing, Pairing::InProgress(_)));
    f.send(Event::Snapshot(Box::new(snapshot(6, vec![]))));
    f.app.pump_network();
    assert!(matches!(f.app.pairing, Pairing::InProgress(_)));
}

#[test]
fn the_pairing_code_is_erased_as_soon_as_pairing_ends() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.code = "12345678901".into();
    f.live(WireEvent::PairingFailed {
        code: ErrorCode::PairingFailed,
        detail: None,
    });
    assert!(f.app.code.is_empty());
    f.app.code = "12345678901".into();
    f.app.pair("12345678901".into());
    let id = pending_of(&f, |p| matches!(p, Pending::Pair)).unwrap();
    f.send(err_reply(id, api_error(409, ErrorCode::PairingBusy)));
    f.app.pump_network();
    assert!(f.app.code.is_empty());
}

#[test]
fn disconnecting_forgets_the_journal_the_toasts_the_code_and_the_dialogs_in_progress() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.code = "12345678901".into();
    f.live(WireEvent::Notification {
        title: "Porte".into(),
        message: "ouverte".into(),
        at: 1.0,
    });
    f.app.show_error("une erreur".into());
    assert!(!f.app.log.is_empty() && !f.app.toasts.is_empty());
    f.app.data_dialog = Some(DataDialog::Busy("Téléchargement…".into()));
    disconnect(&mut f);
    assert!(f.app.toasts.is_empty());
    assert!(f.app.code.is_empty());
    assert!(f.app.error_banner.is_none());
    assert!(
        f.app.data_dialog.is_none(),
        "plus de téléchargement attendu"
    );
    assert_eq!(f.app.log.len(), 1, "seule la raison de la coupure reste");
    assert!(f.app.log[0].contains("Liaison perdue"));

    // « Import accepté » reste affiché : le serveur redémarre, la coupure est attendue.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.data_dialog = Some(DataDialog::ImportStarted);
    disconnect(&mut f);
    assert!(matches!(f.app.data_dialog, Some(DataDialog::ImportStarted)));
    // Déconnexion volontaire : seules les confirmations d'import disparaissent aussi.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.data_dialog = Some(DataDialog::ConfirmImport {
        path: PathBuf::from("/tmp/x.ostal"),
        summary: "1 appareil".into(),
        bytes: Arc::new(vec![1, 2, 3]),
        server: f.app.server.clone(),
        identity_warning: None,
        replace_armed: false,
    });
    f.send(Event::Link(Link::LoggedOut {
        url: None,
        pinned: false,
        reason: None,
    }));
    f.app.pump_network();
    assert!(f.app.data_dialog.is_none());
}

/// Une sauvegarde ne part jamais vers un autre serveur que celui qui l'a validée.
#[test]
fn a_backup_is_only_sent_to_the_server_that_checked_it() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let bytes = Arc::new(vec![b'{', b'}']);
    let confirm = |server: Option<String>| DataDialog::ConfirmImport {
        path: PathBuf::from("/tmp/x.ostal"),
        summary: "résumé".into(),
        bytes: bytes.clone(),
        server,
        identity_warning: None,
        replace_armed: false,
    };
    // Validée par un autre serveur : refus, rien n'est envoyé.
    f.app.data_dialog = Some(confirm(Some("https://autre:8443#CC".into())));
    f.app.confirm_import(false);
    assert!(pending_of(&f, |p| matches!(p, Pending::ImportApply)).is_none());
    assert!(matches!(
        f.app.data_dialog,
        Some(DataDialog::Message { ok: false, .. })
    ));
    // Validée par ce serveur : elle part, sans copie du contenu.
    f.app.data_dialog = Some(confirm(f.app.server.clone()));
    f.app.confirm_import(false);
    assert!(pending_of(&f, |p| matches!(p, Pending::ImportApply)).is_some());
}

/// La sauvegarde lue sert à la vérification puis à l'import réel sans être copiée.
#[test]
fn the_backup_read_by_a_network_thread_is_shared_never_copied() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let bytes = Arc::new(vec![0u8; 1024]);
    f.app.pending.insert(
        77,
        Pending::ReadBackup {
            path: PathBuf::from("/tmp/x.ostal"),
        },
    );
    f.send(Event::FileRead {
        id: 77,
        result: Ok(bytes.clone()),
    });
    f.app.pump_network();
    let Some(Pending::ImportCheck { bytes: held, .. }) = f
        .app
        .pending
        .values()
        .find(|p| matches!(p, Pending::ImportCheck { .. }))
    else {
        panic!("la vérification n'est pas partie")
    };
    assert!(Arc::ptr_eq(held, &bytes), "même contenu, pas une copie");
    // Fichier trop gros ou illisible : message, rien d'envoyé.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.pending.insert(
        3,
        Pending::ReadBackup {
            path: PathBuf::from("/tmp/x.ostal"),
        },
    );
    f.send(Event::FileRead {
        id: 3,
        result: Err(NetError::Local("fichier trop volumineux".into())),
    });
    f.app.pump_network();
    assert!(matches!(
        f.app.data_dialog,
        Some(DataDialog::Message { ok: false, .. })
    ));
    assert!(f.app.pending.is_empty());
}

#[test]
fn a_rule_notification_also_raises_a_local_notification() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    f.app.notifier = Box::new(move |title, message| {
        log.borrow_mut()
            .push((title.to_string(), message.to_string()));
    });
    f.live(WireEvent::Notification {
        title: "Porte d'entrée".into(),
        message: "ouverte à 14:02".into(),
        at: 1.0,
    });
    assert_eq!(
        seen.borrow().as_slice(),
        [("Porte d'entrée".to_string(), "ouverte à 14:02".to_string())]
    );
    assert_eq!(f.app.toasts.len(), 1, "le toast reste");
}

#[test]
fn forgetting_the_certificate_is_not_offered_while_logging_in() {
    let mut screen = connect::ConnectScreen::new();
    assert!(screen.reset_allowed());
    screen.start_logging_in();
    assert!(!screen.reset_allowed());
}

/// Un nouvel essai de connexion n'efface pas le journal : l'avis du moteur et la raison de la
/// coupure restent lisibles.
#[test]
fn a_new_connection_attempt_does_not_erase_the_journal() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    disconnect(&mut f);
    f.send(Event::Notice("La session reste ouverte, mais…".into()));
    f.send(Event::Link(Link::Connecting));
    f.app.pump_network();
    let lines = f
        .app
        .log
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        lines.contains("Liaison perdue") && lines.contains("La session reste ouverte"),
        "{lines}"
    );
    assert!(
        f.app.model.devices.is_empty(),
        "les données, elles, sont bien effacées"
    );
}

// ---------------------------------------------------------------------------
// Fermeture de la fenêtre, brouillons perdus, indicateur global, retour au serveur
// ---------------------------------------------------------------------------

/// Sans brouillon, ou avec un brouillon complet (il part à la fermeture) : on ferme sans question.
#[test]
fn closing_asks_nothing_when_nothing_would_be_lost() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    assert_eq!(f.app.on_close_requested(), CloseDecision::Allow);
    f.app.rules.add_webhook_rule("https://exemple.fr/ok");
    assert_eq!(f.app.on_close_requested(), CloseDecision::Allow);
    assert!(f.app.close_prompt.is_none());
}

/// Ce qui ne peut pas partir (adresse incomplète, liaison coupée, choix « modifié ailleurs »
/// en attente) est signalé avant de fermer ; la seconde demande passe, « Rester » annule.
#[test]
fn closing_asks_before_losing_a_draft_that_cannot_be_sent() {
    // Webhook incomplet.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    let CloseDecision::Ask(text) = f.app.on_close_requested() else {
        panic!("la question devait être posée");
    };
    assert!(
        text.contains("les règles") && text.contains("adresse"),
        "{text}"
    );
    assert_eq!(f.app.close_prompt.as_deref(), Some(text.as_str()));
    // Il insiste : la fenêtre ne reste jamais bloquée (Cmd+Q ne passe de toute façon pas ici).
    assert_eq!(f.app.on_close_requested(), CloseDecision::Allow);
    // « Rester » : la question disparaît, la prochaine demande la repose.
    f.app.close_prompt = None;
    assert!(matches!(f.app.on_close_requested(), CloseDecision::Ask(_)));
    // Dès qu'il n'y a plus rien à perdre, la question disparaît d'elle-même.
    f.app.rules.set_webhook_url("https://exemple.fr/ok");
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        f.app.close_prompt_window(&ui.ctx().clone());
    });
    output.textures_delta.clear();
    assert!(f.app.close_prompt.is_none());

    // Liaison coupée avec un brouillon gardé.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Étage A");
    disconnect(&mut f);
    let CloseDecision::Ask(text) = f.app.on_close_requested() else {
        panic!("liaison coupée : la question devait être posée");
    };
    assert!(
        text.contains("le plan") && text.contains("liaison"),
        "{text}"
    );

    // Un autre client a modifié pendant l'édition : rien ne part tant qu'on n'a pas choisi.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Mon étage");
    let mut other = HomePlan::default();
    other.floors[0].name = "Étage d'un autre".into();
    f.live(WireEvent::PlanChanged {
        plan: TextIds(other),
    });
    assert!(f.app.plan.conflict_pending());
    let CloseDecision::Ask(text) = f.app.on_close_requested() else {
        panic!("conflit : la question devait être posée");
    };
    assert!(text.contains("le plan"), "{text}");
}

/// Un brouillon incomplet ou un choix en attente se voit depuis toutes les vues, et l'on peut
/// sortir d'un brouillon de règles en revenant à la version du serveur.
#[test]
fn a_pending_draft_shows_in_the_top_bar_and_can_be_dropped() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    assert!(f.app.sync_alerts().is_empty());
    f.app.view = View::Maison;
    f.app.rules.add_webhook_rule("");
    let alerts = f.app.sync_alerts();
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(alerts[0].view, View::Rules);
    assert_eq!(alerts[0].label, "⚠ Règles non enregistrées");
    assert!(alerts[0].detail.contains("adresse"), "{alerts:?}");

    // Revenir à la version du serveur : le brouillon disparaît, l'indicateur aussi.
    assert!(f.app.rules.revert_to_server());
    assert_eq!(f.app.rules.rule_count(), 0);
    assert!(!f.app.rules.editing());
    assert!(f.app.sync_alerts().is_empty());
    // Et rien ne repart tout seul.
    f.app
        .save_documents(Instant::now() + Duration::from_secs(5), false);
    assert!(f.app.pending.is_empty());

    // Plan modifié ailleurs pendant l'édition.
    f.app.plan.edit_name("Mon étage");
    let mut other = HomePlan::default();
    other.floors[0].name = "Étage d'un autre".into();
    f.live(WireEvent::PlanChanged {
        plan: TextIds(other),
    });
    let alerts = f.app.sync_alerts();
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(
        (alerts[0].view, alerts[0].label.as_str()),
        (View::Maison, "⚠ Plan modifié ailleurs")
    );
    assert!(f.app.plan.revert_to_server());
    assert_eq!(f.app.plan.show_name(), "Étage d'un autre");
    assert!(f.app.sync_alerts().is_empty());

    // Liaison perdue avec un brouillon gardé : indiqué aussi.
    f.app.plan.edit_name("Liaison perdue");
    disconnect(&mut f);
    let alerts = f.app.sync_alerts();
    assert!(
        alerts.iter().any(|a| a.view == View::Maison
            && a.label == "⚠ Plan non enregistré"
            && a.detail.contains("coupée")),
        "{alerts:?}"
    );
    // Sans version du serveur connue, on ne peut pas revenir en arrière.
    assert!(!f.app.plan.revert_to_server());
    assert_eq!(f.app.plan.show_name(), "Liaison perdue");
}

/// Pas de retour en arrière pendant un envoi : sa réponse réécrirait le document.
#[test]
fn dropping_a_draft_is_refused_while_an_upload_is_in_flight() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("https://exemple.fr/ok");
    f.app
        .save_documents(Instant::now() + Duration::from_secs(5), false);
    assert!(pending_of(&f, |p| matches!(p, Pending::RulesSave)).is_some());
    assert!(!f.app.rules.revert_to_server());
    assert_eq!(f.app.rules.rule_count(), 1);
}

/// Un retour à l'écran de connexion qui abandonne un brouillon le dit, sur chaque écran.
#[test]
fn leaving_for_the_login_screen_says_what_was_dropped() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    f.app.plan.edit_name("Autre nom");
    f.send(Event::Link(Link::LoggedOut {
        url: Some("https://127.0.0.1:8443".into()),
        pinned: true,
        reason: Some("Votre session a expiré.".into()),
    }));
    f.app.pump_network();
    let message = f.app.connect.message_text().expect("un message");
    assert!(
        message.contains("Votre session a expiré.")
            && message.contains("du plan et des règles")
            && message.contains("abandonnées"),
        "{message}"
    );
    assert!(!f.app.rules.editing() && !f.app.plan.editing());

    // Certificat changé : même dire.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    f.send(Event::Link(Link::CertificateChanged {
        url: "https://127.0.0.1:8443".into(),
        expected: "AA".into(),
        found: "BB".into(),
    }));
    f.app.pump_network();
    let message = f.app.connect.message_text().expect("un message");
    assert!(
        message.contains("des règles") && message.contains("abandonnées"),
        "{message}"
    );

    // Rien à perdre : pas de message inventé.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.send(Event::Link(Link::CertificateChanged {
        url: "https://127.0.0.1:8443".into(),
        expected: "AA".into(),
        found: "BB".into(),
    }));
    f.app.pump_network();
    assert_eq!(f.app.connect.message_text(), None);
}

/// Dessin réel (sans fenêtre) de la barre du haut, des bandeaux et de la question de fermeture
/// avec des brouillons en attente : ne panique pas, et le bouton de retour est bien là.
#[test]
fn the_draft_widgets_draw_without_a_window() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.rules.add_webhook_rule("");
    f.app.plan.edit_name("Brouillon");
    let CloseDecision::Ask(_) = f.app.on_close_requested() else {
        panic!("question attendue");
    };
    let ctx = egui::Context::default();
    for view in [
        View::Maison,
        View::Rules,
        View::Temperatures,
        View::Cameras,
        View::Connections,
    ] {
        f.app.view = view;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            f.app.chrome(ui);
            match view {
                View::Maison => {
                    // La Liste, puis le Plan.
                    let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
                    f.app.maison_page(ui, &layout);
                    f.app.affichage.vue = Vue::Plan;
                    f.app.maison_page(ui, &layout);
                    f.app.affichage.vue = Vue::Liste;
                }
                View::Rules => {
                    let _ = f
                        .app
                        .rules
                        .show(ui, &f.app.model.devices, &f.app.model.rule_runs);
                }
                View::Temperatures => f.app.temperatures_page(ui),
                View::Cameras => cameras::show(ui, &f.app.model, f.app.plan.plan()),
                View::Connections => f.app.connections_page(ui),
            }
            f.app.close_prompt_window(&ui.ctx().clone());
        });
        output.textures_delta.clear();
    }
    assert!(f.app.close_prompt.is_some());
}

fn identity(differs: bool) -> ImportIdentity {
    ImportIdentity {
        incoming: IdentityInfo {
            fabric_id: "0xff".into(),
            devices: 3,
        },
        current: Some(IdentityInfo {
            fabric_id: "0x1".into(),
            devices: 1,
        }),
        differs,
    }
}

/// Une sauvegarde d'une autre identité Matter prévient clairement, ne part jamais sans une
/// confirmation séparée, et n'envoie `replace_identity=1` qu'alors.
#[test]
fn a_different_identity_is_only_sent_after_a_separate_confirmation() {
    let warning = describe_identity_warning(&identity(true)).expect("avertissement");
    assert!(
        warning.contains("0xff") && warning.contains("0x1") && warning.contains("3 appareils"),
        "{warning}"
    );
    assert!(warning.contains("réappairer"), "{warning}");
    assert!(describe_identity_warning(&identity(false)).is_none());

    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let confirm = |armed: bool, server: Option<String>| DataDialog::ConfirmImport {
        path: PathBuf::from("/tmp/x.ostal"),
        summary: "résumé".into(),
        bytes: Arc::new(vec![b'{', b'}']),
        server,
        identity_warning: Some(warning.clone()),
        replace_armed: armed,
    };
    let sent = |f: &Fixture| pending_of(f, |p| matches!(p, Pending::ImportApply)).is_some();
    // Le bouton ordinaire (sans confirmation) ne fait rien partir.
    f.app.data_dialog = Some(confirm(false, f.app.server.clone()));
    f.app.confirm_import(false);
    assert!(!sent(&f));
    assert!(matches!(
        f.app.data_dialog,
        Some(DataDialog::Message { ok: false, .. })
    ));
    // Même `replace_identity` sans que la confirmation séparée ait été affichée : rien.
    f.app.data_dialog = Some(confirm(false, f.app.server.clone()));
    f.app.confirm_import(true);
    assert!(!sent(&f));
    // Après la confirmation séparée : l'import part avec replace_identity=1.
    f.app.data_dialog = Some(confirm(true, f.app.server.clone()));
    f.app.confirm_import(true);
    assert!(sent(&f));
    // Le chemin demandé : l'option n'existe que pour ce cas.
    assert_eq!(import_path(true), "/api/import?replace_identity=1");
    assert_eq!(import_path(false), "/api/import");
}

#[test]
fn temperature_page_reads_every_thermometer_by_window_and_follows_live_readings() {
    let mut f = Fixture::new();
    let thermo = Capabilities {
        temperature: true,
        ..Default::default()
    };
    let plug = Capabilities {
        power: true,
        ..Default::default()
    };
    f.connect(snapshot(
        1,
        vec![
            view(node(1, "Salon", thermo), vec![]),
            view(node(2, "Chambre", thermo), vec![]),
            view(node(3, "Prise", plug), vec![]),
        ],
    ));
    // Hors de la page : aucune lecture.
    f.app.maintain_temperatures();
    assert!(f.pending_ids().is_empty());
    f.app.show_temperatures(None);
    // Tant que la largeur du graphique est inconnue (avant la première image), pas de lecture.
    f.app.maintain_temperatures();
    assert!(f.pending_ids().is_empty());
    f.app.temp_buckets = 800;
    f.app.maintain_temperatures();
    assert_eq!(
        f.pending_ids().len(),
        2,
        "un thermomètre, une lecture ; pas la prise"
    );
    f.app.maintain_temperatures();
    assert_eq!(f.pending_ids().len(), 2, "pas de lecture en double");
    assert!(f.app.temp_series.contains_key(&1) && !f.app.temp_series.contains_key(&3));

    // Réponses : chaque lecture est rangée sous son appareil.
    let reply = |id: u64, node_id: u64, values: &[(f64, f64)]| {
        let body = serde_json::to_vec(&HistoryResponse {
            node_id,
            since: 0.0,
            until: 1000.0,
            truncated: false,
            points: values
                .iter()
                .map(|&(at, value)| HistoryPoint {
                    at,
                    metric: Metric::Temperature,
                    value,
                })
                .collect(),
        })
        .unwrap();
        Event::Reply {
            id,
            result: Ok(Response {
                status: 200,
                headers: vec![],
                body,
            }),
        }
    };
    let ids = f.pending_ids();
    let (mut id_of_1, mut id_of_2) = (0, 0);
    for id in ids {
        match f.app.pending.get(&id) {
            Some(Pending::TempHistory { node_id: 1, .. }) => id_of_1 = id,
            Some(Pending::TempHistory { node_id: 2, .. }) => id_of_2 = id,
            _ => panic!("requête inattendue"),
        }
    }
    f.send(reply(id_of_1, 1, &[(100.0, 20.0), (200.0, 21.0)]));
    f.send(reply(id_of_2, 2, &[(100.0, 18.0)]));
    f.app.pump_network();
    assert_eq!(f.app.temp_series[&1].data.len(Metric::Temperature), 2);
    assert_eq!(f.app.temp_series[&2].data.len(Metric::Temperature), 1);
    assert_eq!(f.app.temp_series[&1].window, Some(f.app.temp_window));

    // Les nouvelles mesures s'ajoutent en direct ; celles d'une autre grandeur sont ignorées.
    f.live(WireEvent::Reading {
        node_id: 1,
        metric: Metric::Temperature,
        value: 22.0,
        at: 300.0,
    });
    f.live(WireEvent::Reading {
        node_id: 1,
        metric: Metric::Humidity,
        value: 50.0,
        at: 301.0,
    });
    assert_eq!(f.app.temp_series[&1].data.len(Metric::Temperature), 3);
    assert_eq!(f.app.temp_series[&1].data.len(Metric::Humidity), 0);

    // Changer de période relit tout, à la bonne fenêtre.
    f.app.maintain_temperatures();
    assert!(f.pending_ids().is_empty());
    f.app.temp_window = ostal_client::series::TimeWindow::All;
    f.app.maintain_temperatures();
    assert_eq!(f.pending_ids().len(), 2);

    // Resynchronisation pendant une lecture en vol : la réponse tardive ne rétablit pas des
    // points périmés, et la lecture repart d'elle-même.
    let in_flight = f.pending_ids();
    assert_eq!(in_flight.len(), 2);
    for t in f.app.temp_series.values_mut() {
        t.invalidate();
    }
    for id in &in_flight {
        let node_id = match f.app.pending.get(id) {
            Some(Pending::TempHistory { node_id, .. }) => *node_id,
            _ => panic!("requête inattendue"),
        };
        f.send(reply(*id, node_id, &[(1.0, 1.0)]));
    }
    f.app.pump_network();
    assert_eq!(
        f.app.temp_series[&1].data.fetched_since, None,
        "invalidation conservée"
    );
    assert_eq!(f.app.temp_series[&1].data.len(Metric::Temperature), 3);
    f.app.maintain_temperatures();
    assert_eq!(
        f.pending_ids().len(),
        2,
        "relecture après la resynchronisation"
    );

    // Appareil retiré : sa lecture est oubliée.
    f.live(WireEvent::DeviceRemoved { node_id: 2 });
    assert!(!f.app.temp_series.contains_key(&2));
}

#[test]
fn the_temperature_chart_draws_curves_with_gaps_and_hidden_lines_without_a_window() {
    use ostal_client::series::TimeWindow;
    let ctx = egui::Context::default();
    let now = now_unix();
    let curve = |node_id: u64, points: Vec<(f64, f64)>| temperatures::Curve {
        node_id,
        label: format!("Capteur {node_id}"),
        color_index: node_id as usize,
        line: vec![ostal_client::temperatures::LineSegment {
            mean: points.clone(),
            band: vec![],
        }],
        points,
        gap_s: 1200.0,
        current: Some(20.5),
        stale: false,
    };
    let curves = vec![
        // Un trou au milieu, un point isolé à la fin ; une courbe vide ; une courbe masquée.
        curve(
            1,
            vec![
                (now - 3000.0, 20.0),
                (now - 2900.0, 20.5),
                (now - 900.0, 21.0),
                (now - 10.0, 21.5),
            ],
        ),
        curve(2, vec![]),
        curve(3, vec![(now - 100.0, 18.0), (now - 50.0, 18.5)]),
    ];
    let mut hidden = std::collections::HashSet::from([3_u64]);
    let status = temperatures::Status {
        loading: 1,
        errors: vec!["Introuvable".into()],
        truncated: true,
    };
    for window in TimeWindow::OVERVIEW {
        let mut window = window;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let outcome = temperatures::show(ui, &curves, &mut hidden, &mut window, &status, now);
            assert!(!outcome.retry);
        });
        output.textures_delta.clear();
    }
    // Sans thermomètre : un message, pas de graphique.
    let mut window = TimeWindow::Hour24;
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        temperatures::show(ui, &[], &mut hidden, &mut window, &Default::default(), now);
    });
    output.textures_delta.clear();
}

#[test]
fn the_detail_panel_opens_only_on_a_click_and_closes_with_its_device() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        temperature: true,
        ..Default::default()
    };
    f.connect(snapshot(
        1,
        vec![
            view(node(1, "Salon", caps), vec![]),
            view(node(2, "Chambre", caps), vec![]),
        ],
    ));
    assert_eq!(f.app.selected, None);
    f.live(WireEvent::DeviceUpdated {
        device: node(1, "Salon", caps),
    });
    assert_eq!(f.app.selected, None, "une mise à jour n'ouvre rien");

    // Un clic ouvre ; une édition de nom en cours est abandonnée à la fermeture.
    f.app.selected = Some(2);
    f.app.device_edit = Some(customize::DeviceEdit::from_info(
        &f.app.model.devices[&2].info,
    ));
    f.app.confirm_clear = Some(2);
    f.app.close_detail();
    assert_eq!(f.app.selected, None);
    assert!(f.app.device_edit.is_none());
    assert!(f.app.confirm_clear.is_none());

    // L'appareil ouvert disparaît : le panneau se ferme, sans en ouvrir un autre.
    f.app.selected = Some(2);
    f.live(WireEvent::DeviceRemoved { node_id: 2 });
    assert_eq!(f.app.selected, None);
    assert_eq!(f.app.selected_device(), None);

    // Resynchronisation avec un appareil qui n'existe plus : fermé aussi.
    f.app.selected = Some(1);
    f.send(Event::Snapshot(Box::new(snapshot(9, vec![]))));
    f.app.pump_network();
    assert_eq!(f.app.selected, None);
}

#[test]
fn a_lost_connection_closes_the_detail_and_the_add_window() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        temperature: true,
        ..Default::default()
    };
    f.connect(snapshot(1, vec![view(node(1, "Salon", caps), vec![])]));
    f.app.selected = Some(1);
    f.app.add_open = true;
    // Une simple resynchronisation ne ferme pas la fenêtre.
    f.send(Event::Link(Link::Resyncing));
    f.app.pump_network();
    assert!(f.app.add_open);
    f.send(Event::Link(Link::Connecting));
    f.app.pump_network();
    assert!(!f.app.add_open);
    assert_eq!(
        f.app.selected, None,
        "pas de panneau fantôme à la reconnexion"
    );
}

#[test]
fn entering_the_plan_edit_mode_closes_the_detail() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        temperature: true,
        ..Default::default()
    };
    f.connect(snapshot(1, vec![view(node(1, "Salon", caps), vec![])]));
    f.app.show_plan();
    f.app.selected = Some(1);
    f.app.device_edit = Some(customize::DeviceEdit::from_info(
        &f.app.model.devices[&1].info,
    ));
    f.app.confirm_clear = Some(1);
    // Rien ne change tant que le mode Modifier n'est pas entré.
    f.app.sync_edit_mode(false);
    assert_eq!(f.app.selected, Some(1));
    f.app.plan.start_editing();
    f.app.sync_edit_mode(false);
    assert_eq!(f.app.selected, None);
    assert!(f.app.device_edit.is_none() && f.app.confirm_clear.is_none());
    // Déjà en mode Modifier : une sélection de la palette n'est pas fermée à chaque image.
    f.app.selected = Some(1);
    f.app.sync_edit_mode(true);
    assert_eq!(f.app.selected, Some(1));
}

/// Une lumière allumée, et un volet, comme le serveur les décrit.
fn lamp_and_shutter_fixture() -> Fixture {
    let mut f = Fixture::new();
    let lamp = Capabilities {
        on_off: true,
        ..Default::default()
    };
    let mut lamp_node = node(1, "Lampe du salon", lamp);
    lamp_node.device_types = vec!["Lampe".into()];
    let shutter = Capabilities {
        cover: true,
        cover_position: true,
        ..Default::default()
    };
    f.connect(snapshot(
        1,
        vec![
            view(lamp_node, vec![reading(Metric::OnOff, 1.0, 90.0)]),
            view(
                node(2, "Volet", shutter),
                vec![reading(Metric::Position, 100.0, 90.0)],
            ),
        ],
    ));
    f
}

#[test]
fn clicking_a_light_tile_toggles_it_at_once_and_a_refusal_puts_the_display_back() {
    let mut f = lamp_and_shutter_fixture();
    // Le clic bascule : allumée, donc la commande éteint, et l'état attendu est montré aussitôt.
    f.app.apply_tiles(devices::Outcome {
        toggle: Some(1),
        ..Default::default()
    });
    let id = pending_of(&f, |p| matches!(p, Pending::Command { node: Some(1), .. }))
        .expect("la commande est partie");
    let shown = devices::tile_of(&f.app.model.devices[&1], f.app.expect.get(&1));
    assert_eq!(shown.value.as_deref(), Some("Éteinte"), "retour immédiat");
    // Le serveur refuse : l'attente cesse, le message passe par le mécanisme habituel.
    f.send(Event::Reply {
        id,
        result: Err(NetError::Api {
            status: 502,
            code: Some(ErrorCode::DeviceUnreachable),
            detail: None,
            retry_after_s: None,
        }),
    });
    f.app.pump_network();
    assert!(!f.app.expect.contains_key(&1));
    let shown = devices::tile_of(&f.app.model.devices[&1], f.app.expect.get(&1));
    assert_eq!(
        shown.value.as_deref(),
        Some("Allumée"),
        "l'affichage revient"
    );
    let banner = f.app.error_banner.as_ref().expect("erreur affichée");
    assert!(banner.1.contains("Commande de l'appareil"), "{}", banner.1);
}

#[test]
fn clicking_a_shutter_tile_opens_or_closes_it_and_shows_the_movement() {
    let mut f = lamp_and_shutter_fixture();
    let tile = devices::tile_of(&f.app.model.devices[&2], None);
    // Ouvert : le clic ferme.
    assert_eq!(tile.action, devices::TileAction::Cover(CoverCommand::Close));
    f.app.apply_tiles(devices::Outcome {
        cover: Some((2, CoverCommand::Close)),
        ..Default::default()
    });
    assert!(pending_of(&f, |p| matches!(p, Pending::Command { node: Some(2), .. })).is_some());
    let shown = devices::tile_of(&f.app.model.devices[&2], f.app.expect.get(&2));
    assert_eq!(shown.value.as_deref(), Some("Ouvert ▼"));
}

#[test]
fn a_tile_detail_request_opens_the_window_and_the_usual_rules_close_it() {
    let mut f = lamp_and_shutter_fixture();
    f.app.view = View::Maison;
    f.app.apply_tiles(devices::Outcome {
        detail: Some(1),
        ..Default::default()
    });
    assert_eq!(f.app.selected_device(), Some(1));
    // L'appareil disparaît : la fenêtre se ferme.
    f.live(WireEvent::DeviceRemoved { node_id: 1 });
    assert_eq!(f.app.selected_device(), None);
    // La déconnexion aussi.
    f.app.selected = Some(2);
    disconnect(&mut f);
    assert_eq!(f.app.selected, None);
}

/// Une image de `width` px de large : la Liste, la fiche à droite (ou en feuille si étroit).
fn detail_frame(f: &mut Fixture, ctx: &egui::Context, width: f32, events: Vec<egui::Event>) {
    let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 700.0),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        f.app.detail_panel(ui, &layout);
        egui::CentralPanel::default().show(ui, |ui| f.app.maison_page(ui, &layout));
        f.app.detail_sheet(ui, &layout);
    });
    out.textures_delta.clear();
}

fn escape_event() -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: Some(egui::Key::Escape),
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

#[test]
fn the_detail_panel_opens_changes_and_closes_beside_the_grid() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    // Fermé : rien ne s'ouvre tout seul.
    detail_frame(&mut f, &ctx, 1200.0, vec![]);
    assert_eq!(f.app.selected, None);
    // Un clic sur une tuile ouvre le panneau sur cet appareil, puis le change.
    f.app.apply_tiles(devices::Outcome {
        detail: Some(1),
        ..Default::default()
    });
    detail_frame(&mut f, &ctx, 1200.0, vec![]);
    assert_eq!(f.app.selected, Some(1));
    f.app.apply_tiles(devices::Outcome {
        detail: Some(2),
        ..Default::default()
    });
    detail_frame(&mut f, &ctx, 1200.0, vec![]);
    assert_eq!(f.app.selected, Some(2), "le panneau suit la tuile cliquée");
    // Échap le ferme.
    detail_frame(&mut f, &ctx, 1200.0, vec![escape_event()]);
    assert_eq!(f.app.selected, None);
}

#[test]
fn the_detail_panel_closes_when_its_device_disappears() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    f.app.selected = Some(2);
    detail_frame(&mut f, &ctx, 1200.0, vec![]);
    f.live(WireEvent::DeviceRemoved { node_id: 2 });
    detail_frame(&mut f, &ctx, 1200.0, vec![]);
    assert_eq!(f.app.selected, None);
}

#[test]
fn a_narrow_window_shows_the_detail_in_a_sheet() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    f.app.selected = Some(1);
    let narrow = theme::tokens().size.detail_narrow - 100.0;
    let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
    let input = |w: f32| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w, 700.0),
        )),
        ..Default::default()
    };
    let mut drawn = false;
    let mut out = ctx.run_ui(input(narrow), |ui| {
        drawn = f.app.detail_sheet(ui, &layout);
    });
    out.textures_delta.clear();
    assert!(drawn, "étroit : la fiche s'ouvre en feuille");
    let mut drawn = true;
    let mut out = ctx.run_ui(input(1200.0), |ui| {
        drawn = f.app.detail_sheet(ui, &layout);
    });
    out.textures_delta.clear();
    assert!(!drawn, "large : pas de feuille, la fiche est à côté");
    // Étroit aussi, Échap ferme.
    detail_frame(&mut f, &ctx, narrow, vec![escape_event()]);
    assert_eq!(f.app.selected, None);
}

/// Le panneau de détail se dessine, pour chaque sorte d'appareil : une
/// lumière sans courbe, un volet, un capteur.
#[test]
fn the_detail_panel_draws_for_every_kind_of_device() {
    let mut f = lamp_and_shutter_fixture();
    let sensor = Capabilities {
        temperature: true,
        battery: true,
        ..Default::default()
    };
    f.live(WireEvent::DeviceUpdated {
        device: node(3, "Salon", sensor),
    });
    let ctx = egui::Context::default();
    let width = 1200.0;
    let min = theme::tokens().size.detail_panel_min;
    for id in [1, 2, 3] {
        f.app.select(id);
        let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 700.0),
            )),
            ..Default::default()
        };
        let mut central = f32::MAX;
        // Deux images : la largeur du panneau est mesurée une fois celui-ci en place.
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                f.app.detail_panel(ui, &layout);
                egui::CentralPanel::default().show(ui, |ui| central = ui.available_width());
            });
            out.textures_delta.clear();
        }
        assert_eq!(f.app.selected, Some(id), "le panneau reste ouvert");
        assert!(
            central <= width - min,
            "le panneau est dessiné à droite : il reste {central} px au centre"
        );
    }
    // Fermé : le centre reprend toute la largeur.
    f.app.close_detail();
    let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
    let mut central = 0.0;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 700.0),
            )),
            ..Default::default()
        },
        |ui| {
            f.app.detail_panel(ui, &layout);
            egui::CentralPanel::default().show(ui, |ui| central = ui.available_width());
        },
    );
    out.textures_delta.clear();
    assert!(central > width - min, "sans panneau, le centre est entier");
}

/// Changer d'appareil ne laisse ni confirmation ni nom en cours sur le suivant.
#[test]
fn selecting_another_device_resets_confirmations_and_the_name_draft() {
    let mut f = lamp_and_shutter_fixture();
    f.app.select(1);
    f.app.confirm_clear = Some(1);
    f.app.confirm_forget = Some(1);
    f.app.select(2);
    f.app.select(1);
    assert!(f.app.confirm_clear.is_none() && f.app.confirm_forget.is_none());

    f.app.device_edit = Some(customize::DeviceEdit::from_info(
        &f.app.model.devices[&1].info,
    ));
    f.app.export_message = Some((true, "ok".into()));
    // Rouvrir le même appareil ne perd rien.
    f.app.select(1);
    assert!(f.app.device_edit.is_some() && f.app.export_message.is_some());
    // Les trois chemins qui changent la sélection passent par `select`.
    f.app.apply_tiles(devices::Outcome {
        detail: Some(2),
        ..Default::default()
    });
    assert_eq!(f.app.selected, Some(2));
    assert!(f.app.device_edit.is_none() && f.app.export_message.is_none());
    f.app.select(1);
    f.app.device_edit = Some(customize::DeviceEdit::from_info(
        &f.app.model.devices[&1].info,
    ));
    f.app.select(2);
    f.app.select(1);
    assert!(f.app.device_edit.is_none(), "le brouillon du nom a disparu");
}

#[test]
fn escape_leaves_the_panel_open_while_a_menu_or_a_window_is_open() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    let wide = 1200.0;
    f.app.select(1);
    // Un menu ouvert garde Échap.
    egui::Popup::open_id(&ctx, egui::Id::unique("un_menu"));
    detail_frame(&mut f, &ctx, wide, vec![escape_event()]);
    assert_eq!(f.app.selected, Some(1), "menu ouvert : le panneau reste");
    egui::Popup::close_all(&ctx);
    // Une fenêtre au premier plan aussi.
    f.app.add_open = true;
    detail_frame(&mut f, &ctx, wide, vec![escape_event()]);
    assert_eq!(f.app.selected, Some(1), "fenêtre Ajouter ouverte");
    f.app.add_open = false;
    f.app.close_prompt = Some("x".into());
    detail_frame(&mut f, &ctx, wide, vec![escape_event()]);
    assert_eq!(f.app.selected, Some(1), "invite de fermeture ouverte");
    f.app.close_prompt = None;
    // Plus rien d'ouvert : Échap ferme.
    detail_frame(&mut f, &ctx, wide, vec![escape_event()]);
    assert_eq!(f.app.selected, None);
}

#[test]
fn forgetting_a_device_asks_for_confirmation() {
    let mut f = lamp_and_shutter_fixture();
    f.app.select(1);
    f.app.confirm_forget = Some(1);
    // Échap annule la confirmation sans fermer le panneau.
    let ctx = egui::Context::default();
    detail_frame(&mut f, &ctx, 1200.0, vec![escape_event()]);
    assert_eq!(f.app.selected, Some(1));
    assert!(f.app.confirm_forget.is_none());
    // Fermer le panneau l'efface aussi.
    f.app.confirm_forget = Some(1);
    f.app.close_detail();
    assert!(f.app.confirm_forget.is_none());
}

#[test]
fn an_old_refusal_does_not_clear_the_wait_of_a_newer_command() {
    let mut f = lamp_and_shutter_fixture();
    // Première commande : éteindre. Seconde, aussitôt : rallumer. L'attente est celle de la seconde.
    f.app.set_on(1, false);
    let first = pending_of(&f, |p| matches!(p, Pending::Command { node: Some(1), .. })).unwrap();
    f.app.set_on(1, true);
    let second = f
        .app
        .pending
        .iter()
        .find(|(id, p)| **id != first && matches!(p, Pending::Command { node: Some(1), .. }))
        .map(|(id, _)| *id)
        .unwrap();
    assert_eq!(f.app.expect[&1].request, Some(second));
    let refused = |id| Event::Reply {
        id,
        result: Err(NetError::Api {
            status: 502,
            code: Some(ErrorCode::DeviceUnreachable),
            detail: None,
            retry_after_s: None,
        }),
    };
    // Le vieux refus arrive : l'attente de la seconde commande reste.
    f.send(refused(first));
    f.app.pump_network();
    assert_eq!(f.app.expect[&1].on, Some(true));
    // Le refus de la seconde l'efface.
    f.send(refused(second));
    f.app.pump_network();
    assert!(!f.app.expect.contains_key(&1));
    // Un accord marque l'attente comme acceptée (un clic de plus n'est plus ignoré après le délai).
    f.app.set_on(1, false);
    let third = f
        .app
        .pending
        .iter()
        .find(|(_, p)| matches!(p, Pending::Command { node: Some(1), .. }))
        .map(|(id, _)| *id)
        .unwrap();
    assert!(!f.app.expect[&1].acked);
    f.send(Event::Reply {
        id: third,
        result: Ok(Response {
            status: 202,
            headers: vec![],
            body: vec![],
        }),
    });
    f.app.pump_network();
    assert!(f.app.expect[&1].acked);
}

#[test]
fn the_waits_are_purged_when_done_or_stale() {
    let mut f = lamp_and_shutter_fixture();
    f.app.set_on(1, false);
    let now = Instant::now();
    // En cours : gardée.
    f.app.purge_expect(now);
    assert!(f.app.expect.contains_key(&1));
    // Périmée : retirée.
    f.app
        .purge_expect(now + devices::EXPECT_TTL + Duration::from_millis(1));
    assert!(f.app.expect.is_empty());
    // Réalisée (l'appareil a l'état demandé) : retirée.
    f.app.set_on(1, true);
    f.app.purge_expect(Instant::now());
    assert!(f.app.expect.is_empty(), "la lampe est déjà allumée");
}

fn escape_frame(f: &mut Fixture, ctx: &egui::Context) {
    detail_frame(f, ctx, 1200.0, vec![escape_event()]);
}

#[test]
fn escape_cancels_the_name_edit_without_closing_the_panel_then_closes_it() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    f.app.selected = Some(1);
    f.app.device_edit = Some(customize::DeviceEdit::from_info(
        &f.app.model.devices[&1].info,
    ));
    escape_frame(&mut f, &ctx);
    assert!(f.app.device_edit.is_none(), "l'édition est annulée");
    assert_eq!(f.app.selected, Some(1), "le panneau reste ouvert");
    // Sans édition en cours, Échap ferme le panneau.
    escape_frame(&mut f, &ctx);
    assert_eq!(f.app.selected, None);
}

#[test]
fn the_server_address_hides_the_scheme_and_the_fingerprint() {
    assert_eq!(
        server_address("https://mac-exemple.tailnet-exemple.ts.net:8443#AA:BB"),
        "mac-exemple.tailnet-exemple.ts.net:8443"
    );
    assert_eq!(
        server_address("https://127.0.0.1:8443/#AA"),
        "127.0.0.1:8443"
    );
}

/// La barre du haut ne montre plus l'adresse : l'infobulle de la pastille la donne, avec la
/// version et, à distance, l'adresse réellement utilisée.
#[test]
fn the_connection_dot_tells_the_address_and_version_on_hover() {
    let local = super::shell::connection_tooltip("mac.local:8443", "2.1.0", None);
    assert_eq!(
        local,
        "Connecté à mac.local:8443\nServeur 2.1.0\nClic : copier l'adresse ou changer de serveur"
    );
    let remote = super::shell::connection_tooltip(
        "mac.local:8443",
        "2.1.0",
        Some("mac.exemple.ts.net:8443"),
    );
    assert!(remote.contains("Connecté à distance à mac.local:8443"));
    assert!(remote.contains("Adresse utilisée : mac.exemple.ts.net:8443"));
}

/// La présence tient sur une ligne : le détail (absents, box muette) passe dans l'infobulle.
#[test]
fn the_presence_details_go_to_the_tooltip() {
    let summary = protocol::presence::Summary {
        lead: "Personne n'est à la maison".into(),
        away: "Anna et Hamdi ne sont pas là".into(),
        auto: true,
        stale: true,
    };
    let tip = super::shell::presence_tooltip(&summary);
    assert!(tip.starts_with("Personne n'est à la maison\nAnna et Hamdi ne sont pas là"));
    assert!(tip.contains("La box ne répond pas"));
}

/// Ticket n° 8 : le mode vient du serveur (état complet puis `mode_changed`), s'écrit au journal,
/// et le sélecteur demande le changement au serveur sans l'afficher avant sa confirmation.
#[test]
fn the_home_mode_follows_the_server_and_changes_are_requested_not_assumed() {
    use protocol::mode::HomeMode;
    let mut f = Fixture::new();
    let mut snap = snapshot(1, vec![]);
    snap.mode = Some(HomeMode::Absent);
    f.connect(snap);
    assert_eq!(f.app.model.mode, HomeMode::Absent);
    // Un ancien serveur ne dit pas d'où vient le changement.
    f.live(WireEvent::ModeChanged {
        mode: HomeMode::Present,
        source: None,
    });
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.ends_with("Mode : Présent")));
    // Le journal dit d'où il vient : raccourci, automatisation (avec son nom)…
    f.live(WireEvent::ModeChanged {
        mode: HomeMode::Absent,
        source: Some(protocol::mode::ModeSource::Shortcut),
    });
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.ends_with("Mode : Absent (raccourci iPhone)")));
    f.live(WireEvent::ModeChanged {
        mode: HomeMode::Nuit,
        source: Some(protocol::mode::ModeSource::Rule {
            name: "Nuit à 23 h".into(),
        }),
    });
    assert_eq!(f.app.model.mode, HomeMode::Nuit);
    assert!(f
        .app
        .log
        .back()
        .is_some_and(|l| l.ends_with("Mode : Nuit (automatisme « Nuit à 23 h »)")));

    f.app.set_mode(HomeMode::Vacances);
    let sent = pending_of(
        &f,
        |p| matches!(p, Pending::Command { what, .. } if *what == "Changement de mode"),
    );
    assert!(sent.is_some(), "la demande part");
    assert_eq!(
        f.app.model.mode,
        HomeMode::Nuit,
        "rien n'est affiché avant la confirmation du serveur"
    );
    // Un refus du serveur est montré, le mode affiché ne bouge pas.
    f.send(err_reply(
        sent.unwrap(),
        api_error(401, ErrorCode::Unauthorized),
    ));
    f.app.pump_network();
    assert_eq!(f.app.model.mode, HomeMode::Nuit);
}

/// La barre du haut montre le mode (un seul sélecteur, visible depuis toutes les vues) ; grisé sans
/// liaison, absent d'un serveur sans modes.
#[test]
fn the_top_bar_shows_the_mode_only_when_connected() {
    use protocol::mode::HomeMode;
    let mut f = Fixture::new();
    let ctx = egui::Context::default();
    let texts = |f: &mut Fixture| {
        let mut out = String::new();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| f.app.chrome(ui));
        for clipped in &output.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                out.push_str(t.galley.text());
                out.push('\n');
            }
        }
        output.drop_without_applying_deltas();
        out
    };
    // Sans liaison, la pastille est là mais grisée (maquette Bureau-Deconnecte).
    assert!(texts(&mut f).contains("Mode : Présent"));
    let mut snap = snapshot(1, vec![]);
    snap.mode = Some(HomeMode::Vacances);
    f.connect(snap);
    assert!(texts(&mut f).contains("Mode : Vacances"));
    // Un serveur sans modes (état complet sans `mode`) : pas de sélecteur.
    let mut old = snapshot(2, vec![]);
    old.mode = None;
    f.connect(old);
    assert!(!f.app.model.has_mode);
    assert!(!texts(&mut f).contains("Mode :"));
}

/// La phrase d'état : « La maison va bien. », puis « Une chose à regarder » avec l'appareil
/// injoignable et l'heure, puis « Plus de connexion à la maison » quand la liaison est perdue.
#[test]
fn the_status_phrase_follows_the_devices_and_the_link() {
    let mut f = Fixture::new();
    let lamp = node(
        7,
        "Lampe d'Adam",
        Capabilities {
            on_off: true,
            ..Default::default()
        },
    );
    f.connect(snapshot(1, vec![view(lamp, vec![])]));
    let fine = f.app.status_phrase();
    assert_eq!(fine.tone, shell::Tone::Fine);
    assert_eq!(fine.lead, "La maison va bien.");
    assert_eq!(fine.target, None);

    f.live(WireEvent::Status {
        node_id: 7,
        status: WireStatus::Unreachable {
            code: ErrorCode::DeviceUnreachable,
            detail: None,
            retry_in_s: 0,
        },
    });
    let watch = f.app.status_phrase();
    assert_eq!(watch.tone, shell::Tone::Watch);
    assert_eq!(watch.lead, "Une chose à regarder :");
    assert!(
        watch
            .detail
            .starts_with("« Lampe d'Adam » ne répond plus depuis "),
        "{}",
        watch.detail
    );
    assert_eq!(watch.target, Some(shell::Target::Device(7)));

    f.send(Event::Link(Link::Reconnecting {
        attempt: 1,
        retry_in_s: 8,
        reason: "refusée".into(),
    }));
    f.app.pump_network();
    let lost = f.app.status_phrase();
    assert_eq!(lost.tone, shell::Tone::Lost);
    assert_eq!(lost.lead, "Plus de connexion à la maison");
}

/// Tous les appareils injoignables en même temps : la phrase d'état nomme le réseau du Mac, pas
/// l'alimentation. Avec un seul appareil injoignable sur trois, la liste des noms reste.
#[test]
fn the_status_phrase_names_the_network_when_everything_drops_together() {
    let mut f = Fixture::new();
    let caps = Capabilities {
        on_off: true,
        ..Default::default()
    };
    let lamps: Vec<DeviceView> = (1..=3)
        .map(|i| view(node(i, &format!("Lampe {i}"), caps), vec![]))
        .collect();
    f.connect(snapshot(1, lamps));
    let down = |node_id| WireEvent::Status {
        node_id,
        status: WireStatus::Unreachable {
            code: ErrorCode::DeviceUnreachable,
            detail: Some("ne répond pas".into()),
            retry_in_s: 0,
        },
    };
    f.live(down(1));
    assert!(f
        .app
        .status_phrase()
        .detail
        .starts_with("« Lampe 1 » ne répond plus"));
    f.live(down(2));
    f.live(down(3));
    let together = f.app.status_phrase();
    assert_eq!(together.lead, "Une chose à regarder :");
    assert!(
        together
            .detail
            .starts_with("Tous les appareils ont décroché en même temps"),
        "{}",
        together.detail
    );
    assert!(together.detail.contains("Wi-Fi du Mac"));
}

/// Jamais joint : la carte ne parle pas de « liaison perdue » mais d'une adresse sans réponse.
#[test]
fn a_never_reached_server_has_its_own_lost_text() {
    assert_eq!(
        shell::lost_reason_text(true, "127.0.0.1:9"),
        "Aucun serveur n'a répondu à 127.0.0.1:9."
    );
    assert_eq!(
        shell::lost_reason_text(false, "127.0.0.1:9"),
        "Liaison perdue : le serveur ne répond plus."
    );
    let f = Fixture::new();
    assert!(!f.app.ever_connected);
}

/// Les toasts : 5 au plus, chacun gardé 20 s.
#[test]
fn toasts_are_capped_at_five_and_live_twenty_seconds() {
    let mut f = Fixture::new();
    for i in 0..8 {
        f.app.toast("Titre", format!("n°{i}"));
    }
    assert_eq!(f.app.toasts.len(), 5);
    assert_eq!(f.app.toasts[0].message, "n°3");
    assert_eq!(TOAST_LIFETIME, Duration::from_secs(20));
}

/// Une erreur de commande reste affichée (plus de limite de 20 s), porte la commande à renvoyer,
/// et « Réessayer » la renvoie ; une erreur qui ne vient pas d'une commande n'a pas de relance.
#[test]
fn a_command_error_stays_and_can_be_retried() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.retry_device(42);
    let id = f.pending_ids()[0];
    f.send(Event::Reply {
        id,
        result: Err(NetError::Timeout),
    });
    f.app.pump_network();
    let (_, text) = f.app.error_banner.clone().expect("erreur affichée");
    assert!(text.contains("Reconnexion de l'appareil"));
    // Aucune expiration : même très « vieille », l'erreur est encore là jusqu'au ✕.
    assert!(f.app.error_banner.is_some());
    let (what, request) = f.app.error_retry.clone().expect("commande gardée");
    assert_eq!(what, "Reconnexion de l'appareil");
    assert_eq!(request.path, "/api/devices/42/retry");
    f.app.retry_last_command();
    assert!(f.app.error_banner.is_none(), "la relance ferme le bandeau");
    assert!(
        f.app
            .pending
            .values()
            .any(|p| matches!(p, Pending::Command { .. })),
        "la commande est repartie"
    );
    f.app.show_error("Le plan n'a pas été enregistré".into());
    assert!(f.app.error_retry.is_none());
}

/// Les onglets, comme l'app web : Maison · Températures · Caméras (le Plan est dans Maison, les
/// Automatisations dans le menu Présentation).
#[test]
fn the_tabs_follow_the_web_app() {
    let titles: Vec<_> = View::ALL.iter().map(|v| v.title()).collect();
    assert_eq!(titles, ["Maison", "Températures", "Caméras"]);
    assert_eq!(View::Rules.title(), "Automatismes");
}

/// ⌘1 Maison, ⌘2 Maison › Plan (puis bascule Liste · Plan), ⌘3 Températures, ⌘4 Caméras,
/// ⌥⌘A Automatisations ; Liste ou Plan est retenu sur ce Mac.
#[test]
fn shortcuts_follow_the_presentation_menu_and_the_view_is_kept() {
    use native_menu::Place;
    let mut f = lamp_and_shutter_fixture();
    f.app.go(Place::Temperatures);
    assert_eq!(f.app.view, View::Temperatures);
    f.app.go(Place::Plan);
    assert!(f.app.on_plan(), "⌘2 depuis un autre onglet : Maison › Plan");
    f.app.go(Place::Plan);
    assert_eq!(
        (f.app.view, f.app.affichage.vue),
        (View::Maison, Vue::Liste),
        "⌘2 sur Maison : bascule"
    );
    f.app.go(Place::Cameras);
    assert_eq!(f.app.view, View::Cameras);
    f.app.go(Place::Rules);
    assert_eq!(f.app.view, View::Rules);
    f.app.go(Place::Maison);
    assert_eq!(f.app.view, View::Maison);
    // Le choix est écrit sur ce Mac (fichier à côté du fichier de connexion, dossier temporaire).
    f.app.set_maison_vue(Vue::Plan);
    assert_eq!(f.app.backend.load_affichage().vue, Vue::Plan);
    // Sans liaison : rien ne bouge.
    disconnect(&mut f);
    f.app.go(Place::Temperatures);
    assert_eq!(f.app.view, View::Maison);
}

/// Menu Affichage : grouper par étage et Mon ordre changent la Liste et sont retenus sur ce Mac.
#[test]
fn the_list_is_drawn_grouped_and_sorted_and_settings_are_kept() {
    let mut f = lamp_and_shutter_fixture();
    let ctx = egui::Context::default();
    f.app.set_affichage(|a| {
        a.grouper = true;
        a.tri = Tri::Nom;
    });
    detail_frame(&mut f, &ctx, 1280.0, vec![]);
    detail_frame(&mut f, &ctx, 700.0, vec![]);
    let kept = f.app.backend.load_affichage();
    assert!(kept.grouper);
    assert_eq!(kept.tri, Tri::Nom);
    // Le mode Modifier mon ordre se dessine, et « Terminé » n'est pas cliqué tout seul.
    f.app.room_edit = Some(maison::RoomEdit::default());
    detail_frame(&mut f, &ctx, 1280.0, vec![]);
    assert!(f.app.room_edit.is_some());
}

/// Après « Changer de serveur », l'écran de connexion propose de revenir au serveur quitté ;
/// une session expirée ou un premier démarrage ne le proposent pas.
#[test]
fn changing_server_offers_to_go_back_to_it() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.connect.arm_resume();
    f.send(Event::Link(Link::LoggedOut {
        url: Some("https://127.0.0.1:8443".into()),
        pinned: true,
        reason: None,
    }));
    f.app.pump_network();
    assert!(f.app.connect.can_resume());

    // Un autre retour à l'écran de connexion (session expirée) : plus rien à reprendre.
    f.send(Event::Link(Link::LoggedOut {
        url: Some("https://127.0.0.1:8443".into()),
        pinned: true,
        reason: Some("Votre session a expiré.".into()),
    }));
    f.app.pump_network();
    assert!(!f.app.connect.can_resume());
}

/// Les écrans des visages se dessinent sans panique, avec ou sans données, et le nom des événements
/// vient de la réponse du serveur.
#[test]
fn the_faces_screens_draw_and_name_the_events() {
    use ostal_client::net::faces::State;
    use protocol::wire::{
        DetectedClass, DetectionEventView, FaceContactView, FaceGroupView, FaceGroupsResponse,
        FaceMatch, FacePersonView, FacesStatusView,
    };
    let marie_person = || FacePersonView {
        person: "c-0123456789abcdef".into(),
        display_name: "Marie".into(),
        count: 2,
        thumbs: vec!["0123456789abcdef".into()],
        contact: true,
    };
    let person = |id: &str, name: &str, count: usize| FacePersonView {
        person: id.into(),
        display_name: name.into(),
        count,
        thumbs: vec!["0123456789abcdef".into()],
        contact: false,
    };
    let group = |id: &str, ignored: bool| FaceGroupView {
        id: id.into(),
        count: 4,
        ignored,
        first_seen: 1.0,
        last_seen: 2.0,
        thumbs: vec!["fedcba9876543210".into()],
        cameras: vec!["7".into()],
    };
    let state = State {
        status: Some(FacesStatusView {
            enabled: true,
            available: true,
            engine: "YuNet + SFace, CPU".into(),
            my_consent: true,
            my_signatures: 3,
            ..FacesStatusView::default()
        }),
        groups: Some(FaceGroupsResponse {
            groups: vec![group("g1", false), group("g2", false), group("g3", true)],
            people: vec![person("u1", "Hamdi", 9), marie_person()],
            consenting: vec![person("u1", "Hamdi", 9), marie_person()],
            without_consent: vec![person("u3", "Léa", 0)],
            disabled: vec![FacePersonView {
                person: "u9".into(),
                display_name: "Léo".into(),
                count: 3,
                thumbs: Vec::new(),
                contact: false,
            }],
            contacts: vec![FaceContactView {
                person: "c-0123456789abcdef".into(),
                display_name: "Marie".into(),
                agreed_by: "Hamdi".into(),
                agreed_at: 1.0,
                child: true,
                counts_as_house: false,
                count: 2,
                thumbs: vec!["0123456789abcdef".into()],
            }],
        }),
        loaded: true,
        ..State::default()
    };
    let mut view = faces::FacesView::with_state(state);
    assert_eq!(view.names().get("u1").map(String::as_str), Some("Hamdi"));
    assert!(view.available());
    let event = DetectionEventView {
        id: "1-7".into(),
        camera_id: 7,
        camera_name: "Entrée".into(),
        classes: vec![DetectedClass::Personne],
        score: 0.9,
        start: 0.0,
        end: 1.0,
        has_clip: false,
        clip_s: 0.0,
        in_progress: false,
        description: None,
        niveau: None,
        faces: vec![
            FaceMatch {
                person: Some("u1".into()),
                score: 0.7,
                outside: false,
            },
            FaceMatch {
                person: None,
                score: 0.1,
                outside: false,
            },
        ],
    };
    assert_eq!(
        ostal_client::faces::event_title(&event, &view.names()).as_deref(),
        Some("Personnes · Hamdi, Inconnu")
    );
    let ctx = egui::Context::default();
    view.open = true;
    for _ in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            view.page(ui, 100.0, 0, &|id| {
                (id == "7").then(|| "Entrée".to_string())
            });
            view.event_faces(ui, &event);
            view.account_card(ui);
        });
        output.textures_delta.clear();
    }
    // Le formulaire d'un contact sans compte se dessine, ouvert puis fermé par « Déconnexion ».
    view.open_contact_form();
    assert!(view.contact_form_open());
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        view.page(ui, 100.0, 0, &|_| None);
    });
    output.textures_delta.clear();
    assert!(
        view.names().contains_key("c-0123456789abcdef"),
        "le nom du contact vient de la réponse du serveur"
    );
    assert!(view
        .people()
        .iter()
        .any(|(id, name)| id == "c-0123456789abcdef" && name == "Marie"));
    // Un serveur sans visages : rien n'est montré, aucun bouton.
    let missing = faces::FacesView::with_state(State {
        loaded: true,
        missing: true,
        ..State::default()
    });
    assert!(!missing.available());
    // Déconnexion : tout est oublié.
    view.clear();
    assert!(!view.open && view.names().is_empty() && !view.contact_form_open());
}

// ---------------------------------------------------------------------------
// Fenêtres au clavier, « Voir l'appareil », vignettes de caméra
// ---------------------------------------------------------------------------

use super::headless::{click_at, key, Screen};

fn pairs(f: &Fixture) -> usize {
    f.app
        .pending
        .values()
        .filter(|p| matches!(p, Pending::Pair))
        .count()
}

fn add_frame(f: &mut Fixture, view: &mut Screen, events: Vec<egui::Event>) {
    view.frame(events, |ui| f.app.add_window(&ui.ctx().clone()));
}

#[test]
fn escape_closes_the_add_window_and_enter_pairs_exactly_once() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let mut view = Screen::new();
    f.app.add_open = true;
    add_frame(&mut f, &mut view, vec![]);
    add_frame(&mut f, &mut view, vec![key(egui::Key::Escape)]);
    assert!(!f.app.add_open, "Échap ferme");

    // Entrée depuis le champ : un seul appairage.
    f.app.add_open = true;
    add_frame(&mut f, &mut view, vec![]);
    let field = view.fields()[0];
    let focus = view.action(egui::accesskit::Action::Focus, field);
    add_frame(&mut f, &mut view, vec![focus]);
    add_frame(
        &mut f,
        &mut view,
        vec![egui::Event::Text("12345678901".into())],
    );
    add_frame(&mut f, &mut view, vec![key(egui::Key::Enter)]);
    assert_eq!(pairs(&f), 1);
    add_frame(&mut f, &mut view, vec![key(egui::Key::Enter)]);
    assert_eq!(pairs(&f), 1, "pas de second pendant le premier");

    // Entrée sans rien de sélectionné : l'action principale de la fenêtre.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let mut view = Screen::new();
    f.app.add_open = true;
    f.app.code = "12345678901".into();
    add_frame(&mut f, &mut view, vec![]);
    add_frame(&mut f, &mut view, vec![key(egui::Key::Enter)]);
    assert_eq!(pairs(&f), 1);
}

#[test]
fn enter_never_validates_a_destructive_dialog_even_on_the_focused_button() {
    for (identity_warning, enter) in [None, Some("AUTRE identité".to_string())]
        .into_iter()
        .flat_map(|w| enters().map(|enter| (w.clone(), enter)))
    {
        let label = if identity_warning.is_some() {
            "Oui, remplacer l'identité et importer"
        } else {
            "Importer"
        };
        let mut f = Fixture::new();
        f.connect(snapshot(1, vec![]));
        f.app.data_dialog = Some(DataDialog::ConfirmImport {
            path: PathBuf::from("essai.ostal"),
            summary: "1 appareil".into(),
            bytes: Arc::new(vec![1, 2, 3]),
            server: f.app.server.clone(),
            replace_armed: identity_warning.is_some(),
            identity_warning,
        });
        let mut view = Screen::new();
        let frame = |f: &mut Fixture, view: &mut Screen, events| {
            view.frame(events, |ui| f.app.data_dialog_window(&ui.ctx().clone()));
        };
        frame(&mut f, &mut view, vec![]);
        frame(&mut f, &mut view, vec![]);
        assert!(view.has(label), "{label}");
        let focus = view.focus_on(label);
        frame(&mut f, &mut view, vec![focus]);
        assert_eq!(view.focused(), label);
        frame(&mut f, &mut view, vec![enter]);
        assert!(
            pending_of(&f, |p| matches!(p, Pending::ImportApply)).is_none(),
            "rien n'est envoyé"
        );
        assert!(f.app.data_dialog.is_none(), "Entrée vaut « Annuler »");
    }

    // Fermeture avec un brouillon : « Quitter sans enregistrer » a le focus, Entrée reste.
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.plan.edit_name("Étage A");
    disconnect(&mut f);
    assert!(matches!(f.app.on_close_requested(), CloseDecision::Ask(_)));
    let mut view = Screen::new();
    let frame = |f: &mut Fixture, view: &mut Screen, events| {
        view.frame(events, |ui| f.app.close_prompt_window(&ui.ctx().clone()));
    };
    frame(&mut f, &mut view, vec![]);
    frame(&mut f, &mut view, vec![]);
    let focus = view.focus_on("Quitter sans enregistrer");
    frame(&mut f, &mut view, vec![focus]);
    frame(&mut f, &mut view, vec![key(egui::Key::Enter)]);
    assert!(
        f.app.close_prompt.is_none(),
        "la question est refermée : on reste"
    );
}

#[test]
fn escape_closes_a_message_and_tab_stays_inside_the_dialog() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    f.app.data_dialog = Some(DataDialog::Message {
        ok: true,
        text: "Export terminé.".into(),
    });
    let mut view = Screen::new();
    let frame = |f: &mut Fixture, view: &mut Screen, events| {
        view.frame(events, |ui| {
            let _ = ui.button("Derrière le voile");
            f.app.data_dialog_window(&ui.ctx().clone());
        });
    };
    frame(&mut f, &mut view, vec![]);
    frame(&mut f, &mut view, vec![]);
    for _ in 0..5 {
        frame(&mut f, &mut view, vec![key(egui::Key::Tab)]);
        frame(&mut f, &mut view, vec![]);
        assert_ne!(view.focused(), "Derrière le voile");
    }
    assert_eq!(view.focused(), "OK", "Tab atteint le bouton de la fenêtre");
    frame(&mut f, &mut view, vec![key(egui::Key::Escape)]);
    assert!(f.app.data_dialog.is_none());
}

#[test]
fn see_the_device_is_greyed_while_the_plan_or_the_room_order_is_being_edited() {
    let mut f = lamp_and_shutter_fixture();
    f.live(WireEvent::Status {
        node_id: 1,
        status: WireStatus::Unreachable {
            code: ErrorCode::DeviceUnreachable,
            detail: None,
            retry_in_s: 1,
        },
    });
    let mut view = Screen::new();
    view.frame(vec![], |ui| f.app.status_bar(ui));
    assert!(view.has("Voir l'appareil") && !view.disabled("Voir l'appareil"));
    // Plan en mode Modifier, puis un autre onglet : le clic ne mènerait nulle part.
    f.app.show_plan();
    f.app.plan.start_editing();
    f.app.view = View::Cameras;
    view.frame(vec![], |ui| f.app.status_bar(ui));
    assert!(view.disabled("Voir l'appareil"));
    let click = view.click("Voir l'appareil");
    view.frame(vec![click], |ui| f.app.status_bar(ui));
    assert_eq!(f.app.view, View::Cameras);
    assert!(f.app.plan.is_editing(), "le brouillon reste");
}

#[test]
fn a_camera_tile_is_named_for_voiceover_and_takes_the_keyboard_focus() {
    let mut f = Fixture::new();
    let mut state = snapshot(1, vec![]);
    state.cameras = vec![CameraView {
        id: 7,
        name: "Garage".into(),
        status: protocol::wire::CameraStatus::Unreachable {
            problem: protocol::wire::CameraProblem::Unreachable,
            detail: None,
            since: None,
        },
        has_sub_stream: false,
        stream: None,
        emplacement: Default::default(),
        modes: Default::default(),
    }];
    f.connect(state);
    let mut view = Screen::new();
    let plan = HomePlan::default();
    view.frame(vec![], |ui| cameras::show(ui, &f.app.model, &plan));
    let name = "Caméra Garage, ne répond plus";
    assert!(view.has(name));
    let focus = view.focus_on(name);
    view.frame(vec![focus], |ui| cameras::show(ui, &f.app.model, &plan));
    view.frame(vec![], |ui| cameras::show(ui, &f.app.model, &plan));
    assert_eq!(view.focused(), name);
}

// ---------------------------------------------------------------------------
// Demandes d'agents d'IA
// ---------------------------------------------------------------------------

/// Entrée seule, avec ⌘, avec Ctrl, avec Maj : egui « clique » le bouton dans tous les cas.
fn enters() -> [egui::Event; 4] {
    [
        egui::Modifiers::NONE,
        egui::Modifiers::COMMAND,
        egui::Modifiers::CTRL,
        egui::Modifiers::SHIFT,
    ]
    .map(|modifiers| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: Some(egui::Key::Enter),
        pressed: true,
        repeat: false,
        modifiers,
    })
}

const REQUEST: &str = "0123456789abcdef0123456789abcdef";

fn answer(f: &mut Fixture, wanted: impl Fn(&Pending) -> bool, result: Result<Response, NetError>) {
    let id = pending_of(f, wanted).expect("requête en vol");
    f.send(Event::Reply { id, result });
    f.app.pump_network();
}

fn ok(body: serde_json::Value) -> Result<Response, NetError> {
    Ok(Response {
        status: 200,
        headers: vec![],
        body: body.to_string().into_bytes(),
    })
}

/// Une image, une image, puis le temps que « Autoriser » réponde.
fn armed_band(f: &mut Fixture, view: &mut Screen) {
    band(f, view, vec![]);
    band(f, view, vec![]);
    view.time += 2.0;
    band(f, view, vec![]);
}

/// Une demande en attente, lue comme à la connexion.
fn with_request() -> Fixture {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let ctx = egui::Context::default();
    f.app.maintain_requests(&ctx, Instant::now());
    let body = serde_json::json!({"requests": [{
        "id": REQUEST, "agent": "Claude Code", "text": "Mettre la maison en mode Vacances.",
        "details": ["Le mode Vacances dit que la maison est vide."], "rules": ["Nuit"],
        "created": 1.0, "expires": now_unix() + 250.0,
    }]});
    answer(&mut f, |p| matches!(p, Pending::AgentRequests), ok(body));
    f
}

fn band(f: &mut Fixture, view: &mut Screen, events: Vec<egui::Event>) {
    view.frame(events, |ui| f.app.requests_band(ui));
}

fn decisions(f: &Fixture) -> usize {
    f.app
        .pending
        .values()
        .filter(|p| matches!(p, Pending::AgentDecision { .. }))
        .count()
}

#[test]
fn a_request_shows_the_exact_action_and_enter_never_approves_it() {
    let mut f = with_request();
    let mut view = Screen::new();
    armed_band(&mut f, &mut view);
    for text in [
        "Demande à valider",
        "Claude Code demande",
        "Mettre la maison en mode Vacances.",
        "• Le mode Vacances dit que la maison est vide.",
        "Elle ferait partir l'automatisme « Nuit ».",
    ] {
        assert!(view.has(text), "{text}");
    }
    assert_eq!(view.focused(), "", "aucun focus donné d'office");
    band(&mut f, &mut view, vec![key(egui::Key::Enter)]);
    assert_eq!(decisions(&f), 0);
    // Même avec le focus sur « Autoriser », Entrée ne l'autorise pas.
    let approve = "Autoriser la demande de Claude Code";
    let focus = view.focus_on(approve);
    band(&mut f, &mut view, vec![focus]);
    band(&mut f, &mut view, vec![]);
    assert_eq!(view.focused(), approve);
    for enter in enters() {
        let again = view.focus_on(approve);
        band(&mut f, &mut view, vec![again]);
        band(&mut f, &mut view, vec![]);
        band(&mut f, &mut view, vec![enter]);
        assert_eq!(decisions(&f), 0);
    }
    // Ni quand Tab amène le focus et qu'Entrée suit dans la même image.
    for tabs in 1..=4 {
        let mut f = with_request();
        let mut view = Screen::new();
        armed_band(&mut f, &mut view);
        let mut events = vec![key(egui::Key::Tab); tabs];
        events.push(key(egui::Key::Enter));
        band(&mut f, &mut view, events);
        band(&mut f, &mut view, vec![]);
        assert_eq!(decisions(&f), 0, "{tabs} tabulations");
    }
    // Un clic (ou VoiceOver) l'autorise, une seule fois.
    let click = view.click(approve);
    band(&mut f, &mut view, vec![click]);
    assert_eq!(decisions(&f), 1);
    assert!(f.app.sent_commands.is_empty(), "rien à rejouer");
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentDecision { id } if id == REQUEST),
        ok(serde_json::json!({"accepted": true})),
    );
    assert!(f.app.requests.cards.is_empty());
}

#[test]
fn a_refused_decision_is_explained_and_nothing_survives_a_lost_link() {
    let mut f = with_request();
    let mut view = Screen::new();
    armed_band(&mut f, &mut view);
    let click = view.click("Refuser la demande de Claude Code");
    band(&mut f, &mut view, vec![click]);
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentDecision { .. }),
        Err(NetError::Api {
            status: 400,
            code: Some(ErrorCode::BadRequest),
            detail: None,
            retry_after_s: None,
        }),
    );
    band(&mut f, &mut view, vec![]);
    assert!(view.has("Cette demande n'est plus à valider."));
    disconnect(&mut f);
    assert!(f.app.requests.cards.is_empty());
}

#[test]
fn an_older_server_without_the_route_is_not_asked_again() {
    let mut f = Fixture::new();
    f.connect(snapshot(1, vec![]));
    let ctx = egui::Context::default();
    let start = Instant::now();
    f.app.maintain_requests(&ctx, start);
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentRequests),
        Err(NetError::Api {
            status: 404,
            code: Some(ErrorCode::NotFound),
            detail: None,
            retry_after_s: None,
        }),
    );
    f.app
        .maintain_requests(&ctx, start + Duration::from_secs(3600));
    assert!(pending_of(&f, |p| matches!(p, Pending::AgentRequests)).is_none());
}

/// Deux demandes en attente.
fn with_two_requests() -> Fixture {
    let mut f = with_request();
    let mut second = f.app.requests.cards[0].clone();
    second.id = "f".repeat(32);
    second.agent = "Cursor".into();
    f.app.requests.cards.push(second);
    f
}

#[test]
fn a_double_click_on_approve_never_reaches_the_next_request() {
    let mut f = with_two_requests();
    let mut view = Screen::new();
    let first = "Autoriser la demande de Claude Code";
    // À l'apparition, grisé : un clic destiné à ce qui était là n'autorise rien.
    band(&mut f, &mut view, vec![]);
    band(&mut f, &mut view, vec![]);
    assert!(view.disabled(first));
    let at = view.rect(first).center();
    band(&mut f, &mut view, click_at(at));
    assert_eq!(decisions(&f), 0, "à l'apparition");
    view.time += 2.0;
    band(&mut f, &mut view, vec![]);
    band(&mut f, &mut view, click_at(at));
    assert_eq!(decisions(&f), 1);
    // La réponse arrive, la première carte part, la suivante prend sa place : second clic.
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentDecision { .. }),
        ok(serde_json::json!({"accepted": true})),
    );
    view.time += 0.1;
    band(&mut f, &mut view, vec![]);
    assert!(view.rect("Autoriser la demande de Cursor").contains(at));
    band(&mut f, &mut view, click_at(at));
    band(&mut f, &mut view, click_at(at));
    assert_eq!(decisions(&f), 0, "le second clic du double clic");
    view.time += 2.0;
    band(&mut f, &mut view, vec![]);
    band(&mut f, &mut view, click_at(at));
    assert_eq!(decisions(&f), 1);
}

/// La demande expire pendant que la décision est en route : la réponse arrive sans carte.
#[test]
fn an_answer_that_arrives_after_the_card_left_still_names_the_agent() {
    // Le second nom est celui qu'on donne à un agent sans libellé.
    for (agent, of) in [
        ("Claude Code", "de Claude Code"),
        ("Un agent d'IA", "d'un agent d'IA"),
    ] {
        let mut f = with_request();
        f.app.requests.cards[0].agent = agent.into();
        let mut view = Screen::new();
        armed_band(&mut f, &mut view);
        let click = view.mouse(&format!("Autoriser la demande {of}"));
        band(&mut f, &mut view, click);
        f.app.requests.cards[0].expires = 0.0;
        band(&mut f, &mut view, vec![]);
        answer(
            &mut f,
            |p| matches!(p, Pending::AgentDecision { .. }),
            Err(NetError::Timeout),
        );
        band(&mut f, &mut view, vec![]);
        band(&mut f, &mut view, vec![]);
        let text = ostal_client::requests::decision_error(&NetError::Timeout);
        assert!(view.has(&format!("Demande {of} : {text}")), "{of}");
        assert!(!view.has("Demande à valider"), "plus rien à valider");
    }
}

#[test]
fn a_retry_that_succeeds_leaves_no_error_behind() {
    let mut f = with_request();
    let mut view = Screen::new();
    armed_band(&mut f, &mut view);
    for result in [
        Err(NetError::Timeout),
        ok(serde_json::json!({"accepted": true})),
    ] {
        let click = view.mouse("Autoriser la demande de Claude Code");
        band(&mut f, &mut view, click);
        answer(
            &mut f,
            |p| matches!(p, Pending::AgentDecision { .. }),
            result,
        );
        // Le message déplace le bouton : le délai repart.
        armed_band(&mut f, &mut view);
    }
    assert!(!view.has("Fermer"));
}

#[test]
fn a_late_answer_stays_on_screen_after_its_card_is_gone() {
    let mut f = with_request();
    let mut view = Screen::new();
    armed_band(&mut f, &mut view);
    let click = view.mouse("Autoriser la demande de Claude Code");
    band(&mut f, &mut view, click);
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentDecision { .. }),
        Err(NetError::Api {
            status: 404,
            code: Some(ErrorCode::NotFound),
            detail: None,
            retry_after_s: None,
        }),
    );
    // La liste relue ne la contient plus.
    let ctx = egui::Context::default();
    f.app.maintain_requests(&ctx, Instant::now());
    answer(
        &mut f,
        |p| matches!(p, Pending::AgentRequests),
        ok(serde_json::json!({"requests": []})),
    );
    let message = "Demande de Claude Code : Cette demande n'existe plus (expirée, déjà traitée ou agent révoqué).";
    view.time += 30.0;
    band(&mut f, &mut view, vec![]);
    band(&mut f, &mut view, vec![]);
    assert!(view.has(message));
    let close = view.mouse("Fermer");
    band(&mut f, &mut view, close);
    band(&mut f, &mut view, vec![]);
    assert!(!view.has(message));
}

#[test]
fn a_failed_device_shows_the_attempt_in_progress_on_its_sheet() {
    let mut f = lamp_and_shutter_fixture();
    let status = |status| WireEvent::Status { node_id: 1, status };
    f.live(status(WireStatus::Unreachable {
        code: ErrorCode::DeviceUnreachable,
        detail: None,
        retry_in_s: 8,
    }));
    f.app.select(1);
    let mut view = Screen::new();
    let sheet = |f: &mut Fixture, view: &mut Screen| {
        let layout = devices::groups(&f.app.model.devices, f.app.plan.plan());
        view.frame(vec![], |ui| f.app.details(ui, &layout));
    };
    sheet(&mut f, &mut view);
    assert!(view.has("Nouvel essai automatique sous 8 s."));
    f.live(status(WireStatus::Connecting));
    sheet(&mut f, &mut view);
    sheet(&mut f, &mut view);
    assert!(view.has("Connexion… (nouvel essai en cours)"));
    assert!(view.has("Cet appareil ne répond plus"), "toujours en panne");
    assert!(!view.has("Nouvel essai automatique sous 8 s."));
}

/// Un membre : l'app relit ses droits à la liaison et après un refus, et retire ce qui serait refusé.
#[test]
fn a_member_sees_the_rules_and_the_plan_without_changing_them() {
    let mut f = Fixture::new();
    f.connect_asking_rights(snapshot(1, vec![]));
    let me = |f: &mut Fixture, body: &str| {
        let id = pending_of(f, |p| matches!(p, Pending::Me)).expect("GET /api/me");
        f.send(ok_reply(id, body.as_bytes().to_vec()));
        f.app.pump_network();
    };
    assert!(f.app.admin, "tant qu'on ne sait pas");
    f.app.open_add();
    // Une première lecture ratée : redemandée peu après.
    let id = pending_of(&f, |p| matches!(p, Pending::Me)).unwrap();
    f.send(Event::Reply {
        id,
        result: Err(NetError::Timeout),
    });
    f.app.pump_network();
    f.app
        .maintain_people(Instant::now() + Duration::from_secs(6));
    me(&mut f, r#"{"name":"Sam","admin":false}"#);
    assert!(!f.app.admin && !f.app.add_open && f.app.rules.locked && f.app.faces_view.locked);
    f.app.plan.start_editing();
    assert!(!f.app.plan.is_editing());

    // Un refus fait relire les droits ; devenu administrateur, tout revient.
    f.app.forget_device(1);
    let id = pending_of(&f, |p| matches!(p, Pending::Command { .. })).unwrap();
    f.send(err_reply(id, api_error(403, ErrorCode::Forbidden)));
    f.app.pump_network();
    me(&mut f, r#"{"name":"Sam","admin":true}"#);
    assert!(f.app.admin && !f.app.rules.locked);
    f.app.plan.start_editing();
    assert!(f.app.plan.is_editing());
}

/// Un serveur d'avant les droits n'a pas la route : rien n'est retiré.
#[test]
fn an_older_server_keeps_everything_open() {
    let mut f = Fixture::new();
    f.connect_asking_rights(snapshot(1, vec![]));
    let id = pending_of(&f, |p| matches!(p, Pending::Me)).unwrap();
    f.send(err_reply(id, api_error(404, ErrorCode::NotFound)));
    f.app.pump_network();
    assert!(f.app.admin && !f.app.rules.locked);
}
