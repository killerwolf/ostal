//! Tests d'intégration : comptes nominatifs. Migration du compte unique de la 2.0.0 (données
//! factices à sa forme), commandes `user …` pendant que le serveur tourne, sessions coupées par
//! utilisateur.

mod common;

use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

use common::*;
use ostal_server::security::account;
use sha2::{Digest, Sha256};

const BIN: &str = env!("CARGO_BIN_EXE_ostal-server");
const LEGACY_ID: &str = "00112233445566778899aabbccddeeff";
const OLD_TOKEN: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
const SAM_PASSWORD: &str = "le-mot-de-passe-de-sam";

/// Lance `ostal-server user …` (mot de passe par l'entrée standard quand il y en a un).
fn user(dir: &Path, args: &[&str], password: Option<&str>) -> (ExitStatus, String) {
    let mut command = Command::new(BIN);
    command.arg("user").args(args);
    if password.is_some() {
        command.arg("--password-stdin");
    }
    let mut child = command
        .arg("--data-dir")
        .arg(dir)
        .env("HOME", dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(p) = password {
        writeln!(stdin, "{p}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status, text)
}

/// Un dossier de données à la forme de la 2.0.0 : `compte.json` et une session ouverte
/// (`account_id`, pas d'époque), sans `comptes.json`. Tout est factice.
fn legacy_dir(tag: &str) -> std::path::PathBuf {
    let dir = temp_dir(tag);
    let scratch = temp_dir(&format!("{tag}-scratch"));
    account::create(&scratch, "Hamdi", PASSWORD, false).unwrap();
    let scratch_file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(scratch.join("comptes.json")).unwrap()).unwrap();
    let hash = scratch_file["users"][0]["password_hash"].as_str().unwrap();
    let serveur = dir.join("serveur");
    std::fs::create_dir_all(&serveur).unwrap();
    std::fs::write(
        serveur.join("compte.json"),
        serde_json::json!({
            "version": 1, "id": LEGACY_ID, "username": "Hamdi",
            "password_hash": hash, "created": 1_700_000_000.0,
        })
        .to_string(),
    )
    .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    std::fs::write(
        serveur.join("sessions.json"),
        serde_json::json!({ "sessions": [{
            "id": hex::encode(Sha256::digest(OLD_TOKEN.as_bytes())),
            "account_id": LEGACY_ID,
            "created": now, "last_used": now,
            "expires": now + 86_400.0, "max_expires": now + 90.0 * 86_400.0,
        }]})
        .to_string(),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(scratch);
    dir
}

#[test]
fn a_2_0_0_data_folder_keeps_working_and_the_account_becomes_the_first_user() {
    let dir = legacy_dir("accounts-legacy");
    let legacy_before = std::fs::read(dir.join("serveur/compte.json")).unwrap();
    let server = Server::start(&dir);
    let client = server.client();

    runtime().block_on(async {
        // La session de la 2.0.0 marche telle quelle, et le mot de passe aussi.
        assert_eq!(client.get("/api/state", OLD_TOKEN).await.status, 200);
        // Et le compte est administrateur, avec tous ses droits.
        assert_eq!(client.get("/api/me", OLD_TOKEN).await.json()["admin"], true);
        assert_ne!(client.get("/api/export", OLD_TOKEN).await.status, 403);
        // Elle apparaît comme une « connexion inconnue » : aucune installation dans l'ancien fichier.
        let resp = client.get("/api/me/installations", OLD_TOKEN).await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let list = resp.json()["connections"].as_array().unwrap().clone();
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0]["unknown"], true);
        assert_eq!(
            client.login_as("Hamdi", PASSWORD, PROTOCOL).await.status,
            200
        );
        assert_eq!(
            client.login_as("hamdi", PASSWORD, PROTOCOL).await.status,
            200
        );
        assert_eq!(
            client
                .login_as("hamdi", "mauvais-mot-de-passe", PROTOCOL)
                .await
                .status,
            401
        );
    });
    // Migration non destructive : l'ancien fichier est intact, le nouveau est à côté.
    assert_eq!(
        std::fs::read(dir.join("serveur/compte.json")).unwrap(),
        legacy_before
    );
    let users: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("serveur/comptes.json")).unwrap()).unwrap();
    assert_eq!(users["users"].as_array().unwrap().len(), 1);
    assert_eq!(users["users"][0]["id"], LEGACY_ID);
    assert_eq!(users["users"][0]["role"], "admin");

    // Redémarrage : la même session est toujours valable, rien n'est refait.
    drop(server);
    let again = Server::start(&dir);
    runtime().block_on(async {
        assert_eq!(
            again.client().get("/api/state", OLD_TOKEN).await.status,
            200
        );
    });
    assert_eq!(
        std::fs::read(dir.join("serveur/compte.json")).unwrap(),
        legacy_before
    );
}

#[test]
fn user_commands_act_on_a_running_server_and_cut_only_that_users_sessions() {
    let dir = temp_dir("accounts-cli");
    let server = Server::start(&dir);
    let client = server.client();

    let (status, text) = user(
        &dir,
        &["add", "--username", "sam", "--display-name", "Sam"],
        Some(SAM_PASSWORD),
    );
    assert!(status.success(), "{text}");
    let (status, text) = user(&dir, &["add", "--username", "SAM"], Some(SAM_PASSWORD));
    assert!(!status.success() && text.contains("déjà pris"), "{text}");
    let (status, text) = user(&dir, &["list"], None);
    assert!(status.success(), "{text}");
    assert!(
        text.contains("hamdi") && text.contains("sam") && text.contains("Sam"),
        "{text}"
    );
    assert!(
        !text.contains("argon2") && !text.contains(SAM_PASSWORD),
        "{text}"
    );

    runtime().block_on(async {
        let hamdi = client.login().await;
        let resp = client.login_as("sam", SAM_PASSWORD, PROTOCOL).await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let sam = resp.json()["token"].as_str().unwrap().to_string();
        assert_eq!(client.get("/api/state", &sam).await.status, 200);

        // Nouveau mot de passe de Sam : ses sessions tombent tout de suite, pas celles de Hamdi.
        let (status, text) = user(
            &dir,
            &["passwd", "--username", "sam"],
            Some("un-nouveau-mot-de-passe"),
        );
        assert!(status.success(), "{text}");
        assert_eq!(client.get("/api/state", &sam).await.status, 401);
        assert_eq!(client.get("/api/state", &hamdi).await.status, 200);
        assert_eq!(
            client.login_as("sam", SAM_PASSWORD, PROTOCOL).await.status,
            401
        );
        let resp = client
            .login_as("sam", "un-nouveau-mot-de-passe", PROTOCOL)
            .await;
        assert_eq!(resp.status, 200, "{}", resp.text());
        let sam = resp.json()["token"].as_str().unwrap().to_string();

        // Désactivation : sessions coupées, connexion refusée, la maison reste à Hamdi.
        let (status, text) = user(&dir, &["disable", "--username", "sam"], None);
        assert!(status.success(), "{text}");
        assert_eq!(client.get("/api/state", &sam).await.status, 401);
        assert_eq!(
            client
                .login_as("sam", "un-nouveau-mot-de-passe", PROTOCOL)
                .await
                .status,
            401
        );
        assert_eq!(client.get("/api/state", &hamdi).await.status, 200);

        // Le dernier compte actif ne se désactive pas.
        let (status, text) = user(&dir, &["disable", "--username", "hamdi"], None);
        assert!(
            !status.success() && text.contains("dernier compte actif"),
            "{text}"
        );
        assert_eq!(client.get("/api/state", &hamdi).await.status, 200);

        // Réactivation : on peut se reconnecter ; l'ancienne session, elle, ne revient pas.
        let (status, text) = user(&dir, &["enable", "--username", "sam"], None);
        assert!(status.success(), "{text}");
        assert_eq!(client.get("/api/state", &sam).await.status, 401);
        assert_eq!(
            client
                .login_as("sam", "un-nouveau-mot-de-passe", PROTOCOL)
                .await
                .status,
            200
        );
    });
    let log = server.log();
    assert!(!log.contains(SAM_PASSWORD) && !log.contains("un-nouveau-mot-de-passe"));
}

#[test]
fn sessions_cut_while_the_server_was_stopped_stay_cut_after_restart() {
    let dir = temp_dir("accounts-stopped");
    let mut server = Server::start(&dir);
    let token = runtime().block_on(async { server.client().login().await });
    let (status, text) = user(&dir, &["add", "--username", "sam"], Some(SAM_PASSWORD));
    assert!(status.success(), "{text}");
    let sam = runtime().block_on(async {
        let resp = server
            .client()
            .login_as("sam", SAM_PASSWORD, PROTOCOL)
            .await;
        resp.json()["token"].as_str().unwrap().to_string()
    });
    server.terminate();
    drop(server);
    let (status, text) = user(
        &dir,
        &["passwd", "--username", "sam"],
        Some("encore-un-mot-de-passe"),
    );
    assert!(status.success(), "{text}");
    let server = Server::start(&dir);
    runtime().block_on(async {
        let client = server.client();
        assert_eq!(client.get("/api/state", &sam).await.status, 401);
        assert_eq!(client.get("/api/state", &token).await.status, 200);
    });
}

#[test]
fn the_user_commands_give_and_show_the_roles() {
    let dir = temp_dir("roles-cli");
    account::create(
        &ostal_server::security::server_dir(&dir).unwrap(),
        "Hamdi",
        PASSWORD,
        false,
    )
    .unwrap();
    let ok = |args: &[&str], password: Option<&str>| {
        let (status, text) = user(&dir, args, password);
        assert!(status.success(), "{args:?} : {text}");
        text
    };
    let (sam, lea) = (["--username", "sam"], ["--username", "lea"]);
    assert!(ok(&["add", sam[0], sam[1]], Some(SAM_PASSWORD)).contains("membre"));
    assert!(ok(&["add", lea[0], lea[1], "--admin"], Some(SAM_PASSWORD)).contains("administrateur"));
    let list = ok(&["list"], None);
    let role = |who: &str| {
        let line = list.lines().find(|l| l.starts_with(who)).unwrap();
        line.rsplit('\t').next().unwrap().to_string()
    };
    assert_eq!(
        [role("Hamdi"), role("sam"), role("lea")],
        ["administrateur", "membre", "administrateur"]
    );
    ok(&["demote", lea[0], lea[1]], None);
    let (status, text) = user(&dir, &["demote", "--username", "Hamdi"], None);
    assert!(
        !status.success() && text.contains("dernier administrateur"),
        "{text}"
    );
    ok(&["promote", sam[0], sam[1]], None);
    ok(&["demote", "--username", "Hamdi"], None);
    let audit: String = std::fs::read_dir(dir.join("serveur/audit"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(audit.matches("role_changed").count(), 3, "{audit}");
}

/// Un dossier de la 2.2.0 (données inventées) : trois comptes « admin » dont un désactivé, une session
/// et des accès (raccourci, widget) de chacun, à la forme écrite par cette version. Le vrai serveur démarre dessus :
/// personne n'est dehors, rien n'est à réinstaller. Puis un rôle choisi vaut aussitôt.
#[test]
fn a_2_2_0_data_folder_locks_nobody_out_and_keeps_sessions_shortcuts_and_widgets() {
    let dir = legacy_dir("accounts-220");
    let serveur = dir.join("serveur");
    let hash = {
        let old: serde_json::Value =
            serde_json::from_slice(&std::fs::read(serveur.join("compte.json")).unwrap()).unwrap();
        old["password_hash"].clone()
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let digest = |token: &str| hex::encode(Sha256::digest(token.as_bytes()));
    // (compte, actif) ; ses jetons sont faits de son identifiant.
    let people = [("anna", true), ("lea", true), ("tom", false)];
    let token = |who: &str, what: &str| digest(&format!("{who}-{what}"));
    let users: Vec<_> = people
        .iter()
        .map(|(who, active)| {
            serde_json::json!({
                "id": digest(who)[..32], "username": who, "display_name": who,
                "password_hash": hash, "role": "admin", "active": active,
                "created": now, "session_epoch": 0, "access_epoch": 0,
            })
        })
        .collect();
    let sessions: Vec<_> = people
        .iter()
        .map(|(who, _)| {
            serde_json::json!({
                "id": digest(&token(who, "session")), "account_id": digest(who)[..32], "epoch": 0,
                "created": now, "last_used": now, "expires": now + 86_400.0,
                "max_expires": now + 90.0 * 86_400.0, "seen": now,
            })
        })
        .collect();
    let mut tokens = Vec::new();
    for (who, _) in &people {
        for (kind, what) in [("mode", "mode"), ("read", "read")] {
            tokens.push(serde_json::json!({
                "id": digest(&format!("{who}{what}"))[..32], "user_id": digest(who)[..32],
                "kind": kind, "label": "iPhone", "hash": digest(&token(who, what)),
                "created": now, "epoch": 0,
            }));
        }
    }
    for (name, content) in [
        (
            "comptes.json",
            serde_json::json!({"version": 1, "users": users}),
        ),
        ("sessions.json", serde_json::json!({"sessions": sessions})),
        (
            "jetons.json",
            serde_json::json!({"version": 1, "tokens": tokens}),
        ),
    ] {
        std::fs::write(serveur.join(name), content.to_string()).unwrap();
    }

    let server = Server::start(&dir);
    let client = server.client();
    runtime().block_on(async {
        for (who, active) in people {
            let session = token(who, "session");
            let mode = client
                .request(
                    "PUT",
                    "/api/mode",
                    Some(&token(who, "mode")),
                    Some(br#"{"mode":"nuit"}"#),
                )
                .await;
            let read = client.get("/api/state", &token(who, "read")).await;
            let login = client.login_as(who, PASSWORD, PROTOCOL).await;
            if active {
                assert_eq!(client.get("/api/me", &session).await.json()["admin"], true);
                assert_ne!(client.get("/api/export", &session).await.status, 403);
                assert_eq!(mode.status, 200, "raccourci de {who} : {}", mode.text());
                assert_eq!(read.status, 200, "widget de {who} : {}", read.text());
                assert_eq!(login.status, 200, "{}", login.text());
            } else {
                assert_eq!(client.get("/api/me", &session).await.status, 401);
                assert_eq!((mode.status, read.status, login.status), (401, 401, 401));
            }
        }
        // Léa devient membre : ses clés de la maison s'arrêtent, son quotidien continue.
        let (status, text) = user(&dir, &["demote", "--username", "lea"], None);
        assert!(status.success(), "{text}");
        let session = token("lea", "session");
        assert_eq!(client.get("/api/export", &session).await.status, 403);
        assert_eq!(client.get("/api/state", &session).await.status, 200);
        let mode = client
            .request(
                "PUT",
                "/api/mode",
                Some(&token("lea", "mode")),
                Some(br#"{"mode":"present"}"#),
            )
            .await;
        assert_eq!(mode.status, 200, "{}", mode.text());
        let read = client.get("/api/state", &token("lea", "read")).await;
        assert_eq!(read.status, 200, "{}", read.text());
    });
}
