# Critique des planches v2 (charte « coins droits, plus de boîte dans la boîte »)

Relecture du 02/12 sur les captures des 25 planches `Mob-*`, après la demande d'Hamdi. Contrôle automatique d'abord
(aucun `border-radius` autre que 0, sauf le cadre du téléphone ; liens valides ; tailles de planche), puis lecture à l'œil.

## Ce qui tient

- **Aucun arrondi** : tuiles, mode, lectures de capteur, interrupteurs, cases, boutons, champs, feuilles, segments, plan.
- **Plus de boîte dans la boîte** : l'écran est le seul conteneur ; un seul retrait de 16 px pour le texte ; les pièces se
  suivent sans espace, séparées par la bande d'en-tête (aplat) et des traits de 1 px.
- **Gain** : Maison de démo 521 → 457 pt à contenu égal ; largeur utile d'une pièce 335 → 361.
- Cibles de 44 pt, contrastes et lexique inchangés.

## Points relevés

| N° | Planche | Constat | Décision |
|---|---|---|---|
| V2-01 | Carte | Le sous-titre disait encore « aucun code touché à ce jour ». | Corrigé : la v1 est livrée, la v2 reste à développer. |
| V2-02 | Températures | Avec « À l'extérieur » coché, l'axe passe de 16–24 à 0–24 : les courbes des pièces sont aplaties. | Assumé et écrit dans la charte (§ 6 A) : décocher la case redonne le zoom, et le choix est mémorisé. |
| V2-03 | Alertes | Les dialogues de confirmation restent une boîte flottante de 270. | Gardé : c'est un dialogue modal, pas une boîte dans une boîte ; coins droits. Seule exception, écrite dans la charte. |
| V2-04 | Maison, grand texte | En xxxLarge, l'en-tête de Chambre passe sur deux lignes (nom, puis pile faible et température). | Gardé : rien n'est tronqué, c'est le comportement voulu en Dynamic Type. |
| V2-05 | Événements | Les vignettes gardent le retrait de 16 px à gauche. | Gardé : même alignement que le texte des autres listes ; les coller au bord ne gagne aucune hauteur. |
| V2-06 | Caméras | Les bandeaux de nom sous l'image sont en noir vidéo, hors jetons. | Gardé : c'est l'habillage de la vidéo, déjà en v1. |
| V2-07 | Maison | Sans arrondi, l'interrupteur ne se distingue plus d'un bouton par sa forme. | Gardé : la couleur (lueur, ok) et la position du curseur carré portent l'état ; à revoir si Hamdi le lit mal à l'essai. |
| V2-08 | Réglages, Notifications | Le bouton « Envoyer un essai » est un aplat pleine largeur entre deux bandes de 8 px. | Gardé : c'est la règle des groupes de feuille. |

## Verdict

Les planches sont validées pour le développement. Aucun point bloquant ; V2-07 est le seul à surveiller à l'essai.
