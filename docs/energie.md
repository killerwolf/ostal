# Consommation d'électricité (extension « Électricité (Linky) »)

Ostal montre la consommation d'électricité de la maison, relevée chez Enedis par le compteur Linky :
une rangée « Hier : X kWh » en fin de Maison, et une feuille **Consommation** (barres sur 30 jours ou
12 mois, total, courbe à la demi-heure de la veille) dans l'app web.

## Ce qu'il faut

1. Un compteur Linky et un compte client Enedis.
2. Un jeton **Conso API** (`conso.boris.sh`, service indépendant et gratuit) : on y donne son accord
   dans l'espace client Enedis, puis on reçoit le jeton.
3. Pour la courbe à la demi-heure : activer sa collecte dans l'espace client Enedis. Sans elle, les
   jours arrivent quand même ; la feuille le signale.

## Réglage (sur le Mac seulement)

**Ostal Server › Extensions › Électricité (Linky)** : le numéro de compteur (PRM, 14 chiffres) et le
jeton. Le jeton est gardé sur le Mac (fichier `0600`), jamais réaffiché, jamais écrit dans les journaux,
jamais servi par l'API. Un autre PRM sans redonner le jeton efface le jeton. « Délier le compteur… »
éteint l'extension et efface PRM, jeton et relevés.

L'API ne règle rien : `PUT /api/extensions/linky` répond 403 pour tous les comptes.
`GET /api/energy` est lisible par tous les comptes (comme la météo) et ne donne jamais le PRM ni le jeton.

## Appels

- **Une fois par jour**, à une heure fixe entre 6 h 10 et 7 h 50 tirée du PRM (pour ne pas tous appeler
  à la même minute), puis un second essai vers 9 h 30 seulement si la veille manque. Après la veille,
  la courbe de la veille. Rien après 10 h.
- **À l'activation**, l'historique est repris par morceaux (180 jours de relevés journaliers par appel,
  jusqu'à 3 ans ; 7 jours de courbe), au plus un appel par minute.
- **Erreurs** : 401 ou 403 → le jeton est refusé, plus aucun appel tant que le jeton ou le PRM ne
  change pas ; 429 ou 5xx → nouvel essai espacé (1 à 15 min) ; 400 pendant la reprise → fin de
  l'historique disponible ; un refus de la courbe ne bloque jamais les jours.

## Données gardées

`linky.json` dans le dossier de l'extension, écrit de façon atomique : 3 ans de jours (kWh) et
7 jours de courbe (kW, début de chaque demi-heure). Les valeurs hors de toute vraisemblance (plus de
500 kWh par jour, plus de 60 kW) sont écartées. Éteindre l'extension garde les relevés ; les délier ou
changer de PRM les efface.

## À vérifier avec un vrai jeton

Le format de Conso API n'est pas documenté de façon stable ; l'analyse (`extensions/conso.rs`) est
tolérante et essayée sur des exemples inventés dans la forme des réponses enregistrées par le projet
`bokub/linky`. Au premier vrai relevé, vérifier :

- la forme réelle (`grandeur[].points[]`, champs `v` et `d`) et les unités (Wh par jour, W pour la courbe) ;
- que `d` de la courbe est bien la **fin** de la demi-heure, en heure locale, et que `p` vaut `PT30M` ;
- les longueurs maximales d'un appel (180 jours, 7 jours de courbe) et la profondeur de l'historique ;
- les erreurs 400 exactes en fin d'historique, et si 403 est utilisé ;
- la durée de vie du jeton ;
- puis remplacer les exemples de `crates/server/src/extensions/fixtures/conso-*.json` par une vraie
  réponse rendue anonyme.
