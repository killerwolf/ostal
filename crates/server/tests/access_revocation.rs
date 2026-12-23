//! Ce qui tombe avec un mot de passe changé ou une connexion coupée : raccourcis, widget et agents
//! d'IA. Le vrai binaire en mode démo, dossier et HOME factices, 127.0.0.1. Les jetons ne sont
//! jamais écrits dans un message d'échec.

mod common;

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use common::*;
use ostal_server::security::agent_tokens;
use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_ostal-server");
const ORIGIN: &str = "https://maison.tailnet-test.ts.net";
const NEW_PASSWORD: &str = "un-autre-mot-de-passe-solide";

/// `user passwd` par la vraie ligne de commande ; rend ce qu'elle affiche.
fn passwd(dir: &Path, username: &str, password: &str) -> String {
    let mut child = Command::new(BIN)
        .args(["user", "passwd", "--username", username])
        .args(["--password-stdin", "--data-dir"])
        .arg(dir)
        .env("HOME", dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{password}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn start(dir: &Path) -> Server {
    Server::start_with(dir, &[("OSTAL_TEST_UNSIGNED_SHORTCUTS", "1")])
}

async fn login_from(client: &Client, password: &str, id: &str) -> String {
    let body = json!({
        "username": USER, "password": password,
        "protocol_version": protocol::wire::PROTOCOL_VERSION,
        "installation": {"id": id, "name": "iPhone", "kind": "browser", "device": "iphone"},
    });
    let r = client
        .request(
            "POST",
            "/api/login",
            None,
            Some(body.to_string().as_bytes()),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["token"].as_str().unwrap().to_string()
}

/// Un jeton de lecture : le script du widget le porte.
async fn widget(client: &Client, session: &str) -> String {
    let r = client
        .send_json(
            "POST",
            "/api/tokens/read/widget",
            session,
            &json!({ "origin": ORIGIN }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let text = r.text();
    // 64 caractères hexadécimaux d'affilée : le jeton.
    let mut run = String::new();
    for c in text.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
            continue;
        }
        if run.len() == 64 {
            break;
        }
        run.clear();
    }
    assert_eq!(run.len(), 64, "pas de jeton dans le script");
    run
}

async fn agent(client: &Client, session: &str, label: &str) -> String {
    let r = client
        .send_json(
            "POST",
            "/api/agents",
            session,
            &json!({"label": label, "scopes": ["read"]}),
        )
        .await;
    assert_eq!(r.status, 201, "création refusée");
    r.json()["token"].as_str().unwrap().to_string()
}

async fn agent_status(client: &Client, token: &str) -> u16 {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    client
        .request_with(
            "POST",
            "/mcp",
            Some(token),
            Some(message.to_string().as_bytes()),
            &[("MCP-Protocol-Version", "2025-11-25")],
        )
        .await
        .status
}

async fn widget_status(client: &Client, token: &str) -> u16 {
    client.get("/api/state", token).await.status
}

fn file(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("serveur").join(name)).unwrap()).unwrap()
}

fn audit_of(dir: &Path, action: &str) -> Vec<Value> {
    let mut lines = Vec::new();
    for f in std::fs::read_dir(dir.join("serveur/audit")).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
        lines.extend(
            text.lines()
                .map(|l| serde_json::from_str::<Value>(l).unwrap())
                .filter(|l| l["action"] == action),
        );
    }
    lines
}

#[test]
fn a_new_password_cuts_the_widget_and_the_agents_whether_the_server_runs_or_not() {
    let dir = temp_dir("acces-mdp");
    let mut server = start(&dir);
    let sdir = dir.join("serveur");
    agent_tokens::set_enabled(&sdir, true).unwrap();
    let client = server.client();
    let rt = runtime();
    let (read, bot) = rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        (
            widget(&client, &phone).await,
            agent(&client, &phone, "Portable").await,
        )
    });
    // Un agent créé depuis Ostal Server (sans connexion) tombe aussi : il est à ce compte.
    let id = file(&dir, "comptes.json")["users"][0]["id"].clone();
    let (_, window) = agent_tokens::add(&sdir, id.as_str().unwrap(), "Fenêtre", 30).unwrap();
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 200);
        assert_eq!(agent_status(&client, &bot).await, 200);
        assert_eq!(agent_status(&client, &window).await, 200);
    });

    // Comptes illisibles : tout est refusé, rien n'est effacé ; réparés, tout remarche.
    let good = std::fs::read(sdir.join("comptes.json")).unwrap();
    std::fs::write(sdir.join("comptes.json"), b"{ abime").unwrap();
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 401);
        assert_eq!(agent_status(&client, &bot).await, 401);
    });
    std::fs::write(sdir.join("comptes.json"), &good).unwrap();
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 200);
        assert_eq!(agent_status(&client, &bot).await, 200);
    });

    // Serveur en marche.
    let said = passwd(&dir, USER, NEW_PASSWORD);
    assert!(
        said.contains("Les raccourcis, le widget et les agents seront à réinstaller"),
        "{said}"
    );
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 401);
        assert_eq!(agent_status(&client, &bot).await, 401);
        assert_eq!(agent_status(&client, &window).await, 401);
    });
    assert_eq!(file(&dir, "agents.json")["agents"], json!([]));

    // De nouveaux accès, avec le nouveau mot de passe, marchent.
    let (read, bot) = rt.block_on(async {
        let phone = login_from(&client, NEW_PASSWORD, "iphone-a-001").await;
        assert_eq!(
            client.get("/api/tokens", &phone).await.json()["items"],
            json!([])
        );
        let new = (
            widget(&client, &phone).await,
            agent(&client, &phone, "Portable").await,
        );
        assert_eq!(widget_status(&client, &new.0).await, 200);
        assert_eq!(agent_status(&client, &new.1).await, 200);
        new
    });

    // Serveur arrêté : coupés au redémarrage, et effacés du disque.
    assert!(server.terminate().success());
    passwd(&dir, USER, PASSWORD);
    let server = start(&dir);
    let client = server.client();
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 401);
        assert_eq!(agent_status(&client, &bot).await, 401);
    });
    assert_eq!(file(&dir, "jetons.json")["tokens"], json!([]));
}

/// Les fichiers d'avant les époques et les liens : rien ne disparaît à la mise à jour.
#[test]
fn files_written_before_this_version_keep_every_access() {
    let dir = temp_dir("acces-ancien");
    let mut server = start(&dir);
    let sdir = dir.join("serveur");
    agent_tokens::set_enabled(&sdir, true).unwrap();
    let client = server.client();
    let rt = runtime();
    let (phone, read, bot) = rt.block_on(async {
        let phone = login_from(&client, PASSWORD, "iphone-a-001").await;
        let read = widget(&client, &phone).await;
        let bot = agent(&client, &phone, "Portable").await;
        (phone, read, bot)
    });
    assert!(server.terminate().success());
    for (name, list, fields) in [
        ("comptes.json", "users", &["access_epoch"][..]),
        ("jetons.json", "tokens", &["epoch"][..]),
        ("agents.json", "agents", &["epoch", "connection_id"][..]),
    ] {
        let mut old = file(&dir, name);
        for item in old[list].as_array_mut().unwrap() {
            for field in fields {
                assert!(
                    item.as_object_mut().unwrap().remove(*field).is_some(),
                    "{name} : {field}"
                );
            }
        }
        std::fs::write(sdir.join(name), old.to_string()).unwrap();
    }
    let server = start(&dir);
    let client = server.client();
    rt.block_on(async {
        assert_eq!(client.get("/api/state", &phone).await.status, 200);
        assert_eq!(widget_status(&client, &read).await, 200);
        assert_eq!(agent_status(&client, &bot).await, 200);
    });
    passwd(&dir, USER, NEW_PASSWORD);
    rt.block_on(async {
        assert_eq!(widget_status(&client, &read).await, 401);
        assert_eq!(agent_status(&client, &bot).await, 401);
    });
}

#[test]
fn cutting_a_phone_cuts_its_agents_and_a_cut_that_cannot_be_written_says_so() {
    let dir = temp_dir("acces-coupe");
    let server = start(&dir);
    let sdir = dir.join("serveur");
    agent_tokens::set_enabled(&sdir, true).unwrap();
    let client = server.client();
    let rt = runtime();
    let cut = |token: String, id: &'static str| {
        let client = &client;
        async move {
            client
                .request(
                    "DELETE",
                    &format!("/api/me/installations/{id}"),
                    Some(&token),
                    None,
                )
                .await
                .status
        }
    };
    let id = file(&dir, "comptes.json")["users"][0]["id"].clone();
    rt.block_on(async {
        let lost = login_from(&client, PASSWORD, "iphone-a-001").await;
        let mac = login_from(&client, PASSWORD, "mac-hamdi-01").await;
        let read = widget(&client, &lost).await;
        let from_lost = agent(&client, &lost, "Du téléphone").await;
        let from_mac = agent(&client, &mac, "Du Mac").await;
        let (_, window) = agent_tokens::add(&sdir, id.as_str().unwrap(), "Fenêtre", 30).unwrap();

        // Dossier en lecture seule (comme un disque plein) : l'erreur se dit, le téléphone est
        // refusé tout de suite, et reste dans la liste pour recommencer.
        std::fs::set_permissions(&sdir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = cut(mac.clone(), "iphone-a-001").await;
        let still = client.get("/api/me/installations", &mac).await.json();
        let phone_now = client.get("/api/state", &lost).await.status;
        std::fs::set_permissions(&sdir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(refused, 500);
        assert_eq!(phone_now, 401);
        assert_eq!(still["connections"].as_array().unwrap().len(), 2, "{still}");
        // Les accès non effacés marchent encore : c'est bien pour cela que l'erreur est dite.
        assert_eq!(agent_status(&client, &from_lost).await, 200);

        // Recommencer coupe tout.
        assert_eq!(cut(mac.clone(), "iphone-a-001").await, 204);
        assert_eq!(widget_status(&client, &read).await, 401);
        assert_eq!(agent_status(&client, &from_lost).await, 401);
        assert_eq!(agent_status(&client, &from_mac).await, 200);
        assert_eq!(agent_status(&client, &window).await, 200);
        assert_eq!(cut(mac.clone(), "iphone-a-001").await, 404);
    });
    let gone = audit_of(&dir, "agent_revoked");
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert_eq!(gone[0]["target"], "Du téléphone");
    let cuts: Vec<String> = audit_of(&dir, "connection_cut")
        .iter()
        .map(|l| l["result"].as_str().unwrap_or("ok").to_string())
        .collect();
    assert_eq!(cuts, ["error", "ok"]);
}
