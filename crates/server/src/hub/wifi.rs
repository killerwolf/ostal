//! Le côté hub de la présence par le Wi-Fi : le relevé périodique de la box, la règle qui en tire la
//! présence de chaque personne, et le mode automatique.
//!
//! # Règles de sûreté
//!
//! - L'interrupteur « Changer le mode de la maison selon la présence » est **désactivé** tant que
//!   l'administrateur ne l'a pas activé (aussi après une mise à jour) : le Wi-Fi renseigne alors la
//!   présence affichée, sans jamais toucher au mode.
//! - Avec **zéro téléphone relié** (à un compte actif), la règle ne se déclenche jamais.
//! - Box injoignable ou mot de passe refusé : **rien n'est conclu**, le mode est figé (jamais lu comme
//!   « personne à la maison »).
//! - Nuit et Vacances se choisissent à la main : une absence ne les quitte jamais ; un départ
//!   pendant Vacances ne fait rien ; une arrivée pendant Vacances remet Présent ; une arrivée
//!   pendant Nuit ne change rien (voir `presence::auto_mode`).
//! - Un changement automatique est journalisé avec la personne concernée.

use protocol::mode::{HomeMode, ModeSource};

use crate::audit::{Action, ConnRef, Entry, ModeCause, Origin, Who};
use crate::presence::{self, Movement, Source, Whereabouts};
use crate::security::account::AccountStore;
use crate::wifi::{AssignError, Link, LinkError, Observed};

use super::Hub;

/// Qui sont les gens de la maison : le hub ne connaît pas les comptes, l'appelant les lui prête.
pub trait People {
    /// Le compte existe-t-il et est-il actif ? (Une personne désactivée ne compte pas.)
    fn is_active(&self, user_id: &str) -> bool;
    /// Son nom affiché.
    fn name(&self, user_id: &str) -> Option<String>;
}

impl People for AccountStore {
    fn is_active(&self, user_id: &str) -> bool {
        AccountStore::is_active(self, user_id)
    }

    fn name(&self, user_id: &str) -> Option<String> {
        self.display_name(user_id)
    }
}

/// Ce qu'un relevé a changé.
#[derive(Debug, Clone, PartialEq)]
pub struct WifiReport {
    /// L'état de la liaison après le relevé.
    pub link: Link,
    /// Ce qui a changé dans la présence de chacun (identifiant du compte, nouvel état).
    pub declared: Vec<(String, Whereabouts)>,
    /// Le mode que la maison vient de prendre toute seule.
    pub mode: Option<HomeMode>,
}

/// La connexion « Wi-Fi de la box » du journal.
fn wifi_who(people: &dyn People, user_id: &str) -> Who {
    let mut who = Who::user(user_id, people.name(user_id));
    who.connection = Some(ConnRef::new(None, "Wi-Fi de la box", "wifi"));
    who
}

impl Hub {
    /// La box de la maison et les téléphones des comptes.
    pub fn wifi(&self) -> &crate::wifi::Wifi {
        &self.wifi
    }

    /// Relève la box maintenant (`force` : même si le dernier relevé est tout récent).
    pub fn wifi_poll(&self, people: &dyn People, force: bool) -> WifiReport {
        self.wifi_poll_at(crate::security::now(), people, force)
    }

    /// Comme [`Hub::wifi_poll`], à la date `now` (secondes Unix).
    pub fn wifi_poll_at(&self, now: f64, people: &dyn People, force: bool) -> WifiReport {
        let mut report = WifiReport {
            link: self.wifi.status().link,
            declared: Vec::new(),
            mode: None,
        };
        let observed = self.wifi.observe(now, force);
        let active_phones = self
            .wifi
            .phones()
            .iter()
            .filter(|p| people.is_active(&p.user_id))
            .count();
        let status = self.wifi.status();
        let name_of = |id: &str| people.name(id).unwrap_or_else(|| "compte inconnu".into());
        // Sans extension de box, dire pourquoi (y compris quand la reprise des anciens réglages a
        // échoué au démarrage).
        let no_box = match self.wifi.notice() {
            Some(why) => format!("aucune extension de box activée ; {why}"),
            None => "aucune extension de box activée".to_string(),
        };
        {
            let mut journal = self.wifi.journal();
            if let Some(line) = journal.settings(status.auto_mode, status.connector, active_phones)
            {
                log::info!("{line}");
            }
            let reason = if !status.auto_mode {
                Some("interrupteur du mode automatique éteint")
            } else if !status.linked {
                Some(no_box.as_str())
            } else if active_phones == 0 {
                Some("aucun téléphone associé à un compte actif")
            } else if matches!(observed, Observed::Frozen(_)) || status.link != Link::Ok {
                Some("la box ne répond pas, mode figé")
            } else {
                None
            };
            if let Some(line) = journal.condition(reason) {
                log::info!("{line}");
            }
        }
        match observed {
            Observed::Fresh => {}
            Observed::Skipped | Observed::Frozen(_) => {
                report.link = self.wifi.status().link;
                // Sans box (raccourcis seuls), ou entre deux relevés : la maison vide restée en
                // Présent est revue quand même. Box muette : `recheck_empty_house` ne conclut rien.
                report.mode = self.recheck_empty_house(people);
                return report;
            }
        }
        report.link = Link::Ok;
        self.wifi.confirm_takeover();
        {
            let unlisted: Vec<String> = self
                .wifi
                .unlisted_phones()
                .into_iter()
                .filter(|id| people.is_active(id))
                .collect();
            let newly = self.wifi.journal().newly_unlisted(&unlisted);
            for id in newly {
                log::info!(
                    "présence Wi-Fi : le téléphone de {} n'apparaît dans aucun relevé alors que la box répond (nom d'appareil peut-être changé)",
                    name_of(&id)
                );
            }
        }
        let delay = self.wifi.away_delay_s();
        for (user_id, sighting) in self.wifi.sightings() {
            if !people.is_active(&user_id) {
                continue;
            }
            let seen = match (sighting.active_since, sighting.inactive_since) {
                (Some(_), _) => Some(true),
                (None, Some(_)) => Some(false),
                (None, None) => None,
            };
            if let Some(seen) = seen {
                let changed = self.wifi.journal().phone_seen(&user_id, seen);
                if changed {
                    if seen {
                        log::info!("présence Wi-Fi : téléphone de {} vu", name_of(&user_id));
                    } else {
                        log::info!(
                            "présence Wi-Fi : téléphone de {} plus vu (départ compté après {} min sans le voir)",
                            name_of(&user_id),
                            (delay / 60.0).round()
                        );
                    }
                }
            }
            let declared = self.presence.get(&user_id);
            let Some(state) = presence::wifi_vote(declared.as_ref(), &sighting, now, delay) else {
                continue;
            };
            match self.presence.declare_at(&user_id, state, Source::Wifi, now) {
                Ok(true) => {
                    log::info!(
                        "présence Wi-Fi : {} {}",
                        name_of(&user_id),
                        match state {
                            Whereabouts::Home => "est arrivé(e) (téléphone vu)",
                            Whereabouts::Away => {
                                "est parti(e) (délai écoulé sans voir le téléphone)"
                            }
                        }
                    );
                    self.audit.record(
                        Entry::new(Action::Presence, &wifi_who(people, &user_id))
                            .target(match state {
                                Whereabouts::Home => "home",
                                Whereabouts::Away => "away",
                            })
                            .source(Origin::Automatic)
                            .detail("wifi")
                            .at(now),
                    );
                    report.declared.push((user_id, state));
                }
                Ok(false) => {}
                Err(e) => log::error!("présence par le Wi-Fi non enregistrée : {e:#}"),
            }
        }
        report.mode = self.apply_wifi_rule(&report.declared, people);
        if report.mode.is_none() {
            report.mode = self.recheck_empty_house(people);
        }
        report
    }

    /// La maison est-elle restée en **Présent** alors que plus personne n'y est ? (#37)
    ///
    /// Un départ n'arme la maison qu'au moment où il est compté. S'il n'a pas pu l'armer (la box ne
    /// répondait pas, ou la maison était en Nuit et une règle l'a remise en Présent ensuite), plus
    /// aucun départ ne viendra : la maison resterait en Présent, vide. Revu à chaque tour du relevé
    /// (toutes les 2 minutes environ, et aussitôt après un relevé réussi). Passe en Absent seulement si :
    ///
    /// - l'interrupteur du mode automatique est allumé et la maison est en Présent ;
    /// - quand la box sert de source (une box reliée et un téléphone associé à un compte actif),
    ///   son dernier relevé a réussi : sinon « qui est là » peut être périmé ;
    /// - au moins une personne active a dit où elle est, et aucune n'est « à la maison » ;
    /// - Présent a été décidé par la maison elle-même (règle de présence, automatisation), ou un
    ///   départ a été dit **après** : un Présent choisi à la main est respecté jusqu'au départ suivant.
    ///
    /// La décision se prend sous le verrou du mode. Rend le mode pris.
    pub(crate) fn recheck_empty_house(&self, people: &dyn People) -> Option<HomeMode> {
        if !self.wifi.auto_mode() || self.mode() != HomeMode::Present {
            return None;
        }
        let status = self.wifi.status();
        let wifi_source = status.linked
            && self
                .wifi
                .phones()
                .iter()
                .any(|p| people.is_active(&p.user_id));
        if wifi_source && status.link != Link::Ok {
            return None;
        }
        // La date du dernier mot de la maison vide, ou `None` : quelqu'un est là (ou personne n'a
        // rien dit).
        let empty_since = || -> Option<f64> {
            let all = self.presence.all();
            let active: Vec<&presence::Declared> = all
                .iter()
                .filter(|d| people.is_active(&d.user_id))
                .collect();
            if active.is_empty() || active.iter().any(|d| d.state == Whereabouts::Home) {
                return None;
            }
            active.iter().map(|d| d.last_word()).reduce(f64::max)
        };
        empty_since()?;
        let held = std::cell::Cell::new(false);
        let result = self.set_mode_if_as(
            |current| {
                if current != HomeMode::Present {
                    return None;
                }
                let last_word = empty_since()?;
                let (word_then, automatic) =
                    *self.mode_set.lock().unwrap_or_else(|e| e.into_inner());
                if !automatic && last_word <= word_then {
                    held.set(true);
                    return None;
                }
                Some(HomeMode::Absent)
            },
            ModeSource::Presence,
            ModeCause {
                who: Who::default(),
                origin: Origin::Automatic,
                detail: Some("maison vide".to_string()),
            },
            true,
        );
        let was_held = self.wifi.journal().empty_house_held(held.get());
        if held.get() && !was_held {
            log::info!(
                "présence : plus personne à la maison, mais Présent a été choisi à la main : la maison reste en Présent jusqu'au prochain départ"
            );
        }
        match result {
            Ok(Some(mode)) => {
                log::info!(
                    "présence : plus personne à la maison et la maison était restée en Présent : elle passe en {}",
                    mode.label()
                );
                Some(mode)
            }
            Ok(None) => None,
            Err(e) => {
                log::warn!("mode automatique non appliqué : {e:?}");
                None
            }
        }
    }

    /// La règle du mode automatique, pour ce que le relevé vient de changer. Rend le mode pris.
    /// Cette règle-ci ne vaut que pour la source Wi-Fi : sans téléphone relié à un compte actif,
    /// un relevé n'a rien à dire.
    fn apply_wifi_rule(
        &self,
        changes: &[(String, Whereabouts)],
        people: &dyn People,
    ) -> Option<HomeMode> {
        if changes.is_empty() || !self.wifi.auto_mode() {
            return None;
        }
        // Zéro téléphone relié à un compte actif : la règle ne se déclenche jamais.
        if !self
            .wifi
            .phones()
            .iter()
            .any(|p| people.is_active(&p.user_id))
        {
            return None;
        }
        // Une arrivée l'emporte sur un départ au même relevé : on ne risque jamais d'armer la maison
        // pendant que quelqu'un rentre.
        let (user_id, movement, detail) =
            if let Some((id, _)) = changes.iter().find(|(_, s)| *s == Whereabouts::Home) {
                (id, Movement::Arrival, "arrivée")
            } else {
                let (id, _) = changes.iter().find(|(_, s)| *s == Whereabouts::Away)?;
                (id, Movement::LastDeparture, "départ")
            };
        let cause = ModeCause {
            who: wifi_who(people, user_id),
            origin: Origin::Automatic,
            detail: Some(detail.to_string()),
        };
        // Le départ se décide sous le verrou du mode : quelqu'un d'autre déclaré à la maison (par le
        // Wi-Fi, un raccourci ou l'app) au dernier moment, et la maison n'est pas armée.
        let ignored = std::cell::Cell::new(None::<String>);
        let result = self.set_mode_if(
            |current| {
                if movement == Movement::LastDeparture
                    && self.someone_else_home("", |id| people.is_active(id))
                {
                    ignored.set(Some("une autre personne est encore à la maison".into()));
                    return None;
                }
                let mode = presence::auto_mode(movement, current);
                if mode.is_none() {
                    ignored.set(Some(format!(
                        "mode {} : la règle ne le change pas",
                        current.label()
                    )));
                }
                mode
            },
            ModeSource::Presence,
            cause,
        );
        if let Some(why) = ignored.take() {
            log::info!(
                "présence Wi-Fi : {detail} de {} sans effet sur le mode ({why})",
                people
                    .name(user_id)
                    .unwrap_or_else(|| "compte inconnu".into())
            );
        }
        match result {
            Ok(mode) => mode,
            Err(e) => {
                log::warn!("mode automatique non appliqué : {e:?}");
                None
            }
        }
    }

    /// Attribue (ou retire, `None`) le téléphone d'un compte. `phones_only` : un membre ne peut
    /// choisir que parmi les noms de téléphones ; l'administrateur, parmi tous les appareils libres.
    /// Ce que le Wi-Fi avait dit de la personne est oublié (un ancien téléphone ne garde pas la maison
    /// « occupée »).
    pub fn wifi_assign(
        &self,
        user_id: &str,
        host: Option<&str>,
        phones_only: bool,
        who: &Who,
        target_name: &str,
    ) -> Result<bool, AssignError> {
        let changed = self.wifi.assign(user_id, host, phones_only)?;
        if changed {
            if let Err(e) = self.presence.forget_wifi(user_id) {
                log::error!("présence par le Wi-Fi non effacée : {e:#}");
            }
            self.audit.record(
                Entry::new(Action::Phone, who)
                    .target(target_name)
                    .detail(if host.is_some() { "set" } else { "cleared" }),
            );
        }
        Ok(changed)
    }

    /// Ajoute un appareil à ce compte sans retirer les autres (le même téléphone vu sur l'autre
    /// réseau Wi-Fi de la box). Ce que le Wi-Fi avait dit de la personne est gardé.
    pub fn wifi_add_phone(
        &self,
        user_id: &str,
        host: &str,
        phones_only: bool,
        who: &Who,
        target_name: &str,
    ) -> Result<bool, AssignError> {
        let changed = self.wifi.add_phone(user_id, host, phones_only)?;
        if changed {
            self.audit.record(
                Entry::new(Action::Phone, who)
                    .target(target_name)
                    .detail("added"),
            );
        }
        Ok(changed)
    }

    /// Retire un seul appareil de ce compte ; les autres restent, et avec eux ce que le Wi-Fi avait
    /// dit de la personne (le prochain relevé le recalcule).
    pub fn wifi_remove_phone(
        &self,
        user_id: &str,
        host: &str,
        who: &Who,
        target_name: &str,
    ) -> Result<bool, AssignError> {
        let mine = self.wifi.phones_of(user_id);
        if !mine.iter().any(|h| h.eq_ignore_ascii_case(host.trim())) {
            return Err(AssignError::NotMine);
        }
        if mine.len() == 1 {
            // Le dernier : comme « aucun téléphone ».
            return self.wifi_assign(user_id, None, false, who, target_name);
        }
        let changed = self.wifi.remove_phone(user_id, host)?;
        if changed {
            self.audit.record(
                Entry::new(Action::Phone, who)
                    .target(target_name)
                    .detail("removed"),
            );
        }
        Ok(changed)
    }

    /// Relie la box : l'adresse est contrôlée, le mot de passe est **essayé** (une liste doit revenir)
    /// avant d'être gardé, puis l'extension Bbox est réglée et activée : c'est elle qui garde
    /// l'adresse et le mot de passe (`extensions.json`). Rien n'est enregistré si la box refuse ou ne
    /// répond pas. La box se règle seulement là, dans Ostal Server (l'app web la montre en lecture seule).
    pub fn wifi_link(&self, url: &str, password: &str, who: &Who) -> Result<(), LinkError> {
        use crate::extensions::{bbox, Update};
        use crate::wifi::connector::BoxError;
        let url = bbox::check_url(url).map_err(|_| LinkError::BadUrl)?;
        if password.is_empty() || password.len() > 200 || password.chars().any(char::is_control) {
            return Err(LinkError::BadPassword);
        }
        self.extensions
            .bbox()
            .allow_attempt(crate::security::now())
            .map_err(LinkError::TooSoon)?;
        let first = !self.wifi.status().linked;
        self.extensions
            .bbox()
            .probe(&url, password)
            .map_err(|e| match e {
                BoxError::Refused => {
                    self.audit
                        .record(Entry::new(Action::BoxSetting, who).detail("refused"));
                    LinkError::Refused
                }
                BoxError::Busy => LinkError::Busy,
                BoxError::NoSession => LinkError::NoSession,
                BoxError::Unreachable => LinkError::Unreachable,
            })?;
        let mut update = Update {
            enabled: Some(true),
            config: Some(serde_json::json!({ "url": url })),
            ..Update::default()
        };
        update
            .secrets
            .insert(bbox::PASSWORD.to_string(), Some(password.to_string()));
        self.extensions.update(bbox::ID, update).map_err(|e| {
            log::error!("réglages de la box non enregistrés : {e:?}");
            LinkError::Storage
        })?;
        self.extensions.bbox().proved();
        // Premier relevé tout de suite : la liste des appareils est là sans attendre 2 minutes.
        self.wifi.observe(crate::security::now(), true);
        self.audit
            .record(Entry::new(Action::BoxSetting, who).detail(if first {
                "linked"
            } else {
                "password"
            }));
        Ok(())
    }

    /// Délie la box : mot de passe effacé et extension Bbox désactivée.
    pub fn wifi_unlink(&self, who: &Who) -> Result<(), LinkError> {
        use crate::extensions::{bbox, Update};
        let mut update = Update {
            enabled: Some(false),
            ..Update::default()
        };
        update.secrets.insert(bbox::PASSWORD.to_string(), None);
        // L'ancien réglage de `box.json` d'abord (reprise échouée ou fichier non nettoyé) : il ne doit
        // pas rallumer la box au prochain démarrage.
        self.wifi.clear_legacy().map_err(|_| LinkError::Storage)?;
        self.extensions.bbox().clear_legacy();
        match self.extensions.update(bbox::ID, update) {
            Ok(_) => {}
            // Extensions illisibles et sans entrée : il n'y a rien à effacer dedans.
            Err(_) if self.extensions.is_read_only() && !self.extensions.has_entry(bbox::ID) => {}
            Err(e) => {
                log::error!("réglages de la box non enregistrés : {e:?}");
                return Err(LinkError::Storage);
            }
        }
        self.wifi.observe(crate::security::now(), true);
        self.audit
            .record(Entry::new(Action::BoxSetting, who).detail("unlinked"));
        Ok(())
    }

    /// L'interrupteur « Changer le mode de la maison selon la présence ».
    pub fn wifi_set_auto_mode(&self, on: bool, who: &Who) -> Result<(), &'static str> {
        let before = self.wifi.auto_mode();
        self.wifi.set_auto_mode(on)?;
        if before != on {
            self.audit
                .record(Entry::new(Action::BoxSetting, who).detail(if on {
                    "auto_on"
                } else {
                    "auto_off"
                }));
        }
        Ok(())
    }

    /// Le délai avant de compter un départ vu seulement sur le Wi-Fi (minutes), noté au journal quand
    /// il change. Appelé par la page Présence d'Ostal Server.
    pub fn wifi_set_away_delay(&self, minutes: u32, who: &Who) -> Result<(), &'static str> {
        let before = self.wifi.status().away_delay_min;
        self.wifi.set_away_delay_min(minutes)?;
        let after = self.wifi.status().away_delay_min;
        if before != after {
            self.audit.record(
                Entry::new(Action::BoxSetting, who)
                    .target(after.to_string())
                    .detail("delay"),
            );
        }
        Ok(())
    }

    /// Où est chacun d'après ce qu'il a déclaré (raccourci, session, téléphone sur le Wi-Fi), pour
    /// les personnes actives seulement.
    pub fn presence_of(&self, people: &dyn People) -> Vec<presence::Declared> {
        self.presence
            .all()
            .into_iter()
            .filter(|d| people.is_active(&d.user_id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::super::tests::{hub_with, temp};
    use super::*;
    use crate::audit::Filter;
    use crate::wifi::connector::testing::Fake as FakeBox;
    use crate::wifi::connector::BoxError;
    use crate::wifi::Wifi;

    struct Crew(Mutex<HashMap<String, (String, bool)>>);

    impl Crew {
        fn new(people: &[(&str, &str)]) -> Crew {
            Crew(Mutex::new(
                people
                    .iter()
                    .map(|(id, name)| (id.to_string(), (name.to_string(), true)))
                    .collect(),
            ))
        }

        fn deactivate(&self, id: &str) {
            self.0.lock().unwrap().get_mut(id).unwrap().1 = false;
        }
    }

    impl People for Crew {
        fn is_active(&self, id: &str) -> bool {
            self.0.lock().unwrap().get(id).is_some_and(|p| p.1)
        }

        fn name(&self, id: &str) -> Option<String> {
            self.0.lock().unwrap().get(id).map(|p| p.0.clone())
        }
    }

    const SAM: &str = "iPhone-de-Sam";
    const LEA: &str = "Galaxy-de-Lea";
    const NAS: &str = "NAS-salon";

    struct Rig {
        hub: Hub,
        fake: FakeBox,
        crew: Crew,
        dir: std::path::PathBuf,
        /// Le temps du test (secondes Unix, à partir de maintenant).
        t0: f64,
        _rx: CommandRx,
    }

    type CommandRx = tokio::sync::mpsc::UnboundedReceiver<crate::events::Command>;

    /// Une maison avec Sam et Léa, la box reliée, les deux téléphones attribués. Délai d'absence : 10 min.
    fn rig(tag: &str) -> Rig {
        let dir = temp(tag);
        let (mut hub, rx) = hub_with(&dir, 16);
        let fake = FakeBox::default();
        fake.set(&[(SAM, true), (LEA, true), (NAS, true)]);
        hub.wifi = Wifi::open(
            &crate::security::server_dir(&dir).unwrap(),
            vec![Arc::new(fake.clone())],
        );
        // Premier relevé : la liste des appareils est connue (les téléphones s'attribuent d'après elle).
        hub.wifi.observe(crate::security::now(), true);
        let crew = Crew::new(&[("sam", "Sam"), ("lea", "Léa")]);
        let who = Who::server_app();
        assert!(hub
            .wifi_assign("sam", Some(SAM), true, &who, "Sam")
            .unwrap());
        assert!(hub
            .wifi_assign("lea", Some(LEA), true, &who, "Léa")
            .unwrap());
        Rig {
            hub,
            fake,
            crew,
            dir,
            t0: crate::security::now(),
            _rx: rx,
        }
    }

    impl Rig {
        fn poll(&self, dt: f64) -> WifiReport {
            self.hub.wifi_poll_at(self.t0 + dt, &self.crew, true)
        }

        fn mode(&self) -> HomeMode {
            self.hub.mode()
        }

        fn set_mode(&self, mode: HomeMode) {
            self.hub.set_mode(mode, ModeSource::Web).unwrap();
        }

        fn auto(&self, on: bool) {
            self.hub.wifi_set_auto_mode(on, &Who::server_app()).unwrap();
        }

        fn state_of(&self, id: &str) -> Option<Whereabouts> {
            self.hub.presence.get(id).map(|d| d.state)
        }

        /// Sam et Léa sont chez eux, vus par la box.
        fn both_home(&self) {
            self.fake.set(&[(SAM, true), (LEA, true), (NAS, true)]);
            self.poll(0.0);
        }

        /// Léa et/ou Sam partent : sont absents de la liste active.
        fn only(&self, present: &[&str]) {
            self.fake.set(&[
                (SAM, present.contains(&"sam")),
                (LEA, present.contains(&"lea")),
                (NAS, true),
            ]);
        }

        /// Laisse passer le délai d'absence en relevant la box avant et après.
        fn wait_for_departure(&self, from: f64) -> WifiReport {
            self.poll(from + 1.0);
            self.poll(from + 301.0);
            self.poll(from + 599.0);
            self.poll(from + 1.0 + 601.0)
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn the_switch_is_off_by_default_and_presence_never_touches_the_mode_while_it_is_off() {
        let r = rig("wifi-off");
        assert!(!r.hub.wifi().auto_mode());
        assert!(!r.hub.wifi().status().auto_mode);
        r.both_home();
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        r.only(&[]);
        r.wait_for_departure(100.0);
        // Tout le monde est parti, mais l'interrupteur est éteint : la maison ne bouge pas.
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Present);
        // L'interrupteur reste éteint dans le fichier, y compris après un redémarrage.
        r.auto(false);
        let file = std::fs::read_to_string(r.dir.join("serveur/box.json")).unwrap();
        assert!(file.contains("\"auto_mode\": false"), "{file}");
        let reopened = Wifi::open(&r.dir.join("serveur"), vec![Arc::new(r.fake.clone())]);
        assert!(!reopened.auto_mode());
    }

    #[test]
    fn a_folder_without_box_settings_starts_unlinked_with_the_switch_off() {
        let dir = temp("wifi-legacy");
        // Un dossier à la forme de la 2.0.0 : ni box.json ni telephones.json.
        std::fs::create_dir_all(dir.join("serveur")).unwrap();
        let (hub, _rx) = hub_with(&dir, 16);
        let status = hub.wifi().status();
        assert!(!status.linked);
        assert!(!status.auto_mode);
        assert_eq!(status.link, Link::None);
        assert!(hub.wifi().phones().is_empty());
        // L'interrupteur peut être allumé sans box : la règle ne suit alors que les raccourcis.
        hub.wifi_set_auto_mode(true, &Who::server_app()).unwrap();
        assert!(hub.wifi().auto_mode() && hub.wifi().status().auto_mode);
        // Aucun relevé sans box : rien n'est tenté, rien ne change.
        let crew = Crew::new(&[("sam", "Sam")]);
        let report = hub.wifi_poll_at(1.0, &crew, true);
        assert_eq!(report.link, Link::None);
        assert!(report.declared.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn with_no_linked_phone_the_rule_never_fires() {
        let r = rig("wifi-zero");
        r.auto(true);
        r.set_mode(HomeMode::Absent);
        // On retire les deux téléphones : plus aucun téléphone relié.
        let who = Who::server_app();
        r.hub.wifi_assign("sam", None, true, &who, "Sam").unwrap();
        r.hub.wifi_assign("lea", None, true, &who, "Léa").unwrap();
        assert!(r.hub.wifi().phones().is_empty());
        r.fake.set(&[(SAM, true), (LEA, true), (NAS, true)]);
        let report = r.poll(0.0);
        assert!(report.declared.is_empty());
        assert_eq!(r.mode(), HomeMode::Absent);
        // Même appelée de force avec une arrivée toute prête, la règle ne fait rien.
        assert_eq!(
            r.hub
                .apply_wifi_rule(&[("sam".to_string(), Whereabouts::Home)], &r.crew),
            None
        );
        assert_eq!(r.mode(), HomeMode::Absent);
    }

    #[test]
    fn phones_of_deactivated_accounts_do_not_count() {
        let r = rig("wifi-inactive");
        r.auto(true);
        r.set_mode(HomeMode::Absent);
        r.crew.deactivate("sam");
        r.crew.deactivate("lea");
        r.fake.set(&[(SAM, true), (LEA, true)]);
        let report = r.poll(0.0);
        assert!(report.declared.is_empty());
        assert_eq!(r.mode(), HomeMode::Absent);
    }

    #[test]
    fn an_unreachable_box_freezes_the_mode_and_never_means_nobody_is_home() {
        let r = rig("wifi-frozen");
        r.auto(true);
        r.both_home();
        assert_eq!(r.mode(), HomeMode::Present);
        // La box ne répond plus pendant des heures.
        r.fake.fail(BoxError::Unreachable);
        for dt in [100.0, 1_000.0, 10_000.0, 100_000.0] {
            let report = r.poll(dt);
            assert_eq!(report.link, Link::Unreachable);
            assert!(report.declared.is_empty());
            assert_eq!(report.mode, None);
        }
        assert_eq!(r.mode(), HomeMode::Present);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Home));
        // Une liste où plus personne n'est actif ressemble à une box qui vient de redémarrer :
        // elle est ignorée aussi.
        r.fake.set(&[(SAM, false), (LEA, false)]);
        for dt in [200_000.0, 300_000.0] {
            assert_eq!(r.poll(dt).link, Link::Unreachable);
        }
        assert_eq!(r.mode(), HomeMode::Present);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
    }

    #[test]
    fn a_box_that_comes_back_does_not_count_an_absence_it_did_not_watch() {
        let r = rig("wifi-comeback");
        r.auto(true);
        r.both_home();
        r.only(&[]);
        r.poll(100.0); // l'absence commence à être comptée
        r.fake.fail(BoxError::Unreachable);
        r.poll(300.0); // panne : le compte repart de zéro
        r.only(&[]);
        let back = r.poll(1_000.0); // un seul relevé depuis la panne : trop tôt
        assert!(back.declared.is_empty());
        assert_eq!(r.mode(), HomeMode::Present);
        // Dix minutes après ce relevé, l'absence compte.
        let later = r.poll(1_000.0 + 600.0);
        assert_eq!(later.declared.len(), 2);
        assert_eq!(r.mode(), HomeMode::Absent);
    }

    #[test]
    fn a_refused_password_freezes_everything_and_is_not_replayed() {
        let r = rig("wifi-refused");
        r.auto(true);
        r.both_home();
        let before = r.fake.calls();
        r.fake.fail(BoxError::Refused);
        let report = r.poll(500.0);
        assert_eq!(report.link, Link::Refused);
        assert_eq!(r.mode(), HomeMode::Present);
        assert_eq!(r.fake.calls(), before + 1);
        // La box pourrait bloquer l'accès après des essais ratés : plus aucun relevé.
        for dt in [1_000.0, 2_000.0, 3_000.0] {
            let report = r.poll(dt);
            assert_eq!(report.link, Link::Refused);
        }
        assert_eq!(r.fake.calls(), before + 1);
        // Un nouveau mot de passe (les réglages de l'extension changent) relance les relevés.
        r.fake.set(&[(SAM, true), (LEA, true)]);
        r.fake.bump();
        assert_eq!(r.poll(4_000.0).link, Link::Ok);
    }

    #[test]
    fn a_box_that_limits_attempts_freezes_the_house_and_comes_back_by_itself() {
        let r = rig("wifi-busy");
        r.auto(true);
        r.both_home();
        r.fake.fail(BoxError::Busy);
        assert_eq!(r.poll(500.0).link, Link::Unreachable);
        assert_eq!(r.mode(), HomeMode::Present);
        // Sans changer les réglages.
        r.fake.set(&[(SAM, true), (LEA, true)]);
        assert_eq!(r.poll(1_000.0).link, Link::Ok);
    }

    #[test]
    fn night_and_holidays_are_chosen_by_hand_and_an_absence_never_leaves_them() {
        let r = rig("wifi-manual");
        r.auto(true);
        r.both_home();
        // Nuit : tout le monde part, la maison reste en Nuit.
        r.set_mode(HomeMode::Nuit);
        r.only(&[]);
        r.wait_for_departure(100.0);
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Nuit);
        // Une arrivée pendant la nuit ne change rien non plus.
        r.only(&["sam"]);
        let report = r.poll(2_000.0);
        assert_eq!(
            report.declared,
            vec![("sam".to_string(), Whereabouts::Home)]
        );
        assert_eq!(report.mode, None);
        assert_eq!(r.mode(), HomeMode::Nuit);
        // Vacances : un départ ne fait rien (la maison est déjà armée), une arrivée remet Présent.
        r.set_mode(HomeMode::Vacances);
        r.only(&[]);
        r.wait_for_departure(3_000.0);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Vacances);
        r.only(&["lea"]);
        let report = r.poll(5_000.0);
        assert_eq!(report.mode, Some(HomeMode::Present));
        assert_eq!(r.mode(), HomeMode::Present);
    }

    #[test]
    fn the_house_is_armed_when_the_last_person_leaves_and_comes_back_with_the_first_arrival() {
        let r = rig("wifi-rule");
        r.auto(true);
        r.both_home();
        // Sam part : Léa est encore là, la maison ne change pas.
        r.only(&["lea"]);
        r.wait_for_departure(100.0);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Present);
        // Léa part à son tour : plus personne, Absent.
        r.only(&[]);
        let report = r.wait_for_departure(2_000.0);
        assert_eq!(
            report.declared,
            vec![("lea".to_string(), Whereabouts::Away)]
        );
        assert_eq!(r.mode(), HomeMode::Absent);
        // Sam rentre : Présent dès l'arrivée vue, sans attendre.
        r.only(&["sam"]);
        let report = r.poll(4_000.0);
        assert_eq!(report.mode, Some(HomeMode::Present));
        assert_eq!(r.mode(), HomeMode::Present);
        // Une absence plus courte que le délai ne compte pas (iPhone en veille).
        r.only(&[]);
        r.poll(4_100.0);
        r.poll(4_400.0);
        r.only(&["sam"]);
        let report = r.poll(4_500.0);
        assert!(report.declared.is_empty());
        assert_eq!(r.mode(), HomeMode::Present);
    }

    /// #37, cas de la box : la dernière personne dit « Je pars » pendant que la box ne répond pas.
    /// Le départ ne peut pas armer la maison ; quand la box revient, la maison vide passe en Absent.
    #[test]
    fn a_departure_the_box_could_not_confirm_arms_the_house_when_the_box_comes_back() {
        let r = rig("wifi-empty-box");
        r.auto(true);
        r.both_home();
        r.only(&["sam"]);
        r.wait_for_departure(100.0);
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Present);
        r.fake.fail(BoxError::Unreachable);
        assert_eq!(r.poll(1_000.0).link, Link::Unreachable);
        r.hub
            .presence
            .declare_at("sam", Whereabouts::Away, Source::Shortcut, r.t0 + 1_010.0)
            .unwrap();
        let followed = r
            .hub
            .follow_presence(
                "sam",
                Whereabouts::Away,
                |id| r.crew.is_active(id),
                &Who::default(),
            )
            .unwrap();
        assert!(followed.box_down);
        assert_eq!(r.mode(), HomeMode::Present);
        // Tant que la box ne répond pas, rien n'est conclu.
        assert_eq!(r.poll(1_200.0).mode, None);
        assert_eq!(r.mode(), HomeMode::Present);
        // La box revient : plus personne n'est là, la maison passe en Absent.
        r.only(&[]);
        let report = r.poll(1_400.0);
        assert_eq!(report.mode, Some(HomeMode::Absent));
        assert_eq!(r.mode(), HomeMode::Absent);
    }

    /// #37, cas de la nuit : la dernière personne part en mode Nuit (le mode ne bouge pas, voulu),
    /// puis une automatisation remet la maison en Présent le matin : elle repasse en Absent.
    #[test]
    fn a_house_put_back_in_present_by_a_rule_while_empty_is_armed() {
        let r = rig("wifi-empty-night");
        r.auto(true);
        r.both_home();
        r.set_mode(HomeMode::Nuit);
        r.only(&[]);
        r.wait_for_departure(100.0);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Nuit);
        r.hub
            .set_mode(
                HomeMode::Present,
                ModeSource::Rule {
                    name: "Réveil".into(),
                },
            )
            .unwrap();
        assert_eq!(r.mode(), HomeMode::Present);
        let report = r.poll(1_000.0);
        assert_eq!(report.mode, Some(HomeMode::Absent));
        // Sans box (raccourcis seuls), le tour du relevé suffit aussi.
        let r = rig("wifi-empty-night-nobox");
        r.auto(true);
        r.fake.set_ready(false);
        for id in ["sam", "lea"] {
            r.hub
                .presence
                .declare_at(id, Whereabouts::Away, Source::Shortcut, r.t0 + 10.0)
                .unwrap();
        }
        r.hub
            .set_mode(
                HomeMode::Present,
                ModeSource::Rule {
                    name: String::new(),
                },
            )
            .unwrap();
        assert_eq!(r.poll(20.0).mode, Some(HomeMode::Absent));
    }

    /// Un Présent choisi à la main est respecté, même maison vide, jusqu'au départ suivant.
    #[test]
    fn a_present_chosen_by_hand_is_kept_until_someone_leaves_after_it() {
        let r = rig("wifi-empty-hand");
        r.auto(true);
        r.both_home();
        r.set_mode(HomeMode::Nuit);
        r.only(&[]);
        r.wait_for_departure(100.0);
        assert_eq!(r.mode(), HomeMode::Nuit);
        // Quelqu'un choisit Présent dans l'app (un invité garde la maison, par exemple).
        r.set_mode(HomeMode::Present);
        for dt in [1_000.0, 2_000.0, 3_000.0] {
            assert_eq!(r.poll(dt).mode, None);
        }
        assert_eq!(r.mode(), HomeMode::Present);
        // Un raccourci de mode, un widget ou un agent : choisis aussi.
        r.set_mode(HomeMode::Nuit);
        r.hub
            .set_mode(HomeMode::Present, ModeSource::Shortcut)
            .unwrap();
        assert_eq!(r.poll(3_500.0).mode, None);
        // Interrupteur éteint : jamais.
        r.auto(false);
        r.hub
            .set_mode(
                HomeMode::Present,
                ModeSource::Rule {
                    name: String::new(),
                },
            )
            .unwrap();
        assert_eq!(r.poll(3_600.0).mode, None);
        r.auto(true);
        r.set_mode(HomeMode::Present);
        // Un départ dit après ce choix le lève : la maison vide passe en Absent.
        r.hub
            .presence
            .declare_at("sam", Whereabouts::Away, Source::Shortcut, r.t0 + 4_000.0)
            .unwrap();
        assert_eq!(r.poll(4_010.0).mode, Some(HomeMode::Absent));
        // Quelqu'un à la maison : rien.
        r.hub
            .set_mode(
                HomeMode::Present,
                ModeSource::Rule {
                    name: String::new(),
                },
            )
            .unwrap();
        r.only(&["lea"]);
        r.poll(4_100.0);
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Home));
        assert_eq!(r.poll(4_200.0).mode, None);
        assert_eq!(r.mode(), HomeMode::Present);
    }

    #[test]
    fn a_shortcut_said_after_the_phone_left_beats_the_wifi() {
        let r = rig("wifi-shortcut");
        r.auto(true);
        r.both_home();
        r.only(&["lea"]);
        r.poll(100.0); // le téléphone de Sam n'est plus vu
                       // « Je rentre » dit juste après : plus récent que le début de l'absence.
        r.hub
            .presence
            .declare_at("sam", Whereabouts::Home, Source::Shortcut, r.t0 + 200.0)
            .unwrap();
        let report = r.poll(900.0);
        assert!(report.declared.is_empty());
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
    }

    #[test]
    fn someone_declared_home_by_a_shortcut_keeps_the_house_awake() {
        let r = rig("wifi-others");
        r.auto(true);
        // Adam n'a pas de téléphone relié mais dit « Je rentre » avec son raccourci.
        r.hub
            .presence
            .declare_at("adam", Whereabouts::Home, Source::Shortcut, r.t0)
            .unwrap();
        let crew = Crew::new(&[("sam", "Sam"), ("lea", "Léa"), ("adam", "Adam")]);
        let poll = |dt: f64| r.hub.wifi_poll_at(r.t0 + dt, &crew, true);
        poll(0.0);
        r.only(&[]);
        poll(100.0);
        poll(800.0);
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        assert_eq!(r.mode(), HomeMode::Present);
    }

    /// « Je pars » / « Je rentre » suivent la même règle que le Wi-Fi, et seulement si l'interrupteur
    /// est allumé : interrupteur × mode, pour une arrivée comme pour un départ.
    #[test]
    fn the_shortcuts_follow_the_same_switch_and_the_same_rule_as_the_wifi() {
        use HomeMode::*;
        use Whereabouts::*;
        // (interrupteur, mode au départ, ce qu'on dit, mode attendu)
        let cases = [
            // Éteint : le comportement d'avant, direct (Nuit et Vacances respectés).
            (false, Present, Away, Absent),
            (false, Absent, Home, Present),
            (false, Vacances, Home, Present),
            (false, Nuit, Away, Nuit),
            (false, Nuit, Home, Nuit),
            (false, Vacances, Away, Vacances),
            (true, Present, Away, Absent),
            (true, Nuit, Away, Nuit),
            (true, Vacances, Away, Vacances),
            (true, Absent, Away, Absent),
            (true, Absent, Home, Present),
            (true, Vacances, Home, Present),
            (true, Nuit, Home, Nuit),
            (true, Present, Home, Present),
        ];
        for (i, (on, start, said, expected)) in cases.into_iter().enumerate() {
            let r = rig(&format!("wifi-shortcut-{i}"));
            r.auto(on);
            r.set_mode(start);
            let followed = r
                .hub
                .follow_presence("sam", said, |id| r.crew.is_active(id), &Who::default())
                .unwrap();
            assert_eq!(r.mode(), expected, "interrupteur {on}, {start:?}, {said:?}");
            assert_eq!(followed.mode, expected);
            assert_eq!(followed.changed, expected != start);
            assert_eq!(followed.auto, on);
        }
        // Box injoignable : un « Je pars » n'arme pas la maison (les relevés peuvent être périmés),
        // mais une arrivée désarme.
        let r = rig("wifi-shortcut-down");
        r.auto(true);
        r.both_home();
        r.fake.fail(BoxError::Unreachable);
        assert_eq!(r.poll(10_000.0).link, Link::Unreachable);
        r.hub
            .presence
            .declare_at("lea", Away, Source::Wifi, r.t0 - 100.0)
            .unwrap();
        let followed = r
            .hub
            .follow_presence("sam", Away, |id| r.crew.is_active(id), &Who::default())
            .unwrap();
        assert!(followed.box_down && !followed.changed);
        assert_eq!(r.mode(), HomeMode::Present);
        assert_eq!(
            presence::message(Away, &followed, &[]),
            "La box ne répond pas : la maison reste en Présent."
        );
        r.set_mode(HomeMode::Absent);
        let followed = r
            .hub
            .follow_presence("sam", Home, |id| r.crew.is_active(id), &Who::default())
            .unwrap();
        assert!(followed.changed && !followed.box_down);
        assert_eq!(r.mode(), HomeMode::Present);
        // Sans téléphone relié à un compte actif, la règle marche avec les seuls raccourcis.
        let r = rig("wifi-shortcut-nophone");
        r.auto(true);
        r.hub
            .wifi_assign("sam", None, true, &Who::server_app(), "Sam")
            .unwrap();
        r.hub
            .wifi_assign("lea", None, true, &Who::server_app(), "Léa")
            .unwrap();
        r.set_mode(HomeMode::Present);
        let followed = r
            .hub
            .follow_presence("sam", Away, |id| r.crew.is_active(id), &Who::default())
            .unwrap();
        assert!(followed.auto && followed.changed && !followed.box_down);
        assert_eq!(r.mode(), HomeMode::Absent);
        // Quelqu'un d'autre est à la maison : la maison n'est pas armée.
        let r = rig("wifi-shortcut-other");
        r.auto(true);
        r.hub
            .presence
            .declare_at("lea", Home, Source::Shortcut, r.t0)
            .unwrap();
        let followed = r
            .hub
            .follow_presence("sam", Away, |id| r.crew.is_active(id), &Who::default())
            .unwrap();
        assert!(!followed.changed);
        assert_eq!(followed.others_home, vec!["lea".to_string()]);
        assert_eq!(r.mode(), HomeMode::Present);
    }

    #[test]
    fn shortcuts_work_without_a_box_and_say_what_the_house_became() {
        use Whereabouts::{Away, Home};
        let dir = temp("wifi-nobox");
        let (hub, _rx) = hub_with(&dir, 16);
        let crew = Crew::new(&[("sam", "Sam"), ("lea", "Léa")]);
        let active = |id: &str| crew.is_active(id);
        let who = Who::default();
        // Interrupteur éteint, sans box : comme avant, « Je pars » met la maison en Absent.
        let f = hub.follow_presence("sam", Away, active, &who).unwrap();
        assert!(!f.auto && f.changed && !f.box_down);
        assert_eq!(hub.mode(), HomeMode::Absent);
        assert_eq!(presence::message(Away, &f, &[]), "Maison en mode Absent.");
        let f = hub.follow_presence("sam", Home, active, &who).unwrap();
        assert!(f.changed);
        assert_eq!(hub.mode(), HomeMode::Present);
        // Éteint, la personne n'a pas à attendre les autres : l'ancien comportement.
        hub.presence
            .declare_at("lea", Home, Source::Shortcut, 10.0)
            .unwrap();
        hub.follow_presence("sam", Away, active, &who).unwrap();
        assert_eq!(hub.mode(), HomeMode::Absent);
        hub.follow_presence("sam", Home, active, &who).unwrap();
        // Allumé sans box : la règle suit les seuls raccourcis. Léa est là : pas d'armement.
        hub.wifi_set_auto_mode(true, &Who::server_app()).unwrap();
        let f = hub.follow_presence("sam", Away, active, &who).unwrap();
        assert!(f.auto && !f.changed && !f.box_down);
        assert_eq!(f.others_home, vec!["lea".to_string()]);
        assert_eq!(hub.mode(), HomeMode::Present);
        // Léa part à son tour : la dernière personne a dit partir, la maison s'arme (sans box, la
        // règle « aucun téléphone relié » ne s'applique pas).
        hub.presence
            .declare_at("lea", Away, Source::Shortcut, 20.0)
            .unwrap();
        let f = hub.follow_presence("lea", Away, active, &who).unwrap();
        assert!(f.changed, "{f:?}");
        assert_eq!(hub.mode(), HomeMode::Absent);
        assert_eq!(presence::message(Away, &f, &[]), "Maison en mode Absent.");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Une déclaration « à la maison » arrive après la décision de partir mais avant son application
    /// (le verrou du mode est tenu ailleurs) : la maison n'est pas armée.
    #[test]
    fn a_declaration_arriving_before_a_departure_is_applied_blocks_it() {
        use std::sync::Arc;
        use Whereabouts::{Away, Home};
        // Le chemin des raccourcis.
        let r = Arc::new(rig("wifi-race-shortcut"));
        r.auto(true);
        r.set_mode(HomeMode::Present);
        let guard = r.hub.write_lock.lock().unwrap();
        let worker = {
            let r = r.clone();
            std::thread::spawn(move || {
                r.hub
                    .follow_presence("sam", Away, |id| r.crew.is_active(id), &Who::default())
                    .unwrap()
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        r.hub
            .presence
            .declare_at("lea", Home, Source::Shortcut, r.t0)
            .unwrap();
        drop(guard);
        let followed = worker.join().unwrap();
        assert!(!followed.changed);
        assert_eq!(followed.others_home, vec!["lea".to_string()]);
        assert_eq!(r.mode(), HomeMode::Present);
        // Le chemin du relevé Wi-Fi.
        let r = Arc::new(rig("wifi-race-poll"));
        r.auto(true);
        r.set_mode(HomeMode::Present);
        let guard = r.hub.write_lock.lock().unwrap();
        let worker = {
            let r = r.clone();
            std::thread::spawn(move || r.hub.apply_wifi_rule(&[("sam".to_string(), Away)], &r.crew))
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        r.hub
            .presence
            .declare_at("lea", Home, Source::Shortcut, r.t0)
            .unwrap();
        drop(guard);
        assert_eq!(worker.join().unwrap(), None);
        assert_eq!(r.mode(), HomeMode::Present);
    }

    #[test]
    fn the_away_delay_change_is_journaled() {
        let r = rig("wifi-delay-journal");
        let who = Who::server_app();
        r.hub.wifi_set_away_delay(10, &who).unwrap();
        r.hub.wifi_set_away_delay(25, &who).unwrap();
        assert_eq!(r.hub.wifi().status().away_delay_min, 25);
        let lines = r.hub.audit().read(&Filter {
            until: Some(r.t0 + 1_000_000.0),
            ..Filter::default()
        });
        let delays: Vec<_> = lines
            .iter()
            .filter(|e| e.action == Action::BoxSetting && e.detail.as_deref() == Some("delay"))
            .collect();
        // Redire la même valeur ne change rien, donc ne s'écrit pas.
        assert_eq!(delays.len(), 1, "{delays:?}");
        assert_eq!(delays[0].target.as_deref(), Some("25"));
        let (_, text) = crate::audit::describe(delays[0]);
        assert_eq!(text, "Délai avant de compter un départ réglé sur 25 min");
    }

    #[test]
    fn a_manual_choice_made_meanwhile_is_never_overwritten() {
        let r = rig("wifi-race");
        r.auto(true);
        r.both_home();
        // La décision se prend sur le mode du moment, sous le verrou : Nuit choisi entre-temps.
        r.set_mode(HomeMode::Nuit);
        let applied = r
            .hub
            .set_mode_if(
                |current| presence::auto_mode(Movement::LastDeparture, current),
                ModeSource::Presence,
                ModeCause {
                    who: Who::default(),
                    origin: Origin::Automatic,
                    detail: None,
                },
            )
            .unwrap();
        assert_eq!(applied, None);
        assert_eq!(r.mode(), HomeMode::Nuit);
    }

    #[test]
    fn an_automatic_change_is_journaled_with_the_person_concerned() {
        let r = rig("wifi-journal");
        r.auto(true);
        r.both_home();
        r.only(&[]);
        r.wait_for_departure(100.0);
        assert_eq!(r.mode(), HomeMode::Absent);
        let lines = r.hub.audit().read(&Filter {
            until: Some(r.t0 + 1_000_000.0),
            ..Filter::default()
        });
        let mode = lines
            .iter()
            .find(|e| e.action == Action::ModeChanged)
            .expect("le changement de mode est noté");
        assert_eq!(mode.target.as_deref(), Some("absent"));
        assert_eq!(mode.source, Some(Origin::Automatic));
        assert!(matches!(mode.user.as_deref(), Some("lea" | "sam")));
        assert!(matches!(mode.user_name.as_deref(), Some("Léa" | "Sam")));
        let (_, text) = crate::audit::describe(mode);
        assert_eq!(text, "La maison passe en Absent (automatique, départ)");
        // Et chaque arrivée ou départ vu sur le Wi-Fi a sa ligne, au nom de la personne.
        let seen: Vec<_> = lines
            .iter()
            .filter(|e| e.action == Action::Presence && e.detail.as_deref() == Some("wifi"))
            .collect();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen.iter().all(|e| e.user_name.is_some()));
        // Ni le mot de passe de la box, ni un nom de téléphone, ni une adresse dans le journal.
        let raw = lines
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<String>();
        for secret in ["mot-de-passe-de-la-box", SAM, LEA, "box.test"] {
            assert!(!raw.contains(secret), "{secret} dans le journal : {raw}");
        }
    }

    #[test]
    fn a_member_only_sees_the_free_phone_names_and_the_phone_is_exclusive() {
        let r = rig("wifi-phones");
        r.fake.set(&[
            (SAM, true),
            (LEA, true),
            ("Redmi-de-Adam", true),
            ("iPhone-7", false),
            ("android-3f2a", true),
            (NAS, true),
        ]);
        r.poll(0.0);
        // Ni les appareils déjà attribués, ni ce qui n'est pas un téléphone. Un téléphone absent du
        // Wi-Fi reste proposé, après ceux qui sont là : on peut le relier à distance.
        assert_eq!(
            r.hub.wifi().free_hosts(true),
            vec!["android-3f2a", "Redmi-de-Adam", "iPhone-7"]
        );
        // L'administrateur voit aussi les autres appareils.
        assert_eq!(
            r.hub.wifi().free_hosts(false),
            vec!["android-3f2a", NAS, "Redmi-de-Adam", "iPhone-7"]
        );
        let who = Who::default();
        // Un membre ne choisit que parmi les noms de téléphones libres.
        assert_eq!(
            r.hub.wifi_assign("adam", Some(NAS), true, &who, "Adam"),
            Err(AssignError::NotFree)
        );
        assert_eq!(
            r.hub
                .wifi_assign("adam", Some("iPhone-inconnu"), true, &who, "Adam"),
            Err(AssignError::NotFree)
        );
        assert_eq!(
            r.hub.wifi_assign("adam", Some(SAM), true, &who, "Adam"),
            Err(AssignError::Taken)
        );
        assert!(r
            .hub
            .wifi_assign("adam", Some("redmi-de-adam"), true, &who, "Adam")
            .unwrap());
        assert_eq!(
            r.hub.wifi().phone_of("adam").as_deref(),
            Some("Redmi-de-Adam")
        );
        // Il n'est plus libre pour personne.
        assert_eq!(
            r.hub.wifi().free_hosts(true),
            vec!["android-3f2a", "iPhone-7"]
        );
        // L'administrateur corrige : il peut attribuer un appareil qui n'a pas un nom de téléphone.
        assert!(r
            .hub
            .wifi_assign("adam", Some(NAS), false, &Who::server_app(), "Adam")
            .unwrap());
        assert_eq!(
            r.hub.wifi().free_hosts(true),
            vec!["android-3f2a", "Redmi-de-Adam", "iPhone-7"]
        );
        // Un téléphone absent du Wi-Fi se relie aussi (la personne est loin de la maison).
        assert!(r
            .hub
            .wifi_assign("lea2", Some("iphone-7"), true, &who, "Léa")
            .unwrap());
        assert_eq!(r.hub.wifi().phone_of("lea2").as_deref(), Some("iPhone-7"));
        // Les téléphones se retrouvent après un redémarrage.
        let reopened = Wifi::open(&r.dir.join("serveur"), vec![Arc::new(r.fake.clone())]);
        assert_eq!(reopened.phone_of("sam").as_deref(), Some(SAM));
        assert_eq!(reopened.phone_of("adam").as_deref(), Some(NAS));
    }

    const SAM_MAC: &str = "02:00:5E:00:53:01";
    const LEA_MAC: &str = "02:00:5E:00:53:02";
    const OTHER_MAC: &str = "02:00:5E:00:53:99";

    fn active(r: &Rig, id: &str) -> bool {
        r.hub
            .wifi()
            .sightings()
            .iter()
            .any(|(user, s)| user == id && s.active_since.is_some())
    }

    /// La box renomme le téléphone de Sam (« host-003 ») : son adresse le retrouve.
    #[test]
    fn a_phone_renamed_by_the_box_is_followed_by_its_mac_address() {
        let r = rig("wifi-mac");
        r.fake.set_macs(&[(SAM, SAM_MAC), (LEA, LEA_MAC)]);
        r.poll(0.0);
        r.fake
            .set_macs(&[("host-003", SAM_MAC), (LEA, LEA_MAC), (NAS, OTHER_MAC)]);
        r.poll(120.0);
        assert!(active(&r, "sam"));
        assert_eq!(r.hub.wifi().phone_of("sam").as_deref(), Some("host-003"));
        assert!(r.hub.wifi().is_seen("host-003"));
        assert!(!r
            .hub
            .wifi()
            .free_hosts(false)
            .contains(&"host-003".to_string()));
        // Retenu après un redémarrage, et jamais montré par `Debug`.
        let reopened = Wifi::open(&r.dir.join("serveur"), vec![Arc::new(r.fake.clone())]);
        assert_eq!(reopened.phones(), r.hub.wifi().phones());
        let shown = format!("{:?}", reopened.phones()).to_lowercase();
        assert!(!shown.contains("02:00:5e"), "{shown}");
        // Le nom inventé passe à un autre appareil : ce n'est pas Sam.
        r.fake.set_macs(&[("host-003", OTHER_MAC), (LEA, LEA_MAC)]);
        r.poll(240.0);
        assert!(!active(&r, "sam"));
        assert!(active(&r, "lea"));
    }

    /// Adresse en « Renouvellement » : tant que le téléphone garde son nom, il reste reconnu, et
    /// l'adresse d'un autre appareil du même nom ne remplace pas la sienne.
    #[test]
    fn a_phone_that_keeps_its_name_is_seen_even_with_another_mac_address() {
        let r = rig("wifi-mac-rotating");
        r.fake.set_macs(&[(SAM, SAM_MAC), (LEA, LEA_MAC)]);
        r.poll(0.0);
        let before = r.hub.wifi().phones();
        r.fake.set_macs(&[(SAM, OTHER_MAC), (LEA, LEA_MAC)]);
        r.poll(120.0);
        assert!(active(&r, "sam"));
        assert_eq!(r.hub.wifi().phones(), before);
        // Choisi de nouveau : la nouvelle adresse est apprise, et le suit.
        r.hub
            .wifi_assign("sam", Some(SAM), true, &Who::default(), "Sam")
            .unwrap();
        r.fake.set_macs(&[("host-007", OTHER_MAC), (LEA, LEA_MAC)]);
        r.poll(240.0);
        assert!(active(&r, "sam"));
    }

    /// Choisi sous un nom inventé par la box, avant que l'adresse soit connue (fichier d'une version
    /// précédente) : l'adresse s'apprend au premier relevé.
    #[test]
    fn a_phone_chosen_before_mac_addresses_were_kept_learns_its_own() {
        let r = rig("wifi-mac-old");
        assert!(r.hub.wifi().phones().iter().all(|p| p.mac.is_none()));
        r.fake.set(&[("host-003", true), (LEA, true)]);
        r.poll(0.0);
        r.hub
            .wifi_assign("sam", Some("host-003"), false, &Who::server_app(), "Sam")
            .unwrap();
        r.fake.set_macs(&[("host-003", SAM_MAC), (LEA, LEA_MAC)]);
        r.poll(120.0);
        r.fake.set_macs(&[(SAM, SAM_MAC), (LEA, LEA_MAC)]);
        r.poll(240.0);
        assert!(active(&r, "sam"));
        assert_eq!(r.hub.wifi().phone_of("sam").as_deref(), Some(SAM));
    }

    /// L'iPhone de Sam sur l'autre réseau Wi-Fi de la box (« Bbox-Plus ») : autre adresse privée,
    /// autre nom.
    const SAM_PLUS: &str = "iPhone-15";
    const SAM_PLUS_MAC: &str = "02:00:5E:00:53:11";

    /// Sam associé sur les deux réseaux : vu sur l'un comme sur l'autre, et passer de l'un à l'autre
    /// (même avec un relevé où on ne le voit nulle part) ne met pas la maison en Absent.
    #[test]
    fn a_phone_added_on_the_second_network_keeps_its_owner_home_on_either() {
        let r = rig("wifi-two-networks");
        r.auto(true);
        r.fake.set_macs(&[(SAM, SAM_MAC), (LEA, LEA_MAC)]);
        r.poll(0.0);
        assert_eq!(r.mode(), HomeMode::Present);
        // Léa part pour de bon.
        r.fake.set_macs(&[(SAM, SAM_MAC)]);
        r.poll(10.0);
        r.poll(700.0);
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
        // Sam passe sur l'autre réseau : on l'y ajoute (Ostal Server, « À qui est … ? »).
        r.fake.set_macs(&[(SAM_PLUS, SAM_PLUS_MAC)]);
        r.poll(720.0);
        assert!(!active(&r, "sam"));
        assert!(r
            .hub
            .wifi_add_phone("sam", SAM_PLUS, false, &Who::server_app(), "Sam")
            .unwrap());
        assert_eq!(
            r.hub.wifi().phones_of("sam"),
            vec![SAM.to_string(), SAM_PLUS.to_string()]
        );
        // Ajouter ne compte ni départ ni arrivée : Sam est toujours « à la maison ».
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        r.poll(740.0);
        assert!(active(&r, "sam"));
        // Ses deux appareils ne sont plus « libres ».
        assert!(!r.hub.wifi().free_hosts(false).contains(&SAM.to_string()));
        assert!(!r
            .hub
            .wifi()
            .free_hosts(false)
            .contains(&SAM_PLUS.to_string()));
        // Des allers-retours entre les deux réseaux, avec un relevé « entre deux », bien après le
        // délai d'absence : la maison reste en Présent.
        let mut t = 800.0;
        for _ in 0..4 {
            r.fake.set_macs(&[(SAM, SAM_MAC), (NAS, OTHER_MAC)]);
            r.poll(t);
            r.fake.set_macs(&[(NAS, OTHER_MAC)]);
            r.poll(t + 120.0);
            r.fake
                .set_macs(&[(SAM_PLUS, SAM_PLUS_MAC), (NAS, OTHER_MAC)]);
            r.poll(t + 240.0);
            r.poll(t + 900.0);
            t += 1000.0;
        }
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        assert_eq!(r.mode(), HomeMode::Present);
        // La box renomme l'appareil du second réseau : son adresse le retrouve.
        r.fake
            .set_macs(&[("host-004", SAM_PLUS_MAC), (NAS, OTHER_MAC)]);
        r.poll(t);
        assert!(active(&r, "sam"));
        // Retenu après un redémarrage.
        let reopened = Wifi::open(&r.dir.join("serveur"), vec![Arc::new(r.fake.clone())]);
        assert_eq!(reopened.phones(), r.hub.wifi().phones());
        // Un vrai départ : aucun des deux n'est vu pendant le délai, la maison passe en Absent.
        r.fake.set_macs(&[(NAS, OTHER_MAC)]);
        r.poll(t + 100.0);
        r.poll(t + 400.0);
        assert_eq!(r.mode(), HomeMode::Present);
        let report = r.poll(t + 100.0 + 601.0);
        assert_eq!(report.mode, Some(HomeMode::Absent));
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Away));
    }

    #[test]
    fn several_phones_per_person_are_capped_exclusive_and_removed_one_by_one() {
        let r = rig("wifi-several");
        r.fake.set(&[
            (SAM, true),
            (LEA, true),
            ("iPhone-2", true),
            ("iPhone-3", true),
            ("iPhone-4", true),
        ]);
        r.poll(0.0);
        let who = Who::server_app();
        // Le téléphone d'un autre compte ne s'ajoute pas.
        assert_eq!(
            r.hub.wifi_add_phone("sam", LEA, false, &who, "Sam"),
            Err(AssignError::Taken)
        );
        // Ajouter celui qu'on a déjà ne change rien.
        assert_eq!(
            r.hub.wifi_add_phone("sam", SAM, false, &who, "Sam"),
            Ok(false)
        );
        assert!(r
            .hub
            .wifi_add_phone("sam", "iPhone-2", false, &who, "Sam")
            .unwrap());
        assert!(r
            .hub
            .wifi_add_phone("sam", "iPhone-3", false, &who, "Sam")
            .unwrap());
        assert_eq!(
            r.hub.wifi_add_phone("sam", "iPhone-4", false, &who, "Sam"),
            Err(AssignError::TooMany)
        );
        // Pris par Sam : plus à Léa.
        assert_eq!(
            r.hub
                .wifi_assign("lea", Some("iPhone-2"), false, &who, "Léa"),
            Err(AssignError::Taken)
        );
        // Un membre (app web) qui choisit de nouveau un des siens ne perd pas les autres.
        assert_eq!(
            r.hub
                .wifi_assign("sam", Some("iPhone-2"), true, &who, "Sam"),
            Ok(false)
        );
        assert_eq!(r.hub.wifi().phones_of("sam").len(), 3);
        // Retirer un seul : les autres restent, ce que le Wi-Fi a dit de Sam aussi.
        r.poll(10.0);
        assert_eq!(
            r.hub.wifi_remove_phone("sam", LEA, &who, "Sam"),
            Err(AssignError::NotMine)
        );
        assert!(r
            .hub
            .wifi_remove_phone("sam", "iPhone-3", &who, "Sam")
            .unwrap());
        assert_eq!(
            r.hub.wifi().phones_of("sam"),
            vec![SAM.to_string(), "iPhone-2".to_string()]
        );
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        // Le comptage des comptes sans téléphone vu ne compte Sam qu'une fois.
        assert_eq!(
            r.hub
                .wifi()
                .sightings()
                .iter()
                .filter(|(id, _)| id == "sam")
                .count(),
            1
        );
        // Choisir un autre téléphone (sans « ajouter ») les remplace tous, comme avant.
        assert!(r
            .hub
            .wifi_assign("sam", Some("iPhone-4"), false, &who, "Sam")
            .unwrap());
        assert_eq!(r.hub.wifi().phones_of("sam"), vec!["iPhone-4".to_string()]);
        // Retirer le dernier : comme « aucun téléphone », le Wi-Fi n'en dit plus rien.
        assert!(r
            .hub
            .wifi_remove_phone("sam", "iPhone-4", &who, "Sam")
            .unwrap());
        assert!(r.hub.wifi().phones_of("sam").is_empty());
        assert_eq!(r.state_of("sam"), None);
    }

    /// Un `telephones.json` d'une version précédente (une ligne par personne, avec ou sans adresse)
    /// se lit tel quel ; il est réécrit en version 2 au premier changement.
    #[test]
    fn a_phones_file_from_a_previous_version_still_works() {
        let r = rig("wifi-v1");
        let sdir = r.dir.join("serveur");
        std::fs::write(
            sdir.join("telephones.json"),
            format!(
                r#"{{"version":1,"phones":[{{"user_id":"sam","host":"{SAM}","mac":"02:00:5e:00:53:01"}},{{"user_id":"lea","host":"{LEA}"}}]}}"#
            ),
        )
        .unwrap();
        let wifi = Wifi::open(&sdir, vec![Arc::new(r.fake.clone())]);
        assert_eq!(wifi.phones_of("sam"), vec![SAM.to_string()]);
        assert_eq!(wifi.phones_of("lea"), vec![LEA.to_string()]);
        // Sam est retrouvé par son adresse même renommé.
        r.fake.set_macs(&[("host-009", SAM_MAC), (LEA, LEA_MAC)]);
        assert!(matches!(wifi.observe(r.t0, true), Observed::Fresh));
        assert!(wifi
            .sightings()
            .iter()
            .all(|(_, s)| s.active_since.is_some()));
        assert!(wifi.add_phone("lea", "host-009", false).is_err());
        let text = std::fs::read_to_string(sdir.join("telephones.json")).unwrap();
        assert!(text.contains("\"version\": 2"), "{text}");
    }

    #[test]
    fn changing_or_removing_a_phone_forgets_what_the_wifi_said_of_its_owner() {
        let r = rig("wifi-forget");
        r.both_home();
        assert_eq!(r.state_of("sam"), Some(Whereabouts::Home));
        r.hub
            .wifi_assign("sam", None, true, &Who::server_app(), "Sam")
            .unwrap();
        // Sans téléphone, plus rien ne garde Sam « à la maison » : sa déclaration ancienne est effacée.
        assert_eq!(r.state_of("sam"), None);
        // Ce que Léa a dit elle-même n'est pas touché.
        r.hub
            .presence
            .declare_at("lea", Whereabouts::Away, Source::Shortcut, r.t0 + 10.0)
            .unwrap();
        r.hub
            .wifi_assign("lea", None, true, &Who::server_app(), "Léa")
            .unwrap();
        assert_eq!(r.state_of("lea"), Some(Whereabouts::Away));
    }

    #[test]
    fn box_json_keeps_no_box_password_and_phones_are_names_only() {
        let r = rig("wifi-secret");
        r.auto(true);
        let path = r.dir.join("serveur/box.json");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"auto_mode\": true"));
        assert!(
            !text.contains("password") && !text.contains("url"),
            "{text}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        // Les téléphones : leur nom (et leur adresse MAC quand la box la dit), jamais un secret.
        let phones = std::fs::read_to_string(r.dir.join("serveur/telephones.json")).unwrap();
        assert!(phones.contains(SAM));
        assert!(!phones.contains("mot-de-passe"));
        // Le journal des réglages ne dit rien d'un mot de passe.
        let lines = r.hub.audit().read(&Filter {
            until: Some(r.t0 + 1_000_000.0),
            ..Filter::default()
        });
        let raw: String = lines
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        assert!(!raw.contains("mot-de-passe"), "{raw}");
        assert!(lines.iter().any(|e| e.action == Action::BoxSetting));
    }

    /// L'API de la Bbox des essais : répond ce que dit la fausse box.
    struct Api(FakeBox);

    impl crate::extensions::bbox::BoxApi for Api {
        fn hosts(
            &self,
            _url: &str,
            _password: &str,
        ) -> Result<Vec<crate::wifi::connector::Host>, BoxError> {
            use crate::wifi::connector::BoxConnector;
            self.0.hosts()
        }
    }

    #[test]
    fn linking_again_with_the_same_password_restarts_a_box_without_a_session() {
        relink("wifi-relink-session", BoxError::NoSession, Link::NoSession);
    }

    #[test]
    fn linking_again_with_the_same_password_restarts_a_refused_box() {
        relink("wifi-relink-refused", BoxError::Refused, Link::Refused);
    }

    fn relink(name: &str, error: BoxError, stopped: Link) {
        use crate::extensions::{Apis, Extensions};
        use crate::wifi::connector::BoxConnector as _;
        let dir = temp(name);
        let (mut hub, _rx) = hub_with(&dir, 16);
        let fake = FakeBox::default();
        let sdir = crate::security::server_dir(&dir).unwrap();
        hub.extensions = Extensions::open(
            &sdir,
            Apis {
                bbox: Arc::new(Api(fake.clone())),
                ..Apis::demo()
            },
        );
        hub.wifi = Wifi::open(&sdir, hub.extensions.box_connectors());
        let who = Who::server_app();
        fake.set(&[(SAM, true)]);
        hub.wifi_link("http://box.test", "mdp", &who).unwrap();
        // La box ne veut plus : au bout de quelques essais, on ne l'appelle plus.
        fake.fail(error);
        let now = crate::security::now();
        for k in 0..3 {
            let _ = hub
                .extensions()
                .bbox()
                .hosts_at(now + 3_600.0 * f64::from(k));
        }
        let calls = fake.calls();
        hub.wifi.observe(now + 20_000.0, true);
        assert_eq!(hub.wifi().status().link, stopped);
        assert_eq!(fake.calls(), calls);
        // Elle va mieux, et on la relie avec le même mot de passe : les relevés repartent.
        fake.set(&[(SAM, true)]);
        hub.wifi_link("http://box.test", "mdp", &who).unwrap();
        assert_eq!(hub.wifi().status().link, Link::Ok);
        let calls = fake.calls();
        hub.wifi.observe(now + 30_000.0, true);
        assert_eq!(fake.calls(), calls + 1);
        // La relier encore, alors qu'elle va bien, ne fait rien oublier.
        let before = hub.extensions().bbox().generation();
        hub.extensions().bbox().proved();
        assert_eq!(hub.extensions().bbox().generation(), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn linking_checks_the_password_before_keeping_it_in_the_bbox_extension() {
        use crate::extensions::{bbox, Apis, Extensions};
        let dir = temp("wifi-link");
        let (mut hub, _rx) = hub_with(&dir, 16);
        let fake = FakeBox::default();
        let sdir = crate::security::server_dir(&dir).unwrap();
        hub.extensions = Extensions::open(
            &sdir,
            Apis {
                bbox: Arc::new(Api(fake.clone())),
                ..Apis::demo()
            },
        );
        hub.wifi = Wifi::open(&sdir, hub.extensions.box_connectors());
        let who = Who::server_app();
        // Mot de passe invalide : la box n'est pas appelée, et la phrase le dit.
        let calls = fake.calls();
        assert_eq!(
            hub.wifi_link("http://box.test", &"x".repeat(300), &who),
            Err(LinkError::BadPassword)
        );
        assert_eq!(fake.calls(), calls);
        assert!(LinkError::BadPassword
            .message()
            .contains("trop long ou invalide"));
        fake.fail(BoxError::Unreachable);
        assert_eq!(
            hub.wifi_link("http://box.test", "bon-mdp-secret", &who),
            Err(LinkError::Unreachable)
        );
        assert_eq!(
            hub.wifi_link("ftp://box", "bon-mdp-secret", &who),
            Err(LinkError::BadUrl)
        );
        // Rien n'a été gardé : l'extension est éteinte, aucun fichier n'est écrit.
        assert!(!hub.wifi().status().linked);
        assert!(!hub.extensions().is_enabled(bbox::ID));
        assert!(!sdir.join("extensions.json").exists());
        fake.set(&[(SAM, true)]);
        hub.wifi_link("http://box.test", "bon-mdp-secret", &who)
            .unwrap();
        let status = hub.wifi().status();
        assert!(status.linked && status.link == Link::Ok && !status.auto_mode);
        assert_eq!(status.connector, Some("Bbox"));
        // L'extension l'a repris : activée, mot de passe secret et jamais montré.
        assert!(hub.extensions().is_enabled(bbox::ID));
        let view = hub.extensions().get(bbox::ID, true).unwrap();
        assert!(view.secrets[0].set);
        let shown = format!(
            "{view:?} {:?} {:?}",
            hub.wifi().status(),
            hub.extensions().list(false)
        );
        assert!(!shown.contains("bon-mdp-secret"), "{shown}");
        assert!(std::fs::read_to_string(sdir.join("extensions.json"))
            .unwrap()
            .contains("bon-mdp-secret"));
        // Changer l'adresse seule n'envoie jamais le mot de passe gardé vers la nouvelle adresse :
        // il est effacé, aucun relevé ne part, la page redemande le mot de passe.
        let calls = fake.calls();
        let (view, changes) = hub
            .extensions()
            .update(
                bbox::ID,
                crate::extensions::Update {
                    config: Some(serde_json::json!({"url": "http://autre-adresse.test"})),
                    ..crate::extensions::Update::default()
                },
            )
            .unwrap();
        assert!(changes.config && changes.secrets);
        assert!(!view.secrets[0].set);
        assert_eq!(view.status["state"], "unconfigured");
        let crew = Crew::new(&[("sam", "Sam")]);
        hub.wifi_poll_at(crate::security::now() + 500.0, &crew, true);
        assert_eq!(fake.calls(), calls, "aucun appel vers la nouvelle adresse");
        assert!(!hub.wifi().status().linked);
        assert!(!std::fs::read_to_string(sdir.join("extensions.json"))
            .unwrap()
            .contains("bon-mdp-secret"));
        // Adresse et mot de passe ensemble : accepté.
        hub.wifi_link("http://box.test", "bon-mdp-secret", &who)
            .unwrap();
        assert!(hub.wifi().status().linked);
        // Délier : mot de passe effacé, extension éteinte, plus de box.
        hub.wifi_unlink(&who).unwrap();
        assert!(!hub.wifi().status().linked);
        let text = std::fs::read_to_string(sdir.join("extensions.json")).unwrap();
        assert!(!text.contains("bon-mdp-secret"), "{text}");
        // Un mot de passe refusé : une ligne au journal d'audit (sans valeur) ; un nouvel essai tout
        // de suite est refusé sans appeler la box.
        fake.fail(BoxError::Refused);
        assert_eq!(
            hub.wifi_link("http://box.test", "mauvais", &who),
            Err(LinkError::Refused)
        );
        // Le premier essai qui suit un refus est libre (le nouveau mot de passe), le suivant attend.
        assert_eq!(
            hub.wifi_link("http://box.test", "encore-mauvais", &who),
            Err(LinkError::Refused)
        );
        let calls = fake.calls();
        assert!(matches!(
            hub.wifi_link("http://box.test", "toujours-mauvais", &who),
            Err(LinkError::TooSoon(_))
        ));
        assert_eq!(fake.calls(), calls);
        assert!(hub
            .extensions()
            .bbox()
            .allow_attempt(crate::security::now())
            .is_err());
        let refused = hub.audit().read(&Filter {
            until: Some(crate::security::now() + 1_000.0),
            ..Filter::default()
        });
        assert!(refused
            .iter()
            .any(|e| e.action == Action::BoxSetting && e.detail.as_deref() == Some("refused")));
        assert!(!serde_json::to_string(&refused).unwrap().contains("mauvais"));
        let _ = std::fs::remove_dir_all(dir);
    }

    const OLD_PASSWORD: &str = "ANCIEN-MOT-DE-PASSE-DE-LA-BOX";

    fn write_old_files(dir: &std::path::Path) -> (Vec<u8>, Vec<u8>) {
        let sdir = crate::security::server_dir(dir).unwrap();
        let old = serde_json::to_vec_pretty(&serde_json::json!({
            "version": 1, "url": "http://box.test", "password": OLD_PASSWORD,
            "auto_mode": true, "away_delay_min": 30
        }))
        .unwrap();
        let phones =
            br#"{"version":1,"phones":[{"user_id":"sam","host":"iPhone-de-Sam"}]}"#.to_vec();
        std::fs::write(sdir.join("box.json"), &old).unwrap();
        std::fs::write(sdir.join("telephones.json"), &phones).unwrap();
        (old, phones)
    }

    #[test]
    fn a_server_started_on_the_old_box_files_keeps_its_box_its_phones_and_its_rule() {
        let dir = temp("wifi-old-files");
        let sdir = crate::security::server_dir(&dir).unwrap();
        let (_old, phones) = write_old_files(&dir);
        {
            let (hub, _rx) = hub_with(&dir, 16);
            // La box est reprise par l'extension, activée, avec son mot de passe.
            let status = hub.wifi().status();
            assert!(status.linked, "{status:?}");
            assert_eq!(status.connector, Some("Bbox"));
            assert!(status.auto_mode);
            assert_eq!(status.away_delay_min, 30);
            assert!(hub.extensions().is_enabled("bbox"));
            assert_eq!(
                hub.extensions().secret("bbox", "password").as_deref(),
                Some(OLD_PASSWORD)
            );
            // Les téléphones et la règle sont tels quels.
            assert_eq!(hub.wifi().phone_of("sam").as_deref(), Some("iPhone-de-Sam"));
            assert!(hub.wifi().notice().is_none());
        }
        assert!(!std::fs::read_to_string(sdir.join("box.json"))
            .unwrap()
            .contains(OLD_PASSWORD));
        assert_eq!(std::fs::read(sdir.join("telephones.json")).unwrap(), phones);
        // La copie de l'ancien box.json reste jusqu'au premier relevé réussi, puis part avec le reste.
        let copy = sdir.join(crate::wifi::migration::BACKUP_FILE);
        assert!(std::fs::read_to_string(&copy)
            .unwrap()
            .contains(OLD_PASSWORD));
        {
            let (hub, _rx) = hub_with(&dir, 16);
            assert!(copy.exists());
            let crew = Crew::new(&[("sam", "Sam")]);
            hub.wifi_poll_at(crate::security::now(), &crew, true);
            assert!(!copy.exists(), "reprise confirmée : copie supprimée");
        }
        // Un second démarrage ne change rien.
        let extensions = std::fs::read(sdir.join("extensions.json")).unwrap();
        let box_json = std::fs::read(sdir.join("box.json")).unwrap();
        {
            let (hub, _rx) = hub_with(&dir, 16);
            assert!(hub.wifi().status().linked && hub.wifi().auto_mode());
        }
        assert_eq!(
            std::fs::read(sdir.join("extensions.json")).unwrap(),
            extensions
        );
        assert_eq!(std::fs::read(sdir.join("box.json")).unwrap(), box_json);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn when_the_takeover_fails_the_old_box_keeps_working_and_the_journal_says_why() {
        let dir = temp("wifi-old-files-failed");
        let sdir = crate::security::server_dir(&dir).unwrap();
        let (old, _) = write_old_files(&dir);
        // extensions.json est illisible et ne peut pas être mis de côté.
        std::fs::create_dir(sdir.join("extensions.json")).unwrap();
        let (hub, _rx) = hub_with(&dir, 16);
        assert!(hub.wifi().status().linked, "la box reste lue comme avant");
        assert!(hub.wifi().auto_mode());
        assert!(hub
            .wifi()
            .notice()
            .unwrap()
            .contains("reprise des réglages de la box"));
        assert!(!hub.extensions().is_enabled("bbox"));
        assert_eq!(std::fs::read(sdir.join("box.json")).unwrap(), old);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreadable_extensions_file_is_said_in_the_presence_message_and_the_box_is_still_taken_over(
    ) {
        let dir = temp("wifi-aside");
        let sdir = crate::security::server_dir(&dir).unwrap();
        write_old_files(&dir);
        std::fs::write(sdir.join("extensions.json"), b"{ pas du json").unwrap();
        let (hub, _rx) = hub_with(&dir, 16);
        let notice = hub.wifi().notice().unwrap();
        assert!(
            notice.contains("mis de côté sous extensions.json.illisible-"),
            "{notice}"
        );
        // L'ancien fichier est gardé à côté, la box est reprise dans un extensions.json neuf.
        assert!(std::fs::read_dir(&sdir).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with("extensions.json.illisible-")));
        assert!(hub.wifi().status().linked && hub.extensions().is_enabled("bbox"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unlinking_a_box_still_read_from_box_json_keeps_it_unlinked_after_a_restart() {
        let dir = temp("wifi-unlink-legacy");
        let sdir = crate::security::server_dir(&dir).unwrap();
        write_old_files(&dir);
        // La reprise échoue (extensions illisibles) : la box est lue d'après box.json.
        std::fs::create_dir(sdir.join("extensions.json")).unwrap();
        {
            let (hub, _rx) = hub_with(&dir, 16);
            assert!(hub.wifi().status().linked);
            hub.wifi_unlink(&Who::server_app()).unwrap();
            assert!(!hub.wifi().status().linked);
            let after = std::fs::read_to_string(sdir.join("box.json")).unwrap();
            assert!(
                !after.contains(OLD_PASSWORD) && !after.contains("\"url\""),
                "{after}"
            );
            assert!(after.contains("\"auto_mode\": true"), "{after}");
        }
        // Redémarrage, toujours sans extensions lisibles : la box reste déliée.
        let (hub, _rx) = hub_with(&dir, 16);
        assert!(!hub.wifi().status().linked);
        assert!(hub.wifi().auto_mode());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn without_any_box_extension_the_presence_says_so() {
        let dir = temp("wifi-no-extension");
        let (hub, _rx) = hub_with(&dir, 16);
        let status = hub.wifi().status();
        assert!(!status.linked && status.connector.is_none());
        assert_eq!(status.link, Link::None);
        // Aucun relevé ne part, et rien ne change.
        let crew = Crew::new(&[("sam", "Sam")]);
        let report = hub.wifi_poll_at(1.0, &crew, true);
        assert_eq!(report.link, Link::None);
        assert!(report.declared.is_empty() && report.mode.is_none());
        // Le journal l'a dit au premier relevé (« aucune extension de box activée ») : pas deux fois.
        assert!(hub.wifi().journal().settings(false, None, 0).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
