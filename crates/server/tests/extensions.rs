//! Les extensions, de bout en bout : le vrai binaire en mode `--demo` (dont la météo est fictive :
//! **aucun appel réseau**), dossier jetable, 127.0.0.1. Éteintes par défaut ; réglées seulement sur
//! le Mac (ici : `extensions.json` écrit avant le démarrage), montrées et pilotées par l'API, jamais
//! réglées par elle ; aucun secret ni identifiant renvoyé, fichiers privés.

mod common;

use serde_json::json;

use common::{temp_dir, Server};

fn audit_text(dir: &std::path::Path) -> String {
    let mut out = String::new();
    if let Ok(entries) = std::fs::read_dir(dir.join("serveur/audit")) {
        for file in entries.flatten() {
            out.push_str(&std::fs::read_to_string(file.path()).unwrap_or_default());
        }
    }
    out
}

/// Écrit `serveur/extensions.json` avant le démarrage : ce qu'Ostal Server, sur le Mac, aurait réglé.
fn seed(dir: &std::path::Path, extensions: serde_json::Value) {
    std::fs::create_dir_all(dir.join("serveur")).unwrap();
    std::fs::write(
        dir.join("serveur/extensions.json"),
        serde_json::to_vec(&json!({"version": 1, "extensions": extensions})).unwrap(),
    )
    .unwrap();
}

/// Les routes qui réglaient les extensions : refusées à tous, avec la phrase qui renvoie au Mac.
async fn assert_settings_refused(client: &common::Client, token: &str, id: &str) {
    for body in [
        json!({}),
        json!({"enabled": true}),
        json!({"enabled": false}),
        json!({"config": {}}),
        json!({"secrets": {"password": "x"}}),
        json!({"nope": 1}),
    ] {
        let r = client
            .send_json("PUT", &format!("/api/extensions/{id}"), token, &body)
            .await;
        assert_eq!(r.status, 403, "{id} {body} {}", r.text());
        assert!(
            r.text().contains("Ostal Server, sur le Mac"),
            "{}",
            r.text()
        );
    }
}

#[test]
fn weather_is_off_by_default_and_is_set_only_on_the_mac() {
    // Éteinte par défaut ; rien ne la règle par l'API.
    let dir = temp_dir("extensions-weather-off");
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let list = client.get("/api/extensions", &token).await;
        assert_eq!(list.status, 200, "{}", list.text());
        let weather = &list.json()["extensions"][0];
        assert_eq!(weather["id"], "weather");
        assert_eq!(weather["enabled"], false);
        assert!(weather["disclosure"]
            .as_str()
            .unwrap()
            .contains("Open-Meteo"));
        let off = client.get("/api/weather", &token).await.json();
        assert_eq!(off["enabled"], false);
        assert!(off["reading"].is_null());
        assert_eq!(off["hourly"], json!([]), "éteinte : aucune série");

        assert_settings_refused(&client, &token, "weather").await;
        // La recherche de lieu passe par le Mac : aucun appel d'ici.
        let r = client
            .get("/api/extensions/weather/search?q=Lyon", &token)
            .await;
        assert_eq!(r.status, 403, "{}", r.text());
        assert!(r.text().contains("Ostal Server, sur le Mac"));
        // Une extension inconnue reste inconnue.
        let r = client
            .send_json("PUT", "/api/extensions/inconnue", &token, &json!({}))
            .await;
        assert_eq!(r.status, 404, "{}", r.text());
        let after = client.get("/api/extensions/weather", &token).await.json();
        assert_eq!(after["enabled"], false);

        // Sans jeton : refusé.
        let r = client.request("GET", "/api/extensions", None, None).await;
        assert_eq!(r.status, 401);
    });
    assert!(
        !dir.join("serveur/extensions.json").exists(),
        "rien d'écrit"
    );
    drop(server);

    // Réglée sur le Mac (lieu choisi) : l'app web la montre, sans pouvoir la changer.
    let dir = temp_dir("extensions-weather-on");
    seed(
        &dir,
        json!({"weather": {"enabled": true,
            "config": {"place": {"name": "Lyon", "latitude": 45.75, "longitude": 4.85}}}}),
    );
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let mut now = serde_json::Value::Null;
        for _ in 0..100 {
            now = client.get("/api/weather", &token).await.json();
            if now["reading"]["temperature"].is_number() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(now["enabled"], true);
        assert_eq!(now["place"], "Lyon");
        assert!(now["reading"]["temperature"].is_number(), "{now}");
        assert!(now["reading"]["humidity"].is_number());
        assert!(now["reading"]["pressure"].is_number());
        assert_eq!(now["failing"], false);
        // La série horaire (démonstration) : paires [t, °C] triées, passées, 7 jours ; absente du
        // relevé, de la liste des extensions et de leur statut.
        let hourly = now["hourly"].as_array().unwrap();
        assert_eq!(hourly.len(), 168, "{now}");
        let pairs: Vec<(f64, f64)> = hourly
            .iter()
            .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
            .collect();
        assert!(pairs.windows(2).all(|w| w[0].0 < w[1].0), "triée par t");
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        assert!(pairs
            .iter()
            .all(|(t, _)| *t <= clock && *t > clock - 7.0 * 86400.0 - 3600.0));
        assert!(now["reading"].get("hourly").is_none());
        let list = client.get("/api/extensions", &token).await.text();
        assert!(
            !list.contains("hourly"),
            "pas dans le statut des extensions"
        );
        assert_settings_refused(&client, &token, "weather").await;
        let still = client.get("/api/weather", &token).await.json();
        assert_eq!(still["enabled"], true);
        assert_eq!(still["place"], "Lyon");
    });
    let file = std::fs::read_to_string(dir.join("serveur/extensions.json")).unwrap();
    assert!(
        file.contains("Lyon") && file.contains("\"enabled\":true"),
        "{file}"
    );
}

/// Les volets Somfy en démonstration (cloud fictif : **aucun appel réseau**) : réglés sur le Mac
/// (compte gardé avant le démarrage), montrés et pilotés par l'API, jamais réglés par elle.
#[test]
fn somfy_shutters_are_shown_and_driven_but_set_only_on_the_mac() {
    let dir = temp_dir("extensions-somfy");
    seed(
        &dir,
        json!({"somfy": {"enabled": true,
            "config": {"email": "sam@example.org", "exposed": null},
            "secrets": {"password": "a\"b\\c"}}}),
    );
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let somfy_devices = |state: &serde_json::Value| -> Vec<serde_json::Value> {
            state["devices"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["device"]["vendor"] == "Somfy")
                .cloned()
                .collect()
        };

        // La liste est lue au démarrage : les volets arrivent.
        let mut shutters = Vec::new();
        for _ in 0..100 {
            shutters = somfy_devices(&client.get("/api/state", &token).await.json());
            if shutters.len() == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let names: Vec<_> = shutters
            .iter()
            .map(|d| d["device"]["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, ["Volet de la véranda", "Volet du garage"]);
        let state = client.get("/api/state", &token).await.json();
        common::assert_no_big_numbers(&state);
        let first = &shutters[0];
        assert_eq!(first["device"]["caps"]["cover"], true);
        assert_eq!(first["device"]["caps"]["cover_position"], false);
        assert_eq!(first["status"]["state"], "online");
        assert!(
            first["latest"].as_array().unwrap().is_empty(),
            "jamais commandé"
        );
        let id = first["device"]["node_id"].as_str().unwrap().to_string();
        let id_num: u64 = id.parse().unwrap();
        assert!(protocol::events::is_extension_id(id_num));

        // L'état, visible de tous ; ni l'identifiant, ni le choix, ni une adresse, ni le secret.
        let list = client.get("/api/extensions", &token).await.text();
        let shown = client.get("/api/extensions/somfy", &token).await;
        assert_eq!(shown.json()["status"]["state"], "ok");
        assert_eq!(shown.json()["status"]["devices"], 2);
        assert_eq!(shown.json()["secrets"][0]["set"], true);
        for text in [&list, &shown.text()] {
            assert!(!text.contains("sam@example.org"), "{text}");
            assert!(!text.contains("rts://"), "{text}");
            assert!(!text.contains("a\\\"b"), "{text}");
        }

        // Rien ne la règle par l'API : ni PUT, ni la liste des appareils, ni « Actualiser ».
        assert_settings_refused(&client, &token, "somfy").await;
        for (method, path) in [
            ("GET", "/api/extensions/somfy/devices"),
            ("POST", "/api/extensions/somfy/refresh"),
        ] {
            let r = client.request(method, path, Some(&token), None).await;
            assert_eq!(r.status, 403, "{path} {}", r.text());
            assert!(r.text().contains("Ostal Server, sur le Mac"));
        }
        assert_eq!(
            somfy_devices(&client.get("/api/state", &token).await.json()).len(),
            2
        );

        // Un ordre : fermer ; l'état montré est ce dernier ordre. Ni arrêt ni pourcentage.
        let mut ws = client
            .ws(&token, protocol::wire::PROTOCOL_VERSION)
            .await
            .unwrap();
        let r = client
            .send_json(
                "POST",
                &format!("/api/devices/{id}/cover"),
                &token,
                &json!({"command": "Close"}),
            )
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        // Le vrai résultat de l'ordre revient, par son numéro.
        let command = r.json()["command"].clone();
        let done = common::wait_event(
            &mut ws,
            "command_result",
            std::time::Duration::from_secs(30),
            |e| e["command"] == command,
        )
        .await;
        assert_eq!(done["event"]["ok"], true, "{done}");
        for bad in [json!("Stop"), json!({"Position": 40})] {
            let r = client
                .send_json(
                    "POST",
                    &format!("/api/devices/{id}/cover"),
                    &token,
                    &json!({"command": bad}),
                )
                .await;
            assert_eq!(r.status, 400, "{}", r.text());
        }
        let state = client.get("/api/state", &token).await.json();
        let after = &somfy_devices(&state)[0];
        assert_eq!(after["latest"][0]["metric"], "position");
        assert_eq!(after["latest"][0]["value"], 0.0);
        // Un volet d'extension ne s'oublie pas : il se règle dans l'extension.
        let r = client
            .send_json("DELETE", &format!("/api/devices/{id}"), &token, &json!({}))
            .await;
        assert_eq!(r.status, 400, "{}", r.text());

        // Une automatisation commande le volet (« Tester » la règle) : l'ordre passe par le hub.
        let mut rules = client.get("/api/rules", &token).await.json();
        let rule_id = rules["rules"][0]["id"].clone();
        rules["rules"][0]["actions"] =
            json!([{"type": "SetCover", "node_id": id, "command": "Open"}]);
        let r = client.send_json("PUT", "/api/rules", &token, &rules).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let r = client
            .request(
                "POST",
                &format!("/api/rules/{}/test", rule_id.as_str().unwrap()),
                Some(&token),
                None,
            )
            .await;
        assert_eq!(r.status, 202, "{}", r.text());
        let mut opened = false;
        for _ in 0..100 {
            let state = client.get("/api/state", &token).await.json();
            if somfy_devices(&state)[0]["latest"][0]["value"] == 100.0 {
                opened = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(opened, "la règle n'a pas ouvert le volet");

        // Le plan : une fenêtre équipée du volet.
        let mut plan = client.get("/api/plan", &token).await.json();
        plan["floors"][0]["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "900", "kind": {"type": "Decor", "symbol": "Window", "label": "Fenêtre"},
                "x": 1.0, "y": 1.0, "rotation": 0.0
            }));
        plan["shutters"] = json!([{"id": "900", "node_id": id}]);
        let r = client.send_json("PUT", "/api/plan", &token, &plan).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let plan = client.get("/api/plan", &token).await.json();
        assert_eq!(plan["shutters"], json!([{"id": "900", "node_id": id}]));
        // Un lien vers un volet hors plage est refusé.
        let mut bad = plan.clone();
        bad["shutters"] = json!([{"id": "900", "node_id": "5"}]);
        let r = client.send_json("PUT", "/api/plan", &token, &bad).await;
        assert_eq!(r.status, 400, "{}", r.text());
    });

    // Fichiers privés ; le journal d'audit ne dit aucune valeur.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("serveur/somfy.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Rien n'a été réglé par l'API : aucune ligne de réglage au journal d'audit, aucune valeur.
    let audit = audit_text(&dir);
    assert!(!audit.contains("extension_setting"), "{audit}");
    for value in ["sam@example.org", "a\\\"b", "rts://"] {
        assert!(!audit.contains(value), "{value} au journal :\n{audit}");
    }
    assert!(!server.log().contains("sam@example.org"));
    assert!(!server.log().contains("rts://"));
}

#[test]
fn the_bbox_is_read_only_for_accounts_and_its_password_is_never_shown() {
    let dir = temp_dir("extensions-bbox");
    // Une box déjà réglée sur le Mac (activée, mot de passe), avant le démarrage : la démonstration
    // a une box fictive, aucun réseau.
    std::fs::create_dir_all(dir.join("serveur")).unwrap();
    std::fs::write(
        dir.join("serveur/extensions.json"),
        r#"{"version":1,"extensions":{"bbox":{"enabled":true,"config":{"url":"http://demo.invalid"},"secrets":{"password":"MOT-DE-PASSE-DE-LA-BOX"}}}}"#,
    )
    .unwrap();
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let bbox = |list: &serde_json::Value| {
            list["extensions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == "bbox")
                .unwrap()
                .clone()
        };
        // La présence voit la box ; l'extension dit ce qui ne sort pas et son état, sans secret.
        let list = client.get("/api/extensions", &token).await;
        assert!(!list.text().contains("MOT-DE-PASSE"), "{}", list.text());
        let view = bbox(&list.json());
        assert_eq!(view["enabled"], true);
        assert!(view["disclosure"].as_str().unwrap().contains("Internet"));
        assert_eq!(view["secrets"][0]["key"], "password");
        assert_eq!(view["secrets"][0]["set"], true);
        let phones = client.get("/api/wifi/phones", &token).await.json();
        assert_eq!(phones["linked"], true);
        assert_eq!(phones["box_link"], "ok", "{phones}");

        // Aucun compte ne change l'adresse, le mot de passe ou l'interrupteur de la box : refusé,
        // avec la phrase qui renvoie vers Ostal Server, et rien ne bouge.
        for body in [
            json!({}),
            json!({"enabled": false}),
            json!({"config": {"url": "http://autre.example"}}),
            json!({"secrets": {"password": "AUTRE-MOT-DE-PASSE"}}),
            json!({"secrets": {"password": null}}),
        ] {
            let r = client
                .send_json("PUT", "/api/extensions/bbox", &token, &body)
                .await;
            assert_eq!(r.status, 403, "{body} {}", r.text());
            assert!(
                r.text().contains("Ostal Server, sur le Mac"),
                "{}",
                r.text()
            );
        }
        let after = bbox(&client.get("/api/extensions", &token).await.json());
        assert_eq!(after["enabled"], true);
        assert_eq!(after["secrets"][0]["set"], true);
        assert_eq!(
            client.get("/api/wifi/phones", &token).await.json()["box_link"],
            "ok"
        );
    });
    // Le mot de passe n'est que dans le fichier privé des extensions : ni au journal d'audit ni à
    // celui du serveur, et personne ne l'a changé.
    let file = std::fs::read_to_string(dir.join("serveur/extensions.json")).unwrap();
    assert!(file.contains("MOT-DE-PASSE-DE-LA-BOX") && !file.contains("AUTRE-MOT-DE-PASSE"));
    assert!(!audit_text(&dir).contains("MOT-DE-PASSE"));
    assert!(!server.log().contains("MOT-DE-PASSE"));
}

/// L'électricité (Linky) en démonstration (Conso API fictif : **aucun appel réseau**) : éteinte, rien
/// à montrer ; réglée sur le Mac (compteur et jeton gardés avant le démarrage), ses relevés sont lus
/// par `GET /api/energy`, sans jamais le numéro du compteur ni le jeton, et rien ne la règle par
/// l'API.
#[test]
fn linky_is_read_only_and_never_shows_the_meter_or_the_token() {
    const PRM: &str = "12345678901234";
    let dir = temp_dir("extensions-linky-off");
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let off = client.get("/api/energy", &token).await;
        assert_eq!(off.status, 200, "{}", off.text());
        let e = &off.json()["electricity"];
        assert_eq!(e["enabled"], false);
        assert_eq!(e["state"], "off");
        assert_eq!(e["daily"], json!([]));
        assert!(e["yesterday"].is_null());
        // La température dehors jour par jour : rien tant que la Météo est éteinte.
        assert_eq!(
            off.json()["outside"],
            json!({"enabled": false, "daily": []})
        );
        assert_settings_refused(&client, &token, "linky").await;
        let r = client.request("GET", "/api/energy", None, None).await;
        assert_eq!(r.status, 401);
    });
    drop(server);

    let dir = temp_dir("extensions-linky-on");
    seed(
        &dir,
        json!({"linky": {"enabled": true, "config": {"prm": PRM},
            "secrets": {"token": "aaa.JETON-SECRET.zzz"}}}),
    );
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let mut now = serde_json::Value::Null;
        for _ in 0..100 {
            now = client.get("/api/energy", &token).await.json();
            if now["electricity"]["yesterday"]["kwh"].is_number() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let e = &now["electricity"];
        assert_eq!(e["enabled"], true);
        assert_eq!(e["state"], "ok", "{now}");
        assert!(e["yesterday"]["kwh"].as_f64().unwrap() > 0.0);
        let daily = e["daily"].as_array().unwrap();
        assert!(daily.len() >= 30, "{}", daily.len());
        assert!(daily
            .windows(2)
            .all(|w| w[0][0].as_str() < w[1][0].as_str()));
        let text = now.to_string();
        assert!(!text.contains(PRM) && !text.contains("JETON"), "{text}");
        let list = client.get("/api/extensions", &token).await.text();
        assert!(
            !list.contains(PRM) && !list.contains("JETON-SECRET"),
            "{list}"
        );
        assert!(list.contains("Conso API"));
        assert_settings_refused(&client, &token, "linky").await;
        let still = client.get("/api/energy", &token).await.json();
        assert_eq!(still["electricity"]["enabled"], true);
    });
    let state = std::fs::read_to_string(dir.join("serveur/linky.json")).unwrap();
    assert!(!state.contains(PRM) && !state.contains("JETON"), "{state}");
    assert!(!audit_text(&dir).contains("JETON"));
    assert!(!server.log().contains(PRM) && !server.log().contains("JETON"));
}

/// Le gaz (GRDF) en démonstration (espace client GRDF fictif : **aucun appel réseau**) : éteint,
/// rien à montrer ; réglé sur le Mac (compte gardé avant le démarrage), ses relevés sont lus par
/// `GET /api/energy` à côté de l'électricité, sans jamais l'identifiant, le PCE ni le mot de passe,
/// et rien ne le règle par l'API (403).
#[test]
fn gazpar_is_read_only_and_never_shows_the_account() {
    const LOGIN: &str = "personne@exemple.invalid";
    const PCE: &str = "01234567890123";
    let dir = temp_dir("extensions-gazpar-off");
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let off = client.get("/api/energy", &token).await;
        assert_eq!(off.status, 200, "{}", off.text());
        let g = &off.json()["gas"];
        assert_eq!(g["enabled"], false);
        assert_eq!(g["state"], "off");
        assert_eq!(g["daily"], json!([]));
        assert_eq!(g["volume"], json!([]));
        assert!(g["yesterday"].is_null() && g["latest"].is_null());
        assert_eq!(off.json()["electricity"]["state"], "off");
        assert_settings_refused(&client, &token, "gazpar").await;
    });
    drop(server);

    let dir = temp_dir("extensions-gazpar-on");
    seed(
        &dir,
        json!({"gazpar": {"enabled": true, "config": {"login": LOGIN, "pce": PCE},
            "secrets": {"password": "MOT-DE-PASSE-GRDF"}}}),
    );
    let server = Server::start(&dir);
    let client = server.client();
    common::runtime().block_on(async {
        let token = client.login().await;
        let mut now = serde_json::Value::Null;
        for _ in 0..100 {
            now = client.get("/api/energy", &token).await.json();
            if now["gas"]["yesterday"]["kwh"].is_number() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let g = &now["gas"];
        assert_eq!(g["enabled"], true);
        assert_eq!(g["state"], "ok", "{now}");
        assert!(g["yesterday"]["kwh"].as_f64().unwrap() > 0.0);
        assert!(g["yesterday"]["m3"].as_f64().unwrap() > 0.0);
        let daily = g["daily"].as_array().unwrap();
        assert!(daily.len() >= 365, "{}", daily.len());
        assert_eq!(g["volume"].as_array().unwrap().len(), daily.len());
        let text = now.to_string();
        assert!(
            !text.contains(LOGIN) && !text.contains(PCE) && !text.contains("MOT-DE-PASSE"),
            "{text}"
        );
        let list = client.get("/api/extensions", &token).await.text();
        assert!(
            !list.contains("exemple.invalid") && !list.contains("MOT-DE-PASSE"),
            "{list}"
        );
        assert!(list.contains("monespace.grdf.fr"));
        assert_settings_refused(&client, &token, "gazpar").await;
    });
    let state = std::fs::read_to_string(dir.join("serveur/gazpar.json")).unwrap();
    assert!(
        !state.contains(LOGIN) && !state.contains(PCE) && !state.contains("MOT-DE-PASSE"),
        "{state}"
    );
    assert!(!audit_text(&dir).contains("MOT-DE-PASSE"));
    let log = server.log();
    assert!(
        !log.contains(LOGIN) && !log.contains(PCE) && !log.contains("MOT-DE-PASSE"),
        "{log}"
    );
}
