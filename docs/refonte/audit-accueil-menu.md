# Audit UX : Vue d'ensemble, menu de la barre de menus, serveur à l'arrêt

Zone : onglet « Vue d'ensemble » d'Ostal Server, menu de l'icône (NSMenu natif) et icône, état
« serveur à l'arrêt » (vue d'ensemble, onglets dépendants, menu). Sources : captures 01 à 04, 28,
29, 40 à 43 (beta.4, mode démo, 1280 × 1400 = 640 × 700 Retina) ; code `overview.rs`, `menu.rs`,
`status.rs`, `icon.rs`, `ui.rs`, `ui/pages.rs` (`overview_page`, `overview_running`,
`blocked_card`, `needs_server`, `demo_banner`), `ui/widgets.rs` (`headline`, `status_line`,
`state_icon`, `mode_button`), `protocol::status`, `startup.rs` (`Blocker`) ; `docs/ux-serveur.md`.

Grilles : Nielsen (N1 à N10), HIG macOS, hiérarchie et densité, mise en page à 640 px, cohérence
des composants, rédaction, accessibilité, chemin des tâches clés.

Gravité : **bloquant** (empêche de comprendre ou d'agir, ou induit en erreur), **gênant**
(ralentit, fait hésiter, contredit un principe du produit), **mineur** (finition).

Rappel des contrastes mesurés (tokens sombres) : `text_secondary` #9aacb5 sur `surface` = 7,1:1,
`warn` sur `surface` = 6,6:1, `ok` = 7,2:1. Les gris de la fenêtre ne sont donc **pas** un problème
de contraste : le problème est la taille (11 px, `small()`) et la quantité. En revanche
`surface` sur `bg` = 1,11:1 et `line` sur `surface` = 1,45:1 : les cartes se distinguent à peine
du fond (le trait fin porte seul la structure, sous le seuil de 3:1 des éléments non textuels).

---

## 1. Vue d'ensemble, serveur en marche (captures 01, 02, 03, 04)

Ce qu'on voit : bandeau Démonstration (carte), titre d'état avec icône, carte « État » (Appareils,
Caméras, Accès à distance, Présence, chacun avec un bouton), carte « Mode de la maison » (quatre
boutons et une phrase), carte repliable « Que voulez-vous faire ? » (six tâches). Le tout défile
dans un corps de 630 px.

### Bloquant

- **B1. Quatre boutons de même poids dans « État » : l'action qui compte ne ressort pas.**
  Capture 01 : « Voir », « Voir la caméra injoignable… », « Configurer », « Relier la box… » ont
  tous le même style secondaire. La seule chose à faire (la caméra Garage) a le même poids que
  « Configurer » un accès à distance facultatif. Cause : `overview_running` donne un bouton à
  chaque ligne, y compris les lignes OK et Info (« Voir », « Configurer ») ; aucun
  `primary_button`. Contredit le principe 2 de `docs/ux-serveur.md` (« une seule action quand
  quelque chose ne va pas ») et N8 (minimalisme). Piste : un seul bouton principal, celui de
  `Overview::fix`, sous le titre d'état ; les lignes deviennent des rangées cliquables (chevron)
  sans bouton.

- **B2. Le titre d'état ne dit pas quoi regarder.** Captures 01 et 04 : « Une chose à
  regarder » / « Deux choses à regarder », puis une phrase générique « Le serveur tourne, mais
  quelque chose demande un coup d'œil. ». Ce qui ne va pas est écrit plus bas, en orange, au
  milieu d'une ligne qui mélange trois faits. Le menu, lui, donne la phrase précise (« La caméra
  « Garage » est injoignable. », `Overview::detail`) : la fenêtre en sait moins que le menu.
  Cause : `overview_page` remplace `o.detail` par une phrase fixe. Piste : sous le titre, la
  phrase `o.detail` (et « et 1 autre chose » s'il y en a plus) et le bouton de `o.fix`.

- **B3. L'icône « à regarder » est un panneau d'interdiction.** Captures 01, 02, 04 : cercle barré
  orange devant le titre et devant chaque ligne en alerte. Ce pictogramme signifie « interdit /
  bloqué », pas « à vérifier » ; à côté, la croix rouge de l'arrêt (40) est presque le même
  dessin. Cause : `widgets::state_icon`, `Level::Warn` = cercle + diagonale. Piste : triangle ou
  cercle avec point d'exclamation pour Warn (comme l'icône de barre de menus, qui elle utilise une
  pastille), croix réservée à l'arrêt.

### Gênant

- **G1. La ligne Caméras mélange trois gravités dans une seule couleur d'alerte.** Capture 01 :
  « 2 sur 3 en service · la caméra « Garage » est injoignable · détection indisponible », tout en
  orange gras, sur deux lignes. « 2 sur 3 en service » est un comptage, « détection indisponible »
  n'est pas compté comme problème (`cameras_check` ne monte pas le niveau), mais tout prend la
  couleur Warn. Cause : un seul `Check.text` concaténé par « · », coloré par le niveau maximal.
  Piste : un fait par ligne (statut principal en couleur, compléments en texte secondaire).

- **G2. « Détection indisponible » s'affiche aussi quand « la maison va bien », sans explication
  ni action.** Code : `cameras_check` ajoute « · détection indisponible » quel que soit l'état ; le
  test `a_healthy_server_shows_its_summary…` le confirme dans le menu. L'utilisateur lit un
  défaut sous un titre « La maison va bien. » (N2, N9). Piste : ne le dire que si une caméra
  demande la détection, et dire pourquoi (« le modèle de détection n'est pas installé »…) avec un
  lien vers Caméras.

- **G3. Boutons en zigzag.** Capture 01 : « Voir » et « Configurer » alignés à droite, « Voir la
  caméra injoignable… » et « Relier la box… » sous le texte, à gauche. Cause : `status_line` place
  à droite les libellés de 12 caractères au plus, les autres dessous. L'œil ne trouve pas les
  actions au même endroit (cohérence, HIG alignement). Piste : supprimer ces boutons (voir B1) ou
  une colonne d'action unique à droite, avec chevron.

- **G4. Le bandeau Démonstration mange un quart de l'écran, sur chaque onglet.** Captures 01, 41,
  42 : une carte de 160 px (après défilement, jusqu'à 200 px avec l'adresse) avant tout contenu,
  répétée sur Appareils et Réglages. Résultat : la carte « Mode de la maison » est coupée au bas
  de 01 (la phrase d'effet est tronquée à moitié), et la vue « tout va bien » ne tient plus sans
  défilement. Il affiche aussi en clair un mot de passe (de démonstration, valable une session),
  à l'encontre du principe 6 tel qu'il est écrit. Cause : `demo_banner` en `section` en tête de
  `content`. Piste : une bande fine de 28 px au-dessus des onglets (« Démonstration · Quitter ») ;
  l'adresse et le mot de passe derrière « Se connecter à la démo… » avec un bouton Copier.

- **G5. Pas de signe qu'il y a de la suite plus bas.** Capture 01 : aucune barre de défilement
  visible, la carte Mode est coupée net au bord, « Que voulez-vous faire ? » est hors champ. La
  barre n'apparaît qu'au défilement (02, 03), et elle chevauche alors le bord droit des cartes
  (x ≈ 1238 sur 1280). Cause : `ScrollArea` egui à barre flottante dans un corps de 600 px sans
  gouttière. Piste : faire tenir la vue d'ensemble sans défilement (B1, G4, G1 libèrent
  ~250 px) ; sinon barre toujours visible et gouttière de 8 px.

- **G6. « Que voulez-vous faire ? » mène au bon onglet, pas au bon endroit.** Capture 03 :
  « Connecter un ordinateur de la maison » et « Utiliser l'iPhone même hors de la maison » ouvrent
  tous deux Connexion sans déplier la carte concernée (Connexion a quatre cartes repliables, une
  ouverte à la fois) ; « Comprendre une panne » ouvre Réglages en haut, alors que Dépannage est la
  dernière carte (capture 42, il faut défiler sous Comptes, Présence, Agents IA, Relais de
  confiance, Démarrage, Sauvegarde) ; « Ajouter un appareil » arrive sur Appareils avec l'ajout
  replié. Cause : `overview_running` ne fait que `open_tab(tab)`. Chemin réel : 3 à 5 gestes au
  lieu de 1 (N7). Piste : liens profonds (onglet + carte ouverte + défilement jusqu'à elle).

- **G7. « Mode de la maison » : l'état sélectionné change de sens selon le mode.** Code
  `mode_button` : Présent sélectionné = aplat jaune `lueur` ; Absent, Nuit, Vacances sélectionnés
  = bleu `accent_soft` avec trait. Un même composant a deux états « choisi ». Le jaune plein, seul
  aplat vif de la page, se lit comme un bouton d'action principal (capture 01). Les quatre boutons
  de 132 px laissent 12 px à droite contre 0 à gauche (capture 01 : « Vacances » finit à 1182
  pour une carte qui finit à 1238). Le mode peut aussi changer tout seul (présence par la box) :
  rien ne dit s'il est manuel ou automatique. Piste : contrôle segmenté natif d'aspect (un seul
  style de sélection), pleine largeur ; sous-titre « choisi par vous à 18:02 » ou « automatique
  (présence) ».

- **G8. Le titre « État » et la phrase d'état se répètent.** Le titre d'état est hors carte, la
  carte suivante s'appelle « État » : deux blocs pour une seule information (hiérarchie). Piste :
  fusionner : titre d'état puis ses lignes dans la même carte, sans titre « État ».

- **G9. Les extensions récentes n'existent pas ici.** Depuis les captures, main a ajouté les
  extensions Météo (Open-Meteo) et Somfy (cloud Overkiz), réglées depuis l'app web ; ni
  `overview.rs` ni le menu ne les lisent. Une connexion Somfy expirée ou une box qui ne répond
  plus (Bbox, elle, est lue) n'ont pas le même traitement : l'une se voit, l'autre pas. La ligne
  « Présence » parle encore de « la box », alors que la Bbox est désormais une extension parmi
  d'autres. Piste : une ligne « Extensions » (N actives, la première en erreur nommée) avec lien
  vers l'endroit où elles se règlent.

- **G10. Phrase d'aide fautive sous un appareil injoignable.** Capture 04 : « Vérifiez son
  alimentation : elle revient toute seule dès qu'elle répond. » « Elle » renvoie à
  l'alimentation, pas à l'appareil. Cause : `protocol::status::unreachable_advice` (cas 1). Piste :
  « Vérifiez qu'il est alimenté : il revient tout seul dès qu'il répond. »

- **G11. « injoignable depuis 00:51 » est ambigu.** Capture 04 : heure ou durée ? À 00:51 on lit
  « 51 minutes ». Cause : `devices_check`, `clock(last_seen)`. Piste : « depuis 0 h 51 » ou
  « depuis 12 minutes » (durée relative, plus parlante).

### Mineur

- **M1. Nom d'appareil long dans la phrase d'état.** Capture 04 : « Chambre — capteur endormi
  (démo) » coupe la phrase sur deux lignes ; pièce et nom collés par un tiret cadratin.
  Piste : nom seul, pièce en texte secondaire.
- **M2. Ponctuation incohérente du titre.** « La maison va bien. » a un point, « Une chose à
  regarder » non (`protocol::status::headline`). Piste : pas de point dans les titres.
- **M3. Lignes Info en gris avec un anneau vide.** Captures 01 à 04 : « pas configuré », « la box
  n'est pas reliée (facultatif) » : l'anneau vide ressemble à un bouton radio. Piste : pas d'icône
  pour Info, ou un tiret.
- **M4. « Que voulez-vous faire ? » est une question en titre de carte**, repliée par un chevron
  droit (capture 02) qui ressemble à un lien de navigation. Piste : titre « Raccourcis » ou
  « Tâches », chevron vers le bas.
- **M5. Les titres de carte sont en gras 15 px mais pas plus clairs que le corps** (captures 01,
  40) : hiérarchie faible entre titre de carte et contenu. Piste : texte de corps en 13 px normal,
  titres en 13 px semi-gras majuscule ou 15 px, espacement au-dessus plus grand.

---

## 2. Menu de la barre de menus et icône (captures 28, 29)

Ce qu'on voit (28) : cinq lignes d'information grisées (titre, détail, Appareils, Accès à
distance, Présence), « Voir la caméra injoignable… », séparateur, « Mode de la maison : Présent ▸ »,
séparateur, « Ouvrir Ostal Server… », « Connecter un Mac ou un iPhone… », « Caméras… »,
« Réglages… ⌘, », séparateur, « Quitter Ostal Server… ⌘Q ». Sous-menu Mode (29) : quatre choix,
coche sur le mode actuel.

### Bloquant

- **B4. L'état, la raison d'être du menu, est écrit dans la couleur la moins lisible.** Capture 28 :
  les cinq lignes d'état sont des éléments désactivés (gris tertiaire du système sur un menu
  translucide, au-dessus d'un fond coloré), tandis que les commandes banales sont en blanc. La
  réponse à « est-ce que tout va bien ? » (principe 1) est la partie la plus pâle. Cause :
  `Entry::Info` → élément `enabled: false` (limite de `tray-icon`/`muda`, assumée dans la doc).
  Piste : mettre le titre et le détail en éléments actifs (cliquables, ils ouvrent la Vue
  d'ensemble), ou passer par un `NSMenuItem` à vue personnalisée / `attributedTitle` pour un
  titre en gras et des lignes en couleur normale.

### Gênant

- **G12. Le détail fait disparaître une ligne, et avec elle une information.** Capture 28 : la ligne
  « Caméras : … » est remplacée par « La caméra « Garage » est injoignable. » ; « 2 sur 3 en
  service » et « détection indisponible » disparaissent du menu. Les lignes suivantes gardent le
  format « Sujet : état », celle-ci non : la liste n'est plus parallèle. Cause : `menu::build`
  filtre le check `detail_from`. Piste : garder les lignes « Sujet : état » et mettre la phrase de
  détail comme titre (« La caméra Garage est injoignable ») à la place du compte « Une chose à
  regarder ».

- **G13. Deux formulations pour le même fait.** Menu (28) : « Appareils : 8 sur 8 joignables » ;
  fenêtre (01) : « 8 appareils, tous joignables ». Cause : `menu_text` distinct de `text` dans
  `devices_check`. N4 (cohérence). Piste : une seule phrase, la plus courte.

- **G14. Le menu n'ouvre pas tous les onglets, et pas les bons.** Il propose « Caméras… » mais ni
  « Appareils… » ni « Activité… » ; « Réglages… ⌘, » ouvre la fenêtre principale sur l'onglet
  Réglages, pas une fenêtre de réglages (HIG : ⌘, ouvre les Réglages de l'app ; ici, toute l'app
  est la fenêtre). L'utilisateur ne peut pas prédire où chaque entrée le mène. Piste : une entrée
  par grande zone dans l'ordre des onglets, ou seulement « Ouvrir Ostal Server » + l'action
  corrective ; et ⌘, cohérent avec la future organisation (voir HIG fenêtre).

- **G15. Deux icônes presque identiques côte à côte dans la barre de menus.** Capture 28 : deux
  arches à la suite (la première est celle du serveur, la seconde vraisemblablement le client
  Ostal ou l'ancienne app). Une forme de 22 px, sans couleur (image modèle), se confond avec sa
  voisine. Piste : différencier la silhouette du serveur (socle, base pleine) ou proposer de
  masquer l'icône du client sur le Mac serveur.

- **G16. Le menu ne propose qu'une action même quand il y a deux problèmes.** Capture 04 (deux
  choses à regarder) : le menu (code `menu::build`) ne montre que le `fix` du premier. Le
  deuxième n'a pas d'entrée. Piste : une action par point en attente (deux au plus), ou une
  entrée « Voir les 2 points… » vers la Vue d'ensemble.

- **G17. Lignes longues dans le menu.** Code `presence_check` : « la box a refusé le mot de passe :
  la présence est figée, le mode de la maison ne change pas » devient une ligne de menu de plus de
  90 caractères ; la ligne Caméras peut porter quatre « · ». Un menu s'élargit à la plus longue
  ligne (capture 28 fait déjà 680 px). Piste : 40 caractères maximum par ligne de menu ; la
  conséquence va dans la fenêtre.

### Mineur

- **M6. Ellipses.** « Ouvrir Ostal Server… » n'attend aucune saisie (HIG : pas d'ellipse) ;
  « Quitter Ostal Server… » est juste hors démo (alerte de confirmation) mais faux en démo, où
  `ask_quit` quitte sans alerte. Piste : « Ouvrir Ostal Server » ; ellipse de Quitter selon
  qu'une alerte suit.
- **M7. ⌘, et ⌘Q affichés mais inopérants tant que le menu est fermé** (documenté dans
  `ux-serveur.md`). Ils promettent un raccourci global qui n'existe pas. Piste : ne les montrer
  que dans le menu de l'app quand la fenêtre a le focus. Depuis, ⌘Q marche aussi fenêtre au
  premier plan et pose la question de « Quitter ».
- **M8. L'infobulle de l'icône redit le menu** (`status::tooltip`) : sur macOS on clique plus qu'on
  ne survole une icône de barre de menus. Sans gravité ; à garder court.
- **M9. Mode dans le menu : rien ne dit ce que fait chaque mode.** Sous-menu 29 : quatre mots,
  alors que la fenêtre dit « Caméras intérieures éteintes… ». Choisir « Absent » depuis le menu
  allume la surveillance des caméras sans le dire. Piste : sous-titre gris par choix (macOS 14+
  `subtitle`) ou au moins une ligne d'effet sous le sous-menu.

---

## 3. Serveur à l'arrêt (captures 40, 41, 42, 43)

Ce qu'on voit : 40 = titre rouge « Le serveur est à l'arrêt » + phrase, carte « Pourquoi, et quoi
faire » (paragraphe de trois phrases), « Réessayer maintenant » (bouton principal), lien « Détail
technique dans le journal ». 41 = onglet Appareils : carte « Le serveur ne tourne pas pour
l'instant… » + « Voir la vue d'ensemble ». 42 = Réglages : Démarrage et veille, Sauvegarde,
Dépannage. 43 = menu : titre, raison, « Voir pourquoi… », Ouvrir, Réglages, Quitter.

### Bloquant

- **B5. La marche à suivre est un paragraphe, pas des étapes.** Capture 40 : « Quittez-la depuis
  son icône de la barre de menus. Ostal Server reprend alors ses données, sous forme de copie :
  l'ancien dossier reste intact. Supprimez ensuite « Matter Home Server » du dossier
  Applications. » Trois actions, un effet et une rassurance dans un seul bloc ; rien ne dit
  laquelle est faite, ni si « Réessayer » est nécessaire ou si la reprise est automatique. Le cas
  `Blocker::Service` est pire (commandes Terminal, mot de passe administrateur, dossier de
  l'archive) dans le même format. Cause : `Blocker::advice` est une chaîne unique. Contredit le
  principe 4 (« tâches rares guidées pas à pas »). Piste : `widgets::step` numérotées (1 Quitter
  l'ancienne app — bouton « Montrer l'ancienne app » si possible ; 2 Ostal reprend tout seul /
  « Réessayer » ; 3 plus tard : supprimer l'ancienne app), avec l'état de chaque étape.

- **B6. Arrêt après erreur : aucune cause donnée.** Code `Phase::Problem` : titre « Le serveur ne
  tourne pas », phrase « Il s'est arrêté après une erreur. », carte « Le serveur s'est arrêté
  après une erreur. Réessayez, ou rouvrez Ostal Server. » : la même information trois fois, aucune
  cause, la seule issue est « Réessayer » ou le journal brut (N9 : aider à diagnostiquer). Piste :
  une phrase de cause par famille d'erreur (port occupé, disque plein, réseau absent, données
  illisibles) et l'action correspondante ; le journal en dernier recours.

### Gênant

- **G18. Trois onglets sur six sont des impasses.** Capture 41 : Appareils, Caméras, Connexion
  restent cliquables et n'affichent que « cette page revient dès qu'il a redémarré » et un bouton
  pour revenir. Chaque clic coûte un aller-retour (N1, N5). Piste : onglets grisés avec infobulle
  « disponible quand le serveur tourne », ou une seule page d'arrêt sans onglets.

- **G19. Le même message deux fois, en titre et en carte.** Capture 40 : « L'ancienne application
  tient encore les données. » sous le titre, puis « L'ancienne application Matter Home Server est
  encore ouverte. » dans la carte. Piste : titre = la cause (« L'ancienne app Matter Home Server
  est encore ouverte »), carte = les étapes.

- **G20. Le lien vers le journal ne ressemble pas à un lien.** Capture 40 : « Détail technique dans
  le journal », blanc, petit, gras, sans soulignement ni couleur d'accent, posé hors carte ; il se
  lit comme une légende. Cause : `journal_link`, `egui::Link` avec `strong().small()` et la couleur
  de texte du thème. Piste : bouton tertiaire « Ouvrir le journal technique » dans la carte, couleur
  `accent_text`.

- **G21. Deux libellés pour deux arrêts que l'utilisateur ne distingue pas.** « Le serveur est à
  l'arrêt » (`Blocked`) et « Le serveur ne tourne pas » (`Problem`) : même icône, même couleur,
  même menu, deux titres. Piste : un titre unique « Le serveur est à l'arrêt » et la cause en
  sous-titre.

- **G22. Bouton « Voir la vue d'ensemble » d'un autre style.** Capture 41 : sans trait, alors que
  « Quitter la démonstration » juste au-dessus a un trait. Cause : `needs_server` utilise
  `ui.button`, pas `theme::secondary_button`. Piste : composant unique.

- **G23. Le menu d'arrêt n'offre pas le geste attendu.** Capture 43 : « Voir pourquoi… » ouvre la
  fenêtre ; « Réessayer » et « Ouvrir le journal » n'y sont pas, alors que c'est ce qu'on fait
  après avoir quitté l'ancienne app. Piste : « Réessayer maintenant » dans le menu à l'arrêt.

- **G24. Réglages à l'arrêt : le dépannage est en bas.** Capture 42 : quand le serveur ne tourne
  pas, la carte utile (Dépannage, journal) est sous Démarrage et Sauvegarde, avec de longues
  phrases d'aide en 11 px. Piste : à l'arrêt, Dépannage en premier ; ou lien direct depuis la page
  d'arrêt.

### Mineur

- **M10. La moitié basse de l'écran d'arrêt est vide** (40 : rien sous y ≈ 930 sur 1400) alors
  que la carte entasse le texte. Piste : étapes aérées, une par ligne.
- **M11. Titre en rouge 18 px avec croix rouge** : correct pour l'arrêt, mais seul endroit où le
  texte du titre prend la couleur d'état (`headline`) ; les titres Warn restent blancs. Piste :
  règle unique (icône colorée, texte toujours neutre, ou l'inverse).
- **M12. L'icône d'arrêt (43) est bonne mais seule.** Arche fine + « ! » ; l'utilisateur qui ne
  regarde jamais la barre de menus ne saura pas que le serveur s'est arrêté. Piste : notification
  système à l'arrêt inattendu (une fois), avec « Voir pourquoi ».

---

## 4. Constats transverses de la zone

- **HIG, structure de la fenêtre.** Six onglets maison (pastille bleue pleine, captures 01, 41,
  42) dans une fenêtre fixe non redimensionnable qui doit défiler : ni barre d'outils de
  réglages (icône + libellé, comme les Réglages des apps Apple), ni barre latérale (comme Réglages
  Système), alors qu'il y a six sections dont une de 1 500 px (Réglages). La sélection en aplat
  bleu ressemble à un bouton primaire. Piste : barre latérale (Vue d'ensemble, Appareils,
  Caméras, Connexion, Activité, puis Réglages en bas), fenêtre redimensionnable en hauteur.
- **Densité.** Un tiers du texte de la zone est en phrases d'aide de 11 px (`hint`), souvent de
  deux lignes ; l'information d'état est noyée dans des phrases liées par « · » et « : ».
- **Tâches clés de la zone, nombre de gestes aujourd'hui.**
  - Savoir si tout va bien : 1 clic (menu) mais lecture en gris pâle (B4) ; 2 clics et défilement
    dans la fenêtre pour tout voir (G5).
  - Régler un appareil injoignable : menu → « Voir l'appareil injoignable… » → onglet Appareils →
    « Réessayer » = 3 gestes : bon.
  - Changer le mode : menu → Mode ▸ → choix = 3 gestes : bon (mais effet non dit, M9).
  - Comprendre une panne : fenêtre → déplier « Que voulez-vous faire ? » (replié s'il y a une
    alerte) → « Comprendre une panne » → défiler jusqu'à Dépannage = 4 à 5 gestes (G6).
  - Relancer après un blocage : menu → « Voir pourquoi… » → lire le paragraphe → quitter l'autre
    app → revenir → « Réessayer maintenant » = 5 gestes et une lecture (B5, G23).

---

## Les 5 problèmes les plus graves de la zone

1. **B1 + B2. La Vue d'ensemble n'a pas de hiérarchie** : le titre ne dit pas quoi regarder, et
   quatre boutons identiques noient la seule action utile. C'est le premier écran de l'app.
2. **B4. Dans le menu, l'état est la partie la plus pâle** (éléments désactivés), alors que c'est
   la seule question à laquelle le menu doit répondre.
3. **B5 + B6. L'arrêt explique en paragraphe, ou pas du tout** : marche à suivre sans étapes
   (blocage), aucune cause (erreur), message répété trois fois.
4. **B3 + G1 + G2. Le code d'état visuel ment** : panneau d'interdiction pour « à regarder »,
   faits sans gravité colorés en alerte, « détection indisponible » affiché sous « La maison va
   bien. ».
5. **G4 + G5 + G18. Place perdue et impasses** : bandeau démo d'un quart d'écran sur chaque
   onglet, contenu coupé sans signe de défilement, trois onglets morts à l'arrêt.

## Ce qui marche et doit être gardé

- **Le modèle de résumé sans interface (`overview.rs`)**, partagé par icône, infobulle, menu et
  fenêtre, et testé : c'est la bonne fondation ; la refonte doit changer le rendu, pas ce calcul.
- **Le principe 3 : « ce qui n'est pas configuré n'est pas une panne »** (accès à distance, box
  facultative restent en gris, le titre reste « La maison va bien. »).
- **Les quatre icônes de barre de menus en images modèles, distinguées par la forme** (pastille,
  arche fine, point d'exclamation), lisibles en clair et en sombre.
- **Une action corrective nommée et ciblée** (« Voir la caméra injoignable… », « Voir
  pourquoi… ») qui ouvre la fenêtre au bon onglet ; le menu qui ne jette jamais une saisie en
  cours (`menu_target`).
- **Le sous-menu Mode à coche** (29) : natif, trois gestes, conforme aux HIG.
- **Le menu mis à jour sur place sans se refermer** (`plan_menu`, reconstruction différée).
- **Le vocabulaire grand public** (« injoignable », « Accès à distance », « Connecter un Mac ou un
  iPhone ») et l'absence de jargon Matter/Tailscale dans la zone.
- **À l'arrêt : un seul bouton principal « Réessayer maintenant »**, le détail technique au
  journal et non à l'écran, et l'assurance que les anciennes données restent intactes.
- **La confirmation de « Quitter »** qui dit ce qui s'arrête (règles, capteurs, client) : bonne
  alerte native, Annuler par défaut.
- **Contrastes des tokens sombres** (texte secondaire 7:1, warn 6,6:1) : rien à reprendre sur les
  couleurs de texte, seulement sur la taille et la quantité.
