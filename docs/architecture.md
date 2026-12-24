# Architecture

[← Retour au README](../README.md) · [Contribuer](../CONTRIBUTING.md)

## Pile Matter : la crate `matc`

Tout est en Rust. La partie protocole repose sur [`matc`](https://crates.io/crates/matc) 0.1.3,
dont une copie modifiée est dans `vendor/matc`. Crates examinées en octobre 2026 :

| Crate | Verdict |
|---|---|
| **`matc` 0.1.3** | **Retenue.** Côté contrôleur : PASE, commissioning on-network (CSR → AddTrustedRootCert → AddNOC → CASE → CommissioningComplete), CASE, lecture, invocation, souscription, mDNS. Ne vérifie pas l'attestation de l'appareil, ce qui permet d'appairer des produits certifiés sans les racines PAA de la CSA. |
| `rs-matter` 0.4 | Surtout côté appareil (et embarqué), pas de contrôleur prêt à l'emploi. |
| `matter-controller` 0.18 | API très complète, mais attestation obligatoire avec les racines PAA et CD de production : trop de friction ici. Piste pour la suite. |
| `mat-controller` 1.38 | Peu documentée. |

Un compagnon Node.js (matter.js) était prévu en repli ; il n'a pas été nécessaire.

### Ce que l'application ajoute à matc

- **Décodeur TLV** (`crates/server/src/matter/tlv.rs`) : celui de matc lit les entiers signés sur 1 octet
  comme non signés (−0,05 °C deviendrait 2,51 °C). Les réponses sont décodées depuis les
  octets bruts (`Message::payload`).
- **Codes d'appairage** (`crates/server/src/matter/setup_code.rs`) : chiffre de contrôle Verhoeff et
  messages clairs ; le décodeur manuel de matc panique sur un code trop court.
- **Découverte mDNS adaptée à Thread** (`crates/server/src/matter/discovery.rs`) : les HomePod publient
  les appareils Thread via leur proxy SRP, et la réponse à un parcours ne contient souvent
  que le PTR. L'application interroge alors l'instance (SRV, TXT) puis l'hôte (AAAA).
- **Identité dans un seul JSON** (`crates/server/src/matter/certs.rs`) : implémentation du trait
  `CertManager` de matc, au lieu de ses fichiers PEM.

### Modifications de `vendor/matc`

La copie est branchée par `[patch.crates-io]` dans `Cargo.toml`. Chaque modification est repérée dans le
code par `[matter-home-desktop]`, l'ancien nom du projet : `grep -rn "\[matter-home-desktop\]" vendor/matc`
les donne toutes. Le repère garde ce nom, pour ne pas toucher à la copie sans raison.

| Fichier | Modification | Pourquoi |
|---|---|---|
| `retransmit.rs`, `active_connection.rs` | retransmission jusqu'à 45 s (au lieu de 10 s), renvoi toutes les 5 s | les capteurs sur pile dorment jusqu'à ~16 s entre deux réveils |
| `cert_x509.rs` | certificats valables 20 ans (au lieu de 100 jours) | éviter que les appareils refusent le contrôleur au bout de 3 mois |
| `messages.rs`, `controller.rs` | `im_subscribe_request_paths` : une souscription pour plusieurs attributs | un appareil ne garantit que 3 souscriptions par fabric |

## Threads et canaux

```
┌──────────── client (egui) ────────────┐   HTTPS + WebSocket    ┌──────── serveur (tokio) ────────────┐
│ thread UI   ui/*   affiche, commande  │  (protocole.md)        │ net/      API, WebSocket, jetons    │
│ matter-ws   net/ws.rs  état + events  │ ◀────────────────────▶ │ hub/      état complet, diffusion   │
│ matter-http ×4  net/backend.rs  API   │                        │ matter/   1 tâche par nœud (CASE)   │
└───────────────────────────────────────┘                        │ automation.rs  moteur de règles     │
                                                                 │ history_store.rs  historique        │
                                                                 └─────────────────────────────────────┘
```

- L'interface ne fait **aucune** entrée/sortie réseau. Elle envoie ses demandes à `net::Backend`
  (qui rend la main aussitôt) et lit les `net::Event` dans `App::logic`, appelé même fenêtre
  masquée ; chaque événement réseau appelle `request_repaint`.
- Le client garde seulement `model.rs` : l'état tel que le protocole le décrit (état complet,
  puis événements). Les séries des graphiques (`series.rs`) sont lues à la demande et vidées à la
  déconnexion.
- Côté serveur, chaque attente réseau est bornée : 60 s par requête, 150 s par connexion, 30 s par
  commande. Un appareil endormi ne bloque ni les autres appareils ni les clients.
- `EventSink::with_tap` envoie une copie de chaque événement au moteur d'automatismes.
- Les commandes On/Off passent par la session CASE déjà ouverte avec l'appareil, partagée
  avec la souscription (`Ctx::set_connection`).
- Le mode démo (`crates/server/src/demo.rs`) émet les mêmes événements et utilise le même moteur de règles,
  avec un actionneur simulé.

## Appareils et mesures

Après l'appairage, l'application lit la description de l'appareil (Basic Information,
Descriptor : endpoints, clusters, types) puis ouvre **une seule souscription** pour tous les
attributs qu'elle sait afficher :

| Cluster | Attribut | Conversion |
|---|---|---|
| Temperature Measurement `0x0402` | MeasuredValue `0x0000` | int16, centièmes de °C (2150 → 21,50 °C) |
| Relative Humidity `0x0405` | MeasuredValue `0x0000` | uint16, centièmes de % |
| Boolean State `0x0045` | StateValue `0x0000` | `true` = contact = fermé |
| Power Source `0x002F` (FeatureMap « BAT ») | BatPercentRemaining `0x000C`, BatChargeLevel `0x000E` | demi-pourcents (200 = 100 %) ; niveau 1-2 = pile faible |
| Electrical Power Measurement `0x0090` | ActivePower `0x0008` | int64 en mW → W |
| Electrical Energy Measurement `0x0091` | CumulativeEnergyImported `0x0001` | structure, champ 0 en mWh → kWh |
| On/Off `0x0006` | OnOff `0x0000` | booléen ; commandes Off `0x00`, On `0x01`, Toggle `0x02` |
| Window Covering `0x0102` | CurrentPositionLiftPercent100ths `0x000E`, OperationalStatus `0x000A` | centièmes de % fermés (0 = ouvert) → % d'ouverture ; bits 0-1 / 2-3 : arrêt, ouverture, fermeture. Commandes UpOrOpen `0x00`, DownOrClose `0x01`, StopMotion `0x02`, GoToLiftPercentage `0x05` (champ 0 : uint16). La position n'est suivie que si la FeatureMap annonce « PositionAwareLift » |
| Bridged Device Basic Information `0x0039` | Reachable `0x0011` | `false` → l'appareil ponté passe « Ne répond plus » sans nouvel essai de notre part |

- Intervalle demandé : maximum 900 s (15 min) pour un nœud sur pile (Power Source avec la feature Battery), 300 s sinon ; minimum 60 s si tous les attributs suivis sont des mesures lentes (température, humidité, pression, éclairement, Power Source), 10 s dès qu'un attribut est réactif ou non classé. L'appareil peut imposer plus long.
  Si la souscription échoue, l'application interroge l'appareil toutes les 30 s.
- Sans rapport pendant MaxInterval + 30 s, ou après deux lectures ratées, le nœud passe
  « Ne répond plus » ; nouvel essai de 5 s à 120 s. À la reconnexion, l'adresse connue est
  essayée d'abord, puis une redécouverte mDNS.
- Quand l'application apprend à suivre de nouveaux clusters, la description des nœuds déjà
  appairés est relue (`INTERVIEW_VERSION` dans `persistence.rs`). Si une lecture reste sans réponse
  (deux essais), rien n'est enregistré : la description d'avant sert encore, et la lecture est refaite
  à la session suivante.

### Ponts (Aggregator)

Un nœud dont un endpoint a le type Aggregator `0x000E` est un pont : chaque endpoint portant
Bridged Device Basic Information `0x0039` est un appareil ponté, nommé par son NodeLabel
(sinon ProductName), dont les clusters sont cherchés sur lui-même et sur les sous-endpoints
de sa PartsList (appareil composé). Chaque appareil ponté reçoit un **identifiant propre**,
tiré au hasard dans `0xFFFF_FFF0_0000_0000..=0xFFFF_FFF7_FFFF_FFFF` (`CAMERA_ID_MIN - 1` : la suite est
aux caméras), dans une plage que Matter réserve et que l'appairage ne tire jamais : interface, plan, règles et historique continuent de
manipuler un `u64` par appareil sans savoir s'il est ponté. L'identifiant, le nom et l'icône
choisis survivent aux relectures (même endpoint). Une relecture ajoute et met à jour ; elle ne retire
jamais un appareil d'elle-même : une liste courte vient peut-être d'un pont qui démarre.

La description n'attend que la structure (endpoints, types, clusters, FeatureMap) : sans elle, rien n'est
enregistré et la session suivante recommence. Un nom, un produit ou un fabricant sans réponse ne bloque
rien : il est redemandé à une autre session (sauf le nom d'un appareil ponté qui a déjà donné son produit). Derrière un pont, un appareil qui se tait est laissé de
côté sans gêner les autres, et réessayé à la session suivante.

Un appareil **ajouté au pont après l'appairage** apparaît à la prochaine session avec le pont : quand
celui-ci se reconnecte, ou au redémarrage d'Ostal Server. Seuls les endpoints inconnus sont alors
décrits, une fois la souscription établie : aucun rapport n'attend cette recherche. S'il y a du neuf, une
nouvelle souscription le comprend. Limites : tant que la session tient, l'ajout ne se voit pas ; un
appareil enlevé du pont reste affiché, en ligne avec sa dernière valeur, tant qu'on n'oublie pas le pont.
Pas encore essayé avec un vrai pont.

Une seule session CASE et une seule souscription par pont : `node.rs` route chaque rapport
vers l'appareil de son endpoint (`Routes`), et répercute statut, « vu » et mode du nœud sur
tous ses appareils, sauf « en ligne » pour ceux que le pont déclare injoignables. Les
commandes (`Command::SetCover`, actions des règles) passent par la session du pont.

## Choix techniques

- Socket UDP `[::]:0` : IPv6 double pile, port éphémère.
- Ordre des adresses : IPv6 globale, puis ULA (`fd..`), puis IPv4 ; les lien-local sont
  écartées (inutilisables sans identifiant d'interface).
- Identifiant de nœud tiré au hasard à l'appairage ; le contrôleur a l'ID 112233.
- Nom affiché : nom choisi, sinon NodeLabel, ProductName, nom mDNS, ou l'identifiant.
- Notifications : le serveur les envoie aux clients connectés (WebSocket, voir
  [protocole](protocole.md)), plus de `osascript` sur le Mac du serveur. Webhooks par `curl` :
  présent sur macOS, adresse et corps par l'entrée standard (jamais dans la liste des processus), aucune dépendance HTTP.
- Graphique de puissance en escalier, avec `allow_band(false)` : sinon egui_plot remplace les
  marches verticales par une bande remplie.
- Historique : JSON Lines par appareil, rétention 7 jours, 5 Mo maximum
  (`crates/server/src/history_store.rs`) ; le client lit jusqu'à 20 000 points par lecture, à la demande.

## Limites connues

- Pas de vérification d'attestation des appareils.
- Clés en clair dans `controller.json`, protégé par les droits 0600 (le trousseau macOS
  serait l'étape suivante).
- Délais fixes, non adaptés aux paramètres SII/SAI annoncés par les appareils.
- Rapports découpés en plusieurs messages (« chunked ») non gérés : sans effet pour les
  attributs lus ici.
- Pas d'événements Matter (appuis de bouton), pas de mode service.
- Volets : levée seulement (pas d'inclinaison des lames), pas de position cible affichée ;
  ponts et volets écrits d'après la spécification, pas encore vérifiés avec une TaHoma réelle.

## Organisation du code

Par dossier ; le rôle de chaque fichier est écrit en tête du fichier.

```
crates/protocol/src/   types partagés du serveur et des clients (serde seul : ni egui ni matc)
  wire/                corps des requêtes et des messages, version du protocole
  events.rs            Command / Event entre le client et le serveur
  home.rs              modèle du plan : étages, pièces, objets
  automation.rs        modèle des règles : déclencheurs, conditions, actions
  format.rs            formatage français des mesures
crates/theme/src/      couleurs de design/tokens.json et petits composants egui, communs aux deux apps
crates/video/src/      décodage H.264 (VideoToolbox) : direct, enregistrements, détection
crates/server/src/     serveur, sans aucune dépendance egui (bibliothèque et binaire ostal-server)
  main.rs              ligne de commande : options, init, import, comptes, agents, journaux, arrêt propre
  app.rs               le serveur entier, partagé par ostal-server et Ostal Server
  hub/                 état complet de la maison et diffusion aux clients ; relie tous les modules
  matter/              appairage, une tâche par nœud (CASE, description, souscription), mDNS, identité
  automation.rs, automation/   moteur de règles, exécutions en attente, leur reprise après un redémarrage
  net/                 API HTTPS, WebSocket, app web, flux des caméras ; mcp/ : accès des agents d'IA
  security/            comptes, sessions, jetons, limites d'essais, certificat TLS, proxys de confiance
  cameras/             réglages, images et direct des caméras RTSP
  detection/           détection sur les caméras en Surveillance (detection.md)
  descriptions/, faces/   descriptions des événements par une IA, reconnaissance des visages
  extensions/          Bbox, météo, volets Somfy, électricité (Linky), gaz (Gazpar)
  presence.rs, wifi/   qui est là : raccourcis, téléphones vus sur le Wi-Fi de la box
  home_mode.rs, mode_history.rs   mode de la maison et son historique
  push/                notifications vers les iPhone et iPad abonnés
  persistence.rs, history_store.rs, backup.rs   fichiers JSON, historique des mesures, export et import
  audit.rs, agent_audit.rs   journaux « qui a fait quoi »
  demo.rs              maison simulée (--demo)
crates/server/web/     app web (JavaScript sans étape de construction), avec ses tests *.test.mjs
crates/server/web-mock/   faux serveur pour essayer l'app web
crates/server/tests/   API, caméras, agents… contre un vrai serveur de démonstration
crates/server-app/src/ « Ostal Server » : barre de menus et fenêtre egui autour de la bibliothèque du
                       serveur (ui/ : habillage et accueil ; *_ui.rs : pages ; veille, relais, démarrage)
crates/client/src/     « Ostal », app de bureau : ne dépend pas de la crate du serveur
  lib.rs               cœur sans interface : net, model, series (testé contre le vrai serveur)
  model.rs, series.rs  état affiché, séries des graphiques lues à la demande
  requests.rs          demandes d'agents d'IA : lecture des cartes et phrases, comme l'app web
  net/                 HTTPS et WebSocket épinglés, sans tokio, fichier de connexion en 0600 ;
                       discovery.rs cherche les serveurs en Bonjour (matc et un petit runtime tokio)
  ui/                  les vues : shell.rs (barre et onglets), maison.rs, plan.rs, temperatures.rs,
                       cameras.rs, rules.rs (automatismes), requests.rs (demandes d'agents d'IA),
                        sync.rs (dernière modification gagnante)
crates/client/tests/   couche connexion contre le vrai ostal-server --demo
vendor/matc/           copie modifiée de matc 0.1.3
design/                couleurs et tailles (tokens.json, voir design-system.md)
scripts/               DMG des deux apps (bundle.sh, bundle-server-app.sh), archive du serveur
                       (package-server.sh, server/), modèles de détection, icône, notes de version
.github/workflows/     vérifications, construction et publication
docs/                  documentation et captures d'écran
```

## Paquet macOS

`scripts/bundle.sh` assemble `Ostal.app` : binaire universel (`lipo`),
`Info.plist`, icône et signature ad hoc (pas de certificat Developer ID). L'`Info.plist`
déclare `NSLocalNetworkUsageDescription` et `NSBonjourServices` (`_matter._tcp`,
`_matterc._udp`) : sans eux, macOS bloque la découverte mDNS d'une application lancée depuis
un `.app`.

Le DMG contient l'application et un raccourci vers `/Applications`. Sa fenêtre (600 × 400,
fond 1x + 2x en TIFF, icônes de 128 px, barres masquées) est décrite par
`scripts/dmg-settings.py` et écrite par dmgbuild, qui produit lui-même le `.DS_Store` : pas
d'AppleScript ni de Finder, donc le même résultat en CI que sur un Mac.
