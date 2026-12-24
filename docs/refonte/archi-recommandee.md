# Ostal Server : architecture recommandée

Base : **A, « barre latérale »**, enrichie d'idées de B (« centre de tâches ») et de C (« le menu
d'abord »). Chaque idée reprise est marquée *(repris de B)* ou *(repris de C)*. Ce qui n'est marqué
d'aucune des deux vient de A, ou comble un trou commun aux trois *(ajout)*.
Sources : `inventaire.md` (identifiants E, A, M, C), les quatre `audit-*.md`, les trois
propositions, `docs/ux-serveur.md`, `crates/client/src/ui/shell.rs` (le client a une barre
d'onglets `theme::tab`) et `crates/server-app/src/confirm.rs` (ce que fait « Tout couper »).
Lecture seule : aucun code modifié, aucune app lancée, aucun secret recopié.

---

## Résumé pour Hamdi (10 lignes)

1. La fenêtre devient une **fenêtre de réglages macOS** : une barre latérale de 13 entrées en 4 groupes, comme Réglages Système, au lieu de 6 onglets et de la page Réglages à 8 cartes.
2. L'état (« La maison va bien » ou le problème, nommé) reste **visible en tête de la barre latérale**, sur toutes les pages.
3. Chaque tâche rare (ajouter une caméra, l'iPhone hors de la maison, le code secret, la box) se fait dans une **feuille** guidée. La page reste visible derrière, et **rien ne jette plus une saisie**.
4. Tout lien (menu, Vue d'ensemble, texte) mène à **la page, la section et la feuille exactes**. C'est la fin du « bon onglet, mauvais pli ».
5. Le menu se lit **en couleur normale**. Il nomme le problème, donne une action par point (deux au plus), et **réessaie un appareil sans ouvrir la fenêtre** *(C)*.
6. La Vue d'ensemble reçoit une carte **« À faire »** qui sépare ce qui est à régler, à terminer, ou seulement suggéré *(B)*. L'installation finit sur cette carte au lieu de cacher la fenêtre.
7. Trous communs aux trois propositions, comblés ici : l'icône « à regarder » qui ressemble à un panneau d'interdiction, un titre unique pour l'arrêt, l'Historique de 6 mois lisible en entier, la liste des appareils gardée sur le Mac.
8. Coût estimé : **≈ 20 jours** pour le socle. C'est 24 jours si l'on garde tout ; 3,5 jours sont reportés en options (≈ 6 jours d'options au total, § 7). Rien ne change côté serveur, et aucune crate n'est ajoutée dans le socle.
9. **LA décision à valider** : passer à une **barre latérale de 780 px de large**. On abandonne ainsi les onglets `theme::tab` du client (écart assumé avec le principe 7).
10. **L'alternative crédible** : B. On garde 640 px sans barre de navigation, avec une page Maison, une page Historique et des assistants pour tout : plus guidé, mais environ 1,4 fois plus cher, et moins « Mac ».

À valider aussi, mais réversible et hors du socle (§ 8) : relire Tailscale toutes les 5 s quand
une feuille l'attend (contraire au texte actuel de `docs/ux-serveur.md`) ; une crate de code QR ;
un bouton « Ouvrir l'app Ostal » (une entrée de plus dans la liste fermée de `system::open_url`).

---

## 0. Notation des trois propositions

Échelle : 0 à 10, **10 = le meilleur**. Pour « coût en egui », **10 = le moins cher**. Le total
est la somme des 8 notes, sans pondération (sur 80).

| Critère | A barre latérale | B centre de tâches | C le menu d'abord |
|---|---|---|---|
| Clarté (« tout va bien ? » en un coup d'œil) | 8 : état en tête de barre latérale, titre qui nomme le problème, menu en couleur normale | 8 : verdict de Maison et « À faire » à trois niveaux, tient sans défilement | 8 : menu actif, titre précis ; mais une partie de l'état est derrière des sous-menus |
| Réparation d'une panne | 7 : action par point, réessai avec retour dans la ligne ; 3 clics | 8 : W1 réessaie seul, montre le résultat et finit proprement ; 4 clics | 8 : réessai depuis le menu en 2 clics ; mais le résultat n'est plus vu une fois le menu fermé |
| Tâches rares guidées | 8 : feuilles, F4 qui avance seul, caméra en 2 étapes avec test | 9 : 14 assistants au même gabarit, vérifications automatiques, raison de tout bouton grisé | 7 : feuilles ; l'ajout d'appareil passe au client, peu guidé si le client manque |
| Première installation | 8 : I3 → Vue d'ensemble et « Pour commencer », la fenêtre reste | 9 : W0 étape 4 « Et maintenant ? », étape « Ce Mac » explicite | 7 : finit sur l'ouverture du client, qui suppose le client sur ce Mac et un lien profond |
| Conformité macOS (HIG) | 9 : barre latérale, feuilles, « Enregistrer les changements ? », ordre des boutons | 6 : pas de navigation persistante ; assistants pour des réglages ; brouillons sans équivalent Mac | 8 : barre latérale, ⌘1 à ⌘9 ; mais 6 sous-menus chargés d'actions dans un NSMenu |
| Complétude (aucune fonction perdue) | 8 : tout est placé, mais les manques ci-dessous sont réels | 9 : tout est placé, vérifié par `grep` ; « Tout couper » perd son effet quand il n'y a aucun agent | 6 : la liste des appareils et les boutons de mode quittent la fenêtre ; sur le Mac serveur sans client, l'inventaire n'est plus visible |
| Coût en egui (10 = le moins cher) | 7 : ≈ 18 j, surtout du déplacement ; les cartes de 600 px se réemploient à 596 px | 4 : ≈ 25 à 28 j ; trait `Assistant`, 14 assistants, brouillons, libellés partagés avec le client | 5 : ≈ 15 à 20 j (3 à 4 semaines) ; arbre de menu à identifiants stables, ouverture du client, lien profond `ostal://` |
| Cohérence avec le client Ostal | 5 : barre latérale à la place des onglets `theme::tab` du client (`shell.rs`) | 6 : garde 640 px et une page d'accueil comme le client, mais abandonne aussi `theme::tab` | 5 : barre latérale ; bonne répartition des rôles (le client pilote), mais rupture visuelle |
| **Total (sur 80)** | **60** | **59** | **54** |

**A et B sont à égalité de fait (60 contre 59).** Ce qui les départage n'est pas une note : c'est
la règle d'Hamdi, « la solution la plus petite, qui réemploie l'existant ». A déplace des pages qui
existent déjà (les sous-pages Comptes, Présence et Agents IA deviennent des entrées). B réécrit
tout en assistants, pour un coût d'environ 1,4 fois celui de A. C est écarté parce qu'il retire de
la fenêtre la liste des appareils, alors que le Mac serveur n'a peut-être pas le client.

### Ce que chaque proposition oublie (contrôle contre l'inventaire)

Méthode : `grep` de chaque identifiant E, A, M, C de `inventaire.md` dans chaque proposition. Les
plages (« E02.a à h ») ont été lues à l'œil. Des mots-clés ont été cherchés pour ce qui est venu
après les captures (Relais, Bbox, Météo, Somfy) et pour les constats des audits.

**A, barre latérale**
- A04 (« Renoncer à l'import en attente ? ») n'est jamais nommée. E02.d est couvert par « les états E02.b à E02.h gardent leur place », mais l'alerte n'est pas placée.
- Relais de confiance : l'avertissement reste en aide grise, et il n'y a aucune confirmation pour un réseau large ou pour le sous-réseau du Mac (audit Réglages § 1).
- Historique : on n'y lit toujours que 7 jours, pour 6 mois gardés, et le plafond de 500 lignes reste muet (audit Activité).
- Code de vérification : l'empreinte de 95 caractères reste à comparer en entier (audit Connexion § 1).
- Arrêt après erreur (Problem) : aucune cause par famille (audit B6), et pas de titre unique pour les deux arrêts (G21).
- L'icône « à regarder » reste un panneau d'interdiction (audit B3).
- Réglage des modes : il faut ouvrir chaque caméra pour régler les caméras selon les modes (audit Caméras, problème 4).
- Coût de l'IA : Opus reste par défaut, avec un plafond en nombre et pas en argent (audit Caméras, problème 5).
- Ordinateurs connectés : P5 ne dit pas quels ordinateurs se sont déjà connectés (audit Connexion § 1).

**B, centre de tâches**
- « Tout couper » (A12) : d'après `confirm.rs`, il **éteint l'accès des agents et oublie les demandes en attente, même quand il n'y a aucun agent**. B le renomme « Révoquer tous les agents… » et ne le montre qu'à partir d'un agent : le geste « tout arrêter en un clic » disparaît quand il n'y a aucun agent.
- L'icône « à regarder » reste un panneau d'interdiction (B3).
- Il n'y a plus de navigation persistante : Notifications, Raccourcis, Adresse publique et Relais ne se trouvent qu'en ouvrant la fiche « Accès ». C'est de la découvrabilité, pas une perte.
- Les brouillons gardent des secrets en mémoire plus longtemps qu'aujourd'hui. L'effacement au verrouillage de la session suppose un signal dont l'existence n'est pas vérifiée.
- Les libellés d'état changent dans `protocol::status`, une crate partagée avec le client : le client est touché.

**C, le menu d'abord**
- La **liste des appareils par pièce** (E08.c) sort de la fenêtre. Sur le Mac serveur sans client, l'inventaire n'est plus visible qu'en ouvrant l'app web.
- Les **boutons de mode** (carte Mode d'E07) sortent de la fenêtre : il faut passer par le menu.
- La carte « Téléphone relié » d'E17 sort (une lecture et un lien restent).
- L'icône « à regarder » reste un panneau d'interdiction (B3).
- Le code de vérification court manque (l'empreinte reste entière).
- L'ajout d'un appareil dépend de l'ouverture du client et d'un lien profond `ostal://` à créer dans le client (hors de `server-app`).

---

## 1. Principes

Les 8 principes de `docs/ux-serveur.md`, puis 4 principes nouveaux. Le calcul de `overview.rs` ne
change pas : seul son rendu change.

| n° | Principe | Sort | Pourquoi |
|---|---|---|---|
| 1 | Une question d'abord : « est-ce que tout va bien ? » | **Gardé, étendu** | Dans le menu, l'état passe en couleur normale (B4). Dans la fenêtre, il reste en tête de la barre latérale sur toutes les pages. L'icône « à regarder » est redessinée : ce n'est plus un cercle barré, que l'on lit comme une interdiction (B3) *(ajout)*. |
| 2 | Une seule action quand quelque chose ne va pas | **Changé** | Une action **par point**, deux au plus dans le menu, puis « Voir les N points… » (G16). Un geste sans saisie se fait **dans le menu** : « Réessayer « Chambre » », « Réessayer maintenant » *(repris de C)*. Dans la fenêtre, un seul bouton principal par écran (B1). |
| 3 | Ce qui n'est pas configuré n'est pas une panne | **Gardé, rangé** | La carte « À faire » a trois niveaux : *À régler* (orange ou rouge), *À terminer* (bleu), *Suggestion* (gris, avec « Plus tard ») *(repris de B)*. Le neutre s'applique à « pas reliée », « détection non demandée » et « absent en démonstration » (G1, G2). |
| 4 | Les tâches rares sont guidées pas à pas | **Changé** | Guidées **dans une feuille**, posée sur la page. Les étapes avancent seules quand l'état change, si Hamdi l'accepte (§ 8). La page garde une phrase par réglage, et le reste passe derrière « En savoir plus » (T2). |
| 5 | Les mots de l'utilisateur | **Gardé** | Un lexique fixe : *Révoquer* un accès, *Supprimer* un objet, *Délier* la box, *Couper* une connexion, « agents IA » partout (T7). Le chemin simple passe avant le chemin expert (Raccourcis). |
| 6 | Aucun secret affiché | **Gardé, durci** | Le mot de passe de la démonstration n'est plus écrit (bouton « Copier »). Le code secret neuf s'affiche dans une feuille qui ne se ferme que par « J'ai copié le code », et qui demande confirmation si rien n'a été copié *(repris de B)*. |
| 7 | Le même aspect que le client | **Changé, à valider** | Gardés : les tokens, `primary_button`, les aplats à trait fin, ni ombre ni animation. **Écart** : une barre latérale au lieu de `theme::tab`. On ajoute un contour de contrôle à 3:1 (nouveau token `control_line`, partagé avec le client) (T1). |
| 8 | Le menu ne jette jamais une saisie | **Généralisé** | **Rien** ne jette une saisie. Une feuille ne se ferme que par ses boutons ; une page modifiée demande « Enregistrer les changements ? ». Quand une feuille est ouverte, les entrées du menu qui changeraient de page sont **grisées**, et une ligne active « Saisie en cours : Ajouter une caméra » ramène à la feuille : plus aucun clic n'est ignoré en silence *(repris de C)*. |
| 9 | On arrive toujours au bon endroit | Ajouté | Une destination = page + section + feuille éventuelle (`Dest`). Le menu, la Vue d'ensemble, les liens dans un texte et `--open` passent tous par la même fonction. |
| 10 | Un sujet, un endroit, toujours visible, avec sa valeur | Ajouté | La barre latérale liste tous les sujets, avec une pastille quand l'un demande un coup d'œil. Chaque ligne de page montre sa valeur (« Éteints », « 2 comptes », « Pas reliée ») *(repris de C)*. Deux niveaux au plus : page, puis fiche. |
| 11 | Une seule grammaire par geste | Ajouté | Saisir = feuille. Détruire ou révoquer = alerte native, avec Annuler par défaut. Boutons en bas à droite : [Annuler] [Action principale] ; Entrée déclenche l'action principale, Échap annule. Une erreur s'affiche sous le champ en faute. |
| 12 | Le Mac ne fait que ce qui exige le Mac, et le dit | Ajouté | Une fonction reste dans la fenêtre si elle garde un secret du Mac, administre le foyer, sert serveur arrêté ou prépare le Mac *(repris de C)*. **Exception voulue** : la liste des appareils reste visible, car le Mac serveur n'a peut-être pas le client. Ce qui se règle ailleurs (sauvegarde, pilotage, création d'agents) est dit en une ligne, avec un lien. Les extensions (Météo, Somfy, Bbox) se règlent sur le Mac (décision d'Hamdi du 29/11/2026, voir `ecarts.md`). |

---

## 2. La fenêtre

- **Taille : 780 × 640** (barre de titre comprise). La largeur est fixe ; la hauteur se règle de
  560 à 900 px. La barre latérale fait 184 px et le contenu 596 px : les cartes actuelles (600 px
  utiles) se réemploient. La hauteur réglable met fin au contenu coupé sans signe de défilement
  (G5).
- **Barre latérale** : en tête, la pastille d'état et le titre du résumé (un clic mène à P1).
  Ensuite, 13 entrées de 28 px en 4 groupes, chacune avec une icône Lucide (déjà dans
  `ostal-theme`). La sélection a un fond `surface_alt` et un trait `accent` de 2 px à gauche (pas
  l'aplat bleu, qui se lit comme un bouton). Une pastille signale un point à regarder, et un point
  `lueur` signale que les agents IA sont allumés. ⌘1 à ⌘9 ouvrent les premières entrées, ⌘W cache
  la fenêtre *(repris de C)*.
- **Bande de démonstration** : une ligne de 24 px au-dessus de tout, « Démonstration · appareils
  simulés », avec [Accès…] (feuille F12) et [Quitter la démonstration] *(repris de B et C)*. Elle
  remplace un bandeau de 160 à 330 px.
- **En-tête de page** : le titre, une phrase d'état, et à droite l'action principale, une seule.
- **Fiche** (deuxième niveau) : « ‹ Caméras   Garage ». La barre latérale reste, l'entrée parente
  reste sélectionnée.
- **Feuille** : `egui::Modal` de 520 px de large, en aplat sur un voile plein, sans ombre. Elle a un
  titre, « Étape n sur m » s'il y a lieu, et un pied fixe avec les boutons à droite.
- **Pied de notice** : le message vert d'une ligne, ou l'erreur avec [Réessayer] et ✕. Il reste
  visible sans défiler (ex-C04). Dans une feuille, l'erreur s'affiche dans la feuille.
- **Serveur à l'arrêt** : les entrées qui ont besoin du serveur sont grisées, avec l'infobulle
  « Disponible quand le serveur tourne ». Historique et Ce Mac restent ouverts, et P1 devient
  « Pourquoi, et quoi faire ». La carte d'impasse répétée sur trois onglets disparaît (G18).
- **Première installation** : un assistant en pleine fenêtre, sans barre latérale.

---

## 3. Arborescence complète

`P` page, `P.x` fiche, `F` feuille, `I` étape d'installation, `A` alerte native. Entre crochets :
l'ancien écran.

```text
Fenêtre « Ostal Server » (780 × 640)
├── Installation (plein cadre)  I1 Votre maison · I1b Reprendre une sauvegarde · I2 Votre compte · I3 Ce Mac · I4 C'est prêt
└── Barre latérale
    ● La maison va bien                     (en-tête d'état → P1)
    MAISON
    ├── P1  Vue d'ensemble
    ├── P2  Appareils                 ── F1 Ajouter un appareil
    ├── P3  Caméras                   ── P3.1 Fiche d'une caméra · F2 Ajouter une caméra
    │                                     P3.2 Descriptions par IA ── F3 Clé Anthropic
    ├── P4  Historique
    ACCÈS
    ├── P5  Ordinateurs
    ├── P6  iPhone et accès à distance ── F4 Activer l'accès à distance · pli Avancé ── F11 Relais et adresse publique
    ├── P7  Notifications
    ├── P8  Raccourcis du mode         ── F5 Votre code secret
    FOYER
    ├── P9  Comptes                    ── P9.1 Fiche · P9.2 Toutes les connexions · F6 Ajouter · F7 Mot de passe · F8 Téléphone de X
    ├── P10 Présence et box            ── F9 Relier la box
    ├── P11 Agents IA                  ── F10 Ce que les agents ne touchent pas
    ├── P12 Extensions
    CE MAC
    └── P13 Ce Mac                     (cible de ⌘, quand rien d'autre n'est demandé)
    Pied : bande Démonstration ── F12 Accès à la démonstration
```

### 3.1 MAISON

**P1 Vue d'ensemble** [E07, C02]
- **Titre** : la phrase du point prioritaire (« La caméra Garage est injoignable »), ou « La maison
  va bien ». Le premier point a le seul bouton principal.
- **À faire** *(repris de B)* : la carte est absente si elle est vide ; on voit 3 lignes, puis
  « et N autres ».
  - *À régler* : appareil injoignable → P2 ; caméra injoignable → P3.1 ; box qui refuse le mot de
    passe → P10 et F9 ; Tailscale déconnecté ou autorisation à donner → P6 et F4 à l'étape ; Funnel
    actif (rouge) → P6 ; chaleur → P3 ; ancienne application (E07.c) ; changement de mode raté,
    avec [Réessayer] (M01.d).
  - *À terminer* : supprimer l'ancienne app « Matter Home Server » (C02) ; accès à distance à
    moitié réglé.
  - *Suggestion* (gris, « Plus tard » pour la session) : connecter un ordinateur → P5 ; premier
    appareil → F1 ; première caméra → F2 ; l'iPhone hors de la maison → P6 et F4 ; relier une box
    → P10 et F9. Cette carte remplace la carte « Pour commencer » de A.
- **État** : des rangées cliquables avec chevron et sans bouton (fin de B1 et G3) : Appareils,
  Caméras, Accès à distance, Présence, Extensions, Agents IA.
- **Mode de la maison** : un contrôle segmenté à 4 choix, la phrase d'effet, et « choisi par vous à
  18:02 » ou « automatique (présence) » *(repris de B)*.
- **Serveur absent** : démarrage ou arrêt en cours (indicateur, E07.g, E07.h). À l'arrêt (E07.i,
  E07.j) : **un titre unique**, « Le serveur est à l'arrêt » (G21, rendu de `server-app` seulement,
  sans toucher `protocol::status`) *(ajout)*. Ensuite, la cause en une phrase, des **étapes
  numérotées** avec leur état, les commandes Terminal copiables (cas `Service`), [Réessayer
  maintenant] en bouton principal, et [Ouvrir le journal technique] sous forme de bouton (G20).
  Pour Problem, la cause est donnée par famille quand elle est connue (port, disque, données) ;
  sinon, un texte de repli et le journal *(repris de B et C)*.
- Le pli « Que voulez-vous faire ? » disparaît : ses six liens sont répartis au § 5.

**P2 Appareils** [E08]
- En-tête : « 8 appareils, tous joignables », avec [Ajouter un appareil…] → F1.
- Carte **Injoignables en ce moment** : le nom entier, « ne répond plus depuis 2 h » (la durée,
  plus une heure ambiguë, G11), et [Réessayer]. La ligne dit « essai en cours », puis disparaît ou
  dit « toujours injoignable », avec le conseil sur la pile ou l'alimentation. Si tous les appareils
  tombent ensemble : une seule carte « Le réseau de la maison ne répond plus », avec [Tout
  réessayer] *(repris de B)*.
- **Liste par pièce, sur une colonne** : le nom prend toute la largeur (fin du nom coupé à 168 px),
  seuls les problèmes s'écrivent, et « connexion… » apparaît pour les appareils qui se connectent.
  Le titre et la liste ont la même source d'état (fin du « 7 sur 8 » avec 8 lignes vertes).
- Pied : « Pour piloter vos appareils : l'app Ostal. »
- **F1 Ajouter un appareil** : 3 étapes numérotées (le mode jumelage dans l'app Maison, la pile à
  réveiller juste avant, puis « Dans l'app Ostal, pas ici »). Bouton [Fermer]. [Ouvrir l'app Ostal]
  est une option (§ 8).

**P3 Caméras** [E09]
- En-tête : « 3 caméras, 2 en service », avec [Ajouter une caméra…] → F2.
- **Vos caméras** : une ligne cliquable par caméra → P3.1. Seul un problème s'écrit, avec
  [Réessayer] dans la ligne si la caméra est injoignable.
- **Grille caméras × modes** : une ligne par caméra, 4 colonnes (Présent, Absent, Nuit, Vacances),
  et dans chaque case Éteinte, Diffusion ou Surveillance. C'est un réglage direct, enregistré tout
  de suite *(repris de B)*. Le réglage des modes passe d'une dizaine de clics par caméra à un clic
  par case.
- **Détection** : une ligne d'état, neutre si personne ne l'a demandée.
- **Descriptions par IA** : « Éteintes » ou « Allumées · 12 aujourd'hui » → P3.2.
- **P3.1 Fiche d'une caméra** [E10 en modification] : État (avec [Tester]) ; Connexion (nom,
  adresses, identifiant, mot de passe « enregistré » · Changer · Effacer : les 4 sous-états d'E10.c
  sont gardés) ; Emplacement ; Détection (Basse, Normale ou Haute, et un pli « Avancé » avec les
  seuils par classe et les zones) *(repris de B)*. Pied fixe : [Supprimer cette caméra…] à gauche
  (→ A06), [Annuler les changements] et [Enregistrer] à droite. Quitter avec des changements
  déclenche A15. La note de sauvegarde passe dans « En savoir plus ».
- **F2 Ajouter une caméra** [E10 en ajout], 2 étapes :
  1. *Adresse* : nom, adresse vidéo (les exemples sont sous le champ, plus dans le champ), le lien
     « Où trouver l'adresse de ma caméra ? » (aide par marque, dont Aqara), nom d'utilisateur, mot
     de passe, et l'adresse légère, facultative et repliée. Un mot de passe collé dans l'adresse
     passe tout seul dans son champ (E10.g). [Tester et continuer] lance le test (E10.d) et affiche
     son résultat sous chaque adresse (E10.e). En cas d'échec : [Corriger], ou « Continuer quand
     même ».
  2. *Emplacement* (dedans ou dehors, ce qui préremplit les 4 modes), puis [Ajouter]. Les réglages
     fins se font ensuite dans P3.1.
- **P3.2 Descriptions par IA** [E11] : l'interrupteur en tête, l'état, puis les réglages, grisés
  sans clé (modèle, caméras, ce qui est décrit, plafond). **Haiku par défaut, plafond affiché en
  dollars par jour** *(repris de B)*. Sans clé : un seul bouton, [Ajouter la clé Anthropic…] → F3.
  [Retirer la clé…] → A07. Les réglages s'enregistrent tout de suite, sans bouton « Enregistrer »
  perdu en bas de page.
  - **F3 Clé Anthropic** : [Ouvrir la console Anthropic], champ masqué, [Enregistrer la clé].

**P4 Historique** [E13] (« Historique des actions » ; « Journal technique » désigne le fichier de
log dans P13)
- Filtres sur une ligne qui passe à la ligne : Personne ▾ · Période ▾ (Aujourd'hui et hier,
  Aujourd'hui, 7 jours, **30 jours, Tout**) · segments [Tout | Agents IA] · un champ de recherche
  *(repris de B et C)*.
- **Deux lignes par entrée** : « Quoi » en gras, puis « 14:02 · Hamdi · iPhone ». Rien n'est
  tronqué, et une icône par type s'ajoute à la couleur *(repris de B et C)*. Cela règle le
  débordement de la capture 16.
- « Afficher plus » au-delà de 500 lignes ; « N nouvelles actions » si l'on a fait défiler.
- Les filtres sont gardés pendant la session. On peut arriver déjà filtré depuis P11. La page reste
  lisible serveur à l'arrêt (E13.a à E13.d).

### 3.2 ACCÈS

L'accordéon exclusif de Connexion (E12) disparaît : chaque pli devient une page, et les renvois
« ci-dessus » deviennent des liens.

**P5 Ordinateurs** [E12.1]
- En tête : **les ordinateurs déjà connectés**, d'après les sessions (« MacBook de Hamdi, il y a
  5 min ») *(repris de B)*.
- « Connecter un Mac de la maison » : 4 étapes, l'adresse avec [Copier], et un **code de
  vérification court** (4 groupes de 4 caractères), avec l'empreinte complète dans « Détails »
  *(repris de B)*. Quand un ordinateur est déjà connecté, les étapes se replient en aide.
- « Mot de passe oublié ? » est un lien vers P9.1 et F7.
- Le même composant sert à l'étape I4 de l'installation.

**P6 iPhone et accès à distance** [E12.2, E14 § 4, E14 § 5]
- En-tête : l'état en une ligne (les 9 variantes d'E07.e), et le bouton principal selon l'état :
  [Activer l'accès à distance…] → F4 ; « Terminer… » → F4 à l'étape 2. Une fois activé : l'adresse
  à ouvrir sur l'iPhone, [Copier], [Ouvrir dans le navigateur de ce Mac] (ex-« Essayer sur ce
  Mac »), [Désactiver l'accès à distance].
- Funnel actif : bandeau `error` en tête de page et pastille dans la barre latérale.
- **Pli Avancé** (replié) : « Adresse publique : aucune » et « Relais de confiance : aucun », avec
  [Régler…] → F11.
- **F4 Activer l'accès à distance**, 4 étapes avec leur état : Tailscale sur ce Mac (E12.2.a à d),
  Activer (E12.2.e à j, où le port occupé et Funnel bloquent l'étape avec le texte honnête
  d'aujourd'hui), Tailscale sur l'iPhone, Ouvrir Ostal dans Safari (adresse, [Copier], astuce
  « Sur l'écran d'accueil »). Si une adresse publique est réglée, les étapes 1 et 2 se réduisent à
  une seule. [C'est fait, vérifier] reste toujours là ; la relecture automatique est une option
  (§ 8).
- **F11 Adresse publique et relais de confiance** [E14 § 4, § 5, E14.c, E14.d] : **l'avertissement
  de sécurité en tête, en `warn`**. Puis l'adresse publique ([Aucune] possible), le relais
  (« Actuellement : … », [Aucun relais]), et [Enregistrer]. Saisir un réseau de plus d'une adresse,
  ou le sous-réseau du Mac, déclenche **A16** *(repris de B et C)*.

**P7 Notifications** [E12.3]
- L'interrupteur d'envoi, puis les appareils abonnés, avec [Révoquer…] → A05.
- « L'abonnement se fait dans l'app web de l'iPhone. » Si l'accès à distance manque, un lien mène
  à P6.

**P8 Raccourcis du mode** [E12.4]
- **Le chemin simple en premier** : « Chaque personne installe ses raccourcis depuis l'app web,
  Réglages › Widgets et raccourcis. »
- **Code secret** : « en service » ou « aucun ». [Créer le code secret…] → F5 ; [Remplacer le
  code…] → A14 puis F5 ; [Supprimer le code…] → A02. Si l'accès à distance manque : « Il faut
  d'abord l'accès à distance », avec un lien vers P6. **La fausse étape « Accès à distance activé »
  disparaît.**
- Jeton de lecture du widget : [Révoquer…] → A03.
- Pli « Configuration à la main (avancé) » : le tableau URL · Méthode · En-tête · Corps, [Copier
  l'URL], [Ouvrir le guide illustré].
- Serveur occupé (E12.4.f) : notice de la page, avec [Réessayer].
- **F5 Votre code secret** [E12.4.c] : le code, [Copier], « Il ne sera plus affiché ». [J'ai copié
  le code] est la seule sortie ; fermer sans avoir copié déclenche A17 *(repris de B)*. Cacher la
  fenêtre ne ferme pas la feuille.

### 3.3 FOYER

**P9 Comptes** [E15]
- En-tête : « 3 comptes », avec [Ajouter un compte…] → F6. Les lignes sont cliquables → P9.1, et
  un lien mène à « Toutes les connexions (N) » → P9.2. États E15.b à E15.e gardés.
- **P9.1 Fiche d'un compte** [E17] : un bandeau si le compte est désactivé, avec [Réactiver] ;
  Connexions ouvertes ([Couper] → A09) ; Téléphone (lecture, avec [Changer…] → F8, ou « Reliez une
  box » → P10 et F9) ; [Changer le mot de passe…] → F7 ; [Désactiver le compte…] → A08, grisé avec
  sa raison sur le dernier compte actif (E17.d). Si le compte a disparu, retour à la liste (E17.h).
- **P9.2 Toutes les connexions** [E18] : une rangée sur deux lignes par connexion, [Couper] → A09.
- **F6 Ajouter un compte** [E16] : le même composant qu'en I2, avec une erreur sous le champ en
  faute.
- **F7 Nouveau mot de passe** [E17.b] : la conséquence (« ses connexions se ferment ») au-dessus du
  bouton.
- **F8 Téléphone de X** [E17.e, E19.f] : un choix unique parmi les téléphones vus, **libres
  compris**, et [Aucun] *(repris de C)*. La même feuille sert à « À qui est ce téléphone ? » dans
  P10.

**P10 Présence et box** [E19]
- **Box de la maison** (extension Bbox, réglée seulement ici) : l'état coloré, avec le neutre pour
  « pas reliée ». [Relier la box…] → F9 ; une fois reliée : [Modifier…] → F9 (adresse et mot de
  passe ensemble), [Délier la box…] → A11, [Relever maintenant].
- Interrupteur **Changer le mode selon la présence**, puis « qui est là ».
- **Téléphones, par personne** : « Hamdi : iPhone · à la maison », avec [Changer…] → F8. Les
  téléphones libres sont en dessous, avec [Attribuer…] → F8. Une seule liste remplace
  « reliés » et « libres » *(repris de C)*.
- Serveur absent (E19.g) : entrée grisée. États vides (E19.h) rédigés.
- **F9 Relier la box** [E19.a, E19.c] : adresse, mot de passe d'administration, [Relier]. La règle
  actuelle est écrite : changer l'adresse sans redonner le mot de passe l'efface.

**P11 Agents IA** [E20]
- **Grand interrupteur** en tête, « Accès des agents : Éteint / Allumé », avec un fond `accent`
  quand il est allumé (T1). L'allumer déclenche **A18**, qui contient les deux avertissements
  d'aujourd'hui *(repris de C)* ; si les listes sont vides, F10 s'ouvre ensuite (comportement
  actuel).
- **Ce que les agents ne touchent pas** : un résumé (« 2 jamais, 3 sensibles ») et [Modifier…] →
  F10.
- **Tous les agents** : nom, personne, droits, dernier appel, pastille « expiré », [Révoquer] →
  A10. « Les agents se créent dans l'app web », avec un lien.
- **[Tout couper…]** → A12, **toujours présent quand l'accès est allumé**, même sans agent : il
  éteint l'accès et oublie les demandes en attente (`confirm.rs`). C'est le geste que B perdait.
  Il est masqué quand l'accès est éteint et qu'il n'y a ni agent ni demande : c'est le cas de la
  capture 27, où l'alerte avoue qu'il n'y a « aucun agent à révoquer ».
- [Voir ce qu'ont fait les agents] → P4, filtre « Agents IA » posé.
- États E20.d à E20.i gardés (listes illisibles, aucun agent, expiré, notice, serveur arrêté,
  aucun appareil).
- **F10 Ce que les agents ne touchent pas** [E20.b] : par appareil, Libre · Sensible · Jamais ;
  propositions appliquées et visibles ; [Annuler] [Enregistrer]. Cette feuille règle le
  débordement du tableau (capture 25).

**P12 Extensions** (nouvelle ; inventaire § 4)
- *Changé le 29/11/2026 (décision d'Hamdi) : toutes les extensions s'activent et se règlent ici,
  sur le Mac ; l'app web ne fait que les montrer. Ce qui suit est la version d'origine.*
- **Bbox** : l'état et « Elle se règle ici, sur ce Mac » → P10.
- **Météo (Open-Meteo)** et **Somfy (cloud TaHoma)** : ce qui sort de la maison, en une phrase ;
  l'état, s'il est lu en interne sans HTTP (« Allumée, relevé à 14:00 », « Connexion expirée »), et
  [Régler dans l'app web]. Elles restent réglées dans l'app web : c'est par personne, avec un mot
  de passe de compte tiers que l'app web ne relit jamais. Le Mac ne fait que les montrer.
- Une Somfy en erreur remonte dans « À faire » et dans le menu *(repris de C)*.

### 3.4 CE MAC

**P13 Ce Mac** [E14 § 6, 7, 8 ; E14.a, E14.b, E14.e]
- **Démarrage et veille** : la case (ou la raison de son absence : démo, app hors de
  /Applications) et une phrase. Le cas du capot fermé passe dans une bulle (?).
- **Sauvegarde** : « Elle se fait dans l'app Ostal : Fichier › Exporter mes données… »,
  avec [Ouvrir l'app Ostal] en option (§ 8).
- **Dépannage** : [Ouvrir le journal technique], [Montrer le dossier des données], la version ; le
  chemin brut des données passe en infobulle ; les pannes courantes sont repliées.
- À l'arrêt, Dépannage passe en tête de page (G24).

### 3.5 Première installation (assistant, sans barre latérale)

Un en-tête fixe « Première installation · étape N sur 4 », et un pied fixe avec les boutons.
L'opération en cours (E01.a à d) remplace le bouton principal par un indicateur et sa phrase ;
l'en-tête d'étape reste.
- **I1 Votre maison** [E02, E04] : trois choix en rangées. [Nouvelle maison] (principal) affiche
  sur place l'avertissement d'E04 ; [J'ai une sauvegarde…] → A13 ; le lien « Essayer avec des
  appareils simulés ». « Avant de commencer » tient en 4 lignes ; « Ce qui sort de ce Mac » est
  replié et **cite Open-Meteo et Somfy** *(repris de B)*. Les états E02.b à E02.h gardent leur
  place ; E02.d affiche [Renoncer à l'import en attente…] → A04.
- **I1b Reprendre une sauvegarde** [E03.a à e] : résumé, cases, et le bouton grisé qui dit pourquoi
  (« Cochez la case pour continuer »). Le remplacement d'une maison s'affiche en `warn`.
- **I2 Votre compte** [E05] : le composant de F6. Sautée si la sauvegarde contient des comptes.
- **I3 Ce Mac** [E06.b, E06.c] : « Lancer à l'ouverture de session », cochée et visible, ou la
  raison de son absence ; la veille en une phrase *(repris de B)*.
- **I4 C'est prêt** [E06.a, E06.d] : « Ostal Server vit dans la barre de menus, ici : » (l'icône
  dessinée), puis la carte de P5 et [Aller à la maison]. La fenêtre passe sur P1, dont la carte
  « À faire » propose déjà : connecter un ordinateur, ajouter un premier appareil, l'iPhone hors
  de la maison. **La fenêtre ne disparaît plus.**

### 3.6 Alertes natives

A01 à A13 sont gardées telles quelles (A13 est le sélecteur de fichier). Il y en a cinq nouvelles,
pour qu'il n'y ait qu'une grammaire :

| id | titre | boutons | déclencheur |
|---|---|---|---|
| A14 | Remplacer le code secret ? | Annuler / Remplacer | P8 ; remplace la confirmation en ligne E12.4.e |
| A15 | Enregistrer les changements ? | Enregistrer / Ne pas enregistrer / Annuler | quitter P3.1 modifiée (barre latérale, menu, « ‹ ») |
| A16 | Faire confiance à tout ce réseau ? | Annuler / Faire confiance | F11, réseau large ou sous-réseau du Mac *(repris de B, C)* |
| A17 | Fermer sans avoir copié le code ? | Annuler / Fermer | F5 *(repris de B)* |
| A18 | Allumer l'accès des agents IA ? | Annuler / Allumer | P11 *(repris de C)* |

La case « Je veux bien remplacer la maison actuelle » (E03.b) reste dans I1b : c'est un choix
saisi avant d'agir, pas une confirmation.

### 3.7 Composants transversaux

| ancien | nouveau |
|---|---|
| C01 spinner plein écran | indicateur dans le bouton principal ou sous l'en-tête d'étape |
| C02 bandeau « migré » | « À faire », niveau *À terminer* |
| C03 bandeau Démonstration | bande de 24 px + F12 (adresse, compte, [Copier le mot de passe], [Ouvrir dans le navigateur]) |
| C04 notice locale | pied de notice fixe ; dans une feuille, dans la feuille ; erreurs qui durent aussi dans « À faire » et le menu |

---

## 4. Le menu de la barre de menus

Règles :
1. **Les lignes d'état sont des éléments actifs**, en couleur normale, et chacune ouvre sa page
   (B4). Pas de sous-menu d'état : le menu reste court *(rejet du menu riche de C)*.
2. **Le format « Sujet : état » ne change jamais**. Un problème ne remplace plus une ligne : il
   monte dans le titre (G12).
3. **40 caractères au plus** par ligne (G17). L'ellipse n'apparaît que si une saisie ou une alerte
   suit (M6).
4. **Un seul schéma de navigation** : les lignes d'état, plus deux sous-menus de tâches, `Ajouter ▸`
   et `Connecter ▸` *(repris de B)*. Le « Aller à ▸ » de 13 entrées de A est abandonné : la
   barre latérale fait ce travail.
5. ⌘, et ⌘Q restent affichés. ⌘, ne marche que menu ouvert (écart déjà assumé) ; ⌘Q marche aussi
   fenêtre au premier plan et pose la même question que « Quitter ».

Icône : 4 formes ; la forme « à regarder » est redessinée (fin du cercle barré, B3), et la
silhouette du serveur se distingue mieux de celle du client (G15) *(ajout)*.

### M-a Tout va bien
```text
La maison va bien                      → P1
Appareils : 8 sur 8 joignables         → P2
Caméras : 3 en service                 → P3
Accès à distance : activé              → P6
Présence : 2 personnes à la maison     → P10   (seulement si une box est reliée)
Agents IA : allumés · 2 agents         → P11   (seulement s'ils sont allumés)
────────────────
Mode de la maison : Présent          ▸ ✓ Présent / Absent : caméras en surveillance / Nuit : … / Vacances : …
────────────────
Ajouter                              ▸ Un appareil… (F1) · Une caméra… (F2) · Un compte… (F6)
Connecter                            ▸ Un ordinateur… (P5) · L'iPhone hors de la maison… (P6 + F4)
────────────────
Ouvrir Ostal Server                    → P1 (ou la page en cours)
Réglages…                         ⌘,   → P13 (ou la dernière page du groupe FOYER)
────────────────
Quitter Ostal Server…             ⌘Q   → A01
```
Valeurs neutres : « Accès à distance : pas configuré » → P6 + F4 ; « Caméras : aucune » → P3 + F2.

### M-b Un point à regarder
```text
Chambre ne répond plus                 → P1
Réessayer « Chambre »                  ← en direct (Hub::retry), le menu reste ouvert, la ligne passe à « Nouvel essai… » (repris de C)
────────────────
Appareils : 7 sur 8 joignables         → P2
(… autres lignes d'état, puis la suite comme M-a)
```
L'action dépend du point : « Réessayer « X » » (appareil) ; « Voir la caméra Garage… » → P3.1 ;
« Voir la détection… » → P3 ; « Voir l'accès à distance… » → P6 (Tailscale déconnecté, Funnel) ;
« Terminer l'accès à distance… » → P6 + F4 à l'étape 2 ; « Relever maintenant » (box qui ne
répond pas, en direct) ; « Donner le nouveau mot de passe… » → P10 + F9 ; « Reconnecter Somfy dans
l'app web… ». Le résultat d'un geste fait dans le menu se lit à sa réouverture, dans la ligne
(« Dernier essai à 14:02 : pas de réponse »), et dans l'infobulle.

### M-c Deux points, ou plus
Titre « 2 points à regarder », puis les deux actions. À partir de 3 : les deux premières actions,
puis « Voir les N points… » → P1 (« À faire »).

### M-d Changement de mode raté (M01.d)
La coche reste sur le mode réel. Le titre devient « Le mode n'a pas pu changer », avec l'action
« Réessayer : passer en Nuit ». L'icône passe à « à regarder », et l'erreur apparaît aussi dans
« À faire ».

### M-e Saisie en cours (nouvel état)
Une première ligne active, « Saisie en cours : Ajouter une caméra », ramène à la feuille. Les
entrées qui changeraient de page (lignes d'état, Ajouter, Connecter, Réglages) sont grisées ; Mode,
« Réessayer « X » » et Quitter restent actifs *(repris de C)*.

### M-f Serveur à l'arrêt (Blocked ou Problem : un seul titre, G21)
```text
Le serveur est à l'arrêt               → P1
L'ancienne app tient les données       (gris : Blocker::short, ou la famille d'erreur)
Réessayer maintenant                   ← en direct (Cmd::Retry), G23
Voir comment le relancer…              → P1
Ouvrir le journal technique
────────────────
Ouvrir Ostal Server
Réglages…                         ⌘,   → P13
────────────────
Quitter Ostal Server…             ⌘Q
```
Le mode, Ajouter et Connecter en sont absents.

### M-g Autres états
| état | titre | action | reste |
|---|---|---|---|
| Démarrage ou arrêt en cours | « Démarrage en cours… » / « Arrêt en cours… » | aucune | Ouvrir, Quitter |
| Configuration à terminer (NeedsSetup) | « Installation à terminer » + « Il reste : votre compte » | « Reprendre l'installation… » → I à l'étape | Quitter |
| Démonstration | « Démonstration : appareils simulés » en tête | selon l'état | « Accès à la démonstration… » (F12) ; « Quitter la démonstration », sans ellipse ni alerte (comme aujourd'hui) |

---

## 5. Correspondance ancien → nouveau

| ancien (inventaire) | nouvel emplacement | note |
|---|---|---|
| Barre d'onglets (§ 0) | barre latérale (13 entrées) | |
| E01.a à d | indicateur dans l'assistant (pied ou sous l'en-tête) | l'en-tête d'étape reste |
| E02.a à h | I1 ; E02.d → A04 | « Avant de commencer » raccourci ; Open-Meteo et Somfy cités |
| E03.a à e | I1b | raison du bouton grisé écrite |
| E04 | I1, choix « Nouvelle maison » déplié | une page de moins |
| E05.a à d | I2 (composant de F6) | erreur sous le champ en faute |
| E06.a, E06.d | I4 → P1 et sa carte « À faire » | « Terminer » ne cache plus la fenêtre |
| E06.b, E06.c | I3 | case visible, ou sa raison |
| E07.a, b | P1 (titre, À faire, État, Mode) | rangées sans bouton ; un seul bouton principal |
| E07.c | P1 À faire (*À régler*) | |
| E07.d | P1 À faire (*Suggestion*) ; P2 et P3 état vide | |
| E07.e (9 variantes) | P1 rangée ; P6 ; À faire → F4 à l'étape | Funnel en rouge |
| E07.f (4 variantes) | P1 rangée ; P10 ; À faire → F9 | |
| E07.g, h | P1, indicateur ; I à l'étape | |
| E07.i, j | P1 « Pourquoi, et quoi faire », titre unique, étapes | « Réessayer » aussi dans le menu |
| Carte Mode d'E07 | P1, contrôle segmenté et origine du mode | |
| Pli « Que voulez-vous faire ? » | supprimé. Ordinateur → P5 ; iPhone → P6 + F4 ; appareil → F1 ; caméra → F2 ; mot de passe → P9.1 + F7 ; panne → P13 Dépannage | les quatre premiers aussi en suggestions et dans Ajouter ▸ / Connecter ▸ |
| E08.a | entrée Appareils grisée | carte d'impasse supprimée |
| E08.b à f, h | P2 | une colonne, nom entier, une source d'état |
| E08.g | F1 | |
| E09.a | entrée Caméras grisée | |
| E09.b à f | P3 ; grille caméras × modes | |
| E10.a, d, e, g | F2 | test toujours fait |
| E10.b, c, f, h | P3.1 | pied fixe, ordre HIG |
| Pli Aide Aqara | lien « Où trouver l'adresse… » sous le champ | |
| Pied `BACKUP_NOTE` | « En savoir plus » de P3.1 | plus de pied permanent |
| E10 « Supprimer cette caméra… » | P3.1 → A06 | |
| E11.a à e | P3.2 + F3 | Haiku par défaut, plafond en dollars, enregistrement immédiat |
| E12 (accordéon) | P5 à P8 | plus de pli exclusif |
| E12.1 | P5 (et I4) | ordinateurs connectés, code court |
| E12.2.a à j | P6 + F4 | |
| E12.3 | P7 | |
| E12.4.a, b, d | P8 | fausse étape supprimée |
| E12.4.c | F5 (+ A17) | le code ne peut plus se perdre |
| E12.4.e | A14 | |
| E12.4.f | notice de P8 | |
| E12.4 étape 3 (tableau) | P8, pli « Configuration à la main » | |
| E12, serveur arrêté | entrées ACCÈS grisées | |
| E13.a à d | P4 Historique | 30 jours, Tout, deux lignes par entrée |
| E14 page d'accueil | supprimée | |
| E14 § 1, 2, 3 | P9, P10, P11 | |
| E14 § 4, § 5 ; E14.c, d | P6 pli Avancé → F11 (+ A16) | avertissement en tête |
| E14 § 6, 7, 8 ; E14.e | P13 | |
| E14.a, b | entrées grisées au lieu de disparaître | |
| E15.a à e | P9 | |
| E16 | F6 | |
| E17.a, c, d, f, g, h | P9.1 | |
| E17.b | F7 | |
| E17.e | P9.1 (lecture + Changer…) et F8 | |
| E18 | P9.2 | |
| E19.a, c | F9 | |
| E19.b, d, e, g, h ; case « mode selon la présence » | P10 | |
| E19.f | F8 | |
| E20.a, c à i | P11 | « Tout couper » gardé même sans agent |
| E20.b | F10 | |
| A01 à A13 | inchangées (A04 en I1, A13 en I1) | |
| (nouvelles) | A14 à A18 | une seule grammaire |
| M01.a | M-a | lignes actives, Ajouter ▸, Connecter ▸ |
| M01.b | M-b, M-c | une action par point, réessai en direct |
| M01.c | M-g Démonstration | |
| M01.d | M-d | l'échec devient visible |
| M02 | sous-menu Mode, avec l'effet de chaque mode | |
| M03 (Blocked, Problem, NeedsSetup, Starting, Stopping) | M-f, M-g | titre unique pour l'arrêt |
| C01 à C04 | § 3.7 | |
| § 4 Météo, Somfy | P12 (interrupteur, état, feuilles de réglage), I1 « Ce qui sort de ce Mac » | réglées sur le Mac (changé le 29/11/2026) |
| § 4 Bbox | P10 + F9 ; rappel dans P12 | seulement sur le Mac |
| § 4 Sauvegarde, pilotage, création d'agents, abonnement push, raccourcis par personne | une ligne et un lien dans P13, P2, P11, P7, P8 | |
| § 4 Mon téléphone | F8 (Mac) et app web | doublon assumé, dit en une ligne |
| Surfaces externes | console Anthropic (F3), Tailscale (F4), guide Raccourcis (P8), navigateur (P6, F12), journal et Finder (P13, M-f) | inchangées |

**Aucune fonction ne sort de l'app du Mac.** Deux écrans disparaissent sans perte : la page
d'accueil des Réglages et la carte « Le serveur ne tourne pas » des onglets.

---

## 6. Les six parcours

**Convention de comptage** (la même avant et après) : 1 clic = un clic sur l'icône, sur une entrée
du menu, sur un bouton, sur une rangée, une case ou un onglet. **Ouvrir un sous-menu compte pour
1**, même au survol. La saisie au clavier (S) et le défilement (D) sont notés à part. Les gestes
sur l'iPhone et les attentes automatiques ne comptent pas. Les chiffres « avant » sont recalculés
d'après le graphe de navigation de l'inventaire (§ 3).

### 6.1 Savoir si tout va bien
| | chemin | clics |
|---|---|---|
| Avant | Regarder l'icône. Clic sur l'icône : l'état est écrit en gris désactivé, et le problème remplace une ligne. Fenêtre : icône → « Ouvrir Ostal Server… » → défiler pour voir la carte Mode et le reste. | 0 / 1 / 2 + D |
| Après | Regarder l'icône (sans cercle barré). Clic : le titre nomme le problème, en couleur normale, et toutes les lignes sont là. Fenêtre : icône → « Ouvrir Ostal Server » ; l'état reste en tête de la barre latérale, et la fenêtre plus haute évite le défilement. | 0 / 1 / 2 |

### 6.2 Réparer un appareil injoignable (un premier essai)
| | chemin | clics |
|---|---|---|
| Avant | Icône → « Voir l'appareil injoignable… » → (onglet Appareils) « Réessayer ». Aucun retour visible. Un second problème n'a pas d'entrée : + 1 clic d'onglet. | 3 (4 pour le second) |
| Après, depuis le menu | Icône → « Réessayer « Chambre » » ; la ligne passe à « Nouvel essai… », puis l'icône repasse au vert ou la ligne dit « pas de réponse ». | **2** (2 pour le second) |
| Après, depuis la fenêtre | Icône → « Appareils : 7 sur 8 » → [Réessayer], avec le retour dans la ligne et le conseil sur la pile. | 3 |

### 6.3 Ajouter un appareil
| | chemin | clics |
|---|---|---|
| Avant | Icône → « Ouvrir Ostal Server… » → onglet Appareils → D → déplier « Ajouter un appareil » → lire → ouvrir l'app Ostal à la main. | 4 + D |
| Après | Icône → « Ajouter ▸ » → « Un appareil… » (F1). Avec l'option « Ouvrir l'app Ostal » : + 1. Depuis la suggestion d'« À faire » : 1 clic, fenêtre ouverte. | **3**, 0 D (4 avec l'ouverture du client) |

### 6.4 Ajouter une caméra
| | chemin | clics |
|---|---|---|
| Avant | Icône → « Caméras… » → « Ajouter une caméra… » → S ×5 → liste Emplacement → D ×2 → « Tester » (facultatif, souvent sauté) → « Enregistrer ». | 6 + 5 S + 2 D (5 sans test) |
| Après | Icône → « Ajouter ▸ » → « Une caméra… » → S ×4 → [Tester et continuer] → Emplacement → [Ajouter]. | **6** + 4 S, 0 D, test toujours fait |

Pas de clic gagné. On gagne la certitude que la caméra répond, des boutons toujours visibles, et
la fin de l'exemple pris pour une valeur.

### 6.5 Permettre l'accès depuis l'iPhone hors de la maison
Hypothèse : Tailscale est installé et connecté sur le Mac et sur l'iPhone.
| | chemin | clics |
|---|---|---|
| Avant | Icône → « Connecter un Mac ou un iPhone… » → (le pli ordinateur est ouvert) pli iPhone → « Activer l'accès à distance » → « Copier » → coller sur l'iPhone. | 5 + 1 S (iPhone) |
| Avant, autorisation à donner | … → « Ouvrir la page d'autorisation » → accepter dans le navigateur → revenir dans la fenêtre → « C'est fait, activer » → « Copier ». | 8 et plus |
| Après | Icône → « Accès à distance : pas configuré » (P6 et F4 ouverts à la bonne étape) → [Activer] → [Copier]. | **4** + 1 S |
| Après, autorisation à donner | … → [Ouvrir la page d'autorisation] → accepter → [C'est fait, vérifier] (sans clic si la relecture est acceptée) → [Copier]. | **6** (5 avec la relecture) |
| Après, avec le code QR (option) | Icône → ligne → [Activer] → scan sur l'iPhone. | **3**, 0 S |

### 6.6 Première installation, jusqu'au premier appareil
Hypothèse : nouvelle maison, app dans /Applications.
| | chemin | clics |
|---|---|---|
| Avant | (la fenêtre s'ouvre seule) D → « Créer une nouvelle maison… » → « Créer une nouvelle maison » → S ×3 → « Créer le compte » → « Terminer » (**la fenêtre disparaît**) → retrouver l'icône → « Ouvrir Ostal Server… » → onglet Appareils → D → déplier « Ajouter un appareil ». | 8 + 3 S + 2 D, une impasse |
| Après | (la fenêtre s'ouvre seule) [Nouvelle maison] → [Créer la maison] (avertissement sur place) → S ×4 → [Créer le compte] → I3 [Continuer] → I4 [Aller à la maison] → « À faire » : « Ajouter un premier appareil » (F1). | **6** + 4 S, 0 D, aucune impasse |

| Parcours | Avant | Après |
|---|---|---|
| 1 Tout va bien ? | 0 / 1 (illisible) / 2 + D | 0 / 1 / 2 |
| 2 Appareil injoignable | 3 (sans retour) | 2 (menu) ou 3 (fenêtre), avec retour |
| 3 Ajouter un appareil | 4 + D | 3 |
| 4 Ajouter une caméra | 6 + 2 D, test facultatif | 6, test toujours fait |
| 5 iPhone hors de la maison | 5 (8 et plus avec l'autorisation) | 4 (6 ; 3 avec le code QR) |
| 6 Installation → 1er appareil | 8 + 2 D, une impasse | 6, sans impasse |

---

## 7. Risques et coûts de mise en œuvre en egui

L'interface fait environ 6 000 lignes (`ui.rs`, `ui/pages.rs`, `ui/widgets.rs`, sept `*_ui.rs`).
La logique (`overview.rs`, `controller.rs`, `confirm.rs`, le serveur) ne change que par ajouts.
Estimations en jours, tests compris. Le total de A (≈ 18 j) est **réestimé** avec ce qui a été
repris de B et C.

| lot | contenu | jours | risque |
|---|---|---|---|
| 0 Destinations | `Tab` → `Dest` (page, section, feuille), une seule fonction d'ouverture pour le menu, les liens et `--open` (anciens noms gardés en alias) | 1,5 | Moyen : `Tab` est partagé par `overview.rs`, `menu.rs` et leurs tests |
| 1 Squelette | `SidePanel::left`, en-tête de page, pied de notice, 780 × 640 à hauteur réglable, entrées grisées, bande de démo, ⌘1 à ⌘9 | 1,5 | Faible ; mesures de débordement de la démo à refaire |
| 2 Feuilles | composant unique sur `egui::Modal` (0.37), sans ombre, voile en aplat, Entrée et Échap, refus de fermer une saisie commencée, A15 | 1,5 | Moyen : focus clavier à la main ; une alerte `rfd` posée sur une feuille est à vérifier |
| 3 Menu | lignes actives, deux actions au plus, réessai et « Relever » en direct (lancés en tâche), Ajouter ▸ / Connecter ▸, effet des modes, M-d, M-e, M-f | 2 | Moyen : identifiants stables, reconstruction différée, nombre de lignes variable |
| 4 « À faire » | trois niveaux dans `overview.rs` (sans interface, testé), « Plus tard » pour la session | 1,5 | Faible |
| 5 MAISON | P1, P2 + F1, P3 + grille + P3.1 + F2 + P3.2 + F3, P4 (deux lignes, périodes, recherche) | 5 | Moyen : l'état de `cameras_ui.rs` doit servir à la feuille et à la fiche |
| 6 ACCÈS | P5 (ordinateurs connectés, code court), P6 + F4 + F11 + A16, P7, P8 + F5 + A14 + A17 | 3 | Faible à moyen |
| 7 FOYER et Ce Mac | P9 à P13, F6 à F10, A18, page Extensions (état lu en interne, sans HTTP) | 3 | Faible : surtout du déplacement |
| 8 Installation | I1 à I4, E04 fondu dans I1, fin sur P1 | 1,5 | Faible |
| 9 Contrôles et icône | contour `control_line` à 3:1, vrai interrupteur, nouvelle forme « à regarder » | 1 | Faible, mais touche `ostal-theme` et `tokens.json`, donc le client : ticket du design system |
| 10 Arrêt | titre unique (rendu seul), étapes, cause par famille pour Problem | 1 | Ne jamais promettre une cause inconnue |
| 11 Captures et docs | refaire les 58 captures et les états jamais capturés ; réécrire `docs/ux-serveur.md` | 1,5 | Aucun |
| **Socle** | | **≈ 24** | |

C'est plus que les 20 jours du résumé. Pour revenir à **≈ 20 jours**, le lot 5 garde la grille
caméras × modes pour une seconde passe (− 1,5 j), le lot 10 garde le titre unique et les étapes
mais reporte la cause par famille (− 1 j), et le lot 4 se limite à deux niveaux (− 1 j), pour
≈ 20,5 j.
**Options (≈ 6 j)** : la grille, la cause par famille et le troisième niveau reportés (3,5 j),
la relecture de Tailscale (0,5 j), le code QR (0,5 j), « Ouvrir l'app Ostal » (0,5 j), les
notifications système à l'arrêt inattendu (1 j, passerelle AppKit à faire valider).

Risques transversaux :
- **Régressions à l'aveugle** : sur 157 états recensés, environ 38 sont capturés. Avant le lot 5,
  il faut des cibles `--open` qui montrent en démonstration les états d'erreur et de chargement.
- **Écart avec le client** (principe 7) : la barre latérale crée deux grammaires de navigation dans
  la même famille d'apps. C'est la décision du résumé.
- **Menu actif** : les actions en direct (`Hub::retry`, relever la box, `Cmd::Retry`) ne doivent
  pas bloquer le fil du menu.
- **Accessibilité** : AccessKit expose peu de chose ; le clavier (Tab, Entrée, Échap, flèches dans
  la barre latérale) est à écrire.
- **Largeur** : « iPhone et accès à distance » doit tenir dans 184 px en 13 px, avec la pastille ;
  sinon, « Accès à distance ».

---

## 8. Décisions

**LA décision structurante (difficile à défaire)** : adopter une fenêtre à **barre latérale de
780 px de large** (hauteur réglable), au lieu des 6 onglets de 640 px. On abandonne ainsi les
onglets `theme::tab` que partage le client : le principe 7 devient « mêmes tokens, autre
navigation ».

**L'alternative crédible** : l'architecture B. On reste à 640 px, sans barre de navigation, avec
Maison et Historique, et toutes les configurations en assistants. Plus guidée, mais environ 1,4 fois
plus chère et moins proche des Réglages Système.

**À valider aussi (réversible, hors du socle)** :
1. Relire `tailscale status` toutes les 5 s, en lecture seule, tant que F4 attend une étape (10 min
   au plus). Cela contredit « Rien ne le relit en boucle » de `docs/ux-serveur.md`.
2. Un code QR de l'adresse dans F4 : il faut une crate, absente de `Cargo.lock`.
3. [Ouvrir l'app Ostal] dans F1 et P13 : une nouvelle entrée dans la liste fermée de
   `system::open_url`.
4. ~~Garder Météo et Somfy réglées dans l'app web, le Mac ne faisant que les montrer.~~
   **Inversé** (décision d'Hamdi, 29/11/2026) : toutes les extensions s'activent et se règlent
   dans Ostal Server, sur le Mac ; l'app web ne fait que les montrer (voir `ecarts.md`).
