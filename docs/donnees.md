# Données et confidentialité

[← Retour au README](../README.md)

## Ce que le client garde

Depuis la version 1, l'application de bureau (le client) **ne stocke aucune donnée de la
maison** : ni mesures, ni plan, ni règles, ni identité Matter. Sans serveur, elle affiche
« déconnecté ». Le seul fichier qui donne un accès est `connexion.json`, en 0600 :

```
~/Library/Application Support/dev.ostal.OstalClient/connexion.json
```

| Champ | Contenu |
|---|---|
| `url` | adresse du serveur |
| `fingerprint` | empreinte SHA-256 de son certificat, approuvée à la première connexion |
| `token` | jeton de session (absent après une déconnexion ou un jeton refusé) |

À côté, deux petits fichiers sans secret : `affichage.json` (la façon de montrer la maison sur ce Mac) et
`installation.json` (un identifiant tiré au hasard et le nom de ce Mac, pour « Mes connexions »).

Le mot de passe n'est jamais conservé. **Se déconnecter** (menu Fichier) révoque le jeton sur le
serveur et supprime `connexion.json`. Ce dossier est distinct de celui de la v0.2.1
(`…MatterHomeDesktop`), que le client ne lit, n'écrit ni ne supprime jamais.

## Après le renommage de « Matter Home » en Ostal

Au premier lancement, Ostal reprend les données de Matter Home **par copie** ; les anciens
dossiers restent en place, comme sauvegarde, et ne sont plus lus ensuite.

| Matter Home | Ostal | Repris par |
|---|---|---|
| `~/Library/Application Support/dev.matter-home-desktop.MatterHomeDesktop/` | `…/dev.ostal.OstalServer/` | le serveur (application ou ligne de commande), verrous pris |
| `~/Library/Application Support/dev.matter-home-desktop.MatterHomeClient/connexion.json` | `…/dev.ostal.OstalClient/connexion.json` | l'application de bureau |
| `~/Library/Application Support/Matter Home Server/ouverture-a-la-connexion` | `…/Ostal Server/` | Ostal Server |
| `~/Library/LaunchAgents/dev.matter-home-desktop.server-app.plist` | `dev.ostal.server.plist` | Ostal Server (l'ancien est retiré) |
| `/Library/LaunchDaemons/dev.matter-home-desktop.server.plist` | `dev.ostal.server-daemon.plist` | `install.sh` / `uninstall.sh` |

La copie du serveur n'a lieu que si l'ancien dossier a une identité Matter (`controller.json`)
et le nouveau non. Elle est vérifiée octet par octet avant d'être mise en place d'un seul
renommage ; l'espace libre est vérifié d'abord. En cas d'échec, rien n'est démarré, l'ancien
dossier n'a pas bougé et l'application relâche ses verrous (quittez-la avant d'agir).

Une fois la copie en place, une seule chose change dans l'ancien dossier : son
`controller.json` est renommé en `controller.json.copie-vers-ostal`. Rouverte par erreur,
l'ancienne application n'y trouve donc plus d'identité et refuse d'en créer une nouvelle (le plan
et l'historique sont là) : elle ne peut plus repartir en silence avec la même fabric qu'Ostal et
des réglages qui divergent. Ostal Server écrit aussi « non » dans les réglages de l'ancienne
application, pour qu'elle ne remette pas son agent d'ouverture à la connexion, et demande de la
supprimer. Pour revenir en arrière, il suffit de renommer ce fichier en `controller.json`.

Tant qu'Ostal tourne, il tient aussi le verrou de Matter Home : l'ancienne application ne peut
pas démarrer à côté. Les sauvegardes `.matterhome` s'importent toujours. Les journaux de Matter
Home (`~/Library/Logs/Matter Home Server`) restent où ils sont. Avec le service installé au
Terminal (`install.sh`), le dossier de Matter Home est repris tel quel (`--donnees`), sans copie.

## Ce que le serveur garde

Le reste de cette page décrit le dossier de données **du serveur** (`ostal-server`) : toutes
les données restent sur le Mac qui le fait tourner, dans :

```
~/Library/Application Support/dev.ostal.OstalServer/
```

| Fichier | Contenu |
|---|---|
| `controller.json` | identité du contrôleur (fabric, clés et certificats), appareils appairés, noms et icônes choisis |
| `maison.json` | plan de la maison |
| `regles.json` | automatismes |
| `regles-etat.json` | où en sont les [automatismes](automatisations.md) : dernière exécution, seuil ou absence déjà signalés, horaire du jour déjà traité, et **toute exécution en cours**, pendant ses actions comme pendant « Attendre », avec ses textes : une description ou un nom `{qui}` peut s'y trouver jusqu'à la fin de l'exécution ; droits 0600 ; **jamais exporté**, et un import repart sans lui. Écrit quand une règle part, attend ou finit, jamais à chaque mesure. Illisible, il est mis de côté (`regles-etat.json.illisible`, un seul gardé, effacé au premier démarrage après 30 jours) ; disque plein, il est effacé et le serveur continue de mémoire |
| `mode.json` | mode global de la maison (`present`, `absent`, `nuit` ou `vacances`) ; inclus dans la sauvegarde `.ostal` |
| `serveur/comptes.json` | les comptes du foyer : nom, identifiant, mot de passe **haché** (argon2id, jamais en clair), rôle ([administrateur ou membre](comptes-droits.md)) ; droits 0600 ; jamais exporté. `compte.json` (2.0.0, un seul compte) reste en place et n'est plus lu une fois `comptes.json` écrit |
| `serveur/sessions.json` | les connexions ouvertes : **empreinte** SHA-256 de chaque jeton (jamais le jeton), compte, dates, nom et type du téléphone ou de l'ordinateur ; une connexion expire après 30 jours sans usage, 180 jours au plus ; droits 0600 ; jamais exporté |
| `serveur/tls-cert.pem`, `tls-key.pem` | le certificat du serveur et sa **clé privée** (0600) ; jamais exportés |
| `serveur/reseau.json` | relais de confiance et adresse publique (voir [Accès à distance](acces-distant.md)) ; droits 0600 ; jamais exporté |
| `serveur/extensions.json` | les extensions : activées ou non, réglages (lieu de la météo, numéro de compteur…) et **secrets en clair** (mot de passe de la box, comptes Somfy et GRDF, jeton Conso API) ; droits 0600 ; jamais exporté |
| `serveur/meteo.json`, `serveur/meteo-jours.json` | extension « Météo extérieure » : le dernier relevé, et les températures par jour (3 ans) ; effacés quand on change de lieu ou qu'on éteint l'extension ; droits 0600 ; jamais exportés |
| `serveur/linky.json`, `serveur/gazpar.json` | extensions Électricité et Gaz ([Énergie](energie.md)) : la consommation par jour (3 ans) et, pour l'électricité, à la demi-heure (7 jours) ; **ni** numéro de compteur **ni** jeton, des empreintes seulement ; effacés par « Délier » ; droits 0600 ; jamais exportés |
| `serveur/somfy.json` | extension « Volets Somfy » : la liste des volets du compte et leur identifiant dans Ostal ; droits 0600 ; jamais exporté |
| `serveur/agents.json` | l'**interrupteur général** de l'accès des agents d'IA (éteint par défaut) et leurs jetons (`ostal_agent_…`, lecture seule en ligne de commande) : **empreintes** SHA-256, jamais les jetons, droits 0600 ; propre à ce Mac, jamais exporté. Trois écrivains, chacun sous verrou (`agents.lock`) et après avoir relu le fichier : la ligne de commande (`ostal-server agent …`), l'app web (« Mes agents ») et la fenêtre d'Ostal Server (interrupteur, « Tout couper », listes) ; le serveur le relit dès qu'il change. Il porte aussi les listes « jamais » (`never`) et « sensible » (`sensitive`) et, par jeton, les droits et les appareils permis. Les **demandes en attente** d'un agent (5 minutes) ne sont **jamais écrites** : elles vivent en mémoire et un redémarrage les annule. Voir [Agents d'IA](agents-ia.md) |
| `serveur/jetons.json` | jetons de mode et de lecture **de chaque personne** (un par téléphone, avec son libellé) : **empreintes** SHA-256, jamais les jetons, droits 0600 ; propre à ce Mac, jamais exporté (comme le reste de `serveur/`). Écrit à côté de `jeton-mode.json` et `jeton-lecture.json` (2.0.0), qui restent en place, intacts, et ne sont plus lus ensuite |
| `serveur/audit/AAAA-MM.jsonl` | [journal d'audit](comptes-audit.md) : une ligne JSON par événement (date, personne, connexion, adresse, action, cible, résultat), un fichier par mois, en ajout seul, droits 0600 (dossier 0700) ; gardé 6 mois ; jamais de mot de passe, de jeton ni de mesure ; jamais exporté, et un import le laisse en place |
| `serveur/box.json` | les réglages de la présence par le Wi-Fi (l'adresse et le **mot de passe de la box** sont dans `serveur/extensions.json`, extension « Bbox » ; les anciennes versions les gardaient ici, ils sont repris au premier démarrage, copie dans `box.json.avant-extension`, 0600, jamais exportée, supprimée dès que la box répond) : interrupteur « Changer le mode de la maison selon la présence » (éteint par défaut), délai avant de compter un départ (10 min) ; droits 0600 ; absent tant qu'aucune box n'est reliée ; jamais exporté |
| `serveur/telephones.json` | quel compte a quel téléphone : le **nom** de l'appareil sur la box et son **adresse MAC** (pour le reconnaître si la box change son nom ; jamais affichée ni journalisée), jamais son IP ; droits 0600 ; jamais exporté |
| `serveur/presence.json` | ce que chaque personne a déclaré (« à la maison » ou « partie », date du dernier changement), droits 0600 ; jamais exporté |
| `cameras.json` | caméras RTSP : nom, adresses, identifiant, emplacement et comportement par mode, et **mot de passe en clair** (droits 0600) ; inclus dans la sauvegarde `.ostal` |
| `history/<appareil>.jsonl` | historique des mesures, une ligne par mesure ou changement d'état |
| `events/<id>.json`, `.jpg`, `.mp4` | événements de détection (ticket n° 18) : fiche, capture, clip ; 7 jours et 2 Go au plus ; **pas** dans la sauvegarde `.ostal` (voir [Détection](detection.md)) |
| `serveur/visages/reglages.json` | la reconnaissance des visages (voir [Reconnaissance des visages](reconnaissance-visages.md)) : interrupteur (**éteint par défaut**, réglable seulement sur le Mac) et seuils de similarité (0,40 le jour, 0,55 la nuit) ; droits 0600, dossier 0700 ; **jamais créé** tant que rien n'est réglé ; jamais exporté |
| `serveur/visages/personnes/<compte>.bin` | les **signatures** (128 nombres, jour ou nuit) d'une personne qui a donné son accord, 50 au plus ; une donnée biométrique : 0600, jamais exportée, jamais dans les journaux ; effacée par « Oublier mon visage » ou en retirant son accord |
| `serveur/visages/vignettes/<signature>.jpg` | une vignette 112 × 112 par signature gardée, pour l'app ; 0600 ; part avec sa signature |
| `serveur/visages/inconnus.json` | les groupes de visages inconnus (signatures, événement d'origine, dates) ; **chaque signature part après 7 jours** (par son propre âge), avec sa vignette, même sans passage (purge au démarrage puis toutes les heures) ; 0600 |
| `serveur/visages/consentements.json` | les comptes qui ont accepté d'être reconnus ; 0600 |
| `serveur/visages/contacts.json` | les **contacts sans compte** (famille, aide à domicile) : nom, compte qui atteste leur accord (« La personne a donné son accord »), date, enfant, case « Compter comme gens de la maison » ; leurs signatures sont dans `personnes/c-….bin` ; 0600, jamais exportés ; effacés par « Oublier ce contact » (tout, tout de suite) ou « Tout effacer » |
| `models/` | facultatif (utilisateurs avancés) : modèle de détection et ONNX Runtime pris quand l'application n'embarque pas les siens ; `coreml-cache/` (modèle compilé par CoreML, 0700) ; pas dans la sauvegarde |
| `serveur/descriptions.json` | réglages des [descriptions](descriptions.md) (ticket n° 19) **et clé d'API Anthropic**, en clair, droits 0600 ; propre à ce Mac, **jamais exportée** dans la sauvegarde (la clé se ressaisit sur un autre Mac) |
| `serveur/descriptions-usage.json` | le nombre de descriptions demandées aujourd'hui, pour le plafond ; droits 0600 ; jamais exporté |
| `serveur/push-vapid.json` | clé privée VAPID des [notifications](notifications.md) (ticket n° 17), droits 0600 ; propre à ce Mac, **jamais exportée** (une nouvelle clé oublie les abonnements : les appareils se réabonnent) |
| `serveur/push.json` | [notifications](notifications.md) : réglage général, abonnements des appareils (adresse d'abonnement, clés `p256dh` et `auth`, nom, catégories, connexion), l'échéance de ceux d'avant la mise à jour, les 64 derniers abonnements partis (empreinte de l'adresse seulement) et appareils déjà signalés pour leur pile, droits 0600 ; **jamais exporté** |
| `history-orphelins/` | l'historique d'appareils qu'Ostal ne connaît plus, mis de côté au démarrage au lieu d'être effacé ; hors rétention et hors sauvegarde : supprimez-le à la main si vous n'en avez pas besoin |
| `detection.json` | facultatif : plafond des événements, images analysées par seconde |

En mode démo, l'application utilise `maison-demo.json` et `regles-demo.json`, et n'écrit
aucun historique.

Les fichiers sont lisibles uniquement par votre compte (droits 0600). Les heures
d'ouverture des portes renseignent sur la présence dans la maison : ne partagez pas ce
dossier.

Le client ne parle qu'à votre serveur, sur votre réseau. Il n'y a **aucun cloud de l'éditeur** : rien de
la maison ne part sans une option que vous activez. Les seules exceptions :

- les webhooks que vous configurez dans vos automatismes, vers les adresses que vous avez choisies ;
- si vous activez les [descriptions](descriptions.md), la capture des événements choisis part vers l'API
  d'Anthropic (rien d'autre, jamais le flux) ;
- si un appareil s'abonne aux [notifications](notifications.md), le message chiffré passe par le service
  de push d'Apple, de Google, de Mozilla ou de Microsoft ;
- si vous utilisez Tailscale pour l'[accès à distance](acces-distant.md), le trafic passe par votre
  réseau privé Tailscale ;
- les extensions que vous activez (Météo, Volets Somfy, Électricité, Gaz) parlent chacune à leur service :
  ce qui part et où est dans le [README](../README.md#ce-qui-sort-de-la-maison).

## Historique des mesures

L'historique est écrit au fil de l'eau et relu au démarrage. Pour qu'il ne grossisse pas
indéfiniment :

- les mesures de plus de **7 jours** sont supprimées ;
- chaque appareil est limité à **5 Mo** ; au-delà, les plus anciennes mesures partent ;
- le nettoyage a lieu au démarrage puis toutes les 6 heures ;
- **« Effacer l'historique »** sur la fiche d'un appareil supprime tout son historique ;
- « Oublier » un appareil supprime aussi son historique.

Le client lit l'historique à la demande (au plus 20 000 points par lecture, sur 7 jours) : pour une
mesure très fréquente comme la puissance, seules les plus récentes apparaissent. Ces lectures ne
sont gardées qu'en mémoire, le temps de l'affichage.

## Changer de Mac

1. Dans le client : menu **Fichier → Exporter mes données…**, puis choisissez où enregistrer le
   fichier `.ostal` (le serveur le produit : appareils, plan, règles, historique). Il est
   créé en 0600.
2. Transférez-le par AirDrop ou clé USB. Il contient les clés privées de votre maison : ne le
   partagez pas et supprimez-le après l'import.
3. Pour importer sur un serveur : **Fichier → Importer des données…**, choisissez le fichier. Le
   serveur le vérifie et le client affiche le résumé (« 12 appareils, 7 pièces, 4 règles,
   sauvegarde du … ») ; après confirmation, le serveur redémarre pour appliquer l'import et le client
   se reconnecte seul.

Pour reprendre les données de la **v0.2.1** (l'application de bureau d'avant le serveur), voir
[migration.md](migration.md).

Les données précédentes du serveur sont gardées dans un dossier voisin « …avant-import-<date> ».
N'utilisez pas deux serveurs en même temps avec la même identité. Ces menus sont désactivés
sans connexion au serveur.

## Sauvegarder et repartir de zéro

- **Sauvegarde** : le menu d'export ci-dessus, ou copiez le dossier. Le fichier le plus précieux est
  `controller.json` : sans lui, il faut réappairer tous les appareils.
- **Repartir de zéro** : arrêtez le service, déplacez (ou supprimez) le dossier de données, puis
  lancez `ostal-server init` et recréez le compte (`create-account`). Le serveur ne crée
  jamais une nouvelle identité tout seul (hors `--demo`), et
  `init` refuse tant que des données ou un dossier « …avant-import-… » portant une identité
  traînent à côté. Pensez à retirer l'ancienne identité des appareils dans l'app Maison. Voir
  [installation-serveur.md](installation-serveur.md).

## Ancien nom

Les premières versions s'appelaient « matter-demo » et rangeaient leurs données dans
`dev.matter-demo.MatterDemo`. Ce dossier est renommé automatiquement au premier lancement de
Ostal ; si le renommage échoue, l'ancien dossier continue d'être utilisé.
