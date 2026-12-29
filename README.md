<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/ostal-logotype-sombre.svg">
    <img src="assets/logo/ostal-logotype-clair.svg" alt="Ostal" height="64">
  </picture>
</h1>

[![Build](https://github.com/killerwolf/ostal/actions/workflows/release.yml/badge.svg)](https://github.com/killerwolf/ostal/actions/workflows/release.yml)
[![Dernière version](https://img.shields.io/github/v/release/killerwolf/ostal)](https://github.com/killerwolf/ostal/releases/latest)

Pilote et observe vos appareils **Matter** (Thread ou Wi-Fi) déjà installés dans Apple Maison :
mesures en direct, plan de la maison, automatismes. Il s'ajoute comme un contrôleur de plus.
**Aucun cloud de l'éditeur : rien de la maison ne part sans une option que vous activez**
([la liste exacte](#ce-qui-sort-de-la-maison)).

## Avant de commencer

- **Un Mac allumé en permanence** sur le même réseau que vos appareils (un ancien Mac convient) :
  c'est lui qui fait tourner le serveur.
- **Vos appareils Matter doivent déjà être dans l'app Maison d'Apple** : Ostal s'y ajoute comme un
  contrôleur de plus, il ne remplace pas Maison.
- **Un HomePod ou une Apple TV** comme hub et routeur de bordure Thread : un Mac ne peut pas
  jouer ce rôle. Il est nécessaire pour les appareils Thread.
- **[Tailscale](https://tailscale.com)** seulement pour consulter la maison depuis l'extérieur.

Pas encore d'appareils, ou envie de regarder avant ? Ostal Server propose, dès sa première
installation, **« Essayer avec des appareils simulés »** (voir [Essayer sans appareil](#essayer-sans-appareil)).

**Depuis la version 1, l'application est en deux parties :**

| | Rôle | Où |
|---|---|---|
| **Serveur** (`ostal-server`) | Tourne en continu, sans fenêtre, sur un Mac du réseau local (un ancien Mac convient). Il pilote les appareils, exécute les automatismes, garde les données et l'historique. | Service macOS qui démarre avec le Mac |
| **Client** (« Ostal ») | L'application avec fenêtre : elle affiche et commande, sans stocker de données. On y saisit l'adresse du serveur, un identifiant et un mot de passe. | N'importe quel Mac du réseau |

Liaison chiffrée (HTTPS, certificat du serveur épinglé par le client), un compte par personne du foyer, aucun cloud de l'éditeur.
Vous venez de la v0.2.1 ? [Reprenez vos données](docs/migration.md) sans réappairer un seul appareil.

<table>
  <tr>
    <td width="50%" align="center"><img src="docs/screenshots/maison.png" alt="La maison pièce par pièce, avec la fiche d'une lampe à droite"></td>
    <td width="50%" align="center"><img src="docs/screenshots/plan.png" alt="Plan du rez-de-chaussée avec l'état des appareils"></td>
  </tr>
  <tr>
    <td align="center"><b>Maison</b> — une carte par pièce, la fiche d'un appareil à côté</td>
    <td align="center"><b>Plan</b> — pièces, appareils, caméra, un onglet par étage</td>
  </tr>
  <tr>
    <td width="50%" align="center"><img src="docs/screenshots/temperatures.png" alt="Courbes de température sur 24 heures, dehors et par pièce"></td>
    <td width="50%" align="center"><img src="docs/screenshots/automatismes.png" alt="Liste des automatismes avec leur dernière exécution"></td>
  </tr>
  <tr>
    <td align="center"><b>Températures</b> — une courbe par pièce, et dehors</td>
    <td align="center"><b>Automatismes</b> — ce qu'ils font, leur dernière exécution</td>
  </tr>
  <tr>
    <td width="50%" align="center"><img src="docs/screenshots/alerte.png" width="300" alt="Sur un téléphone, un volet qui ne répond plus et le bouton Vérifier maintenant"></td>
    <td width="50%" align="center"><img src="docs/screenshots/consommation.png" width="300" alt="Sur un téléphone, électricité et gaz jour par jour"></td>
  </tr>
  <tr>
    <td align="center"><b>Sur le téléphone</b> — un volet ne répond plus</td>
    <td align="center"><b>Consommation</b> — électricité et gaz, jour par jour</td>
  </tr>
</table>

<sub>L'app web, sur son serveur de test : maison, appareils et mesures sont inventés.</sub>

## Ce que fait l'application

- **Appairage** avec le code de l'app Maison (11 chiffres ou QR `MT:…`), sans Bluetooth.
- **Appareils** : état en direct, « ne répond plus » quand un appareil est muet, reconnexion automatique, nom et icône au choix.
- **Thermomètres** : température et humidité en direct, graphique, min / max / moyenne, export CSV.
- **Détecteurs d'ouverture** : ouvert / fermé, depuis quand, chronologie.
- **Prises** : puissance en watts, énergie consommée, état allumée / éteinte.
- **Volets et stores** : ouvrir, fermer, arrêter, aller à une position, historique
  d'ouverture ; y compris derrière un **pont Matter** (Somfy TaHoma…), chaque volet étant un
  appareil à part entière.
- **Piles** : niveau et alerte de pile faible.
- **Plan de la maison** : étages, pièces, appareils placés avec leur état en direct.
- **Automatismes** : « quand la porte s'ouvre la nuit, envoyer une notification », « éteindre
  la prise à 23 h », « fermer les volets à 21 h 30 »… Notifications macOS, marche / arrêt des
  prises et lampes, commandes de volets, webhooks.

Testé avec des appareils IKEA (TIMMERFLOTTE, MYGGBETT, GRILLPLATS, BILRESA, KAJPLATS) et
des routeurs de bordure Thread HomePod. La prise en charge des ponts et des volets suit la
spécification Matter (Window Covering, Bridged Device Basic Information) ; elle n'a pas
encore été vérifiée avec une TaHoma réelle : les retours sont bienvenus.

## Installation

Téléchargez la dernière version sur la
[page des versions](https://github.com/killerwolf/ostal/releases/latest) ;
les nouveautés de chacune sont dans [CHANGELOG.md](CHANGELOG.md). (Cette adresse ne montre que les
versions définitives : pour une pré-version, `-rc.1` par exemple, voir la
[liste complète](https://github.com/killerwolf/ostal/releases).) Deux fichiers, un par partie :

### 1. Le serveur, sur le Mac qui reste allumé

**Le plus simple : `OstalServer-<version>-universal.dmg`**, l'application « Ostal
Server » (macOS 10.15 minimum sur Intel, 11 sur Apple Silicon). Glissez-la dans **Applications**
et ouvrez-la : une icône apparaît dans la barre de menus, et une petite fenêtre guide la première
configuration (reprendre une sauvegarde ou créer une nouvelle maison, puis le compte). **Pas de
Terminal, pas de mot de passe administrateur.** Elle s'ouvre à la connexion et empêche la veille ;
voir [docs/installation-serveur.md](docs/installation-serveur.md) (ouverture de session
automatique, capot ouvert, secteur).

**Option avancée : l'archive en ligne de commande**, `ostal-server-<version>-macos.tar.gz` : le programme (arm64 et Intel, macOS 10.15 minimum
sur Intel, 11 sur Apple Silicon), `install.sh`, `uninstall.sh` et un fichier de service launchd.
`install.sh` l'installe comme service qui démarre avec le Mac, relancé s'il plante, sous votre
compte (jamais root). Il ne touche jamais seul à la veille ni au pare-feu : il affiche les
commandes à lancer. Avant de lancer quoi que ce soit, retirez la quarantaine :
`xattr -dr com.apple.quarantine <dossier de l'archive>`. **Guide pas à pas, pour non-développeurs :
[docs/installation-serveur.md](docs/installation-serveur.md).** Pour passer du service à l'application :
`./uninstall.sh` (vos données restent), puis ouvrez Ostal Server.

Pour reprendre vos appareils, plan, règles et historique de la v0.2.1 :
**[docs/migration.md](docs/migration.md)**.

> **Ne lancez jamais deux instances** (deux serveurs, ou la v0.2.1 avec le serveur) avec la même
> identité Matter : leurs abonnements se chassent et les règles s'exécutent deux fois. Arrêtez la
> v0.2.1 sur tous vos Mac avant de démarrer le serveur.

### 2. Le client, sur le Mac où vous regardez

`Ostal-<version>-universal.dmg`, pour **macOS 12 et plus**, Apple Silicon comme Intel
(environ 13 Mo). Ouvrez-le et glissez **Ostal** dans **Applications**. Au
lancement, saisissez l'adresse du serveur, l'identifiant et le mot de passe ; la première fois,
le client affiche le code de vérification du serveur (l'empreinte de son certificat, à
comparer avec Ostal Server › Ordinateurs ou `ostal-server fingerprint`) puis ne fait confiance
qu'à lui. Au premier lancement, macOS demande l'accès au
**réseau local** : acceptez (Réglages Système → Confidentialité et sécurité → Réseau local),
sans quoi le client ne voit rien. Le même réglage concerne le serveur : voir le guide
d'installation. Le client n'a besoin de voir que le serveur ;
c'est le serveur qui doit être sur le même réseau local que vos HomePod (ou autres routeurs de
bordure Thread).

### Premier lancement : « Ostal est endommagé »

L'application n'est pas abîmée : elle n'est pas encore signée avec un certificat Apple
Developer payant, et macOS bloque les applications non signées téléchargées sur internet.
Pour l'autoriser, lancez une fois dans le Terminal :

```bash
xattr -cr "/Applications/Ostal.app"
```

Ouvrez ensuite l'application normalement. C'est à refaire après chaque nouvelle version.

### Essayer sans appareil

Dans **Ostal Server**, la fenêtre de première installation propose **« Essayer avec des appareils
simulés »** : un clic, sans Terminal, ouvre une démonstration dans un autre processus. Elle a son
propre dossier temporaire (jamais les données de la maison), ne parle pas au réseau Matter et
disparaît quand on la quitte : bouton « Quitter la démonstration » dans sa fenêtre, ou « Quitter »
dans le menu de sa barre de menus.

En ligne de commande, le **mode démo** du serveur simule thermomètres, porte, prise, volets et automatismes (dossier
temporaire, écoute sur `127.0.0.1:8443`, compte « demo » dont le mot de passe est affiché) :

```bash
ostal-server --demo
```

Lancez le client et connectez-le à `https://127.0.0.1:8443`.

### Compiler depuis les sources

Avec [Rust](https://rustup.rs) installé :

```bash
git clone https://github.com/killerwolf/ostal.git && cd ostal
```

```bash
scripts/bundle.sh --dmg          # le client : dist/Ostal-<version>-<arch>.dmg
scripts/package-server.sh        # le serveur : dist/ostal-server-<version>-macos.tar.gz
```

Les deux sont créés dans `dist/` (universels quand les deux cibles Apple sont installées avec
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`). Plus de détails dans
[CONTRIBUTING.md](CONTRIBUTING.md).

## Accès à distance

Pour joindre le serveur depuis l'extérieur (4G, autre Wi-Fi) **sans rien ouvrir sur Internet**,
utilisez [Tailscale](https://tailscale.com) (gratuit en usage personnel) : un réseau privé
(« tailnet ») entre vos appareils. Le serveur continue de parler Matter à vos appareils sur le
réseau local ; seul le client change d'adresse.

1. Installez Tailscale sur le Mac serveur et sur chaque appareil qui se connecte (Mac, iPhone,
   iPad), avec le **même compte**. Dans la console d'administration de Tailscale, activez
   **MagicDNS** et **HTTPS**.
2. Chaque appareil a alors un nom de la forme `mon-mac.tailnet-xxxx.ts.net`.
3. **Client de bureau** : dans l'écran de connexion, gardez l'adresse de la maison et remplissez
   **« Adresse à distance »** avec `mon-mac.tailnet-xxxx.ts.net:8443` (plusieurs adresses :
   séparez-les par un espace). À chaque connexion, le client essaie l'adresse de la maison, puis
   les autres, et prend la première qui répond : avec l'**empreinte du serveur** pour une adresse directe, ou avec un certificat public valable pour une adresse `https://…ts.net/` (port 443, voir « Certificat » plus bas) ; il bascule tout
   seul en quittant le Wi-Fi de la maison. Hors de chez vous, la barre d'état indique « à
   distance » et les caméras restent sur le flux réduit (« Fluide ») ; « Haute » reste possible
   mais est lourde en 4G.
4. **App web (iPhone, iPad)** : dans la fenêtre de l'app serveur, onglet Connexion,
   cliquez **« Activer l'accès à distance »**. Le serveur est alors publié sur votre tailnet seulement (jamais sur Internet)
   à l'adresse `https://mon-mac.tailnet-xxxx.ts.net/app/`, avec un certificat reconnu par
   Safari. Ouvrez-la, connectez-vous, puis « Sur l'écran d'accueil ». Détails :
   [docs/web-app.md](docs/web-app.md).

**Certificat.** Le certificat auto-signé du serveur ne porte pas le nom `….ts.net`. Le client
ne s'en soucie pas : il compare l'**empreinte** du certificat, la même par n'importe quelle
adresse, donc `mon-mac.tailnet-xxxx.ts.net:8443` fonctionne. Seule exception : un **nom de
domaine sur le port 443** (l'adresse publiée par l'accès à distance, `https://mon-mac.tailnet-xxxx.ts.net/`,
ou celle d'un relais, `https://maison.exemple.fr/`) présente un certificat Let's Encrypt ; le client le
valide alors par la chaîne de confiance publique, comme un navigateur (nom et dates contrôlés),
**sans épinglage** : il ne vérifie plus que le serveur est bien le vôtre par son empreinte, seulement
que le nom est le bon. Vérifiez donc le nom. Une IP ou un nom `.local` restent épinglés sur
l'empreinte, et tout certificat invalide est refusé. Passer de `.ts.net` à un nom de domaine, sur
Mac et sur iPhone : [docs/acces-distant.md](docs/acces-distant.md).

## Ajouter un appareil

1. Dans l'app **Maison** : appui long sur l'appareil → **Réglages** → **Activer le mode
   jumelage**. Maison affiche un code à 11 chiffres.
2. Dans Ostal : collez le code dans « Appairer un appareil », puis **Appairer**.

L'appareil reste dans Apple Maison ; l'application devient un contrôleur de plus. Pour un
capteur sur pile, appuyez sur son bouton juste avant pour le réveiller.

## Utilisation

L'application de bureau a trois onglets, les mêmes que l'app web :

- **Maison** : vos appareils par pièce, en **Liste** ou sur le **Plan**. Sur le plan, « ✏ Modifier le
  plan » sert à dessiner les pièces et à y glisser vos appareils, puis « ✔ Terminer ».
- **Températures** : les courbes de tous les thermomètres.
- **Caméras** : la mosaïque, le direct et les événements détectés.

Les **automatismes** sont dans le menu **Présentation › Automatismes** (⌥⌘A) de l'application de
bureau : « + Nouvelle règle », puis Quand, Seulement si et Alors ; « Essayer maintenant » exécute la
règle tout de suite. Détails : [docs/utilisation.md](docs/utilisation.md) et, pour l'iPhone et l'iPad,
[docs/web-app.md](docs/web-app.md).

Les règles sont exécutées par **le serveur**, en continu, même quand aucun client n'est ouvert. Leurs
notifications vont aux applications de bureau ouvertes, et aux iPhone et iPad abonnés, même app fermée
([docs/notifications.md](docs/notifications.md)).

## Vos données

Tout reste sur le Mac du **serveur**, dans
`~/Library/Application Support/dev.ostal.OstalServer/` : identité du
contrôleur, appareils, plan, règles, 7 jours d'historique des mesures, comptes et certificat du
serveur. Le client ne garde que l'adresse du serveur, l'empreinte du certificat et un jeton de
session. Rien n'est envoyé ailleurs que dans les cas de la liste ci-dessous. Détails :
[docs/donnees.md](docs/donnees.md).

### Ce qui sort de la maison

Il n'y a **aucun cloud de l'éditeur** : pas de compte Ostal, pas de serveur d'Ostal, pas de mesure
d'usage. Rien de la maison ne part sans une option que vous activez, ou un service que vous choisissez :

| Quoi | Quand | Où ça va |
|---|---|---|
| Descriptions des événements par IA ([détails](docs/descriptions.md)) | Si vous les activez avec votre clé d'API : une image par événement choisi, jamais la vidéo | API d'Anthropic |
| Notifications push ([détails](docs/notifications.md)) | Si un appareil s'abonne : message chiffré de bout en bout | Service de push d'Apple, Google, Mozilla ou Microsoft, selon l'appareil |
| Accès à distance ([détails](docs/acces-distant.md)) | Si vous utilisez Tailscale | Votre réseau privé Tailscale |
| Webhooks | Si un automatisme en contient un | L'adresse que vous avez choisie |
| Extension « Météo extérieure » | Si vous l'activez (Ostal Server › Extensions, sur le Mac ; éteinte par défaut) : le texte cherché (ville, code postal), puis la latitude et la longitude du lieu choisi, toutes les 15 minutes ; avec elles, une fois, les dates des 3 dernières années pour l'archive des températures (6 appels), puis au plus un appel par jour pour les jours manquants | Open-Meteo (`open-meteo.com`), sans compte ni clé |
| Extension « Volets Somfy » | Si vous l'activez (Ostal Server › Extensions, sur le Mac ; éteinte par défaut) : l'identifiant et le mot de passe de votre compte TaHoma à chaque connexion, la liste de vos appareils quand vous l'activez ou l'actualisez, et chaque ordre (ouvrir, fermer) | Le cloud de Somfy (`ha101-1.overkiz.com`, l'API de l'app TaHoma) : le Kit n'a pas d'API locale |
| Extension « Électricité (Linky) » ([détails](docs/energie.md)) | Si vous l'activez (Ostal Server › Extensions, sur le Mac ; éteinte par défaut) : votre jeton et votre numéro de compteur (PRM), une fois par jour entre 6 h et 10 h, et à l'activation pour reprendre l'historique | Conso API (`conso.boris.sh`, service indépendant), qui relaie à Enedis |
| Extension « Gaz (GRDF) » ([détails](docs/energie.md)) | Si vous l'activez (Ostal Server › Extensions, sur le Mac ; éteinte par défaut) : l'identifiant et le mot de passe de votre espace client GRDF (et le PCE si vous le donnez), une connexion par jour entre 6 h et 10 h (3 au plus), et à l'activation pour reprendre l'historique | GRDF (`monespace.grdf.fr`, connexion par `connexion.grdf.fr`) : pas d'API officielle pour les particuliers |

Le reste (appareils, plan, règles, comptes, caméras) ne quitte jamais le Mac du serveur ; l'historique
des mesures y est gardé **7 jours**.

## Limites

- Projet personnel, en cours d'évolution, testé uniquement sur macOS.
- L'application ne vérifie pas que les appareils sont certifiés Matter.
- Pas encore de déclencheur « appui sur un bouton ». Pas de serveur Linux. Les automatismes se
  modifient dans l'application de bureau, pas dans l'app web. L'accès à distance passe par Tailscale (voir plus haut).
- Le serveur n'est pas signé avec un certificat Apple payant (signature « ad hoc ») : le pare-feu
  macOS demande une autorisation manuelle, voir le guide d'installation.
- Certains capteurs sur pile s'appairent difficilement : voir
  [docs/depannage.md](docs/depannage.md).

## Documentation

| | |
|---|---|
| [Installer le serveur](docs/installation-serveur.md) | service launchd pas à pas, veille, pare-feu, arrêter, désinstaller |
| [Migrer la v0.2.1](docs/migration.md) | reprendre ses données sans réappairer, installation neuve, reprise après coupure |
| [Guide d'utilisation](docs/utilisation.md) | fiches des appareils, nom et icône, export CSV, options de lancement |
| [Plan de la maison](docs/plan.md) | dessin, couleurs, sauvegarde |
| [Modes de la maison](docs/modes.md) | Présent, Absent, Nuit, Vacances ; caméras selon le mode ; changer de mode avec Raccourcis sur iPhone |
| [Automatismes](docs/automatisations.md) | déclencheurs, conditions, actions, variables |
| [Détection](docs/detection.md) | personnes, animaux, véhicules sur les caméras en Surveillance ; événements, clips, rétention, vie privée |
| [Notifications](docs/notifications.md) | alertes sur l'iPhone ou l'iPad même app fermée (web push) : activer, ce qui sort du serveur, révoquer, limites |
| [Descriptions des événements](docs/descriptions.md) | une phrase et un niveau de menace par événement, avec l'API Anthropic (clé de l'utilisateur, désactivé par défaut) ; ce qui est envoyé, coûts, limite de dépense |
| [Données et confidentialité](docs/donnees.md) | fichiers, historique, rétention, changer de Mac, remise à zéro |
| [Droits des comptes](docs/comptes-droits.md) | administrateur ou membre : qui peut quoi, choisir les rôles, mise à jour |
| [Agents d'IA](docs/agents-ia.md) | serveur MCP intégré, **éteint par défaut** (Claude Code, Cursor) : lecture, commandes (prises, lampes, volets, pièces) et mode, **avec l'accord d'une personne pour ce qui est sensible** ; jetons, interrupteur, ce qui est lu, ce qui ne l'est jamais |
| [Accès à distance](docs/acces-distant.md) | Tailscale, adresses multiples, certificats, flux caméra |
| [Dépannage](docs/depannage.md) | diagnostic réseau, journaux |
| [Problèmes connus](docs/problemes-connus.md) | présence, appareils Matter : causes et contournements |
| [Architecture](docs/architecture.md) | choix techniques, fonctionnement interne |
| [Contribuer](CONTRIBUTING.md) | compiler, tester, proposer une modification |

## Licence

MIT, voir [LICENSE](LICENSE). Le dossier `vendor/matc` est une copie modifiée de
[matc](https://github.com/tom-code/rust-matc), sous licence BSD-2-Clause.

L'application du serveur embarque, pour la détection (voir [docs/detection.md](docs/detection.md)),
les modèles [YOLOX](https://github.com/Megvii-BaseDetection/YOLOX) (Apache-2.0, texte dans
`assets/licences/YOLOX-LICENSE`), ceux des visages, [YuNet et SFace](https://github.com/opencv/opencv_zoo)
(MIT et Apache-2.0, textes dans `assets/licences/`), et [ONNX Runtime](https://onnxruntime.ai) (MIT, avec ses avis de
tiers) ; leurs licences sont dans `Contents/Resources/licences/` de l'application. Ces fichiers ne
sont pas dans le dépôt : ils sont téléchargés et vérifiés (SHA-256) à la construction.
