# Expérience utilisateur de Ostal Server

[← Retour au README](../README.md) · [Installer le serveur](installation-serveur.md) · [Design system](design-system.md)

Ticket n° 21. L'application serveur (« Ostal Server », dans la barre de menus du Mac) tourne
jour et nuit et on ne la regarde presque jamais. Ce document dit ce qui n'allait pas, comment elle
est organisée maintenant, et ce qui a changé. Le comportement du serveur (`crates/server`) n'a pas
bougé : seule l'application `crates/server-app` est concernée.

## Principes

1. **Une question d'abord : « est-ce que tout va bien ? »** Le menu y répond en couleur normale, et
   l'état reste en tête de la barre latérale sur toutes les pages.
2. **Une action par point**, deux au plus dans le menu, puis « Voir les N points… ». Un geste sans
   saisie se fait depuis le menu (réessayer un appareil, faire lire la box, relancer le serveur).
3. **Ce qui n'est pas configuré n'est pas une panne** : c'est dit en gris. « À faire » distingue ce
   qui est **à régler** de ce qui est **à terminer**.
4. **Les tâches rares sont guidées dans une feuille** posée sur la page.
5. **Les mots de l'utilisateur** : voir le [lexique](refonte/lexique-propose.md) (Actif / Inactif,
   « ne répond plus », « À l'intérieur / À l'extérieur », « Retirer l'accès »).
6. **Aucun secret affiché**, sauf le code secret à sa création, dans une feuille qui ne se ferme
   que par ses boutons. Le mot de passe de la démonstration se copie sans s'afficher.
7. **Mêmes tokens que le client**, textes 2 px plus grands (`ui/text.rs` : légende 13, corps 15,
   titres 17 et 20), autre navigation : une barre latérale au lieu de `theme::tab`.
   Aplats à trait fin, contour de contrôle à 3:1 (`control_line`), ni ombre ni animation.
8. **Rien ne jette une saisie** : une feuille commencée ne se ferme que par ses boutons, une fiche
   de caméra modifiée demande « Enregistrer les changements ? », le menu grise ce qui changerait de
   page et propose « Saisie en cours : … ».
9. **On arrive au bon endroit** : une destination = page + feuille (`dest::Dest`) ; le menu, la Vue
   d'ensemble, les liens et `--open` passent par la même fonction.
10. **Une seule grammaire** : saisir = feuille ([Annuler] [Action], Entrée et Échap) ; détruire =
    alerte native avec Annuler par défaut ; une erreur s'écrit sous ce qu'elle concerne.

## Audit de l'existant (avant)

### Le menu de la barre de menus

```text
Ostal Server 1.2.1
────────────────
12 appareils en ligne, 1 injoignable
Appareils injoignables :
    Salon
────────────────
Connecter un client ▸  (Adresse, Copier l'adresse, Copier l'empreinte du certificat)
☐ Accès web (Tailscale)
────────────────
Mode : Nuit ▸
Caméras…
Réglages…
Activité
────────────────
☑ Ouvrir à la connexion
────────────────
Quitter Ostal Server…
```

| Constat | Détail |
|---|---|
| Le résumé ne parle que des appareils | Une caméra hors ligne, une détection suspendue ou un accès à distance à autoriser ne se voyaient qu'en ouvrant la fenêtre des caméras ou en lisant le libellé d'une case. |
| L'icône ne change pas quand un appareil tombe | Trois icônes (démarrage, en marche, problème) : « en marche » couvrait aussi « un appareil est injoignable ». |
| La première ligne est le numéro de version | L'information la moins utile occupait la meilleure place. |
| « Accès web (Tailscale) » est une case à cocher | Un clic, sans explication, publie le serveur sur le réseau Tailscale. Les cas d'erreur étaient des libellés grisés (« port 443 déjà utilisé par Tailscale », « Funnel actif (public) », « état de Tailscale illisible ») sans marche à suivre. |
| « Connecter un client » ne dit pas quoi faire | Une adresse et deux « Copier », dont « l'empreinte du certificat », sans dire où les coller ni pourquoi. |
| « Réglages… » ouvre en réalité toute la fenêtre | Et « Caméras… » la même fenêtre sur une autre page : deux entrées, une seule fenêtre, pas de repère. |
| « Journal », « Ouvrir à la connexion » | Vocabulaire du système (journal, session), au même niveau que les actions courantes. |

### La fenêtre

Une seule page qui défile, « Ostal Server », dans cet ordre : état, adresse du serveur,
empreinte du certificat, appareils injoignables, boutons « Caméras… » et « Descriptions des
événements… », mode et jeton de mode, compte, ouverture à la connexion, veille, dossier des données.

| Constat | Détail |
|---|---|
| Pas de structure | État, tâches rares et réglages mélangés ; rien ne dit par où commencer. |
| Redondant avec le menu | Adresse, empreinte, appareils injoignables, ouverture à la connexion : deux fois. |
| Les pages secondaires remplacent la page | « Caméras… » et « Descriptions… » prenaient la place des réglages, avec un bouton « Retour aux réglages » ; « Descriptions » (clé Anthropic) n'était accessible que par un bouton dans la section Caméras. |
| Tâches rares non guidées | Le jeton de mode se résumait à une ligne technique (« méthode PUT, en-tête Authorization : Bearer <jeton>, corps JSON… ») et renvoyait à `docs/modes.md`, un fichier que l'utilisateur n'a pas. L'accès depuis l'iPhone n'était expliqué nulle part dans l'application. L'ajout d'un appareil non plus (il se fait dans le client). |
| Sauvegardes absentes | Rien ne disait où se fait la sauvegarde (dans le client) ni comment la reprendre. |
| Vocabulaire du code | « Empreinte du certificat », « jeton », « identité Matter », « score minimal », « classes décrites », « polygone », « Funnel », « port 443 ». |
| Écart avec le client | Une page de libellés en gras et de séparateurs, sans onglets ni cartes ; fenêtre étroite (500 px). |

### Première installation

Trois écrans (bienvenue, compte, « Tout est prêt ») sans indication d'étape ; le dernier donnait
l'adresse et l'empreinte en une phrase dense, sans dire ce qu'on fait ensuite.

## L'organisation (après)

### La fenêtre

900 × 720 (barre de titre comprise), largeur fixe, hauteur de 680 à 900 px. Barre latérale de
212 px : l'état en tête, puis 13 entrées en 4 groupes. ⌘1 à ⌘9 ouvrent les premières, ⌘W cache la
fenêtre.

| Groupe | Pages |
|---|---|
| MAISON | Vue d'ensemble (À faire, État, Mode), Appareils, Caméras (fiche, ajout en 2 étapes, Descriptions par IA), Historique |
| ACCÈS | Ordinateurs, Accès à distance (« Activer » ; « Avancé » : adresse personnalisée et relais de confiance), Notifications, Raccourcis du mode |
| FOYER | Comptes (fiche, connexions), Présence et box, Agents IA, Extensions |
| CE MAC | Démarrage et veille, sauvegarde, dépannage |

**Extensions** (Météo extérieure, Volets Somfy, Bbox) : elles s'activent et se règlent **seulement
ici**, sur le Mac ; l'app web ne fait que les montrer. Une carte par extension : l'interrupteur
Actif / Inactif (une alerte dit ce qui sort de la maison avant d'activer), l'état en une phrase (un
échec de la météo ou un compte Somfy refusé restent visibles, en orange ou en rouge), ce qui sort,
puis « Régler… ». La feuille **Météo extérieure** cherche un lieu chez Open-Meteo (ville ou code
postal) et le choisit ; la feuille **Volets Somfy** prend le compte TaHoma (identifiant et mot de
passe, jamais réaffiché ; changer l'identifiant demande de redonner le mot de passe), le choix des
volets montrés et « Actualiser » ; « Délier le compte… » (alerte native) efface le compte et la
liste des appareils. La Bbox réemploie « Relier la box » et « Délier la box » de Présence et box.
Le code : `extensions.rs` (phrases, testées) et `extensions_ui.rs` (page et feuilles) ; le travail
est dans `ostal_server::hub` (`extension_update`, `weather_search`, `somfy_*`, `wifi_link`).

Serveur à l'arrêt : seules Vue d'ensemble, Historique et Ce Mac restent ouvertes ; la Vue
d'ensemble a un seul titre, « Le serveur est à l'arrêt », la cause, les étapes et « Réessayer
maintenant ». Quand il faut d'abord quitter (reprise de sauvegarde ou copie des données ratée,
relance ratée), le bouton est « Quitter Ostal Server » et le menu ne propose pas de réessayer. La démonstration a une bande de 24 px (« Accès… », « Quitter la démonstration »).
La première installation, en pleine fenêtre, compte 4 étapes (maison, compte, ce Mac, c'est prêt)
et finit sur la Vue d'ensemble.

### Le menu

```text
Chambre ne répond plus                 → Vue d'ensemble
Réessayer « Chambre »
────────────────
Appareils : 7 sur 8 répondent          → Appareils
Caméras : 3 en service                 → Caméras
Accès à distance : actif               → Accès à distance
Présence : 2 personnes à l'intérieur   (seulement avec une box reliée)
Agents IA : actifs · 2 agents          (seulement s'ils sont actifs)
────────────────
Mode de la maison : Présent          ▸
────────────────
Ajouter                              ▸ Un appareil… · Une caméra… · Un compte…
Connecter                            ▸ Un ordinateur… · L'iPhone hors de la maison…
────────────────
Ouvrir Ostal Server
Réglages…                         ⌘,
────────────────
Quitter Ostal Server…             ⌘Q
```

⌘Q, fenêtre au premier plan comme menu ouvert, fait la même chose que « Quitter Ostal
Server… » : une question tant que le serveur tourne ou démarre, une autre pendant la première
installation, aucune quand le serveur est à l'arrêt. « Annuler » est le bouton par défaut. La
fermeture de session du Mac ne demande rien. La croix cache seulement la fenêtre. ⌘W la cache
aussi, mais ne fait rien sous une feuille ni pendant la première installation.

Si le port est pris par un autre programme, Ostal Server réessaie tout seul (après 5 s, 10 s,
20 s, 40 s, puis toutes les minutes) et la page d'arrêt le dit ; « Réessayer maintenant » reste
là. Quand un autre programme tient les données, il revérifie toutes les 10 s. Les autres échecs
(disque plein, données inaccessibles, reprise, copie, arrêt sur erreur) attendent un geste.

Aucune ligne n'a plus de 40 caractères. L'icône garde ses quatre formes.

### Où est le code

| Rôle | Fichiers (`crates/server-app/src`) |
|---|---|
| Sans interface, testé | `dest.rs` (destinations), `todo.rs` (« À faire »), `labels.rs` (lignes d'état), `menu.rs`, `overview.rs` (calcul, inchangé) |
| Squelette | `ui/shell.rs` (barre latérale), `ui/sheet.rs` (feuilles), `ui/widgets.rs`, `ui/icons.rs` |
| Pages | `ui/home.rs`, `ui/pages.rs`, `ui/acces.rs`, `ui/cemac.rs`, `ui/install.rs`, `*_ui.rs` |

## Essayer sans risque

```text
ostal-server-app --demo --open vue
```

En démonstration : appareils et caméras simulés, écoute sur `127.0.0.1` (port libre), aucun
LaunchAgent, jamais le vrai Tailscale, dossier temporaire. `--demo-setup` passe par la première
installation, `--demo-blocked` montre l'arrêt. `--open` prend une page (`vue`, `appareils`,
`cameras`, `historique`, `ordinateurs`, `acces`, `notifications`, `raccourcis`, `comptes`,
`presence`, `agents`, `extensions`, `ce-mac`) ou une feuille (`ajouter-appareil`, `ajouter-camera`,
`cle-api`, `activer-acces`, `relais`, `ajouter-compte`, `relier-box`, `listes-agents`, `creer-agent`,
`acces-demo`, `meteo`, `volets-somfy`). `OSTAL_THEME=light` ou `dark` force le thème ; `OSTAL_DEMO_HEALTHY=1` rend la caméra
Garage joignable.

**Captures** : en démonstration, `OSTAL_CAPTURE=fichier.bmp` écrit l'image de la fenêtre (ce que
dessine egui, rien d'autre de l'écran) puis quitte ; `sips -s format png` la convertit. Les
captures de la refonte sont dans `docs/refonte/captures/`.

Les écarts avec les maquettes sont listés dans [refonte/ecarts.md](refonte/ecarts.md).
