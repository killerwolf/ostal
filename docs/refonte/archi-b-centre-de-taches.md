# Architecture B : « Centre de tâches », pour Ostal Server

Angle : l'app part des tâches et de l'état. Un seul écran d'accueil, **Maison**, répond à « tout va
bien ? » et donne la liste de ce qu'il reste à faire. Les configurations deviennent des
**assistants pas à pas**. Il reste aussi peu de pages permanentes que possible.

Sources : `inventaire.md` (identifiants E, A, M, C), les quatre audits (`audit-*.md`),
`docs/ux-serveur.md` (8 principes) et `design/tokens.json`. Ce document ne contient aucun secret.

---

## 0. En une page

| | Aujourd'hui (beta.4 + main) | Architecture B |
|---|---|---|
| Destinations permanentes (on peut y aller et y rester) | 6 onglets + 8 sous-pages (E10, E11, E15 à E20) = **14** | **2 pages** (Maison, Historique) + **7 fiches** de consultation = **9** |
| Plis et cartes dépliables | 9 (dont l'accordéon exclusif de Connexion) | 5, jamais exclusifs (« Ce qui sort de ce Mac » dans W0, « Avancé » de W3 étape 4, « Détails » et « Avancé » de F4, « Pannes courantes » de F7) |
| Configurations | dispersées : formulaires en page, plis, sections de Réglages | **14 assistants** (dont 1 intégré à Maison quand le serveur est à l'arrêt) et **5 feuilles** d'une seule étape |
| Alertes natives | 13 (A01 à A13) + 1 confirmation en ligne (nouveau code secret) | 13 gardées + 4 nouvelles (A14 à A17) = 17, dont A14 remplace la confirmation en ligne = **une seule façon de confirmer** |
| Barre d'onglets | 6 onglets `theme::tab` | **aucune** : un sélecteur à deux segments « Maison · Historique » dans l'en-tête |
| Profondeur maximale | 3 (Réglages › Comptes › Fiche, avec un fil d'Ariane) | 2 (Maison › fiche, ou Maison › assistant) ; une feuille peut se poser par-dessus |

**Ce qui compte comme page.** Tout écran de consultation où l'on reste est compté comme une page,
quel que soit son nom (page, fiche, panneau). Les 7 fiches sont donc des pages. Chacune n'existe
que parce qu'une liste d'objets doit pouvoir se consulter sans but précis, ce qu'un assistant ne
sait pas faire (voir § 2.3). On pourrait descendre à 2 pages en faisant de chaque fiche un pli de
Maison. C'est écarté : ce serait revenir à la longue page en accordéon que les audits critiquent
(Connexion, Réglages).

**Règle qui sépare assistant et réglage direct.**
- **Assistant** : configurer quelque chose qui a des prérequis, une saisie, un secret, ou une
  vérification (relier, ajouter, connecter, autoriser, réparer).
- **Réglage direct**, sans assistant, enregistré tout de suite : un geste réversible d'un seul clic
  qui bascule un état. C'est le cas du mode de la maison, des interrupteurs marche/arrêt
  (notifications, agents IA une fois réglés, démarrage à l'ouverture de session, changement du mode
  selon la présence), de la grille caméras × modes et des filtres de l'Historique.

Passer par un assistant pour un geste d'un clic serait plus lent : c'est l'exception assumée à la
consigne « toutes les configurations en assistants ».

---

## 1. Principes

Les 8 principes de `docs/ux-serveur.md` sont cités ici dans l'ordre du document (1, 2, 3, 8, 4, 5,
6, 7), avec leur sort. Les principes 9 à 12 sont nouveaux.

| n° | Texte actuel (résumé fidèle) | Sort | Pourquoi |
|---|---|---|---|
| 1 | « Une question d'abord : est-ce que tout va bien ? » L'icône, l'infobulle et le haut du menu répondent sans rien ouvrir. | **Gardé, étendu à la fenêtre** | Aujourd'hui, la fenêtre en sait moins que le menu (audit accueil B2) : son titre est générique. Désormais, le titre de Maison *est* la phrase de détail (« La caméra Garage est injoignable »), et Maison tient sans défilement à 640 × 700. |
| 2 | « Une seule action quand quelque chose ne va pas », juste sous le résumé. | **Changé** : *une action par point à régler, et un seul bouton principal par écran*. Le menu montre au plus deux actions, puis « Voir les N points… ». | Avec deux problèmes, le second n'a aujourd'hui aucune entrée (G16). Les quatre boutons de même poids de la carte État (B1) disparaissent : les lignes des sujets deviennent des rangées cliquables, sans bouton. |
| 3 | « Ce qui n'est pas configuré n'est pas une panne. » | **Gardé, précisé** : *À régler*, *À terminer* et *Suggestion* sont trois niveaux distincts dans « À faire ». Une suggestion reste grise et peut être reportée (« Plus tard », pour la session). | « Détection indisponible » sous « La maison va bien » (G2), « Pas reliée » en orange (Présence), la détection de la démo en rouge (Caméras) : ces trois cas violent aujourd'hui le principe. Les trois niveaux les rangent. |
| 8 | « Le menu ne jette jamais une saisie. » | **Étendu** : *rien ne jette une saisie*. Un assistant interrompu (autre entrée du menu, fenêtre cachée, retour à Maison) devient un **brouillon**. Il apparaît dans « À faire » et dans le menu (« Reprendre : … »). On le reprend à l'étape où on l'a laissé. Seuls « Annuler » (avec A15 s'il y a une saisie) ou « Quitter » l'effacent. | Il y a aujourd'hui deux règles contraires : le menu épargne la saisie, la barre d'onglets la jette. « ‹ Retour aux caméras » perd en plus les réglages IA sans prévenir (bloquant). Il n'y a plus de barre d'onglets, donc plus de cas où la saisie est jetée. |
| 4 | « Les tâches rares sont guidées pas à pas », avec des étapes faite / à faire / plus tard. | **Généralisé** : *toute configuration est un assistant*, avec un gabarit unique (§ 2.4). Il porte un en-tête « étape n sur m » qui dépend du chemin, un pied fixe, la raison de tout bouton grisé, et une **vérification automatique** de chaque étape quand c'est possible. | Les étapes « toujours à faire » (Connexion, Ajouter un appareil) promettent un suivi qu'elles ne font pas. L'audit Connexion relève aussi l'étape « Accès à distance activé » qui affirme le contraire de l'état réel. |
| 5 | « Les mots de l'utilisateur. » | **Gardé**, avec en plus un lexique fixe (un verbe par geste : *Délier* une box, *Révoquer* un agent ou un appareil abonné, *Couper* une connexion, *Supprimer* une caméra ou un code). Le chemin simple passe toujours avant le chemin expert. | Audit Réglages T7. Dans Raccourcis, le PUT, le Bearer et le JSON occupent aujourd'hui le corps de la carte, et le chemin simple n'est qu'une aide grise. |
| 6 | « Aucun secret affiché », sauf le jeton de mode à sa création, une fois. | **Gardé, durci** : (a) le code secret s'affiche dans une **feuille** (S1) qui ne se ferme qu'avec « J'ai copié le code », et qui demande confirmation si rien n'a été copié ; (b) le mot de passe de la démo n'est jamais écrit, seulement « Copier » ; (c) les secrets tapés dans un assistant (mot de passe de caméra, clé Anthropic, mot de passe de la box ou d'un compte) restent **en mémoire seulement**, dans le brouillon. Ils ne sont jamais écrits sur disque avant l'enregistrement et sont effacés à « Annuler », à « Quitter » et quand la session Mac se verrouille. | Bloquant de l'audit Connexion : le code s'efface sans prévenir si l'on ouvre un autre pli. Le mot de passe de la démo est en clair sur chaque onglet. Le brouillon, nouveau, doit dire ce qu'il garde. |
| 7 | « Le même aspect que le client » : tokens, onglets `theme::tab`, `primary_button`, aplats à trait fin, ni ombre ni animation. | **Changé** : tokens et `primary_button` gardés, **`theme::tab` abandonné** (remplacé par un sélecteur à deux segments). Ajout d'un contour de contrôle d'au moins 3:1 (nouveau token `control_line`, à créer dans `design/tokens.json` pour le client aussi). Feuilles en aplat sur un voile plein, sans ombre. | Six onglets de style iOS dans une fenêtre fixe (audits HIG). Les champs et cases sont à 1,12:1 (bloquant de l'audit Réglages T1). |
| 9 | *(nouveau)* **On arrive toujours au bon endroit.** | Ajouté | Chaque entrée (menu, ligne d'À faire, bouton d'une fiche) ouvre un assistant à l'étape précise, ou une fiche avec l'objet en vue. Il n'y a plus de « bon onglet, mauvais pli » (audit Connexion B, accueil G6). |
| 10 | *(nouveau)* **Deux pages, le reste vient à la demande.** | Ajouté | Maison et Historique. Les fiches s'ouvrent depuis Maison et y ramènent. Les assistants reviennent à l'endroit d'où on les a lancés. |
| 11 | *(nouveau)* **L'assistant vérifie lui-même.** Tailscale relu toutes les 5 s, appareil nouveau détecté, ordinateur connecté détecté, caméra testée avant l'ajout. | Ajouté, **contraire au texte actuel** « Rien ne le relit en boucle » | La relecture est **bornée** : seulement tant qu'une étape qui l'attend est à l'écran, au plus 10 minutes, en **lecture seule** (`tailscale status`), jamais Funnel. Le bouton « Vérifier » reste en secours. |
| 12 | *(nouveau)* **Une seule façon de confirmer.** Alerte native, Annuler par défaut, verbe précis. | Ajouté | Supprime la confirmation en ligne du nouveau code secret (E12.4.e, remplacée par A14) : deux façons de confirmer pour un même niveau de risque. La case « Je veux bien remplacer la maison actuelle » (E03.b) reste dans l'étape : c'est un choix, saisi avant d'agir, pas une confirmation. |

---

## 2. Arborescence complète

### 2.1 Squelette de la fenêtre

- **Taille** : 640 de large (fixe), 700 de haut par défaut, **redimensionnable en hauteur seulement**
  (de 600 à la hauteur de l'écran). *Pourquoi* : Historique et les fiches longues (Personnes,
  Accès) profitent de la hauteur. La largeur reste fixe parce que toutes les mises en page sont
  dessinées à 640. Les assistants ont un pied fixe et marchent à toutes les hauteurs. *Effet sur les
  captures* : à la taille par défaut, elles restent en 1280 × 1400 (Retina), comparables à celles
  de la beta.4.
- **Bande de démonstration** (démo seulement) : 24 px au-dessus de l'en-tête, « Démonstration ·
  appareils simulés », avec **Copier l'accès** (adresse et mot de passe vont au presse-papiers,
  sans être affichés) et **Quitter la démonstration**. Elle remplace C03, qui faisait 160 à 330 px.
- **En-tête** (44 px) : à gauche, le sélecteur **Maison · Historique**, ou **‹ Maison** dans une
  fiche ; au centre, le titre de la fiche ; à droite, le bouton **Ajouter ▾**, un menu egui avec
  « Un appareil… », « Une caméra… », « Une personne… », « Un ordinateur… », « L'iPhone hors de la
  maison… ».
- **Dans un assistant** : l'en-tête devient « Titre · étape n sur m » avec « Annuler » à gauche ; le
  pied est fixe (52 px), avec [Précédent] à gauche et [Continuer] (bouton principal, touche
  Entrée) à droite.
- **Feuilles** (S1 à S5) : `egui::Modal` sur un voile plein `bg` à 85 %, sans ombre, d'une largeur
  de 520. Échap annule. Elles ne servent qu'à une saisie d'une étape ou à un secret à copier.
- **Alertes** : natives (`rfd`), comme aujourd'hui.

### 2.2 Les deux pages

```text
P1 MAISON  (accueil ; s'ouvre par « Ouvrir Ostal Server », le titre du menu, la fin des assistants)
├─ Verdict ..................... icône d'état + titre + une phrase + [bouton principal s'il y a un point à régler]
│    • Tout va bien · « Le serveur tourne. Vous pouvez fermer cette fenêtre. »
│    • <détail du 1er point> · « et 1 autre point » · [Réparer…]
│    • Démarrage / arrêt en cours (indicateur d'activité)
│    • Le serveur est à l'arrêt → W12 « Relancer le serveur » intégré au verdict (étapes, Réessayer, journal)
├─ À faire  (absent si vide ; 3 lignes visibles + « et N autres »)
│    • À régler   (orange/rouge) : appareil injoignable → W1 ; caméra injoignable → F2 ligne + Réessayer ;
│                  box qui refuse le mot de passe → W9 étape 2 ; Tailscale déconnecté ou autorisation → W5 à l'étape ;
│                  Funnel actif (rouge) → W5 étape bloquée ; détection en pause (chaleur) → F2 ;
│                  ancienne application détectée → texte + aide ; changement de mode raté → [Réessayer]
│    • À terminer (bleu)        : brouillons d'assistant « Reprendre : Ajouter une caméra (2/4) » [Reprendre] [Abandonner…] ;
│                                  accès à distance à moitié réglé ; ancienne app « Matter Home Server » à supprimer (C02)
│    • Suggestion (gris, « Plus tard ») : premier appareil → W2 ; première caméra → W3 ; utiliser l'iPhone hors de la maison → W5 ;
│                                  relier la box → W9
├─ Mode de la maison ........... contrôle segmenté Présent · Absent · Nuit · Vacances (réglage direct)
│                                + effet du mode + « choisi par vous à 18:02 » ou « automatique (présence) »
└─ La maison  (7 rangées cliquables : nom, valeur, ›)        ⟶ fiches
     Appareils      « 8 joignables »                 › F1
     Caméras        « 3 en service · détection active » › F2
     Personnes      « 2 comptes · 1 à la maison »    › F3
     Accès          « 1 ordinateur · iPhone activé »  › F4
     Agents IA      « Éteint »                       › F5
     Extensions     « Bbox reliée · Météo · Somfy »  › F6
     Ce Mac         « lancé à l'ouverture de session » › F7
   (serveur à l'arrêt : F1 à F6 grisées « disponible quand le serveur tourne » ; F7 reste ouverte)

P2 HISTORIQUE  (ex-Activité, E13)
├─ Barre de filtres qui passe à la ligne : Personne ▾ · Période ▾ (Aujourd'hui et hier, Aujourd'hui, 7 jours, 30 jours, Tout) ·
│                                       segments Tout | Agents d'IA · champ de recherche
├─ Liste par jour, deux lignes par entrée : « Quoi » en gras / « 14:02 · Hamdi · iPhone » (rien de tronqué) ; icône par type en plus de la couleur
├─ « Afficher plus » au-delà de 500 lignes ; « N nouvelles actions » si l'on a fait défiler
└─ Filtres gardés pendant la session ; arrivée possible déjà filtrée (depuis F5 : « Voir l'activité des agents »)
```

### 2.3 Les sept fiches (pages de consultation, ouvertes depuis Maison)

Chaque fiche suit le même gabarit : état en une ligne, objets (seules les exceptions sont écrites),
réglages directs, boutons qui lancent un assistant, et « Avancé » tout en bas s'il y en a.

| Fiche | Contenu | Pourquoi ce n'est pas un assistant |
|---|---|---|
| **F1 Appareils** | « N sur M joignables » ; carte **Injoignables** en tête (nom entier, « ne répond plus depuis 2 h », [Réparer…] → W1 ; si tous tombent ensemble, une seule carte « Le réseau de la maison ne répond plus » [Tout réessayer]) ; liste par pièce, une colonne, avec un point pour les appareils joignables et le mot « connexion… » pour ceux qui se connectent (une seule source d'état, comme le titre) ; [Ajouter un appareil…] → W2 ; [Piloter dans l'app Ostal] | On consulte la liste sans tâche précise. |
| **F2 Caméras** | Liste : nom + mot d'état si ce n'est pas « en service » (« injoignable », « éteinte la nuit », « non vérifiée ») + [Réessayer] en ligne ; clic sur la ligne → W3 en mode *Régler* ; clic droit › Supprimer… → A06 ; **grille caméras × modes** (réglage direct, enregistrée tout de suite) ; ligne **Détection** (état neutre si elle n'est pas disponible) ; ligne **Descriptions par IA** (état + [Régler…] → W4) ; [Ajouter une caméra…] → W3 ; note de sauvegarde sur une ligne, en pied de fiche (au lieu du pied fixe) | Liste d'objets et grille de réglage direct : un assistant prendrait une dizaine de clics par caméra (audit Caméras). |
| **F3 Personnes** | Comptes (exceptions seulement : « désactivé ») → S4 ; [Ajouter une personne…] → W8 ; **Qui est à la maison** + interrupteur « Changer le mode selon la présence » (réglage direct, grisé avec « reliez d'abord une box » et [Relier la box…] → W9) ; **Téléphones libres sur le Wi-Fi** → S3 ; **Connexions ouvertes (N)** : tableau Personne · Connexion · Dernier accès · Où · [Couper] → A09 | Liste d'objets. |
| **F4 Accès** | Quatre sections indépendantes, sans accordéon, chacune avec un état : **Ordinateurs** (ordinateurs connectés, d'après les sessions ; [Connecter un ordinateur…] → W6 ; « Détails » repliés : adresse et code de vérification avec Copier) · **iPhone hors de la maison** (état ; [Configurer…] → W5 à la bonne étape ; une fois activé, adresse + [Ouvrir dans le navigateur de ce Mac] + [Désactiver l'accès à distance]) · **Notifications** (interrupteur, appareils abonnés avec [Envoyer un essai] et [Révoquer…] → A05 ; [Abonner un iPhone…] → W13) · **Raccourcis et widgets** (code secret : en service ou non, [Créer le code…] / [Remplacer le code…] → A14 puis W7 ; [Supprimer le code…] → A02 ; jeton de lecture du widget [Révoquer…] → A03). **Avancé** : adresse publique et relais de confiance, état + [Régler…] → W11 | Il faut voir d'un coup d'œil qui a accès et le couper : c'est un tableau de bord, pas une tâche. |
| **F5 Agents IA** | Grand interrupteur « Accès des agents : Éteint / Allumé ». S'il n'a jamais été réglé, il est remplacé par [Autoriser les agents IA…] → W10. Liste des agents (nom, personne, droits, dernier appel, pastille « expiré », [Révoquer] → A10) ; appareils protégés (résumé + [Modifier…] → W10 étape 2) ; [Voir l'activité des agents] → P2 filtré ; [Ouvrir Mes agents dans l'app web] ; [Révoquer tous les agents…] → A12, au pied de la liste et seulement s'il existe au moins un agent | Interrupteur de sécurité et liste à surveiller. |
| **F6 Extensions** | Une ligne par extension, avec ce qu'elle appelle au-dehors : **Bbox** (box Bouygues, réglée seulement sur ce Mac : état, [Relier…] → W9, ou [Modifier…] → W9 mode *Modifier*, [Actualiser], [Délier…] → A11) · **Météo** (Open-Meteo : état lu sur le serveur, [Régler dans l'app web…]) · **Somfy** (cloud TaHoma : état, [Régler dans l'app web…]) | C'est un inventaire. Les réglages de Météo et Somfy restent dans l'app web (justification au § 4, ligne « Section 4 »). |
| **F7 Ce Mac** (cible de ⌘,) | Démarrage à l'ouverture de session (interrupteur, ou la raison s'il est indisponible : démo, app hors de /Applications) + une phrase sur la veille ; **Sauvegarde** (une phrase + [Exporter avec l'app Ostal…]) ; [Ouvrir le journal technique] · [Montrer le dossier des données] ; version ; **Pannes courantes** (repliées) ; en démo, [Quitter la démonstration] | Réglages propres à l'application, toujours là, même serveur arrêté. |

### 2.4 Assistants (W) et feuilles (S)

Gabarit commun des assistants :
- en-tête « Titre · étape n sur m » (m dépend du chemin) ;
- une consigne en une phrase ; le reste derrière un « ? » (bulle d'aide) ;
- résultat de la vérification **en haut** de l'étape ;
- pied fixe [Annuler] … [Précédent] [Continuer] ; la raison d'un bouton grisé est écrite au-dessus
  du pied ;
- un message d'erreur **sous le champ en faute** ;
- l'opération en cours (ex-C01, E01) remplace le bouton Continuer par un indicateur d'activité et
  sa phrase ;
- **mode *Régler*** : pour modifier un objet existant, l'assistant s'ouvre sur un **récapitulatif**
  dont chaque bloc a [Modifier], qui ouvre l'étape concernée et revient au récapitulatif ; un seul
  [Enregistrer] ;
- **sortie** : à l'endroit d'où l'assistant a été lancé (Maison, fiche), avec un message vert d'une
  ligne (« Caméra Garage ajoutée. ») ;
- **interruption** : il devient un brouillon (principe 8 étendu).

| id | Assistant | Étapes (vérification automatique en *italique*) | Lancé depuis |
|---|---|---|---|
| **W0** | Première installation | 1 **Votre maison** : [Nouvelle maison] (principal) / [J'ai une sauvegarde…] / lien « Essayer avec des appareils simulés » ; prérequis en 4 coches courtes ; « Ce qui sort de ce Mac » replié, qui cite **aussi Open-Meteo et Somfy** · 1b **Vérifier la sauvegarde** (A13, puis résumé fichier/contenu/maison, cases, raison du grisé, remplacement en `warn`) · 2 **Votre compte** (nom affiché, identifiant, mot de passe ×2 : même composant que W8 ; [Créer la maison et le compte] ; *sautée si la sauvegarde contient des comptes*) · 3 **Ce Mac** (« Lancer à l'ouverture de session », coché et visible ; veille en une phrase) · 4 **C'est prêt** : « Et maintenant ? » [Ajouter mon premier appareil] → W2 (principal) · [Connecter un ordinateur] → W6 · [Utiliser l'iPhone hors de la maison] → W5 · [Aller à la maison] → P1 ; une ligne rappelle « Ostal Server reste dans la barre de menus » | Ouverture automatique (phase NeedsSetup) ; menu « Reprendre l'installation… » |
| **W1** | Réparer un appareil injoignable | 1 *réessai automatique à l'ouverture* + résultat · 2 cause probable : alimentation ou pile (ou Wi-Fi ou réseau du Mac si tous sont tombés ensemble) ; [C'est fait, réessayer] · 3 résultat : « Il répond » [Terminer], ou « Toujours injoignable » + [Ouvrir dans l'app Ostal] (le retirer ou le réappairer se fait dans le client) | Menu « Réparer : … », À faire, F1 |
| **W2** | Ajouter un appareil | 1 **Préparez l'appareil** (mode jumelage dans l'app Maison ; la pile, à réveiller juste avant) · 2 **Ajoutez-le dans l'app Ostal** (pas ici) : [Ouvrir l'app Ostal] ; *attente d'un nouvel appareil dans la maison* · 3 « C'est fait : <nom>, <pièce> » [Terminer] | Menu « Ajouter ▸ », en-tête « Ajouter ▾ », F1, À faire, W0 |
| **W3** | Ajouter ou régler une caméra | 1 **Nom et emplacement** (dedans / dehors, qui préremplit les modes) · 2 **Adresse vidéo** (adresse, adresse légère facultative, nom d'utilisateur, mot de passe ; un mot de passe collé dans l'adresse va tout seul dans son champ ; lien « Où trouver l'adresse de ma caméra ? » avec l'aide par marque, dont Aqara) ; [Tester et continuer] *test des flux, résultat sous chaque adresse* · après un test réussi, le pied propose **[Ajouter maintenant]** ou [Régler les modes et la détection] · 3 **Modes** (préremplis) · 4 **Détection** (sensibilité Basse / Normale / Haute ; « Avancé » replié : seuils par classe, zones à surveiller ou à ignorer) | Menu, en-tête, F2, À faire ; mode *Régler* depuis la ligne de F2 |
| **W4** | Décrire les événements par IA | 1 **Ce qui est envoyé, et le coût** (une phrase, détail en bulle) · 2 **Clé Anthropic** ([Ouvrir la console Anthropic], champ masqué, *clé vérifiée*) · 3 **Quoi décrire** (caméras, classes, « tout de suite + à la fin » ou « à la fin seulement ») · 4 **Modèle et plafond** (Haiku par défaut, plafond affiché en dollars par jour) · fin = interrupteur allumé. Mode *Régler* : récapitulatif + [Retirer la clé…] → A07 | F2 |
| **W5** | Utiliser l'iPhone hors de la maison | 1 **Tailscale sur ce Mac** (*relu toutes les 5 s* : pas installé → [Ouvrir le site de Tailscale] ; déconnecté ; ne répond pas → [Vérifier de nouveau]) · 2 **Activer l'accès à distance** (port occupé ou Funnel : étape bloquée, avec le texte honnête d'aujourd'hui et [Vérifier de nouveau]) · 2b **Autoriser** (seulement si Tailscale le demande : [Ouvrir la page d'autorisation], *activation automatique dès que c'est autorisé*) · 3 **Sur l'iPhone** : Tailscale, puis **code QR** de l'adresse (ou adresse + Copier), astuce « Sur l'écran d'accueil » · 4 *(facultative)* « Recevoir aussi les notifications ? » → W13. Si une adresse publique est réglée, les étapes 1 à 2b sont remplacées par une seule, « Adresse publique : <réglée> » | Menu « Connecter ▸ », en-tête, F4, À faire, W0, W7, W13 |
| **W6** | Connecter un ordinateur | 1 Installer l'app Ostal sur l'autre Mac · 2 Choisir ce Mac dans la liste (ou l'adresse, Copier) · 3 Comparer le **code de vérification court** (4 groupes ; l'empreinte complète en Détails) · 4 Identifiant et mot de passe · *détection d'une nouvelle connexion* → « MacBook de … est connecté » | Menu, en-tête, F4, W0 |
| **W7** | Changer de mode automatiquement (Raccourcis) | 1 **Prérequis** : accès à distance (*s'il manque, [Activer…] lance W5 puis revient ici*) · 2 **Chemin simple** (principal) : « Installer mes raccourcis » depuis l'app web de l'iPhone (code QR de la page) · 2' **Chemin manuel** (lien « Automatisation manuelle (avancé) ») : [Créer le code secret] → S1, puis tableau URL réelle · méthode · en-tête · corps, avec Copier et [Ouvrir le guide illustré (navigateur)] | F4 |
| **W8** | Ajouter une personne | 1 Nom affiché + identifiant · 2 Mot de passe ([Proposer un mot de passe]) · 3 *(si une box est reliée)* son téléphone (S3) · fin : [Copier l'identifiant] (le mot de passe n'est jamais réaffiché) | Menu, en-tête, F3 |
| **W9** | Relier la box (Bbox) | 1 Fournisseur (Bbox ; les autres « pas encore ») · 2 Adresse + mot de passe d'administration, *relevé d'essai* · 3 Attribuer les téléphones vus (S3) · 4 « Changer le mode selon la présence ? » (interrupteur). Mode *Modifier* : adresse et mot de passe ensemble (on peut changer l'adresse sans délier ; la règle de main reste : changer l'adresse sans redonner le mot de passe l'efface, et c'est écrit) | F6, F3, À faire (« Redonner le mot de passe de la box ») → étape 2 |
| **W10** | Autoriser les agents IA | 1 **À savoir avant d'allumer** (les deux avertissements, lus une fois) · 2 **Appareils protégés** (par appareil : Libre · Avec mon accord · Jamais, propositions appliquées et visibles, [Annuler les propositions]) · 3 [Allumer l'accès des agents] · fin : « Chaque personne crée ses agents dans l'app web » [Ouvrir Mes agents] | F5 (première fois, et « Modifier… » pour ouvrir directement l'étape 2) |
| **W11** | Adresse publique et relais de confiance (avancé) | 1 « Ostal est-il derrière un proxy ? » (avertissement de sécurité **en tête**, en `warn`) · 2 adresse publique ([Aucune] possible) · 3 relais (*refus ou alerte A16 si un réseau large ou le sous-réseau du Mac est saisi*) · récapitulatif + [Enregistrer] | F4 › Avancé |
| **W12** | Relancer le serveur (intégré à Maison) | Étapes numérotées par cause (`Blocker`) : ex. 1 Quitter « Matter Home Server » · 2 *Ostal reprend tout seul* / [Réessayer maintenant] · 3 plus tard : supprimer l'ancienne app ; commandes Terminal copiables (cas `Service`) ; Problem : une cause par famille (port, disque, réseau, données) ; [Ouvrir le journal technique] | Verdict de Maison à l'arrêt ; menu « Voir comment le relancer… » |
| **W13** | Abonner un iPhone aux notifications | 1 Accès à distance (✓ ou → W5) · 2 Ajouter Ostal à l'écran d'accueil · 3 Activer dans Appareils › Notifications · *détection du nouvel abonné* → [Envoyer un essai] | F4, W5 étape 4 |

| id | Feuille (une étape) | Contenu | Ouverte depuis |
|---|---|---|---|
| **S1** | Votre code secret | Code, [Copier], « Il ne sera plus jamais affiché » ; [J'ai copié le code] seul moyen de fermer ; fermer sans copier → « Fermer sans avoir copié ? » | W7 |
| **S2** | Nouveau mot de passe pour <X> | 2 champs ; la conséquence (« ses connexions se ferment ») **au-dessus** du bouton | S4 |
| **S3** | Choisir le téléphone de <X> | Boutons radio parmi les téléphones vus (y compris les libres), [Aucun] | S4, F3, W8, W9 |
| **S4** | Compte de <X> | Avatar et identifiant ; bandeau « désactivé » + [Réactiver] ; téléphone relié ([Choisir…] → S3, ou « reliez une box » + [Relier la box…] → W9) ; ses connexions [Couper] → A09 ; [Changer le mot de passe…] → S2 ; [Désactiver le compte…] → A08 (grisé avec la raison s'il est le seul actif) | F3 (ligne d'un compte), À faire |
| **S5** | Accès à la démo | [Copier l'adresse] [Copier le mot de passe] [Ouvrir dans le navigateur] ; rien n'est écrit en clair | Bande de démonstration, menu M-f |

### 2.5 Alertes natives

A01 à A13 sont gardées telles quelles (titre en question, Annuler par défaut, verbe précis). Quand
`rfd` le permet, le bouton destructif est nommé (« Supprimer », « Délier ») ; le style rouge natif
n'est pas disponible (voir § 6). Nouvelles alertes :
- **A14** « Remplacer le code secret ? » (remplace la confirmation en ligne E12.4.e) ;
- **A15** « Abandonner « <assistant> » ? Ce que vous avez saisi sera effacé. » (Annuler d'un
  assistant ou d'un brouillon qui contient une saisie) ;
- **A16** « Faire confiance à tout ce réseau ? » (W11, réseau large) ;
- **A17** « Fermer sans avoir copié le code ? » (S1).

### 2.6 Graphe : comment on passe d'un écran à l'autre

```text
                     ┌──────────── icône de la barre de menus ────────────┐
                     │  menu (M-a … M-j) : titre actif, Réparer…, Reprendre…, Ajouter ▸, Connecter ▸,
                     │  Mode ▸, Ouvrir, Historique, Réglages de ce Mac… ⌘,, Quitter
                     ▼
   phase NeedsSetup ──► W0 ─(étape 4)─► W2 / W6 / W5 / P1
                                        │
   ┌────────────────────────────────────▼──────────────────────────────┐
   │ P1 MAISON   ◄── segments ──►   P2 HISTORIQUE                      │
   │  Verdict ─[Réparer…]──────────► W1 / W5 / W9 / F2                 │
   │  (arrêt) ─────────────────────► W12 intégré                       │
   │  À faire ─ligne───────────────► W1…W13 à l'étape, ou brouillon    │
   │  Mode (réglage direct)                                            │
   │  La maison ─rangée────────────► F1 … F7 ─[bouton]─► W / S / A     │
   │  en-tête « Ajouter ▾ » ───────► W2 / W3 / W8 / W6 / W5            │
   └───────────────────────────────────────────────────────────────────┘
   Retour : W → là d'où on l'a lancé ; F → Maison (‹ Maison ou Échap) ; S → la fiche ou l'assistant d'origine.
   W7 ─(prérequis)─► W5 ─► retour à W7 ;  W5 étape 4 ─► W13 ;  F5 ─► P2 (filtre Agents d'IA).
   Croix rouge : cache la fenêtre ; un assistant ouvert devient un brouillon.
```

---

## 3. Le menu de la barre de menus (NSMenu, `muda` : texte, sous-menus, coches, raccourcis)

Règles :
- la **première ligne est un élément actif** : cliquable, en couleur normale, elle ouvre Maison. Les
  lignes « Sujet : état » restent grisées, faute de mieux : ni gras, ni couleur, ni sous-titre ;
- **40 caractères au plus** par ligne, la conséquence va dans la fenêtre ;
- **aucune ligne n'est remplacée** : la phrase de détail devient le titre, et les lignes des sujets
  restent parallèles (corrige G12) ;
- les **ellipses** seulement quand une saisie ou une alerte suit ;
- **⌘,** et **⌘Q** restent posés (⌘, ne marche que menu ouvert, écart déjà assumé ; depuis, ⌘Q marche aussi
  fenêtre au premier plan et pose la question de « Quitter »).

**M-a. En marche, tout va bien**
```text
Tout va bien                          ← actif → Maison
Appareils : 8 sur 8 joignables
Caméras : 3 en service
Accès à distance : activé
Présence : 2 personnes à la maison
──────────
Mode de la maison : Présent        ▸ ✓ Présent · Absent · Nuit · Vacances
──────────
Ajouter                            ▸ Un appareil… · Une caméra… · Une personne…
Connecter                          ▸ Un ordinateur… · L'iPhone hors de la maison…
──────────
Ouvrir Ostal Server
Historique
Réglages de ce Mac…              ⌘,
──────────
Quitter Ostal Server…            ⌘Q
```

**M-b. Un point à régler** : titre = détail court ; une action.
```text
Caméra « Garage » injoignable         ← actif → Maison
Appareils : 8 sur 8 joignables
Caméras : 2 sur 3 en service
Accès à distance : activé
Présence : 2 personnes à la maison
Réparer : caméra « Garage »…          → F2, ligne Garage en vue, réessai lancé
──────────  (puis comme M-a)
```

**M-c. Deux points** : titre « 2 points à régler », deux actions (« Réparer : capteur Chambre… »,
« Terminer l'accès à distance… »). **N ≥ 3** : titre « N points à régler », les deux premières
actions, puis « Voir les N points… » (→ Maison, À faire).

**M-d. Changement de mode raté** (aujourd'hui invisible, M01.d) : la coche reste sur le mode réel,
une ligne « Le mode n'a pas pu changer » apparaît, et l'action « Réessayer : passer en Nuit » ;
l'erreur est aussi dans « À faire ».

**M-e. Brouillon en cours** (nouvel état) : après les lignes d'état, « Reprendre : ajouter une
caméra (2/4)… ». Si l'on choisit une autre entrée qui lance un assistant, l'assistant demandé
s'ouvre, et le premier reste en brouillon, visible dans À faire.

**M-f. Démonstration** : première ligne grisée « Démonstration : appareils simulés », puis comme
M-a. Le dernier groupe devient « Accès à la démo… » (→ S5) et « Quitter la démonstration ⌘Q » (sans
alerte, comme aujourd'hui : l'ellipse est donc retirée).

**M-g. Démarrage / arrêt en cours** : « Démarrage en cours… » ou « Arrêt en cours… » ; « Ouvrir Ostal
Server » ; « Quitter Ostal Server… ⌘Q ».

**M-h. Configuration à terminer** (NeedsSetup) : « Installation à terminer » ; « Il reste : votre
compte » ; « Reprendre l'installation… » (→ W0 à la bonne étape) ; « Quitter… ».

**M-i. Arrêt bloqué** (Blocked) et **M-j. Arrêt après erreur** (Problem) : un seul titre, « Le
serveur est à l'arrêt » (corrige G21), puis :
```text
Le serveur est à l'arrêt              ← actif → Maison (W12)
Ancienne app Matter Home ouverte      (Blocker::short, ou la famille d'erreur)
Réessayer maintenant
Voir comment le relancer…             → Maison, W12
Ouvrir le journal technique
──────────
Ouvrir Ostal Server
Réglages de ce Mac…              ⌘,
──────────
Quitter Ostal Server…            ⌘Q
```
Le mode, Ajouter, Connecter et Historique en sont absents.

---

## 4. Table de correspondance : ancien → nouveau

| Ancien (inventaire) | Nouvel emplacement |
|---|---|
| Barre d'onglets (§ 0) | Supprimée ; sélecteur Maison · Historique, et fiches depuis « La maison » |
| Icône (`status.rs:IconKind`, 4 variantes) et infobulle (inventaire § 2) | Gardées : mêmes 4 formes ; infobulle = titre, puis une ligne par point à régler. Un brouillon ne change pas l'icône (ce n'est pas un problème) |
| C01 spinner « busy » ; E01.a à E01.d | Indicateur dans le pied de W0 (« Reprise de la sauvegarde… », « Abandon de l'import… », « Création de la maison… », « Création du compte… ») ; l'écran plein disparaît |
| C02 bandeau « migré » | P1 À faire, niveau *À terminer* : « Supprimez l'ancienne app Matter Home Server » (masquable) |
| C03 bandeau démo | Bande de 24 px + S5 + M-f |
| C04 notice locale (Réessayer, ✕) | Message sous le contrôle concerné, dans la fiche ou l'étape ; les erreurs qui durent (mode, démarrage) vont aussi dans À faire et le menu |
| E02.a | W0 étape 1 |
| E02.b données illisibles | W0 étape 1, variante sans « Nouvelle maison » (seule la sauvegarde est proposée, comme aujourd'hui) |
| E02.c lecture en cours | W0 étape 1b, pied |
| E02.d import interrompu | W0 étape 1, bandeau « Un import n'est pas terminé » + [Renoncer…] → A04 |
| E02.e fichier inutilisable | W0 étape 1b, message sous le choix de fichier |
| E02.f erreur serveur | W0, message en tête de l'étape |
| E02.g, E02.h démo ouverte / ratée | W0 étape 1, sous le lien de démo |
| E03.a à E03.e | W0 étape 1b « Vérifier la sauvegarde » (même maison / différente en `warn` / aucune / illisible ; raison du bouton grisé écrite) ; la case de remplacement reste dans l'étape (une case n'est pas une confirmation en ligne) |
| E04 nouvelle maison | Page supprimée : la mise en garde devient la description de l'option « Nouvelle maison » ; la création a lieu à la fin de l'étape 2 |
| E05.a à E05.d | W0 étape 2 (composant de compte commun avec W8, erreur sous le champ) |
| E06.a | W0 étapes 3 (Ce Mac) et 4 (C'est prêt, avec la suite au choix) ; « Terminer » mène à Maison, il ne cache plus la fenêtre |
| E06.b, E06.c | W0 étape 3 : la raison de l'absence de la case, ou le message + [Réessayer] |
| E06.d | W0 étape 4 : l'entrée « Connecter un ordinateur » reste, et W6 dit « adresse pas encore connue » |
| E07.a | P1 verdict « Tout va bien » + La maison |
| E07.b | P1 verdict = détail + [Réparer…] + À faire |
| E07.c ancienne application | P1 À faire (*À régler*) + ligne du menu |
| E07.d aucun appareil / caméra | P1 À faire, *Suggestion* (→ W2, W3) ; F1/F2 état vide avec bouton |
| E07.e accès à distance (9 variantes) | Rangée Accès de P1 (F4) ; alertes dans À faire → W5 à l'étape ; Funnel en rouge |
| E07.f présence (4 variantes) | Rangées Personnes et Extensions ; « la box ne répond pas » / « refuse le mot de passe » → À faire → W9 |
| E07.g démarrage / arrêt | P1 verdict, indicateur d'activité |
| E07.h configuration à terminer | W0 (reprise) |
| E07.i arrêt (6 causes) | P1 verdict + W12 intégré |
| E07.j problème | P1 verdict + W12 (une cause par famille) |
| E07 carte Mode | P1 Mode (contrôle segmenté, d'où vient le mode) |
| E07 pli « Que voulez-vous faire ? » | Supprimé : « Ajouter ▾ » dans l'en-tête, À faire (suggestions), rangées de La maison, entrées du menu |
| E08.a serveur arrêté | Rangée Appareils grisée dans P1 |
| E08.b, E08.c | F1 (état vide avec [Ajouter un appareil…], liste) |
| E08.d, E08.e | F1 carte Injoignables, P1 À faire, W1 (variante « tout le réseau ») |
| E08.f connexion en cours | F1 : mot « connexion… » dans la liste (une source d'état) |
| E08.g pli « Ajouter un appareil » | W2 |
| E08.h réessai raté | W1 étape 3 |
| E09.a | Rangée Caméras grisée |
| E09.b, E09.c, E09.d | F2 (état vide, liste, mot d'état + [Réessayer]) ; P1 À faire si injoignable |
| E09.e détection | F2 ligne Détection (neutre si non disponible) ; pause due à la chaleur → À faire |
| E09.f erreur | F2, message sous la ligne |
| E10.a ajout | W3 étapes 1 à 4 |
| E10.b modification | W3 mode *Régler* (récapitulatif) |
| E10.c mot de passe (4 sous-états) | W3 étape 2 : un seul champ (vide = inchangé) + case « Pas de mot de passe » |
| E10.d, E10.e test | W3 étape 2, résultat en haut et sous chaque adresse |
| E10.f refus | W3, message sous le champ |
| E10.g mot de passe dans l'adresse | W3 étape 2 (gardé) |
| E10.h plis Détection / zones / Aqara | W3 étape 4 + « Avancé » ; aide Aqara → lien « Où trouver l'adresse… » à l'étape 2 |
| E10 « Supprimer cette caméra… » | Récapitulatif de W3 et clic droit sur la ligne de F2 → A06 |
| E11.a à E11.e | W4 (création) et W4 mode *Régler* ; état dans F2 |
| E12.1 | W6 + F4 Ordinateurs (Détails : adresse, code) |
| E12.2.a à E12.2.d | W5 étape 1 (vérification, pas installé, déconnecté, ne répond pas) |
| E12.2.e | W5 étape 2 [Activer] |
| E12.2.f | W5 étape 2b (autorisation, avec activation automatique) |
| E12.2.g | W5 étape 3 ; F4 iPhone (adresse, [Désactiver l'accès à distance]) |
| E12.2.h, E12.2.i | W5 étape 2 bloquée ; Funnel aussi dans À faire et dans le menu |
| E12.2.j | W5, pied |
| E12.2 adresse publique réglée | W5 étape unique « Adresse publique » ; W11 pour la régler |
| E12.3 notifications | F4 Notifications (interrupteur, abonnés, [Envoyer un essai], A05) + W13 |
| E12.4.a, E12.4.b | W7 étape 1 (prérequis, qui lance W5) |
| E12.4.c code créé | S1 |
| E12.4.d code existant | F4 Raccourcis : [Remplacer le code…] → A14, [Supprimer le code…] → A02 |
| E12.4.e confirmation en ligne | A14 (alerte native) |
| E12.4.f serveur occupé | W7, message de l'étape |
| E12.4 jeton de lecture du widget | F4 Raccourcis et widgets → A03 |
| E12.4 étape 3 (tableau Raccourcis) | W7 chemin manuel |
| E13.a à E13.d | P2 Historique (liste, états vides, compte supprimé, « Afficher plus ») |
| E14 § 1 Comptes | F3 |
| E14 § 2 Présence | F3 (qui est là, automatisme) + F6 (box) |
| E14 § 3 Agents IA | F5 |
| E14 § 4 Adresse publique ; E14.c | F4 › Avancé → W11 |
| E14 § 5 Relais de confiance ; E14.d | F4 › Avancé → W11 (avec A16) |
| E14 § 6 Démarrage et veille ; E14.e | F7 |
| E14 § 7 Sauvegarde | F7 ([Exporter avec l'app Ostal…]) |
| E14 § 8 Dépannage (journal, dossier, version) | F7 + menu à l'arrêt ; pannes courantes repliées dans F7 |
| E14.a, E14.b | F7 toujours ouverte ; F1 à F6 grisées quand le serveur est arrêté, avec la raison |
| E15.a à E15.e | F3 (liste, vide, erreur, message après création, opération en cours) |
| E16 ajouter un compte | W8 |
| E17.a | S4 |
| E17.b | S2 |
| E17.c, E17.d | S4 (bandeau + [Réactiver] ; « Désactiver » grisé avec la raison) |
| E17.e téléphone relié | S4 + S3 |
| E17.f, E17.g | S4, section Connexions ([Couper] → A09, indicateur d'activité) |
| E17.h compte disparu | Fermeture de S4, retour à F3 |
| E18 toutes les connexions | F3 « Connexions ouvertes » (tableau) |
| E19.a box non reliée | W9 (lancé depuis F6 ou F3) |
| E19.b box reliée | F6 Bbox ([Modifier…], [Actualiser], [Délier…] → A11) |
| E19.c changer le mot de passe | W9 mode *Modifier* |
| E19.d, E19.e | W9 / F6 (indicateur, messages) |
| E19.f sélecteur de téléphone | S3 |
| E19.g serveur absent | Rangées grisées |
| E19.h aucun compte / téléphone | F3, phrases d'état vide |
| E19 case « mode selon la présence » | F3, interrupteur (et W9 étape 4) |
| E20.a | F5 éteint + [Autoriser les agents IA…] → W10 |
| E20.b édition des listes | W10 étape 2 (ouverte directement par « Modifier… » de F5) |
| E20.c | F5 liste des agents |
| E20.d à E20.i | F5 (listes illisibles, aucun agent, expiré, messages, serveur arrêté, aucun appareil) |
| A01 à A13 | Gardées (A06 depuis W3 ou F2, A07 depuis W4, A08 et A09 depuis S4 ou F3, A10 et A12 depuis F5, A11 depuis F6, A02 et A03 depuis F4, A05 depuis F4, A04 et A13 depuis W0) |
| (nouvelles) | A14 remplacer le code, A15 abandonner un assistant, A16 réseau large, A17 code non copié |
| M01.a | M-a |
| M01.b | M-b, M-c |
| M01.c | M-f |
| M01.d | M-d |
| M02 sous-menu Mode | Gardé (coches) |
| M03 (Blocked, Problem, NeedsSetup, Starting, Stopping) | M-i, M-j, M-h, M-g |
| Section 4 : Météo | F6 (état lu sur le serveur) + [Régler dans l'app web…] ; cité dans « Ce qui sort de ce Mac » (W0) |
| Section 4 : Somfy | F6 + [Régler dans l'app web…] ; cité dans W0. *Justification* : le choix des appareils et l'identifiant TaHoma se font déjà dans l'app web, qui ne relit jamais les secrets ; les redévelopper sur le Mac doublerait le code sans gain. Le Mac montre l'état et y mène. |
| Section 4 : Bbox | F6 + W9, seulement sur le Mac (inchangé) |
| Section 4 : Sauvegarde / export | F7 [Exporter avec l'app Ostal…] (l'export reste dans le client) ; reprise par W0 |
| Section 4 : pilotage et ajout d'appareils | F1 [Piloter dans l'app Ostal] ; W2 étape 2 |
| Section 4 : création des agents | F5 et fin de W10 → app web |
| Section 4 : abonnement push | W13 (guide), F4 (liste) |
| Section 4 : raccourcis par personne | W7 chemin simple (app web) |
| Section 4 : « Mon téléphone » | S3 (Mac) et app web, même donnée : le doublon reste, assumé (chacun règle le sien depuis son iPhone) |
| Section 4 : Raccourcis sur l'iPhone | W7 chemin manuel |
| Surfaces externes | Console Anthropic → W4 étape 2 ; site et page d'autorisation de Tailscale → W5 ; guide illustré → W7 ; journal et dossier → F7 et M-i ; « Essayer sur ce Mac » → F4 et W5 |

**Index des identifiants rangés par plage** (pour que la comparaison mécanique par `grep -oE`
retrouve chacun d'eux) :
- E01, E01.a, E01.b, E01.c, E01.d → W0 (pied) ;
- E02, E02.a à E02.h, E03, E03.a, E03.b, E03.c, E03.d, E03.e, E04, E05, E05.a, E05.b, E05.c,
  E05.d, E06 → W0 ;
- E07 → P1 ;
- E08 → F1 ;
- E09, E10 → F2 et W3 ;
- E11, E11.a, E11.b, E11.c, E11.d, E11.e → W4 ;
- E12, E12.1, E12.2, E12.2.a, E12.2.b, E12.2.c, E12.2.d, E12.3, E12.4 → F4, W5, W6, W7, W13 ;
- E13, E13.a, E13.b, E13.c, E13.d → P2 ;
- E14 → F3 à F7 ;
- E15, E15.a, E15.b, E15.c, E15.d, E15.e, E16, E17, E18 → F3, W8, S2, S3, S4 ;
- E19 → F6, W9, S3 ;
- E20, E20.d, E20.e, E20.f, E20.g, E20.h, E20.i → F5 et W10 ;
- M01, M02, M03 → § 3.

Vérification faite après écriture : la liste triée des identifiants de `inventaire.md` (`grep -oE`
puis `sort -u`) est entièrement contenue dans ce fichier.

---

## 5. Les six parcours clés

Règle de comptage : **1 clic** = un clic sur l'icône, une entrée du menu, un bouton, une rangée ou
une case. **Ouvrir un sous-menu du NSMenu (« Ajouter ▸ », « Connecter ▸ ») compte pour 1**, même
s'il s'ouvre au survol. Les **saisies** (S) et les **défilements** (D) sont comptés à part. Les
attentes automatiques ne comptent pas.

### (1) Savoir si tout va bien

Hypothèse : serveur en marche, rien à régler.

| | Chemin | Total |
|---|---|---|
| Avant | Forme de l'icône (4 variantes, dont la pastille « à regarder ») : 0 clic. Icône (1) → menu : réponse en gris pâle (éléments désactivés), une ligne remplacée par le détail. Ou dans la fenêtre : icône (1) → « Ouvrir Ostal Server… » (2) → Vue d'ensemble, la carte Mode est coupée → D | **0 ou 1 clic** (menu), **2 clics + 1 D** (fenêtre) |
| Après | Forme de l'icône : 0 clic (inchangé). Icône (1) → **titre actif « Tout va bien »** en couleur normale, lignes parallèles et complètes. Fenêtre : icône (1) → « Ouvrir Ostal Server » (2) → Maison tient sans défilement | **0 ou 1 clic** (même compte, lecture plus nette) ; **2 clics, 0 D** |

### (2) Réparer un appareil injoignable

Hypothèse : capteur à pile endormi ; un premier réessai ne suffit pas, il faut changer la pile.

| | Chemin | Total |
|---|---|---|
| Avant | Icône (1) → « Voir l'appareil injoignable… » (2) → onglet Appareils → « Réessayer » (3), sans retour visible → lire le conseil → changer la pile → « Réessayer » (4) | **4 clics** (3 gestes selon l'audit, plus le second essai), sans confirmation de la réussite |
| Après | Icône (1) → « Réparer : capteur Chambre… » (2) → W1 étape 1 : *réessai automatique*, résultat affiché → étape 2 « Vérifiez la pile » → changer la pile → « C'est fait, réessayer » (3) → étape 3 « Il répond » → « Terminer » (4) | **4 clics** ; **2** si l'appareil est revenu tout seul. Gain : un retour à chaque essai, et une fin claire |

### (3) Ajouter un appareil

Hypothèse : appareil Matter neuf, app Ostal (client) installée sur ce Mac.

| | Chemin | Total |
|---|---|---|
| Avant | Icône (1) → « Ouvrir Ostal Server… » (2) → onglet Appareils (3) → D → déplier « Ajouter un appareil » (4) → lire → ouvrir l'app Maison puis l'app Ostal à la main | **4 clics + 1 D**, et un changement d'app sans aide |
| Après | Icône (1) → « Ajouter ▸ » (2) → « Un appareil… » (3) → étape 1 « Continuer » (4) → étape 2 [Ouvrir l'app Ostal] (5) → appairage dans le client → *nouvel appareil détecté* → « Terminer » (6) | **6 clics, 0 D**. Deux clics de plus, mais ce qui manquait au parcours est là : où aller, et la confirmation que c'est fait |

### (4) Ajouter une caméra

Hypothèse : caméra Aqara G100, adresse connue, modes par défaut qui conviennent.

| | Chemin | Total |
|---|---|---|
| Avant | Icône (1) → « Caméras… » (2) → « Ajouter une caméra… » (3) → S5 (nom, adresse, adresse mosaïque, identifiant, mot de passe) → emplacement (4) → D ×2 → « Tester » (5, facultatif) → « Enregistrer » (6) | **6 clics + 5 S + 2 D** ; le test peut être sauté |
| Après | Icône (1) → « Ajouter ▸ » (2) → « Une caméra… » (3) → étape 1 : S1 + emplacement (4) → « Continuer » (5) → étape 2 : S3 (adresse, utilisateur, mot de passe) → « Tester et continuer » (6) → « Ajouter maintenant » (7) | **7 clics + 4 S + 0 D** ; test obligatoire, aide par marque à côté du champ, pas d'exemple pris pour une valeur |

### (5) Ouvrir Ostal sur l'iPhone hors de la maison

| Hypothèse | Avant (audit Connexion) | Après |
|---|---|---|
| A. Tailscale installé et connecté sur le Mac et l'iPhone, HTTPS déjà autorisé | Icône (1) → « Connecter un Mac ou un iPhone… » (2) → pli iPhone (3) → « Activer l'accès à distance » (4) → « Copier » (5) → sur l'iPhone, coller dans Safari (S1) = **5 clics + 1 S** | Icône (1) → « Connecter ▸ » (2) → « L'iPhone hors de la maison… » (3) → étape 1 *déjà faite* → « Activer l'accès à distance » (4) → étape 3 : **code QR** scanné par l'iPhone (0 S) → « Terminer » (5) = **5 clics, 0 S**, arrivée directe sur la bonne étape |
| B. Comme A, mais Tailscale demande une autorisation | **8 clics et plus** (Ouvrir la page d'autorisation, accepter, revenir, « C'est fait, activer », Copier…) | … (4) Activer → étape 2b [Ouvrir la page d'autorisation] (5) → accepter dans le navigateur (6) → *activation automatique* → QR → « Terminer » (7) = **7 clics, 0 S** |

Sans code QR (si la crate n'est pas accordée, voir § 6) : « Copier » + une saisie sur l'iPhone,
soit le même nombre de clics qu'avant, plus 1 S.

### (6) Première installation jusqu'au premier appareil

Hypothèse : nouvelle maison, app dans /Applications, appareil prêt, client installé.

| | Chemin | Total |
|---|---|---|
| Avant | Fenêtre ouverte toute seule → D ×2 → « Créer une nouvelle maison… » (1) → E04 « Créer une nouvelle maison » (2) → S3 → « Créer le compte » (3) → E06 « Terminer » (4) : **la fenêtre disparaît** (impasse) → retrouver l'icône (5) → « Ouvrir Ostal Server… » (6) → onglet Appareils (7) → D → déplier « Ajouter un appareil » (8) → changer d'app à la main | **8 clics + 3 S + 3 D**, une impasse |
| Après | W0 ouvert tout seul → « Nouvelle maison » (1) → étape 2 : S4 (nom, identifiant, mot de passe ×2) → « Créer la maison et le compte » (2) → étape 3 « Continuer » (3, case visible et déjà cochée) → étape 4 « Ajouter mon premier appareil » (4) → W2 « Continuer » (5) → [Ouvrir l'app Ostal] (6) → *appareil détecté* → « Terminer » → Maison (7) | **7 clics + 4 S + 0 D**, aucune impasse ; on finit sur Maison, qui montre l'app installée |

---

## 6. Risques et coûts de mise en œuvre en egui

Estimations en jours de développement, tests compris, pour une personne qui connaît le code.

| Sujet | Ce qu'il faut faire | Risque | Coût |
|---|---|---|---|
| **Fondation `overview.rs`** | Garder le calcul (il est testé). Ajouter : la liste « À faire » classée en trois niveaux (À régler, À terminer, Suggestion), les brouillons, les lignes Extensions (Météo et Somfy lus sur le serveur), « Agents IA » et l'origine du mode (manuel ou présence). Le menu, l'icône et Maison continuent de le partager. | Faible : le modèle est sans interface, on ajoute des tests. | 2 j |
| **Routeur et brouillons** | Remplacer `Tab` et les `Page` par une route `Maison \| Historique \| Fiche(Fx) \| Assistant(Wx, étape)`. Garder les brouillons en mémoire (un par assistant). Remplacer `menu_target` par l'ouverture « à l'étape ». Les secrets du brouillon se vident à « Annuler », à « Quitter » et au verrouillage de la session (le signal existe-t-il déjà dans `signals.rs` ? à vérifier). | Moyen : de nombreux états des `*_ui.rs` actuels à déplacer. Des secrets restent en mémoire plus longtemps qu'aujourd'hui (atténué par l'effacement). | 3 j |
| **Gabarit d'assistant** | Trait `Assistant` : étapes, `can_continue() -> Result<(), raison>`, vérification, pied fixe (`TopBottomPanel`), mode *Régler* (récapitulatif). | Moyen : bien le faire une fois, sinon 14 variantes divergent. | 3 j |
| **14 assistants** | Découper `cameras_ui`, `descriptions_ui`, `accounts_ui`, `presence_ui`, `agents_ui`, `relays`, `welcome`, et les étapes de `pages.rs`, en étapes. | Les fonctions existent déjà, on les réorganise. Le plus délicat : W0 (chemins de reprise, compteur qui dépend du chemin), W5 (9 états de Tailscale). | 8 à 10 j |
| **Feuilles `egui::Modal` (0.37)** | Neutraliser l'**ombre** et le **fond voilé** par défaut (style `Frame` sans `shadow`, voile plein `bg` en aplat) pour respecter les tokens ; gérer Échap et le focus. Ce ne sont pas des feuilles natives macOS (rfd ne fait que des alertes) : écart assumé. | Faible | 1 j |
| **Alertes : style destructif** | `rfd` n'offre pas `hasDestructiveAction` : les boutons restent neutres, avec le verbe précis. Sinon, appel AppKit direct par `objc2` (0.5.3, déjà présent dans `Cargo.lock` par les dépendances ; l'utiliser directement dans `server-app` en fait une dépendance déclarée : à faire valider). | Faible | 0 à 1 j |
| **Relecture de Tailscale toutes les 5 s** | Seulement tant qu'une étape de W5 ou W7 l'attend à l'écran, 10 minutes au plus, `tailscale status` en lecture seule. Change le texte de `docs/ux-serveur.md` (« Rien ne le relit en boucle »). | Faible, mais c'est un **changement de principe** à valider par Hamdi. | 0,5 j |
| **Code QR (W5, W7)** | Il faut une crate (`qrcode` ou équivalent) : **accord d'Hamdi requis** (CLAUDE.md : aucune nouvelle crate sans accord). Repli : adresse + « Copier » et l'astuce du presse-papiers universel, comme aujourd'hui. | Bloquant sans accord, avec un repli acceptable | 0,5 j |
| **« Ouvrir l'app Ostal » (W1, W2, F1, F7)** | Nouvel appel système (`open -b <bundle du client>` ou `NSWorkspace`). `system::open_url` n'accepte que Tailscale : il faut une **nouvelle entrée fixe, accord d'Hamdi requis**. Repli : la phrase « Dans l'app Ostal, sur ce Mac ou votre iPhone, pas ici ». | Faible | 0,5 j |
| **Détections (nouvel appareil, nouvel ordinateur, nouvel abonné)** | Comparer avant/après dans `Hub` (nombre d'appareils), les sessions (`accounts`), les abonnés push : tout est déjà lu. | Faible | 1 j |
| **Contour de contrôle 3:1** | Nouveau token `control_line` dans `design/tokens.json`, partagé avec le client (`ostal-theme`). Il touche aussi le client : à faire dans un ticket du design system. | Faible, mais transversal | 0,5 j |
| **Menu** | `menu::build` : titre actif, lignes parallèles, deux actions au plus, sous-menus Ajouter et Connecter, Historique, Reprendre, Réessayer à l'arrêt, M-d. `muda` 0.21 sait faire tout cela (texte, sous-menus, coches, raccourcis). | Faible ; les tests de `menu.rs` sont à réécrire | 1,5 j |
| **Libellés d'état partagés** | « Tout va bien », « N points à régler » et le titre unique « Le serveur est à l'arrêt » (G21) changent `protocol::status::headline` et `detail`, dans la crate `protocol`, que le client partage. Le client et ses tests sont touchés. Repli : garder « à regarder » et ne changer que le rendu du serveur. | Faible, mais transversal | 0,5 j |
| **Fenêtre redimensionnable en hauteur** | `ViewportBuilder` : `min_inner_size` et `max_inner_size` en largeur. Maison doit tenir à 700. | Faible | 0,5 j |
| **`--open` et captures** | Nouvelles cibles (`--open maison`, `historique`, `fiche:cameras`, `assistant:camera:2`, etc.). Les **58 captures sont à refaire** (et les états qui n'avaient jamais été capturés : alertes, arrêt Problem, Relais). | Moyen (temps) | 1,5 j |
| **Documentation** | Réécrire `docs/ux-serveur.md` (principes 1 à 12, menu, organisation), le CHANGELOG et le lexique. | Faible | 1 j |
| **Total** | | | **≈ 25 à 28 j** |

Risques produit :
- **Fatigue des assistants** pour l'utilisateur expert, qui modifie souvent : atténuée par le mode
  *Régler* (récapitulatif modifiable directement) et par les réglages directs des fiches.
- **Découvrabilité** : sans onglets, les fiches ne se trouvent que par les rangées de Maison.
  Atténuée par le fait que les 7 rangées sont toujours visibles et portent leur valeur.
- **Brouillons oubliés** : ils restent dans À faire jusqu'à la fin de la session de l'app. Ils ne
  sont pas persistés sur disque, à cause des secrets.
- **Somfy et Météo restent réglés dans l'app web** : le Mac ne fait que les montrer. C'est une
  décision à confirmer avec Hamdi.
- **Migration** : c'est la deuxième refonte de l'app (après le ticket n° 21). Les captures, la doc et
  les tests de menu sont à refaire en même temps.
