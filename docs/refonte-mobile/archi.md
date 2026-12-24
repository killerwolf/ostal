# Architecture de l'app web Ostal sur iPhone (PWA)

Statut : **proposition de conception**, aucun code touché. Sources : `audit.md` (renvois « M-xx ») et
`inventaire.md` (renvois « § ») de ce dossier, la refonte de l'app de bureau (`docs/refonte-app/archi.md`,
branche `claude/refonte-app-e72f4e`), le lexique validé du 28/11/2026, `design/tokens.json`.
Les maquettes sont décrites dans `GABARIT-MOBILE.md` ; les planches de référence sont
`canvas/project/Mob-Maison.dc.html`, `Mob-Temperatures.dc.html` et `Mob-Maison-modifier.dc.html`.
**Révision v2 (02/12/2026, retour d'Hamdi)** : coins droits partout, l'écran est le conteneur, pleine largeur ; chiffres et
raisons dans `charte-v2.md`. Les cotes de ce document sont celles de la v2 ; ce qui est dit « tuile » désigne la **section de pièce**. Tous les px sont des cotes de maquette
(393 × 852), à vérifier sur un iPhone avant d'être pris pour une mesure.

## 0. L'essentiel

| n° | Décision | Pourquoi |
|---|---|---|
| 1 | **4 onglets : Maison · Températures · Caméras · Plan.** « Mode » sort de la barre (M-02) ; « Températures » en toutes lettres (M-03) | contrainte (b) : un toucher ; la barre ne contient plus que des vues |
| 2 | **Grand titre** par onglet, sans logo (M-07). Sur la même rangée : le **bloc de mode** à droite ; sur Maison, **« ⋯ »** (Réglages) | pas de barre vide au-dessus du titre : 52 px, pas 96 |
| 3 | **Une section par pièce**, pleine largeur (393 px, sans carte), qui porte **tous les capteurs dans sa bande d'en-tête** (pile faible, porte, humidité nus, puis le bloc de température en aplat collé au bord) et **les appareils commandables** en rangées (M-29, M-30) | contrainte (a) |
| 4 | **Rien avant la première pièce**, sauf **une ligne d'alerte** de 44 px quand il y a un point (M-28, M-26) | 0 px permanents au lieu de 250 à 625 |
| 5 | **Fiche d'appareil = feuille à la hauteur de son contenu** ; **une seule règle : toucher la rangée ouvre la fiche, le contrôle à droite commande** ; plus de chevron, plus d'appui long (M-05, M-10, C-02, C-03) | un geste, partout |
| 6 | **Réglages = une feuille en liste groupée** derrière « ⋯ » ; le contenu de poste de travail part sur le Mac (M-04, M-11) | 7 boutons × 3 lignes → 1 bouton |
| 7 | **« Plus de connexion à la maison » dès 3 s** au démarrage à froid, avec « Réessayer » ; jamais de « Chargement… » sans fin (M-01) | seul bloquant de l'audit |
| 8 | **Dynamic Type** : tout en styles de texte iOS, rien sous 12 px (sauf libellé d'onglet 10 px) (M-14) | décidé avant la grille |

Orientation de l'orchestrateur : **suivie telle quelle**. Deux affinages justifiés : (1) la nav bar à grand titre
est **fusionnée** avec la rangée des boutons (bloc de mode et « ⋯ » sur la rangée du titre) ; (2) le lexique donne
« Plus de connexion à la maison » (pas « Le serveur ne répond pas ») : voir § 12.

## 1. Principes

1. **Le coup d'œil d'abord** : à l'ouverture, les pièces, sans rien devant, sans défiler pour une maison de 4 pièces.
2. **Un toucher pour le quotidien** : lampe, volet, prise, mode, toutes les températures.
3. **L'anormal seulement** : tout va bien = aucune phrase. Une alerte = une ligne, qui mène à la cause.
4. **L'espace coûte cher** : chaque texte, bouton, élément a été remis en cause ; rien de décoratif, pas de logo.
5. **Rien de caché** : un geste fréquent a un contrôle visible (interrupteur, bouton), la rangée ouvre la fiche, jamais un appui long seul.
6. **Le rare hors du principal** : réglages, comptes, tâches de poste de travail renvoyés au Mac en une ligne.
7. **iOS d'abord** : barre d'onglets, grands titres, feuilles à détentes, cibles de 44 pt, Dynamic Type, zones sûres.
8. **Les mots du lexique** : « Ne répond plus », « Retirer l'accès », En direct / Surveillance / Arrêtée,
   « À l'extérieur », « automatismes », « vérifié à ». « Matter » n'apparaît nulle part.

## 2. Carte de navigation

```
                   ┌────────────── barre d'onglets (toujours visible, 4 vues) ──────────────┐
                   │   Maison         Températures        Caméras           Plan            │
                   └───┬────────────────┬───────────────────┬────────────────┬──────────────┘
 Maison ─ bloc de mode ┼─ Mode (feuille) ◄── bloc présent sur les 4 vues, rend à la vue
 Maison ─ « ⋯ » ───────┼─ Réglages (feuille) ─ Notifications · Mon téléphone · Raccourcis et widget
 │                     │                       · Extensions · Compte (Connexions, Se déconnecter)
 ├ bloc de température ─┘   → Températures (l'onglet, pas une page à part)
 ├ rangée d'appareil ────── Fiche (feuille à hauteur de contenu) : lampe · volet · prise · capteur · ne répond plus
 ├ lecture de capteur ──── Fiche capteur
 └ ligne d'alerte ───────── Fiche de l'appareil fautif (ou Réessayer si liaison perdue)
 Caméras ─ vignette ─ Caméra en grand (plein écran, « ‹ Caméras »)
 Caméras ─ icône Événements ─ Événements (pile « ‹ Caméras ») ─ Événement (feuille)
 Plan ─ pictogramme ─ Fiche (feuille)      Plan ─ caméra ─ onglet Caméras
 Hors barre : Connexion · Choix du téléphone · Liaison perdue (démarrage à froid) · Alertes (dialogues)
```

Règles : un second toucher sur l'onglet actif remonte en haut (M-06) ; chaque onglet garde son défilement ;
une feuille se ferme par **glisser vers le bas**, par « OK » (ou « Annuler ») ou en choisissant, selon
son rôle (Mode se ferme au choix, M-09). Le plein écran caméra se quitte par le geste retour du système.
Pas d'URL par onglet aujourd'hui (§ 0) : à l'implémentation, un `#hash` par onglet pour le retour système.

## 3. La coquille

- **Zones sûres** : haut 54 pt (laissé vide, aucune fausse barre d'état), bas 34 pt sous la barre d'onglets.
  En paysage : `env(safe-area-inset-left/right)` partout, y compris connexion, choix du téléphone, toasts (M-18).
- **Rangée de titre (52 pt)** : grand titre 34/700 à 16 px du bord ; à droite le bloc de mode (aplat à coins droits, 32 pt visibles,
  44 pt de zone) puis, sur Maison seulement, « ⋯ » (cible 56 × 44, icône à 16 px du bord). Au défilement, le titre se replie en titre de
  17/600 dans la même rangée (44 pt). Sur Caméras s'ajoute l'icône Événements ; sur Plan, rien d'autre.
- **Bloc de mode** : « Présent » = fond lueur `#ffc35a` texte `#10232d` ; autres modes (Absent, Nuit,
  Vacances) = fond `accent_soft`, bord 1 px `accent`, texte `accent_text`. Liaison perdue : grisée, le toucher
  ouvre quand même la feuille, qui explique « Modifiable quand la maison répond » (M-20).
- **Ligne d'alerte** : une seule, 44 pt, **pleine largeur**, sans écart, sous le titre, `banner_warn`, triangle warn, texte « Garage ne répond
  plus » + « Voir » ; plusieurs points : « 2 points à regarder » (lexique A2). Toujours un lien vers la cause.
- **Barre d'onglets** : 49 pt (trait haut inclus) + 34 pt ; icône 24 + libellé 10 px (seule exception à « rien
  sous 12 », valeur système d'iOS). Pas de pastille de compteur sur les onglets.
- **Toast / erreur de commande** : pleine largeur, collé au-dessus de la barre d'onglets, 44 pt, jamais sur le titre (M-13, § 3.4).
- **Pas de logo** dans l'app, sauf sur la connexion (M-07) ; pas de phrase d'explication permanente.

## 4. Écrans

### 4.1 Maison (`Mob-Maison`)
- **But** : voir la maison pièce par pièce, commander lampes, volets, prises, ouvrir une fiche.
- **Contenu exact** : rangée de titre ; ligne d'alerte (si point) ; une section par pièce, dans l'ordre enregistré sur l'appareil, par défaut
  celui du plan (§ 5 bis) ; « Sans pièce » puis « Ponts » ; en fin de liste le lien « Modifier l'ordre des pièces ». Rien d'autre.
- **Retiré** : carte d'état « La maison va bien. » (90 px, M-28), carte Présence (80 px → feuille Mode), carte
  « Dehors » (88 px → rangée « À l'extérieur » de Températures, § 12), carte « Installer sur l'iPhone » (155 px →
  valeur « À installer » dans Réglages › Raccourcis et widget), titre « Pièces » (M-08), note « Dernières valeurs
  connues. Lu à… » (M-20), sept boutons de réglages (M-04), logotype (M-07), étage répété (M-08).
- **Démo** : Salon 135, Cuisine 135, Entrée 45, Chambre 90 : **457 pt** avec le titre à contenu égal (521 en v1, 653 avant la critique C-01), **501 avec le lien d'ordre** (44), sur 715 : pas de défilement.

### 4.2 Températures (`Mob-Temperatures`) : voir § 6.

### 4.3 Caméras (`Mob-Cameras`, `Mob-Camera-grand`, `Mob-Evenements`)
- **But** : voir les caméras ; ouvrir une caméra en grand ; consulter les événements.
- **Contenu** : grand titre « Caméras » ; une vignette 16:9 par caméra (393 × 221, 0 de marge, séparées par un trait de 1 px), nom et état posés sur
  l'image (En direct · Surveillance · Arrêtée), un seul flux vivant lu à la fois quand deux sont visibles ;
  icône Événements dans la rangée de titre. Caméra en grand : plein écran paysage possible, « ‹ Caméras ».
  Événements : liste de rangées de 72 pt (miniature 64 × 36, « Personne · Garage » sur deux lignes au plus, puis la gravité en icône et en mot,
  **toujours entière et avant la date** : « Suspect · 14:05 » ; l'heure seule veut dire aujourd'hui, sinon « hier 09:12 » ou « 3 nov. 22:40 » ; rien ne se coupe, la suite passe à la ligne), 20 chargés puis « Afficher plus » ; la rangée ouvre une feuille (capture, clip, « Supprimer
  l'événement » avec confirmation).
- **Retiré** : « Éteinte en mode Présent » → « Arrêtée » (décision 2) ; 11 messages centraux de `cameras.js` ramenés
  à 4 (« Connexion… », « Reconnexion… », « Ne répond plus », « Arrêtée ») ; « flux » (R5) ; la note « Détection
  {moteur} » ; les 60 vignettes d'un coup (89 px chacune, § 12.2 audit) ; la vignette `div` cliquable sans rôle
  (M-23 : c'est un `<a>` nommé).

### 4.4 Plan (`Mob-Plan`)
- **But** : voir où sont les choses ; ouvrir la fiche d'un appareil.
- **Contenu** : plan plein cadre sous le titre ; pièces teintées par température (5 paliers) ; pictogrammes de
  zone 48 pt avec le **nom seul** (≥ 12 px ; une valeur seulement si l'état est anormal : « Pile faible », « Ne répond plus »). Le segment d'étages n'existe que s'il y a **au moins deux étages** : en haut, sous le titre (jamais au pied du cadre). La démo n'a qu'un niveau : pas de segment, le plan prend toute la hauteur.
  Un toucher sur un appareil ouvre sa fiche (feuille moyenne) ; le plan ne commande rien (§ 5 inventaire).
- **Retiré** : les 3 boutons de zoom (le pincement et le double toucher « recentrer » suffisent, ≈ 90 px, § 12.2),
  la ligne météo, la légende de 3 mots, « application de bureau » (R7). Sans plan : « Dessinez le plan sur le Mac
  pour grouper par pièce » (M-27).

### 4.5 Mode (`Mob-Mode`, feuille moyenne)
- **But** : changer le mode et voir qui est là. **Contenu** : 4 rangées (Présent, Absent, Nuit,
  Vacances) avec coche sur l'actif ; **sous chacune**, quand elle sert (« La maison est vide pour plusieurs jours. ») et son effet
  (« Caméras intérieures arrêtées, extérieures en direct. »), pour choisir en sachant (changé le 24/12/2026 : l'effet n'était dit
  qu'après le choix, et rien ne distinguait Absent de Vacances) ; au-dessus, les personnes (« Hamdi est là · Léa est partie à 17:20 »). La feuille **se
  ferme au choix** (2 touchers, pas 3).
- **Retiré** : « Envoi… » qui grise tout (la rangée choisie porte un
  indicateur), « Mode : » devant le nom, la carte Présence (M-09, M-26).

### 4.6 Fiches d'appareil (feuille à la hauteur de son contenu)
Structure commune : poignée fonctionnelle (zone 16), barre de 44 (titre = nom 17/600, « OK » à droite à 16 px, trait bas ; jamais « Fermer », qui est l'ordre d'un volet), grande valeur
(34/700), ligne « Pièce · détail » (15), commandes en boutons de 48 pt, rangée « Informations techniques » **qui suit
directement le contenu** (après une bande d'aplat de 8 px ; c'est un `<button>` à chevron bas, car elle n'a pas de planche cible), « Exposé
par {pont} » en pied si besoin. **Hauteur de la feuille (v2) = bord 1 + poignée 16 + barre 44 + contenu + zone sûre 34**, posée en
bas, coins droits, pleine largeur, contenu en rangées pleine largeur séparées par des bandes de 8 px ; plus de bande vide (C-03).
Dessinée : lampe **219** (245 en v1). Volet, prise, capteur et muette : à recalculer par la formule (v1 : 312, 308, 435, 390).
- **Lampe** : « Allumé/Éteint » (34/700, `lueur_text`) avec, à droite sur la même ligne, l'**interrupteur** 51 × 31 (piste `lueur`) ; puissance si mesurée en ligne 2 ; plus de bouton « Éteindre/Allumer » (C-02).
- **Volet** : « Ouvert / Fermé / 35 % », trois boutons « Ouvrir · Arrêter · Fermer » (volet RTS : deux, « d'après
  le dernier ordre d'Ostal » en 13 px).
- **Prise** : interrupteur 51 × 31 sur une rangée de 44 pt « Allumée » + puissance ; pas de bouton « Allumer ».
- **Capteur** (thermomètre, porte) : valeur, humidité, pile, courbe 24 h de 140 pt avec min/max ; « Voir toutes les
  températures » (→ onglet) sur un thermomètre.
- **Volet qui ne dit pas sa position** : « Position inconnue » dans la fiche ; dans sa rangée, aucune valeur mais deux
  boutons, ouvrir et fermer (jamais « ▲ ▼ », jamais une position devinée).
- **Ne répond plus** (`Mob-Fiche-muet`) : « Ne répond plus » (warn) + « depuis 18:02 » (« depuis hier 18:02 », « depuis le 3 nov. 18:02 ») au-dessus de tout, **la
  cause probable** en une phrase (« Le thermomètre n'envoie plus rien : sa pile est peut-être vide ou il est trop loin
  du Mac »), **l'action** « Vérifier maintenant » (48 pt ; la cause reste à l'écran pendant l'essai, puis « Vérifié à 18:40 : ne répond toujours pas. ») ; plus de commandes. Panne d'ensemble : « Le Mac n'est sans
  doute plus sur le réseau de la maison : vérifiez son Wi-Fi » (texte de `tiles.js`, repris sans « IPv6 »).
- **Retiré** : appui long 500 ms (M-05), poignée décorative (M-10), « Liaison : joignable / injoignable » (R3),
  trois touchers pour la dernière communication (M-21), courbe sur les prises.

### 4.7 Réglages (`Mob-Reglages`, `Mob-Reglages-pages`, feuille à hauteur de contenu)
Feuille **à la hauteur de son contenu (405 en v2, 443 en v1)**, **rangées pleine largeur à traits fins** (plus de carte de liste groupée), **deux groupes sans titre**
séparés par une bande de 8 px (C-04), rangées de 44 pt à chevron, valeur à droite :
1. Notifications (« Activées » / « Inactives »), Mon téléphone (« Léa » ou « Non attribué » ; ligne absente sans box),
   Automatismes (« 3 actifs », lecture seule : ce que fait chacun, sa dernière exécution, ce qui l'empêche de tourner),
   Raccourcis et widget (« À installer » ou « Installés »), Extensions (« 1 active », lecture seule).
2. « Hamdi · 2 connexions » → page Compte (Connexions ouvertes, « Retirer l'accès » par connexion ; cette connexion
   marquée) ; **Se déconnecter** (rouge) → alerte de confirmation.
3. **Pied, une phrase** (Footnote) : « Agents d'IA, journal et plan : dans l'app de bureau. »
Sous-pages (pile dans la feuille, « ‹ Réglages ») : Notifications = un interrupteur « Autoriser » + 4 cases
(Détections de caméra, Pile faible, Un appareil ou une caméra ne répond plus, Demande d'un agent) + « Envoyer un essai » ; Mon
téléphone = la liste de choix (`Mob-Connexion-etats`) ; Raccourcis et widget = une rangée « Installer » par élément ; « Retirer l'accès »
n'apparaît que pour un élément installé (rien de grisé), les étapes sur une seule page de 4 lignes ; Extensions = nom + Actif/Inactif + « Se règle sur le Mac ».
- **Retiré** : « Mes agents » (jeton, `.mcp.json`, commandes de terminal : poste de travail, M-11), les 10 phrases
  et 11 étapes de « Widgets et raccourcis », l'intro de 3 lignes de « Mes connexions », « jeton » (R5 : « accès »),
  « Révoquer » (« Retirer l'accès »), « Activées sur le serveur » (Actif/Inactif).

### 4.8 Connexion et états sans maison
- **Connexion** (`Mob-Connexion`) : seul écran avec logo (64 px), deux champs sans boîte en rangées de 76 (libellé 20 + champ 44, trait bas `control_line`),
  bouton principal 48 pt pleine largeur collé aux bords « Se connecter » grisé **avec sa raison** s'il manque un champ (M-22). Erreurs sous le
  champ, jamais en toast. États : `Mob-Connexion-etats` (identifiant incorrect, trop d'essais « Réessayez dans
  30 s », versions différentes, choix du téléphone avec « Choisir ce téléphone » grisé et sa raison).
- **Liaison perdue** (`Mob-Liaison-perdue`) : **après un premier état**, ligne d'alerte « Plus de connexion à la
  maison · Réessayer » (44 pt), les tuiles gardent la dernière valeur, **inertes** (interrupteurs grisés, pas de
  toast d'échec). **Au démarrage à froid** : 3 s de squelettes, puis écran « Plus de connexion à la maison » +
  un conseil selon l'endroit (« Le Mac serveur est éteint, en veille, ou n'est plus sur le Wi-Fi de la maison. » ; de
  loin : le réseau de cet appareil et l'accès à distance) + « Réessayer » ; la reprise automatique continue (M-01, M-20).
  « Tailscale » n'est jamais écrit.
- **Ordres** (notification brève, avec « Réessayer ») : « Commande non envoyée » (pas partie, ou refusée par le
  serveur), « Ordre non exécuté » (l'appareil a refusé, ou l'ordre n'est jamais parti du serveur), « Ordre non confirmé »
  (aucune réponse à temps : on ne sait pas). Rien si l'état attendu est déjà là. Jamais renvoyé tout seul.

## 5. La section de pièce (ex-tuile, v2 : coins droits, pleine largeur)

Une `<section>` par pièce, **pleine largeur (393)**, fond `bg`, trait bas 1 px `line`, **aucune carte, aucun écart, aucun
bord de boîte** : l'écran est le conteneur (`charte-v2.md`). Le texte et les icônes sont à 16 px du bord. De haut en bas :

1. **Bande d'en-tête (44 pt, fixe)** en aplat `surface` (pièce allumée : aplat « bande allumée », `surface` mêlé à 16 % de
   `lueur` : `#383a32` sombre, `#fdf3e0` clair ; pas de bord). Nom Headline 17/600 à gauche ; à droite les **lectures de capteur
   nues** (icône 16 + texte 15, sans pastille ni fond), dans cet ordre : alerte (« Pile faible » en warn), porte (« Fermée » /
   « Ouverte » avec son icône ; le nom de la porte seulement s'il y en a plusieurs), humidité (« 46 % »), « Ne répond plus » à la place
   de la lecture d'un capteur muet (avec son nom s'il n'est pas le seul capteur), espacées de 16 px. **Un nom de capteur se coupe (…),
   jamais ce qu'il dit ; le nom de la pièce passe à la ligne, jamais coupé.** Chacune est
   un lien de 44 pt de haut vers la fiche du capteur ; puis le **bloc de température** : aplat teinté du palier de `tokens.json`
   (`temperature.stops`, 28 %), coins droits, **collé au bord droit sur les 44 pt de la bande**, texte `text` Title 2 22/600, lien
   vers Températures. Pas de boîte flottante ni de marge à droite. À xxxLarge seulement, la grappe passe sur une deuxième ligne.
2. **Rangées d'appareils (44 pt + trait de 1 px) sur `bg`** : **une seule règle : toucher la rangée ouvre la fiche, le contrôle à
   droite commande** ; aucun chevron. La partie gauche est un `<a>` (icône 24 à 16 px, écart 16, nom Body 17, valeur Subheadline 15
   `text_secondary` à droite) ; le contrôle est un `<button>` ou un `<input type="checkbox" role="switch">` frère, **jamais dans le lien**.
   - Lampe : interrupteur rectangle 51 × 31 (curseur carré 27 × 27, piste `lueur` ; éteinte `surface_alt` + trait `control_line`),
     `<label>` de 75 × 44. Aucun texte « Allumé » : l'icône `lueur` et l'aplat de la bande le disent.
   - Prise : valeur « 86 W » + interrupteur (piste `ok`).
   - Volet : valeur (« Ouvert », « 35 % », « Fermé ») + bouton de 60 × 44 (visible 36 × 36, `surface_alt`, trait `line`) : flèche bas
     « Fermer » si ouvert, haut « Ouvrir » si fermé.
   - Appareil qui ne répond plus : valeur « Ne répond plus » en warn (600), pas de contrôle ; la rangée ouvre `Mob-Fiche-muet`.
3. **Aspect de la section** : une lampe allumée → bande d'en-tête teintée lueur ; un appareil qui ne répond plus → **trait de 2 px `warn`
   en haut de la section** et la rangée fautive dit « Ne répond plus » en warn (le trait n'est jamais seul : mot et icône).
   Pas de barre latérale colorée.
4. **Fin de liste** : une rangée-lien « Modifier l'ordre des pièces » (§ 5 bis).

**Variantes**

| Cas | Ce qu'on voit | Hauteur |
|---|---|---|
| Salon (lampe allumée, 1 thermomètre, 1 volet) | bande teintée avec « 46 % » et 21,8 °C + 2 rangées | 135 |
| Pièce sans capteur (Cuisine) | bande sans température ni capteur + rangées | 135 |
| Pièce sans appareil commandable (Entrée) | bande avec « Fermée », rien d'autre | 45 |
| Plusieurs thermomètres | bloc = **moyenne** (0,1 °C) ; une lecture nommée par thermomètre (« Salon : 21,4 °C · 46 % ») | +0 ou +44 (à xxxLarge) |
| Deux portes | une lecture par porte avec son nom (« Fenêtre · Ouverte » en warn si ouverte) | +0 |
| Pile faible (Chambre) | « Pile faible » en warn avant la température ; pas de trait warn | 90 |
| Ne répond plus | rangée ou lecture « Ne répond plus » warn + trait de 2 px warn ; la rangée ouvre la fiche muette | + 2 |
| Thermomètre qui ne répond plus, seul | pas de température (pas de valeur périmée) ; lecture « Thermomètre · Ne répond plus » | 45 |
| Sans pièce | section « Sans pièce » : pas de température ; rangées seules ; avant « Ponts » | 44 + 45 n + 1 |
| Ponts | section « Ponts » : une rangée par pont (« 3 appareils » en valeur), lien sans contrôle | 44 + 45 n + 1 |
| Appareils d'un pont | dans leur pièce ; « Exposé par {pont} » dans la fiche | |

Hauteur d'une section = 44 + 45 × rangées + 1 (+ 2 de trait warn). Ordre des rangées : par type (lampes, prises, volets : les
interrupteurs groupés, comme la Cuisine de `Mob-Maison`) puis par nom (M-30). L'étage n'est jamais écrit sur la section (M-08).
**Dynamic Type** : la section **grandit**, rien ne se tronque : nom sur plusieurs lignes, lectures sur une deuxième ligne dès
qu'elles ne tiennent plus à côté du nom (planche « grand texte »), rangées en `min-height`.

## 5 bis. Réordonner les pièces (mode Modifier)

- **Ordre par défaut** : celui du plan (app de bureau). Une pièce **nouvelle arrive en fin de liste** ; un identifiant de pièce
  disparu est **ignoré** dans l'ordre enregistré. « Sans pièce » puis « Ponts » restent à la fin, hors du mode.
- **Entrée** : rangée-lien « Modifier l'ordre des pièces » après la dernière pièce (44 pt, texte `accent_text`) : elle ne coûte rien
  au-dessus de la ligne de flottaison ; ni bouton d'en-tête, ni doublon dans Réglages. Un seul toucher pour entrer (`Mob-Maison-modifier`, tél. 1).
- **Mode Modifier** (tél. 2) : chaque pièce se réduit à sa rangée de 44 (+ trait) : nom à gauche, **poignée « ≡ »** à droite
  (`<button>`, cible 56 × 44). Plus de capteur ni d'appareil. L'en-tête de vue garde « Maison » et montre **« Terminé »** (accent_text, 44 pt)
  à la place du mode et de « ⋯ ». On glisse par la poignée ; la pièce saisie est en aplat `surface_alt` bordée de deux traits `accent_text`
  (tél. 3). **« Rétablir l'ordre du plan »** (fin de liste) n'apparaît que si l'ordre diffère de celui du plan, glissement compris.
- **Pourquoi des poignées et pas l'appui long** : l'appui long a été retiré à la première refonte parce qu'il était invisible (M-05) ;
  dans une PWA iOS il se bat avec le défilement et la sélection de texte et n'a pas de retour haptique. Le mode à poignées est le geste des
  listes iOS (Rappels, Réglages) : il se voit, il marche au clavier et à VoiceOver.
- **Accessibilité** : la poignée est un `<button>` (`aria-label` « Déplacer Salon, position 2 sur 4 », `aria-pressed` pendant la saisie) ;
  flèches haut/bas au clavier ; annonce « Salon, position 2 sur 4 » à chaque pas ; « Terminé » rend le focus au lien d'entrée.
- **Persistance (tranché)** : l'ordre est enregistré **sur l'appareil** (`localStorage`, clé `ostal.rooms`, comme `ostal.temps`), **pas côté serveur**.
  Il n'existe aucun magasin de préférences par compte ; en créer un coûterait un nouveau fichier de persistance, des routes, la
  sauvegarde/export et le nettoyage à la suppression d'un compte, pour un confort faible. Conséquence : chaque appareil a son ordre ;
  **l'app de bureau garde l'ordre du plan**.
- **Touchers** : entrer 1, déplacer = 1 glissement par pièce, sortir 1.

## 6. La page Températures

- **Rangée de titre** : « Températures » 34/700, bloc de mode. **Segment** pleine largeur 1 h · 24 h · 7 j (**36 pt visibles** dans
  une rangée de 44, traits fins, case choisie en `accent_soft`), défaut 24 h, mémorisé (« 1 semaine » devient « 7 j », M-31).
- **Graphique** pleine largeur 393 × 300 : une courbe par pièce (`series_1…8`, une couleur par pièce, tirets au-delà de 8) et, **si l'extension
  Météo est active, une courbe « À l'extérieur »** en tirets (6 4) `text_secondary`. Axes à 12 px (**nombres seuls**, l'unité °C est
  dans la liste), marqueur final carré. Une pièce = une courbe : la moyenne des thermomètres de la pièce.
  **Axe vertical** : plage des courbes cochées arrondie au pas (2 °C si elle tient en 10 °C, sinon 4 °C) : 16 à 24 sans l'extérieur,
  0 à 24 par pas de 4 avec lui (démo : 3,1 à 23,1). Les courbes de pièce sont plus plates quand l'extérieur est coché : accepté.
- **Curseur** : toucher ou glisser fait apparaître une ligne verticale et une bande d'infos **superposée** (elle recouvre le segment de période, rien ne se déplace ; fond opaque, trait bas, bord bas collé au graphique)
  (heure ; « À l'extérieur 8,4 °C · Salon 21,4 °C · Chambre 19,3 °C ») ; relâcher la laisse ; VoiceOver : ajustable par
  incréments (M-23). `touch-action: pan-y` pour ne pas bloquer le défilement.
- **Liste**, rangées de 65 (trait + 64) : **une rangée par pièce qui a un thermomètre, et « À l'extérieur » en première rangée si la
  Météo est active** (aucune rangée, aucune courbe sinon). Chaque rangée est un `<label>` qui commence par une **case à cocher carrée de 22**
  (cible 44) : **cochée = remplie de la couleur de sa courbe avec une coche ; décochée = contour seul** ; elle montre ou masque la
  courbe et **remplace la pastille ronde** (légende et commande en un seul élément). Ligne 1 : case, nom (Body 600), bloc de température
  (aplat teinté collé au bord droit, 20/600) ; ligne 2 : « min 3,1 °C · max 9,6 °C » (+ « · 46 % » pour une pièce). Une pièce dont tous les
  thermomètres ne répondent plus : « Ne répond plus » en warn à la place de la valeur. **Le choix coché/décoché est mémorisé sur l'appareil**
  avec les autres courbes masquées (`ostal.temps`).
- **Courbe extérieure (tranché)** : le serveur ne garde aujourd'hui que le **dernier relevé météo**. L'extension Météo demandera à sa
  source, **dans le même appel**, les **températures horaires des 7 derniers jours** ; aucun stockage nouveau. **Granularité horaire** : sur
  « 1 h » la courbe extérieure est un segment presque plat (accepté). Min/max de la rangée = ceux de la période affichée.
- **Retiré** : tableau Capteur · Actuel · Min · Max à 4 colonnes, tri par identifiant, libellé « Nom (Pièce) », pastilles rondes de couleur,
  cases de 18 px, infobulle muette (M-31, M-14).
- **Ajouté** : moyenne par pièce, humidité, regroupement par pièce, courbe extérieure, cases-légendes. Aucune courbe d'humidité.

## 7. Dynamic Type, zones sûres, clair et sombre

- **Dynamic Type** : en CSS, `font: -apple-system-body` et des `rem` dérivés (Body = 1 rem = 17 px à « Large »). La
  maquette est dessinée à « Large » ; `Mob-Maison-etats` montre xxxLarge (Body 23 px). Rien ne passe sous 12 px
  (Caption 1 = 12). Les cibles sont des `min-height` : elles grandissent avec le texte. Les libellés d'onglet restent à
  10 px (iOS les plafonne aussi). À partir des tailles d'accessibilité, le bloc de mode se met sous le titre.
- **Zones sûres** : `padding-top: max(env(safe-area-inset-top), 0)` ; la barre d'onglets ajoute
  `env(safe-area-inset-bottom)` ; `viewport-fit=cover` ; manifeste : fond de lancement sombre (M-16).
- **Clair et sombre** : suit le système ; thème de référence sombre, thème clair complet dans le gabarit. Blocs de
  température et bande lueur calculées dans les deux thèmes. Texte `text_faint` jamais lu (2,4:1 en clair, M-17).
- **Mouvement** : transitions de 120 ms seulement hors `prefers-reduced-motion`.

## 8. Ancien → nouveau

| Aujourd'hui | Demain |
|---|---|
| Logotype 100 × 32 sur 4 vues | grand titre ; logo seulement sur la connexion |
| 5 onglets dont « Mode » qui change de nom | 4 onglets fixes ; mode = bloc d'aplat |
| « Temp. » | « Températures » |
| Carte d'état (90), Présence (80), Dehors (88), Installer (158), « Pièces » | rien ; ligne d'alerte (44) si point |
| 2 colonnes de pièces, noms tronqués à 17 caractères | 1 colonne, noms entiers |
| Rangée de pièce = un thermomètre parmi les appareils | capteurs et température en grand dans la bande d'en-tête |
| Pastille de température inerte, grise | bloc d'aplat teinté collé au bord, lien vers Températures |
| Tuiles arrondies dans des cartes, 12 px d'écart, marge 16 + 12 | sections pleines largeur, coins droits, un seul retrait de 16 px (v2) |
| Pièces dans l'ordre du plan, sans choix | ordre modifiable sur l'appareil (mode Modifier à poignées) |
| Températures : pastille ronde de couleur, pas d'extérieur | case carrée = légende + commande ; courbe « À l'extérieur » en tirets si Météo |
| Fiche par appui long de 500 ms | toucher la rangée |
| Prise : 3 touchers | interrupteur sur la rangée |
| Feuille de 80 dvh, poignée décorative, « Fermer » | feuille à hauteur de contenu, glisser, « OK » |
| 7 boutons de réglages au bas de Maison | « ⋯ » → liste groupée |
| « Mes agents », jeton, `.mcp.json` | « dans l'app de bureau » |
| Feuille de mode 4 × 72 px, ne se ferme pas | 4 × 44 px, se ferme au choix |
| « Chargement… » sans fin au démarrage à froid | squelettes 3 s, puis « Plus de connexion à la maison » |
| Bandeau de liaison perdue 150-190 px | ligne de 44 pt |
| « injoignable » / « Révoquer » / « jeton » / « Dehors » | « ne répond plus » / « Retirer l'accès » / « accès » / « À l'extérieur » |
| Tableau de températures 4 colonnes | liste par pièce à 2 lignes |
| Événements : 60 cartes de 89 px | 20 rangées de 72 pt |
| Plan : zoom ± et légende | pincement, double toucher |
| Se déconnecter sans confirmation | alerte « Se déconnecter » / « Annuler » |

## 9. Touchers avant et après (depuis l'app ouverte sur Maison)

| Parcours (inventaire § 12) | Avant | Après |
|---|---|---|
| Allumer une lampe | 1 | 1 |
| Allumer une prise | 3 (ligne, Allumer, Fermer) | **1** (interrupteur) |
| Ouvrir ou fermer un volet | 1 | 1 (arrêter : 1) |
| Voir la température d'une pièce | 0 + défilement | **0**, sans défilement (4 pièces tiennent) |
| Voir toutes les températures | 1 | 1 |
| Courbe d'un capteur précis | 1 à 2, courbes mêlées | 1 (onglet) + 1 (masquer les autres), ou 1 depuis le bloc de température de la pièce |
| Réordonner les pièces | n'existait pas | 1 (« Modifier l'ordre des pièces ») + 1 glissement par pièce + 1 (« Terminé ») |
| Voir une caméra / en grand | 1 / 2 | 1 / 2 |
| Changer de mode | 2 (+1 pour fermer) | **2**, la feuille se ferme |
| Voir pourquoi un appareil ne répond plus | 0 le fait, 2 l'heure, jamais la cause | **1** (ligne d'alerte ou rangée) : heure, cause, action |
| Se déconnecter | 1 + long défilement | 3 (« ⋯ », « Se déconnecter », confirmer), sans défilement : **+ 2 voulus** |
| Un réglage quelconque | 1 + long défilement | 2 (« ⋯ », la ligne), sans défilement |
| Activer les notifications | 3 + défilement | 3 (« ⋯ », Notifications, interrupteur) |

Cinq parcours choisis pour la décision : prise (3 → 1), mode (3 → 2), réglages (défilement → 2), pourquoi
(sans issue → 1), voir une température (0 → 0 sans défilement). Un seul parcours s'allonge : se déconnecter, voulu.

## 10. Les deux contraintes

**(a) Une section par pièce avec tous les capteurs et les appareils commandables.** Chaque pièce est **une seule**
section (§ 5). Les capteurs ne sont plus des rangées mêlées aux lampes (M-30, § 14.1 de l'audit) : ils forment la
bande haute de la section (température de pièce en grand, humidité, porte, pile faible, « ne répond
plus »). Les appareils commandables restent en rangées de 44 pt. Les 8 points « à ne pas perdre » de l'audit sont
tenus : regroupement par pièce (plan), moyenne visible sans toucher, section qui change d'aspect (bande lueur, trait warn),
valeur directe, commande d'un toucher (prise : par l'interrupteur), humidité, rangées de 44 pt, mots d'exception.

**(b) Toutes les températures, directement.** « Températures » est un **onglet** de la barre : 1 toucher depuis
n'importe quelle vue, jamais dans un sous-menu (au contraire du bureau). Le bloc de température de la pièce y mène aussi. La page
garde tout ce que l'audit veut préserver (§ 14.2) : tous les capteurs sur un graphique, période, curseur, courbes
masquables, actuel · min · max, équivalent vocal ; et gagne moyenne par pièce, regroupement par pièce, humidité, courbe extérieure.

## 11. Budget de hauteur (Maison, 393 × 852)

715 pt utiles = 852 − 54 (zone sûre haute) − 83 (barre d'onglets et zone basse). Rangée de titre 52, plus aucune marge ni écart ;
sections 135 + 135 + 45 + 90 = 405 : **457 pt** à contenu égal (**521** en v1, 653 avant la critique), **501** avec le lien « Modifier
l'ordre des pièces » (44), il reste 214. Avec la ligne d'alerte (44) et le trait warn de 2 px sur la Chambre : 503 (547 avec le lien), contre 577
en v1. Largeur de contenu d'une pièce : 335 → 361 (+26 px). Grand texte (xxxLarge) : à recalculer sur `Mob-Maison-etats` (v1 : 633 sur 655) ;
une section de plus passe sous la barre, coupée par le défilement. Mode Modifier : 52 + 45 × pièces (+ 44 si « Rétablir »).
Températures : 52 + 44 (segment) + 300 + 65 × rangées = **591** avec 3 rangées (Météo active), 526 avec 2 (551 en v1).
Feuilles (v2) : hauteur du contenu + 95 (bord 1, poignée 16, barre 44, zone sûre 34) ; lampe 219, Réglages 405.

## 12. Points à trancher par Hamdi

1. **Lampe** : interrupteur à droite (règle unique, retenue) ou toucher toute la rangée pour basculer (plus rapide, mais la
   fiche redevient cachée).
2. **Couper la prise du frigo** : interrupteur direct ou confirmation.
3. **Météo** : *tranché (02/12)* : une rangée « À l'extérieur » en tête de Températures **et** une courbe en tirets si l'extension Météo est active, avec case à cocher ; rien sinon.
4. **Ordre des pièces** : *tranché (02/12)* : celui du plan par défaut, **modifiable sur l'appareil** (mode Modifier à poignées, § 5 bis), pas de tri automatique « problèmes d'abord ».
5. **Grand titre de 34 pt** : il se replie en titre de 17 pt au défilement (comportement iOS standard, non dessiné).

## 13. Points techniques tranchés (02/12/2026)

- **Ordre des pièces** : enregistré **sur l'appareil** (`localStorage`, clé `ostal.rooms`, comme `ostal.temps`), pas côté serveur : il n'existe aucun
  magasin de préférences par compte ; en créer un coûterait un nouveau fichier de persistance, des routes, la sauvegarde/export et le nettoyage à la
  suppression d'un compte, pour un confort faible. L'app de bureau garde l'ordre du plan. Pièces nouvelles en fin de liste, identifiants disparus ignorés.
- **Courbe extérieure** : le serveur ne garde aujourd'hui que le dernier relevé météo. L'extension Météo demandera à sa source, dans le même appel, les
  températures horaires des 7 derniers jours ; pas de stockage nouveau. Granularité horaire (sur « 1 h » la courbe extérieure est un segment presque plat :
  accepté). Choix coché/décoché mémorisé sur l'appareil avec les autres courbes masquées.
