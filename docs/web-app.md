# App web mobile (PWA)

## Maison : Liste · Plan (décisions d'Hamdi du 8/12)

Planches `D-*` du canevas « Refonte d'Ostal : serveur et app » (page « Décisions du 8/12 »).

- **Trois onglets** : Maison · Températures · Caméras. **L'onglet Plan est retiré** : Maison a sous son titre un
  segment **Liste · Plan** (le segment habituel : 36 pt visibles, 44 de cible, pictogramme et libellé). La **Liste**
  montre toujours **toute la maison**, sans filtre d'étage. Le **Plan** garde tout ce qu'il faisait (`plan.js`,
  variante A sans cadre, pastilles, gestes) et **son propre segment d'étages** (à partir de deux étages, un étage à la
  fois, jamais « Tous ») ; il s'ouvre sur l'étage vu en dernier, sinon le premier étage garni.
- **Réglages gardés sur l'appareil**, dans une seule clé `localStorage` **`ostal.vue`** :
  `{ vue: "liste" | "plan", grouper, tri, dernierEtage }` (`affichage.js`, essayé par `affichage.test.mjs`) ; une valeur
  illisible reprend sa valeur par défaut. La clé `ostal.rooms` (ordre personnel des pièces) ne change pas ; un appareil
  qui en avait déjà une démarre sur le tri « Mon ordre ».
- **Anciennes adresses** : `#plan` (signet, écran d'accueil, ancien lien) ouvre **Maison › Plan**, au démarrage comme
  en cours de route (`hashchange`), puis l'adresse redevient celle de l'app.
- **Menu Affichage** (planches `D-Affichage`, `D-Maison-groupee`) : un bouton « Affichage » dans la barre de la Liste
  (caché sur le Plan) ouvre une feuille (rayon `radius.sheet`, « OK » pour fermer) : interrupteur **« Grouper par
  étage »** (éteint par défaut), **« Trier les pièces »** (Ordre du plan · Mon ordre · Nom (A → Z)), lien **« Modifier
  mon ordre… »** et la phrase « Ces réglages restent sur cet appareil. ». Le lien « Modifier l'ordre des pièces » de
  fin de liste est retiré : on passe par ce menu.
- **Liste groupée** : un titre d'étage « Rez-de-chaussée · 3 pièces » au-dessus de ses cartes ; « Sans pièce » et les
  ponts vont à la fin sous **« Autres »**.
- **Mon ordre** : le mode à poignées existant (glisser, flèches au clavier, « Terminé »). Groupé, une pièce se déplace
  **dans son étage seulement**, une liste par étage, sans changer la place absolue des pièces des autres étages dans
  `ostal.rooms` ; une pièce nouvelle va à la fin de son étage. Annonce : « Salon, position 2 sur 3, Rez-de-chaussée ».
  Choisir **Nom** n'efface pas Mon ordre. Logique pure dans `affichage.js` (`arrange`, `mergeOrder`, `moveInFloor`,
  `orderToSave`, `movedText`), essayée par `affichage.test.mjs` sur la fixture
  `crates/server/web/fixtures/maison-groupes.json` (à reprendre plus tard par un test Rust).
- **Grands écrans** (planches `D-Tablette-Maison`, `D-Bureau-Maison`) : deux seuils écrits en dur, 768 et 1200 px,
  commentés en fin d'`app.css`, et une seule constante JS `BREAKPOINTS` (`app.js`) pour `matchMedia`.
  - **Téléphone** (< 768) : rien ne change.
  - **Tablette** (768 à 1199) : barre d'outils en une ligne (Liste · Plan, puis le segment d'étages du Plan ou
    « Affichage » avec son libellé) ; menu Affichage **ancré** sous son bouton (340 px, voile transparent, ni poignée
    ni glissement) ; cartes de pièce en **2 colonnes** ; barre d'onglets compacte (pictogramme et libellé côte à côte).
  - **Bureau** (≥ 1200) : onglets **soulignés en haut** (42 px, avec le mode et « ⋯ »), plus de barre du bas ; titre de
    26 px qui ne se replie pas ; **une carte par pièce en grille** (3 colonnes au plus) ; non groupé, une petite note
    d'étage à côté du nom de la pièce ; la **fiche d'un appareil** devient un **panneau de 360 px à droite**, non modal
    (pas de voile, l'app reste utilisable, Tab en sort, Échap le ferme ; changer d'onglet le ferme) et le contenu, Plan
    compris, se resserre à côté. Températures et Caméras passent de 1000 à 1200 px (caméras : 3 colonnes au plus).
  - Le segment d'étages du Plan est rangé dans la barre d'outils de Maison (`plan.js`, `ctx.floorsHost`) ; sur
    téléphone il garde sa propre ligne sous Liste · Plan.
- Rayons : `design/tokens.json` a maintenant `radius.group` (12) et `radius.sheet` (20) ; `--web-radius-group` et
  `--web-radius-sheet` d'`app.css` les reprennent (rendu inchangé).

## Refonte iPhone : la coquille (lot 1, préversion)

Maquettes : `docs/refonte-mobile/canvas` (`Mob-*`), cotes dans `docs/refonte-mobile/GABARIT-MOBILE.md`,
architecture dans `docs/refonte-mobile/archi.md`. Les tuiles de pièce et les fiches d'appareil sont refaites (lot 2), ainsi que Températures,
Caméras, Événements et Plan (lot 3).

- **Texte** : tailles en `rem` sur `font: -apple-system-body` (repli 17 px), donc le texte suit le réglage
  « Taille du texte » de l'iPhone (Dynamic Type). Échelle en variables `--fs-*` (grand titre 34 pt, Title 2
  22, Body 17, Subheadline 15, Footnote 13, Caption 12). Seul le libellé d'onglet reste à 10 px. Cibles de
  44 pt au moins, zones sûres `env(safe-area-inset-*)`, thèmes clair et sombre par `prefers-color-scheme`
  (le voile des feuilles est tiré des jetons).
- **Trois onglets** depuis le 8/12 (voir plus haut ; avant : quatre, avec Plan) : Maison · Températures · Caméras (libellés entiers, 49 pt + zone sûre). « Mode »
  n'est plus un onglet. Un second toucher sur l'onglet actif remonte en haut ; chaque onglet garde son
  défilement. Pas d'adresse par onglet pour l'instant (`#evenement=` d'une notification et le retour du plein
  écran caméra n'y sont pas mêlés).
- **Rangée de titre** (52 pt, sans logo) : grand titre de 34 pt qui se replie en titre de 17 pt au centre dès
  qu'on défile (la rangée garde sa hauteur : rien ne bouge) ; **pastille de mode** à droite sur les quatre vues
  (Présent : fond Lueur ; autres : fond doux, bord d'accent ; liaison perdue : grisée, la feuille s'ouvre et
  dit « Modifiable quand la maison répond. ») ; « ⋯ » (Réglages) sur Maison seulement.
- **Maison** : plus rien avant la première pièce (ni carte d'état, ni présence, ni météo, ni « Installer sur
  l'iPhone », ni titre « Pièces »). **Une ligne d'alerte de 44 pt** quand un appareil ne répond plus
  (`alertLine` de `tiles.js` : « Garage ne répond plus » + « Voir › » qui ouvre sa fiche ; plusieurs :
  « 2 appareils ne répondent plus » + « Voir › » qui mène à la première pièce touchée ; un nom qui existe plusieurs
  fois dans la maison est précédé de sa pièce : « Chambre · Volet ne répond plus »). Exception gardée : la
  carte « Demande à valider » d'un agent d'IA (voir plus bas) n'apparaît que quand une demande existe, dans **toutes**
  les vues (Liste, Plan, Températures, Caméras) et en haut de la feuille de Réglages.
- **Liaison perdue** : après un premier état, la ligne d'alerte « Plus de connexion à la maison · Réessayer »
  (toutes vues), les dernières valeurs restent, les commandes sont inertes (`sendCommand` ne part pas, aucun
  message d'échec ; la fiche grise ses boutons). **Au démarrage à froid** (`coldStartPhase` de `api.js`) :
  des squelettes pendant 3 s, puis « Plus de connexion à la maison » / un conseil / « Réessayer » ; la reprise
  automatique continue derrière. Un seul rendu pour les quatre vues. Le conseil (`houseHint` de `api.js`, repris par
  l'écran de connexion) dépend de l'endroit : appareil sans réseau ; adresse d'accès à distance (le réseau de
  l'appareil, puis l'accès à distance) ; sinon le Mac et le Wi-Fi de la maison. « Tailscale » n'y est jamais écrit.
- **Liaison figée** (Mac endormi, réseau muet) : l'app demande un signe de vie (`/api/ws?…&alive=1`, toutes les 20 s) ;
  sans rien pendant 45 s, ou sans premier état après 10 s, elle annonce la liaison perdue et repart d'une connexion
  neuve. Toute requête a un délai (30 s, 8 s pour un ordre, plus pour un clip). Au retour, la liste des événements
  et les courbes ratées sont relues ; une lecture ratée ne vide pas une courbe déjà affichée.
- **Feuille** (`showSheet` / `closeSheet` / `enableSheetDrag` dans `app.js`) : poignée de 16 pt, barre de 52
  (titre centré, « OK » : jamais « Fermer », qui est l'ordre d'un volet), **hauteur du contenu** plafonnée (au-delà, le contenu défile dans la feuille),
  se ferme par « OK », le voile, Échap, ou **en la tirant vers le bas** (poignée et barre de titre) ; le
  fond devient inerte, le focus reste dans la feuille puis revient à ce qui l'a ouverte. Les pages de Réglages
  prennent presque tout l'écran (`#sheet.tall`).
- **Mode** : la pastille ouvre une feuille avec la présence en une ligne (« Hamdi est là · Léa n'est pas là
  depuis 17:20 », `presenceLine`) et quatre rangées (coche sur l'actif ; sous chacun, quand il sert, `whenToUse`, puis
  son effet sur les caméras, `effect`), et une ligne qui explique « en direct » et « en surveillance ». Elle **se ferme au choix** une fois le serveur confirmé ; la rangée choisie porte un
  indicateur. Un changement de mode venu d'ailleurs est une notification brève (« Mode Absent · raccourci
  iPhone »).
- **Membre ou administrateur** ([droits](comptes-droits.md)) : un membre ne voit ni la page Visages, ni « Effacer » sur un
  événement, ni la correction d'un visage (sauf « Ce n'est pas moi » sur un passage à son nom) ; l'interrupteur commun des notifications est grisé, et Réglages le dit.
- **Réglages** (« ⋯ ») : une feuille en liste groupée, deux groupes sans titre : Notifications, Automatismes, Mon téléphone
  (absent sans box reliée), Raccourcis et widget, Extensions ; puis le compte (« Hamdi · 2 connexions ») et
  **Se déconnecter** (alerte de confirmation) ; une seule phrase en pied : « Agents IA et journal : dans Ostal Server,
  sur le Mac. Plan : à dessiner dans l'app de bureau. ». Le journal d'activité n'existe pas dans l'app web ; le plan s'y lit, mais se dessine dans l'app de bureau. Les valeurs (Activées, Installés, 1 active, 2 connexions) arrivent en tâche de
  fond et se posent sur place. Les pages s'empilent dans la même feuille (« ‹ Retour ») :
  - **Notifications** : « Sur cet appareil » : « Autoriser » ; « Me prévenir pour » (détections de caméra, pile
    faible, un appareil ne répond plus, demande d'un agent, automatismes « Notifier ») ; « Envoyer un essai » ;
    « Pour toute la maison » : l'interrupteur « Notifications de la maison » (il coupe tout, pour tous les appareils ;
    le couper demande une confirmation, « Couper pour tous ») ; puis les appareils abonnés (« Retirer l'accès »).
  - **Automatismes** (`rules.js`, **lecture seule**) : une rangée par règle, avec sa phrase (« Quand… : … »), Actif ou
    Inactif, sa dernière exécution (réussie, échouée ou arrêtée en route, avec la cause en une phrase, jamais le
    texte technique du serveur), « À vérifier » (un appareil ou la caméra ne répond plus ou n'existe plus, un déclencheur
    et une condition qui se contredisent) et « En ce moment » (la condition qui n'est pas remplie, sauf si le déclencheur
    la remplit lui-même ; la caméra arrêtée ou pas en surveillance dans le mode actuel). Tout vient de l'état complet
    (`rules`, `rule_runs`) et des événements `rules_changed` et `rule_run`. Limites : le serveur ne garde que les 200
    dernières exécutions depuis son démarrage et ne note pas les départs empêchés par une condition ; une plage horaire
    n'est pas vérifiée (l'heure est celle du Mac). L'adresse d'un appel web n'est jamais montrée. Pas de pause ici : la
    seule route d'écriture (`PUT /api/rules`) remplace toutes les règles d'un coup.
  - **Raccourcis et widget** : une rangée par élément (« Installés » / « À installer »), « Retirer l'accès »
    seulement pour ce qui est installé, les liens des raccourcis et les 4 étapes du widget après l'installation.
  - **Extensions** (lecture seule) : nom, Active / Inactive, « Se règle dans Ostal Server, sur le Mac ».
  - **Compte** : connexions ouvertes, nommées par l'appareil et le navigateur (« iPhone · Safari », donné à la connexion : les
    anciennes gardent leur nom) (« Sur place · 18:31 »), « Retirer l'accès » pour chacune sauf « Cette
    connexion ».
  - Plus de « Mes agents » (jeton, `.mcp.json`) sur le téléphone : les agents se créent dans **Ostal Server, sur le Mac** (Réglages › Agents IA › « Créer un agent »). Les « Demandes à valider » restent ici.
- **Connexion et choix du téléphone** : « Ostal » (le logotype servi) à 120 pt sous la zone sûre, toujours à
  la même place ; deux champs de 50 pt, bouton principal toujours actif ; une seule ligne d'erreur sous le
  champ (« Trop d'essais. Réessayez dans 30 s. »). Le choix du téléphone est une page (grand titre, liste de
  boutons radio, « Actualiser la liste », « Plus tard… » la première fois, « Choisir ce téléphone » toujours
  actif : sans choix, un message sous la liste demande d'en choisir un), sans phrase d'explication.
- **Alertes et notifications brèves** : l'alerte de confirmation est une carte de 270 pt, boutons empilés
  (« Annuler » puis l'action, en rouge si elle détruit). Une erreur de commande est une ligne de 44 pt posée
  au-dessus de la barre d'onglets : « Commande non envoyée. · Réessayer » (elle n'est pas partie, ou le serveur l'a refusée),
  « Ordre non exécuté : Plafonnier (l'appareil a refusé l'ordre). » (un vrai refus, ou un ordre jamais parti du serveur) ou
  « Ordre non confirmé : Plafonnier. Vérifiez son état avant de recommencer. » (aucune réponse à temps : l'appareil a pu
  obéir). Si l'état attendu est déjà arrivé, rien n'est dit. Un ordre n'est **jamais** renvoyé tout seul : seul « Réessayer » le refait.
- **Essais** : `for f in crates/server/web/*.test.mjs; do node "$f"; done` (alerte, démarrage à froid, valeurs
  des rangées de Réglages, présence, catégories de notification…).

## Refonte « Nuit et Lueur » (préversion, sans changement de version) : état d'avant les lots mobiles

Ce qui suit décrit l'app avant la refonte iPhone ; les points que le lot 1 remplace sont signalés.

- **Coquille** (remplacée par le lot 1 ci-dessus) : en-tête de 52 px (logotype de 32 px, pastille de mode à cible de 44 px) et barre du
  bas à cinq entrées : Appareils, Plan, Temp., Caméras et **Mode**. Mode montre le mode actuel avec
  son icône et ouvre la feuille des modes (quatre lignes, l'effet de chaque mode d'après `effect`
  de `mode.js`, « Actif » sur le mode du serveur). Le choix ne s'affiche qu'après la réponse du
  serveur. Le menu déroulant n'existe plus.
- **Appareils** (carte d'état, « Installer » et titre « Pièces » retirés par le lot 1) : carte de phrase d'état (`statusSummary` de `tiles.js`, jumelle de
  `protocol::status`, essayée par `tiles.test.mjs`) avec « À jour à HH:MM » ; carte « Installer sur
  l'iPhone » (étapes : raccourcis, widget, notifications, d'après `GET /api/tokens` et l'abonnement
  push) qui disparaît quand tout est fait ; pièces en cartes sur deux colonnes, une ligne par appareil.
- **Demandes à valider** : en tête de toutes les vues et de Réglages, une carte par demande d'un agent d'IA qui attend
  **votre** accord (`GET /api/agent-requests`, relue toutes les 5 s tant qu'il y en a une, 20 s sinon) :
  « Claude Code demande », la phrase fabriquée par Ostal, pourquoi une personne doit valider, les
  automatismes qui partiraient (leur vrai nombre, huit noms au plus), « Expire dans 4 min 36 s » et **Autoriser** /
  **Refuser**. Dès qu'une carte arrive, part ou est décidée, ou que les cartes bougent à l'écran sans que la personne
  ait fait défiler, **tous** les boutons sont grisés 1 s (`createGuard`) : un double toucher n'autorise jamais une autre
  demande, glissée sous le doigt. Un défilement ne grise rien. Un texte coupé finit par « … ».
  Tout est écrit avec `textContent` (la logique pure est dans `agents.js`, essayée par
  `agents.test.mjs`). Voir [Agents d'IA](agents-ia.md#les-confirmations-e3).
- **Mes agents** (retiré du téléphone par le lot 1 : la création est dans Ostal Server, sur le Mac ; ce paragraphe décrit l'ancien écran, dont la route `/api/agents` reste) : bouton en bas de l'accueil, à côté de « Mes connexions ». La feuille liste **vos**
  agents d'IA (droits, appareils permis, expiration, dernier appel depuis le démarrage du serveur) avec
  « Révoquer », et « Ajouter un agent » (nom, durée, droits, appareils permis). Le jeton s'affiche
  **une seule fois**, avec les lignes à copier pour Claude Code et Cursor (Trousseau, variable
  d'environnement, `.mcp.json` : jamais le jeton lui-même) ; il disparaît quand on ferme la feuille.
  Elle dit si l'accès des agents est éteint sur le serveur, sans pouvoir l'allumer (c'est dans Ostal
  Server › Réglages › Agents IA). Le code de cet écran a été retiré de `agents.js`. Voir
  [Agents d'IA](agents-ia.md#créer-un-agent-ostal-server).
- **La maison ne répond pas** (remplacé par le lot 1 : ligne d'alerte, squelettes, « Plus de connexion à la maison ») : bandeau « La maison ne répond pas. » (`role="alert"`) avec la piste : à la maison, Mac éteint, en veille ou hors du Wi-Fi ; par
  Tailscale (`.ts.net`, 100.64.0.0/10), Mac en veille ou Tailscale inactif et « Réessayer » ; les cartes restent à 0,55 d'opacité avec « Dernières valeurs
  connues. Lu à HH:MM. » ; la pastille de mode passe en gris. Le texte vient de `api.js`
  (`HOUSE_SILENT`, `houseHint()`), repris par l'écran de connexion.
- **Extensions** (page de Réglages depuis le lot 1) : **en lecture seule**. La liste dit l'état de chaque
  extension (Active / Inactive) ; sa page dit ce qui sort de la maison, l'état en une phrase (lieu et
  heure du dernier relevé de la météo, nombre de volets Somfy, box reliée…) et « Se règle dans Ostal
  Server, sur le Mac ». Ni interrupteur, ni recherche de lieu, ni compte, ni choix des volets : le
  serveur refuse tout réglage par l'API (`PUT /api/extensions/{id}`, recherche de lieu, liste des
  appareils Somfy, « Actualiser » : 403). Elle n'affiche ni identifiant, ni adresse, ni secret. La
  météo est la rangée « À l'extérieur » de Températures (sa courbe vient de `hourly` dans
  `GET /api/weather` : paires `[t, °C]`, une par heure sur 7 jours, triées, passées seulement, vide si
  l'extension est éteinte ou sans lieu ; `outsideSeries()` la découpe), les volets se pilotent depuis leurs tuiles et
  leur fiche. Logique pure dans `extensions.js`, essayée par `node crates/server/web/extensions.test.mjs`.
- **Confirmations** : un dialogue `[Annuler][action]` dans la page (`askConfirm`) remplace
  `confirm()` pour supprimer un événement, révoquer un jeton ou un abonnement.
- **Vocabulaire** : « Ne répond plus » dans les tuiles et les fiches (jamais « injoignable », « hors ligne » ni « en ligne »), et dans la phrase d'état, jumelle de `protocol::status`, un seul nom : « Ostal ».
- Une page refaite garde la place de la personne : focus, sélection de texte et défilement (`keepPlace`, `app.js`).
  La page Visages attend la fin du formulaire de contact avant de se refaire quand une caméra voit quelqu'un.
- Si un fichier de l'app manque au chargement, « Le chargement est long… » et un lien « Réessayer » apparaissent après 8 s
  (`#boot`, dans `index.html` et `app.css`, sans script) ; `app.js` l'enlève une fois lancé.
- Les couleurs viennent toutes de `var(--color-…)` ; aucun `style=`, aucune URL externe dans `index.html`.

[← Retour au README](../README.md) · [Protocole](protocole.md) · [Design system](design-system.md)

Ticket n° 15. Le serveur sert lui-même une app web pensée pour le mobile (iPhone, iPad, et aussi
un ordinateur) sur **`https://<serveur>:<port>/app/`**. Les fichiers sont **intégrés au binaire**
(`include_str!`, `include_bytes!`) : pas de dossier à déployer, pas d'étape de build JavaScript,
pas de framework, pas de nouvelle dépendance Rust.

## Ce qu'elle fait

- **Style** : « tableau de bord », tout est collé. Marges
  minimales, en-têtes compacts, tuiles jointives séparées par un trait de 1 px
  (`--color-line`). Les valeurs propres au web (rayon, espacements serrés, hauteurs) sont des
  variables `--web-*` en tête de `app.css` ; `design/tokens.css`, partagé avec le client de
  bureau, n'est pas touché. Thème clair ou sombre selon le système.
- **Charte v2 (décembre 2026)** : la référence est `docs/refonte-mobile/charte-v2.md`. Plus aucun arrondi, plus de
  carte : l'écran est le seul conteneur, tout est pleine largeur, séparé par des aplats et des traits de 1 px, avec
  un seul retrait de 16 px pour le texte. Les descriptions de lots ci-dessous datent de la v1 pour les formes
  (pastilles, tuiles, marges) ; les règles de contenu et de comportement restent vraies.
- **Rayons revenus (8 décembre 2026)** : à la demande d'Hamdi, les arrondis d'avant la charte v2 reviennent
  (`--web-radius` 10 pt = `--radius-card`, `--web-radius-group` 12 pt, `--web-radius-sheet` 20 pt ; pastille de mode,
  interrupteurs ronds, cases à 7 pt, segment à rail de 12 pt et cases de 9 pt, boutons de volet à 8 pt, haut des
  feuilles, dialogue à 14 pt, vignettes d'événement, pastilles de capteur, marqueurs ronds des courbes). Le reste de
  la v2 reste : densité (8 px entre deux cartes), ordre des pièces, courbe extérieure. Ce qui était une **carte** en
  v1 se décolle des bords de 16 px (`--web-inset`) et s'arrondit à 12 : sections de pièce (le bloc de température suit
  le coin de sa section), listes de Réglages, d'Événements et du choix du téléphone, ligne d'alerte, bouton principal
  et secondaire, champs (10), vignettes de caméra, liste de Températures, boutons et rangées de fin d'une feuille,
  toast, bandeaux. La barre d'onglets, l'en-tête, les graphiques et le plan (sans cadre) restent bord à bord.
- **Ordre des pièces** (Maison) : « Modifier mon ordre… » (menu Affichage, depuis le 8/12) ouvre un mode à poignées (`tiles.js` :
  `applyRoomOrder`, `moveItem`, `differsFromPlan`). L'ordre est gardé sur l'appareil (`localStorage`, clé
  `ostal.rooms`, identifiants « étage/pièce ») ; sans clé, l'ordre du plan s'applique ; « Rétablir l'ordre du plan »
  supprime la clé. L'app de bureau garde l'ordre du plan.
- **Courbe extérieure** (Températures) : avec l'extension Météo, « À l'extérieur » est la première rangée et une
  courbe en tirets, tirée de `hourly` (`GET /api/weather`). Chaque rangée a une case qui montre ou masque sa
  courbe (clé `ostal.temps`, identifiant réservé `outside`). La lecture au toucher se superpose au segment, sans
  déplacer le graphique.
- **Appareils** (refonte iPhone, lot 2) : **une tuile par pièce, une colonne**, dans l'ordre du plan (même
  règle que le client : `HomePlan::room_of`), puis « Sans pièce » et « Ponts ». Sans plan : la phrase
  « Dessinez le plan sur le Mac pour grouper par pièce. » puis « Sans pièce » seule. L'**en-tête** (48 pt) porte
  le nom et, à droite, la grappe de capteurs (`roomModel` de `tiles.js`) : « Pile faible » (contour warn), porte
  (« Fermée » / « Ouverte », avec son nom s'il y en a plusieurs), humidité, puis la **température de la pièce**
  en grand, teintée par palier (lien vers Températures) ; les autres pastilles ouvrent la fiche du capteur ; la
  grappe passe à la ligne si elle ne tient pas. Dessous, une **rangée de 44 pt** par appareil commandable
  (lampes, prises, volets, puis le reste) : **toucher la rangée ouvre la fiche, le contrôle à droite commande**
  (lampe : interrupteur Lueur ; prise : valeur en W + interrupteur ; volet : valeur + flèche 44 × 44 qui ferme
  ou ouvre ; « Ne répond plus » en warn, sans contrôle). Plus d'appui long, de chevron ni de deux colonnes. Une
  lampe allumée teinte la tuile (Lueur) ; un appareil qui ne répond plus lui donne un bord warn de 2 pt. **Couper
  une prise demande confirmation** (elle alimente parfois un frigo ; le serveur ne marque aucune prise « sensible »
  pour l'app web, donc toute prise ; allumer ne demande rien). Liaison perdue : les tuiles gardent leurs dernières
  valeurs, les contrôles sont grisés. Mise à jour en direct par le WebSocket d'événements.
  - Interrupteur et flèche de volet : mêmes routes que le client (`POST /api/devices/{id}/on-off` et `…/cover`).
  - **Fiche d'appareil** (feuille à la hauteur de son contenu, `sheetModel` + `renderSheet`) : grande valeur
    (34 pt) et « Pièce · détail » ; lampe avec son interrupteur ; volet « Ouvrir · Arrêter · Fermer » (deux
    boutons pour un volet RTS) ; prise avec valeur en W et rangée à interrupteur ; thermomètre avec courbe 24 h
    (min et max, dans la couleur du capteur sur Températures) et « Voir toutes les températures » ; appareil muet :
    « Ne répond plus », « depuis 18:02 », « depuis hier 18:02 » ou « depuis le 3 nov. 18:02 » (d'après `last_seen`), la cause probable (le Mac, en cas de panne d'ensemble) et « Vérifier maintenant »
    (`POST /api/devices/{id}/retry` ; la cause reste pendant l'essai, puis la fiche dit « Vérifié à 18:40 : ne répond
    toujours pas » ; `nextCheck` suit les états reçus, et sans résultat au bout de 30 s, « À 18:40, toujours pas de
    réponse. Le Mac continue d'essayer. »), sauf pour un appareil d'extension : la fiche renvoie à Extensions, dans
    Ostal Server. Un volet
    qui n'a jamais dit sa position : « Position inconnue », et deux boutons dans sa rangée. « Informations techniques » : repliées, sous le contenu.
  - Garde-fous : retour visuel immédiat (la tuile montre l'effet attendu et un contour pendant
    l'envoi), pas de double envoi (un nouveau tap est ignoré tant que la commande n'est pas
    acquittée et pendant 400 ms). L'attente (`createOrders` de `api.js`) cesse à l'événement attendu, au refus, ou
    quand l'appareil a répondu (`command_result`) ; sans réponse, l'app dit « Ordre non confirmé ». Chaque ordre porte
    une date limite (20 s) : bloqué en route, il n'est pas exécuté plus tard. Elle est à l'heure du serveur, lue dans
    l'état complet ; si cet état a tardé (plus de 3 s) ou si l'horloge de l'appareil a changé, l'app redemande l'heure
    (`GET /api/version`) juste avant l'ordre.
  - (Avant le lot 1) Tout en bas : **Notifications** (alertes sur l'iPhone ou l'iPad même app fermée, catégories,
    appareils abonnés ; voir [Notifications](notifications.md)), **Widgets et raccourcis** (voir
    plus bas) et « Se déconnecter ».
- **Températures** (lot 3, `temps.js`, `charts.js`) : un segment **1 h · 24 h · 7 j** (36 pt visibles, zone de
  toucher 44 pt ; défaut 24 h), un **graphique** de 300 pt (SVG dessiné à la main : zone de tracé à
  44 px du bord, axe vertical en **nombres seuls** de 2 en 2 degrés, repères horaires ronds, point final plein),
  puis une **liste par pièce** dans l'ordre du plan : pastille de la couleur de la courbe, nom, température
  actuelle en pastille teintée par palier (`--temp-*` à 28 %), ligne « min … · max … · humidité ». **Toucher une
  rangée masque ou affiche sa courbe** (`aria-pressed`, pastille creuse et texte grisé quand elle est masquée).
  Une pièce qui a plusieurs thermomètres a une ligne par thermomètre, « Pièce · Nom » ; un thermomètre qui ne
  répond plus montre « Ne répond plus » en orange à la place de la valeur. Le **curseur** (toucher, glisser,
  flèches du clavier) pose l'heure et « Salon 21,4 °C · Chambre 19,3 °C » sur le haut du graphique, sans rien
  déplacer. Une rangée **« À l'extérieur »** ouvre la liste seulement quand l'extension Météo fournit déjà une
  température (`extensions.outsideRow`) ; sinon rien. Aucun thermomètre : « Aucun thermomètre / Ajoutez-en
  sur le Mac. », ni segment ni graphique. Le choix des courbes et de la durée est gardé dans le `localStorage`
  (clé `ostal.temps`, avec `try/catch`). Mêmes règles de courbe que le client de bureau (`temperatures.rs`) :
  lecture `GET /api/devices/{id}/history?…&metrics=temperature&limit=20000&buckets=N` (N entre
  400 et 1600 selon la largeur), une ligne à un point par tranche d'environ 3 px, courbe coupée sur les vrais
  trous (au moins 20 min, 2,5 fois l'intervalle de rapport de l'appareil, 3 tranches), virgule décimale.
  Relecture chaque minute (toutes les 10 min sur 7 j). Essais : `temps.test.mjs`, `charts.test.mjs`.
- **Caméras** (lot 3) : une **vignette 16:9 pleine largeur par caméra** (flux `sub`) décodée avec WebCodecs
  (`VideoDecoder`, H.264 AVCC) et dessinée dans un canvas. Au **pied** : le nom et l'état en un mot, **En direct**
  (vert), **Surveillance**, **Arrêtée** (gris) ou **Ne répond plus** (orange, avec un trait orange de 2 px autour
  de la vignette) ; rien au centre, sauf « Connexion… » ou « Reconnexion… » le temps qu'il faut, et le pied dit
  alors la même chose (« En direct » seulement une fois la première image à l'écran). Une caméra qui
  ne répond plus ajoute une ligne d'alerte « Garage ne répond plus · Voir › » sous le titre ; « Voir › » ou un toucher
  sur la vignette ouvre sa fiche (`cameraTrouble` : depuis quand si le serveur le sait, la cause d'après `problem`,
  « Le Mac la revérifie tout seul »). Pas de « Vérifier maintenant » : aucune route ne le permet. Une vidéo que ce
  navigateur ne sait pas lire, une seule ligne « Vidéo non prise en charge · iOS 17 requis » (les vignettes ne la
  répètent pas). L'icône **Événements** est dans la rangée de titre. **Un toucher sur la vignette (un vrai
  bouton, nommé « Garage, En direct : ouvrir en grand ») la passe en plein écran** : l'API Fullscreen sur la
  vignette, flux **principal** (`kind=main`), pied en bas, « ‹ Caméras » en haut à gauche ; en sortant, retour
  au flux réduit (`sub`). Échap et le bouton retour du navigateur quittent. Sur iPhone,
  Safari n'offre pas l'API Fullscreen pour un élément qui n'est pas une vidéo : **repli en plein
  écran CSS** (la vignette devient fixe et couvre tout l'écran, avec une entrée d'historique pour
  que le bouton retour la ferme). Limites gardées : 4 vignettes au plus, seulement celles à
  l'écran, tout s'arrête quand la page est cachée (le plein écran est quitté). **Non vérifié avec une vraie
  caméra** : seuls le chemin de connexion, le repli CSS et le retour au flux réduit ont été vus (les caméras
  de démo n'ont pas de flux) ; l'API Fullscreen native n'a pas pu être essayée en navigateur sans écran. Les
  textes d'état sont dans `cameras.js` (`cameraFoot`, `thumbState`, `cameraAlert`), essayés par
  `cameras.test.mjs`.
  **Événements** (ticket n° 18) : une page de l'onglet Caméras, « ‹ Caméras » puis le grand titre « Événements »
  (sans pastille de mode) ; des rangées de 72 pt (capture de 64 × 36, « Personne · Garage », « aujourd'hui 14:05 »,
  et le niveau avec son icône et son mot **seulement s'il est suspect ou critique**), 20 affichées puis « Afficher
  plus » ; une rangée ouvre la **feuille de l'événement** (capture, clip, « Supprimer l'événement », confirmé).
  La liste se complète en direct par les événements `detection` du WebSocket.
  **Image fixe** (ticket n° 12) : une vignette à l'écran qui ne lit pas de flux (caméra sans flux
  réduit, ou au-delà des 4 flux) montre `GET /api/cameras/{id}/snapshot`, rafraîchie toutes les 20 s
  (rien tant que l'onglet est caché). `fetch` avec `Authorization`, `Blob`, `createImageBitmap`,
  dessin dans le canvas : **aucune URL `blob:` n'est chargée, la CSP ne change pas**.
  **Coût côté caméra** : chaque rafraîchissement (toutes les 20 s environ par vignette concernée, au
  plus une capture à la fois par caméra, cache de 15 s partagé) ouvre une **courte session RTSP**
  du serveur vers la caméra : connexion, attente d'une image clé, fermeture après 5 s. Une caméra
  qui a un flux réduit mais dont la vignette dépasse les 4 flux en subit autant. Elle est évitée si la
  caméra est déjà regardée (la capture se joint au flux ouvert) ou testée.
- **Plan** (lecture seule, lot 3 ; depuis le 8/12, la vue « Plan » de Maison) : `plan.js`. Le plan et les pièces arrivent déjà aux clients : dans le
  `snapshot` du WebSocket (`plan`) puis `plan_changed` (voir [protocole](protocole.md)), donc **aucune
  route de plus**. Le plan est **sans cadre** sous le titre (il prend toute la hauteur libre, rotation et iPad
  compris ; ni boîte autour, ni boîte dans la boîte) ; sur téléphone il s'ajuste à la largeur avec une **marge de
  26 px** (`PAD` = rayon de pastille + 8), pour qu'un volet ou une fenêtre posés sur un mur du bord restent entiers ; les pièces sont des rectangles SVG construits par le DOM (`createElementNS`, `textContent` :
  aucune donnée de la maison dans `innerHTML`, seuls les pictogrammes fixes y passent), **teintées par palier**
  de la température moyenne de la pièce (5 paliers) ; son nom (gras) est suivi de cette température. Chaque
  appareil placé est une **pastille ronde de 36 pt** (cible invisible de 48) avec **le nom seul dessous** ; une valeur
  ne s'ajoute que pour un état anormal (« Pile faible », « Ne répond plus », ouverture ouverte). Les pastilles gardent
  leur taille d'écran : à l'ajustement, celles qui se toucheraient **s'écartent** (`spreadPoints`, au plus 54 px de leur
  place, un objet décoratif d'abord, effacé s'il gêne encore) et restent dans le cadre ; en zoomant, chacune revient à
  sa vraie place. Le nom d'une pièce prend le coin le moins encombré et les pastilles s'en écartent ; le nom d'un
  appareil est ramené dans le cadre (au-dessus de la pastille s'il sortait en bas) et s'efface s'il en toucherait un
  autre. Un nom est d'abord coupé à 14 caractères, puis s'allonge là où il reste de la place (`longerNames`), sans
  chasser un autre nom ni passer sous une pastille voisine. Plus de ligne météo, de légende
  ni de boutons de zoom. Le **segment d'étages n'existe qu'à partir de deux étages**, en haut, en retrait de 16 px ;
  le premier étage garni d'abord. **Toucher une pastille ouvre la même fiche** que l'onglet Maison ; la caméra mène à l'onglet
  Caméras ; le plan ne commande rien. Le pictogramme choisi sur le plan (`symbol`) et le réglage porte ou fenêtre
  (`opening`) sont respectés ; une caméra montre son champ (cône ou rectangle).
  - **Gestes** (pointer events, `touch-action: none` sur le SVG) : un doigt déplace, deux doigts pincent (le
    point sous le milieu des doigts reste sous eux), **deux touchers rapprochés sur le fond recentrent**, un
    tap sans déplacement (moins de 8 px) ouvre l'appareil. Molette ou pavé tactile : zoom au curseur ; au clavier,
    `+`, `-`, `0` et les flèches quand le plan a le focus. L'échelle va de 0,6 à 14 fois l'ajustement et un bout du
    plan reste toujours à l'écran ; les pastilles et les textes gardent leur taille d'écran.
  - **Plan vide** (aucune pièce ni objet) : « Aucun plan / Dessinez-le sur le Mac. ».
  - **Essais** : `node crates/server/web/plan.test.mjs` (géométrie : ajustement et marge, pincement, bornes,
    écartement des pastilles, état anormal), des tests du serveur (fichier servi avec la CSP stricte, service worker,
    onglet) et les captures vérifiées `Plan-ajuste`, `Plan-etages`, `Plan-etage-haut` d'`ecrans-verif.mjs` (scénario
    `etages` : aucune pastille ni nom hors du cadre ou l'un sur l'autre, segment en retrait au texte entier).
- **Mode de la maison** (ticket n° 8) : `mode.js` (libellés, caméra arrêtée ou non, sans dépendance). La
  pastille de mode de la rangée de titre suit le `mode` du snapshot et l'événement `mode_changed` ;
  un tap ouvre une feuille de quatre choix (`PUT /api/mode` avec le jeton de session de la page, la
  pastille ne change qu'à la confirmation du serveur). Une caméra arrêtée dans le mode actuel n'ouvre ni
  flux ni image fixe (« Arrêtée en mode Nuit »). Essai : `node crates/server/web/mode.test.mjs`. Le
  cache du service worker passe en `v4`.
- Barre d'onglets en bas (style iOS), `safe-area-inset` respecté, thème clair ou sombre selon le
  système. Installable (manifeste + service worker qui garde la coquille ; **jamais** `/api/`).
  La page et ses fichiers viennent **toujours de la copie locale**, faite en entier à l'installation du service worker et
  jamais modifiée : l'app s'ouvre sans attendre le réseau, et une page ne mélange jamais deux versions. Le serveur pose
  dans `sw.js` l'empreinte de tous les fichiers (`service_worker`, `net/webapp.rs`) : un fichier changé, et le navigateur
  prépare une autre copie à côté. Elle sert dès qu'elle est entière et que la page est chargée : l'app, si elle vient de
  s'ouvrir et que personne n'y a touché, se recharge alors une fois ; sinon, la nouvelle version vient à la prochaine
  ouverture (sur ordinateur, tant que deux onglets d'Ostal restent ouverts, elle
  attend qu'un seul reste). Un appareil plein ou toujours sur un réseau très lent garde l'ancienne version. Essai : `node --test crates/server/web/sw.test.mjs`.
- Hors périmètre : la **modification** du plan (elle reste dans l'application de bureau) et les automatismes.

## Widgets et raccourcis

Feuille ouverte par « Widgets et raccourcis », en bas de l'onglet Appareils. Elle installe, sur
l'iPhone de **la personne connectée**, ses quatre **raccourcis** (« Je pars », « Je rentre », « Mode
nuit », « Mode vacances ») et son **widget Scriptable** (état de la maison sur l'écran d'accueil)
**sans rien taper** : ni adresse, ni jeton, ni mot de passe. Le serveur prépare chaque fichier avec son
adresse publique et un **jeton à part, au nom de la personne et de ce téléphone** (voir
[Modes](modes.md#les-jetons-de-liphone)). Chacun ne voit et ne révoque que les siens.

1. **Installer mes raccourcis** : `POST /api/tokens/mode/shortcuts` crée le **jeton de mode** de ce
   téléphone (celui du même téléphone est remplacé : la page demande confirmation s'il en existe un ;
   ceux des autres téléphones et des autres personnes ne bougent pas), l'écrit avec l'adresse dans les
   quatre raccourcis, les signe sur le Mac (`/usr/bin/shortcuts sign --mode anyone`), puis affiche les
   boutons à toucher. « Je pars » et « Je rentre » disent où la personne est (et, en attendant la présence
   automatique, passent la maison en Absent et en Présent comme les raccourcis d'avant) ; Nuit et
   Vacances changent le mode de toute la maison, à la main. « Mode absent » et « Mode présent »,
   installés avant, marchent encore. Plus aucune question à l'import.
2. **Installer le widget** : `POST /api/tokens/read/widget` crée le **jeton de lecture** de ce téléphone
   et rend le script `ostal.js` avec `SERVEUR` et `TOKEN` déjà remplis ; la page le copie
   (`ClipboardItem` confié au presse-papiers pendant le geste, comme l'exige Safari ; repli : le texte
   dans une zone sélectionnée). On le colle une fois dans Scriptable.
3. **Révoquer** : un bouton par jeton (`DELETE /api/tokens/{id}` ; un seul jeton : « Révoquer mes
   raccourcis » ou « Révoquer le widget », plusieurs : une ligne par téléphone), avec la date de création
   de chacun (`GET /api/tokens` : mes jetons avec leur libellé, jamais le jeton lui-même).
   `DELETE /api/tokens/mode` et `/read` révoquent tous mes jetons de ce type.

Le **libellé** d'un jeton est le nom de la connexion qui le demande (« iPhone de Hamdi »), ou celui que
la page envoie (`label`, facultatif). **Sur Android**, il n'y a ni Raccourcis ni Scriptable : une note
(« Pas de raccourcis : la présence par le Wi-Fi suffit. ») remplace les deux sections.

Toutes ces routes exigent une **session** : ni le jeton de mode ni le jeton de lecture ne les ouvrent.
**Une préparation à la fois** : une autre demande pendant ce temps (autre onglet, autre personne, fenêtre
du serveur) répond aussitôt `409 busy` (« préparation déjà en cours »), sans faire la queue. Si la requête
est abandonnée pendant la signature (page fermée, délai de 120 s), le nouveau jeton **n'est pas
enregistré** : personne n'aurait reçu les fichiers.

**L'adresse.** La page envoie `location.origin` ; le serveur n'accepte que `https://<nom>.ts.net`, sans
port (400 sinon, avec « Ouvre l'app par son adresse en .ts.net »). L'adresse directe en `:8443` a un
certificat auto-signé que Raccourcis et Scriptable refusent : elle n'est jamais écrite dans un fichier.
Elle doit aussi être **celle de ce Mac** : l'en-tête `Origin` du navigateur doit être le même, et si
`Host` (ou `X-Forwarded-Host`) est un nom en .ts.net, ce doit être ce nom-là. `tailscale serve`
transmet le `Host` d'origine (le contrôle `Origin`/`Host` des WebSocket passe derrière lui, ce qui le
montre) ; un relais qui le réécrirait (`localhost:8443`) laisse l'adresse validée telle quelle. Non
essayé derrière un vrai `tailscale serve` par les tests.

**Les liens des raccourcis.** Un lien de Safari ne peut pas poser d'en-tête `Authorization`, et les
raccourcis portent le jeton de mode. Ils sont donc servis par une adresse **imprévisible** :

| Route | Type | Content-Disposition |
|---|---|---|
| `/app/raccourcis/perso/<128 bits>/Je%20pars.shortcut` | `application/octet-stream` | `attachment; filename="Je pars.shortcut"` |
| `/app/raccourcis/perso/<128 bits>/Je%20rentre.shortcut` | `application/octet-stream` | `attachment; filename="Je rentre.shortcut"` |
| `…/Mode%20nuit.shortcut`, `…/Mode%20vacances.shortcut` | idem | idem |

- Gardés **en mémoire seulement** (dans le `Hub`), au nom de la personne qui les a demandés, valables
  **5 minutes**, remplacés par sa préparation suivante (jamais ceux des autres) et oubliés quand son
  jeton de mode change ou est révoqué, depuis l'app web comme depuis la fenêtre du serveur. Tout cela se fait sous le même verrou que le changement de jeton :
  un lien ne porte jamais un jeton révoqué ; `Cache-Control: no-store`, et le service worker
  n'intercepte rien sous `/app/raccourcis/`. Un autre nom sous le même identifiant : 404.
- **Pas à usage unique**, à dessein : l'app installée sur l'écran d'accueil peut confier le
  téléchargement à Safari, qui redemande le fichier ; un lien mort obligerait à tout recommencer (et
  à changer encore de jeton). Le jeton ne sert qu'à changer le mode, et le lien expire vite.
- `HEAD` répond sans corps.

**Noms sans accent.** Le nom d'un raccourci importé vient du nom du fichier, qu'iOS enregistre en
Unicode **décomposé** (« e » suivi de l'accent) ; un lien `shortcuts://run-shortcut?name=…` écrit avec
un « é » composé ne le retrouve pas (Raccourcis répondait qu'il ne trouvait pas « Mode présent »). Les
noms sont donc en ASCII, les mêmes dans le serveur (`shortcuts.rs`), la page (`widgets.js`) et le
widget (`ostal.js`) ; un test le vérifie.

**La signature.** Elle tourne sur le Mac du serveur, dans un dossier temporaire privé (0700, supprimé
quoi qu'il arrive : le plist d'entrée porte le jeton ; ceux de plus de 10 minutes restés d'un arrêt
brutal sont supprimés au démarrage), 25 s au plus par raccourci. Elle demande une
session ouverte et un compte iCloud connecté ; sinon : 503 avec un message clair, et **rien ne
change** (le nouveau jeton n'est enregistré qu'une fois les deux signatures réussies). Les raccourcis
sont fabriqués en Rust (plist XML, portage de `mode_shortcut` de `build_shortcuts.py`) : `PUT
<adresse>/api/presence` (« Je pars » : `away`, « Je rentre » : `home`) ou `PUT <adresse>/api/mode`
(Nuit, Vacances), `Authorization: Bearer <jeton de mode>`, corps JSON ; notification de réussite
seulement si la réponse a la clé attendue (`state` ou `mode`), sinon la réponse du serveur. Essai à la main de la vraie
signature (valeurs factices) : `cargo test -p ostal-server --lib -- --ignored
real_apple_signature`. Les autres essais remplacent la signature par le plist tel quel
(`OSTAL_TEST_UNSIGNED_SHORTCUTS=1` pour le binaire) : ils ne dépendent ni d'iCloud ni d'Apple.

**Le widget.** `ostal.js` n'a plus de connexion par mot de passe ni de jeton de session dans le
trousseau : il lit `GET /api/state` avec le jeton de lecture écrit dedans, et n'en reçoit que les appareils et le mode.
Un 401 affiche « Jeton révoqué : recopie le widget depuis l'app web ». Ses boutons ouvrent les
raccourcis par leur nom (`shortcuts://run-shortcut?name=Mode%20present`). L'en-tête est posé d'un
bloc (`req.headers = headers`) : Scriptable ignore une clé ajoutée après coup.

- **Non vérifié sur un vrai iPhone** : l'import des raccourcis personnalisés, le téléchargement depuis
  l'app installée sur l'écran d'accueil (la page invite à ouvrir Safari si rien ne se passe), la copie
  du script après la réponse du serveur, et le lancement par nom sans accent depuis le widget.
- Logique sans navigateur : `widgets.js` (essai : `node --test crates/server/web/widgets.test.mjs`).

## Fichiers

Sources : `crates/server/web/` (`index.html`, `app.css`, `app.js` et ses modules `api.js`,
`tiles.js`, `icons.js`, `charts.js`, `temps.js`, `cameras.js`, `plan.js`, `affichage.js`, `mode.js`, `push.js`, `widgets.js`, `sw.js`, `manifest.webmanifest`, icônes PNG
192 et 512, et `raccourcis/ostal.js`, le modèle du script du widget, rempli par le serveur). Les **tokens** ne sont pas recopiés : `design/tokens.css` est intégré tel quel
(`/app/tokens.css`), et un test vérifie que le fichier servi est celui du dépôt.

## Sécurité

- `/app/` se sert **sans jeton** : c'est la coquille, sans aucune donnée de la maison. Tout le
  reste passe par l'API, qui exige le jeton comme avant.
- En-têtes de la coquille : `Content-Security-Policy` stricte (`default-src 'self'`, aucun script
  ni style en ligne, `frame-ancestors 'none'`), `X-Content-Type-Options: nosniff`,
  `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, Les réponses de `/api/` portent `default-src 'none'; frame-ancestors 'none'`. `Cross-Origin-Resource-Policy:
  same-origin`, `Cache-Control: no-store`. **Pas de CORS** : l'app est de la même origine que l'API.
- **Connexion** : mêmes identifiants et même route que le client de bureau (`POST /api/login`,
  mêmes limites d'essais, argon2). Le **mot de passe n'est jamais gardé**. Le **jeton** (révocable,
  expire côté serveur) est gardé dans le `localStorage` de l'origine de l'app, l'équivalent de
  `connexion.json` du client ; la CSP sans script en ligne en réduit l'exposition. « Se
  déconnecter » appelle `POST /api/logout` (jeton révoqué, notifications de l'appareil arrêtées) puis
  l'efface ; si le serveur n'a pas pu l'enregistrer, l'app désabonne elle-même le navigateur.
- **WebSocket d'un navigateur** : un `WebSocket` ne peut pas poser d'en-tête `Authorization`, et le
  jeton ne va jamais dans l'URL. L'app propose donc
  `Sec-WebSocket-Protocol: ostal.v1, bearer.<jeton>`. Le serveur ne lit cette entrée que sur
  `GET /api/ws` et `GET /api/cameras/{id}/stream` avec un vrai upgrade (`Connection: upgrade`, `Sec-WebSocket-Key`, version 13), jamais ailleurs ; un `Origin` qui ne correspond pas à `Host` est refusé (403), vérifie le jeton comme
  d'habitude, et **répond toujours `ostal.v1`** (jamais l'entrée qui porte le jeton). Le
  client natif, qui envoie `Authorization`, n'est pas touché ; `PROTOCOL_VERSION` reste **2**. Même
  mécanisme pour `GET /api/cameras/{id}/stream`.
- **Certificat** : le client de bureau épingle l'empreinte SHA-256 du certificat auto-signé. Un
  navigateur ne peut pas épingler : il applique sa propre confiance. Avec le certificat
  auto-signé, Safari refuse (ou fait cliquer une exception, sans PWA installable ni WebSocket
  fiable). Pour l'iPhone, il faut un **certificat reconnu** : celui de Tailscale (`*.ts.net`),
  ticket n° 14. Les essais en local utilisent Chrome avec `--ignore-certificate-errors` vers
  `127.0.0.1` seulement.

## Accès à distance depuis l'app serveur (Tailscale)

Le bouton **« Activer l'accès à distance »** de la fenêtre de Ostal Server (onglet
Connexion, « Depuis l'iPhone, même hors de la maison ») publie le serveur sur le tailnet, sans
Terminal. Le menu n'en montre plus que l'état (« Accès à distance : activé »). **Activer** lance `tailscale serve --bg https+insecure://localhost:<port>`
(le port est celui du serveur), **désactiver** lance `tailscale serve --https=443 off`. Seule la
publication privée au tailnet existe : la publication sur tout Internet (`funnel`) n'est jamais
lancée, et un test le garantit. L'état est porté par Tailscale (`serve --bg` est persistant) :
l'app ne range rien.

- **Binaire** : `/Applications/Tailscale.app/Contents/MacOS/Tailscale`, puis
  `/opt/homebrew/bin/tailscale`, `/usr/local/bin/tailscale`, puis le `PATH` (chemins absolus
  seulement). Lancé directement, arguments fixes, jamais à travers un shell.
- **État** : relu à l'ouverture et à la fermeture du menu, à l'ouverture de l'onglet Connexion et
  au bouton « C'est fait, vérifier », dans un fil à part (3 s au plus) :
  `tailscale status --json` (`BackendState`, `Self.DNSName`) puis `tailscale serve status --json`.
  Le menu n'est jamais bloqué.
- **Étapes** : la fenêtre dit où on en est. Tailscale non installé ou déconnecté : étape 1 à faire.
  Autorisation manquante (réponse « Serve is not enabled ») : un bouton ouvre le lien fourni par
  Tailscale. Un autre `serve` sur le 443 : c'est dit, il n'est jamais écrasé ni retiré.
- **Funnel** : si `AllowFunnel` est vrai sur le 443, la fenêtre et le menu le signalent (« ce Mac
  est ouvert à tout Internet par Tailscale ») et l'app n'active ni ne coupe rien. Une session `Foreground`
  ou un `Services` sur le 443 compte comme « port déjà utilisé ». `null` ou une sortie vide valent
  « rien de configuré ».
- **Lancement** : `TAILSCALE_BE_CLI=true` (le binaire de l'app devine sinon entre interface et
  ligne de commande), son propre groupe de processus (un délai dépassé tue tout le groupe) ;
  `status --json --peers=false`. Le lien d'autorisation est la première adresse `https` dont
  l'hôte est exactement `login.tailscale.com` dans la sortie d'un `serve --bg` en échec ; l'app
  n'ouvre jamais d'autre hôte que celui-là ou un nom `.ts.net`. La fixture de cette sortie est
  plausible, reconstituée, non capturée.
- **Actif** : la case est cochée et deux éléments apparaissent, « Ouvrir https://<nom>.ts.net/app/ »
  et « Copier l'adresse ».
- **Essais** : `OSTAL_TAILSCALE_BIN=/chemin/absolu/faux-tailscale` remplace tout le reste
  (aucune recherche ailleurs) ; elle n'est lue qu'en `--demo` ou dans un build de développement. En `--demo`, sans cette variable, Tailscale est vu comme absent :
  le menu d'un essai ne lance jamais le vrai `tailscale`. Les tests unitaires s'appuient sur des
  fixtures JSON (`crates/server-app/tests/fixtures/tailscale/`) et ne lancent jamais le vrai binaire.

## Essayer

`ostal-server --demo --listen 127.0.0.1:18443 --data-dir <dossier jetable>`, puis ouvrir
`https://127.0.0.1:18443/app/` ; le mot de passe du compte `demo` est affiché une fois au premier
lancement. `OSTAL_DEMO_HOUSE=1` donne une maison plus riche.
