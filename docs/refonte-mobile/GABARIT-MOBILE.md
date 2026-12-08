# Gabarit des maquettes mobiles d'Ostal (iPhone, PWA) : v2 (02/12/2026)

Version 2 : **coins droits partout** et **l'écran est le conteneur** (retour d'Hamdi ; raisons et chiffres dans `charte-v2.md`).
Références dessinées : `canvas/project/Mob-Maison.dc.html` (section de pièce, barre d'onglets, en-tête de vue),
`Mob-Temperatures.dc.html` (segment, graphique, liste à cases), `Mob-Maison-modifier.dc.html` (mode Modifier),
`Mob-Fiche-lampe.dc.html` et `Mob-Reglages.dc.html` (feuilles). On en **copie à l'identique** le squelette, la racine,
l'en-tête, la barre d'onglets, les rangées et les feuilles. Comportement : `archi.md`. Mots : lexique validé (28/11/2026).
Règles d'artboard générales : `docs/refonte/REGLES-ARTBOARD.md` (le présent gabarit les précise pour iPhone).

## Règles de fichier

- Un écran = un fichier `canvas/project/Mob-<Nom>.dc.html`, écrit avec l'outil Write. Noms : ceux de la table.
- Squelette de la référence : `<!doctype html>`, ligne exacte `<script src="./support.js"></script>`, `<x-dc>`,
  `<helmet>` avec seulement `body{margin:0}` et `a{color:#5fb6de}a:hover{color:#8fd0ee}`, bloc
  `<script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":393,"height":852}}'>` avec
  `class Component extends DCLogic { renderVals() { return {}; } }`. Aucun `{{ }}`.
- Styles inline ; flex ou grid avec `gap` ; tous les éléments fermés (`<input … />`), attributs entre guillemets.
- Pas d'emoji, d'image, d'iframe, de script qui construit l'interface. Icônes SVG en trait (Lucide, 1,75),
  `aria-hidden="true"` (leurs bouts arrondis sont du dessin, pas un conteneur). Espace insécable `&#160;` avant `°C`, `%`, `W`.
- **Aucun `border-radius`**, sauf les **40 px du cadre du téléphone** (la racine de chaque téléphone) : 1 occurrence par
  planche d'un téléphone, 3 pour une planche de trois. Pas de `rx` sur les rectangles dessinés par la planche (fond du graphique).
- **Échelle d'espacement : 0, 4, 8, 16 px** pour `padding`, `margin` et `gap`. 12 et 24 n'existent plus.
  Exceptions dictées par un composant : les 2 px internes de l'interrupteur (piste 51 × 31, `padding 2`) et l'écart de 2 px de la barre d'onglets (inchangée).
- Vrais `<button>`, `<a href>`, `<input>` + `<label>`. **Jamais un `<button>` ni un `<input>` dans un `<a>`.**
  Un contrôle qui ouvre un autre écran est un `<a href="Mob-….dc.html">` (nom de fichier seul, de la table).
- « Fermer », « Annuler », le **voile d'une feuille** (un lien vers l'écran d'origine, `aria-label="Fermer …"`), le bloc de
  mode, « ⋯ », « Terminé », chaque onglet et la partie gauche de chaque rangée d'appareil : des liens vers la table.
  Une commande (bascule, interrupteur, flèche de volet, poignée) est un `<button>` ou un `<input>`.
  Une rangée sans planche cible (« Informations techniques ») est un `<button>`, jamais un lien vers soi-même.
- L'écran derrière une feuille est **inerte** : `aria-hidden="true" inert="inert"`, rien que des `<span>` (ni lien, ni bouton, ni champ).
- Trop haut vaut mieux que coupé ; **rien ne déborde** : vérifier les hauteurs (voir « Budget »).

## Cadre iPhone (racine fixe)

Racine : `width: 393px; height: 852px; box-sizing: border-box; position: relative; display: flex;
flex-direction: column; overflow: hidden; border-radius: 40px; background: bg; color: text; font-family:
-apple-system, 'SF Pro Text', system-ui, sans-serif; font-size: 17px; line-height: 22px;`.
**Pas de fausse barre d'état** (ni heure, ni batterie, ni encoche, ni barre d'accueil) : zone sûre haute 54 px vide,
zone sûre basse 34 px comprise dans la barre d'onglets. Utile = 852 − 54 − 83 = **715 px**.
Ordre : cale 54 → rangée de titre 52 → (ligne d'alerte 44) → `<main>` (flex 1, `overflow: hidden`, **padding 0, gap 0**) → barre d'onglets 83.
Planche multi-téléphones : racine fixe de `80 + n × 393 + (n − 1) × 40` de large (2 : 906 ; 3 : 1339 ; 4 : 1772 ; 5 : 2205)
et **960** de haut ; fond `#060d11`, marges 40 ; chaque téléphone sous une légende 13 px `#9aacb5` (hauteur 18, écart 10).

## Charte (design/tokens.json)

| Jeton | Sombre (référence) | Clair |
|---|---|---|
| bg | #0b151b | #f3f5f6 |
| surface | #12202a | #ffffff |
| surface_alt | #192a35 | #e9eef0 |
| line | #2a3c47 | #d3dce0 |
| control_line (contour de contrôle ; jamais un texte) | #6a8190 | #6a7a83 |
| text | #e8eef1 | #10232d |
| text_secondary | #9aacb5 | #50626b |
| text_faint (icône seulement) | #6a8190 | #9aa8ae |
| accent (fond de bouton) | #0b5f86 | #0b6a94 |
| accent_soft | #12303d | #e2f0f6 |
| accent_text | #5fb6de | #0b6a94 |
| on_accent | #ffffff | #ffffff |
| lueur (allumé, mode Présent) | #ffc35a | #f5b33f |
| on_lueur | #10232d | #10232d |
| lueur_text | #ffc35a | #8a5a00 |
| ok | #4cc07e | #1f7a46 |
| warn | #f08a3c | #b4500e |
| error | #f27066 | #b42318 |
| banner_warn | #552a12 | #fbdcc8 |
| bande d'en-tête allumée (surface + 16 % lueur) | #383a32 | #fdf3e0 |
| voile de feuille | rgba(4,10,13,0.6) | rgba(16,35,45,0.35) |
| séries 1 à 4 (courbes) | #e65a32 #3c8cdc #2fb260 #aa5ac8 | #c8431a #1f6fc0 #1f8f4e #8a3fb0 |
| courbe « À l'extérieur » | text_secondary, tirets 6 4 | text_secondary, tirets 6 4 |

**Bloc de température** : fond = le palier de `temperature.stops` à 28 % (`rgba`), texte `text`, jamais en couleur de
texte, coins droits. Paliers : ≤ 16 : 59,127,196 · 18 : 79,159,192 · 20 : 201,169,74 · 22 : 224,112,58 · ≥ 24 : 208,72,58
(palier le plus proche : 21,8 → 22 ; 19,3 → 20 ; 8,4 → 16). Pas de température : aucun bloc. Ni ombre, ni dégradé.

## Échelle typographique (Dynamic Type, « Large » par défaut) : inchangée

| Style | px / interligne | Graisse | Emploi |
|---|---|---|---|
| Large Title | 34 / 41 | 700 | grand titre d'onglet |
| Title 2 | 22 / 28 | 600 | température de pièce (bloc) |
| Title 3 | 20 / 25 | 600 | température d'une liste |
| Headline | 17 / 22 | 600 | nom de pièce, titre de feuille |
| Body | 17 / 22 | 400 | noms d'appareils, boutons (600) |
| Subheadline | 15 / 20 | 400 | états, lectures de capteur, ligne 2 |
| Footnote | 13 / 18 | 400 | note, légende de maquette |
| Caption 1 | 12 / 16 | 400 | axes de graphique, plan (plancher) |
| Étiquette d'onglet | 10 / 12 | 400 (600 actif) | **seule exception** sous 12 |

Grande valeur de fiche : 34 / 41 / 700. À xxxLarge (planche « grand texte ») : Body 23, Headline 23, Subheadline 19,
Title 2 28, Large Title 40 ; hauteurs de rangée = `min-height`, rien ne se tronque.

## Composants (cotes exactes, largeur 393, coins droits)

Le retrait de **16 px** se mesure au bord **visible** d'un élément ; sa cible tactile peut être plus large (remplie de 0, 4, 8 ou 16).

- **Rangée de titre** : 52 px, `padding: 0 0 0 16px`. `h1` Large Title. À droite : le **bloc de mode** (lien, zone 44, bloc d'aplat de
  32 px de haut, `padding 0 8`, Subheadline 600, chevron bas 14 ; Présent : fond lueur, texte on_lueur ; autres : fond accent_soft,
  trait 1 px accent, texte accent_text) puis « ⋯ » (lien **56 × 44**, `padding 0 16`, icône 24 `accent_text` ; Maison seulement).
  Sans « ⋯ » : le lien du mode porte `padding: 0 16px 0 0`. En mode Modifier : « Terminé » (lien 44, `padding 0 16`, accent_text 600) à la place des deux.
- **Ligne d'alerte** : lien de 44 px, **pleine largeur**, fond banner_warn, `padding 0 16`, triangle warn 20, texte Subheadline 600
  « Volet de la chambre ne répond plus », « Voir › » à droite en accent_text. Posée entre le titre et `<main>` (+ 44, sans écart).
- **Section de pièce** (`<section>`) : pleine largeur 393, fond bg, `border-bottom: 1px solid line`, aucun bord ni écart autour.
  Hauteur = **44 + 45 × rangées + 1** (+ 2 si trait warn). Démo : Salon 135, Cuisine 135, Entrée 45, Chambre 90.
  - **Bande d'en-tête** 44 (`padding 0 0 0 16`) en aplat surface ; pièce allumée : aplat « bande allumée » (#383a32), sans bord ;
    pièce à problème : trait de 2 px warn en haut de la section (au-dessus de la bande) et la rangée fautive « Ne répond plus » en warn.
    Nom Headline (`flex: 1`), puis les **lectures nues** dans cet ordre : alerte (« Pile faible », icône 16 + texte warn),
    porte (« Fermée » / « Ouverte » avec icône ; le nom de la porte seulement s'il y en a plusieurs), humidité (« 46 % »), chacune un lien
    de **44 de haut** (44 de large au mini), icône 16 + gap 4 + Subheadline, **16 d'écart** entre elles ; puis le **bloc de température**
    (lien, 44 de haut, `padding 0 16`, Title 2, collé au bord droit). La bande passe sur deux lignes seulement à xxxLarge (+ 44).
  - **Rangée d'appareil** 45 (trait haut 1 px line + 44), sur bg : **toucher la rangée ouvre la fiche, le contrôle à droite commande ;
    aucun chevron.** Partie gauche = `<a>` flex 1 (icône 24 à 16 du bord, `gap 16`, nom Body, valeur Subheadline text_secondary à droite) ;
    contrôle = frère `<button>` ou `<input role="switch">`, jamais dans le lien.
    - Lampe : `label` **75 × 44** (`padding 0 16px 0 8px`) + interrupteur **rectangle 51 × 31** (`padding 2`, curseur **carré 27 × 27**
      blanc), piste lueur si allumée, surface_alt + trait 1 px control_line si éteinte ; **pas de texte « Allumé »**.
    - Prise : valeur « 86 W » + même interrupteur, piste ok.
    - Volet : valeur (« Ouvert », « 35 % », « Fermé ») + `button` **60 × 44** (`padding 0 16px 0 8px`, visible **36 × 36**, fond surface_alt, trait
      1 px line) : flèche bas (« Fermer ») si ouvert, haut (« Ouvrir ») si fermé.
    - Ne répond plus : valeur « Ne répond plus » warn 600, aucun contrôle, la rangée ouvre `Mob-Fiche-muet`.
  - **Entrée du mode Modifier** : lien « Modifier l'ordre des pièces » après la dernière section, 44, `padding 0 16`, Body accent_text.
- **Mode Modifier** : `<ol aria-label="Ordre des pièces">` de rangées de 45 (44 + trait bas 1 px line) en aplat surface, **nom Headline à 16 px** et
  **poignée « ≡ »** (`button` **56 × 44**, `padding 0 16`, icône 24 text_secondary, `aria-label="Déplacer Salon, position 1 sur 4"`) ; plus aucun capteur
  ni appareil. Pièce saisie : fond surface_alt, trait haut et bas 1 px accent_text, poignée accent_text, `aria-pressed="true"`. « Rétablir l'ordre du plan » :
  `button` 44 pleine largeur, texte accent_text, **seulement si l'ordre diffère du plan** (glissement compris). Barre d'onglets inchangée.
- **Barre d'onglets** (inchangée) : 83 = trait haut 1 px line + 48 + 34 de zone sûre, fond surface. 4 liens `flex: 1` (98 px),
  icône 24 + libellé 10, gap 2. Actif `aria-current="page"` : accent_text, 600 ; inactif text_secondary. Ordre et liens :
  Maison (`Mob-Maison`), Températures (`Mob-Temperatures`), Caméras (`Mob-Cameras`), Plan (`Mob-Plan`).
- **Feuille** : voile sur la racine (lien `aria-label="Fermer …"`) ; feuille **pleine largeur, coins droits**, fond surface, trait haut 1 px line ;
  poignée **36 × 4** text_faint à 4 px du bord (zone 16) ; barre **44** (trait bas 1 px line inclus) : titre Headline centré,
  « Fermer » (lien 80 × 43, `padding 0 16px 0 0`, Body accent_text 600) à droite ; contenu en **rangées pleine largeur** à traits fins ;
  groupes séparés par une **bande d'aplat bg de 8 px** ; pied de note en aplat bg ; **hauteur de son contenu**, posée en bas :
  **bord 1 + poignée 16 + barre 44 + contenu + zone sûre 34** (vide) ; jamais de bande vide ; « Informations techniques » est une rangée
  de 44 (`button`, chevron bas) après une bande de 8 ; un seul bouton principal par feuille.
- **Liste** (Réglages et choix) : rangées de 44 pleine largeur sur la feuille, `padding 0 16`, trait haut 1 px line de bord à bord
  (rangée suivante 45), valeur à droite text_secondary 15, chevron 16 `text_faint`, choix unique = coche à droite ; entre groupes : bande bg 8 ;
  **pas de titre de groupe** sauf s'il aide vraiment (Footnote 13, text_secondary, sur la bande). Réglages : deux groupes sans titre.
- **Bouton principal** : **48** px, pleine largeur collé aux bords, fond accent, texte blanc Body 600 ; secondaire : fond surface_alt, traits haut et
  bas 1 px line, texte text ; destructif : texte error sur surface_alt ; grisé : 45 % d'opacité **et sa raison** en Footnote dessous.
- **Champ** : rangée pleine largeur **76** = 8 + libellé Subheadline 20 (à 16 px) + 4 + champ 44 ; **sans boîte** : fond surface, trait bas 1 px
  control_line, texte Body à 16 px ; erreur : trait bas error + icône ✕ 16 + message Subheadline error dessous.
- **Segment** : **pleine largeur**, rangée de 44 dont **36 visibles** (y de 4 à 40), 3 cases égales à coins droits, traits fins control_line
  (haut, bas, verticaux) ; case choisie : fond accent_soft, texte accent_text 600. Il n'existe que s'il y a au moins deux choix.
- **Graphique** (Températures) : 393 × 300, fond du tracé surface jusqu'au bord droit, traits de grille 1 px line, libellés d'axe 12 px text_secondary
  (valeurs à x = 16, heures centrées), courbes 2,5 px, marqueur final **carré 8 × 8**, courbe extérieure en tirets 6 4 text_secondary.
  Axe : plage des courbes cochées arrondie au pas (2 °C si la plage tient en 10 °C, sinon 4 °C) ; démo avec l'extérieur : 0 à 24 par pas de 4
  (11 px par °C, y = 12 + (24 − t) × 11) ; sans l'extérieur : 16 à 24 par pas de 2 (32 px par °C). Abscisse : 13 points, de x = 44 à 377.
- **Liste de températures** : rangées de 65 (trait haut 1 px line + 64), un `<label>` entier avec sa case : **case carrée 22** (cible 44 de haut ;
  cochée = remplie de la couleur de la courbe + coche bg, décochée = contour 2 px) à 16 du bord, nom Body 600 à 54, **bloc de température**
  44 de haut collé au bord droit (min 104, texte à droite à 16, Title 3), ligne 2 Subheadline « min 3,1 °C · max 9,6 °C ». « À l'extérieur » en tête si Météo.
- **Toast / erreur de commande** : lien ou `div` de 44 px **pleine largeur collé à la barre d'onglets** (0), fond surface_alt, trait haut 1 px line
  (error : 2 px error), texte Subheadline, [Réessayer] à droite en accent_text 600.
- **Alerte (dialogue)** : seule boîte flottante : carte de 270 px centrée, **coins droits**, fond surface_alt, titre Headline centré, message Footnote ;
  boutons empilés 44 px séparés d'un trait : « Annuler » puis l'action (error si destructive) ; voile.
- **Vignette de caméra** : lien **393 × 221** (16:9), 0 de marge, séparées par un trait de 1 px line, fond `#141414`, nom Headline blanc en bas à gauche
  sur fond rgba(0,0,0,0.45) à 16 px, état (En direct · Surveillance · Arrêtée) en Subheadline à droite.
- **Plan** : plein cadre sans marge latérale, pièces en aplats teintés, pastilles d'appareil **carrées 48 × 48** avec le nom (12 px mini).
- **Squelette** : bande de 393 × 89 (en-tête 44 + rangée 45) en surface avec deux barres carrées surface_alt (200 × 17 et 120 × 15), aucune animation.

## Données de démonstration (inchangées)

Salon (Plafonnier allumé, Thermomètre 21,8 °C · 46 %, Volet ouvert), Cuisine (Frigo 86 W, Volet 35 %), Entrée (Porte
d'entrée fermée), Chambre (Thermomètre 19,3 °C pile faible, Volet ouvert). Températures : Salon min 18,2 max 23,1,
Chambre min 16,1 max 20,4 ; **extérieur (Météo active) : 8,4 °C, min 3,1, max 9,6**. Caméras : Entrée (Arrêtée), Garage (En direct),
Jardin (En direct), mode Présent. Compte : Hamdi ; autre : Léa (partie à 17:20). Serveur « Mac de la maison ». Modes : Présent, Absent,
Nuit, Vacances. Jamais de vrai secret, d'adresse e-mail ni de nom de machine réel ; mots de passe en ••••.

## Table des planches (noms exacts, `canvas/project/…dc.html`)

| Fichier | Taille | Contenu |
|---|---|---|
| Mob-Main | 1440 × 1500 | carte de l'architecture (4 onglets, feuilles), décisions, constats majeurs, touchers avant/après, modèle : App-Main |
| **Mob-Maison** | 393 × 852 | **v2 dessinée** : référence sombre, 4 sections pleine largeur (135 / 135 / 45 / 90), lien « Modifier l'ordre des pièces » en fin de liste : 501 |
| Mob-Maison-clair | 393 × 852 | même écran, jetons clairs |
| Mob-Maison-alerte | 393 × 852 | ligne d'alerte pleine largeur « Volet de la chambre ne répond plus », trait warn de 2 px sur la Chambre, la rangée du volet en « Ne répond plus » |
| **Mob-Maison-modifier** | 1339 × 960 | **nouvelle, 3 téléphones** : fin de liste avec le lien d'entrée ; mode Modifier au repos (4 rangées de 45, « Terminé ») ; Chambre saisie, glissée entre Salon et Cuisine, avec « Rétablir l'ordre du plan » |
| Mob-Maison-etats | 1339 × 960 | 3 téléphones : sans plan (« Sans pièce » + « Dessinez le plan sur le Mac »), squelettes, xxxLarge |
| **Mob-Fiche-lampe** | 393 × 852 | **v2 dessinée** : Maison v2 inerte sous voile + feuille à hauteur de contenu (**219**) : Plafonnier, interrupteur, « Informations techniques » |
| Mob-Fiche-volet | 393 × 852 | idem : Volet 35 %, trois boutons ; hauteur = formule (v1 : 312) |
| Mob-Fiche-prise | 393 × 852 | idem : Frigo, interrupteur, 86 W ; hauteur = formule (v1 : 308) |
| Mob-Fiche-capteur | 393 × 852 | idem : Thermomètre, courbe 24 h, pile faible, humidité ; hauteur = formule (v1 : 435) |
| Mob-Fiche-muet | 393 × 852 | idem : ne répond plus depuis 18:02, cause, « Vérifier maintenant » ; hauteur = formule (v1 : 390) |
| **Mob-Temperatures** | 393 × 852 | **v2 dessinée** : référence sombre, Météo active, 3 courbes (extérieur en tirets), 3 rangées à case carrée : 591 |
| Mob-Temperatures-etats | 2205 × 960 | 5 téléphones : curseur au toucher (avec la valeur extérieure), 7 j, extérieur décoché, sans Météo (2 rangées, axe 16 à 24), aucun thermomètre |
| Mob-Cameras | 393 × 852 | 3 vignettes de 393 × 221, icône Événements |
| Mob-Camera-grand | 852 × 393 | plein écran paysage, « ‹ Caméras », sans zone de titre |
| Mob-Evenements | 393 × 852 | liste de rangées de 72 pleine largeur, « ‹ Caméras » |
| Mob-Cameras-etats | 1339 × 960 | connexion, ne répond plus, vidéo non prise en charge |
| Mob-Plan | 393 × 852 | plan plein cadre, pastilles carrées, sans segment (un seul étage), fiche fermée |
| Mob-Mode | 393 × 852 | Maison sous voile + feuille à hauteur de contenu : présence + 4 modes (rangées pleine largeur, coche à droite) |
| **Mob-Reglages** | 393 × 852 | **v2 dessinée** : Maison inerte sous voile + feuille à hauteur de contenu (**405**), 2 groupes sans titre séparés par une bande de 8, pied en aplat |
| Mob-Reglages-pages | 1339 × 960 | Notifications · Raccourcis et widget · Compte (connexions) |
| Mob-Connexion | 393 × 852 | logo, champs sans boîte, « Se connecter » collé aux bords |
| Mob-Connexion-etats | 1339 × 960 | identifiant incorrect, trop d'essais, choix du téléphone |
| Mob-Liaison-perdue | 1339 × 960 | ligne d'alerte avec sections inertes ; démarrage à froid : squelettes puis écran « Plus de connexion à la maison » |
| Mob-Alertes | 1772 × 960 | confirmations (Se déconnecter, Retirer l'accès, Supprimer l'événement), toast d'erreur de commande, erreur de champ |

Une planche s'ajoute à la liste du brief : **Mob-Maison-modifier** (fonction « réordonner les pièces »). Elle est déclarée dans `canvas/project/canvas.json`.

## Budget de hauteur (à refaire pour chaque planche)

Maison de démo : 52 (titre) + 135 + 135 + 45 + 90 = **457**, + 44 (lien) = **501** ≤ 715 (v1 : 521). Avec ligne d'alerte (44) et trait warn (2) :
503, + lien 547 ≤ 715 (v1 : 577). Mode Modifier : 52 + 4 × 45 = 232 (+ 44 si « Rétablir »). Températures : 52 + 44 (segment) + 300 + 65 × rangées =
**591** avec 3 rangées, **526** avec 2 (v1 : 551). Feuille : hauteur = contenu + **95** (bord 1, poignée 16, barre 44, zone sûre 34) ; lampe : 72 + 8 + 44 + 95 = 219 ;
Réglages : 179 + 8 + 89 + 34 (pied de note) + 95 = 405. Si une planche dépasse 715, la dernière section est coupée proprement par la
barre d'onglets (`overflow: hidden` sur `<main>`), comme un vrai défilement : jamais de contenu qui passe sous la barre ni de texte coupé à mi-ligne.
