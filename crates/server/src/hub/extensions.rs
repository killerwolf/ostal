//! Les réglages des extensions, faits **seulement sur le Mac**, dans Ostal Server : l'interrupteur,
//! le lieu de la météo, le compte Somfy et le choix de ses volets, le compteur Linky et son jeton,
//! le compte GRDF (identifiant, mot de passe, PCE), « Actualiser », « Délier ».
//! L'API HTTP ne les change plus (`net/extensions.rs` refuse tout `PUT`) : elle ne sert qu'à
//! **montrer** (météo, état des volets) et à piloter les volets.
//!
//! Tout ici peut bloquer (un premier relevé, la liste des appareils de Somfy) : la fenêtre
//! l'appelle hors de son fil de dessin.

use crate::audit::{Action, Entry, Who};
use crate::extensions::somfy::{self, Choices, RefreshError};
use crate::extensions::weather::{self, Place};
use crate::extensions::{bbox, gazpar, linky, Changes, SearchError, Update, UpdateError, View};

use super::Hub;

/// Les lignes du journal d'audit d'un changement : jamais une valeur.
fn audit_entries(id: &str, changes: &Changes, who: &Who) -> Vec<Entry> {
    let line = |detail: &str| {
        Entry::new(Action::ExtensionSetting, who)
            .target(id)
            .detail(detail)
    };
    let mut out = Vec::new();
    if let Some(on) = changes.switched {
        out.push(line(if on { "on" } else { "off" }));
    }
    if changes.config {
        out.push(line("config"));
    }
    if changes.secrets {
        out.push(line("secret"));
    }
    out
}

impl Hub {
    /// Change une extension (Météo, Somfy) depuis Ostal Server : écrit le réglage, lance aussitôt
    /// un premier relevé de **cette** extension s'il a changé (aucun appel si elle est éteinte),
    /// met les volets d'accord et note chaque changement au journal d'audit, sans valeur. La box se
    /// règle par [`Hub::wifi_link`] et [`Hub::wifi_unlink`] (le mot de passe y est essayé d'abord).
    pub fn extension_update(
        &self,
        id: &str,
        update: Update,
        who: &Who,
    ) -> Result<View, UpdateError> {
        if id == bbox::ID {
            return Err(UpdateError::Invalid(
                "La box se règle dans Présence et box.",
            ));
        }
        let (view, changes) = self.extensions.update(id, update)?;
        if changes != Changes::default() {
            self.extensions.tick_one(view.id, crate::security::now());
        }
        self.sync_extension_devices();
        for entry in audit_entries(view.id, &changes, who) {
            self.audit.record(entry);
        }
        Ok(self.extensions.get(view.id, true).unwrap_or(view))
    }

    /// Cherche un lieu chez Open-Meteo (ville, code postal). Refusé tant que la météo est éteinte :
    /// aucun appel ne part.
    pub fn weather_search(&self, query: &str) -> Result<Vec<Place>, SearchError> {
        self.extensions.weather_search(query)
    }

    /// Choisit le lieu de la météo (`None` : aucun lieu).
    pub fn weather_set_place(&self, place: Option<&Place>, who: &Who) -> Result<View, UpdateError> {
        let place = place.map(|p| {
            serde_json::json!({"name": p.name, "latitude": p.latitude, "longitude": p.longitude})
        });
        self.extension_update(
            weather::ID,
            Update {
                config: Some(serde_json::json!({ "place": place })),
                ..Update::default()
            },
            who,
        )
    }

    /// Le compte TaHoma et le choix des volets. `password` : `None` garde celui qui est gardé (mais
    /// un autre identifiant sans mot de passe l'efface, voir `somfy::guard_email_change`).
    pub fn somfy_set_account(
        &self,
        email: &str,
        password: Option<&str>,
        exposed: Option<Vec<String>>,
        who: &Who,
    ) -> Result<View, UpdateError> {
        let mut update = Update {
            config: Some(serde_json::json!({ "email": email.trim(), "exposed": exposed })),
            ..Update::default()
        };
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            update
                .secrets
                .insert(somfy::PASSWORD.to_string(), Some(p.to_string()));
        }
        self.extension_update(somfy::ID, update, who)
    }

    /// « Actualiser » : relit la liste des appareils chez Somfy (au plus une fois toutes les 20 s,
    /// refusé tant que l'extension est éteinte ou que le compte est refusé). Bloquant.
    pub fn somfy_refresh(&self) -> Result<Choices, RefreshError> {
        let now = crate::security::now();
        self.extensions.somfy().request_refresh(now)?;
        self.extensions.tick_one(somfy::ID, now);
        self.sync_extension_devices();
        Ok(self.extensions.somfy().choices())
    }

    /// Les appareils du compte Somfy (dernière liste connue), sans appeler Somfy.
    pub fn somfy_choices(&self) -> Choices {
        self.extensions.somfy().choices()
    }

    /// « Délier » le compte Somfy : extension éteinte, identifiant et mot de passe effacés, choix
    /// des volets oublié, et ce que le compte a appris (`somfy.json` : liste des appareils et leurs
    /// adresses) retiré. Les identifiants d'Ostal des volets restent (les liens du plan).
    pub fn somfy_unlink(&self, who: &Who) -> Result<(), UpdateError> {
        let mut update = Update {
            enabled: Some(false),
            config: Some(serde_json::json!({"email": "", "exposed": null})),
            ..Update::default()
        };
        update.secrets.insert(somfy::PASSWORD.to_string(), None);
        self.extension_update(somfy::ID, update, who)?;
        self.extensions.somfy().forget_account();
        self.sync_extension_devices();
        Ok(())
    }

    /// Le compteur Linky (PRM, 14 chiffres) et le jeton Conso API. `token` : `None` garde celui
    /// qui est gardé (mais un autre PRM sans jeton l'efface, voir `linky::guard_prm_change`).
    pub fn linky_set_account(
        &self,
        prm: &str,
        token: Option<&str>,
        who: &Who,
    ) -> Result<View, UpdateError> {
        let mut update = Update {
            config: Some(serde_json::json!({ "prm": prm.trim() })),
            ..Update::default()
        };
        if let Some(t) = token.map(str::trim).filter(|t| !t.is_empty()) {
            update
                .secrets
                .insert(linky::TOKEN.to_string(), Some(t.to_string()));
        }
        self.extension_update(linky::ID, update, who)
    }

    /// « Délier » le compteur : extension éteinte, PRM et jeton effacés, relevés (`linky.json`)
    /// oubliés.
    pub fn linky_unlink(&self, who: &Who) -> Result<(), UpdateError> {
        let mut update = Update {
            enabled: Some(false),
            config: Some(serde_json::json!({"prm": ""})),
            ..Update::default()
        };
        update.secrets.insert(linky::TOKEN.to_string(), None);
        self.extension_update(linky::ID, update, who)?;
        self.extensions.linky().forget();
        Ok(())
    }

    /// Le compte GRDF : identifiant, PCE (facultatif : vide pour le seul PCE du compte) et mot de
    /// passe. `password` : `None` garde celui qui est gardé (mais un autre identifiant sans mot de
    /// passe l'efface, voir `gazpar::guard_login_change`).
    pub fn gazpar_set_account(
        &self,
        login: &str,
        pce: &str,
        password: Option<&str>,
        who: &Who,
    ) -> Result<View, UpdateError> {
        let mut update = Update {
            config: Some(serde_json::json!({ "login": login.trim(), "pce": pce.trim() })),
            ..Update::default()
        };
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            update
                .secrets
                .insert(gazpar::PASSWORD.to_string(), Some(p.to_string()));
        }
        self.extension_update(gazpar::ID, update, who)
    }

    /// « Délier » le compte GRDF : extension éteinte, identifiant, PCE et mot de passe effacés,
    /// relevés (`gazpar.json`) oubliés.
    pub fn gazpar_unlink(&self, who: &Who) -> Result<(), UpdateError> {
        let mut update = Update {
            enabled: Some(false),
            config: Some(serde_json::json!({"login": "", "pce": ""})),
            ..Update::default()
        };
        update.secrets.insert(gazpar::PASSWORD.to_string(), None);
        self.extension_update(gazpar::ID, update, who)?;
        self.extensions.gazpar().forget();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{hub_with, temp};
    use super::*;
    use crate::audit::Filter;
    use crate::events::{Command, Event};

    fn audit_details(hub: &Hub) -> Vec<String> {
        hub.audit()
            .read(&Filter::default())
            .into_iter()
            .filter(|e| e.action == Action::ExtensionSetting)
            .map(|e| {
                format!(
                    "{}:{}",
                    e.target.unwrap_or_default(),
                    e.detail.unwrap_or_default()
                )
            })
            .collect()
    }

    #[test]
    fn the_weather_is_set_on_the_mac_and_journaled_without_values() {
        let dir = temp("ext-weather-mac");
        let (hub, _rx) = hub_with(&dir, 16);
        let who = Who::server_app();
        // Éteinte : aucune recherche ne part.
        assert_eq!(hub.weather_search("Lyon"), Err(SearchError::Disabled));
        hub.extension_update(
            weather::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        let places = hub.weather_search("Lyon").unwrap();
        let view = hub.weather_set_place(places.first(), &who).unwrap();
        assert!(view.enabled);
        let (enabled, status) = hub.extensions().weather_status();
        assert!(enabled);
        assert!(status.place.is_some() && status.reading.is_some());
        // La box ne passe pas par ici.
        assert!(hub
            .extension_update(bbox::ID, Update::default(), &who)
            .is_err());
        let lines = audit_details(&hub);
        assert!(lines.contains(&"weather:on".to_string()), "{lines:?}");
        assert!(lines.contains(&"weather:config".to_string()), "{lines:?}");
        let text = format!("{:?}", hub.audit().read(&Filter::default()));
        assert!(!text.contains("latitude"));
    }

    #[test]
    fn a_new_somfy_email_without_the_password_erases_it_but_choosing_shutters_keeps_it() {
        let dir = temp("ext-somfy-mac");
        let (hub, _rx) = hub_with(&dir, 16);
        let who = Who::server_app();
        hub.extension_update(
            somfy::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        hub.somfy_set_account("sam@example.org", Some("secret-1"), None, &who)
            .unwrap();
        assert!(hub
            .extensions()
            .secret(somfy::ID, somfy::PASSWORD)
            .is_some());
        // La liste est lue tout de suite (Somfy fictif) : deux volets dans Ostal.
        assert_eq!(hub.extensions().somfy().exposed().len(), 2);
        // Décocher un volet : le mot de passe reste.
        let first = hub.somfy_choices().devices[0].key.clone();
        hub.somfy_set_account("sam@example.org", None, Some(vec![first]), &who)
            .unwrap();
        assert!(hub
            .extensions()
            .secret(somfy::ID, somfy::PASSWORD)
            .is_some());
        assert_eq!(hub.extensions().somfy().exposed().len(), 1);
        // Un autre identifiant sans le mot de passe : il est effacé, rien ne part pour ce compte.
        let view = hub
            .somfy_set_account("autre@example.org", None, None, &who)
            .unwrap();
        assert!(hub
            .extensions()
            .secret(somfy::ID, somfy::PASSWORD)
            .is_none());
        assert_eq!(view.status["state"], "unconfigured");
        assert!(hub.extensions().somfy().exposed().is_empty());
    }

    #[test]
    fn linky_is_set_on_the_mac_journaled_without_values_and_unlinked() {
        let dir = temp("ext-linky-mac");
        let (hub, _rx) = hub_with(&dir, 16);
        let who = Who::server_app();
        const PRM: &str = "12345678901234";
        hub.extension_update(
            linky::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        assert_eq!(
            hub.linky_set_account("123", Some("jeton"), &who)
                .unwrap_err(),
            UpdateError::Invalid("Numéro de compteur (PRM) invalide : 14 chiffres.")
        );
        let view = hub
            .linky_set_account(PRM, Some("aaa.JETON-SECRET.zzz"), &who)
            .unwrap();
        assert!(view.secrets[0].set);
        // Le premier relevé part aussitôt (Conso API fictif) : la veille est connue.
        let energy = hub.extensions().electricity();
        assert_eq!(energy.state, "ok");
        assert!(energy.yesterday.is_some() && !energy.daily.is_empty());
        // Un autre PRM sans le jeton : il est effacé.
        hub.linky_set_account("99999999999999", None, &who).unwrap();
        assert!(!hub.extensions().secret_is_set(linky::ID, linky::TOKEN));
        assert_eq!(hub.extensions().electricity().state, "unconfigured");
        assert!(hub.extensions().electricity().daily.is_empty());
        // Rien de privé dans le journal ni dans la vue des comptes sans le droit.
        let text = format!("{:?}", hub.audit().read(&Filter::default()));
        assert!(
            !text.contains(PRM) && !text.contains("JETON-SECRET"),
            "{text}"
        );
        let plain = serde_json::to_string(&hub.extensions().get(linky::ID, false)).unwrap();
        assert!(
            !plain.contains("99999999999999") && !plain.contains("JETON"),
            "{plain}"
        );
        let lines = audit_details(&hub);
        assert!(lines.contains(&"linky:secret".to_string()), "{lines:?}");
        // Délier : éteinte, tout oublié, le fichier effacé.
        hub.linky_set_account(PRM, Some("aaa.JETON-SECRET.zzz"), &who)
            .unwrap();
        hub.linky_unlink(&who).unwrap();
        assert!(!hub.extensions().is_enabled(linky::ID));
        assert!(!hub.extensions().secret_is_set(linky::ID, linky::TOKEN));
        assert_eq!(hub.extensions().config(linky::ID)["prm"], "");
        let state = crate::security::server_dir(&dir)
            .unwrap()
            .join(linky::STATE_FILE);
        assert!(!state.exists());
    }

    #[test]
    fn gazpar_is_set_on_the_mac_journaled_without_values_and_unlinked() {
        let dir = temp("ext-gazpar-mac");
        let (hub, _rx) = hub_with(&dir, 16);
        let who = Who::server_app();
        const LOGIN: &str = "personne@exemple.invalid";
        const PCE: &str = "01234567890123";
        hub.extension_update(
            gazpar::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        assert!(matches!(
            hub.gazpar_set_account(LOGIN, "123", Some("x"), &who),
            Err(UpdateError::Invalid(_))
        ));
        let view = hub
            .gazpar_set_account(LOGIN, PCE, Some("MOT-DE-PASSE-GRDF"), &who)
            .unwrap();
        assert!(view.secrets[0].set);
        // Le premier relevé part aussitôt (GRDF fictif) : l'historique et la veille sont là.
        let gas = hub.extensions().gas();
        assert_eq!(gas.state, "ok");
        assert!(gas.yesterday.is_some() && gas.daily.len() > 1000);
        // Un autre identifiant sans le mot de passe : il est effacé.
        hub.gazpar_set_account("autre@exemple.invalid", "", None, &who)
            .unwrap();
        assert!(!hub.extensions().secret_is_set(gazpar::ID, gazpar::PASSWORD));
        assert_eq!(hub.extensions().gas().state, "unconfigured");
        // Rien de privé dans le journal ni dans la vue des comptes sans le droit.
        let text = format!("{:?}", hub.audit().read(&Filter::default()));
        assert!(
            !text.contains(LOGIN) && !text.contains(PCE) && !text.contains("MOT-DE-PASSE"),
            "{text}"
        );
        let plain = serde_json::to_string(&hub.extensions().get(gazpar::ID, false)).unwrap();
        assert!(
            !plain.contains("exemple.invalid") && !plain.contains("MOT-DE-PASSE"),
            "{plain}"
        );
        let lines = audit_details(&hub);
        assert!(lines.contains(&"gazpar:secret".to_string()), "{lines:?}");
        // Délier : éteinte, tout oublié, le fichier effacé.
        hub.gazpar_set_account(LOGIN, PCE, Some("MOT-DE-PASSE-GRDF"), &who)
            .unwrap();
        let state = crate::security::server_dir(&dir)
            .unwrap()
            .join(gazpar::STATE_FILE);
        assert!(state.exists());
        hub.gazpar_unlink(&who).unwrap();
        assert!(!hub.extensions().is_enabled(gazpar::ID));
        assert!(!hub.extensions().secret_is_set(gazpar::ID, gazpar::PASSWORD));
        assert_eq!(hub.extensions().config(gazpar::ID)["login"], "");
        assert!(!state.exists());
    }

    /// Un ordre donné à la main à un volet Somfy est dit aux règles, avec son sens ; l'ordre d'une
    /// règle, premier ou second essai, n'annule rien et n'écrit à personne.
    #[test]
    fn an_order_by_hand_to_a_somfy_shutter_is_told_to_the_rules() {
        use protocol::automation::CoverCommand;
        let dir = temp("ext-somfy-main");
        let (hub, mut commands) = hub_with(&dir, 16);
        let who = Who::server_app();
        hub.extension_update(
            somfy::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        hub.somfy_set_account("sam@example.org", Some("secret-1"), None, &who)
            .unwrap();
        let id = hub.extensions().somfy().exposed()[0].id;
        let mut by_hand = || {
            std::iter::from_fn(|| commands.try_recv().ok())
                .filter(|c| matches!(c, Command::ExtensionOrder(n, CoverCommand::Open) if *n == id))
                .count()
        };
        assert_eq!(by_hand(), 0);
        let sent = hub
            .track(|request| hub.set_cover_for(id, CoverCommand::Open, request, None))
            .unwrap();
        assert_eq!(by_hand(), 1, "la règle sait qu'un ordre plus récent existe");
        assert_eq!(
            sent.outcome.blocking_recv(),
            Ok(crate::cover_reply::End::Done)
        );

        let mut rx = hub.subscribe().rx;
        for _ in 0..2 {
            let (request, answer) = crate::cover_reply::register();
            let reply = crate::cover_reply::take(request);
            hub.set_cover_for_rule(id, CoverCommand::Close, reply)
                .unwrap();
            assert_eq!(answer.blocking_recv(), Ok(Ok(())));
        }
        assert_eq!(by_hand(), 0, "une règle ne s'annule pas elle-même");
        while let Ok(json) = rx.try_recv() {
            assert!(!json.contains("command_result"), "{json}");
        }
        // Le fil des ordres écrit encore son état après avoir répondu.
        hub.extensions().shutdown();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unlinking_somfy_forgets_the_account_but_keeps_the_shutter_ids() {
        let dir = temp("ext-somfy-unlink");
        let (hub, mut commands) = hub_with(&dir, 16);
        let who = Who::server_app();
        hub.extension_update(
            somfy::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        hub.somfy_set_account("sam@example.org", Some("secret-1"), None, &who)
            .unwrap();
        let ids: Vec<u64> = hub
            .extensions()
            .somfy()
            .exposed()
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids.len(), 2);
        // Le moteur des règles les connaît aussi, avec leur état (#46).
        let mut heard = |wanted: fn(&Command) -> Option<u64>| -> Vec<u64> {
            std::iter::from_fn(|| commands.try_recv().ok())
                .filter_map(|c| wanted(&c))
                .collect()
        };
        let known = heard(|c| match c {
            Command::ExtensionDevice(e) => match **e {
                Event::Status { node_id, .. } => Some(node_id),
                _ => None,
            },
            _ => None,
        });
        assert!(ids.iter().all(|id| known.contains(id)), "{known:?}");
        // Un ordre donné à la main annule le second essai d'une règle.
        hub.set_cover(ids[0], protocol::automation::CoverCommand::Open)
            .unwrap();
        let ordered = heard(|c| match c {
            Command::ExtensionOrder(id, _) => Some(*id),
            _ => None,
        });
        assert_eq!(ordered, ids[..1]);
        // « Actualiser » trop tôt après la première lecture : refusé, sans appel.
        assert_eq!(hub.somfy_refresh(), Err(RefreshError::TooSoon));

        hub.somfy_unlink(&who).unwrap();
        assert!(!hub.extensions().is_enabled(somfy::ID));
        let gone = heard(|c| match c {
            Command::ExtensionDevice(e) => match **e {
                Event::NodeRemoved(id) => Some(id),
                _ => None,
            },
            _ => None,
        });
        assert_eq!(gone, ids);
        assert!(hub
            .extensions()
            .secret(somfy::ID, somfy::PASSWORD)
            .is_none());
        assert_eq!(hub.extensions().config(somfy::ID)["email"], "");
        assert!(hub.somfy_choices().devices.is_empty());
        assert!(hub.somfy_choices().synced_at.is_none());
        let file = std::fs::read_to_string(
            crate::security::server_dir(&dir)
                .unwrap()
                .join(somfy::STATE_FILE),
        )
        .unwrap();
        assert!(!file.contains("rts://"), "adresses oubliées : {file}");
        assert_eq!(hub.somfy_refresh(), Err(RefreshError::Disabled));

        // Le compte revient : mêmes identifiants pour les mêmes volets.
        hub.extension_update(
            somfy::ID,
            Update {
                enabled: Some(true),
                ..Update::default()
            },
            &who,
        )
        .unwrap();
        hub.somfy_set_account("sam@example.org", Some("secret-1"), None, &who)
            .unwrap();
        let again: Vec<u64> = hub
            .extensions()
            .somfy()
            .exposed()
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(again, ids);
        let lines = audit_details(&hub);
        assert!(lines.contains(&"somfy:off".to_string()), "{lines:?}");
        let text = format!("{:?}", hub.audit().read(&Filter::default()));
        assert!(!text.contains("sam@example.org") && !text.contains("secret-1"));
    }
}
