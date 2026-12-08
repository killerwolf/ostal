# App web Ostal sur téléphone : audit UI/UX critique

Zone : toute l'app web (`crates/server/web/`), usage visé : **iPhone, PWA ajoutée à l'écran d'accueil**.
Base : lecture du code uniquement, décrit dans `inventaire.md` (même dossier) ; les renvois « § » sont ceux
de l'inventaire. Aucune capture, aucun appareil : tout chiffre en px est un **calcul d'après le CSS**
(390 × 844, zone sûre haute 47 px, basse 34 px) et se vérifie sur iPhone avant d'être pris pour une mesure.
Les contrastes sont calculés d'après `design/tokens.json`.

Référentiels : Apple HIG iOS (barres d'onglets, barres de navigation, feuilles, cibles de 44 pt, Dynamic
Type, zones sûres), le lexique validé (`docs/refonte/lexique-propose.md`, règles R1 à R9 et « Décisions »
du 28/11/2026), le principe de la refonte : **l'espace coûte cher, tout texte, bouton ou élément est remis
en cause**. Cohérence avec l'app de bureau refondue (`claude/refonte-app-e72f4e:docs/refonte-app/audit.md`)
et Ostal Server (`docs/refonte/`).

Gravité : **bloquant** (l'écran trompe, la tâche échoue ou l'app reste coincée), **majeur** (ralentit un
geste de tous les jours, contredit HIG ou le lexique de façon visible), **mineur** (finition, rare).

---

## Synthèse

1. L'onglet Appareils est **bien conçu pour son fond** (une carte par pièce, une ligne de 44 px par appareil,
   la lampe se bascule d'un toucher, la moyenne de la pièce dans l'en-tête) : c'est ce qu'il faut garder
   (voir « À garder absolument »).
2. Il est **noyé sous ce qui le précède et ce qui le suit** : jusqu'à ≈ 625 px de cartes (état, présence,
   météo, installation) avant la première pièce, et sept boutons de réglages après la dernière.
3. **Rien n'est une vue de réglages** : tout passe par sept feuilles de 80 % de la hauteur, lancées depuis le
   bas de la liste ; une moitié de leur contenu (jeton d'agent, commandes de terminal, `.mcp.json`) n'a rien à
   faire sur un téléphone.
4. **La barre du bas mélange 4 vues et 1 action** (« Mode », qui change de nom) et double la pastille de
   l'en-tête ; « Temp. » est abrégé et son vrai titre est invisible.
5. **Le démarrage à froid sans serveur reste sur « Chargement… » sans fin**, sans message ni bouton
   (bloquant) ; la liaison perdue après coup, elle, coûte 150 à 190 px.
6. **Dynamic Type est impossible** (tout en `px`, corps 14 px, étiquettes de 11 et 12 px) ; plusieurs écrans
   dépendent de textes de 11 px (barre, ligne 3 des tuiles, plan, graphique).
7. Les gestes importants sont **invisibles** : fiche d'une lampe ou d'un volet seulement par appui long de
   500 ms, sans retour visuel ni vibration sur iOS ; poignée de feuille décorative ; pastille de pièce inerte.
8. Le **lexique n'a pas été appliqué** : « injoignable » (14 lignes), « Révoquer » (17), « jeton » (11),
   « relevé » (6), « Dehors » (3), « diffusion », « automatisation », « application ».
9. Points solides : cibles de 44 px tenues, zones sûres traitées, thèmes clair/sombre par tokens, un état
   anormal jamais montré par la couleur seule, retour immédiat des commandes, dialogue de confirmation aux
   boutons nommés.

---

## 1. Navigation

### M-01 : le démarrage à froid sans serveur ne dit rien (bloquant)
- **Constat** : `renderLost` ne s'affiche que si `state.loaded` est vrai (`app.js:2542`) et l'événement
  « liaison perdue » ne pose `lostAt` qu'après un premier état (`:2644`). Au lancement de la PWA hors
  réseau, ou le Mac éteint, la coquille vient du cache du service worker (`sw.js:39`), le jeton existe,
  `start()` ouvre le WebSocket, qui échoue : l'écran montre « Chargement… » (`app.js:793` sur Appareils,
  `:917`, `:1201`, `plan.js:534`), la pastille et le 5e onglet restent masqués, **ni bandeau, ni « Réessayer »**.
  La reprise est automatique (1 s doublée jusqu'à 15 s, `api.js:192`, `:230`) mais invisible.
- **Pourquoi** : HIG « communiquer l'état » ; c'est le cas n° 1 d'une domotique locale (Mac en veille, Wi-Fi
  coupé en sortant, Tailscale coupé). Une personne croit à un chargement lent et ferme l'app.
- **Piste** : même bandeau « La maison ne répond pas » avant le premier état, après ≈ 3 s ; « Réessayer »
  toujours visible ; jamais de « Chargement… » sans délai de sortie.

### M-02 : « Mode » n'est pas une vue, et il est en double (majeur)
- **Constat** : 5e onglet (`index.html:41`) dont le libellé **est le mode actuel** (« Présent » par défaut,
  puis « Absent », « Nuit », « Vacances », `app.js:2469-2471`) ; il ouvre une feuille, n'a jamais
  `aria-current` ; il est masqué sans mode annoncé (`:2450`), donc la barre compte 4 ou 5 entrées. La
  pastille « Mode : Présent » de l'en-tête (`app.css:67-78`) ouvre la même feuille (`:2536-2537`). Le mode
  se lit encore dans la carte « Présence » (« Mode Présent, automatique », `presence.js:63`).
- **Pourquoi** : HIG, la barre d'onglets sert à **naviguer** entre sections, pas à lancer une action ; un
  libellé qui change de mot casse le repérage (« où est Mode ? ») ; deux contrôles pour un même geste
  coûtent 28 px (pastille) + 1 onglet sur cinq (≈ 78 px de large perdus pour les 4 vues).
- **Piste** : **un seul** accès au mode. Soit la pastille/bouton « Présent » dans l'en-tête (nav bar), soit un
  contrôle de première classe en tête d'Appareils ; barre du bas à 3 ou 4 vues, toujours les mêmes.

### M-03 : « Temp. » et le titre caché « Températures » (mineur)
- **Constat** : `Temp.` (`index.html:39`) alors que la page se nomme « Températures » (`app.js:2435`) pour
  les lecteurs d'écran seulement. Aucune autre vue n'a de titre visible : seul Appareils a un `h2` « Pièces »
  (`app.js:792`).
- **Pourquoi** : une abréviation avec un point dans une barre iOS ; 78 px suffisent pour « Températures » à
  11 px (≈ 70 px). HIG : libellés courts mais entiers, un mot.
- **Piste** : « Climat » ou « Températures » (à trancher avec le lexique), ou « Temp. » supprimé si l'onglet
  devient une section d'Appareils (voir « À garder absolument » : l'accès **direct** doit rester).

### M-04 : les réglages n'ont pas de place, ils sont au bas d'Appareils (majeur)
- **Constat** : sept boutons texte en bas de la liste des pièces (`app.js:810-829`) : « Notifications »,
  « Mes connexions », « Mes agents », « Mon téléphone » (si box), « Widgets et raccourcis », « Extensions »,
  « Se déconnecter ». Ils se mettent à la ligne, 3 à 4 rangs de 44 px (≈ 130-175 px). Aucun accès depuis
  Plan, Temp. ou Caméras.
- **Pourquoi** : pour atteindre « Se déconnecter » ou « Notifications », il faut faire défiler toute la maison ;
  sur une grosse maison, c'est un long glissement. HIG : réglages dans une page dédiée (liste groupée) ou
  derrière un bouton de l'en-tête (profil, ⋯), pas dans le flux de contenu. Les libellés sont de poids égal :
  « Se déconnecter » (rare, destructif) à côté de « Notifications ».
- **Piste** : un point d'entrée unique dans l'en-tête (« ⋯ » ou initiale du compte), vers **une liste
  groupée** de 4 lignes au plus ; sortir d'ici « Extensions » (lecture seule, M-11) et « Mes agents ».

### M-05 : le chemin vers la fiche d'une lampe ou d'un volet est un appui long invisible (majeur)
- **Constat** : un tap sur une lampe la bascule, sur un volet l'ouvre ou le ferme (`tiles.js:144-152`) ;
  **pour la fiche** (courbe, informations, boutons « Allumer / Éteindre ») il faut 500 ms d'appui
  (`app.js:2744-2750`). Le retour est `navigator.vibrate(10)` (non pris en charge par Safari iOS) : **aucune
  animation d'appui**, aucun indice. Seuls l'appui long ou le clic droit y mènent ; il n'y a pas de bouton
  visible. Une prise, elle, passe par la fiche pour être commandée (3 touchers, § 12).
- **Pourquoi** : HIG « ne cachez pas les gestes courants » ; l'appui long iOS doit s'accompagner d'un retour
  tactile ou d'un aperçu (menu contextuel). La personne qui veut l'intensité, l'historique ou la raison d'un
  « injoignable » ne le découvre pas.
- **Piste** : menu contextuel natif (appui long = menu avec « Détails ») ou chevron discret ; un retour visuel
  progressif pendant l'appui.

### M-06 : la barre du bas et le haut d'écran cadrent 4 vues sans hiérarchie (mineur)
- **Constat** : `aria-current` est correct, mais toucher l'onglet actif ne remonte pas en haut ni ne revient
  à la racine (`app.js:2576`). Pas de transition entre vues (la liste est reconstruite, `app.js:2585-2588`),
  position de défilement perdue à chaque changement d'onglet (`window.scrollTo(0, 0)`, `:2587`).
- **Pourquoi** : HIG : un second toucher sur l'onglet actif remonte en haut ; l'état de chaque onglet est
  conservé quand on y revient.
- **Piste** : mémoriser le défilement par onglet ; second toucher = retour en haut.

---

## 2. En-têtes et titres

### M-07 : aucun titre visible, un logotype permanent (majeur)
- **Constat** : l'en-tête de 52 px (+ zone sûre) porte le logotype Ostal (100 × 32, non cliquable) et la
  pastille de mode (`index.html:22-29`, `app.css:56-65`). Le `h1` est `sr-only` (`:23`). Un écran qui
  défile garde ces 52 px en `position: sticky`.
- **Pourquoi** : sur un écran de téléphone, le nom de l'app est déjà sous l'icône de l'écran d'accueil et
  dans le sélecteur d'apps ; le logotype ne sert pas à se repérer. HIG : une barre de navigation porte le
  **titre de l'écran** (grand titre qui se replie au défilement) ; ici on voit la marque mais pas l'écran.
  L'app de bureau a déjà tranché : « Logo + « Ostal » : X » (`audit.md` § 1).
- **Piste** : titre de l'écran en grand titre (« Appareils », « Plan »…) qui se replie ; marque seulement
  sur l'écran de connexion.

### M-08 : titre « Pièces » et note, doubles du contexte (mineur)
- **Constat** : « Pièces » (15 px) sous les cartes d'état (`app.js:792`, `app.css:122`) : c'est le seul titre
  visible de l'app ; l'étage est répété en 11 px dans **chaque** carte de pièce quand il y a plus d'un étage
  (`tiles.js:220`, `app.js:763`). L'app de bureau retire déjà cette répétition (« Étage : X, l'étage se lit
  sur le plan », `audit.md` § 2).
- **Piste** : une seule mention de l'étage (titre de section), pas par pièce.

---

## 3. Feuilles (sheets)

### M-09 : feuille de mode qui ne se ferme pas, trois touchers pour changer (majeur)
- **Constat** : changer de mode = pastille (ou onglet) → ligne → « Fermer » ou fond (`app.js:2520-2534`
  ne ferme pas). Pendant l'envoi les 4 lignes sont `disabled` et grisées (`:2498`). Chaque ligne coûte
  72 px avec **deux lignes d'explication** (« Caméras intérieures éteintes, extérieures en diffusion. », 13 px,
  `mode.js:57-62`).
- **Pourquoi** : HIG : un choix à effet immédiat dans une feuille la ferme (ou la feuille est un menu
  contextuel) ; la phrase d'effet est utile mais ne se lit qu'une fois. Coût : 4 × 72 + 8 = ≈ 300 px pour un
  choix à 4 valeurs.
- **Piste** : un menu (liste de 4 lignes de 44 px, effet en une demi-ligne) qui se ferme au choix ; l'effet en
  sous-titre seulement du mode actif.

### M-10 : feuilles sans geste de fermeture, trop hautes, imbriquées (majeur)
- **Constat** : la poignée `#sheet .grab` est décorative (`app.css:254`, aucun gestionnaire dans `app.js`) :
  **pas de glisser vers le bas**. Fermeture = bouton texte « Fermer » (`index.html:84`), toucher le fond, ou
  Échap. Les 6 feuilles de réglages ont `min-height: 80dvh` (`app.css:253`, `app.js:1355-1359`) même quand
  elles ne contiennent que « Chargement… ». Extensions ouvre une **sous-page dans la feuille**
  (« ‹ Extensions », `app.js:1756`). La fiche de l'appareil et la fiche d'un événement partagent le même
  conteneur : le focus, l'inertie de `#app` et le titre sont réécrits à la main.
- **Pourquoi** : HIG « sheet » : geste de glisser pour fermer, grabber **fonctionnel**, détentes (medium /
  large) ; une poignée qui ne bouge pas trompe. Hauteur fixe de 80 dvh = 675 px de feuille pour 100 px de
  contenu.
- **Piste** : vraies détentes (`half` pour le détail, `large` pour les réglages), glisser pour fermer, retirer
  la hauteur minimale, titre et bouton « Terminé » (ou croix) à la place de « Fermer ».

### M-11 : les feuilles de réglages sont du contenu de poste de travail (majeur)
- **Constat** : « Mes agents » affiche un **jeton**, trois commandes de terminal, des fichiers `.mcp.json`
  et `.cursor/mcp.json` dans des zones de texte de 9 lignes (`app.js:1957-1972`, `:1859-1875`) et dit « rangez-le
  dans le Trousseau du Mac, pas dans un fichier de configuration » ; « Widgets et raccourcis » contient 10
  phrases explicatives et 11 étapes (`:2289-2416`) ; « Extensions » est en **lecture seule** et ne sert qu'à
  renvoyer au Mac (« Se règle dans Ostal Server, sur le Mac », `extensions.js:56`) ; « Mes connexions » a un
  paragraphe de 3 lignes (`:1653`).
- **Pourquoi** : on ne configure pas un agent d'IA depuis un iPhone ; copier un jeton vers un terminal qui est
  sur un autre appareil est un parcours de bureau. Texte long = lisibilité faible à 13 px et coût de défilement.
- **Piste** : ne garder sur le téléphone que ce qui est **fait pour le téléphone** (notifications de cet
  appareil, mon téléphone, mes raccourcis et mon widget, mes connexions, se déconnecter) ; renvoyer le reste à
  Ostal Server ou à l'app de bureau en **une ligne**.

---

## 4. Cibles tactiles

Résultat : **pas de violation de 44 pt trouvée** à l'examen du CSS. Vérifié : boutons (`app.css:171-176`,
`min-height: 44px`), lignes d'appareil (`:213`), onglets (`:107-108`), segmenté (`:334-337`), outils du plan
(`:402-405`), plein écran caméra (`:468-472`), lignes de légende (`:373`, `:376`), interrupteur (`:534`, 51 × 44),
cases à cocher (glyphe de 18 px mais ligne entière de 44 px, `:376-377`), lignes du choix de téléphone (52 px).
Les zones des pictogrammes du plan sont de 48 px (`plan.js`, `.phit`).

### M-12 : espacement serré entre cibles (mineur)
- **Constat** : 6 px entre les lignes-boutons d'une carte de pièce (`app.css:198-200`, `gap: 6px`) ; 4 px
  entre les pastilles de présence ; dans la rangée de réglages, 12 px entre colonnes et 0 entre rangs
  (`app.css:239`) : deux boutons de 44 px se touchent verticalement.
- **Pourquoi** : HIG recommande ≈ 8 pt entre cibles ; une lampe et son voisin à 6 px déclenchent des erreurs
  de doigt, et le bouton « Se déconnecter » touche « Extensions ».
- **Piste** : 8 px mini ; mais l'espace coûte cher, donc plutôt des lignes séparées par un filet.

### M-13 : appui sans retour (mineur)
- **Constat** : seule `.tile:active` a un état pressé (`app.css:219`) ; boutons, onglets, lignes de mode,
  lignes de légende : aucun `:active`, seulement `:hover` sur `.primary` (`:177`).
- **Pourquoi** : HIG : toute cible a un état « touché ».

---

## 5. Taille du texte et Dynamic Type

### M-14 : aucun Dynamic Type, corps de 14 px, quatre tailles de 11 à 13 px (majeur)
- **Constat** : `--web-font: 14px`, `--web-font-small: 13px` (`app.css:17-18`), tokens `caption 11`, `title 15`
  (`design/tokens.json`) ; **aucune unité relative** dans les 644 lignes ; `-webkit-text-size-adjust: 100%`
  (`:25`). Textes de 11 px : étiquettes des 5 onglets (`:111`), ligne 3 des tuiles (« pile faible »,
  « 45 % », « depuis 18:02 », `:226`), étage, légende des colonnes, texte de graphique (`:345`), valeur du
  plan (`:426`), état de caméra (`:464`). Textes de 12 px : étiquettes de formulaire, infobulle, légende du
  plan, prénom des pastilles. Seuls le titre de pièce (15 px) et les valeurs de tuile (14 px gras) montent.
- **Pourquoi** : HIG : le texte principal est à **17 pt** et suit la taille choisie par la personne
  (Réglages › Accessibilité › Taille du texte) ; ici rien ne bouge quand on la change, ce qui exclut une
  partie des utilisateurs (et la maison est souvent consultée à distance, en marchant). La ligne 3 d'une tuile
  porte l'information d'alerte (« pile faible ») en 11 px.
- **Piste** : définir la police avec `font: -apple-system-body` (ou `rem` + `font-size` du système), échelle
  en `rem`, tailles minimales de 12 px. À 390 px, passer le corps à 17 pt oblige à repenser les tuiles
  (voir M-29) : c'est pour cela que cette décision doit venir **avant** la grille.

### M-15 : textes de graphique et de plan non redimensionnables (mineur)
- **Constat** : les `<text>` SVG du graphique et du plan sont en px dans le CSS (`app.css:345`, `:419-426`),
  noms de pictogrammes tronqués à 12 caractères (`plan.js:128`).
- **Piste** : tailles relatives ; tronquer par largeur, pas par nombre de caractères.

---

## 6. Mode sombre et clair

Ce qui est bien (voir § « Ce qui marche bien ») : **aucune couleur en dur** dans `app.css` (0 hexadécimal, 0
`rgb`) ; tout passe par `var(--color-*)` ; `meta color-scheme` et deux `theme-color` (`index.html:6-8`) ;
logotype par `<picture>` (`:24-27`).

### M-16 : l'écran de lancement et l'icône restent clairs (mineur)
- **Constat** : `manifest.webmanifest:8-9` : `background_color` et `theme_color` valent `#f3f5f6` seulement ;
  les deux icônes `maskable` sont les mêmes fichiers que `any` (`:11-14`) ; `apple-mobile-web-app-status-bar-style`
  vaut `default` (`index.html:12`). Au lancement en sombre, l'écran de démarrage est **blanc** puis bascule.
- **Piste** : fond de lancement sombre via `<link rel="apple-touch-startup-image">` ou `background_color`
  sombre (le manifeste n'accepte qu'une valeur : choisir le sombre, plus proche de la nuit) ; vraie icône
  `maskable` avec zone de sécurité de 80 %. À vérifier sur appareil (le rendu de la barre d'état en `default`
  ne se déduit pas du code).

### M-17 : trois contrastes à surveiller (mineur)
- **Constat** (calculs d'après `design/tokens.json`) : la pastille d'une personne absente : `#9aa8ae` sur
  `#e9eef0` ≈ **2,1:1** en clair (`app.css:579`, `text_faint`) ; le texte secondaire 5,8:1, l'orange `warn`
  sur blanc ≈ 5,1:1 et l'accent sur `accent_soft` ≈ 5,1:1 passent. Les boutons grisés sont à 2:1
  (`app.css:182`), usage toléré pour un désactivé, mais **sans explication** pour beaucoup (M-22).
- **Piste** : texte de l'initiale absente en `text_secondary` (la barre oblique porte déjà le sens).

---

## 7. Zones sûres

Traitées pour l'essentiel : en-tête, barre du bas, corps, feuille, plein écran de caméra, écran de choix.

### M-18 : pas d'inset latéral sur trois écrans en paysage (mineur)
- **Constat** : `#login` (`app.css:310`), `.pick-head`/`.pick-body`/`.pick-foot` (`:585-613`), `.toast`
  (`:486`) n'utilisent que `--web-gutter` à gauche et à droite, sans `env(safe-area-inset-left/right)` ; le
  corps, lui, le fait (`:93`).
- **Piste** : appliquer partout le même `padding-inline: max(gutter, env(...))`.

---

## 8. Retours d'état : chargement, erreur, hors ligne, liaison perdue

### M-19 : « Chargement… » partout, jamais de squelette (mineur)
- **Constat** : un seul mot, au même emplacement que l'état vide (`app.js:793`, `:917`, `:1201`, `:1071`,
  `plan.js:534`, feuilles). Sur Temp., la note de 12 px à côté de la barre de période (`temps.js:177`) ; sur
  la courbe de la fiche, rien pendant la lecture.
- **Piste** : cartes en squelette (hauteur réservée), pour que la page ne saute pas à l'arrivée du premier
  état.

### M-20 : liaison perdue : 150-190 px de bandeau, quatre signaux, un bouton qui ne dit pas quand il agira (majeur)
- **Constat** : bandeau `#lost` de ≈ 150-190 px (titre 18 px, indice 14 px sur 2-3 lignes, « Réessayer » de
  44 px, `app.css:81-89`), en plus de : la note « Dernières valeurs connues. Lu à 18:42. » (`app.js:857`),
  la grille à 55 % d'opacité (`app.css:241`), la pastille grise (`:77-78`) et le 5e onglet grisé. La reprise
  est automatique, le bouton « Réessayer » ne le dit pas. Le tap sur le mode **ne fait rien, sans message**
  (`app.js:2477`, `aria-disabled` seulement). Les lignes d'appareil restent commandables : un tap envoie, puis
  toast « La commande n'a pas pu être envoyée. » (`app.js:204-220`).
- **Pourquoi** : trois signaux de l'état suffisent à ≈ 40 px ; le reste coûte une demi-pièce. L'indice cite
  « Tailscale » à une personne qui n'a pas à le savoir (`api.js:53`).
- **Piste** : une bande fine (≈ 36 px) « La maison ne répond pas · Nouvelle tentative… » en haut ; tuiles
  inertes avec leur dernière valeur ; l'indice en détail, derrière un toucher.

### M-21 : un appareil qui ne répond plus : le fait, jamais la cause ni l'action (majeur)
- **Constat** : la ligne dit « injoignable » + « depuis 18:02 » (`app.js:279-283`) ; la carte d'état dit
  « « Garage » est injoignable. » mais **n'est pas un bouton** (`app.js:306-340`) ; la fiche d'un appareil
  injoignable n'a **ni bouton, ni aide, ni heure** au-dessus du dépliant « Informations techniques »
  (`app.js:1452-1466`, `:1487`) : pour « Dernière communication » il faut 3 touchers (ligne, fiche, dépliant).
  Seule la panne d'ensemble donne un conseil (« Vérifiez le Wi-Fi du Mac », `tiles.js:278-281`).
- **Pourquoi** : HIG : une erreur dit **quoi faire**. Le lexique (R3) demande « ne répond plus » partout.
- **Piste** : la phrase d'état devient un bouton qui ouvre l'appareil fautif ; la fiche d'un appareil qui ne
  répond plus affiche la dernière communication en tête et « Vérifier maintenant ».

### M-22 : boutons grisés sans raison (mineur)
- **Constat** : « Choisir ce téléphone » grisé tant qu'aucune ligne n'est cochée, sans phrase (`app.js:666`) ;
  les lignes de mode pendant « Envoi… » (`:2498`) ; « Envoyer un essai » avec raison (`:2145`, bien) ;
  « Installer mes raccourcis » avec la raison de l'adresse (`:2359`, bien). La règle « un bouton grisé dit
  pourquoi » (`app.css:186`, `.why`) n'est pas tenue partout.
- **Piste** : appliquer la règle partout ou ne pas griser.

---

## 9. Accessibilité

Points valides : `lang="fr"`, `aria-current` sur l'onglet actif, `role=dialog`/`alertdialog` + `aria-modal`
+ `inert` sur le fond, retour du focus à l'élément d'origine (`app.js:1355-1384`), piège à focus du
dialogue (`:2717-2739`), `role=alert` pour le bandeau et les erreurs, `role=switch`, graphique `role=img`
avec légende tabulaire équivalente (`temps.js:89-122`), `aria-label` complet sur les lignes d'appareil
(`app.js:301`), pastilles de présence `role=img` avec phrase, état d'anomalie **toujours** doublé d'un mot ou
d'une icône (orange + « injoignable », `app.css:233-235`).

### M-23 : un `div` cliquable et un graphique muet (mineur)
- **Constat** : la vignette de caméra (`div.cam.ok`) est cliquable sans rôle ni focus ; seul le petit bouton
  plein écran l'est (`app.js:1230-1236`, `:2769-2773`). L'infobulle du graphique est `aria-hidden`
  (`temps.js:87`) : le survol/glissé n'a pas d'équivalent vocal, la légende en tient lieu.
- **Piste** : faire de la vignette un bouton (nom + état) ; l'équivalent vocal du curseur par flèches existe
  déjà (`temps.js:265-272`), le dire dans l'`aria-label`.

### M-24 : le titre de page change de nom mais pas de place (mineur)
- **Constat** : `h1#title` mis à jour à chaque onglet (`app.js:2581`) : bien pour VoiceOver. Le titre
  d'une feuille `h2#sheet-title` est écrit à la main avant d'appeler `showSheet`, sans `aria-live`.
- **Piste** : rien à corriger tant que les titres sont visibles (M-07).

---

## 10. Lexique (écarts avec les Décisions du 28/11/2026)

### M-25 : le lexique n'est pas appliqué (majeur)
Occurrences relevées (hors commentaires) :

| Écart | Règle | Occurrences (exemples) |
|---|---|---|
| « injoignable » / « joignable » | R3 : « ne répond plus » / « répond » | 14 lignes : `tiles.js:7`, `:265-268`, `:295` ; `app.js:276`, `:1227`, `:1497` ; `temps.js:140` ; `plan.js:215`, `:447` ; `push.js:206` |
| « Révoquer » | Décision 1 : « **Retirer l'accès** » | 17 lignes : `app.js:1833`, `:1998`, `:2158`, `:2163`, `:2272-2273`, `:2279`, `:2331`, `:2338`, `:2382`, `:2405`, `:2017` |
| « jeton » | R5 : « accès » / « accès du widget » | 11 lignes : `app.js:1959`, `:1966-1972`, `:2193-2199`, `:2273` (« Jeton révoqué ») |
| « relevé » | R5, R7 : « vérifier », « vérifié à » | 6 lignes : `extensions.js:38-43`, `:108-111` ; `app.js:408` |
| « Dehors » | R2 : « À l'extérieur » | 3 lignes : `app.js:408`, `plan.js:543`, `extensions.js:44` (étiquette vocale) |
| « diffusion », « Éteinte en mode… » | Décision 2 : En direct / Surveillance / **Arrêtée** | `mode.js:22`, `:27`, `:58` |
| « flux » | R5 | `cameras.js:61`, `:69`, `:106` (« Flux interrompu, reprise… ») |
| « automatisation(s) » | R7 : « automatismes » | `app.js:1906`, `:2272` ; `agents.js:54` ; `mode.js:37` |
| « application » | R7 : « app » | `plan.js:11` (« l'application de bureau ») |
| « cloud » | R5 | `extensions.js:81` (« le cloud de Somfy ») |
| « téléphone libre » | A tranché : « Non attribué » | `presence.js:112` |
| « Appel(s) » (agent) | « Dernière utilisation » | `agents.js:145` |
| « Allumées/Activées » d'un service | R1 : Actif/Inactif | `app.js:2062` (« Notifications activées sur le serveur » et « Coupées ») |
| « Libre » (niveau d'agent), « Relais de confiance » | Décisions 3 et 4 | non rencontrés dans l'app web |

La phrase d'état est **jumelle** de `protocol::status` (Rust) : tout changement de « injoignable » doit
être fait dans les deux (`tiles.js:254-341` et `crates/protocol/src/status.rs`) et dans le test
`tiles.test.mjs`.
« Matter » : **aucune occurrence** dans les textes visibles : la règle R6 est respectée.

---

## 11. Cohérence avec l'app de bureau refondue et Ostal Server

### M-26 : trois principes de la refonte de bureau non repris (majeur)
- **Constat** (comparaison avec `audit.md` du bureau, §§ 0-2) :
  - **Phrase d'état quand tout va bien : X** au bureau (36 px) ; le web garde **≈ 90 px** (« La maison va bien. »
    + détail + « À jour à… », `app.js:306-340`).
  - **Présence dans la barre : D** (dans le menu du mode) ; le web a **une carte de 75-90 px** à part
    (`app.js:344-371`).
  - **« + Ajouter » déplacé hors du principal** ; le web y renvoie dans l'état vide : « Ajoutez-en depuis l'app
    Ostal sur le Mac (« + Ajouter ») ; l'onglet Appareils d'Ostal Server explique comment. » (`app.js:793`),
    phrase de 2 renvois à deux applications et deux noms différents.
  - **Pastille de température de pièce : G, « un clic ouvre Températures »** au bureau ; **inerte** sur le web.
  - Étage répété par carte : X au bureau, présent sur le web (M-08).
- **Pourquoi** : la même maison sur deux surfaces doit répondre pareil.
- **Piste** : suivre les verdicts du bureau (« tout va bien = rien ») ; harmoniser les mots avec Ostal Server
  (« Actif/Inactif » est déjà bon sur les extensions).

### M-27 : le plan est en lecture seule et renvoie au bureau (mineur)
- **Constat** : « Le plan se dessine dans l'application de bureau. » (`plan.js:11`) ; sans plan, tous les
  appareils tombent dans « Sans pièce » : l'organisation par pièce, **cœur de l'onglet Appareils**,
  dépend d'un dessin qu'on ne peut pas faire depuis le téléphone.
- **Piste** : accepter la limite, mais dire dans l'état vide d'Appareils « Dessinez le plan sur le Mac pour
  grouper par pièce » plutôt que laisser une liste plate nommée « Sans pièce ».

---

## 12. Ce qui coûte de la place

Calculs sur 390 × 844, standalone ; hauteurs CSS ± quelques px.

### 12.1 Avant la première pièce, sur Appareils

| Élément | Source | Hauteur ≈ |
|---|---|---|
| Zone sûre haute | `app.css:59` | 47 |
| En-tête (logotype + pastille) | `app.css:56-65` | 52 |
| Marge haute du corps | `:92` | 12 |
| Carte d'état « La maison va bien. » | `app.js:306-340`, `:127-132` | 90 |
| Carte « Présence » | `:344-371`, `:565-580` | 75-90 |
| Carte « Dehors » (si extension) | `:397-410`, `:630-633` | 88 |
| Carte « Installer sur l'iPhone » (tant que raccourcis/widget manquent) | `:715-752`, `:156-165` | 155-160 |
| Titre « Pièces » | `:792`, `:122` | 25 |
| Espaces de 12 px entre blocs | `:97` | 12 × (blocs visibles) |

- **Meilleur cas** (état seul) : 47 + 52 + 12 + 90 + 12 + 25 + 12 ≈ **250 px**, soit 30 % de l'écran.
- **Pire cas** (tout allumé, sans demande d'agent) : ≈ **625 px** sur 761 px visibles au-dessus de la barre :
  **il reste ≈ 135 px** pour la première pièce, soit son en-tête et une ligne. Chaque demande d'agent ajoute
  ≈ 200 px au-dessus.
- Sous la liste, **130-175 px** de réglages (M-04).

### 12.2 Autres postes (et gain estimé si retiré)

| Poste | Constat | Gain ≈ |
|---|---|---|
| Logotype de l'en-tête | marque répétée sur 4 vues, non cliquable (M-07) | 0 à 8 px de hauteur, **100 px de largeur** |
| Pastille de mode **et** 5e onglet | double accès (M-02) | 1 onglet = 78 px de large |
| Carte d'état quand tout va bien | `app.js:306-340` | 90 + 12 |
| Ligne « À jour à 18:42 » | `app.js:339`, 13 px, 18 px de haut | 24 (inutile, l'état est vivant) |
| Carte « Présence » en pleine carte | 75-90 px pour une phrase | 80 si fondu dans le mode |
| Carte « Dehors » | 88 px pour 3 chiffres | 80 si dans la barre ou la page Climat |
| Bloc « Installer sur l'iPhone » | 155-160 px | tout, après installation, ou un lien dans les réglages |
| Titre « Pièces » | un seul titre visible de l'app | 37 |
| Étage répété | 15 px par carte à étages | ≈ 15 × n pièces |
| Note de liaison perdue + bandeau | (M-20) | ≈ 110 |
| Feuille `tall` forcée à 80 dvh | `app.css:253` | jusqu'à 400 px de vide |
| Feuille de mode, 2 lignes d'effet par mode | 4 × 72 px | ≈ 100 |
| Cartes d'événement : capture 112 × 63 px + 4 lignes | 89 px par ligne ; 60 événements chargés | page très longue |
| Barre du plan : étages, 3 outils zoom, légende (3 mots) | `plan.js:178-216` | ≈ 90 (les outils en doublent le pincement) |
| Graphique de Temp. : 260 px + barre de période 44 px | `temps.js:205` | à garder, c'est la page |
| Légende de Temp. : 24 px d'en-tête + 44 px par capteur | `app.css:371-373` | 0 : lisible, mais compter 44 × n |
| Bouton « Fermer » texte dans l'en-tête de feuille | 52 px de barre | remplacé par glisser |

### M-28 : la liste des cartes avant les pièces est un défaut de hiérarchie (majeur)
- **Constat** : les quatre blocs de § 12.1 sont **plus hauts que les pièces** auxquelles ils précèdent (aucun
  ne se touche), et la phrase d'état « tout va bien » est écrite chaque fois.
- **Pourquoi** : « usage visé : ouvrir, voir, allumer ou éteindre, fermer » : la tâche est dans les pièces.
- **Piste** : seul ce qui est **anormal** passe devant ; le reste après, ou ailleurs.

### M-29 : deux colonnes à 390 px tronquent les noms (majeur)
- **Constat** : `.rooms` en 2 colonnes (`app.css:189`) donne ≈ 173 px par carte, ≈ 121 px de texte
  (`app.css:213-224`) : « Thermomètre chambre » et « Lampe du bureau »…  perdent leur fin (« … ») ; le
  `title` de secours est inutile au toucher (`app.js:293`). Deux appareils nommés « Lampe du salon … » et
  « Lampe du salon … » deviennent identiques.
- **Pourquoi** : un nom tronqué empêche d'identifier ce qu'on commande ; HIG : lignes lisibles, pas de
  coupe sur l'identifiant principal.
- **Piste** : une colonne en lignes de 44 px, nom entier, valeur à droite ; ou n'afficher en 2 colonnes que
  les pièces à noms courts. À trancher avec M-14.

---

## 13. Tuiles et températures : points faibles de l'existant à ne pas confondre avec ce qu'il faut garder

### M-30 : la moyenne de pièce est inerte et seule (majeur)
- **Constat** : la moyenne (`app.js:832-837`, `span.pill`) n'est pas un bouton ; elle ne mène ni à l'onglet
  « Temp. » ni à une fiche de pièce. Elle est calculée seulement sur la température ; **aucune humidité
  de pièce**, ni min ni max ; « pile faible » **remplace** l'humidité d'un capteur (`tiles.js:141-142`).
- **Piste** : pastille cliquable vers la page des températures positionnée sur cette pièce.

### M-31 : « Temp. » trie par identifiant, pas par pièce (mineur)
- **Constat** : `byId` (`temps.js:45`) : deux capteurs de la même pièce ne sont pas voisins ; le libellé
  `Nom (Pièce)` doit être lu ligne à ligne (`temps.js:135`). Pas de moyenne par pièce. À partir de 8
  capteurs, des courbes **tiretées** (`temps.js:63`) deviennent difficiles à distinguer à 360 px.
- **Piste** : trier ou regrouper par pièce, couleur par pièce.

---

## 14. Ce qu'il faut garder absolument

### 14.1 (a) Les tuiles par pièce : ce que fait l'app aujourd'hui

- **Il n'existe pas « une tuile contenant tous les capteurs »** au sens strict : il existe **une carte par
  pièce** (`article.room`, `app.js:754-766`) qui contient **une ligne par appareil**, capteurs compris
  (lampes, prises, volets, portes, thermomètres, boutons), triés par nom (`tiles.js:202`) ; la pièce est
  trouvée d'après la **pose de l'appareil sur le plan** (`tiles.js:168-197`), d'où les groupes « Sans pièce » et
  « Ponts ».
- **En-tête de carte** : nom de la pièce + **température moyenne** des thermomètres joignables
  (0,1 °C, `tiles.js:229-243`).
- **Signalement de la pièce par la carte entière** : teinte Lueur si **une** lampe est allumée ; bordure orange
  si **un** appareil ne répond pas (`app.js:847-850`).
- **Chaque ligne** : icône d'état, nom, **une valeur lisible** (« Allumée », « 21,4 °C », « Fermée », « Ouvert
  40 % ▲ »), ligne 3 d'exception (humidité, « pile faible », « depuis 18:02 »). Une lampe se bascule d'**un
  toucher**, un volet s'ouvre/ferme d'un toucher, avec retour immédiat (`app.js:204-220`).
- **À ne pas perdre** : (1) le **regroupement par pièce** hérité du plan ; (2) **la moyenne de pièce** visible
  sans toucher ; (3) la **carte qui change d'aspect** quand quelque chose est allumé ou en panne ; (4) la
  **valeur directe** (pas d'icône muette) ; (5) la **commande d'un toucher** pour lampes et volets (et **non**
  pour les prises : choix voulu, `tiles.js:151`) ; (6) l'humidité sur la ligne d'un capteur ; (7) la
  **ligne de 44 px** ; (8) les mots d'exception : « injoignable », « pile faible », « depuis HH:MM » (à
  reformuler, pas à supprimer).
- **Ce qui manque** si l'intention est « une tuile par pièce avec tous les capteurs » : un **bloc capteurs
  de la pièce** (température moyenne + humidité + pile faible en une ligne), plutôt qu'une ligne par
  thermomètre au milieu des lampes.

### 14.2 (b) La page de toutes les températures, accessible directement

- **Un onglet** de premier niveau, « Temp. », **un toucher** depuis n'importe quelle vue (`index.html:39`).
- **Un graphique, tous les capteurs** (une couleur fixe par capteur, tirets au-delà de 8) ; durée **1 h /
  24 h / 1 semaine**, défaut 24 h, mémorisée (`temps.js:11-35`) ; **curseur** au toucher avec une ligne qui
  liste chaque capteur à l'instant touché (au-dessus du graphique sur téléphone, `app.css:357-362`).
- **Une légende en tableau** : **Capteur · Actuel · Min · Max**, case à cocher par ligne (courbes masquables,
  mémorisées), « ⊘ injoignable » en orange pour un capteur qui ne répond plus (`temps.js:128-149`).
- Données : `GET /api/devices/{id}/history` par capteur, relu chaque minute (10 min en semaine).
- **À ne pas perdre** : l'accès direct (1 toucher) ; **tous** les capteurs sur **un** graphique ; la légende
  avec valeur actuelle + min + max ; les courbes masquables ; la période ; le curseur lisible ;
  l'équivalent clavier et la table pour les lecteurs d'écran.
- **Ce qui manque** : la **moyenne par pièce**, le **regroupement par pièce** et l'**humidité**.

---

## 15. Ce qui marche bien

1. **Cibles de 44 pt** tenues presque partout, y compris les outils du plan et les cases de la légende
   (§ 4) ; pas de cible à corriger.
2. **Zones sûres** traitées sur les six zones qui comptent (en-tête, barre, corps, feuille, plein écran de
   caméra, choix du téléphone).
3. **Thèmes par tokens** : 0 couleur en dur ; clair/sombre suivent le système ; logotype par `<picture>`.
4. **Un état anormal n'est jamais la couleur seule** : orange + icône + mot (« injoignable », « pile faible »),
   `app.css:233-235`, `:381-382`, `:432-441`.
5. **Retour immédiat des commandes** : contour accent, valeur à 60 %, garde contre le double envoi
   (`app.js:204-220`, `app.css:236-237`, `tiles.js:8-9`).
6. **La phrase d'état est celle du Mac, mot pour mot**, essayée par `tiles.test.mjs` ; elle compte des
   catégories, pas des appareils (« Une chose à regarder »).
7. **Le dialogue de confirmation aux boutons nommés** `[Annuler][Couper]`, focus sur « Annuler »,
   piège à focus (`app.js:159-190`) : mieux que `confirm()` du navigateur.
8. **Le plan** : gestes (pincement, glissement) déjà au point, nom + valeur toujours visibles, cible de 48 px,
   pictogrammes à taille constante (`plan.js:1-6`).
9. **Les caméras** : au plus 4 vignettes lues à la fois, arrêt quand la page est cachée, repli en plein
   écran CSS sur iPhone, retour par le geste du système (`app.js:964-1345`) ; le « bien » de la batterie
   et du réseau mobile.
10. **Sécurité visible** : jetons jamais dans l'URL ni gardés après la feuille, `textContent` partout.
11. **Reprise réseau** : réveil après 15 s, reconnexion, historique de `seq` (`api.js`, `app.js:2781-2811`).
12. **Absence de « Matter »** dans les textes visibles (R6).

---

## 16. Les 10 problèmes les plus importants (ordre de traitement)

| Rang | Problème | Gravité | Pourquoi ce rang |
|---|---|---|---|
| 1 | **M-01** Démarrage à froid sans serveur : « Chargement… » sans fin, ni bandeau ni bouton | bloquant | échoue le jour où la maison ne répond pas |
| 2 | **M-28** Quatre cartes (≈ 90 + 80 + 88 + 158 px) avant la première pièce ; pire cas 625 px sur 761 | majeur | pénalise chaque ouverture |
| 3 | **M-04** Les réglages n'ont pas de place : sept boutons au bas de la liste | majeur | accès aux comptes et aux notifications enterré |
| 4 | **M-02** « Mode » est une action dans une barre de vues, doublée par la pastille | majeur | structure la barre, change tout le reste |
| 5 | **M-14** Aucun Dynamic Type, corps 14 px, textes de 11-12 px porteurs d'alerte | majeur | à décider avant la grille (M-29) |
| 6 | **M-05** La fiche d'une lampe ou d'un volet : appui long sans retour ni indice | majeur | gestes cachés, écart avec HIG |
| 7 | **M-29** Noms tronqués par deux colonnes (≈ 121 px de texte) | majeur | on ne sait pas ce qu'on allume |
| 8 | **M-21** Un appareil qui ne répond plus : le fait, jamais la cause ni l'action | majeur | l'usage « voir pourquoi » échoue |
| 9 | **M-10** Feuilles : poignée décorative, pas de glisser, 80 dvh forcés, sous-pages dedans | majeur | toutes les feuilles |
| 10 | **M-25** Le lexique n'est pas appliqué (« injoignable », « Révoquer », « jeton »…) | majeur | 60 lignes, à faire en un passage, côté Rust aussi |

Viennent ensuite : M-11 (réglages de poste de travail), M-20 (liaison perdue), M-09 (feuille de mode),
M-07 (logotype, pas de titre), M-26 (retard sur le bureau), M-30 (moyenne inerte).

Le travail de **conception** à produire en premier : **la place du mode, des réglages et de l'état d'alerte**
(M-02, M-04, M-28, M-21). Tout le reste en découle.
