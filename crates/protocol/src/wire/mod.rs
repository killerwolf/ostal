//! Protocole de fil entre le client et le serveur (étape 3 du découpage).
//!
//! Ce n'est ni `Command` ni `Event` : ces types internes (`crate::events`) ne sont pas
//! sérialisés tels quels. Ici, tout ce qui circule sur le réseau, avec des règles fixes :
//!
//! - la version du protocole ([`PROTOCOL_VERSION`]) est annoncée à la connexion ;
//! - les identifiants sont du **texte** (décimal) : un `u64` dépasse 2^53 et serait
//!   arrondi par JavaScript. Dans ce crate ils restent des `u64` (attribut
//!   [`text_id`]) ; seul le JSON les écrit en chaînes ;
//! - les erreurs sont des codes stables ([`ErrorCode`]), jamais des phrases ; un texte
//!   humain éventuel est un détail à part, sans chemin local ;
//! - les noms de champs et de variantes sont en `snake_case`. Les types partagés avec les
//!   fichiers du plan et des règles (`Symbol`, `CoverCommand`, `OnOffCommand`) gardent la
//!   casse de ces fichiers.
//!
//! Ce crate ne contient que des types, du serde et des fonctions pures : aucune
//! dépendance à tokio, axum ou TLS, pour que le client le réutilise tel quel.

mod api;
mod camera;
mod connection;
mod convert;
mod detection;
mod error;
mod faces;
mod message;
mod push;
mod stream;
mod text_ids;

pub use api::*;
pub use camera::*;
pub use connection::{kind_label as connection_kind_label, last_seen_label, via_label};
pub use detection::*;
pub use error::*;
pub use faces::*;
pub use message::*;
pub use push::*;
pub use stream::*;
pub use text_ids::{as_text_ids, parse_id, text_id, IdError, TextIds};

/// Version du protocole. Elle change quand un message existant change de sens ou de forme ;
/// ajouter un champ optionnel ou un message que l'on peut ignorer ne la change pas.
///
/// **Ne plus la relever pendant les tickets #4 à #7** (caméras) : elle reste à 2, et les types qu'ils
/// ajoutent (plan, flux) doivent rester lisibles avec les variantes `Unknown` ci-dessous.
///
/// - 2 : caméras RTSP (#4) : `cameras` dans l'état complet et l'événement `cameras_changed`.
///   Un client de version 1 ne connaît pas cet événement (les énumérations serde refusent les
///   variantes inconnues) : client et serveur sortent ensemble.
/// - 3 : mode global de la maison (#8) : `Trigger::Mode`, `Condition::Mode` et `Action::SetMode`
///   dans les règles n'ont pas de variante de repli : un client de version 2 qui recevrait de telles
///   règles ne saurait plus lire l'état complet. Il est refusé d'emblée (426, `version_incompatible`).
/// - 4 : connexions (étape 2 de « multi-comptes ») : le login envoie l'`Installation` du client
///   (identifiant, type, nom), `GET`/`DELETE /api/me/installations`, `tailnet_urls` dans la réponse
///   du login. Tout cela est facultatif : un client de version 3 reste accepté (sa connexion est
///   « inconnue »). Le serveur répond dans la version que le client annonce (`/api/version?protocol=`,
///   login, WebSocket), de sorte qu'un client 3 ne voit jamais un « 4 ».
pub const PROTOCOL_VERSION: u32 = 4;
/// Plus ancienne version du protocole que le serveur accepte encore.
pub const MIN_PROTOCOL_VERSION: u32 = 3;

/// Fenêtre maximale d'une lecture d'historique (la rétention du serveur : 7 jours).
pub const HISTORY_MAX_WINDOW_S: u64 = 7 * 24 * 3600;
/// Nombre de mesures renvoyées par défaut, et maximum accepté, pour une lecture d'historique.
pub const HISTORY_DEFAULT_LIMIT: usize = 5_000;
pub const HISTORY_MAX_LIMIT: usize = 20_000;
/// Nombre maximal de tranches de temps (`buckets`) pour une lecture d'historique réduite.
pub const HISTORY_MAX_BUCKETS: usize = 2_000;
/// Nombre d'exécutions de règles gardées par le serveur (et envoyées avec l'état complet).
pub const RULE_RUNS_KEPT: usize = 200;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{Action, Condition, CoverCommand, Rule, RuleSet, Trigger};
    use crate::events::{BridgeLink, Event, MeasureKind, NodeInfo, NodeStatus, StateKind};
    use crate::home::{HomePlan, Item, ItemKind};
    use serde_json::Value;

    /// Identifiant d'appareil ponté (plage réservée), bien au-delà de 2^53.
    const BRIDGED: u64 = 0xFFFF_FFF0_0000_0000 + 0xD3_0001;

    /// Aucun nombre entier supérieur à 2^53 ne doit rester dans le JSON.
    fn assert_no_big_numbers(value: &Value) {
        match value {
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    assert!(u <= 1 << 53, "entier trop grand dans le JSON : {u}");
                }
            }
            Value::Array(a) => a.iter().for_each(assert_no_big_numbers),
            Value::Object(o) => o.values().for_each(assert_no_big_numbers),
            _ => {}
        }
    }

    fn sample_rules() -> RuleSet {
        let mut rule = Rule::new(u64::MAX - 1);
        rule.trigger = Trigger::Contact {
            node_id: BRIDGED,
            open: true,
        };
        rule.conditions = vec![Condition::Switch {
            node_id: BRIDGED + 1,
            on: true,
        }];
        rule.actions = vec![Action::SetCover {
            node_id: BRIDGED + 2,
            command: CoverCommand::Position(40),
        }];
        RuleSet {
            version: 1,
            rules: vec![rule],
        }
    }

    fn sample_plan() -> HomePlan {
        let mut plan = HomePlan::default();
        plan.floors[0].items.push(Item {
            id: 3,
            kind: ItemKind::Device {
                node_id: BRIDGED,
                symbol: None,
                opening: None,
            },
            x: 1.0,
            y: 2.0,
            rotation: 0.0,
        });
        plan
    }

    #[test]
    fn ids_are_text_in_plan_and_rules() {
        let rules = serde_json::to_value(TextIds(sample_rules())).unwrap();
        assert_no_big_numbers(&rules);
        let rule = &rules["rules"][0];
        assert_eq!(rule["id"], Value::String((u64::MAX - 1).to_string()));
        assert_eq!(
            rule["trigger"]["node_id"],
            Value::String(BRIDGED.to_string())
        );
        assert_eq!(
            rule["actions"][0]["node_id"],
            Value::String((BRIDGED + 2).to_string())
        );
        let plan = serde_json::to_value(TextIds(sample_plan())).unwrap();
        assert_no_big_numbers(&plan);
        assert_eq!(
            plan["floors"][0]["items"][0]["kind"]["node_id"],
            Value::String(BRIDGED.to_string())
        );
        // Aller-retour sans perte.
        let back: TextIds<RuleSet> = serde_json::from_value(rules).unwrap();
        assert_eq!(back.0, sample_rules());
        let back: TextIds<HomePlan> = serde_json::from_value(plan).unwrap();
        assert_eq!(back.0, sample_plan());
        // Le format des fichiers, lui, ne change pas : identifiants numériques.
        let on_disk = serde_json::to_value(sample_rules()).unwrap();
        assert!(on_disk["rules"][0]["id"].is_u64());
    }

    #[test]
    fn numeric_or_malformed_ids_are_refused() {
        let mut v = serde_json::to_value(sample_rules()).unwrap();
        assert!(serde_json::from_value::<TextIds<RuleSet>>(v.clone()).is_err());
        v = serde_json::to_value(TextIds(sample_rules())).unwrap();
        v["rules"][0]["id"] = Value::String("007".into());
        assert!(serde_json::from_value::<TextIds<RuleSet>>(v.clone()).is_err());
        v["rules"][0]["id"] = Value::String("-1".into());
        assert!(serde_json::from_value::<TextIds<RuleSet>>(v.clone()).is_err());
        v["rules"][0]["id"] = Value::String("18446744073709551616".into());
        assert!(serde_json::from_value::<TextIds<RuleSet>>(v).is_err());
        assert_eq!(parse_id("0"), Ok(0));
        assert_eq!(parse_id("18446744073709551615"), Ok(u64::MAX));
        assert!(parse_id("").is_err());
        assert!(parse_id("+5").is_err());
    }

    fn info(id: u64) -> NodeInfo {
        NodeInfo {
            node_id: id,
            name: "Volet salon".into(),
            device_name: "Volet".into(),
            bridge: Some(BridgeLink {
                node_id: 0xD3_0005,
                endpoint: 3,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn events_round_trip_with_text_ids() {
        let clean = |s: &str| s.to_string();
        let events = vec![
            Event::Node(info(BRIDGED)),
            Event::NodeRemoved(BRIDGED),
            Event::Status {
                node_id: BRIDGED,
                status: NodeStatus::Unreachable {
                    error: "ne répond pas".into(),
                    retry_in_s: 20,
                },
            },
            Event::Measurement {
                node_id: BRIDGED,
                kind: MeasureKind::Position,
                value: 35.0,
                at: 10.5,
            },
            Event::State {
                node_id: BRIDGED,
                kind: StateKind::Open,
                value: true,
                at: 11.0,
            },
            Event::RuleRun {
                rule_id: u64::MAX,
                name: "Règle".into(),
                at: 1.0,
                ok: true,
                detail: "ok".into(),
            },
            Event::PairingDone {
                node_id: BRIDGED,
                name: "Capteur".into(),
            },
            Event::Notification {
                title: "t".into(),
                message: "m".into(),
                at: 2.0,
                passage: None,
            },
        ];
        for event in events {
            let wire = WireEvent::from_event(&event, &clean).unwrap();
            let json = serde_json::to_value(&wire).unwrap();
            assert_no_big_numbers(&json);
            let back: WireEvent = serde_json::from_value(json).unwrap();
            assert_eq!(back, wire);
            assert_eq!(
                format!("{:?}", back.into_event().unwrap()),
                format!("{event:?}")
            );
        }
        assert!(WireEvent::from_event(&Event::Fatal("x".into()), &clean).is_none());
    }

    #[test]
    fn snapshot_and_messages_have_text_ids_only() {
        let snapshot = Snapshot {
            seq: 7,
            server_time: 1.0,
            devices: vec![DeviceView {
                device: (&info(BRIDGED)).into(),
                status: WireStatus::Online,
                last_seen: Some(1.0),
                mode: Some(WireMode::Polling { every_s: 30 }),
                latest: vec![LatestReading {
                    metric: Metric::Position,
                    value: 50.0,
                    at: 1.0,
                }],
                open_since: None,
                cover_motion: None,
            }],
            plan: TextIds(sample_plan()),
            rules: TextIds(sample_rules()),
            rule_runs: vec![RuleRunView {
                rule_id: u64::MAX,
                name: "r".into(),
                at: 1.0,
                ok: false,
                detail: "d".into(),
            }],
            pairing_busy: false,
            cameras: vec![CameraView {
                id: CAMERA_ID_MIN + 1,
                name: "Entrée".into(),
                status: CameraStatus::Online,
                has_sub_stream: true,
                stream: Some(StreamInfo {
                    codec: "h264".into(),
                    width: Some(1280),
                    height: Some(720),
                }),
                emplacement: CameraPlacement::Interieure,
                modes: CameraModes::for_placement(CameraPlacement::Interieure),
            }],
            mode: Some(crate::mode::HomeMode::Nuit),
        };
        let message = ServerMessage::Snapshot(Box::new(snapshot));
        let json = serde_json::to_value(&message).unwrap();
        assert_no_big_numbers(&json);
        assert_eq!(json["type"], "snapshot");
        assert_eq!(
            json["cameras"][0]["id"],
            Value::String((CAMERA_ID_MIN + 1).to_string())
        );
        assert_eq!(
            json["devices"][0]["device"]["node_id"],
            Value::String(BRIDGED.to_string())
        );
        let back: ServerMessage = serde_json::from_value(json).unwrap();
        assert_eq!(back, message);
        let hello = serde_json::to_value(ServerMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            server_version: "0.1.0".into(),
        })
        .unwrap();
        assert_eq!(hello["type"], "hello");
    }

    /// Les codes d'erreur sont un contrat : un renommage doit casser ce test.
    #[test]
    fn error_codes_are_stable() {
        let codes = [
            (ErrorCode::Unauthorized, "unauthorized", 401),
            (ErrorCode::InvalidCredentials, "invalid_credentials", 401),
            (ErrorCode::Forbidden, "forbidden", 403),
            (ErrorCode::TooManyAttempts, "too_many_attempts", 429),
            (ErrorCode::VersionIncompatible, "version_incompatible", 426),
            (ErrorCode::BadRequest, "bad_request", 400),
            (ErrorCode::PlanWithoutFloor, "plan_without_floor", 400),
            (ErrorCode::NotFound, "not_found", 404),
            (ErrorCode::PayloadTooLarge, "payload_too_large", 413),
            (ErrorCode::PairingBusy, "pairing_busy", 409),
            (ErrorCode::Busy, "busy", 409),
            (ErrorCode::PairingFailed, "pairing_failed", 502),
            (ErrorCode::InvalidImport, "invalid_import", 400),
            (ErrorCode::NoData, "no_data", 404),
            (ErrorCode::DeviceUnreachable, "device_unreachable", 502),
            (ErrorCode::Unavailable, "unavailable", 503),
            (ErrorCode::Internal, "internal", 500),
        ];
        for (code, text, status) in codes {
            assert_eq!(
                serde_json::to_value(code).unwrap(),
                Value::String(text.into())
            );
            assert_eq!(code.http_status(), status);
        }
        let body = serde_json::to_value(ErrorBody {
            error: ApiError::new(ErrorCode::NotFound),
        })
        .unwrap();
        assert_eq!(body, serde_json::json!({"error": {"code": "not_found"}}));
    }

    #[test]
    fn metric_keys_match_history_keys() {
        for m in Metric::ALL {
            assert_eq!(Metric::from_key(m.key()), Some(m));
            assert_eq!(
                serde_json::to_value(m).unwrap(),
                Value::String(m.key().into())
            );
        }
        assert_eq!(Metric::from_key("inconnu"), None);
    }

    #[test]
    fn history_query_buckets_round_trip_and_stay_compatible() {
        let q = HistoryQuery {
            since: Some(10.0),
            until: Some(20.0),
            metrics: Some("temperature".into()),
            limit: Some(5),
            buckets: Some(800),
        };
        let json = serde_json::to_string(&q).unwrap();
        assert_eq!(serde_json::from_str::<HistoryQuery>(&json).unwrap(), q);
        // Une requête d'un client rc.4 (sans `buckets`) reste valide : pas de réduction.
        let old: HistoryQuery =
            serde_json::from_str(r#"{"since":1.0,"until":2.0,"metrics":"temperature","limit":3}"#)
                .unwrap();
        assert_eq!(old.buckets, None);
        // Un serveur rc.4 (sans `buckets`) reçoit une requête qu'il comprend : la réponse garde
        // la même forme, avec ou sans réduction.
        let response = HistoryResponse {
            node_id: 7,
            since: 1.0,
            until: 2.0,
            truncated: false,
            points: vec![HistoryPoint {
                at: 1.5,
                metric: Metric::Temperature,
                value: 20.5,
            }],
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["node_id"], "7");
        assert_eq!(
            serde_json::from_value::<HistoryResponse>(json).unwrap(),
            response
        );
        const { assert!(HISTORY_MAX_BUCKETS >= 800 && HISTORY_MAX_BUCKETS * 2 + 2 <= HISTORY_MAX_LIMIT) };
    }

    #[test]
    fn an_old_login_without_installation_still_reads_and_new_fields_stay_optional() {
        // Corps d'un client 2.0.0 : ni installation, ni rien de plus.
        let old: LoginRequest =
            serde_json::from_str(r#"{"username":"a","password":"b","protocol_version":3}"#)
                .unwrap();
        assert!(old.installation.is_none());
        // Un client plus récent peut annoncer un type ou un appareil que nous ne connaissons pas.
        let new: LoginRequest = serde_json::from_str(
            r#"{"username":"a","password":"b","protocol_version":4,
                "installation":{"id":"x","kind":"tv","device":"frigo","name":"n"}}"#,
        )
        .unwrap();
        let i = new.installation.unwrap();
        assert_eq!(
            (i.kind, i.device),
            (ConnectionKind::Other, DeviceClass::Other)
        );
        // Sans adresse Tailscale, la réponse du login ne porte pas le champ (ancien client).
        let response = LoginResponse {
            token: "t".into(),
            expires_at: 1.0,
            max_expires_at: 2.0,
            protocol_version: 3,
            server_version: "x".into(),
            tailnet_urls: Vec::new(),
            public_url: None,
        };
        let text = serde_json::to_string(&response).unwrap();
        assert!(!text.contains("tailnet_urls") && !text.contains("public_url"));
        // Un client plus ancien ne connaît pas `public_url` ; un serveur plus ancien ne l'envoie pas.
        let with: LoginResponse = serde_json::from_str(
            r#"{"token":"t","expires_at":1.0,"max_expires_at":2.0,"protocol_version":4,"server_version":"x","public_url":"https://a.exemple.fr"}"#,
        )
        .unwrap();
        assert_eq!(with.public_url.as_deref(), Some("https://a.exemple.fr"));
        assert!(with.tailnet_urls.is_empty());
        const { assert!(MIN_PROTOCOL_VERSION <= PROTOCOL_VERSION) };
    }

    #[test]
    fn secrets_never_appear_in_debug() {
        let login = LoginRequest {
            username: "hamdi".into(),
            password: "tres-secret".into(),
            protocol_version: 1,
            installation: None,
        };
        assert!(!format!("{login:?}").contains("tres-secret"));
        let pair = PairRequest {
            code: "12345678901".into(),
        };
        assert!(!format!("{pair:?}").contains("12345678901"));
    }

    fn camera(id: u64, status: CameraStatus) -> CameraView {
        CameraView {
            id,
            name: "Salon".into(),
            status,
            has_sub_stream: false,
            stream: None,
            emplacement: CameraPlacement::default(),
            modes: CameraModes::default(),
        }
    }

    #[test]
    fn camera_ids_are_reserved_text_ids() {
        assert!(is_camera_id(CAMERA_ID_MIN) && is_camera_id(CAMERA_ID_MAX));
        assert!(!is_camera_id(CAMERA_ID_MIN - 1) && !is_camera_id(0) && !is_camera_id(42));
        const { assert!(CAMERA_ID_MIN > 1 << 53) };
        let view = camera(CAMERA_ID_MAX, CameraStatus::Unknown);
        let json = serde_json::to_value(&view).unwrap();
        assert_no_big_numbers(&json);
        assert_eq!(json["id"], Value::String(u64::MAX.to_string()));
        assert_eq!(serde_json::from_value::<CameraView>(json).unwrap(), view);
        // Un identifiant numérique est refusé, comme partout.
        let bad = serde_json::json!({"id": 5, "name": "x", "status": {"state": "unknown"}, "has_sub_stream": false});
        assert!(serde_json::from_value::<CameraView>(bad).is_err());
    }

    #[test]
    fn camera_events_and_statuses_round_trip() {
        let event = WireEvent::CamerasChanged {
            cameras: vec![
                camera(CAMERA_ID_MIN + 1, CameraStatus::Online),
                camera(
                    CAMERA_ID_MIN + 2,
                    CameraStatus::Unreachable {
                        problem: CameraProblem::Unauthorized,
                        detail: Some("identifiant refusé".into()),
                        since: Some(1_700_000_000),
                    },
                ),
            ],
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_no_big_numbers(&json);
        assert_eq!(json["type"], "cameras_changed");
        assert_eq!(json["cameras"][1]["status"]["problem"], "unauthorized");
        assert_eq!(serde_json::from_value::<WireEvent>(json).unwrap(), event);
        // Ce n'est pas un événement du moteur : le client le traite à part.
        assert!(event.into_event().is_none());
    }

    /// Un client ne doit jamais pouvoir recevoir une adresse ou un secret : aucun champ des
    /// types de caméra n'a de quoi les porter. Ce test fige la liste des clés possibles ; en
    /// ajouter une oblige à relire cette règle.
    #[test]
    fn camera_view_has_no_field_for_an_address_or_a_secret() {
        let view = CameraView {
            id: CAMERA_ID_MIN,
            name: "n".into(),
            status: CameraStatus::Unreachable {
                problem: CameraProblem::Failed,
                detail: Some("d".into()),
                since: None,
            },
            has_sub_stream: true,
            stream: Some(StreamInfo {
                codec: "h264".into(),
                width: Some(1),
                height: Some(2),
            }),
            emplacement: CameraPlacement::default(),
            modes: CameraModes::default(),
        };
        let json = serde_json::to_value(&view).unwrap();
        let mut keys: Vec<String> = Vec::new();
        fn walk(v: &Value, keys: &mut Vec<String>) {
            match v {
                Value::Object(o) => {
                    for (k, v) in o {
                        keys.push(k.clone());
                        walk(v, keys);
                    }
                }
                Value::Array(a) => a.iter().for_each(|v| walk(v, keys)),
                _ => {}
            }
        }
        walk(&json, &mut keys);
        keys.sort();
        keys.dedup();
        assert_eq!(
            keys,
            [
                "absent",
                "codec",
                "detail",
                "emplacement",
                "has_sub_stream",
                "height",
                "id",
                "modes",
                "name",
                "nuit",
                "present",
                "problem",
                "state",
                "status",
                "stream",
                "vacances",
                "width"
            ]
        );
    }

    /// Compatibilité : l'état complet d'un serveur de version 1 (sans `cameras`) se lit, et
    /// un champ inconnu (ajouté plus tard) est ignoré.
    #[test]
    fn snapshots_without_cameras_and_with_unknown_fields_still_parse() {
        let snapshot = Snapshot {
            seq: 1,
            server_time: 1.0,
            devices: vec![],
            plan: TextIds(sample_plan()),
            rules: TextIds(sample_rules()),
            rule_runs: vec![],
            pairing_busy: false,
            cameras: vec![camera(CAMERA_ID_MIN, CameraStatus::Online)],
            mode: Some(crate::mode::HomeMode::default()),
        };
        let mut json = serde_json::to_value(&snapshot).unwrap();
        json.as_object_mut().unwrap().remove("cameras");
        let old: Snapshot = serde_json::from_value(json.clone()).unwrap();
        assert!(old.cameras.is_empty());
        // Champ inconnu au niveau de l'état complet, d'une caméra et d'un état de caméra.
        let mut json = serde_json::to_value(&snapshot).unwrap();
        json["futur"] = Value::Bool(true);
        json["cameras"][0]["orientation"] = Value::from(90);
        json["cameras"][0]["status"]["since"] = Value::from(1.5);
        let new: Snapshot = serde_json::from_value(json).unwrap();
        assert_eq!(new, snapshot);
    }

    /// Un client doit survivre aux nouveautés d'un serveur plus récent : événement, état de caméra
    /// et motif d'injoignabilité inconnus sont lus comme `Unknown`, `Unknown` et `Failed`, et le
    /// `seq` de l'événement reste lisible (il faut le compter pour ne pas voir de trou).
    #[test]
    fn unknown_future_variants_are_tolerated() {
        let message: ServerMessage = serde_json::from_str(
            r#"{"type":"event","seq":9,"event":{"type":"recording_started","camera":"1","x":[1]}}"#,
        )
        .unwrap();
        let ServerMessage::Event { seq, event } = message else {
            panic!()
        };
        assert_eq!((seq, &event), (9, &WireEvent::Unknown));
        assert!(event.into_event().is_none());
        let view: CameraView = serde_json::from_value(serde_json::json!({
            "id": CAMERA_ID_MIN.to_string(), "name": "x", "has_sub_stream": false,
            "status": {"state": "asleep", "since": 4}
        }))
        .unwrap();
        assert_eq!(view.status, CameraStatus::Unknown);
        let status: CameraStatus = serde_json::from_value(
            serde_json::json!({"state": "unreachable", "problem": "battery_dead"}),
        )
        .unwrap();
        assert_eq!(
            status,
            CameraStatus::Unreachable {
                problem: CameraProblem::Failed,
                detail: None,
                since: None
            }
        );
    }

    #[test]
    fn the_offline_time_is_optional_on_the_wire() {
        // Un serveur plus ancien n'envoie pas `since` : lu comme inconnu.
        let old: CameraStatus = serde_json::from_value(
            serde_json::json!({"state": "unreachable", "problem": "unreachable", "detail": "x"}),
        )
        .unwrap();
        assert!(matches!(old, CameraStatus::Unreachable { since: None, .. }));
        // Sans heure, rien n'est écrit (un client plus ancien lit exactement ce qu'il lisait).
        let json = serde_json::to_value(&old).unwrap();
        assert!(json.get("since").is_none(), "{json}");
        // Avec : aller-retour, et un client plus ancien, qui ignore les champs inconnus, le lit.
        let new = CameraStatus::Unreachable {
            problem: CameraProblem::Unreachable,
            detail: None,
            since: Some(1_700_000_000),
        };
        let json = serde_json::to_value(&new).unwrap();
        assert_eq!(json["since"], 1_700_000_000u64);
        assert_eq!(serde_json::from_value::<CameraStatus>(json).unwrap(), new);
    }

    #[test]
    fn stream_kind_and_route_helpers() {
        assert_eq!(StreamKind::from_key("sub"), Some(StreamKind::Sub));
        assert_eq!(StreamKind::from_key("x"), None);
        assert_eq!(
            camera_stream_path(CAMERA_ID_MIN + 3, StreamKind::Main),
            format!("/api/cameras/{}/stream?kind=main", CAMERA_ID_MIN + 3)
        );
        assert_eq!(serde_json::to_value(StreamKind::Sub).unwrap(), "sub");
        assert_eq!(
            camera_snapshot_path(CAMERA_ID_MIN + 3),
            format!("/api/cameras/{}/snapshot", CAMERA_ID_MIN + 3)
        );
        assert_eq!(CAMERA_SNAPSHOT_PATH, "/api/cameras/{id}/snapshot");
    }

    /// Ticket n° 8 : un serveur plus ancien n'envoie ni `mode`, ni `emplacement`, ni `modes` ;
    /// un client plus ancien ignore ces champs. Rien ne casse dans un sens comme dans l'autre.
    #[test]
    fn mode_fields_are_optional_on_the_wire() {
        use crate::mode::HomeMode;
        let mut snapshot = Snapshot {
            seq: 1,
            server_time: 1.0,
            devices: vec![],
            plan: TextIds(sample_plan()),
            rules: TextIds(sample_rules()),
            rule_runs: vec![],
            pairing_busy: false,
            cameras: vec![camera(CAMERA_ID_MIN, CameraStatus::Online)],
            mode: Some(HomeMode::Absent),
        };
        let full = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(full["mode"], "absent");
        assert_eq!(full["cameras"][0]["emplacement"], "exterieure");
        assert_eq!(full["cameras"][0]["modes"]["present"], "diffusion");
        let mut old = full.clone();
        old.as_object_mut().unwrap().remove("mode");
        old["cameras"][0]
            .as_object_mut()
            .unwrap()
            .remove("emplacement");
        old["cameras"][0].as_object_mut().unwrap().remove("modes");
        let parsed: Snapshot = serde_json::from_value(old).unwrap();
        snapshot.mode = None;
        assert_eq!(parsed, snapshot, "pas de mode : un serveur sans modes");

        // Un ancien serveur : pas de source ; un ancien client lit le nouveau message sans elle.
        let event = WireEvent::ModeChanged {
            mode: HomeMode::Nuit,
            source: None,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "mode_changed", "mode": "nuit"})
        );
        assert_eq!(serde_json::from_value::<WireEvent>(json).unwrap(), event);
        let with_source = WireEvent::ModeChanged {
            mode: HomeMode::Nuit,
            source: Some(crate::mode::ModeSource::Rule {
                name: "Nuit à 23 h".into(),
            }),
        };
        let json = serde_json::to_value(&with_source).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "mode_changed", "mode": "nuit",
                "source": {"kind": "rule", "name": "Nuit à 23 h"}})
        );
        assert_eq!(
            serde_json::from_value::<WireEvent>(json).unwrap(),
            with_source
        );
        // Une source inconnue (serveur plus récent) ne fait pas perdre le message.
        let newer: WireEvent = serde_json::from_value(serde_json::json!({
            "type": "mode_changed", "mode": "absent", "source": {"kind": "montre"}
        }))
        .unwrap();
        assert_eq!(
            newer,
            WireEvent::ModeChanged {
                mode: HomeMode::Absent,
                source: Some(crate::mode::ModeSource::Other)
            }
        );
        // Conversion vers l'événement interne (journal du client) et retour.
        let internal = event.clone().into_event().unwrap();
        assert!(matches!(
            internal,
            Event::HomeModeChanged {
                mode: HomeMode::Nuit,
                source: None
            }
        ));
        assert_eq!(
            WireEvent::from_event(&internal, &|s| s.to_string()),
            Some(event)
        );
    }

    #[test]
    fn camera_tables_follow_the_placement() {
        use crate::mode::HomeMode;
        use CameraBehavior::*;
        let outdoor = CameraModes::for_placement(CameraPlacement::Exterieure);
        assert_eq!(outdoor, CameraModes::default());
        assert_eq!(
            HomeMode::ALL.map(|m| outdoor.get(m)),
            [Diffusion, Surveillance, Surveillance, Surveillance]
        );
        let indoor = CameraModes::for_placement(CameraPlacement::Interieure);
        assert_eq!(
            HomeMode::ALL.map(|m| indoor.get(m)),
            [Eteinte, Surveillance, Eteinte, Surveillance]
        );
        let mut custom = indoor;
        custom.set(HomeMode::Nuit, Diffusion);
        assert_eq!(custom.get(HomeMode::Nuit), Diffusion);
        assert!(!Eteinte.is_viewable() && Diffusion.is_viewable() && Surveillance.is_viewable());
        // Un tableau partiel (ancien fichier, édition à la main) se complète par l'extérieur.
        let partial: CameraModes = serde_json::from_str(r#"{"nuit":"eteinte"}"#).unwrap();
        assert_eq!(partial.nuit, Eteinte);
        assert_eq!(partial.present, Diffusion);
    }
}
