//! Port déjà pris : l'application le dit, et réessaie toute seule une fois le port libéré. Un seul test : le dossier de
//! données est un réglage du processus entier.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use ostal_server::persistence;
use ostal_server_app::controller::{self, Config};
use ostal_server_app::status::Phase;

#[test]
fn a_taken_port_is_the_cause_shown() {
    let base = std::env::temp_dir().join(format!("ostal-app-port-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("donnees");
    std::fs::create_dir_all(&dir).unwrap();
    assert!(persistence::set_data_dir(dir.clone()));
    // Un port libre quelconque de la boucle locale, occupé par ce test.
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = taken.local_addr().unwrap();
    let handle = controller::spawn(
        Config {
            data_dir: dir,
            listen,
            demo: true,
            demo_setup: false,
            demo_blocked: false,
            temp_data_dir: false,
            log_path: base.join("journal.log"),
            args: vec![],
        },
        controller::acquire_lock(),
    );
    // Jamais libérée : sans elle, le contrôleur quitte le processus (code 0), et un test raté
    // passerait pour réussi.
    let handle = std::mem::ManuallyDrop::new(handle);
    let deadline = Instant::now() + Duration::from_secs(30);
    let failure = loop {
        let st = handle.snapshot();
        if let Phase::Problem(failure) = &st.phase {
            break failure.clone();
        }
        assert!(Instant::now() < deadline, "attente : {:?}", st.phase);
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(
        failure.cause,
        format!(
            "Le port {} est déjà pris par un autre programme.",
            listen.port()
        )
    );
    assert!(failure.retry && failure.auto);
    // Port libéré : le serveur démarre sans qu'on demande rien.
    drop(taken);
    let deadline = Instant::now() + Duration::from_secs(40);
    while handle.snapshot().phase != Phase::Running {
        assert!(
            Instant::now() < deadline,
            "essai automatique : {:?}",
            handle.snapshot().phase
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir_all(&base);
}
