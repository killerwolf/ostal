# Charte v2 de l'app web mobile d'Ostal (iPhone, PWA) : coins droits, écran = conteneur

Statut : révision du 02/12/2026, après l'essai de la version livrée par Hamdi. Remplace la charte du gabarit v1
(`GABARIT-MOBILE.md` est réécrit en v2 à partir de ce texte). Les couleurs, la typographie, les mots du lexique et
les cibles de 44 pt ne changent pas. `design/tokens.json` n'est **pas** modifié (il sert aussi à l'app de bureau) :
les valeurs ci-dessous sont une surcharge propre au mobile, à reporter dans `tokens.css` (`--radius: 0`).

> **Révision du 08/12/2026 (rayons et plan)** : Hamdi préfère les arrondis d'avant. Les rayons de la v1 reviennent
> (tableau du § 3, colonne « Avant ») pour tout ce qui ne va pas d'un bord à l'autre de l'écran : pastilles, boutons,
> interrupteurs, cases, segment, feuille, dialogue, vignettes d'événement, marqueurs de courbe. Ce qui était une carte en
> v1 (sections de pièce, listes, ligne d'alerte, boutons et champs pleine largeur, vignettes de caméra, toast, bandeaux)
> redevient une carte arrondie à 12, à 16 px des bords, 8 px entre deux cartes : la règle « l'écran est le conteneur »
> (§ 1.2, § 2) ne vaut plus que pour la barre d'onglets, l'en-tête, les graphiques et le plan.
> Le plan a ses pastilles rondes de 36 pt et une marge d'ajustement : voir `docs/web-app.md`, section Plan.

## 1. Le retour d'Hamdi

1. **Plus aucun arrondi** : tuiles, pastilles, feuilles, boutons, champs, segments, cases, interrupteurs, pastilles de
   couleur, pastilles d'appareils du plan, vignettes. `border-radius: 0` partout dans l'interface.
2. **Plus de « boîte dans la boîte »** : une tuile ne vit plus dans une carte avec une marge autour et une marge dedans.
   Sur téléphone, **l'écran est le conteneur** ; densité maximale.

Seule exception : le **cadre du téléphone** des maquettes (`border-radius: 40px` sur la racine), qui est le matériel,
pas l'interface. Les icônes Lucide gardent leurs bouts de trait arrondis : c'est le dessin de l'icône, pas un conteneur.

## 2. Règles de conteneur

1. **Un seul retrait horizontal : 16 px.** Le texte et les icônes s'alignent à 16 px du bord de l'écran. Raisons :
   lisibilité, coins physiques arrondis et zones sûres latérales de l'iPhone, alignement sur le grand titre (34 pt à 16 px).
   Aucun conteneur n'ajoute la sienne : ni carte, ni bord de boîte, ni padding interne en plus. Le retrait se mesure
   au bord **visible** de l'élément ; une cible tactile peut être plus large que ce qu'on voit (voir § 5).
2. **Pleine largeur (393 px, 0 de marge)** : sections, rangées, ligne d'alerte, segment, graphique, vignettes de caméra,
   plan, boutons principaux, feuilles. Les traits de séparation (1 px `line`) vont aussi d'un bord à l'autre.
3. **Séparer sans espacer** : entre deux pièces ou deux groupes, 0 px d'espace. C'est un **aplat** (bande d'en-tête de
   section en `surface`, rangées sur `bg`, bande de 8 px en `bg` dans une feuille) ou un **trait**. Aucune ombre.
4. **Échelle d'espacement : 0, 4, 8, 16 px seulement.** 12 et 24 disparaissent (y compris `gap`, `padding`, `margin`).
5. **Cibles de 44 pt conservées** : tout ce qui se touche fait au moins 44 pt de haut ; rien sous 12 px (sauf les
   libellés d'onglet, 10 px) ; contraste ≥ 4,5:1 pour le texte.
6. **Pas de pastille-bulle** : une lecture de capteur est une **icône + un texte nus** (« 46 % », « Fermée »,
   « Pile faible » en warn), espacés de 16 px, chacun une cible de 44 pt de haut.
7. **Couleurs** : toujours et seulement les jetons de `design/tokens.json`, clair et sombre.

## 3. Jetons révisés (avant → après)

| Jeton | Avant (v1) | Après (v2) |
|---|---|---|
| Rayon de tuile / carte de liste / alerte | 12 / 12 / 12 | **0** |
| Rayon de pastille (mode, capteur, température) | 16 / 16 / 18 | **0** (le mode = bloc d'aplat de 32 px de haut) |
| Rayon de contrôle : bouton, champ, segment, case | 12 / 10 / 9–12 / 4 | **0** |
| Rayon de feuille (haut) / poignée | 20 / 3 | **0 / 0** |
| Interrupteur : piste / pouce | rayon 16 / rond 27 | **rectangle 51 × 31 / carré 27 × 27** |
| Pastille de couleur de légende | rond 12 | **case carrée 22** (voir § 6) |
| Écart entre deux tuiles | 12 | **0** (aplat ou trait) |
| Marge de l'écran (padding de `<main>`) | 8 16 16 | **0**, le retrait de 16 est dans chaque rangée |
| Marge intérieure d'une tuile (nom, icône) | 1 + 12 | **16** |
| Écarts internes (icône ↔ nom, entre lectures) | 12 et 4 | **16 et 4** |
| En-tête de pièce | 48 mini (+ 48 par ligne de grappe) | **44 fixe** |
| Rangée d'appareil | 45 (1 + 44) | **45 (inchangé)** |
| Ligne d'alerte | 44 + marge 0 16 + 12 d'écart | **44 pleine largeur, 0 d'écart** |
| Bouton principal | 50 | **48** |
| Champ | 50 | **rangée 76 : 8 + libellé 20 + 4 + champ 44** |
| Barre de feuille | 52 (+ 4 + 16 de marges) | **44 (trait bas inclus)** |
| Poignée de feuille | 36 × 5, zone 16 | **36 × 4, zone 16** |
| Largeur utile d'une rangée de pièce | 361 (361 − 2 − 24 = 335 de contenu) | **393 (361 de contenu)** |

Inchangés : segment 36 visibles dans 44, hauteur d'onglets 83, zone sûre haute 54, rangée de titre 52, échelle
typographique (sauf « Title 2 22/28 » qui sert au bloc de température).

## 4. Pourquoi un seul retrait de 16 px, et des cibles de 44 pt

Le retrait de 16 px est la seule marge qui reste, parce qu'à 0 le texte toucherait le bord de verre arrondi de
l'iPhone (zones sûres latérales en paysage, coins physiques) et ne serait plus aligné sur le grand titre ni sur
la barre d'onglets. Tout le reste de la marge passait dans la boîte : la supprimer rend 32 px de largeur au contenu
(361 → 393, +8,9 %) sans rien raccourcir. Les 44 pt sont une règle d'accessibilité (HIG, motricité), pas de décor :
la densité vient des marges et des cartes retirées, jamais d'une rangée sous 44.

## 5. Composants recotés (largeur 393, tout à coins droits)

- **En-tête de vue** : rangée de 52, `padding: 0 0 0 16px`, grand titre 34/41/700 ; à droite le **mode** = bloc d'aplat de
  32 px de haut (zone 44), `padding 0 8`, Subheadline 600, chevron 14 (Présent : fond `lueur`, texte `on_lueur` ;
  autres : `accent_soft`, trait 1 px `accent`, `accent_text`), puis « ⋯ » (lien 56 × 44, icône 24 à 16 px du bord).
  Sur les vues sans « ⋯ », le lien du mode porte `padding-right: 16`. En mode Modifier : « Terminé » (lien 44, accent_text 600).
- **Ligne d'alerte** : lien de 44, **pleine largeur**, fond `banner_warn`, triangle warn 20 à 16 px, texte Subheadline 600,
  « Voir › » à droite à 16 px. Posée entre le titre et la liste, 0 d'écart (coûte 44, et non plus 56).
- **Section de pièce** (`<section>`, ex-tuile) : pleine largeur, fond `bg`, trait bas 1 px `line`. Hauteur =
  **44 (bande d'en-tête) + 45 × rangées + 1** (+ 2 si trait warn). Démo : Salon 135, Cuisine 135, Entrée 45, Chambre 90.
  - **Bande d'en-tête** 44 en aplat `surface` ; pièce allumée : aplat `tuile allumée` (#383a32 sombre, #fdf3e0 clair), sans
    bord. Nom Headline à 16 px ; à droite les lectures nues (icône 16 + texte 15, cible 44 de haut et 44 de large au
    mini, 16 d'écart), puis le **bloc de température**.
  - **Bloc de température** : aplat teinté du palier (`temperature.stops` à 28 %), coins droits, **collé au bord droit et
    sur toute la hauteur de la bande (44)**, `padding 0 16`, Title 2 22/28/600, texte `text`. Absent s'il n'y a pas de
    température. Pas de boîte flottante, pas de marge à droite.
  - **Pièce à problème** : trait de 2 px `warn` en haut de la section et la rangée fautive dit « Ne répond plus » en warn
    (600). Pas de barre latérale colorée.
  - **Rangées** 45 (trait haut 1 px `line` + 44) sur `bg` : partie gauche = lien (icône 24 à 16 du bord, écart 16, nom
    Body, valeur 15 `text_secondary` à droite) ; contrôle = frère `<button>` ou `<input role="switch">`, jamais dans le lien.
- **Contrôles carrés** : interrupteur = piste **51 × 31** (rectangle) et curseur **27 × 27**, `padding 2` ; cible = `label` 75 × 44
  (8 + 51 + 16, bord visible à 16 du bord de l'écran) ; piste `lueur` (lampe) / `ok` (prise) ; éteint : `surface_alt` + trait
  1 px `control_line`. Bouton de volet : cible **60 × 44** (8 + **36 × 36** visible + 16), fond `surface_alt`, trait 1 px `line`.
  Case à cocher : carré **22 × 22**, cible 44 (la rangée entière est son `<label>`). Choix unique dans une liste : **coche à droite**, pas de rond.
- **Feuille** : coins droits, pleine largeur, voile sur la racine (un lien vers l'écran d'origine). Hauteur =
  **bord 1 + poignée 16 + barre 44 + contenu + zone sûre 34**. Poignée = rectangle 36 × 4 à 4 px du haut. Barre : titre
  Headline centré, « Fermer » à droite (à 16 px), trait bas 1 px. Contenu en **rangées pleine largeur à traits fins** ; deux groupes sont
  séparés par une **bande d'aplat `bg` de 8 px** ; un pied de note (Footnote) se pose en aplat `bg`. Bouton principal
  collé aux bords. Dessinées : lampe **219** (avant 245), Réglages **405** (avant 443).
- **Liste** (Réglages, choix) : rangées de 44 pleine largeur, `padding 0 16`, traits pleins de bord à bord (plus de trait
  inset), valeur 15 à droite, chevron 16 `text_faint` ; plus de carte de liste groupée.
- **Bouton** : principal 48, pleine largeur, collé aux bords, fond `accent`, texte blanc Body 600 ; secondaire : `surface_alt`
  + trait haut et bas 1 px `line` ; destructif : texte `error` sur `surface_alt` ; grisé : 45 % et sa raison en Footnote.
- **Champ** (connexion) : rangée pleine largeur « libellé au-dessus, champ dessous » **sans boîte** : libellé Subheadline à
  16 px, champ 44 sur fond `surface`, trait bas 1 px `control_line`, texte Body à 16 px ; erreur : trait bas `error`
  + icône ✕ et message Subheadline `error` dessous.
- **Segment** : pleine largeur, **3 cases égales** à coins droits, 36 visibles dans une rangée de 44, traits fins
  `control_line` (haut, bas, verticaux) ; case choisie en aplat `accent_soft` + texte `accent_text` 600.
- **Case de légende** (Températures) : voir § 6.
- **Vignette de caméra** : lien **393 × 221** (16:9), 0 de marge, séparées par un trait de 1 px ; nom Headline blanc en bas
  à gauche sur `rgba(0,0,0,0.45)`, état à droite à 16 px.
- **Plan** (révisé le 08/12) : sans cadre, marge d'ajustement de 26 px ; pièces en aplats teintés ; pastilles d'appareil
  **rondes de 36** (cible de 48), écartées quand elles se touchent ; segment d'étages (s'il y en a au moins deux) en retrait
  de 16 px sous le titre.
- **Squelette** : bande pleine largeur de 89 (en-tête 44 + rangée 45) avec deux barres carrées `surface_alt`, sans animation.
- **Toast** : pleine largeur, collé à la barre d'onglets (0), 44, fond `surface_alt`, trait haut 1 px `line` (erreur : 2 px `error`).
- **Alerte (dialogue)** : seule boîte flottante, car c'est un dialogue modal ; carte de 270 centrée, **coins droits**.

## 6. Les deux fonctions nouvelles

### A. Températures : la courbe extérieure
- Si l'extension Météo est active, **« À l'extérieur » est la première rangée** et une courbe du graphique : trait en
  **tirets** (6 4), couleur `text_secondary`, pour ne pas la confondre avec une pièce (les pièces gardent `series_1…8`).
- Chaque rangée commence par une **case carrée de 22** (cible 44) qui montre ou masque sa courbe : cochée = remplie de la
  couleur de la courbe avec une coche `bg` ; décochée = contour seul de 2 px. Elle **remplace la pastille ronde** : légende
  et commande en un seul élément (la rangée entière est un `<label>`). Choix mémorisé sur l'appareil avec les courbes masquées.
- **Axe vertical** : plage des courbes cochées, arrondie à un multiple du pas ; pas de 2 °C si la plage tient en 10 °C,
  sinon 4 °C. Sans l'extérieur : 16 à 24 comme en v1 ; avec : 0 à 24 par pas de 4 (11 px par °C). Contrepartie assumée :
  les pièces sont moins amples à l'écran quand l'extérieur est coché.
- **Curseur au toucher** : la bande de lecture (72 pour trois courbes : heure, puis un carré de couleur, le nom et la valeur de
  chaque courbe) est **superposée** (position absolue, fond opaque `surface`, trait bas), jamais insérée dans le flux : elle
  recouvre la rangée du segment de période et le bas de l'en-tête, son bord bas collé au bord haut du graphique, et disparaît
  au relâchement. Le graphique et la liste ne bougent **pas d'un pixel** sous le doigt.
- Sans Météo : aucune rangée, aucune courbe (deux rangées comme avant). Marqueurs de fin de courbe : **carrés** 8 × 8.
- Pourquoi : la comparaison intérieur/extérieur est la raison d'être de la Météo, et la légende-case évite un second
  contrôle. Les min/max de l'extérieur sont ceux de la période affichée, calculés sur les relevés horaires de l'extension (7 jours).

### B. Maison : réordonner les pièces (mode Modifier à poignées)
- Entrée : rangée-lien **« Modifier l'ordre des pièces »** en fin de liste (44, texte `accent_text`). Rien au-dessus de la
  ligne de flottaison, ni bouton d'en-tête, ni doublon dans Réglages.
- Mode Modifier : chaque pièce est réduite à sa rangée de 44 (nom à gauche, **poignée « ≡ »** à droite, cible 56 × 44) ; le titre
  garde « Maison » et **« Terminé »** remplace le mode et « ⋯ » ; on glisse par la poignée ; la pièce saisie est en aplat
  `surface_alt` bordée de deux traits `accent_text` ; **« Rétablir l'ordre du plan »** apparaît dès que l'ordre diffère du plan
  (y compris pendant le glissement). Poignée = `<button>` ; flèches haut/bas au clavier ; annonce « Salon, position 2 sur 4 ».
- Pourquoi un mode à poignées et pas l'appui long : l'appui long a été retiré à la première refonte parce qu'invisible
  (M-05) ; dans une PWA iOS il se bat avec le défilement et la sélection de texte, sans retour haptique. Le mode à poignées
  est le geste des listes iOS (Rappels, Réglages) : il se voit, marche au clavier et à VoiceOver.
- Ordre enregistré **sur l'appareil** (`localStorage`, clé `ostal.rooms`) ; voir `archi.md` § 5 bis.

## 7. Gain de place chiffré (Maison de démo, 393 × 852, utile 715)

| | Avant (v1) | Après (v2) |
|---|---|---|
| Titre | 52 | 52 |
| Marge haute + 3 écarts | 8 + 36 = 44 | 0 |
| Salon / Cuisine / Entrée / Chambre | 140 / 140 / 50 / 95 = 425 | 135 / 135 / 45 / 90 = 405 |
| **Total à contenu égal** | **521** | **457 (−64, −12 %)** |
| Lien « Modifier l'ordre des pièces » (nouveau) | | + 44 |
| **Total avec la fonction nouvelle** | | **501 (−20, −4 %)** |

Avec ligne d'alerte et Chambre à trait warn : 577 → 503 (547 avec le lien). Températures : 551 → 591 avec 3 rangées
(52 + 44 + 300 + 195) et 526 sans Météo. Largeur de contenu d'une pièce : 335 → 361 (+26).

## 8. Ce qui ne change PAS

- Pages **SERVEUR** et **APP** de bureau : leurs rayons et cartes restent ceux de `docs/refonte/` ; seul le mobile passe à 0.
- Barre d'onglets (83, 4 liens, libellés 10 px), zones sûres 54 / 34, pas de fausse barre d'état.
- Couleurs et jetons de `tokens.json`, clair et sombre ; paliers de température à 28 %.
- Lexique validé (« Ne répond plus », « À l'extérieur », « Retirer l'accès »…), « Matter » n'apparaît nulle part.
- Cibles de 44 pt, règle « toucher la rangée ouvre la fiche, le contrôle à droite commande », aucun chevron dans les pièces.
- Données de démonstration, noms de planches, règles de fichier `.dc.html`.
