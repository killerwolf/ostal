# App web Ostal (téléphone, PWA iOS) : inventaire de l'existant

Source de vérité : `crates/server/web/` sur `main` (lu en entier : `index.html`, `app.js` 2823 lignes,
`app.css` 644 lignes, `tiles.js`, `temps.js`, `charts.js`, `plan.js`, `cameras.js`, `events.js`,
`mode.js`, `presence.js`, `push.js`, `extensions.js`, `widgets.js`, `agents.js`, `connections.js`,
`icons.js`, `api.js`, `sw.js`, `manifest.webmanifest`). Rien n'a été lancé : aucune capture, tout vient du
code. Les chiffres en px sont **calculés** d'après le CSS (iPhone 390 × 844, standalone, zone sûre haute
supposée à 47 px et basse à 34 px) : ils sont notés « ≈ » et ne remplacent pas une mesure sur appareil.
`tokens.css` n'est pas dans le dossier web (il est généré depuis `design/tokens.json` et servi par le
serveur) : les valeurs de tokens viennent de `design/tokens.json`.

Conventions : `fichier:ligne`. Les textes sont cités tels qu'ils sont dans le code.
Verdict d'écran : **E** écran, **F** feuille (`#sheet`), **D** dialogue, **C** composant transversal.

---

## 0. La coquille (ce qui ne change jamais)

- **Une seule page** `index.html` : `#app` (en-tête, bandeau « liaison perdue », `<main id="view">`, barre
  d'onglets), puis hors de `#app` : `#login`, `#phone-pick`, `#sheet-backdrop` + `#sheet`, `#confirm`
  (`index.html:21-98`). Il n'y a **pas de routage** : un seul état `tab` en mémoire (`app.js:45`), pas
  d'URL par onglet, pas d'historique (sauf plein écran caméra, `app.js:1308`).
- **PWA** : `manifest.webmanifest:2-16` : `display: standalone`, `start_url: "/app/"`, `scope: "/app/"`,
  `background_color` et `theme_color` = `#f3f5f6` (clair seulement). Icônes 192 et 512, `maskable` pointant
  sur les mêmes fichiers que `any`. `apple-mobile-web-app-title` « Ostal », `status-bar-style` `default`
  (`index.html:9-12`). `theme-color` a deux variantes clair/sombre (`index.html:7-8`).
- **Viewport** : `viewport-fit=cover`, `color-scheme: light dark` (`index.html:5-6`). Zones sûres lues dans
  le CSS (`env(safe-area-inset-*)`) : en-tête `app.css:59-60`, vue `:93`, barre du bas `:102-103`, feuille
  `:249`, plein écran caméra `:477-478`, écran de choix `:585`.
- **Service worker** `sw.js` : cache `ostal-shell-v20`, réseau d'abord puis cache pour tout ce qui est sous
  `/app/` (`sw.js:22-41`) ; l'API n'est jamais interceptée (`:25`) ; reçoit les notifications push
  (`:57-71`) et ouvre la page demandée au toucher (`:84-97`). **Pas de page hors ligne dédiée** : hors réseau,
  la coquille s'ouvre depuis le cache, puis l'app tente la connexion (voir § 11).
- **Aucun routage « réglages »** : tout ce qui n'est pas Appareils / Plan / Temp. / Caméras / Mode vit dans
  des **feuilles** ouvertes depuis des boutons en bas de l'onglet Appareils (§ 10).

### 0.1 Gabarit de page (valable pour les 4 onglets)

| Zone | Contenu | Hauteur ≈ | Source |
|---|---|---|---|
| Zone sûre haute | encoche / îlot | 47 px (supposé) | `app.css:59` |
| En-tête `#topbar` | logotype Ostal (32 px de haut, 100 px de large) à gauche, pastille de mode à droite ; `h1#title` invisible (`sr-only`) | 52 px | `index.html:22-29`, `app.css:56-65` |
| Bandeau `#lost` | seulement liaison perdue (§ 3.2) | 0 ou ≈ 150-190 px | `index.html:30-34` |
| Corps `#view` | marges 16 px de chaque côté, 12 px en haut, espace de 12 px entre blocs, largeur max 1100 px | variable | `app.css:91-97` |
| Barre du bas `#tabs` | 5 boutons | 49 px + 34 px de zone sûre | `index.html:36-42`, `app.css:99-115` |

Le corps garde en bas `49 + 34 + 12 = 95 px` de marge pour ne pas passer sous la barre (`app.css:93`).
La zone réellement disponible pour le contenu est donc `844 - 99 (haut) - 83 (bas) = 662 px` ; moins le
bandeau « liaison perdue » quand il est là.

---

## 1. Connexion (`#login`, E)

Arrivée : au lancement sans jeton, ou après `401` (`app.js:2822-2823`, `:2704`). Écran seul, centré, sans
barre d'onglets ni en-tête (`app.js:2608-2611`).

| Élément | Texte exact | Source |
|---|---|---|
| Logotype | image `alt="Ostal"`, 64 px de haut (clair/sombre par `<picture>`) | `index.html:47-50`, `app.css:313` |
| Phrase d'accueil | « Connectez-vous avec le compte du serveur. » | `index.html:51` |
| Information (remplace la phrase) | « Session expirée : reconnectez-vous. » (icône info) | `app.js:2704` |
| Champ 1 | libellé « Identifiant » (`autocomplete=username`, 16 px, 44 px de haut) | `index.html:53-55`, `app.css:317-321` |
| Champ 2 | libellé « Mot de passe » (`autocomplete=current-password`) | `index.html:56-58` |
| Erreur | « Identifiant ou mot de passe incorrect. » / « Trop d'essais. Réessayez dans N s. » / « Le serveur et l'app ne parlent pas la même version. Mettez le serveur à jour. » / « La maison ne répond pas. » + indice (voir § 11) / « Connexion impossible. » | `app.js:2667-2675` |
| Bouton | « Se connecter » (pleine largeur, 44 px) | `index.html:60` |

États : erreur (`role=alert`, `aria-invalid` sur le mot de passe, icône ✕, `app.js:2592-2596`) ; envoi
(bouton `disabled` pendant la requête, `:2683`). Pas d'indicateur de chargement visible autre que le bouton
grisé. Pas de « Se souvenir », pas de récupération de mot de passe (le compte vient du serveur).

---

## 2. Choix du téléphone (`#phone-pick`, E plein écran modal)

Arrivée : (a) automatique après connexion si une box est reliée, que la personne n'a pas encore son
téléphone et qu'elle n'a pas dit « Plus tard » depuis moins d'une semaine (`app.js:576-581`,
`presence.js:98-102`) ; (b) bouton « Mon téléphone » en bas d'Appareils, visible seulement si `phones.linked`
(`app.js:818-820`, `:2766`).

| Élément | Texte exact | Source |
|---|---|---|
| En-tête | logotype 32 px, « Étape 2 sur 2 » (premier passage seulement), « Annuler » (hors premier passage) | `index.html:65-72`, `app.js:608-609` |
| Titre | « Lequel est votre téléphone ? » | `presence.js:109` |
| Intro | « Bonjour {prénom}. Ostal reconnaît les téléphones vus sur le Wi-Fi de la maison. Choisissez le vôtre. » | `presence.js:110` |
| Titre de liste | « Vus sur le Wi-Fi, pas encore attribués » | `presence.js:111` |
| Lignes | bouton radio 20 px + icône téléphone + nom + « ✓ choisi » ; ligne 52 px | `app.js:633-639`, `app.css:596-604` |
| Liste vide | « Aucun téléphone libre vu sur le Wi-Fi pour l'instant. Connectez votre téléphone au Wi-Fi de la maison, puis touchez « Actualiser la liste ». » | `presence.js:112` |
| Actualiser | « Actualiser la liste » (bouton texte) | `presence.js:113` |
| Report | « Plus tard : je n'ai pas mon téléphone ici » (ligne radio, premier passage seulement) | `presence.js:114`, `app.js:652-656` |
| Encart | « À quoi ça sert ? » / « Ostal voit quand votre téléphone rentre et quand il part. Quand le dernier part, la maison passe en Absent ; dès qu'une personne rentre, elle repasse en Présent. » / « Ostal ne garde que le nom du téléphone, jamais son adresse. Le journal ne se lit que dans Ostal Server, sur le Mac de la maison. » | `presence.js:116-118` |
| Pied | « Choisir ce téléphone » ou « Continuer sans téléphone » (bouton principal, pleine largeur) | `presence.js:115`, `app.js:665` |
| Erreurs | « La liste n'a pas pu être actualisée. » ; « Ce téléphone a déjà un propriétaire. Actualisez la liste et choisissez-en un autre. » ; « Ce téléphone n'est plus vu sur le Wi-Fi. Actualisez la liste. » ; « Ostal Server n'est plus relié à la box. » ; « Le téléphone n'a pas pu être enregistré. Réessayez. » | `app.js:566`, `presence.js:136-141` |

États : bouton de confirmation grisé tant qu'aucune ligne n'est choisie ou pendant l'envoi
(`app.js:666`) ; **le bouton grisé ne dit pas pourquoi** (pas de `.why`).

---

## 3. Cadre commun

### 3.1 En-tête et pastille de mode (C)

- `#topbar` : logotype (non cliquable) et `#mode-chip` (`index.html:22-29`). `h1#title` est invisible
  (`sr-only`) et suit l'onglet : « Appareils », « Plan », « Températures », « Caméras »
  (`app.js:2435`, `:2581`). **Il n'y a donc aucun titre visible** ; seul l'onglet actif de la barre du bas
  dit où l'on est (sauf sur Appareils, qui a un `h2` « Pièces »).
- Pastille : « Mode : Présent » (pas d'icône) ou « Mode : Absent / Nuit / Vacances » + icône du mode
  (`app.js:2460-2463`). Hauteur visible 28 px, zone de toucher 44 px (`app.css:67-73`). Présent = fond
  Lueur ; les autres = fond `accent_soft` et bordure `accent_text` ; liaison perdue = gris (`app.css:75-78`).
- Cachée tant que le serveur n'a pas annoncé de mode (`state.hasMode`, `app.js:2448-2450`).
- Libellé vocal : « Mode : Présent. Changer de mode » ; perdue : « … Modifiable quand la maison répond. »
  (`app.js:2459`).

### 3.2 Bandeau « La maison ne répond pas » (`#lost`, C)

Affiché sous l'en-tête, sur **tous** les onglets, seulement si l'app a déjà reçu un état puis perdu la
liaison (`app.js:2541-2548`). Contenu (`index.html:30-34`, `app.js:2710-2711`) :
- titre avec icône : « La maison ne répond pas. » (`api.js:52`) ;
- indice : **soit** « Le Mac est peut-être en veille : vérifiez qu'il est allumé et que Tailscale est actif. »
  (`api.js:53`, adresse distante), **soit** « Le Mac serveur est éteint, en veille, ou n'est plus sur le
  Wi-Fi de la maison. » (`api.js:54`, adresse locale) ;
- bouton principal pleine largeur « Réessayer » (devient « Nouvelle tentative… », grisé, pendant l'essai).

Hauteur ≈ 14+14 (marges) + 23 (titre 18 px × 1,3) + 8 + 40 à 60 (indice, 2-3 lignes à 14 px) + 8 + 4 + 44
(bouton) ≈ **150-190 px**, plus 12 px au-dessus. Le serveur n'étant pas joignable, le reste de la page
reste affiché, atténué (voir § 4.6).

### 3.3 Barre d'onglets (`#tabs`, C)

Cinq boutons de largeur égale (≈ 78 px à 390), icône 24 px au-dessus d'un libellé 11 px
(`app.css:99-119`, `index.html:36-42`) :

| # | id | Icône | Libellé | Action |
|---|---|---|---|---|
| 1 | `tab-devices` | `tabHome` (maison) | « Appareils » | vue |
| 2 | `tab-plan` | `tabPlan` | « Plan » | vue |
| 3 | `tab-temps` | `tabTemp` (thermomètre) | **« Temp. »** (abrégé) | vue ; le titre caché dit « Températures » |
| 4 | `tab-cameras` | `tabCamera` | « Caméras » | vue |
| 5 | `tab-mode` | icône du mode actuel | **le nom du mode actuel** : « Présent » (valeur par défaut du HTML), « Absent », « Nuit », « Vacances » | **ouvre la feuille de mode ; n'est pas une vue** |

- L'onglet actif a `aria-current="page"` et la couleur d'accent (`app.css:114`). Le 5e n'a jamais
  `aria-current` et prend la couleur d'accent, ou Lueur si Présent (`app.css:116-119`).
- Le 5e est **masqué** tant que le serveur n'a pas annoncé de mode (`app.js:2450`) : la barre passe de 4 à
  5 entrées ; les quatre autres s'élargissent (`grid-auto-flow: column`, colonnes `1fr`).
- Toucher l'onglet actif ne fait rien de plus (`app.js:2576` : sortie immédiate) : pas de retour en haut,
  pas de sous-pile.

### 3.4 Notifications brèves (`.toast`, C)

`position: fixed`, en haut sous la zone sûre, pleine largeur moins 16 px, 4 s, `role=alert` (erreurs) ou
`status` (info) (`app.js:146-153`, `app.css:486`). Textes : « La commande n'a pas pu être envoyée. »
(`app.js:218`) ; « Le mode n'a pas pu être changé. » ou le détail du serveur (`:2530`) ; « Cet événement
n'existe plus. » (`:2428`) ; changement de mode venu d'ailleurs : « Mode Absent · raccourci iPhone » (hors
onglet Appareils, `:196`). Origines possibles : « raccourci iPhone », « app web », « app de bureau »,
« fenêtre du serveur », « automatisation « … » », « widget iPhone », « présence (Wi-Fi) », « agent d'IA »,
« autre » (`mode.js:31-43`). Le toast recouvre l'en-tête (même zone) et ne peut pas être fermé.

### 3.5 Dialogue de confirmation (`#confirm`, D)

Boîte centrée 320 px max, deux boutons de largeur égale `[Annuler][action]`, « Annuler » a le focus
(`index.html:89-98`, `app.js:159-190`, `app.css:300-308`). Action en rouge sauf `plain` (accent). Utilisé par :
supprimer un événement (« Supprimer cet événement ? » / « Sa capture et son clip seront supprimés aussi. » /
« Supprimer », `app.js:1169`) ; couper une connexion (« Couper cette connexion ? » + 1 phrase de 3 lignes,
`:1631-1632`) ; retirer un agent (« Révoquer « X » ? », `:1833`) ; retirer un abonné push (`:2163`) ;
réinstaller les raccourcis (« Réinstaller vos raccourcis ? », action « Continuer », `:2224-2226`) ;
retirer raccourcis ou widget (`:2272-2273`). **Absent** : « Se déconnecter » (`app.js:2762`, aucune
confirmation).

---

## 4. Onglet Appareils (`tab = "devices"`, E)

C'est l'écran d'ouverture et le plus chargé. Ordre vertical exact (`app.js:775-792`, `:797-829`), chaque
bloc n'existant que sous la condition notée.

| # | Bloc | Condition | Source |
|---|---|---|---|
| 1 | « Demande(s) à valider » | un agent d'IA attend (5 min) | `app.js:439-487` |
| 2 | Carte d'état de la maison | état chargé, pas de liaison perdue | `app.js:306-340` |
| 3 | Carte « Présence » | box reliée, ou mode automatique, ou box injoignable | `app.js:344-371` |
| 4 | Carte « Dehors » (météo) | extension Météo active avec relevé | `app.js:397-410` |
| 5 | Carte « Installer sur l'iPhone » | iPhone ou iPad, tâches non faites, pas « Plus tard » < 1 semaine | `app.js:715-752` |
| 6 | Titre « Pièces » (`h2`) | toujours | `app.js:792` |
| 7 | Note « Dernières valeurs connues. Lu à HH:MM. » | liaison perdue | `app.js:857` |
| 8 | Grille de pièces (2 colonnes) | toujours | `app.js:794-809` |
| 9 | Rangée de 7 boutons texte (réglages) | état chargé | `app.js:810-829` |

### 4.1 Bloc 1 : demandes d'agents (`.request`)

Titre « Demande à valider » / « Demandes à valider » ; par carte : « {agent} demande » (`agents.js:48`),
compte à rebours (« 4 min 12 s », « 45 s », « expirée », `agents.js:19-26`), texte de la demande, liste de
raisons, règles (« Elle ferait partir l'automatisation « X ». », `agents.js:54`), erreur éventuelle,
boutons « Autoriser » (principal) et « Refuser » (`app.js:472-481`). Erreurs : « Cette demande n'existe plus
(expirée, déjà traitée ou agent révoqué). » ; « Cette demande n'est plus à valider. » ; « Ce compte n'a pas
le droit d'autoriser cette demande. » ; « La maison ne répond pas : réessayez dans un instant. » ; « Impossible
de répondre pour l'instant. » (`agents.js:59-63`). Bordure orange (`app.css:143`). Rafraîchie toutes les 5 s
tant qu'il y en a une (`agents.js` `refreshDelay`, `app.js:504-524`).

### 4.2 Bloc 2 : carte d'état

Phrase identique à celle du Mac (`protocol::status`, `tiles.js:254-341`). Titre 17 px, détail 14 px, ligne
« À jour à HH:MM » 13 px (`app.js:330`, `:339`, `app.css:127-132`). **Même quand tout va bien** la carte
occupe sa place : titre « La maison va bien. », détail « 10 appareils, tous joignables. » (`tiles.js:285`,
`:291-296`), puis « À jour à 18:42 ». Hauteur ≈ **90 px**.
Quand ça ne va pas : titre « Une chose à regarder » / « Deux choses à regarder » / « N choses à regarder »
(`tiles.js:284-289`), détail = la première phrase : « « Garage » est injoignable. », « « A » et « B » sont
injoignables. », « « A », « B » et 1 autre sont injoignables. », « La caméra « X » est injoignable. »,
« Tous les appareils ont décroché en même temps : le Mac n'est sans doute plus sur le réseau de la maison
(Wi-Fi, IPv6). Vérifiez le Wi-Fi du Mac. » (`tiles.js:261-281`). Icône ✓ verte ou triangle orange.
**Remplacée 6 s** par « Mode Absent · raccourci iPhone » (icône info, `app.js:195-200`, `:311-319`).
Ni bouton ni lien : la carte ne mène nulle part (« Garage » n'est pas touchable).

### 4.3 Bloc 3 : carte « Présence »

`presence.js:42-72` : ligne 1 « À la maison : vous et Sam » ou « Personne n'est à la maison » (15 px, gras) ;
ligne 2 « Léa n'est pas là depuis 17:20 » ; ligne 3 « Mode Présent, automatique » ; ligne 4 (orange) « La box
ne répond pas : la présence peut ne pas être à jour. » ; à droite, pastilles rondes 30 px (initiale, barrée
si absent) avec le prénom dessous (12 px, 40 px de large max, tronqué). Hauteur ≈ 75-90 px. Pas cliquable.

### 4.4 Bloc 4 : carte « Dehors »

« Dehors · {lieu} » (13 px) / « 7,4 °C · 82 % · 1 014 hPa » (17 px) / « Relevé à 14:30 » ou « Dernier relevé à
14:30 : Open-Meteo ne répond pas » (orange) (`app.js:408`, `extensions.js:36-47`). Hauteur ≈ 88 px.

### 4.5 Bloc 5 : « Installer sur l'iPhone »

Fond `accent_soft`, titre « Installer sur l'iPhone », « Étape N sur M », barre de progression 4 px, une phrase
(« Ajouter vos raccourcis : **Je pars**, **Je rentre**, **Mode nuit** et **Mode vacances**. » ou « Ajouter le
**widget** à l'écran d'accueil. » ou « Activer les **notifications** sur cet iPhone (facultatif). »), boutons
texte « Continuer l'installation » et « Plus tard » (`app.js:698-752`). Hauteur ≈ **155-160 px**. S'affiche
**même dans l'app déjà installée** : il ne s'agit pas d'ajouter Ostal à l'écran d'accueil mais de ses
raccourcis et de son widget. « Plus tard » la masque 1 semaine (`push.js:54-58`).

### 4.6 Bloc 8 : **les pièces et leurs tuiles** (le point capital)

**Une carte par pièce, une ligne-bouton par appareil dans la carte.** Précisément :

- **Le regroupement** (`tiles.js:199-226`, `groups`) : pour chaque appareil non pont, `roomOf` (`:168-197`)
  trouve la pièce par la **première pose de l'appareil sur le plan qui tombe dans un rectangle de pièce**
  (étages puis pièces dans l'ordre du plan ; un volet qui équipe une porte ou une fenêtre prend la pièce de
  cette ouverture). Les pièces sortent **dans l'ordre du plan**, pas par ordre alphabétique ni par fréquence
  d'usage ; les appareils sans pièce vont dans un dernier groupe « Sans pièce » ; les ponts forment un bloc
  « Ponts » tout à la fin (`app.js:802-809`, carte double largeur sur écran large, `app.css:196`). **Sans plan
  dessiné, tous les appareils tombent dans « Sans pièce »** : l'app web ne sait ni créer ni modifier le
  plan (« Le plan se dessine dans l'application de bureau. », `plan.js:11`).
- **La carte** `article.room` (`app.js:754-766`, `app.css:198-209`) : fond `surface`, trait fin, rayon 10 px,
  marges internes 10 × 12 px, lignes séparées par 6 px. **À 390 px : 2 colonnes** de ≈ 173 px (`app.css:189`,
  `:190-192` : un nombre impair de pièces fait occuper toute la largeur à la dernière). À partir de 600 px :
  colonnes de 240 px mini.
  - **En-tête** (`.room-head`) : le nom de la pièce en `h3` (15 px, gras), puis à droite une **pastille de
    température** `span.pill` (13 px, gris) ; l'étage (« Rez-de-chaussée ») en 11 px sous le nom **seulement
    si la maison a plus d'un étage** (`tiles.js:220`, `app.js:763`, `app.css:208`).
  - **La température de la pièce** est la **moyenne arrondie à 0,1 °C des thermomètres joignables** de la
    pièce (`tiles.js:229-243`, `roomAverages`), écrite « 21,4 °C » (`tiles.js:23`, `:251`). Aucun thermomètre
    joignable : pas de pastille. **Ce n'est pas un bouton** : un `span`, inerte, qui ne mène pas à l'onglet
    Temp. La classe `tNN` (palier 16-24) existe (`tiles.js:246`) mais **la couleur est identique pour tous les
    paliers** (`app.css:211`).
  - **Corps** : une ligne-bouton `button.tile` par appareil, **triées par nom** (`tiles.js:202`), sans
    regroupement par type. Un thermomètre est donc **une ligne parmi les autres** de la pièce : il n'y a pas
    de bloc « capteurs » de la pièce.
  - **La carte change d'aspect** : fond Lueur (teinte à 16 %) dès qu'**une** lampe est allumée ; bordure
    orange 1,5 px dès qu'**un** appareil est injoignable (`app.js:847-850`, `app.css:202-204`).
- **La ligne d'un appareil** (`tileElement`, `app.js:263-270`, `patchTile` `:272-302` ; CSS `app.css:213-237`) :
  grille 18 px (icône) + texte ; hauteur mini **44 px** ; 14 px. Ligne 1 : le nom, **sur une seule ligne,
  tronqué par « … »**. Ligne 2 : la valeur en gras. Ligne 3 (si présente) : texte de 11 px. À 390 px, le
  texte dispose de ≈ 121 px (173 - 24 de marges - 18 d'icône - 8 d'écart) soit ≈ 17 caractères à 14 px ;
  `title` donne le nom entier au survol, **inutile au toucher** (`app.js:293`).
  - Contenu par type (`tiles.js:94-155`) :

| Type (capacité) | Icône | Valeur (ligne 2) | Ligne 3 | Tap |
|---|---|---|---|---|
| Lampe (`Light`, on/off) | ampoule pleine/vide | « Allumée » (ou puissance « 8 W » si mesurée) / « Éteinte » (gris) / « — » | | **bascule** |
| Prise (`Plug`) | prise | idem, ou « 12 W » | | ouvre la fiche (jamais de bascule : « une prise peut alimenter un frigo », `tiles.js:151`) |
| Thermomètre (`temperature`) | thermomètre | « 21,4 °C » | humidité « 45 % » | ouvre la fiche |
| Porte / fenêtre (`contact`) | porte/fenêtre ouverte/fermée | « Ouverte » (orange) / « Fermée » | | ouvre la fiche |
| Volet (`cover`) | volet à lamelles | « Fermé » / « Ouvert » / « 40 % » + « ▲ » ou « ▼ » en mouvement ; « ▲ ▼ » si inconnu ; « Inconnu »/« Ouvert »/« Fermé » pour un volet RTS | « d'après le dernier ordre d'Ostal » (volet RTS) | **ouvre, ferme ou arrête** selon l'état |
| Bouton (`Button`) | rond | « Bouton » | | fiche |
| Générique | carré | — | | fiche |
| Pont | boîtier | « 3 appareils » | | fiche |

  - États : **injoignable** : la valeur est remplacée par le mot « injoignable » (orange, icône ⊘) et en
    dessous « depuis 18:02 » si le serveur le sait (`app.js:279-283`, `tiles.js:349-353`) ; **en connexion** :
    « connexion… » ; **pile faible** : « pile faible » (orange) **remplace** l'humidité (`tiles.js:141-142`) ;
    **commande en cours** : contour accent 2 px et valeur à 60 % d'opacité jusqu'à la réponse
    (`app.css:236-237`, `app.js:286`) ; **liaison perdue** : toute la grille à 55 % d'opacité
    (`app.css:241`, `app.js:853`).
  - Étiquette vocale : « nom, valeur, ligne 3 » (`app.js:301`).
- **Gestes** (`app.js:2741-2779`) : un tap = commande directe (lampe, volet) ou fiche ; **appui long de 500 ms
  = fiche** pour tous, y compris lampe et volet, avec `navigator.vibrate(10)` (inexistant sur iOS Safari) et
  **sans retour visuel** pendant l'appui ; `contextmenu` (clic droit) = fiche. Il n'y a **aucun bouton
  visible** pour ouvrir la fiche d'une lampe ou d'un volet.
- **État vide** : « Aucun appareil sur ce serveur. Ajoutez-en depuis l'app Ostal sur le Mac (« + Ajouter ») ;
  l'onglet Appareils d'Ostal Server explique comment. » (`app.js:793`) ; pendant le chargement
  « Chargement… » (même emplacement).
- **Humidité** : seulement la ligne 3 d'un thermomètre. Aucune humidité par pièce, aucun min/max, aucune
  tendance sur cet onglet.

### 4.7 Bloc 9 : rangée de réglages (7 boutons texte)

`div.section-title` (flex, retour à la ligne) : « Notifications » · « Mes connexions » · « Mes agents » ·
« Mon téléphone » (si box) · « Widgets et raccourcis » · « Extensions » · « Se déconnecter » (`app.js:810-829`).
Chaque bouton : `ghost`, 44 px de haut, 14 px gras, couleur d'accent, marges de 8 px, 12 px d'écart
(`app.css:184`, `:239`). Ils se répartissent en **3 à 4 lignes ≈ 130-175 px** tout en bas de la liste des
pièces : il faut faire défiler toute la maison pour y arriver. « Se déconnecter » a le même style que les
autres.

---

## 5. Onglet Plan (`tab = "plan"`, E)

`plan.js:174-` ; lecture seule. Ordre : barre (étages + outils) → ligne météo → cadre du plan → légende.

| Élément | Texte / contrôle | Source |
|---|---|---|
| Étages | contrôle segmenté, un bouton par étage (nom de l'étage), masqué s'il n'y a qu'un étage ; boutons 60 px mini × 44 px | `plan.js:178-184`, `:518-524`, `app.css:333-339`, `:401` |
| Outils | 3 boutons carrés 44 px : « Zoom avant », « Zoom arrière », « Recentrer le plan » (icônes seules, `aria-label`) | `plan.js:329-331`, `app.css:402-405` |
| Météo | « Dehors » / « 7,4 °C · 82 % · 1 014 hPa » / « Relevé à 14:30 » (ligne 6 px de marge) | `plan.js:209`, `:543` |
| Cadre | SVG plein cadre ; hauteur calée sur le plan (160 px mini, au plus `100dvh` - en-tête - barre - 24 px - barre de contrôle - 56 px) ; pincement à deux doigts, glissement, molette ; `aria-label="Plan de la maison"` | `plan.js:199-203`, `app.css:392-399`, `:407` |
| Pièces | rectangle teinté d'après la température moyenne (5 paliers de 16 à 24 °C, aplat à 28 %) ; **nom + « · 21,4 °C » dans le dessin** (13 px) | `plan.js:495-509`, `app.css:413-418` |
| Appareils | pastille ronde 48 px de zone de toucher (`.phit`), pictogramme, **nom court (12 caractères, « … ») et valeur** dessous (12 px et 11 px) ; Lueur si allumé, bordure orange si injoignable ou pile faible ; les volets des portes et fenêtres s'affichent sur l'ouverture (« Volet ouvert », « Volet fermé », « Volet : état inconnu ») | `plan.js:128`, `:143-144`, `:367-400`, `app.css:425-441` |
| Caméras | pictogramme caméra, valeur « injoignable » ou « inconnue » ; **un toucher ouvre l'onglet Caméras** | `plan.js:433-449`, `app.js:948` |
| Légende | « Allumé » · « Injoignable » · « Teinte » (12 px) | `plan.js:215`, `app.css:448-452` |
| Vide | « Le plan se dessine dans l'application de bureau. » ; pendant le chargement « Chargement… » | `plan.js:11`, `:534` |

Gestes : un tap sur un appareil ouvre la **fiche à demi hauteur** (`#sheet.half`, 60 dvh, `app.js:947`,
`app.css:252`) ; **le plan ne commande rien**. Les objets sont à taille d'écran constante (zoom des
pictogrammes plafonné, `plan.js:21`). Le clavier déplace la vue (`plan.js:650-662`).

---

## 6. Onglet « Temp. » (`tab = "temps"`, E) : toutes les températures

`temps.js:51-308`, appelé par `app.js:906-922`. **Une seule page, un seul graphique, tous les capteurs.**

- **Capteurs montrés** : tout appareil dont `caps.temperature` est vrai, ponts exclus
  (`app.js:891-904`). Un capteur injoignable reste dans la liste. Vide : « Aucun thermomètre sur ce
  serveur. » (ou « Chargement… », `app.js:917`).
- **Barre de période** : contrôle segmenté « 1 h » · « 24 h » · « 1 semaine » (`temps.js:11-14`), 44 px,
  défaut **24 h** ; à côté, une note d'état : « Chargement… » (premier chargement ou changement de
  période), « Historique indisponible. », « Historique indisponible pour N capteur(s). » (`temps.js:177`,
  `:194`). Le choix est gardé dans `localStorage` clé `ostal.temps` avec les courbes masquées (`temps.js:15`,
  `:20-35`).
- **Graphique** (`charts.js:246-`, `tempChart`) : une courbe par capteur, **couleur fixe = rang parmi les
  identifiants** (8 couleurs `series-1…8` ; au-delà du 8e, tirets, `temps.js:62-64`) ; hauteur 260 px sous
  520 px de large, 300 jusqu'à 1000, 340 au-delà (`temps.js:205`) ; heures rondes locales, virgule décimale,
  courbe coupée sur les vrais trous ; texte du graphique 11 px (`app.css:345`) ; `role="img"` « Courbes de
  température ».
- **Curseur** : toucher ou glisser sur le graphique (`touch-action: pan-y`) affiche une ligne verticale et une
  **infobulle** : sur téléphone, une ligne **au-dessus** du graphique (`app.css:357-362`) avec l'heure
  (« aujourd'hui 14:05 »…) et « {nom du capteur} {valeur} » pour chaque courbe visible (`temps.js:220-242`).
  L'infobulle est `aria-hidden` : le graphique est muet pour VoiceOver, la légende le remplace.
  Un toucher ailleurs ferme le curseur (`temps.js:274-276`) ; flèches ← → au clavier.
- **Légende = tableau** (`temps.js:89-122`, `app.css:370-382`) : colonnes **Capteur · Actuel · Min · Max** ;
  une ligne de 44 px par capteur ; dans la colonne « Capteur » : case à cocher (18 px dans une ligne
  cliquable de 44 px), pastille de la couleur (ou tiretée), puis `Nom (Pièce)` (la pièce est omise si le nom
  la contient déjà, `temps.js:135`, ou si le capteur est « Sans pièce »). « Actuel » : « 21,4 °C » (gras) ou
  « ⊘ injoignable » (orange) ; Min/Max de la période, « — » si aucun point ou si injoignable. Cocher/décocher
  masque la courbe et grise la ligne (45 %).
- **Tri** : par identifiant de nœud (longueur puis ordre alphabétique, `temps.js:45`), **pas par pièce** :
  deux capteurs d'une même pièce ne sont pas voisins.
- **Rafraîchissement** : valeurs actuelles en direct (`refreshLive`, `temps.js:292-299`), courbes toutes les
  60 s (1 h, 24 h) ou 10 min (semaine) (`temps.js:16-17`, `:280-284`).
- **Ce que la page ne montre pas** : aucune température **moyenne par pièce**, aucune humidité, aucune
  consigne ou chauffage, aucun regroupement par pièce, aucun accès direct à un capteur (pas de fiche depuis
  la légende).
- Largeur ≥ 1000 px : graphique et légende en deux colonnes (`app.css:383-386`).

---

## 7. Onglet Caméras (`tab = "cameras"`, E)

`app.js:1184-1255`. Dessus : éventuel bandeau `banner` « Ce navigateur ne sait pas décoder la vidéo
(WebCodecs). Sur iPhone et iPad, il faut iOS 17 ou plus récent. » (`:1191`). Puis la grille `.cams` (une
colonne à 390 px, `app.css:455`), puis la section « Événements ».

| Élément | Texte / comportement | Source |
|---|---|---|
| Vignette | 16:9, ≈ 358 × 201 px, fond sombre ; **un flux réduit lu en direct pour au plus 4 vignettes visibles**, les autres affichent l'image fixe rafraîchie toutes les 20 s | `app.js:964-1014`, `app.css:456-460` |
| Nom | en haut à gauche, 15 px gras sur fond sombre translucide | `app.js:1215-1221`, `app.css:463` |
| Sous le nom | « En direct » ou « Image fixe · HH:MM · Touchez pour ouvrir » (11 px) | `app.js:986` |
| Message central | « En attente… » · « Touchez pour ouvrir » · « Connexion… » · « Flux interrompu, reprise… » · « Reconnexion… » · « Session terminée » · « Caméra introuvable » · « Pas d'image pour l'instant » · « Image en cours de chargement… » · « Serveur trop ancien pour les images fixes » · « Ce navigateur ne décode pas ce flux vidéo. » · « Erreur de décodage de la vidéo. » | `app.js:1011`, `cameras.js:61,69,94,105-106,119,122,170,174-179` |
| États de caméra | « Caméra injoignable » ; « Vérification… » ; « Vidéo non prise en charge » ; **« Éteinte en mode Présent »** (selon le mode) | `app.js:1225-1228`, `mode.js:27` |
| Plein écran | bouton icône 44 px en haut à droite (`aria-label` « {nom} : plein écran » / « : quitter le plein écran ») ; **toute la vignette est aussi cliquable** (`div` sans rôle) ; repli en plein écran CSS sur iPhone ; le bouton Retour du navigateur ou Échap sort | `app.js:1230-1236`, `:1257-1345`, `app.css:468-478` |

Sous les vignettes, **« Événements »** (`h2`, 18 px, `app.js:1048`) : note éventuelle « Détection {moteur} » /
« Détection désactivée. » / « Détection suspendue : le serveur est surchargé. » (`:1054`, `:1059`) ; erreur
« Événements indisponibles pour l'instant » ; vide « Aucun événement ces 7 derniers jours. » / « Chargement… »
(`:1071`). Chaque événement est une carte-bouton de ≈ 89 px : capture 112 × 63 (ou pictogramme de classe),
ligne 1 « Personne · Garage · en cours » (15 px gras), ligne 2 « aujourd'hui 14:05 », ligne 3 optionnelle
(description), ligne 4 « ⊘ normal / ⚠ suspect / ✕ critique » (`app.js:1078-1110`, `events.js:10-25`). Liste
de 60 événements maximum (`:113`). Les 60 vignettes sont dessinées (images chargées), sans pagination.

**Feuille d'un événement** (`openEvent`, `app.js:1116-1182`, F) : titre « Personne · Garage » ; note
« aujourd'hui 14:05 · score 82 % · en cours : le clip sera prêt à la fin du passage · clip 12 s » ; capture ;
description, avec « (menace : suspect) » ; si clip : bouton « Lire le clip » → « Chargement du clip… » →
lecteur vidéo, ou « Clip indisponible : {détail} » / « Clip indisponible, réessayer » ; bouton rouge
« Supprimer l'événement » (+ confirmation) puis « Suppression impossible : {détail} ».

Ouvrable aussi depuis une notification push (`#evenement=<id>`, `app.js:2419-2430`).

---

## 8. Mode de la maison

- **Entrées** : la pastille de l'en-tête (§ 3.1) et le 5e onglet (§ 3.3) ouvrent la même feuille
  (`app.js:2536-2537`). Rien ne se passe si la liaison est perdue ou si le mode est inconnu (`:2477`) :
  **aucun message**, bouton seulement `aria-disabled`.
- **Feuille « Mode de la maison »** (F, hauteur au contenu, min 260 px, `app.js:2476-2516`) : 4 lignes
  boutons de 72 px mini, icône 24 px + nom (15 px) + effet (13 px, jusqu'à 2 lignes) + état à droite :

| Mode | Effet cité (`mode.js:57-62`) |
|---|---|
| Présent | « Caméras intérieures éteintes, extérieures en diffusion. » |
| Absent | « Toutes les caméras en surveillance. » |
| Nuit | « Caméras intérieures éteintes, extérieures en surveillance. » |
| Vacances | « Toutes les caméras en surveillance. » |

  États : « Envoi… » le temps de la confirmation du serveur, puis « Actif » (avec ✓ sauf pour Présent) ;
  le mode actif a un contour de 2 px ; les 4 lignes sont grisées pendant l'envoi. **La feuille ne se
  ferme pas** après le choix (`app.js:2520-2534`) : il faut « Fermer », le fond ou Échap.
- Le mode se retrouve aussi : dans la carte « Présence » (« Mode Présent, automatique »), dans le toast ou la
  carte d'état (« Mode Absent · raccourci iPhone »), et dans le message d'une caméra éteinte (« Éteinte en
  mode Nuit »).

---

## 9. Feuille d'appareil (`#sheet`, F)

Ouverte par : tap sur une ligne sans commande directe (thermomètre, prise, porte, bouton, pont, appareil
injoignable), appui long sur n'importe quelle ligne, tap sur un appareil du plan (demi-hauteur). Structure
commune (`index.html:80-87`, `app.js:1417-1514`, `app.css:245-266`) : poignée décorative 36 × 5 px (aucun
geste associé : `grep` ne trouve aucun gestionnaire sur `.grab`), titre = nom de l'appareil, bouton texte
« Fermer » (44 px, `aria-label="Fermer"`), corps ; `max-height: 88dvh`, `min-height: 260px`, rayon 14 px ;
le fond est atténué par `#sheet-backdrop` (toucher = fermer) et `#app` devient `inert`.

Contenu, du haut vers le bas :
1. **Grande valeur** 34 px (« Allumée », « 21,4 °C », « injoignable », « Fermé »…), orange si anormal, Lueur
   si lampe allumée (`app.css:262-265`).
2. **Sous-ligne** 13 px : « {Pièce} · Ouverture en cours · Humidité 45 % » ou « pile faible » (`app.js:1403-1415`).
3. **Commandes** (seulement si l'appareil répond) : `on/off` → « Allumer » / « Éteindre » (état = `aria-pressed`) ;
   volet → « Ouvrir » / « Arrêter » (sauf RTS) / « Fermer » ; boutons 44 px, plusieurs par ligne, 96 px mini
   (`app.js:1452-1466`).
4. **Thermomètre** : « min 18,2 °C · max 22,6 °C · 24 h » + courbe 24 h (340 × 150, `charts.js:35`) ; ou
   « Historique indisponible. » (`app.js:1480-1484`).
5. **« Informations techniques »** (`details`, replié, 44 px, chevron ›) : Pièce, Type, Fabricant, Produit,
   Nœud, **Liaison (« joignable » / « connexion… » / « injoignable »)**, Dernière communication (date
   locale), Pile (« 15 % (faible) »), Puissance, Position (`app.js:1487-1510`).
6. « Exposé par {pont}. » si l'appareil passe par un pont (`:1512`).

Par type : lampe/prise = 2 boutons ; volet = 3 (ou 2) ; thermomètre = courbe, aucun bouton ; porte,
bouton, pont = valeur seule ; injoignable = valeur « injoignable » en orange, **aucun bouton, aucune raison,
aucune action** (pas de « Réessayer », pas de « depuis… » au-dessus du dépliant).

---

## 10. Réglages : sept feuilles ouvertes depuis le bas d'Appareils

Toutes en `#sheet.tall` (`min-height: 80dvh`, `app.css:253`) ; titre dans l'en-tête de la feuille, « Fermer »
à droite. Toutes les listes sont hors navigation : pas de pile, sauf Extensions (sous-page avec « ‹ Extensions »).

### 10.1 « Notifications » (`app.js:1577-1597`, `:2049-2173`)
Intro « Recevez les alertes de la maison sur cet appareil même quand l'app est fermée. Le message part
chiffré par le service de notifications d'Apple (ou de votre navigateur) : lui ne peut pas le lire. » ;
interrupteur (`role=switch`, 51 × 31) « Notifications activées sur le serveur » ; « Coupées : rien n'est
envoyé, à aucun appareil. » ; « Cet appareil » : selon l'environnement, un encart « Ajouter Ostal à l'écran
d'accueil » avec 3 étapes (« Touchez Partager. », « Touchez « Sur l'écran d'accueil ». », « Touchez « Ajouter »,
puis ouvrez Ostal depuis l'écran d'accueil. »), la note « iOS 16.4 ou plus, et Ostal ajouté à l'écran
d'accueil. », un bouton grisé « Activer les notifications sur cet appareil » avec sa raison « Inactif dans
Safari : ouvrez Ostal depuis l'icône de l'écran d'accueil pour l'activer. » ; une fois abonné, 5 cases
(« Règles « Notifier » », « Détections caméra (Surveillance) », « Pile faible (moins de 15 %) », « Appareil
injoignable (plus de 10 min) », « Demandes d'un agent d'IA à valider », `push.js:202-208`), « Envoyer un essai »,
« Désactiver sur cet appareil » ; puis « Appareils abonnés » avec, par ligne, « {étiquette} (cet appareil) »,
« {service} · depuis le {date} · dernier envoi : {erreur} » et « Révoquer ». États/erreurs : « Chargement… »,
« Un instant : une action est en cours. », « Ce serveur ne gère pas encore les notifications : mettez-le à
jour. », « Notifications refusées : réautorisez-les dans Réglages › Notifications › Ostal. », « Cet appareil
est abonné. », « Essai envoyé : il arrive dans quelques secondes. », « Cet appareil ne recevra plus rien. »,
et les textes d'indisponibilité de `push.js:98-111`.

### 10.2 « Mes connexions » (`app.js:1605-1679`)
« Compte : {nom} » ; paragraphe de 3 lignes « Les téléphones et ordinateurs où votre compte est ouvert. Couper
une connexion la ferme tout de suite… » ; titre « Ouvertes sur votre compte » ; par connexion : nom, « App
web · iPhone · Dernier accès : aujourd'hui, 18:31 », « Où : Sur place » ou « À distance (Tailscale) », bouton
« Couper » ; la connexion courante : « ✓ Cet iPhone ». Vide « Aucune connexion ouverte pour l'instant. ».

### 10.3 « Mes agents » (`app.js:1786-2019`)
Intro (« Un agent d'IA (Claude Code, Cursor…) peut lire la maison et, si vous le décidez, la commander. Ce
qu'il lit part chez son fournisseur. Vous le coupez quand vous voulez. »), statut éteint (« L'accès des agents
est éteint sur ce serveur : aucun agent ne peut se connecter. Il s'allume depuis le Mac du serveur, dans
Ostal Server › Réglages › Agents IA. »), « Prévoyez l'agent sur un autre ordinateur que le Mac du serveur… »,
liste (« Droits : Lecture, Commandes · 2 appareils permis », « Expire dans 29 jours », « Dernier appel il y
a 4 min, 3 appels aujourd'hui », bouton « Révoquer »), « Ajouter un agent » → formulaire (« Nom de l'agent »,
« Durée » [7 jours … 1 an], 3 cases de droits et leurs notes, liste d'appareils permis, « Créer l'agent » /
« Annuler ») → écran du **jeton** affiché une fois (« Voici le jeton de cet agent. Il ne s'affichera plus. »,
zones de texte à copier : jeton, 3 lignes de terminal, `.mcp.json`, `.cursor/mcp.json`, « Détails, Tailscale et
certificat : docs/agents-ia.md. », « J'ai rangé le jeton »).

### 10.4 « Mon téléphone » : voir § 2.

### 10.5 « Widgets et raccourcis » (`app.js:2182-2416`)
Deux sections numérotées. « Vos raccourcis » : notes (« Installés sur cet iPhone, pour vous seul. », une note
de 3 lignes sur « Je pars » / « Je rentre »), bouton principal « Installer mes raccourcis » (« Préparation… »),
3 étapes avec liens « Je pars », « Je rentre », « Mode nuit », « Mode vacances » ; « Liens valables N
minutes. Si rien ne se passe, ouvrez cette page dans Safari… » ; « Révoquer mes raccourcis ». « Votre widget » :
« Relié à votre compte. », lien « Installer Scriptable (App Store, gratuit) », bouton « Installer le widget »,
4 étapes (« Dans Scriptable, touchez « + ». », « Collez le script copié. », « Nommez le script « Ostal ». »,
« Ajoutez le widget Scriptable à l'écran d'accueil et choisissez le script Ostal. »), « Révoquer le widget ».
Sur une adresse inutilisable : bouton grisé et phrase d'explication (`widgets.js:53-57`). Android : « Pas de
raccourcis : la présence par le Wi-Fi suffit. » (`widgets.js:21`).

### 10.6 « Extensions » (`app.js:1690-1770`)
Liste « Des fonctions en plus, intégrées à Ostal Server. Toutes sont inactives tant qu'on ne les active pas, et
certaines sortent sur Internet : leur page le dit. Se règle dans Ostal Server, sur le Mac. » ; 3 lignes (Météo
extérieure, Volets Somfy, Bbox) avec nom, description et « Active » / « Inactive ». Page d'une extension :
« ‹ Extensions », encart de divulgation, ligne « {nom} — Actif/Inactif », phrase d'état (`extensions.js:60-110`),
note, « Se règle dans Ostal Server, sur le Mac. ». **Lecture seule.**

### 10.7 « Se déconnecter » : action directe, sans feuille ni confirmation (`app.js:2762`).

---

## 11. États transversaux

| État | Ce qui s'affiche | Source |
|---|---|---|
| **Chargement initial** (jeton valide, snapshot pas encore reçu) | Appareils : « Chargement… » sous « Pièces » ; Plan, Temp., Caméras : « Chargement… » ; pastille de mode et 5e onglet masqués ; **aucun squelette** | `app.js:793`, `:917`, `:1201`, `plan.js:534`, `:2450` |
| **Démarrage à froid sans réseau ou serveur arrêté** | `state.loaded` reste faux → `renderLost` ne montre rien (`app.js:2542`), `onStatus("lost")` ne pose `lostAt` qu'après un premier état (`:2644`) → **« Chargement… » sans fin, sans bandeau, sans « Réessayer »** ; la coquille vient du cache du service worker | `app.js:2541-2548`, `:2640-2646`, `sw.js:39` |
| **Liaison perdue après un premier état** | bandeau § 3.2 ; carte d'état et carte de présence masquées ; note « Dernières valeurs connues. Lu à HH:MM. » ; grille à 55 % ; pastille et 5e onglet grises ; reprise automatique (attente 1 s doublée jusqu'à 15 s, `api.js:192`, `:230`) | `app.js:309`, `:347`, `:851-858` |
| **Réveil de l'appareil** | après 15 s cachée, connexion refaite ; moins, reconnexion immédiate (`app.js:2781-2810`) | |
| **Session expirée** | retour à la connexion avec « Session expirée : reconnectez-vous. » | `app.js:2704` |
| **Appareil injoignable** | ligne § 4.6 ; carte de pièce à bordure orange ; carte d'état « Une chose à regarder » ; notification push après 10 min | |
| **Pile faible** | « pile faible » orange à la place de l'humidité sur la ligne ; « Pile : 15 % (faible) » dans la fiche | `tiles.js:141-142` |
| **Commande refusée** | toast « La commande n'a pas pu être envoyée. » ; la ligne revient à l'état réel après 5 s au plus | `app.js:204-220` |
| **Hors ligne (PWA)** | la coquille s'ouvre ; rien de la maison n'est en cache (`sw.js:1-3`) | |
| **Service worker** | version `v20` ; aucune bannière « mise à jour disponible » | `sw.js:4` |

---

## 12. Parcours principaux (nombre de touchers, depuis l'app ouverte sur Appareils)

| Tâche | Chemin actuel | Touchers |
|---|---|---|
| Allumer une lampe | toucher la ligne de la lampe | **1** (retour visuel immédiat : contour accent, valeur à 60 % ; la pièce prend la teinte Lueur à la confirmation) |
| Allumer une prise | ligne → fiche → « Allumer » → « Fermer » | **3** (plus l'appui long ne change rien : même fiche) |
| Ouvrir/fermer un volet | toucher la ligne (bascule selon l'état) ; arrêter : retoucher pendant le mouvement | **1** |
| Voir la température d'une pièce | lire la pastille de l'en-tête de la carte de la pièce (si la pièce est à l'écran) | **0** (+ défilement) ; sans thermomètre joignable, rien |
| Voir toutes les températures | onglet « Temp. » | **1** |
| Voir une courbe d'un capteur précis | « Temp. » + toucher le graphique (toutes les courbes, curseur) ; ou ligne du thermomètre → fiche (courbe 24 h seule) | **1** ou **2** |
| Voir une caméra | onglet « Caméras » (vignette en direct) | **1** ; plein écran : **2** |
| Changer de mode | pastille ou 5e onglet → ligne du mode → « Fermer » | **2** pour changer, **3** pour revenir à l'écran |
| Voir pourquoi un appareil ne répond plus | l'état se lit sans toucher (« injoignable », « depuis 18:02 », carte d'état) ; **la cause** : ligne → fiche → « Informations techniques » (Liaison, Dernière communication) | **0** pour le fait, **2** pour l'heure complète ; **aucun chemin** pour la cause ni pour le remède (sauf la phrase « Vérifiez le Wi-Fi du Mac » en cas de panne d'ensemble) |
| Déconnecter l'app | défiler jusqu'au bas d'Appareils → « Se déconnecter » | **1** + un long défilement |
| Réglages quelconques | défiler jusqu'au bas d'Appareils → bouton → feuille | **1** + un long défilement (sur l'onglet Appareils seulement) |

---

## 13. Mesures de typographie et de cibles relevées dans le CSS

- **Toutes les tailles sont en `px`**, aucune en `rem`, `em` ou `-apple-system-body` ; `-webkit-text-size-adjust:
  100%` (`app.css:25`). Corps `14 px` (`:17`), petit `13 px` (`:18`), tokens `caption 11`, `title 15`,
  `heading 18` (`design/tokens.json`). Autres : 12 px (étiquettes de formulaire, légende du plan, nom des
  pastilles de présence, infobulle du graphique), 17 px (titres d'état, de feuille, de confirmation, météo),
  22 px (titre du choix du téléphone), 34 px (valeur de la fiche). Texte du graphique : 11 px (`app.css:345`).
  Nom du plan : 12 px ; valeur : 11 px (`:425-426`).
- **Familles** : pile système `-apple-system, BlinkMacSystemFont, "Segoe UI", Roboto…`
  (`design/tokens.json` `font.family`) : SF sur iOS.
- **Cibles** : `--web-control-h: 44px` est appliqué aux boutons, lignes d'appareil (`min-height: 44px`,
  `app.css:213`), onglets, lignes de légende, cases (ligne entière), interrupteurs (hauteur 44, piste 31),
  outils du plan (44 × 44), zones de plan (48 px). Écarts entre lignes d'une même carte : 6 px.
- **Motion** : `transition: background-color 0.12s` seulement sous `prefers-reduced-motion: no-preference`
  (`app.css:482-484`).
