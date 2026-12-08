# Critique des maquettes mobiles (première passe) et corrections demandées

Relecture sévère des 24 planches `Mob-*` sur quatre axes : HIG iOS, minimalisme (« l'espace coûte cher »),
les deux contraintes d'Hamdi (une tuile par pièce avec tous ses capteurs ; Températures en onglet), et
cohérence avec les refontes SERVEUR et APP. Chaque point porte un numéro C-xx, repris dans les corrections.

## Ce qui tient

- Quatre onglets fixes, « Températures » en toutes lettres à un toucher : la contrainte (b) est tenue.
- Une tuile par pièce, une colonne, rien avant la première pièce : la contrainte (a) est tenue sur le principe.
- Mode en pastille, réglages derrière « ⋯ », démarrage à froid avec « Réessayer », fiche « Ne répond plus »
  qui dit la cause et l'action, lexique validé appliqué, pas de fausse barre d'état.

## Défauts majeurs

### C-01 La tuile gaspille une ligne entière pour les capteurs
En-tête de 48 pt (nom + température) PUIS une ligne de 44 pt pour une seule pastille « 46 % ». La tuile Entrée
fait 94 pt pour dire « Fermée ». Sur quatre pièces, 132 pt perdus.
**Correction.** Les capteurs montent dans l'en-tête, à droite du nom, dans cet ordre : alertes (« Pile faible »),
porte (« Fermée » / « Ouverte », avec son icône ; le nom de la porte seulement s'il y en a plusieurs), humidité,
puis la température en grand. Chaque lecture reste une pastille-lien de 44 pt de haut (32 visibles, 36 pour la
température) vers la fiche du capteur ou vers Températures. La grappe passe sur une deuxième ligne seulement
si elle ne tient pas à côté du nom (grand texte, beaucoup de capteurs) : `flex-wrap`. Hauteurs de démo :
Salon 140, Cuisine 140, Entrée 50, Chambre 95 ; total 521 pt au lieu de 653.

### C-02 Trois gestes différents pour trois appareils, et un chevron qui ment
Lampe : toucher = bascule, chevron = fiche. Prise : toucher = fiche, interrupteur = bascule. Volet : toucher =
commande, chevron = fiche. En iOS, un chevron dit que TOUTE la rangée navigue. Et une lampe allumée est dite
quatre fois (icône, « Allumé », fond, bord).
**Correction : une seule règle.** Toucher la rangée ouvre la fiche ; le contrôle à droite commande.
- Lampe : interrupteur 51 × 31 (piste `lueur` #ffc35a quand allumée, #39464f éteinte). Plus de texte « Allumé ».
- Prise : valeur « 86 W » + interrupteur (piste `ok` #4cc07e).
- Volet : valeur (« Ouvert », « 35 % », « Fermé ») + bouton 44 × 44 (visible 36 × 32, fond surface_alt, bord
  line, rayon 8) avec flèche vers le bas « Fermer » si ouvert, vers le haut « Ouvrir » si fermé.
- Appareil qui ne répond plus : valeur « Ne répond plus » en warn, pas de contrôle ; la rangée ouvre Mob-Fiche-muet.
- Plus aucun chevron dans les tuiles. La partie gauche de la rangée est un `<a>` (icône 24, nom, valeur 15 pt
  text_secondary à droite), le contrôle est un `<button>` ou un `<input type="checkbox" role="switch">` frère,
  jamais dans le lien.

### C-03 Les feuilles sont à moitié vides
Fiche volet, fiche muette, Mode, Réglages : 80 à 300 pt de vide, et « Informations techniques » collé en bas.
**Correction.** Une feuille a la hauteur de son contenu (poignée 20 + barre 44 + contenu + 16 + 34 de zone
sûre), posée en bas ; plus de bande vide. « Informations techniques » suit directement le contenu (12 pt).
Réglages devient une feuille à hauteur de contenu, plus une feuille « grande ».

### C-04 Réglages : trois titres de groupe pour cinq rangées
« Cet iPhone », « Maison » (une seule rangée), « Compte ».
**Correction.** Deux groupes sans titre : [Notifications · Mon téléphone · Raccourcis et widget · Extensions]
puis [Hamdi · 2 connexions ; Se déconnecter]. La note « Agents d'IA, journal et plan : dans l'app de bureau. »
reste, en Footnote, seule phrase de la feuille.

### C-05 Textes en double ou d'explication permanente
- Connexion : « Saisissez l'identifiant et le mot de passe. » sous un bouton grisé. À retirer ; le bouton reste
  actif (HIG : pas de bouton principal désactivé sans raison visible), l'erreur vient après l'envoi.
- « Trop d'essais. » + « Réessayez dans 30 s. » : une seule ligne d'erreur « Trop d'essais. Réessayez dans 30 s. »
- Choix du téléphone : « Touchez un téléphone dans la liste. » à retirer.
- Caméras, états : « Ne répond plus » écrit trois fois (ligne d'alerte, vignette, pied). Garder la ligne
  d'alerte et le pied de vignette ; rien au centre. « Vidéo non prise en charge » : une seule fois, dans la
  ligne d'alerte (« Vidéo non prise en charge · iOS 17 requis ») ; les vignettes ne répètent rien.
- Événements : « normal » sur chaque rangée est du bruit. N'afficher le niveau que s'il est « suspect » ou
  « critique ».
- Réglages › Notifications : la rangée « Notifications » sous le titre « Notifications » devient « Autoriser ».
- Réglages › Raccourcis et widget : retirer la rangée grisée « Retirer l'accès » du widget non installé et la
  note « Le widget n'est pas installé. » (l'état « À installer » le dit déjà).
- Températures, état vide : « Ajoutez-en sur le Mac. » (pas « depuis l'application Ostal du Mac »).

### C-06 Températures : unités répétées, segment trop haut
« °C » cinq fois sur l'axe. Segment de 48 pt.
**Correction.** Axe : nombres seuls (24, 22, 20, 18, 16), l'unité est dans le titre et la liste. Segment :
36 pt visibles (zone de toucher 44). Le reste est bon. Ajouter dans la planche d'états un cinquième cas court
n'est pas nécessaire.

### C-07 Plan : un sélecteur d'étage inventé, en bas, pour une maison d'un seul niveau
**Correction.** Le segment d'étages n'existe que s'il y a au moins deux étages, et il se place en haut sous le
titre. La démo n'a qu'un niveau : pas de segment, le plan prend la hauteur. Sous chaque pastille d'appareil,
le nom seul (plus de deuxième ligne de valeur : elle est dans la tuile et dans la fiche), sauf la valeur d'un
état anormal (« Pile faible », « Ne répond plus »).

### C-08 Connexion : deux mises en page
Le formulaire n'est pas à la même hauteur dans Mob-Connexion et dans Mob-Connexion-etats.
**Correction.** Même position partout (« Ostal » à 120 pt sous la zone sûre).

### C-09 Mob-Main à jour
« 23 planches » : il y en a 24. Reporter les décisions corrigées (capteurs dans l'en-tête ; la rangée ouvre la
fiche, le contrôle commande ; feuilles à hauteur de contenu) et la hauteur gagnée (653 → 521 pt pour la démo).

## Points laissés à Hamdi (non corrigés, à trancher)
1. Lampe : interrupteur à droite (règle unique, retenue) ou toucher toute la rangée pour basculer (plus rapide,
   mais la fiche redevient cachée).
2. Couper la prise du frigo : interrupteur direct ou confirmation.
3. Météo : une rangée « À l'extérieur » en tête de Températures si l'extension Météo est active, ou rien.
4. Ordre des pièces : celui du plan, ou pièces à problème d'abord.
5. Grand titre de 34 pt : il se replie en titre de 17 pt au défilement (comportement iOS standard, non dessiné).
