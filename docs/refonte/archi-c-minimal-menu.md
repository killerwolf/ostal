# Architecture C : « radicalement minimal », le menu d'abord

Angle : la plupart des usages passent par le **menu de la barre de menus** (NSMenu natif) et par
l'**app client** (ou l'app web). La **fenêtre** ne garde que ce qui doit vraiment se faire sur le
Mac : installation, comptes, accès, box et extensions, caméras, agents IA, dépannage. Tout ce qui
doublonne le client ou l'app web sort de la fenêtre, avec un lien vers l'endroit où cela se fait.

Sources : `inventaire.md` (identifiants E, A, M, C), les quatre audits, `docs/ux-serveur.md`,
`design/tokens.json`. Le code a aussi été vérifié en lecture : routes du serveur
(`crates/server/src/net/*.rs`), app web (`crates/server/web/*.js`), client (`crates/client/src/ui`),
`Cargo.lock`.

---

## 0. Ce qui peut sortir de l'app du Mac, et ce qui ne le peut pas (vérifié dans le code)

Avant de déplacer quoi que ce soit, une question : le client ou l'app web savent-ils **déjà** le
faire, avec une route du serveur existante ? Si la réponse est non, la fonction reste sur le Mac
(ou sa sortie est chiffrée comme un coût).

| Fonction | Route ou écran existant hors du Mac | Verdict |
|---|---|---|
| Liste des appareils, pilotage, pièces | client (`ui/devices.rs`), app web (`tiles.js`, `plan.js`) | **sort** de la fenêtre |
| Ajouter un appareil (appairage) | client seulement (`POST /api/pairing`, `ui/mod.rs:614`) ; l'app web n'appaire pas | **sort** vers le client ; repli dans une feuille du Mac si le client n'est pas installé |
| Réessayer un appareil injoignable | app web (`app.js:2803`, `POST /api/devices/{id}/retry`) ; le server-app appelle `Hub::retry` en direct | **reste dans le menu** (geste sans saisie) |
| Mode de la maison | menu (M02), client, app web (`PUT /api/mode`) | **sort** de la fenêtre (les 4 boutons d'E07) ; reste dans le menu |
| Caméras : ajouter, modifier, supprimer | **aucune** route d'écriture : `GET /api/cameras` seulement | **reste** sur le Mac. Les mots de passe et les URL RTSP ne quittent pas le Mac. Une sortie demanderait de nouvelles routes : refusé |
| Clé Anthropic, descriptions IA | aucune route | **reste** sur le Mac (secret) |
| Comptes du foyer (créer, désactiver, mot de passe d'un autre) | aucune route d'administration (`/api/me/installations` ne sert que son propre compte) | **reste** sur le Mac |
| Activité (journal d'audit) | aucune route | **reste** sur le Mac |
| Agents IA : interrupteur général, listes, « Tout couper » | l'app web crée et révoque *ses* agents (`/api/agents`) ; l'interrupteur et les listes n'existent que sur le Mac | **reste** sur le Mac |
| Notifications : interrupteur général, appareils abonnés, révocation | `PUT /api/push` et `DELETE` d'abonnement existent, sous session, mais sans vue de l'ensemble du foyer dans l'app web | **reste** sur le Mac (vue du foyer), l'abonnement continue dans l'app web |
| Code secret du mode, jeton de lecture | l'app web installe les raccourcis de chacun (`POST /api/tokens/mode/shortcuts`) | création et suppression **restent** ; la recette manuelle (PUT, en-tête, JSON) **sort** dans le guide illustré |
| Bbox (liaison, mot de passe) | l'app web ne la montre qu'en lecture | **reste** sur le Mac (décision de sécurité) |
| Météo, Somfy | app web seulement (`extensions.js`, `/api/extensions/*`) | **restent** dans l'app web ; le Mac les **montre** en lecture avec « Régler dans l'app web » |
| Sauvegarde (export `.ostal`) | client, menu Fichier › Exporter (`GET /api/export` existe) | **reste** dans le client ; le Mac garde un bouton qui y mène (option : exporter depuis le Mac, coût chiffré au § 7) |
| « Mon téléphone » (qui est quel téléphone) | app web (« Mon téléphone ») **et** deux endroits du Mac (E17, E19) | un seul endroit sur le Mac (Box et extensions) ; la carte d'E17 sort |

Réserve importante : le serveur de production tourne sur un ancien Mac où le client n'est peut-être
pas installé. Chaque sortie « → client » a donc un **repli** : ouvrir l'app web dans le navigateur
de ce Mac, ou afficher la notice dans une feuille de la fenêtre.

---

## 1. Principes

### Les 8 principes de `docs/ux-serveur.md`

| n° | Principe | Sort | Pourquoi |
|---|---|---|---|
| 1 | Une question d'abord : « est-ce que tout va bien ? » | **gardé, renforcé** | Le menu devient la vue d'ensemble. Ses lignes d'état ne sont plus grisées : ce sont des éléments **actifs** (chacun ouvre un sous-menu ou sa page). C'est la seule voie lisible dans les limites du NSMenu, sans titre attribué ni vue personnalisée (B4). |
| 2 | Une seule action quand quelque chose ne va pas | **changé** | « Une action **par point** à regarder, deux au plus dans le menu, puis « Voir les N points… ». Quand le geste ne demande aucune saisie, il se fait **dans le menu** » (« Réessayer « Chambre » », « Réessayer maintenant »). Raison : G16 (le 2ᵉ problème n'a pas d'entrée) et G23 (le menu d'arrêt n'a pas « Réessayer »). |
| 3 | Ce qui n'est pas configuré n'est pas une panne | **gardé, étendu** | Il s'applique aussi à la box « pas reliée » (orange aujourd'hui), aux extensions éteintes et à la détection non demandée (G2). |
| 4 | Les tâches rares guidées pas à pas | **changé** | Elles restent guidées, mais **dans une feuille** (`egui::Modal`, qui existe dans egui 0.37) ouverte au-dessus de la page, et non dans un pli. Les étapes **avancent seules** quand l'état change (Tailscale relu toutes les 5 s tant que la feuille est ouverte). L'ajout d'un appareil n'est plus guidé ici : il est guidé dans le client, là où il se fait. |
| 5 | Les mots de l'utilisateur | **gardé** | Un lexique fixe, appliqué partout (T7) : « Révoquer » pour un accès, « Délier » pour la box, « Supprimer » pour un objet, « Couper » pour une connexion ouverte. |
| 6 | Aucun secret affiché | **gardé, durci** | Le mot de passe de démonstration n'est plus écrit en clair : il passe par un bouton « Copier ». Le code secret neuf s'affiche **une fois dans une feuille** qui ne se ferme que sur « C'est copié ». |
| 7 | Le même aspect que le client | **changé** | Les tokens et l'absence d'ombre et d'animation sont gardés. Ce qui change : la barre d'onglets `theme::tab` cède la place à une **barre latérale**, une fenêtre de réglages macOS (HIG). Les contrôles reçoivent un contour d'au moins 3:1 (T1), ce qui demande un token de plus (§ 7). |
| 8 | Le menu ne jette jamais une saisie | **changé, généralisé** | Une seule règle, quelle que soit la voie : « Une saisie vit dans une feuille. Seuls Enregistrer et Annuler la ferment. Annuler avec des changements demande confirmation (A14). » Ni le menu, ni la barre latérale, ni la croix ne la ferment. La barre latérale est inerte sous la feuille, puisque `Modal` bloque le dessous. Dans le menu, les entrées qui changeraient de page sont **grisées** tant qu'une feuille est ouverte. Une ligne active s'ajoute en tête, « Saisie en cours : Ajouter une caméra », qui ramène la fenêtre sur la feuille. Ainsi, plus aucun clic n'est ignoré en silence (inventaire § 2 et § 3.7), et le désaccord d'aujourd'hui disparaît : le menu épargnait la saisie, la barre d'onglets la jetait. Les actions directes (Réessayer, Mode) restent actives : elles ne touchent pas à la saisie. |

### Principes ajoutés

9. **Le Mac ne fait que ce qui exige le Mac.** Un écran reste dans la fenêtre s'il remplit au moins
   une de ces conditions : il garde un secret du Mac, il administre tout le foyer, il sert quand le
   serveur ne tourne pas, ou il prépare le Mac (installation, démarrage, accès). Sinon il sort, et
   un lien y mène.
10. **Chaque renvoi est un lien profond.** Aucune phrase du type « dans Réglages › Présence » : un
    bouton ouvre la page **et** la section. Le menu, la page État et les autres pages utilisent les
    mêmes destinations (`Dest`, § 7).
11. **Chaque entrée montre sa valeur.** Barre latérale, lignes de page, lignes du menu : « Éteints »,
    « Pas reliée », « 2 comptes », « Activé ». On sait sans ouvrir (Réglages Système).
12. **Le menu tient en 40 caractères par ligne.** La conséquence longue va dans la fenêtre ou dans
    l'infobulle (G17).

---

## 2. Arborescence

### 2.1 Vue d'ensemble des surfaces

```text
Icône de barre de menus (4 formes, inchangées)
└── Menu (NSMenu)  ← usage courant : état, réparer, mode, ouvrir Ostal
    ├── sous-menus : Appareils ▸ · Caméras ▸ · Connexion ▸ · Présence ▸ · Agents IA ▸ · Mode ▸
    └── « Réglages… ⌘, »  → Fenêtre « Ostal Server »

Fenêtre « Ostal Server » (760 × 620, barre latérale)  ← seulement ce qui exige le Mac
├── Assistant d'installation (plein cadre, sans barre latérale)
└── Barre latérale
    ├── État
    ├── — Le foyer —
    ├── Comptes
    ├── Accès
    ├── Caméras
    ├── Box et extensions
    ├── Agents IA
    ├── — Ce Mac —
    ├── Historique
    └── Ce Mac

Hors de l'app du Mac : client Ostal (appareils, ajout, pilotage, sauvegarde) ; app web (mode,
Météo, Somfy, ses agents, son téléphone, abonnement aux notifications, raccourcis personnels).
```

### 2.2 Taille et squelette de la fenêtre

- **760 × 620** (barre de titre comprise), hauteur ajustable de 520 px à la hauteur de l'écran.
  Largeur fixe. Pourquoi : une barre latérale de 176 px plus une colonne de contenu de 544 px, avec
  des marges de 20 px, redonnent à peu près la largeur utile d'aujourd'hui (600 px) pour le
  formulaire de caméra. La barre d'onglets (42 px) disparaît et les pages sont plus courtes : 620 px
  suffisent. Sur un vieux MacBook en 1280 × 800, la fenêtre tient avec le Dock. La hauteur ajustable
  règle G5 (contenu coupé sans signe de défilement).
- Barre latérale : une ligne par entrée, avec une icône Lucide (déjà dans `ostal-theme`), le nom et
  la valeur en texte secondaire, à droite ou dessous (« Éteints », « 2 »). Une pastille `warn` ou
  `error` s'affiche si un point à regarder concerne l'entrée.
- Bande de démonstration (C03) : 28 px au-dessus de tout, sur une ligne : « Démonstration :
  appareils simulés · Se connecter… · Quitter la démonstration ». « Se connecter… » ouvre une
  feuille (adresse, compte « demo », bouton « Copier le mot de passe »).
- Sous-page : elle remplace la colonne de contenu, jamais la barre latérale. En tête, un retour
  « ‹ Accès » et un titre. L'entrée parente reste surlignée dans la barre latérale.
- Feuille : `egui::Modal` centré sur la fenêtre, 480 px de large. Il porte une barre d'actions à
  droite, [Annuler] [Action principale], et Entrée déclenche l'action principale (T5).
- Serveur à l'arrêt : les entrées qui ont besoin du serveur (Comptes, Accès, Caméras, Box et
  extensions, Agents IA) restent **visibles mais grisées**, avec l'infobulle « Disponible quand le
  serveur tourne » (G18, § 1 de l'audit Réglages). Historique et Ce Mac restent actifs. Le clic sur
  une entrée grisée ouvre État.

### 2.3 Arborescence complète (identifiants N)

```text
N0  Assistant d'installation (fenêtre seule, plein cadre ; s'ouvre tout seul en NeedsSetup)
    En-tête : 3 pastilles d'étape (faite / en cours / à venir) ; spinner N0.s pendant une opération
    N0.1  Étape 1 « Votre maison »
          • Encadré « Avant de commencer » : 4 prérequis en une ligne chacun, « Ce qui sort de ce
            Mac » (lien vers une feuille qui liste aussi Open-Meteo et Somfy quand ils sont allumés)
          • 3 choix en rangées : Reprendre une sauvegarde… · Créer une nouvelle maison… ·
            Essayer avec des appareils simulés
          • États : données illisibles (le choix « nouvelle maison » s'efface, la raison est dite) ;
            import en attente (« Renoncer à l'import… » → A04) ; fichier inutilisable ; démo ouverte
            ou lancement de la démo raté
          ├─ A13  Sélecteur de fichier « Choisir une sauvegarde Ostal »
          ├─ N0.1r  Feuille « Reprendre cette sauvegarde » : résumé, cases, bouton grisé avec sa
          │         raison écrite (E03.e)
          └─ N0.1n  Feuille « Créer une nouvelle maison » : avertissement, [Retour] [Créer]
    N0.2  Étape 2 « Votre compte » : 3 champs, une erreur sous chaque champ, [Créer le compte]
    N0.3  Étape 3 « C'est prêt »
          • « Le serveur tourne. Il vit dans la barre de menus, ici : (icône dessinée) »
          • Case « Lancer à l'ouverture de session » (cochée par défaut, dit comme un choix fait)
          • Deux rangées : « Sur un Mac de la maison » → sous-page N2.1 ; « Sur l'iPhone, même
            hors de la maison » → sous-page N2.2 (toutes deux terminent l'assistant et ouvrent la
            barre latérale)
          • Bouton principal [Ajouter un premier appareil dans Ostal] (ouvre le client, ou sa
            notice N9 s'il est absent) ; bouton secondaire [Terminer]
          • Terminer → la fenêtre passe sur N1 État (« La maison va bien »), avec une ligne
            « Ostal Server reste dans la barre de menus. Cette fenêtre peut se fermer. »

N1  État  (ce que la fenêtre montre à l'ouverture si rien d'autre n'est demandé)
    Serveur en marche :
    • Titre = la phrase du point prioritaire (« La caméra Garage est injoignable »), ou « La maison
      va bien » ; puis un seul bouton principal, celui de `Overview::fix`
    • Rangées d'état cliquables, un fait chacune, avec chevron, sans bouton : Appareils · Caméras ·
      Accès à distance · Présence · Extensions · Agents IA (seulement s'ils sont allumés)
      – Appareils : s'il y a des injoignables, la rangée se déplie en place : nom, « ne répond plus
        depuis 2 h », [Réessayer], conseil d'alimentation. Sinon « 8 sur 8 joignables ·
        Piloter dans Ostal ↗ »
    • Mode actuel en une ligne (« Mode : Nuit, choisi par vous à 22:10 ») ; il se change dans le
      menu ou dans Ostal (pas de boutons ici)
    • Ancienne application détectée : rangée sans bouton (E07.c)
    Serveur à l'arrêt (Blocked, 6 causes, ou Problem) :
    • Titre unique « Le serveur est à l'arrêt » ; sous-titre = la cause
    • Étapes numérotées (`widgets::step`) avec leur état, les commandes Terminal copiables (cas
      « service installé »), [Réessayer maintenant], [Ouvrir le journal technique]
    • Problem : une phrase de cause par famille d'erreur quand elle est connue (§ 7, coût)
    Démarrage, arrêt, configuration à terminer : titre et spinner (E07.g, E07.h)

N2  Accès   (rangées avec valeur → sous-pages)
    N2.1  Ordinateurs de la maison : adresse et code de vérification (copiables, bouton collé à la
          valeur), 4 étapes, « Mot de passe oublié ? » → lien vers N3.1 de son compte
    N2.2  iPhone, même hors de la maison : 4 étapes à état, qui avancent seules (Tailscale relu
          toutes les 5 s pendant l'affichage) ; les 10 états E12.2.a à j ; étape 4 : adresse,
          [Copier], [Ouvrir dans le navigateur de ce Mac], code QR (option, § 7) ; Funnel actif :
          bandeau `error` en tête de page et pastille dans la barre latérale
          └─ N2.2a  Pli « Avancé : adresse publique et relais de confiance » (E14 sections 4 et 5),
                    replié ; avertissement de sécurité des relais en tête, en `warn` ; saisie d'un
                    réseau large ou du sous-réseau du Mac → A17
    N2.3  Notifications : interrupteur général, appareils abonnés avec [Révoquer…] (→ A05),
          « On s'abonne depuis l'app web de son iPhone, une fois l'accès à distance activé » +
          lien vers N2.2
    N2.4  Raccourcis du mode
          • Chemin simple en premier : « Chaque personne installe ses raccourcis depuis l'app web,
            Réglages › Widgets et raccourcis »
          • Code secret : [Créer le code secret] (grisé avec sa raison si l'accès à distance n'est
            pas prêt, avec un lien vers N2.2) → feuille N2.4c « Voici votre code », montré une
            fois, [C'est copié] ; code existant : [Créer un nouveau code…] (→ A15) et
            [Supprimer le code…] (→ A02)
          • Jeton de lecture du widget : [Révoquer…] (→ A03)
          • [Ouvrir le guide illustré ↗] + [Copier l'URL] ; la recette manuelle (URL, méthode,
            en-tête, corps) est rangée dans un pli « Configuration à la main (avancé) »

N3  Comptes : liste (avatar, nom, identifiant, état, nombre de connexions, chevron),
    [+ Ajouter un compte], « Toutes les connexions (N) › »
    N3.1  Fiche d'un compte (sous-page) : bandeau si désactivé ; Connexions (avec [Couper] → A09) ;
          [Changer le mot de passe…] → feuille ; [Désactiver le compte…] (→ A08, grisé sur le dernier
          compte actif, avec la raison) ou [Réactiver] ; le téléphone de la personne est affiché
          en lecture avec un lien vers N5 (la carte « Téléphone relié » d'E17 sort)
    N3.2  Feuille « Ajouter un compte » (même composant que N0.2, plus le nom affiché)
    N3.3  Toutes les connexions (sous-page) : une rangée sur deux lignes par connexion,
          [Couper] → A09

N4  Caméras  (reste sur le Mac : aucune route d'écriture, secrets RTSP)
    • Liste : point d'état, nom, un problème écrit seulement s'il existe, chevron → N4.1
    • [Ajouter une caméra…] en haut à droite → N4.1
    • Rangée « Détection » (état neutre si aucune caméra ne la demande)
    • Rangée « Décrire les événements par IA » : valeur (« Éteint », « Allumé, Haiku ») → N4.2
    • La note de sauvegarde (`BACKUP_NOTE`) quitte le pied de fenêtre et va dans l'aide de N4.1
    N4.1  Feuille « Ajouter / Modifier une caméra » (large : 544 px, défilement interne)
          Champs essentiels en premier (Nom, Adresse du flux, Identifiant, Mot de passe), puis
          Emplacement et modes ; plis Détection, « Limiter à une partie de l'image », Aide Aqara.
          Barre d'actions fixe en bas : [Supprimer…] à gauche (→ A06, en modification) ;
          [Annuler] [Tester et enregistrer] à droite. Le résultat du test reste sous chaque flux,
          et les 4 états du mot de passe sont inchangés.
    N4.2  Descriptions IA (sous-page) : interrupteur en tête ; Étape 1 clé (feuille de saisie,
          [Retirer la clé…] → A07) ; Étape 2 réglages, grisée sans clé ; enregistrement immédiat
          ou A14 en sortie

N5  Box et extensions
    • Présence (en tête) : interrupteur « Changer le mode selon la présence », puis « Qui est
      là » ; [Relever le Wi-Fi maintenant]
    • Téléphones, par personne : « Hamdi : iPhone · à la maison » [Choisir…] → feuille unique qui
      propose aussi les téléphones libres (remplace E19 « reliés » + « libres » et la carte d'E17)
    • Extensions (une rangée chacune, avec son état) :
      – Box Bouygues (Bbox) · « Reliée » / « Pas reliée » (gris) / « Ne répond pas » (warn) →
        feuille N5.1 « Relier la box » ou « Modifier la box… » (adresse et mot de passe ensemble) ;
        [Délier…] dans la feuille (→ A11)
      – Météo (Open-Meteo) · « Allumée, relevé à 14:00 » · [Régler dans l'app web ↗]
      – Somfy (TaHoma) · « Allumée » / « Connexion expirée » · [Régler dans l'app web ↗]
    Serveur absent : grisé (E19.g)

N6  Agents IA
    • Grand interrupteur en tête « Accès des agents : Éteint / Allumé » (fond `accent` allumé) ;
      allumer → A16 (le texte « À savoir avant d'allumer » passe dans l'alerte), puis la feuille
      N6.1 des listes s'ouvre si elles sont vides
    • Appareils protégés (résumé + [Modifier…] → N6.1)
    • Tous les agents : tableau compact (Agent, Personne, Droits, Dernier appel), [Révoquer] (→ A10)
      au survol ou au bout de la ligne ; au pied [Révoquer tous les agents…] (→ A12), visible
      seulement s'il existe au moins un agent ou une demande
    • Liens : [Voir l'activité des agents] (→ N7 filtré) ; « Chacun crée ses agents dans l'app
      web » [↗]
    N6.1  Feuille « Appareils protégés » : un sélecteur à 3 états par appareil (Libre · Avec accord ·
          Jamais), propositions appliquées et visibles, [Annuler] [Enregistrer]

N7  Historique (l'ancien onglet Activité ; reste sur le Mac : aucune route d'audit)
    • Barre de filtres qui passe à la ligne : Personne ▾ · Période ▾ (Aujourd'hui, 7 jours,
      30 jours, Tout) · contrôle segmenté [Tout | Agents d'IA]
    • Une entrée sur deux lignes : « Quoi » en gras, puis « 14:02 · Hamdi · iPhone » ; icône par
      type en plus de la couleur
    • Filtres gardés pendant la session ; « Afficher plus » au plafond des 500 lignes
    • Fonctionne serveur arrêté (lecture du fichier)

N8  Ce Mac
    • Démarrage et veille : case + une phrase ; la note sur le capot fermé va dans une bulle (?)
    • Sauvegarde : [Exporter une sauvegarde dans Ostal…] (ouvre le client sur Fichier ›
      Exporter ; repli : la notice) ; « Reprendre une sauvegarde » se fait à l'installation
    • Dépannage : [Ouvrir le journal technique], [Montrer le dossier des données], Version ;
      pli « Pannes courantes » (texte actuel de `TROUBLESHOOTING`)
    • À l'arrêt, Dépannage passe en tête de page (G24)

N9  Feuille « Ajouter un appareil » (repli si le client n'est pas installé) : les 3 étapes
    d'aujourd'hui, réécrites (« dans l'app Ostal, pas ici »), et le lien de téléchargement du
    client (adresse fixe dans `system::HelpPage`)

Alertes natives (rfd) : A01 à A13 inchangées, plus :
    A14  « Abandonner les modifications ? » (Annuler une feuille modifiée) — Continuer / Abandonner
    A15  « Créer un nouveau code secret ? L'ancien cessera de marcher » (remplace la confirmation
         en ligne E12.4.e : une seule grammaire de confirmation)
    A16  « Allumer l'accès des agents IA ? » (les 2 avertissements d'aujourd'hui)
    A17  « Faire confiance à tout ce réseau ? » (relais de confiance trop large)
```

Bilan, avant → après :

| Mesure | Avant | Après |
|---|---|---|
| Premier niveau de la fenêtre | 6 onglets (dont Réglages, qui cache 8 sections et 3 sous-pages) | 9 entrées de barre latérale, sans niveau caché : les 8 sections de Réglages sont réparties dans Accès, Comptes, Box et extensions, Agents IA et Ce Mac |
| Pages et sous-pages | 20 | 18 (N1 à N8, N0.1 à N0.3, N2.1 à N2.4, N3.1, N3.3, N4.2) |
| Plis et accordéons | 9 | 5 (Avancé de N2.2, Configuration à la main de N2.4, Détection, zones et Aqara de N4.1), plus les Pannes courantes de N8 |
| Feuilles | 0 (les formulaires remplacent la page) | 12 (N0.1r, N0.1n, Se connecter à la démo, N2.4c, mot de passe de N3.1, N3.2, N4.1, clé de N4.2, N5.1, choix du téléphone de N5, N6.1, N9) |
| Sorti de la fenêtre vers le menu | — | état détaillé, réessai d'un appareil, relevé de la box, mode automatique, mode, Réessayer après un arrêt, copier l'adresse pour l'iPhone, journal technique |
| Sorti de l'app du Mac | — | liste des appareils, guide d'ajout (avec le repli N9), boutons de mode, carte « Téléphone relié », recette manuelle des Raccourcis (gardée en pli) |

Plus d'entrées de premier niveau, mais aucune profondeur cachée : on gagne en minimalisme sur ce
qu'il faut *ouvrir*, pas sur le nombre de lignes de la barre latérale. On pourrait fondre
Historique dans Ce Mac (« Historique et dépannage ») pour tomber à 8. Je ne le propose pas :
l'historique sert à surveiller le foyer, et non à dépanner. La notion d'« onglet » et la carte
« Que voulez-vous faire ? » disparaissent, et les pages Appareils et Mode de la maison quittent la
fenêtre.

---

## 3. Le menu de la barre de menus, dans ses états

Règles : texte, séparateurs, sous-menus, coches et raccourcis seulement. Une ligne d'état est un
élément **actif** (blanc, lisible). Elle porte un sous-menu, ou bien ouvre sa page quand elle n'en a
pas. 40 caractères au plus par ligne. Le menu est mis à jour sur place quand il est ouvert
(`plan_menu`, gardé). Ellipse seulement quand une fenêtre ou une alerte suit (M6).

### MB1 Tout va bien

```text
La maison va bien                         → N1
────────────────
Appareils : 8 sur 8 joignables       ▸   Piloter dans Ostal
                                          Ajouter un appareil dans Ostal…
Caméras : 3 en service               ▸   Entrée · Garage · Jardin (→ N4.1 de chacune)
                                          ────
                                          Ajouter une caméra…        (→ N4 + feuille N4.1)
                                          Détection : active sur 2   (→ N4)
Accès à distance : activé            ▸   Copier l'adresse pour l'iPhone
                                          Ouvrir sur l'iPhone…        (→ N2.2)
                                          Connecter un ordinateur…    (→ N2.1)
                                          ────
                                          Notifications : 2 appareils (→ N2.3)
Présence : 2 personnes à la maison   ▸   ✓ Changer le mode selon la présence
                                          Relever le Wi-Fi maintenant
                                          Régler la box…              (→ N5)
────────────────
Mode : Nuit                          ▸   ✓ Présent / Absent / Nuit / Vacances
                                          ────
                                          (gris) Nuit : caméras extérieures en surveillance
────────────────
Ouvrir Ostal                              (client ; repli : app web dans le navigateur)
Réglages…                          ⌘,     → fenêtre, sur N1 (ou la page en cours)
────────────────
Quitter Ostal Server…              ⌘Q     → A01
```

Lignes facultatives, dans cet ordre, sous « Présence » :
- `Agents IA : allumés · 2 agents ▸` (Régler… → N6 ; Révoquer tous les agents… → A12). Absente
  tant que les agents sont éteints : principe 3.
- `Extensions : Somfy déconnecté ▸` (Régler dans l'app web… ; Voir les extensions… → N5). Seulement
  quand une extension est en erreur.
- `Ancienne application : encore ouverte` (→ N1). Seulement en cas de doute.

Valeurs à l'état neutre (gris dans la fenêtre, texte normal dans le menu) :
« Accès à distance : pas configuré ▸ » (sous-menu : Configurer l'accès à distance… → N2.2) ;
« Présence : pas de box reliée ▸ » (Relier la box… → N5) ; « Caméras : aucune ▸ » (Ajouter une
caméra…).

### MB2 Un point à regarder

```text
La caméra Garage est injoignable          → N1     ← la phrase de `Overview::detail` en titre (G12)
Voir la caméra Garage…                    → N4.1 de Garage
────────────────
Appareils : 8 sur 8 joignables       ▸
Caméras : 2 sur 3 en service         ▸   ← la ligne garde le format « Sujet : état »
Accès à distance : activé            ▸
Présence : 2 personnes à la maison   ▸
────────────────
Mode : Présent ▸
────────────────
Ouvrir Ostal
Réglages…                          ⌘,
────────────────
Quitter Ostal Server…              ⌘Q
```

Actions selon le point (celles qui se font dans le menu ne demandent aucune saisie) :

| Point | Action à la racine du menu | Effet |
|---|---|---|
| Un appareil injoignable | `Réessayer « Chambre »` | `Hub::retry` en direct, le menu reste ouvert et la ligne passe à « Nouvel essai… » |
| Plusieurs appareils injoignables | `Réessayer les 3 appareils` | idem, pour chacun |
| Caméra injoignable | `Voir la caméra Garage…` | N4.1 |
| Détection en pause (chaleur) | `Voir la détection…` | N4 |
| Tailscale déconnecté, Funnel | `Voir l'accès à distance…` | N2.2 |
| Autorisation Tailscale à donner | `Terminer l'accès à distance…` | N2.2, étape 2 en cours |
| Box : ne répond pas | `Relever le Wi-Fi maintenant` | en direct |
| Box : mot de passe refusé | `Donner le nouveau mot de passe…` | N5 + feuille N5.1 ouverte |
| Extension Somfy expirée | `Reconnecter Somfy dans l'app web…` | app web |

Où se voit le résultat d'une action faite dans le menu, une fois celui-ci refermé : l'icône repasse
à « tout va bien » si l'appareil répond ; sinon, à la réouverture, le sous-menu Appareils montre
« Dernier essai à 14:02 : pas de réponse » et le conseil « Vérifiez qu'il est alimenté ». Même
règle pour la box. L'infobulle reprend la même phrase.

Les sous-menus Appareils et Caméras, en alerte :

```text
Appareils : 7 sur 8 joignables  ▸   Chambre : ne répond plus depuis 2 h
                                     Réessayer « Chambre »
                                     (gris) Vérifiez qu'il est alimenté
                                     ────
                                     Piloter dans Ostal
                                     Ajouter un appareil dans Ostal…
```

### MB3 Deux points ou plus

```text
2 choses à regarder                       → N1
Réessayer « Chambre »
Voir la caméra Garage…
Voir les 3 points…                        → N1      ← seulement à partir de 3 points
────────────────
(lignes d'état, mode, Ouvrir Ostal, Réglages, Quitter : comme MB1)
```

### MB4 Mode qui n'a pas pu changer (M01.d)

La fenêtre est cachée, donc l'erreur se montre dans le menu. Pendant 10 minutes, la ligne de mode
devient `Mode : Nuit (le changement a échoué) ▸`. Dans son sous-menu, la première entrée est
`Réessayer « Absent »`. L'icône passe à « à regarder » et l'infobulle le dit. Une notification
système serait mieux : c'est une option, chiffrée au § 7.

### MB5 Serveur à l'arrêt (Blocked, 6 causes, ou Problem)

```text
Le serveur est à l'arrêt                  → N1
(gris) L'ancienne app tient les données
Réessayer maintenant                      ← en direct (Cmd::Retry), G23
Voir comment le relancer…                 → N1
Ouvrir le journal technique
────────────────
Réglages…                          ⌘,     → N1 (entrées grisées dans la barre latérale)
────────────────
Quitter Ostal Server…              ⌘Q
```

La cause est la seule ligne grise (une phrase de `Blocker::short`, 40 caractères). Pas de mode, ni
de sous-menus de sujets, ni « Ouvrir Ostal » (le client ne peut pas se connecter).

### MB6 Démarrage ou arrêt en cours

```text
Démarrage en cours…   (ou « Arrêt en cours… »)
────────────────
Réglages…  ⌘,
────────────────
Quitter Ostal Server…  ⌘Q
```

### MB7 Configuration à terminer (NeedsSetup)

```text
Configuration à terminer                  → N0
Terminer la configuration…                → N0 (l'étape en cours)
────────────────
Quitter Ostal Server…  ⌘Q
```

### MB8 Démonstration

Comme MB1 à MB3, avec deux entrées de plus en tête :
`Démonstration : appareils simulés` (→ N1) et, après Réglages, `Quitter la démonstration` (sans
ellipse : pas d'alerte, comme aujourd'hui). « Quitter Ostal Server » perd son ellipse en démo.

### Raccourcis clavier

`⌘,` et `⌘Q` restent affichés sur leurs éléments : c'est l'usage macOS, même s'ils ne répondent que
menu ouvert (M7, écart assumé dans `ux-serveur.md`). Dans la fenêtre, ⌘1 à ⌘9 ouvrent les entrées
de la barre latérale, et ⌘W cache la fenêtre (le serveur continue). Depuis, ⌘Q marche aussi fenêtre
au premier plan et pose la question de « Quitter ».

---

## 4. Correspondance ancien → nouvel emplacement

Légende : **F** = fenêtre ; **M** = menu ; **↗** = sort de l'app du Mac (justification donnée).

### 4.1 Écrans E01 à E20

| Ancien | Nouvel emplacement | Note |
|---|---|---|
| E01.a à d (opération en cours) | F N0 : spinner N0.s dans l'assistant (a, b, c, d) | inchangé sur le fond, mais l'en-tête d'étape reste visible |
| E02 (étape 1, tous états a à h) | F N0.1 | les 3 cartes deviennent 3 rangées ; « Avant de commencer » raccourci ; la confidentialité cite Open-Meteo et Somfy |
| E03.a à e (reprendre une sauvegarde) | F feuille N0.1r | bouton grisé avec sa raison écrite |
| E04 (nouvelle maison) | F feuille N0.1n | |
| E05.a à d (compte) | F N0.2 | une erreur sous chaque champ |
| E06.a à d (c'est prêt) | F N0.3 | Terminer → N1 au lieu de cacher la fenêtre ; ajout de l'iPhone et d'« Ajouter un premier appareil » |
| E07.a (va bien) | **M MB1** (vue principale) + F N1 | les 4 boutons « Voir/Configurer » deviennent des rangées cliquables |
| E07.a carte Mode (4 boutons) | **M** sous-menu Mode ; F N1 : une ligne de lecture | ↗ et aussi dans le client et l'app web : doublon retiré de la fenêtre |
| E07.a/b pli « Que voulez-vous faire ? » | supprimé ; ses 6 liens deviennent : barre latérale (Accès, Comptes, Ce Mac) et menu (Ajouter un appareil dans Ostal…, Ajouter une caméra…, Ouvrir sur l'iPhone…) | chaque lien est profond (principe 10) |
| E07.b (points à regarder) | **M** MB2/MB3 + F N1 (titre = la phrase précise) | |
| E07.c (ancienne app) | M ligne facultative + F N1 rangée | |
| E07.d (aucun appareil ou caméra) | M valeur neutre + sous-menu « Ajouter… » ; F N1 rangée neutre | le niveau Info a enfin une action dans le menu, rangée dans le sous-menu (pas à la racine) |
| E07.e (accès à distance, 9 variantes) | M ligne et sous-menu Accès à distance ; F N1 rangée ; F N2.2 | Funnel : pastille `error` et action à la racine |
| E07.f (présence, 4 variantes) | M ligne et sous-menu Présence ; F N1 rangée ; F N5 | |
| E07.g, E07.h (démarrage, configuration) | M MB6, MB7 ; F N1 / N0 | |
| E07.i (Blocked, 6 causes) | F N1 (étapes numérotées) + M MB5 avec « Réessayer maintenant » | |
| E07.j (Problem) | F N1 (cause par famille quand elle est connue) + M MB5 | même titre que Blocked (G21) |
| E08.a (Appareils, serveur arrêté) | supprimé (la page n'existe plus) ; M MB5 | |
| E08.b (aucun appareil) | M « Appareils : aucun ▸ Ajouter un appareil dans Ostal… » ; F N1 rangée neutre | |
| E08.c (liste, pastilles, pièces) | ↗ client (liste et pièces) ; M ligne de comptage ; F N1 rangée | doublon du client : la liste par pièce sort |
| E08.d, e, f (injoignables, aucun joignable, connexion en cours) | **M** sous-menu Appareils (nom, durée, Réessayer, conseil) + racine « Réessayer « X » » ; F N1 rangée dépliée | « Aucun joignable » : le conseil Wi-Fi passe en ligne grise du sous-menu |
| E08.g (pli Ajouter un appareil) | ↗ client (« + Ajouter », où l'appairage se fait vraiment) ; repli F feuille N9 | |
| E08.h (réessai raté) | M « Dernier essai à HH:MM : pas de réponse » ; F N1 | |
| E09.a à f (liste des caméras) | F N4 ; M sous-menu Caméras | reste sur le Mac : pas de route d'écriture |
| E10.a à h (formulaire de caméra) | F feuille N4.1 | « Tester et enregistrer » ; boutons dans l'ordre du HIG ; Supprimer → A06 |
| E11.a à e (Descriptions IA) | F N4.2 | interrupteur en tête ; étape 2 grisée sans clé ; plus de perte de saisie (A14) |
| E12 (onglet Connexion, accordéon) | F N2 (rangées) | l'accordéon exclusif disparaît |
| E12.1 (ordinateur) | F N2.1 ; M Connexion ▸ « Connecter un ordinateur… » ; N0.3 | |
| E12.2.a à j (iPhone) | F N2.2 ; M sous-menu Accès à distance | les étapes avancent seules |
| E12.3 (notifications) | F N2.3 ; M ligne grise du sous-menu Accès | l'abonnement reste dans l'app web ↗ |
| E12.4.a à f (code secret, jeton de lecture) | F N2.4 ; feuille N2.4c ; A15 remplace E12.4.e | |
| E12.4 étape 3 (tableau URL/PUT/JSON) | F N2.4 pli « Configuration à la main » + guide illustré ↗ | le chemin simple (app web) passe en premier |
| E13.a à d (Activité) | F N7 Historique | reste sur le Mac : pas de route d'audit |
| E14 § 1 Comptes | F N3 (entrée de la barre latérale) | |
| E14 § 2 Présence | F N5 | |
| E14 § 3 Agents IA | F N6 | |
| E14 § 4 Adresse publique, E14.c | F N2.2a (pli Avancé) | elle change l'adresse de l'étape 4 : rangée avec l'accès à distance |
| E14 § 5 Relais de confiance, E14.d (après les captures) | F N2.2a (pli Avancé) + A17 | |
| E14 § 6 Démarrage et veille, E14.e | F N8 ; N0.3 | |
| E14 § 7 Sauvegarde | F N8 (bouton vers le client) ; ↗ client pour l'export | |
| E14 § 8 Dépannage (journal, dossier, version, pannes) | F N8 ; M MB5 « Ouvrir le journal technique » | |
| E14.a, E14.b (en marche ou arrêté) | F barre latérale : entrées grisées à l'arrêt, au lieu de disparaître | |
| E15.a à e (liste des comptes) | F N3 | |
| E16 (ajouter un compte) | F feuille N3.2 | même composant que N0.2 |
| E17.a à d, f à h (fiche d'un compte) | F N3.1 | |
| E17.b (nouveau mot de passe) | F feuille de N3.1 | |
| E17.e (carte Téléphone relié) | F N5 (Téléphones, par personne) ; N3.1 en lecture avec un lien | ↗ et aussi l'app web « Mon téléphone » : on passe de 3 endroits à 2 |
| E18 (toutes les connexions) | F N3.3 | |
| E19.a à h (présence, box, téléphones) | F N5 + feuille N5.1 ; M sous-menu Présence (case auto, relever) | « Reliés » et « libres » fusionnés |
| E20.a à i (Agents IA) | F N6 + feuille N6.1 ; M ligne « Agents IA : allumés ▸ » | |

### 4.2 Alertes, menus, composants

| Ancien | Nouvel emplacement |
|---|---|
| A01 Quitter | inchangée (M « Quitter Ostal Server… ») |
| A02 Supprimer le code | inchangée (N2.4) |
| A03 Révoquer le jeton de lecture | inchangée (N2.4) |
| A04 Renoncer à l'import | inchangée (N0.1) |
| A05 Révoquer un appareil abonné | inchangée (N2.3) |
| A06 Supprimer la caméra | inchangée (feuille N4.1) |
| A07 Retirer la clé | inchangée (N4.2) |
| A08 Désactiver le compte | inchangée (N3.1) |
| A09 Couper la connexion | inchangée (N3.1, N3.3) |
| A10 Révoquer l'agent | inchangée (N6) |
| A11 Délier la box | inchangée (feuille N5.1) |
| A12 Tout couper | « Révoquer tous les agents… » (N6 en pied ; M sous-menu Agents IA), visible seulement s'il y a quelque chose à révoquer |
| A13 Sélecteur de sauvegarde | inchangée (N0.1) |
| (nouvelles) | A14 abandonner les modifications ; A15 nouveau code secret ; A16 allumer les agents ; A17 relais trop large |
| M01.a à d | MB1 à MB4, MB8 |
| M02 sous-menu Mode | gardé, plus une ligne d'effet grise (M9) |
| M03 (arrêt, 5 phases) | MB5 (Blocked, Problem), MB6 (Starting, Stopping), MB7 (NeedsSetup) |
| C01 spinner busy | N0.s (dans l'assistant) ; spinner dans le bouton ailleurs |
| C02 bandeau « migré » | F N1, une rangée en tête ; M ligne facultative « Ancienne app à supprimer » |
| C03 bandeau Démo | bande de 28 px + feuille « Se connecter » ; M MB8 |
| C04 notice locale | au pied de la page ou de la feuille concernée, [Réessayer] [✕] ; pour une action faite depuis le menu : ligne du menu (MB2, MB4) |

### 4.3 Zones hors de l'app du Mac, et surfaces externes

| Zone (inventaire § 4) | Place |
|---|---|
| Extension Météo | ↗ app web (inchangé) ; F N5 rangée en lecture + [Régler dans l'app web] ; citée dans la confidentialité de N0.1 |
| Extension Somfy | idem ; erreur de connexion remontée dans M et N1 |
| Extension Bbox | F N5 + N5.1 (seulement sur le Mac) ; M sous-menu Présence |
| Sauvegarde, export | ↗ client ; F N8 bouton qui y mène |
| Pilotage et ajout d'appareils | ↗ client ; M « Piloter dans Ostal », « Ajouter un appareil dans Ostal… » ; repli N9 |
| Création des agents | ↗ app web ; lien depuis N6 |
| Abonnement aux notifications | ↗ app web ; lien depuis N2.3 |
| Raccourcis personnels | ↗ app web ; chemin simple en tête de N2.4 |
| Mon téléphone | ↗ app web + F N5 (un seul endroit du Mac) |
| Raccourcis sur l'iPhone | iPhone ; guide illustré ↗ |
| Console Anthropic, site Tailscale, page d'autorisation, guide Raccourcis, navigateur, journal, Finder | inchangés (`system::open_help`, `open_url`) ; plus le téléchargement du client (N9), une nouvelle adresse fixe |

### 4.4 Contrôle

- 20 écrans (E01 à E20) : 19 ont une place dans la fenêtre ou dans le menu. **E08** (Appareils)
  sort vers le client et le menu ; sa seule partie propre au Mac, le réessai, reste dans le menu et
  dans N1. **E07** est réparti entre le menu et N1.
- 13 alertes : 13 gardées, et 4 ajoutées.
- 3 menus : 3 couverts (8 états MB).
- 4 composants : 4 placés.
- 10 zones externes : 10 placées.
- Sorties : 5 fonctions sortent, toutes vers un endroit qui existe déjà et qui reçoit un lien. Ce
  sont la liste des appareils, le guide d'ajout d'un appareil (avec un repli N9), les boutons de
  mode, la carte « Téléphone relié » d'E17 et la recette manuelle des Raccourcis (gardée en pli).
- **Aucune fonction perdue.**

---

## 5. Les 6 parcours clés

Règle de comptage : on compte les clics sur le Mac, le clic sur l'icône compris. Un survol qui
ouvre un sous-menu ne compte pas. La saisie au clavier n'est pas comptée. Les gestes sur l'iPhone
sont comptés à part. Les chiffres « avant » viennent des audits.

### (1) Savoir si tout va bien

| | Pas à pas | Clics |
|---|---|---|
| Avant | Icône → lire 5 lignes **grisées** (B4) ; pour le détail : « Ouvrir Ostal Server… » → défiler (G5) | 1 (lecture difficile), 2 et un défilement dans la fenêtre |
| Après | Coup d'œil à l'icône (forme et pastille) ; clic → titre = la phrase précise, lignes « Sujet : état » en texte lisible, une ligne par sujet, l'état des agents s'ils sont allumés | **0** (icône) ou **1** |

### (2) Réparer un appareil injoignable

| | Pas à pas | Clics |
|---|---|---|
| Avant | Icône → « Voir l'appareil injoignable… » → onglet Appareils → « Réessayer » | 3 |
| Après | Icône → « Réessayer « Chambre » » (racine du menu). Si ça ne revient pas : survol de « Appareils ▸ » → conseil « Vérifiez qu'il est alimenté » → aller voir l'appareil → icône → « Réessayer » | **2** (puis 2 par essai) |

### (3) Ajouter un appareil

| | Pas à pas | Clics |
|---|---|---|
| Avant | Icône → « Ouvrir Ostal Server… » → onglet Appareils → déplier « Ajouter un appareil » → lire les 3 étapes → ouvrir le client (Dock ou Spotlight) → « + Ajouter » | 6 à 7 (et une ambiguïté : « + Ajouter » est cherché dans Ostal Server) |
| Après | Icône → survol de « Appareils ▸ » → « Ajouter un appareil dans Ostal… » → le client s'ouvre sur sa fenêtre d'ajout | **2** avec un lien profond vers le client (coût § 7) ; **3** sans lien (le client s'ouvre et on clique « + Ajouter ») ; repli sans client : feuille N9 |

### (4) Ajouter une caméra

| | Pas à pas | Clics |
|---|---|---|
| Avant | Icône → « Caméras… » → « Ajouter une caméra… » → saisie → défiler jusqu'aux boutons (formulaire d'environ 1 000 px) → « Tester » → « Enregistrer » | 5 et un défilement |
| Après | Icône → survol de « Caméras ▸ » → « Ajouter une caméra… » (la fenêtre s'ouvre sur N4, feuille N4.1 ouverte) → saisie des 4 champs essentiels → « Tester et enregistrer » (barre d'actions fixe) | **3** |

### (5) Permettre l'accès depuis l'iPhone hors de la maison

Hypothèse : Tailscale est installé et connecté sur le Mac et sur l'iPhone.

| | Pas à pas | Clics Mac | iPhone |
|---|---|---|---|
| Avant | Icône → « Connecter un Mac ou un iPhone… » → (le pli « ordinateur » s'ouvre) clic sur le pli iPhone → « Activer l'accès à distance » → « Copier » | 5 | coller dans Safari (via le presse-papiers universel ou un message) |
| Avant, autorisation à donner | … → « Ouvrir la page d'autorisation » → accepter dans le navigateur → revenir → « C'est fait, activer » → « Copier » | 8 et plus | idem |
| Après | Icône → survol de « Accès à distance ▸ » → « Ouvrir sur l'iPhone… » (N2.2, au bon endroit) → « Activer l'accès à distance » → « Copier » | **4** | coller ; **3** clics et un scan si le code QR est retenu |
| Après, autorisation à donner | … → « Ouvrir la page d'autorisation » → accepter → l'étape passe seule à « Activé » (relecture toutes les 5 s) → « Copier » | **5** (dont 1 dans le navigateur) | idem |
| Ensuite, quand c'est activé | Icône → survol de « Accès à distance ▸ » → « Copier l'adresse pour l'iPhone » | **2** | coller |

### (6) Première installation jusqu'au premier appareil

Hypothèse : nouvelle maison, client déjà installé sur ce Mac.

| | Pas à pas | Clics |
|---|---|---|
| Avant | (la fenêtre s'ouvre seule) « Créer une nouvelle maison… » → « Créer une nouvelle maison » → saisie → « Créer le compte » → « Terminer » (la fenêtre disparaît) → icône → « Ouvrir Ostal Server… » → « Ajouter un appareil » (pli Que voulez-vous faire ?) → déplier l'ajout → ouvrir le client → choisir ce Mac → comparer le code → saisie → « Se connecter » → « + Ajouter » | environ 13 |
| Après | (la fenêtre s'ouvre seule) « Créer une nouvelle maison… » → « Créer » (feuille) → saisie → « Créer le compte » → « Ajouter un premier appareil dans Ostal » (N0.3) → le client s'ouvre → choisir ce Mac → comparer le code → saisie → « Se connecter » → (fenêtre d'ajout ouverte avec le lien profond, sinon « + Ajouter ») | **8**, ou **9** sans lien profond |

Récapitulatif :

| Parcours | Avant | Après |
|---|---|---|
| 1 Tout va bien ? | 1 (illisible) / 2 et un défilement | 0 / 1 |
| 2 Appareil injoignable | 3 | 2 |
| 3 Ajouter un appareil | 6 à 7 | 2 à 3 |
| 4 Ajouter une caméra | 5 et un défilement | 3 |
| 5 iPhone hors de la maison | 5 (8 et plus avec l'autorisation) | 4 (5 avec l'autorisation ; 3 avec un code QR) |
| 6 Installation jusqu'au 1er appareil | environ 13 | 8 à 9 |

---

## 6. Ce que l'angle sacrifie (à arbitrer)

- **La fenêtre n'a plus de vue de l'ensemble des appareils.** Sur un Mac serveur sans client, il
  faut ouvrir l'app web dans le navigateur pour voir la liste par pièce. La rangée Appareils de N1
  et le menu ne donnent que le comptage et les injoignables. Cela suffit pour la surveillance, pas
  pour l'inventaire.
- **Le menu devient plus riche** (6 sous-menus). Il reste court à la racine (environ 13 lignes,
  autant qu'aujourd'hui), mais une partie de l'usage se cache derrière les survols. Un utilisateur
  qui ne survole jamais trouve l'essentiel à la racine : le titre, l'action et Réglages.
- **Le mode ne se change plus dans la fenêtre.** C'est voulu (doublon), mais quelqu'un qui a ouvert
  la fenêtre doit passer par le menu.
- **Les caméras restent une grosse partie de la fenêtre**, à l'encontre de l'angle : c'est le prix
  de « pas de secret hors du Mac » et de l'absence de route d'écriture.

---

## 7. Risques et coûts de mise en œuvre en egui

| Sujet | Coût | Risque, et comment le réduire |
|---|---|---|
| Barre latérale à la place de `theme::tab` | moyen : nouveau `widgets::sidebar` (`SidePanel::left` à 176 px), `Tab` → `Dest`, mise en page refaite pour une colonne de 544 px | régressions de mise en page dans toutes les pages ; l'inventaire et le mode `--open` servent de banc d'essai pour les captures |
| Destinations profondes `Dest` (page + section + feuille) | moyen : une seule enum, utilisée par le menu (`menu.rs`), N1 et les liens ; elle remplace `open_tab` et `go_presence` | une destination qui n'ouvre pas la bonne section (le défaut d'aujourd'hui) ; à tester comme `overview.rs` (sans interface) |
| Feuilles (`egui::Modal`, présent dans egui 0.37) | moyen : 11 feuilles ; état « modifié » par formulaire ; A14 | `Modal` est une surcouche egui, pas une feuille native : pas d'animation (c'est conforme au design system), Échap doit être relié à Annuler, et le focus clavier doit être vérifié |
| Règle unique de saisie (principe 8) | faible une fois les feuilles en place : quand une feuille est ouverte, `menu::build` grise les entrées qui changent de page et ajoute la ligne « Saisie en cours : … » ; la barre latérale est bloquée par `Modal` | il faut reconstruire le menu à l'ouverture et à la fermeture d'une feuille (identifiants stables) ; à couvrir par un test sur `menu_target` : aucune entrée active ne doit être ignorée |
| Menu enrichi (6 sous-menus, éléments d'état actifs, actions directes) | moyen : `menu::build` produit un arbre ; `muda` 0.21 sait faire les sous-menus, les `CheckMenuItem` et les éléments actifs | la mise à jour sur place des sous-menus ouverts (`plan_menu`) doit garder les identifiants stables ; il faut limiter la largeur à 40 caractères dans `overview.rs` (tests) ; les actions directes (`Hub::retry`, relever la box, `Cmd::Retry`) tournent sur le fil du menu et doivent être lancées en tâche, sans bloquer |
| Montrer le résultat d'une action faite dans le menu | faible : un champ « dernier essai » dans le résumé, lu par le menu et l'infobulle | sans notification, une erreur reste invisible jusqu'à la réouverture du menu ; c'est accepté (MB4) |
| Notification système (arrêt inattendu, échec de mode) | élevé : passerelle AppKit (`UNUserNotificationCenter` via `objc2`), autorisation de l'utilisateur, ou une nouvelle crate | **demande l'accord d'Hamdi** (nouvelle crate ou code objc2 important) ; en option, hors du socle |
| Code QR de l'adresse (N2.2) | faible en code, mais il faut une crate (`qrcode` ou équivalent) absente de `Cargo.lock` | **demande l'accord d'Hamdi** ; sans elle, on garde « Copier » (4 clics) |
| Ouvrir le client, et le lien profond « Ajouter un appareil » | faible pour ouvrir le client (`NSWorkspace` par identifiant de bundle, en lecture et sans écriture) ; moyen pour le lien profond (schéma d'URL `ostal://` dans l'Info.plist du client, son gestionnaire, sa sécurité) | `system::open_url` n'accepte aujourd'hui que Tailscale : il faut une liste fermée de plus ; si le client est absent : app web, ou feuille N9 |
| Relecture de Tailscale toutes les 5 s pendant l'affichage de N2.2 | faible (lecture seule, déjà écrite) | charge négligeable ; à arrêter quand la page n'est plus affichée (règle : rien ne relit en boucle hors de la vue) |
| Lecture des extensions Météo et Somfy dans le Mac | moyen : `overview.rs` lit l'état des extensions (en interne, sans HTTP) | Somfy est un cloud tiers : ne jamais afficher d'identifiant, seulement l'état |
| Contraste des contrôles (T1) | faible : un token de contour `control_line` d'au moins 3:1 dans `design/tokens.json`, partagé avec le client | changer le token touche aussi le client : à faire dans un ticket du design system |
| Fenêtre de 760 × 620 à hauteur réglable | faible (`ViewportBuilder::with_min_inner_size`) | les captures et les mesures de débordement en démo sont à refaire ; la largeur reste fixe pour ne pas tout tester deux fois |
| Cause par famille pour « Problem » (N1) | moyen : classer l'erreur de démarrage (port, disque, données) dans `controller.rs` | ne pas promettre une cause quand on ne la connaît pas : texte de repli et journal |
| Export depuis le Mac (option N8) | moyen : réutiliser l'export du serveur en interne, avec le sélecteur de fichier rfd | contient des secrets : même règle que le client (fichier `.ostal` chiffré ou non, à vérifier avant de le proposer) |
| Volume total | environ 3 à 4 semaines de travail sur `crates/server-app` ; aucune nouvelle route serveur dans le socle | la refonte touche toutes les pages : à livrer par étapes (1 : le menu et `Dest` ; 2 : la barre latérale et les feuilles ; 3 : les pages une par une), avec la vérification complète (fmt, clippy, tests, tests node) à chaque étape |
