//! Les confirmations avant un geste qu'on ne peut pas défaire (voir `docs/ux-serveur.md`).
//!
//! Une alerte native (rfd), comme « Quitter Ostal Server ? » : le texte dit ce qui va
//! cesser de marcher, le bouton destructif porte le verbe (« Supprimer », « Révoquer »…) et
//! **Annuler est le bouton par défaut**. Sur macOS le premier bouton est celui qui répond à
//! Entrée et se place le plus à droite : Annuler est donc passé en premier, et seule la réponse
//! « bouton destructif » confirme. Fermer l'alerte, Échap ou toute autre réponse annulent.

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use crate::status::Phase;

/// Le bouton qui annule.
pub const CANCEL: &str = "Annuler";

/// Les gestes destructeurs de la fenêtre qui se confirment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// Quitter l'application : le serveur s'arrête (menu « Quitter » et ⌘Q).
    Quit,
    /// Quitter pendant la première installation : le serveur ne tourne pas encore.
    QuitSetup,
    /// Supprimer le code secret (jeton de mode).
    DeleteModeToken,
    /// Révoquer le jeton de lecture (widget de l'iPhone).
    RevokeReadToken,
    /// Révoquer un appareil abonné aux notifications.
    RevokeSubscription { label: String },
    /// Renoncer à un import de sauvegarde interrompu.
    AbandonImport,
    /// Supprimer une caméra.
    DeleteCamera { name: String },
    /// Retirer la clé d'API des descriptions par IA.
    RemoveApiKey,
    /// Désactiver le compte d'une personne du foyer.
    DisableAccount { name: String },
    /// Un administrateur devient membre.
    MakeMember { name: String },
    /// Un membre devient administrateur.
    MakeAdmin { name: String },
    /// Couper la connexion d'un téléphone ou d'un ordinateur.
    /// `reopen` : les appareils abonnés aux notifications qu'elle oublie aussi, à rouvrir.
    CutConnection { name: String, reopen: Vec<String> },
    /// Délier la box de la maison (présence par le Wi-Fi).
    UnlinkBox,
    /// Délier le compte Somfy (extension « Volets Somfy »).
    UnlinkSomfy,
    /// Délier le compteur Linky (PRM, jeton et relevés oubliés).
    UnlinkLinky,
    /// Délier le compte GRDF (identifiant, mot de passe, PCE et relevés oubliés).
    UnlinkGazpar,
    /// Activer une extension qui sort de la maison : le texte dit ce qui sort.
    EnableExtension { name: String, disclosure: String },
    /// Révoquer un agent d'IA (son jeton ne sert plus).
    RevokeAgent { label: String },
    /// « Tout couper » : éteindre l'accès des agents et révoquer tous les agents.
    CutAllAgents { count: usize },
    /// A14 : remplacer le code secret du mode.
    ReplaceModeCode,
    /// A16 : faire confiance à tout un réseau, ou à celui du Mac.
    TrustNetwork,
    /// A17 : fermer la feuille du code secret sans l'avoir copié.
    CloseUncopied,
    /// Fermer la feuille d'un nouvel agent sans avoir copié son jeton.
    CloseUncopiedAgent,
    /// A18 : activer l'accès des agents IA.
    EnableAgents,
    /// « Tout effacer » de la reconnaissance des visages.
    EraseFaces { photos: usize },
    /// Éteindre la reconnaissance : effacer aussi ce qu'elle a appris (Annuler : le garder).
    EraseFacesOnOff { photos: usize },
}

/// Ce que l'alerte affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    pub title: String,
    pub body: String,
    /// Le verbe du bouton destructif.
    pub action: &'static str,
}

impl Confirmation {
    /// Le titre, le texte et le verbe du bouton (textes de `Serveur-Confirmer.dc.html`).
    pub fn dialog(&self) -> Dialog {
        let (title, body, action): (String, String, &'static str) = match self {
            Confirmation::Quit => (
                "Quitter Ostal Server ?".into(),
                "Si vous quittez, les automatismes (règles) ne s'exécutent plus, les capteurs ne sont plus lus et l'app Ostal ne peut plus se connecter, jusqu'à la prochaine ouverture d'Ostal Server.".into(),
                "Quitter",
            ),
            Confirmation::QuitSetup => (
                "Quitter avant la fin de l'installation ?".into(),
                "Le serveur de la maison ne démarrera pas tant que l'installation n'est pas terminée. Les étapes déjà validées sont gardées : vous reprendrez à la prochaine ouverture d'Ostal Server.".into(),
                "Quitter",
            ),
            Confirmation::DeleteModeToken => (
                "Supprimer le code ?".into(),
                "Les raccourcis et les automatismes qui changent le mode cesseront de marcher. Le code ne se réaffiche pas : il faudra en créer un nouveau.".into(),
                "Supprimer",
            ),
            Confirmation::RevokeReadToken => (
                "Retirer l'accès du widget ?".into(),
                "Le widget de l'iPhone ne pourra plus lire l'état de la maison.".into(),
                "Retirer l'accès",
            ),
            Confirmation::RevokeSubscription { .. } => (
                "Retirer cet appareil ?".into(),
                "Il ne recevra plus de notifications de la maison, jusqu'à ce qu'on y touche de nouveau « Autoriser » dans l'app.".into(),
                "Retirer",
            ),
            Confirmation::AbandonImport => (
                "Abandonner la reprise de sauvegarde ?".into(),
                "La sauvegarde en attente est retirée. Vos données ne changent pas.".into(),
                "Abandonner",
            ),
            Confirmation::DeleteCamera { name } => (
                format!("Supprimer la caméra {name} ?"),
                "Elle disparaît aussi des clients.".into(),
                "Supprimer",
            ),
            Confirmation::EraseFaces { photos } => (
                "Tout effacer ?".into(),
                format!("Les empreintes et les vignettes ({}), les groupes d'inconnus, les accords donnés et les contacts sans compte sont effacés tout de suite, et les anciens événements perdent le nom des gens. Cela ne se défait pas : chacun devra redonner son accord (et les contacts être ajoutés de nouveau) et la maison réapprendre.", crate::faces::stored_line(*photos).trim_end_matches('.')),
                "Tout effacer",
            ),
            Confirmation::EraseFacesOnOff { photos } => (
                "Effacer aussi ce qui a été appris ?".into(),
                format!("La reconnaissance est éteinte. Vous pouvez garder ce qu'elle a appris pour le jour où vous la rallumerez, ou l'effacer maintenant : {}. Effacer ne se défait pas.", crate::faces::stored_line(*photos).trim_end_matches('.')),
                "Tout effacer",
            ),
            Confirmation::RemoveApiKey => (
                "Retirer la clé ?".into(),
                "Les événements ne seront plus décrits.".into(),
                "Retirer",
            ),
            Confirmation::DisableAccount { name } => (
                format!("Désactiver le compte de {name} ?"),
                "Ses connexions, ses raccourcis et son widget cessent de marcher tout de suite, tant que le compte est désactivé. Le compte reste là : vous pouvez le réactiver, et ses raccourcis et son widget remarcheront.".into(),
                "Désactiver",
            ),
            Confirmation::MakeMember { name } => (
                format!("Faire de {name} un membre ?"),
                "Cette personne pourra toujours voir la maison, commander les appareils et changer le mode. Le reste lui sera refusé tout de suite : exporter, ajouter ou retirer un appareil, modifier les automatismes et le plan. Ses agents d'IA cesseront de marcher ; ils remarcheront si elle redevient administratrice.".into(),
                "Rendre membre",
            ),
            Confirmation::MakeAdmin { name } => (
                format!("Donner tous les droits à {name} ?"),
                "Cette personne pourra tout faire depuis son téléphone, y compris exporter les clés de la maison et retirer des appareils.".into(),
                "Rendre administrateur",
            ),
            Confirmation::CutConnection { name, reopen } => (
                format!("Couper la connexion « {name} » ?"),
                {
                    let mut text = "Elle se ferme tout de suite et ne reçoit plus de notifications ; les raccourcis, le widget et les agents créés depuis elle cessent de marcher. Ce téléphone ou cet ordinateur devra se reconnecter avec son identifiant et son mot de passe.".to_string();
                    if !reopen.is_empty() {
                        text.push_str(&format!(
                            " Pour recevoir encore les alertes, il faudra rouvrir Ostal sur : {}.",
                            reopen.join(", ")
                        ));
                    }
                    text
                },
                "Couper",
            ),
            Confirmation::RevokeAgent { label } => (
                format!("Retirer l'accès de l'agent « {label} » ?"),
                "Il est coupé tout de suite : son accès ne marche plus et ses demandes en attente tombent. Cela ne se défait pas : il faudra créer un nouvel agent et lui donner un nouvel accès.".into(),
                "Retirer l'accès",
            ),
            Confirmation::CutAllAgents { count } => (
                "Retirer tous les agents ?".into(),
                match count {
                    0 => "L'accès des agents devient inactif et leurs demandes en attente sont oubliées. Il n'y a aucun agent à retirer.".to_string(),
                    1 => "L'accès des agents devient inactif, l'agent est retiré et ses demandes en attente sont oubliées. Cela ne se défait pas : il faudra recréer l'agent avec un nouvel accès.".to_string(),
                    n => format!("L'accès des agents devient inactif, les {n} agents sont retirés et leurs demandes en attente sont oubliées. Cela ne se défait pas : il faudra recréer chaque agent avec un nouvel accès."),
                },
                "Tout retirer",
            ),
            Confirmation::UnlinkBox => (
                "Délier la box ?".into(),
                "Ostal Server oublie le mot de passe de la box et n'interroge plus le Wi-Fi. La maison ne change plus de mode toute seule ; les téléphones choisis restent enregistrés.".into(),
                "Délier",
            ),
            Confirmation::UnlinkSomfy => (
                "Délier le compte Somfy ?".into(),
                "Ostal Server oublie l'identifiant et le mot de passe TaHoma, ainsi que la liste des appareils du compte, et n'appelle plus Somfy. Les volets quittent Ostal ; le plan garde leur place pour le jour où vous reliez de nouveau le compte.".into(),
                "Délier",
            ),
            Confirmation::UnlinkLinky => (
                "Délier le compteur Linky ?".into(),
                "Ostal Server oublie le numéro du compteur (PRM), le jeton Conso API et les relevés gardés, et n'appelle plus Conso API. Pour le relier de nouveau, il faudra redonner le jeton ; l'historique sera repris chez Enedis.".into(),
                "Délier",
            ),
            Confirmation::UnlinkGazpar => (
                "Délier le compte GRDF ?".into(),
                "Ostal Server oublie l'identifiant, le mot de passe et le PCE GRDF ainsi que les relevés gardés, et ne se connecte plus à GRDF. Pour le relier de nouveau, il faudra redonner le mot de passe ; l'historique sera repris chez GRDF.".into(),
                "Délier",
            ),
            Confirmation::EnableExtension { name, disclosure } => (
                format!("Activer « {name} » ?"),
                disclosure.clone(),
                "Activer",
            ),
            Confirmation::ReplaceModeCode => (
                "Remplacer le code secret ?".into(),
                "L'ancien code cessera de marcher : les automatismes déjà créés sur l'iPhone devront être mis à jour.".into(),
                "Remplacer",
            ),
            Confirmation::TrustNetwork => (
                "Faire confiance à tout ce réseau ?".into(),
                "Tout appareil de ce réseau pourra se faire passer pour un autre, échapper au compte des essais de mot de passe et brouiller le journal.".into(),
                "Faire confiance",
            ),
            Confirmation::CloseUncopied => (
                "Fermer sans avoir copié le code ?".into(),
                "Il ne sera plus jamais affiché : il faudra en créer un autre.".into(),
                "Fermer",
            ),
            Confirmation::CloseUncopiedAgent => (
                "Fermer sans avoir copié le jeton ?".into(),
                "Il ne sera plus jamais affiché : il faudra retirer cet agent et en créer un autre.".into(),
                "Fermer",
            ),
            Confirmation::EnableAgents => (
                "Activer l'accès des agents IA ?".into(),
                format!(
                    "{}\n\n{}",
                    crate::agents::PROVIDER_WARNING,
                    crate::agents::SAME_MAC_WARNING
                ),
                "Activer",
            ),
        };
        Dialog {
            title,
            body,
            action,
        }
    }
}

/// La question à poser avant de quitter, selon ce qui serait interrompu. `None` : le serveur est
/// à l'arrêt, il n'y a rien à perdre.
pub fn quit_question(phase: &Phase) -> Option<Confirmation> {
    match phase {
        Phase::Starting | Phase::Running | Phase::Stopping => Some(Confirmation::Quit),
        Phase::NeedsSetup => Some(Confirmation::QuitSetup),
        Phase::Blocked(_) | Phase::Problem(_) => None,
    }
}

/// `true` seulement si la réponse est le bouton destructif.
pub fn is_confirmed(result: &MessageDialogResult, action: &str) -> bool {
    matches!(result, MessageDialogResult::Custom(clicked) if clicked == action)
}

/// Montre l'alerte native et rend la réponse brute.
fn show_native(dialog: &Dialog) -> MessageDialogResult {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(&dialog.title)
        .set_description(&dialog.body)
        .set_buttons(buttons(dialog))
        .show()
}

/// Les deux boutons, dans l'ordre de l'alerte : Annuler d'abord, c'est lui le bouton par défaut.
fn buttons(dialog: &Dialog) -> MessageButtons {
    MessageButtons::OkCancelCustom(CANCEL.into(), dialog.action.into())
}

/// Pose la question avec `show` (l'alerte réelle, ou un double dans les tests) ; `true` si on
/// confirme.
pub fn ask_with(what: &Confirmation, show: impl FnOnce(&Dialog) -> MessageDialogResult) -> bool {
    let dialog = what.dialog();
    is_confirmed(&show(&dialog), dialog.action)
}

/// Pose la question dans une alerte native. Bloque jusqu'à la réponse (comme le sélecteur de
/// fichier) : `false` si on annule.
pub fn ask(what: &Confirmation) -> bool {
    ask_with(what, show_native)
}

/// Ce que l'utilisateur veut faire d'une page modifiée qu'il quitte (alerte A15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    Save,
    Discard,
    Stay,
}

/// Le bouton qui enregistre, et celui qui jette.
pub const SAVE: &str = "Enregistrer";
pub const DISCARD: &str = "Ne pas enregistrer";

/// Lit la réponse de l'alerte A15 : tout ce qui n'est ni « Enregistrer » ni « Ne pas
/// enregistrer » reste sur la page.
pub fn leave_of(result: &MessageDialogResult) -> Leave {
    match result {
        MessageDialogResult::Yes => Leave::Save,
        MessageDialogResult::No => Leave::Discard,
        MessageDialogResult::Custom(text) if text == SAVE => Leave::Save,
        MessageDialogResult::Custom(text) if text == DISCARD => Leave::Discard,
        _ => Leave::Stay,
    }
}

/// « Enregistrer les changements ? » avant de quitter une page modifiée.
pub fn ask_leave() -> Leave {
    leave_of(
        &MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("Enregistrer les changements ?")
            .set_description(
                "Vos changements sur cette page seront perdus si vous ne les enregistrez pas.",
            )
            .set_buttons(MessageButtons::YesNoCancelCustom(
                SAVE.into(),
                DISCARD.into(),
                CANCEL.into(),
            ))
            .show(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Confirmation> {
        vec![
            Confirmation::Quit,
            Confirmation::QuitSetup,
            Confirmation::DeleteModeToken,
            Confirmation::RevokeReadToken,
            Confirmation::RevokeSubscription {
                label: "iPad du salon".into(),
            },
            Confirmation::AbandonImport,
            Confirmation::DeleteCamera {
                name: "Entrée".into(),
            },
            Confirmation::RemoveApiKey,
            Confirmation::DisableAccount { name: "Sam".into() },
            Confirmation::MakeMember { name: "Sam".into() },
            Confirmation::MakeAdmin { name: "Sam".into() },
            Confirmation::CutConnection {
                name: "iPhone de Sam".into(),
                reopen: vec!["« iPad »".into()],
            },
            Confirmation::UnlinkBox,
            Confirmation::UnlinkSomfy,
            Confirmation::UnlinkLinky,
            Confirmation::UnlinkGazpar,
            Confirmation::EnableExtension {
                name: "Météo extérieure".into(),
                disclosure: "Une fois activée, Ostal appelle Open-Meteo.".into(),
            },
            Confirmation::RevokeAgent {
                label: "Claude Code".into(),
            },
            Confirmation::CutAllAgents { count: 3 },
            Confirmation::ReplaceModeCode,
            Confirmation::TrustNetwork,
            Confirmation::CloseUncopied,
            Confirmation::CloseUncopiedAgent,
            Confirmation::EnableAgents,
            Confirmation::EraseFaces { photos: 12 },
            Confirmation::EraseFacesOnOff { photos: 1 },
        ]
    }

    #[test]
    fn the_destructive_gestures_each_ask_first() {
        for what in all() {
            let mut shown = 0;
            let done = ask_with(&what, |d| {
                shown += 1;
                assert!(!d.title.is_empty() && !d.body.is_empty(), "{what:?}");
                MessageDialogResult::Custom(CANCEL.into())
            });
            assert_eq!(shown, 1, "{what:?} ouvre une confirmation");
            assert!(!done, "Annuler ne confirme pas : {what:?}");
        }
    }

    #[test]
    fn only_the_destructive_button_confirms() {
        for what in all() {
            let action = what.dialog().action;
            assert!(ask_with(&what, |_| MessageDialogResult::Custom(
                action.into()
            )));
            // Annuler, Échap, fermeture : jamais une confirmation.
            for other in [
                MessageDialogResult::Custom(CANCEL.into()),
                MessageDialogResult::Cancel,
                MessageDialogResult::No,
                MessageDialogResult::Ok,
            ] {
                assert!(!ask_with(&what, |_| other.clone()), "{what:?} {other:?}");
            }
        }
    }

    #[test]
    fn cancel_is_the_default_button_of_every_alert() {
        // Sur macOS, le premier bouton répond à Entrée.
        for what in all() {
            let d = what.dialog();
            assert!(
                matches!(buttons(&d), MessageButtons::OkCancelCustom(first, second)
                    if first == CANCEL && second == d.action),
                "{what:?}"
            );
        }
    }

    #[test]
    fn quitting_only_asks_when_something_would_be_lost() {
        use crate::startup::{Blocker, Failure};
        assert_eq!(quit_question(&Phase::Running), Some(Confirmation::Quit));
        assert_eq!(quit_question(&Phase::Starting), Some(Confirmation::Quit));
        assert_eq!(
            quit_question(&Phase::NeedsSetup),
            Some(Confirmation::QuitSetup)
        );
        assert_eq!(quit_question(&Phase::Blocked(Blocker::Service)), None);
        assert_eq!(quit_question(&Phase::Problem(Failure::stopped())), None);
        let setup = Confirmation::QuitSetup.dialog();
        assert!(!setup.body.contains("automatismes"), "{}", setup.body);
    }

    #[test]
    fn cutting_the_agents_says_how_many_go_and_that_it_cannot_be_undone() {
        let one = Confirmation::CutAllAgents { count: 1 }.dialog();
        assert!(one.body.contains("l'agent est retiré"), "{}", one.body);
        let many = Confirmation::CutAllAgents { count: 3 }.dialog();
        assert!(
            many.body.contains("les 3 agents sont retirés"),
            "{}",
            many.body
        );
        assert!(many.body.contains("ne se défait pas"));
        assert_eq!(many.action, "Tout retirer");
        let none = Confirmation::CutAllAgents { count: 0 }.dialog();
        assert!(none.body.contains("aucun agent à retirer"));
        let revoke = Confirmation::RevokeAgent {
            label: "Claude Code".into(),
        }
        .dialog();
        assert_eq!(revoke.title, "Retirer l'accès de l'agent « Claude Code » ?");
    }

    #[test]
    fn texts_say_what_stops_and_keep_the_mockup_wording() {
        let d = Confirmation::DeleteModeToken.dialog();
        assert_eq!(d.title, "Supprimer le code ?");
        assert!(d.body.starts_with("Les raccourcis et les automatismes"));
        assert!(d.body.contains("Le code ne se réaffiche pas"));
        // Un nom de caméra ou d'appareil est cité, jamais une adresse.
        let d = Confirmation::DeleteCamera {
            name: "Entrée".into(),
        }
        .dialog();
        assert_eq!(d.title, "Supprimer la caméra Entrée ?");
        for what in all() {
            let text = format!("{} {}", what.dialog().title, what.dialog().body);
            assert!(!text.contains("rtsp") && !text.contains("http"), "{text}");
        }
    }
}
