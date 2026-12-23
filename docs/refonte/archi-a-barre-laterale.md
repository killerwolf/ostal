# Ostal Server : architecture A, « barre latérale »

Angle : une app macOS native. Une fenêtre à barre latérale (comme Réglages Système), le menu de la
barre de menus comme tableau de bord minimal, et chaque tâche rare dans une feuille guidée.

Sources : `inventaire.md` (identifiants E, A, M, C), les quatre audits, `docs/ux-serveur.md`,
`design/tokens.json`, `crates/server-app/Cargo.toml` (eframe 0.37, muda 0.21, tray-icon 0.26, rfd
0.17). Aucun code n'a été modifié, aucune app lancée.

Trois décisions demandent l'accord d'Hamdi ; elles sont marquées **[à décider]** et reprises en
fin de document.

---

## 1. Principes

Les huit principes de `docs/ux-serveur.md` restent le socle. Quatre sont gardés tels quels,
quatre sont modifiés, quatre sont ajoutés.

| n° | Principe | Sort | Pourquoi |
|---|---|---|---|
| 1 | Une question d'abord : « est-ce que tout va bien ? » | **Gardé, étendu** | Le calcul (`overview.rs`) ne bouge pas. Deux changements de rendu : dans le menu, l'état n'est plus en gris désactivé (audit B4) ; dans la fenêtre, l'état reste visible sur toutes les pages, en tête de la barre latérale. |
| 2 | Une seule action quand quelque chose ne va pas | **Modifié** | Le titre du menu nomme le problème (« La caméra Garage est injoignable ») au lieu de le compter. Une action par point à regarder, deux au plus, puis « Voir les N points… » (audit G16 : le deuxième problème n'avait aucune entrée). Dans la fenêtre : un seul bouton principal par écran (audit B1, B2). |
| 3 | Ce qui n'est pas configuré n'est pas une panne | **Gardé** | Étendu au style : neutre pour « pas configuré », « facultatif », « absent en démonstration » (audit : « détection absente » en rouge). |
| 4 | Les tâches rares sont guidées pas à pas, dans la fenêtre | **Modifié** | Guidées **dans une feuille**, au-dessus de la page, qui reste visible derrière. La page ne porte plus la notice : elle montre l'état et un bouton. Corollaire : une phrase par réglage, le reste derrière « En savoir plus » (audits T2 : 14 lignes avant le premier interrupteur). |
| 5 | Les mots de l'utilisateur | **Gardé** | Avec un lexique unique (« agents IA », « Révoquer » pour un accès, « Supprimer » pour un objet, « Délier » pour la box). |
| 6 | Aucun secret affiché | **Gardé, durci** | Le mot de passe de la démonstration n'est plus écrit dans un bandeau (bouton « Copier »). Le code secret s'affiche dans une feuille modale qui ne se ferme que par « C'est copié » : il ne peut plus se perdre en changeant de page. |
| 7 | Le même aspect que le client | **Modifié** | Tokens, aplats à trait fin, ni ombre ni animation : gardés. Deux écarts assumés : la navigation est une barre latérale et non les onglets `theme::tab` (une app de réglages n'est pas une app de pilotage) ; les contrôles reçoivent un contour à 3:1 (audit T1, bloquant). |
| 8 | Le menu ne jette jamais une saisie | **Étendu** | **Rien** ne jette une saisie : ni le menu, ni la barre latérale, ni la croix rouge. Une feuille est modale ; une page modifiée demande « Enregistrer les changements ? ». Fin des deux règles opposées (inventaire, point saillant 1). |
| 9 | **On arrive toujours au bon endroit** | Ajouté | Une destination = page + section + feuille éventuelle. Tout lien (menu, vue d'ensemble, renvoi dans un texte) porte sa destination complète. Fin de « Utiliser l'iPhone… » qui ouvrait le mauvais pli, et des renvois « dans Réglages › Présence » sans lien. |
| 10 | **Un sujet, un endroit, toujours visible** | Ajouté | La barre latérale liste tous les sujets, avec une pastille quand l'un demande un coup d'œil. Plus de page d'accueil intermédiaire (Réglages), plus de pli exclusif (Connexion), plus de sous-page qui masque la navigation. Deux niveaux au plus : page, puis fiche. |
| 11 | **Une seule grammaire par geste** | Ajouté | Saisir = feuille. Détruire ou révoquer = alerte native (Annuler par défaut). Boutons en bas à droite : Annuler, puis l'action principale, déclenchée par Entrée ; Échap annule. |
| 12 | **Ce qui se règle ailleurs est dit, avec un lien** | Ajouté | Météo et Somfy (app web), sauvegarde et ajout d'appareil (app Ostal), création d'agents (app web) : la page concernée le dit en une ligne et propose d'ouvrir le bon endroit. |

---

## 2. La fenêtre

### 2.1 Taille

**780 × 640, hauteur redimensionnable de 560 à 900, largeur fixe.**

- Barre latérale de 184 px + contenu de 596 px. Les cartes actuelles sont dessinées pour 600 px
  utiles (640 moins les marges) : elles se réemploient sans être redessinées.
- 640 de large ne suffit pas : avec une barre latérale, il resterait 456 px, et les tableaux
  (Activité, listes des agents, modes des caméras) débordent déjà à 600.
- La hauteur libre règle le défaut « contenu coupé sans signe de défilement » sur les pages
  longues (Activité, fiche de caméra). 640 par défaut tient sur un écran de 1280 × 800.
- La largeur reste fixe pour garder une seule mise en page à tester (aujourd'hui tout est fixe).

### 2.2 Squelette

```text
┌──────────────────────┬────────────────────────────────────────────────────────┐
│ ● La maison va bien  │  Titre de la page                    [Action principale]│
│                      │  Une phrase d'état                                      │
│ MAISON               │ ────────────────────────────────────────────────────── │
│ ▌Vue d'ensemble      │                                                        │
│  Appareils        ①  │   contenu (défile seul ; la barre latérale ne défile   │
│  Caméras             │   pas)                                                 │
│  Activité            │                                                        │
│ ACCÈS                │                                                        │
│  Ordinateurs         │                                                        │
│  Accès à distance    │                                                        │
│  Notifications       │                                                        │
│  Modes automatiques  │                                                        │
│ RÉGLAGES             │                                                        │
│  Comptes             │                                                        │
│  Présence            │                                                        │
│  Agents IA           │ ────────────────────────────────────────────────────── │
│  Extensions          │  notice : « Compte créé. »  ou  erreur + [Réessayer] ✕ │
│  Général             │  (pied fixe, seulement s'il y a quelque chose à dire)  │
│                      │                                                        │
│ Démonstration [Infos]│                                                        │
└──────────────────────┴────────────────────────────────────────────────────────┘
```

- **En-tête de la barre latérale** : la pastille d'état et le titre du résumé (les mêmes que le
  menu). Un clic mène à la Vue d'ensemble. Visible depuis toutes les pages.
- **13 entrées en 3 groupes**, 28 px chacune : environ 450 px, sans défilement à 560 de haut.
- **Sélection** : fond `surface_alt` et barre `accent` de 2 px à gauche. Pas l'aplat bleu plein,
  qui se lit comme un bouton principal (audit HIG).
- **Pastille** à droite d'une entrée : le nombre de points à regarder de ce sujet (appareils
  injoignables, caméras injoignables, accès à distance à terminer, box en erreur). « Agents IA »
  porte un point `lueur` quand ils sont allumés : on voit sans ouvrir si le réglage de sécurité
  est actif.
- **Pied de la barre latérale** : la démonstration (C03) y tient en une ligne.
- **En-tête de page** : titre, une phrase d'état, et à droite l'action principale de la page
  (« Ajouter un appareil… », « Ajouter une caméra… », « Ajouter un compte… »). Jamais deux.
- **Fiche** (deuxième niveau) : le titre devient « ‹ Caméras   Garage ». La barre latérale reste,
  l'entrée parente reste sélectionnée. Pas de troisième niveau.
- **Feuille** : panneau centré de 520 px de large (hauteur selon le contenu, 560 au plus), posé
  sur un voile ; la page reste visible derrière. Titre, « Étape 2 sur 3 » s'il y a lieu, corps,
  pied fixe avec les boutons à droite. Pas d'animation de descente : conforme au design system.
- **Serveur à l'arrêt** : les entrées qui ont besoin du serveur sont grisées et ne se cliquent
  pas ; la Vue d'ensemble devient la page « Pourquoi, et quoi faire ». La carte d'impasse répétée
  sur trois onglets disparaît (audit G18).
- **Première installation** : pas de barre latérale, un assistant en pleine fenêtre.

---

## 3. Arborescence complète

`P` page, `P.x` fiche (deuxième niveau), `F` feuille, `A` alerte native. Entre crochets : ce que
contient l'ancien écran.

### 3.1 Groupe MAISON

**P1 Vue d'ensemble** [E07]
- Titre : la phrase du résumé. S'il y a un seul point à regarder, le titre le nomme.
- Carte **À regarder** (seulement s'il y en a) : une ligne par point, avec son bouton. Le premier
  est le bouton principal de la page. Reçoit aussi « Ancienne application détectée » (E07.c) et
  « Supprimez l'ancienne application Matter Home Server » (C02).
- Carte **État** : Appareils, Caméras, Accès à distance, Présence, Agents IA. Chaque ligne est
  cliquable en entier (chevron), sans bouton : fin des quatre boutons « Voir » identiques.
- Carte **Mode de la maison** : quatre choix et la phrase d'effet.
- Carte **Pour commencer** : voir 3.5. Remplace le pli « Que voulez-vous faire ? » (les six liens
  sont replacés dans le tableau de la section 5).
- Variantes serveur absent : démarrage ou arrêt en cours (spinner) ; **à l'arrêt** : cause en
  une phrase, marche à suivre en étapes numérotées, commandes copiables, **Réessayer maintenant**
  (bouton principal), « Ouvrir le journal ».

**P2 Appareils** [E08]
- En-tête : « 8 appareils, tous joignables » · bouton **Ajouter un appareil…** → F1.
- Carte **Injoignables en ce moment** : nom, « ne répond plus depuis 2 h (01:06) »,
  **Réessayer** avec retour dans la ligne (essai en cours, puis « toujours injoignable » ou la
  ligne disparaît). Conseil en une phrase.
- Liste par pièce : seul un problème s'écrit (un point orange), le mot « joignable » n'est plus
  répété ; le nom prend toute la largeur (fin du nom coupé).
- Pied : « Pour piloter vos appareils : l'app Ostal. » (principe 12).
- **F1 Ajouter un appareil** : les trois étapes en liste numérotée simple, la précaution sur la
  pile dans l'étape 2, « dans l'app Ostal, pas ici » à l'étape 3. Bouton **Fermer**.
  Option **[à décider]** : un bouton « Ouvrir Ostal » si l'app est sur ce Mac.

**P3 Caméras** [E09]
- En-tête : « 3 caméras, 2 en service » · bouton **Ajouter une caméra…** → F2.
- Carte **Vos caméras** : une ligne par caméra, cliquable → P3.1. Seul un problème s'écrit.
- Carte **Détection** : état en une ligne.
- Ligne **Descriptions par IA** : « Éteintes » / « Allumées · 12 aujourd'hui » → P3.2.
- **P3.1 Fiche d'une caméra** [E10 en modification] : sections État (avec **Tester**),
  Connexion (nom, adresses, identifiant, mot de passe « enregistré » · Changer · Effacer),
  Emplacement et modes, Détection, « Limiter à une partie de l'image (avancé) ». Pied fixe :
  **Supprimer cette caméra…** à gauche (→ A06) ; **Annuler les changements** · **Enregistrer**
  à droite. La note sur la sauvegarde (ancien pied de fenêtre) passe dans « En savoir plus ».
- **F2 Ajouter une caméra** [E10 en ajout], deux étapes :
  1. *Adresse* : nom, adresse vidéo, lien « Où trouver l'adresse de ma caméra ? » (aide Aqara),
     nom d'utilisateur et mot de passe, adresse légère (facultative, repliée). Exemples sous les
     champs, plus dedans. Bouton **Tester et continuer** : le test se lance tout seul (E10.d),
     son résultat s'affiche sous chaque adresse (E10.e). En cas d'échec : **Corriger** ou
     « Continuer quand même ».
  2. *Emplacement et modes* : l'emplacement préremplit les quatre modes. Bouton **Ajouter**.
  La détection garde ses réglages par défaut ; elle se règle ensuite dans la fiche.
- **P3.2 Descriptions par IA** [E11] : interrupteur en tête, état, puis réglages (modèle,
  caméras, ce qui est décrit, plafond). Sans clé : un seul bouton **Ajouter la clé Anthropic…**.
  - **F3 Clé Anthropic** : « Ouvrir la console Anthropic », champ masqué, **Enregistrer la clé**.
  - « Retirer la clé… » → A07.

**P4 Activité** [E13]
- Filtres sur une ligne (Personne, Période, Source), mémorisés tant que l'app tourne.
- Tableau Heure · Qui · Depuis · Quoi ; « Quoi » prend la largeur restante et passe à la ligne.
- Reste lisible serveur à l'arrêt.
- Arrivée possible avec un filtre : « Voir ce qu'ont fait les agents » depuis P11.

### 3.2 Groupe ACCÈS

L'onglet Connexion était un accordéon exclusif de quatre plis. Chaque pli devient une page :
plus de pli fermé de force, plus de renvoi « ci-dessus ».

**P5 Ordinateurs** [E12.1]
- « Pour connecter un Mac de la maison » : les quatre étapes, l'adresse et le code de
  vérification, chacun avec **Copier**. Lien « Mot de passe oublié ? » → P9, fiche du compte.
- La même carte sert à l'étape 3 de la première installation.

**P6 Accès à distance** [E12.2, E14 § 4 Adresse publique, E14 § 5 Relais de confiance]
- En-tête : l'état en une ligne (les neuf variantes de E07.e) · bouton principal selon l'état :
  **Activer l'accès à distance…** → F4 ; « Terminer… » → F4 à l'étape 2 ; activé : l'adresse à
  ouvrir sur l'iPhone, **Copier**, « Ouvrir dans le navigateur de ce Mac », et
  **Désactiver l'accès à distance**.
- Danger Funnel : bandeau `error` en tête de page, et pastille dans la barre latérale.
- Pli **Avancé** : Adresse publique (champ, Enregistrer, Effacer) et Relais de confiance (champ,
  Enregistrer, Aucun relais, « Actuellement : … »). Réglages d'expert, sortis de Réglages où ils
  étaient au niveau des comptes.
- **F4 Activer l'accès à distance**, quatre étapes avec leur état : Tailscale sur ce Mac
  (E12.2.a à d), Activer (E12.2.e à j), Tailscale sur l'iPhone, Ouvrir Ostal dans Safari
  (adresse, Copier). Tant que la feuille est ouverte et qu'une étape attend l'utilisateur, l'état
  de Tailscale est relu tout seul (lecture seule, bornée) **[à décider]** ; « C'est fait,
  vérifier » reste en secours. Option : un code QR de l'adresse **[à décider]**.

**P7 Notifications** [E12.3]
- Interrupteur d'envoi, liste des appareils abonnés avec « Révoquer… » → A05.
- « L'abonnement se fait dans l'app web, sur l'iPhone » ; si l'accès à distance manque, un lien
  → P6.

**P8 Modes automatiques** [E12.4]
- Chemin simple d'abord : « Chaque personne installe ses raccourcis depuis l'app web. »
- **Code secret** : « en service » / « aucun » · **Créer le code secret…** → F5 ;
  « Créer un nouveau code… » → A14 puis F5 ; « Supprimer le code… » → A02.
- Jeton de lecture du widget : « Révoquer… » → A03.
- Pli **À la main dans Raccourcis** : le tableau URL, Méthode, En-tête, Corps, « Copier l'URL »,
  « Ouvrir le guide illustré ».
- La fausse étape « Accès à distance activé » disparaît. Si l'accès manque, une ligne le dit :
  « Il faut d'abord l'accès à distance. » avec un lien → P6.
- **F5 Votre code secret** : le code, **Copier**, la règle (« affiché une seule fois »), un seul
  bouton **C'est copié**. Fermer la fenêtre ne ferme pas la feuille : on la retrouve en rouvrant.

### 3.3 Groupe RÉGLAGES

La page d'accueil des Réglages (E14, huit cartes sur trois écrans) disparaît : ses sections sont
des entrées de la barre latérale.

**P9 Comptes** [E15]
- En-tête : « 3 comptes » · **Ajouter un compte…** → F6. Lignes cliquables → P9.1.
  Lien « Toutes les connexions (N) » → P9.2.
- **P9.1 Fiche d'un compte** [E17] : Connexions ouvertes (« Couper » → A09), Téléphone relié
  (« Changer… » → F8 ; sans box : lien → P10), Mot de passe (**Changer le mot de passe…** → F7),
  « Désactiver le compte… » → A08 ou « Réactiver le compte ».
- **P9.2 Toutes les connexions** [E18].
- **F6 Ajouter un compte** [E16] : le même formulaire qu'à l'installation, une erreur sous le
  champ en faute.
- **F7 Nouveau mot de passe** [E17.b].
- **F8 Téléphone de X** [E17.e, E19.f] : liste à choix unique, Annuler · Enregistrer. La même
  feuille sert à « À qui est ce téléphone ? » dans P10.

**P10 Présence** [E19]
- **Box de la maison** : état · **Relier la box…** → F9, ou « Changer le mot de passe… » → F9,
  « Délier la box… » → A11, « Relever maintenant ».
- Interrupteur **Changer le mode selon la présence**, et « qui est là ».
- **Téléphones reliés** (« Changer… » → F8) et **Téléphones libres** (« Attribuer… » → F8).
- **F9 Relier la box** [E19.a, E19.c] : adresse, mot de passe d'administration, **Relier**.

**P11 Agents IA** [E20]
- Interrupteur **Autoriser les agents IA** en tête, la conséquence en une phrase, « À savoir
  avant d'allumer » derrière « En savoir plus ». **Tout couper** → A12.
- **Ce que les agents ne touchent pas** : résumé (« 2 jamais, 3 sensibles ») ·
  **Régler les listes…** → F10.
- **Tous les agents** : « Révoquer » → A10. « Les agents se créent dans l'app web. »
- Lien **Voir ce qu'ont fait les agents** → P4, filtre « Agents IA » déjà posé.
- **F10 Ce que les agents ne touchent pas** [E20.b] : tableau Appareil · Jamais · Sensible,
  « Cocher les propositions », Annuler · Enregistrer. Allumer avec des listes vides ouvre F10.

**P12 Extensions** (nouvelle page ; inventaire § 4)
- **Bbox** : état, « Elle se règle ici, sur ce Mac » → P10.
- **Météo (Open-Meteo)** et **Somfy (cloud Overkiz)** : une phrase sur ce qui sort de la maison,
  « Elles se règlent dans l'app web » · **Ouvrir l'app web** (le bouton « Essayer sur ce Mac »
  existant). Leur état n'est affiché que si le serveur le donne déjà à l'app ; sinon, texte seul.
- Elles restent réglées dans l'app web : c'est par personne et cela demande un mot de passe de
  compte tiers. La page comble le silence relevé par l'inventaire (point saillant 6).

**P13 Général** [E14 § 6, 7, 8]
- **Démarrage et veille** : la case de lancement à l'ouverture de session, la note de veille.
- **Sauvegarde** : « Elle se fait dans l'app Ostal : Fichier › Exporter mes données… »
- **Dépannage** : Ouvrir le journal, Montrer le dossier des données, Version, Données ; les
  trois pannes courantes repliées.
- Seule page de réglages utilisable serveur à l'arrêt (avec P4).

### 3.4 Première installation (assistant, sans barre latérale)

Un en-tête fixe « Première installation · étape N sur 3 », un pied fixe avec les boutons.

- **I1 Votre maison** [E02, E04] : trois choix (reprendre une sauvegarde, nouvelle maison,
  essayer avec des appareils simulés). Choisir « nouvelle maison » affiche l'avertissement de
  E04 sur place, puis **Créer la maison**. « Avant de commencer » passe en « En savoir plus ».
  Les états E02.b à E02.h gardent leur place sur cette page.
- **I1b Reprendre cette sauvegarde** [E03] : précédée du sélecteur de fichier A13 ; le bouton
  grisé dit pourquoi (« Cochez la case pour continuer »).
- **I2 Votre compte** [E05] : le formulaire de F6.
- **I3 Connecter votre ordinateur** [E06] : la carte de P5, la case de lancement à l'ouverture
  de session. Bouton **Continuer**, qui mène à P1 : la fenêtre ne disparaît plus.
- Opération en cours [E01] : le spinner et sa phrase à la place du corps ; l'en-tête d'étape
  reste, pour qu'on sache où l'on est.

### 3.5 « Pour commencer » (carte de P1)

Trois lignes avec leur état, calculées sur ce qui existe déjà : *Connecter votre ordinateur*
(→ P5), *Ajouter un premier appareil* (→ F1, faite dès qu'un appareil existe), *Utiliser
l'iPhone hors de la maison* (→ F4, facultative). Et une phrase : « Vous pouvez fermer cette
fenêtre : Ostal Server reste dans la barre de menus, sous cette icône. » La carte disparaît une
fois les deux premières lignes faites, ou par « Ne plus afficher ».

### 3.6 Alertes natives

A01 à A13 gardées telles quelles (A13 est le sélecteur de fichier). Deux ajouts, pour qu'il n'y
ait qu'une grammaire :

| id | titre | boutons | déclencheur |
|---|---|---|---|
| A14 | Créer un nouveau code ? | Annuler / Créer | P8 ; remplace la confirmation en ligne E12.4.e |
| A15 | Enregistrer les changements ? | Enregistrer / Ne pas enregistrer / Annuler | quitter une page modifiée (P3.1, P3.2, P6 Avancé) par la barre latérale, le menu ou « ‹ » |

Une feuille dont la saisie a commencé ne se ferme que par ses boutons. La croix rouge cache la
fenêtre, feuille comprise : on la retrouve telle quelle.

### 3.7 Composants transversaux

| ancien | nouveau |
|---|---|
| C01 spinner plein écran | dans l'assistant, sous l'en-tête d'étape |
| C02 bandeau « migré » | une ligne de la carte « À regarder » de P1 |
| C03 bandeau Démonstration | pied de la barre latérale : « Démonstration » · **Infos…** (feuille F11 : adresse, compte, « Copier le mot de passe », **Quitter la démonstration**) |
| C04 notice locale | pied fixe du contenu (visible sans défiler) ; dans une feuille, l'erreur s'affiche dans la feuille |

---

## 4. Le menu de la barre de menus

Contraintes respectées : du texte, un sous-menu, des coches, deux raccourcis. Trois règles :

1. **Les lignes d'état sont des éléments actifs** : elles s'affichent dans la couleur normale du
   menu et mènent à leur page. C'est la réponse à l'audit B4 sans vue personnalisée.
2. **40 caractères au plus par ligne.** La conséquence d'un problème se lit dans la fenêtre.
3. **Le format « Sujet : état » ne change jamais** ; un problème ne remplace plus une ligne
   (audit G12), il monte dans le titre.

### M-a Tout va bien

```text
La maison va bien                      → P1
Appareils : 8 sur 8 joignables         → P2
Caméras : 3 en service                 → P3
Accès à distance : activé              → P6
────────────────
Mode de la maison : Présent ▸
────────────────
Ouvrir Ostal Server
Aller à ▸
Réglages…                         ⌘,   → dernière page du groupe Réglages, sinon P13
────────────────
Quitter Ostal Server…             ⌘Q   → A01
```

- La ligne **Présence** n'apparaît que si une box est reliée (principe 3).
- La ligne **Accès à distance** est toujours là. « pas configuré » mène à P6 et ouvre F4.
- **Aller à ▸** : les treize pages, dans l'ordre et sous les intitulés de la barre latérale
  (séparateurs entre les groupes). Le menu mène enfin partout, de façon prévisible (audit G14).
  Remplace « Connecter un Mac ou un iPhone… » et « Caméras… ».
- « Ouvrir Ostal Server » perd son ellipse (aucune saisie ne suit).

### M-b Un ou deux points à regarder

```text
La caméra Garage est injoignable       → P1
Voir la caméra injoignable…            → P3
────────────────
Appareils : 8 sur 8 joignables
Caméras : 2 sur 3 en service
Accès à distance : activé
────────────────
(la suite comme M-a)
```

Deux points : le titre devient « Deux choses à regarder » et deux actions suivent, une par point
(« Voir la caméra injoignable… », « Terminer l'accès à distance… »). Trois et plus : une seule
action, « Voir les 3 points… » → P1. Chaque action porte sa destination complète : « Donner le
nouveau mot de passe… » ouvre P10 et F9, plus la racine des Réglages.

### M-c Sous-menu Mode

```text
✓ Présent
  Absent : caméras en surveillance
  Nuit : caméras extérieures seules
  Vacances : tout en surveillance
```

L'effet vient de `HomeMode::effect()`, abrégé à 40 caractères (audit M9). Si le changement de mode
échoue (M01.d), le titre du menu devient « Le mode n'a pas pu changer » avec l'action « Voir
pourquoi… » → P1 : l'erreur n'est plus cachée dans une fenêtre fermée.

### M-d Serveur à l'arrêt, ou qui ne tourne pas

```text
Le serveur est à l'arrêt               → P1
Ostal Server est déjà ouvert.          (la phrase courte de la cause)
Voir comment le relancer…              → P1
Réessayer maintenant
────────────────
Ouvrir Ostal Server
Ouvrir le journal
Réglages…                         ⌘,
────────────────
Quitter Ostal Server…             ⌘Q
```

« Réessayer maintenant » et « Ouvrir le journal » existent déjà dans la fenêtre ; les mettre ici
fait gagner deux clics dans la seule situation urgente. Ni Mode, ni « Aller à ».

### M-e Autres états

| état | titre | action | reste |
|---|---|---|---|
| Démarrage / arrêt en cours | « Démarrage en cours… » / « Arrêt en cours… » | aucune | Ouvrir, Quitter |
| Configuration à terminer | « Configuration à terminer » | « Terminer la configuration… » → assistant | Ouvrir, Quitter |
| Démonstration | « Démonstration : appareils simulés » au-dessus du titre | selon l'état | « Quitter la démonstration » sans ellipse (aucune alerte ne suit) |

Icône et infobulle : inchangées (quatre formes). Demande au dessin : distinguer la silhouette du
serveur de celle du client, les deux arches se confondent côte à côte (audit G15).

---

## 5. Correspondance ancien → nouveau

| ancien (inventaire) | nouvel emplacement | note |
|---|---|---|
| E01.a à d Opération en cours | assistant, corps de l'étape en cours | l'en-tête d'étape reste |
| E02.a à h Bienvenue | I1 | tous les états gardés ; « Avant de commencer » replié |
| E03.a à e Reprendre cette sauvegarde | I1b | raison du bouton grisé écrite |
| E04 Créer une nouvelle maison | I1, choix « nouvelle maison » déplié | une page de moins |
| E05.a à d Compte | I2 | même formulaire que F6 |
| E06.a à d C'est prêt | I3, puis P1 et sa carte « Pour commencer » | « Terminer » ne cache plus la fenêtre |
| E07.a, b Vue d'ensemble | P1 | lignes cliquables, un bouton principal |
| E07.c Ancienne application | P1, carte « À regarder » | |
| E07.d Aucun appareil / caméra | P1 carte État, et carte « Pour commencer » | |
| E07.e Accès à distance, 9 variantes | P1 ligne État ; détail dans P6 | |
| E07.f Présence, 4 variantes | P1 ligne État → P10 (et F9 si mot de passe refusé) | |
| E07.g, h Démarrage, configuration | P1, variante sans serveur | |
| E07.i, j À l'arrêt, problème | P1, variante « Pourquoi, et quoi faire » en étapes | « Réessayer » aussi dans le menu |
| Pli « Que voulez-vous faire ? » | supprimé ; ses six liens : ordinateur → P5 ; iPhone → P6 + F4 ; appareil → P2 + F1 ; caméra → P3 + F2 ; mot de passe → P9.1 + F7 ; panne → P13 Dépannage | les trois premiers dans « Pour commencer » |
| E08.a Serveur arrêté | entrée Appareils grisée | carte d'impasse supprimée |
| E08.b à f, h Appareils | P2 | |
| E08.g Pli « Ajouter un appareil » | F1 | bouton en tête de page |
| E09.a Serveur arrêté | entrée Caméras grisée | |
| E09.b à f Caméras, liste | P3 | |
| E10.a Ajout | F2 étape 1 | |
| E10.b, c, f, h Modification | P3.1 | |
| E10.d, e Test | F2 (automatique) et P3.1 (bouton Tester) | |
| E10.g Mot de passe collé dans l'adresse | F2 et P3.1 | comportement gardé |
| Pli Aide Aqara | lien « Où trouver l'adresse de ma caméra ? » sous le champ | |
| Pied `BACKUP_NOTE` | « En savoir plus » de P3.1 | plus de pied permanent |
| E11.a à e Descriptions IA | P3.2 ; la clé dans F3 | |
| E12.1 Ordinateur | P5 | |
| E12.2.a à j iPhone | P6 (état) et F4 (étapes) | |
| E12.3 Notifications | P7 | |
| E12.4.a, b, d | P8 | étape 1 trompeuse supprimée |
| E12.4.c Code qui vient d'être créé | F5 | ne peut plus se perdre |
| E12.4.e Confirmation en ligne | A14 | |
| E12.4.f Serveur occupé | notice de P8 | |
| E12.4 étape 3, tableau Raccourcis | P8, pli « À la main dans Raccourcis » | |
| E12, serveur arrêté | entrées du groupe Accès grisées | |
| E13.a à d Activité | P4 | filtres mémorisés |
| E14 page d'accueil des Réglages | supprimée | remplacée par le groupe Réglages |
| E14 § 1 à 3 (boutons Comptes, Présence, Agents) | entrées P9, P10, P11 | |
| E14 § 4 Adresse publique, E14.c | P6, pli Avancé | |
| E14 § 5 Relais de confiance, E14.d | P6, pli Avancé | |
| E14 § 6 Démarrage et veille, E14.e | P13 | |
| E14 § 7 Sauvegarde | P13 | |
| E14 § 8 Dépannage | P13 ; « Ouvrir le journal » aussi dans M-d | |
| E14.b Serveur arrêté | P13 seule accessible, avec P4 | |
| E15.a à e Comptes | P9 | |
| E16 Ajouter un compte | F6 | |
| E17.a, c, d, f, g, h Fiche | P9.1 | |
| E17.b Nouveau mot de passe | F7 | |
| E17.e Téléphone relié | P9.1 et F8 | |
| E18 Toutes les connexions | P9.2 | |
| E19.a, c Relier, changer le mot de passe | F9 | |
| E19.b, d, e, g, h Présence | P10 | |
| E19.f Sélecteur, attribution | F8 | |
| E20.a, c à i Agents IA | P11 | |
| E20.b Édition des listes | F10 | |
| A01 à A13 | inchangées | |
| (nouveau) | A14, A15 | une seule grammaire de confirmation |
| M01.a | M-a | lignes actives ; « Aller à ▸ » |
| M01.b | M-b | deux actions au plus |
| M01.c Démo | M-e | |
| M01.d Mode en échec | M-c | devient visible |
| M02 | M-c | effet de chaque mode |
| M03 | M-d, M-e | |
| C01 à C04 | section 3.7 | |
| § 4 Météo, Somfy | P12 (renvoi vers l'app web) | restent réglées dans l'app web |
| § 4 Bbox | P10 ; rappel dans P12 | |
| § 4 Sauvegarde, pilotage, création d'agents, abonnement push, raccourcis par personne | une ligne et un lien dans P13, P2, P11, P7, P8 | restent hors de l'app du Mac : ce sont des gestes de chaque personne, sur son appareil |
| § 4 Mon téléphone (doublon web / Mac) | P9.1 et P10 gardés | le doublon est assumé ; P9.1 le dit en une ligne |

Aucune fonction ne sort de l'app du Mac. Deux écrans disparaissent sans perte : la page d'accueil
des Réglages et la carte « Le serveur ne tourne pas » des onglets.

---

## 6. Les six parcours

Convention : on compte les clics sur le Mac, clic sur l'icône de la barre de menus compris ;
ni la saisie ni le défilement ne comptent, mais ils sont notés. « Avant » vient de l'inventaire
et des audits.

### 6.1 Savoir si tout va bien

| | chemin | clics |
|---|---|---|
| Avant | Regarder l'icône (0). Clic sur l'icône : l'état est en gris désactivé, le problème a remplacé une ligne. Dans la fenêtre : icône → « Ouvrir Ostal Server… » → défiler. | 0, 1, ou 2 + défilement |
| Après | Regarder l'icône (0). Clic sur l'icône : le titre nomme le problème, en couleur normale. Dans la fenêtre : icône → « Ouvrir Ostal Server » ; l'état reste en tête de la barre latérale sur toutes les pages. | 0, 1, ou 2 sans défilement |

Même nombre de clics : le gain est la lisibilité et la permanence de l'état.

### 6.2 Réparer un appareil injoignable

| | chemin | clics |
|---|---|---|
| Avant | Icône → « Voir l'appareil injoignable… » → **Réessayer**. Aucun retour visible après l'essai ; l'appareil apparaît deux fois. S'il y a un deuxième problème, il n'a pas d'entrée : + 1 clic d'onglet. | 3 (4 pour le second) |
| Après | Icône → « Voir l'appareil injoignable… » (P2, carte en tête) → **Réessayer** : essai en cours dans la ligne, puis la ligne disparaît ou dit « toujours injoignable » avec le conseil. Le second problème a sa propre action dans le menu. | 3 (3 pour le second) |

### 6.3 Ajouter un appareil

| | chemin | clics |
|---|---|---|
| Avant | Icône → « Ouvrir Ostal Server… » → onglet Appareils → défiler → déplier « Ajouter un appareil ». Puis l'app Ostal, que l'étape 3 nomme mal. | 4 + défilement |
| Après | Icône → « Appareils : … » → **Ajouter un appareil…** (F1). Depuis la carte « Pour commencer » : 1 clic. | 3, sans défilement |

### 6.4 Ajouter une caméra

| | chemin | clics |
|---|---|---|
| Avant | Icône → « Caméras… » → « Ajouter une caméra… » → saisie → défiler deux écrans → Tester (facultatif, donc souvent sauté) → Enregistrer. | 5 + 2 défilements (4 sans test) |
| Après | Icône → « Caméras : … » → **Ajouter une caméra…** (F2) → saisie → **Tester et continuer** → **Ajouter**. | 5, sans défilement, test toujours fait |

Pas de clic gagné : on gagne la certitude que la caméra répond, et les boutons toujours visibles.

### 6.5 Permettre l'accès depuis l'iPhone hors de la maison

Cas : Tailscale installé et connecté sur le Mac.

| | chemin | clics |
|---|---|---|
| Avant | Icône → « Connecter un Mac ou un iPhone… » → ouvrir le pli iPhone (l'autre se ferme) → « Activer l'accès à distance » → « Copier » → coller sur l'iPhone. | 5 |
| Avant, autorisation à donner | … → « Ouvrir la page d'autorisation » → accepter dans le navigateur → revenir → « C'est fait, activer » → « Copier ». | 8 et plus |
| Après | Icône → « Accès à distance : pas configuré » (ouvre P6 et F4 à la bonne étape) → **Activer** → **Copier**. | 4 |
| Après, autorisation à donner | … → « Ouvrir la page d'autorisation » → accepter ; la feuille avance seule → **Copier**. | 5 |
| Après, avec code QR **[à décider]** | Icône → ligne → **Activer** → scan depuis l'iPhone. | 3 |

### 6.6 Première installation, jusqu'au premier appareil

| | chemin | clics |
|---|---|---|
| Avant | (la fenêtre s'ouvre seule) « Créer une nouvelle maison… » → « Créer une nouvelle maison » → compte → « Créer le compte » → « Terminer » (la fenêtre disparaît) → icône → « Ouvrir Ostal Server… » → onglet Appareils → défiler, déplier. | 8 + défilement, une fenêtre perdue |
| Après | (la fenêtre s'ouvre seule) choix « nouvelle maison » → **Créer la maison** → compte → **Créer le compte** → **Continuer** (arrive sur P1) → « Ajouter un premier appareil » (F1). | 5, la fenêtre reste |

---

## 7. Risques et coûts de mise en œuvre en egui

Ordre de grandeur : l'interface fait environ 6 000 lignes (`ui.rs`, `ui/pages.rs`,
`ui/widgets.rs`, sept `*_ui.rs`). La logique (`overview.rs`, `controller.rs`, `confirm.rs`, le
serveur) ne change pas. Tailles : S = moins d'un jour, M = un à deux jours, L = trois jours et
plus, pour une session de développement avec ses essais.

| lot | contenu | taille | risque |
|---|---|---|---|
| 0. Destinations | Remplacer `Tab` (6 valeurs) par une destination : page, section, feuille. Une seule fonction d'ouverture pour le menu, les liens et `--open` (garder les anciens noms d'onglet en alias). | M | Moyen. `Tab` est partagé par `overview.rs`, `menu.rs` et leurs tests : tout se met à jour d'un coup. C'est le lot qui corrige « on n'arrive jamais au bon endroit ». |
| 1. Squelette | `SidePanel::left` de largeur fixe, en-tête de page, pied de notice, fenêtre 780 × 640 à hauteur libre, entrées grisées sans serveur. | M | Faible. egui a les panneaux. La hauteur libre oblige à revoir la mesure de débordement faite en démonstration et les tailles `size.window_*` de `tokens.json`. |
| 2. Feuilles | Un composant unique sur `egui::Modal` (présent dans egui 0.37) : titre, étapes, pied à boutons, Entrée, Échap, refus de fermer si la saisie a commencé. | M | Moyen. Ce n'est pas une feuille AppKit : pas d'accroche à la barre de titre, focus clavier et ordre de tabulation à régler à la main. Une alerte `rfd` par-dessus une feuille bloque déjà le fil principal : comportement à vérifier. Une seule feuille à la fois, jamais empilées. |
| 3. Menu | Lignes d'état actives, deux actions au plus, « Aller à ▸ », effets des modes, « Réessayer » et « Ouvrir le journal » à l'arrêt. | S à M | Moyen. Le menu est mis à jour sur place sans être reconstruit quand il est ouvert : le nombre de lignes d'action varie (0 à 2), il faut garder la reconstruction différée. Les lignes actives sont en couleur normale mais restent sans gras (limite de `tray-icon`). |
| 4. Maison | P1 (carte À regarder, lignes cliquables, Pour commencer), P2 + F1, P3 + P3.1 + F2 + P3.2 + F3, P4. | L | Moyen. Le formulaire de caméra est coupé en deux (feuille d'ajout, fiche de modification) : son état (`cameras_ui.rs`, 490 lignes) doit servir les deux. Le test automatique avant l'ajout change l'enchaînement, pas le serveur. |
| 5. Accès | Quatre pages à la place de l'accordéon, F4, F5, A14, déplacement d'Adresse publique et de Relais. | M | Faible à moyen. La relecture bornée de Tailscale revient sur une règle écrite (« rien ne le relit en boucle ») : voir **[à décider]**. |
| 6. Réglages | P9 à P13, F6 à F10, A15, page Extensions. | L | Faible. Surtout du déplacement : les sous-pages existent. P12 n'affiche l'état de Météo et de Somfy que si l'app y a déjà accès ; sinon, texte et lien, sans rien ajouter au serveur. |
| 7. Installation | Assistant à pied fixe, E04 fondu dans I1, I3 qui mène à P1. | M | Faible. |
| 8. Contrôles | Contour à 3:1 sur champs, cases, radios ; vrai interrupteur ; style de sélection de la barre latérale. | S | Faible, mais touche `ostal-theme` et `tokens.json`, donc aussi le client : à faire valider avec le design system. |
| 9. Captures et docs | Refaire les 58 captures, réécrire `docs/ux-serveur.md`. | M | Aucun. |

Risques transversaux :

- **Régression de comportement** : 157 états recensés, dont environ 38 seulement capturés. Avant
  de commencer, il faut une façon de montrer les états d'erreur et de chargement en
  démonstration ; sinon la refonte se vérifie à l'aveugle.
- **Accessibilité** : egui expose peu de chose à VoiceOver (AccessKit) ; la barre latérale et les
  feuilles n'y changent rien, ni en bien ni en mal. Le clavier (Tab, Entrée, Échap, flèches dans
  la barre latérale) est à écrire.
- **⌘, et ⌘Q** : l'app est sans Dock ni barre de menus propre ; les raccourcis ne répondent que
  menu ouvert. Inchangé, à dire honnêtement dans la doc. (Depuis : ⌘Q marche aussi fenêtre au
  premier plan et pose la question de « Quitter ».)
- **Largeur de la barre latérale** : « Modes automatiques » et « Accès à distance » tiennent dans
  184 px en 13 px ; à vérifier en clair et en sombre, avec la pastille.
- **Écart avec le client** : la barre latérale s'éloigne des onglets du client (principe 7
  modifié). C'est voulu, mais c'est une décision de design system.

### Ordre conseillé

Lots 0, 1, 2 d'abord (ils ne changent aucun contenu et se vérifient avec les pages actuelles
posées dans le nouveau squelette), puis 3, puis les pages par groupe (4, 5, 6), l'installation,
et enfin les captures. Chaque lot laisse une app utilisable.

### Décisions à prendre par Hamdi

1. **Relire Tailscale tout seul** pendant que la feuille F4 est ouverte (lecture seule, toutes
   les 5 s, arrêtée à la fermeture de la feuille ou après 10 min). Sans cela, « C'est fait,
   vérifier » reste, et le parcours 6.5 avec autorisation coûte un clic de plus.
2. **Code QR** de l'adresse à ouvrir sur l'iPhone : demande une nouvelle crate (accord requis) ou
   un encodeur écrit à la main. Sans lui, le parcours 6.5 reste à 4 clics et un coller.
3. **Bouton « Ouvrir Ostal »** dans F1 : petite fonction nouvelle (ouvrir l'app cliente si elle
   est sur ce Mac). Sans lui, F1 reste une notice.
