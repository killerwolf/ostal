//! Une reprise de sauvegarde qui échoue à la synchronisation du dossier s'annonce comme telle, et
//! non comme une copie des données de Matter Home. Un seul test : le dossier de données est un
//! réglage du processus entier.

use std::os::unix::fs::PermissionsExt;

use ostal_server::setup::{self, PrologueStep};
use ostal_server_app::startup::Failure;

#[test]
fn a_failed_sync_during_a_restore_is_named_a_restore() {
    let base = std::env::temp_dir().join(format!("ostal-app-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let parent = base.join("parent");
    std::fs::create_dir_all(parent.join("donnees.import-nouveau")).unwrap();
    assert!(ostal_server::persistence::set_data_dir(
        parent.join("donnees")
    ));
    // Écriture et traversée sans lecture : le renommage passe, l'ouverture du dossier pour le
    // synchroniser échoue.
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o300)).unwrap();
    let readable = std::fs::read_dir(&parent).is_ok();
    let result = setup::prologue_with_migration(true);
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Sous root, les droits n'arrêtent rien : l'essai n'a alors rien à montrer.
    if !readable {
        let e = result.unwrap_err();
        assert_eq!(e.downcast_ref(), Some(&PrologueStep::Restore), "{e:#}");
        assert!(format!("{e:#}").contains("synchronisation de"), "{e:#}");
        let failure = Failure::prologue(&e);
        assert!(
            failure.cause.starts_with("La reprise d'une sauvegarde"),
            "{failure:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}
