# Serveur de test de l'app web et mesure d'écart avec les maquettes

Outillage de développement, **sans aucune dépendance** (node 22, Chrome installé). Il n'est pas
embarqué dans le binaire : `crates/server/src/net/webapp.rs` n'inclut que des fichiers nommés de
`crates/server/web/`, et il n'y a ni `build.rs` ni lecture de dossier.

Il ne touche jamais au vrai serveur : il ne se lie qu'à `127.0.0.1`, refuse le port 8443, ne parle à
aucune maison, caméra ni service, et n'ouvre aucune adresse `.ts.net`.

## Ouvrir l'app de test dans son navigateur

```
node crates/server/web-mock/serveur.mjs 8765
```

puis http://127.0.0.1:8765 (n'importe quel identifiant et mot de passe). Sans numéro, le système
choisit un port libre et l'adresse s'affiche. `Ctrl-C` arrête le serveur. L'app est servie telle
qu'elle est dans `crates/server/web/` : un fichier modifié se voit au rechargement (rien n'est mis en
cache, et il n'y a pas de service worker).

Changer de scénario : `http://127.0.0.1:8765/app/?scenario=alerte`, ou
`http://127.0.0.1:8765/__mock/scenario/alerte` (le serveur le retient et repart de l'état de départ du
scénario). `http://127.0.0.1:8765/__mock/scenarios` les liste. Les commandes (allumer, fermer, changer de
mode) modifient l'état en mémoire et sont diffusées par le WebSocket, comme avec le vrai serveur.

Scénarios : `normal`, `alerte` (Volet de la chambre ne répond plus), `sans-plan`,
`vide-temperatures` (aucun thermomètre), `historique-vide`, `hors-ligne` (l'API coupe les connexions),
`froid` (l'API ne répond jamais), `connexion` (pas de session), `erreur-connexion`, `trop-d-essais`,
`camera-panne` (Garage), `camera-connexion`, `camera-codec`, `commande-erreur`, `meteo` (relevé
« À l'extérieur »), `sans-evenement`, `visages` (reconnaissance des visages active : trois comptes, groupes à nommer, événements avec visages, tout en mémoire), `visages-eteints`, `membre` (le compte n'est pas administrateur), `grande-maison` (dix pièces : Maison défile, le grand titre se replie),
`energie` (Électricité : 400 jours de relevés, section de Maison et page Consommation ; avec la température dehors par jour et `GET /api/mode/history`, une semaine de vacances il y a 9 à 15 jours), `energie-jeton-refuse`,
`gaz` (Électricité et Gaz : section « Énergie » et page Consommation à deux fluides, même température et même mode jour par jour ; le gaz suit le froid), `gaz-identifiants-refuses`, `etages` (plan en vrais mètres sur deux étages : appareils serrés, volets et fenêtres sur les murs du bord).
Les abonnements aux notifications (`POST /api/push/subscriptions`, cases, retrait) sont gardés en mémoire.

## Capturer et mesurer en une commande

```
node crates/server/web-mock/capture.mjs --sortie /tmp/mesure
```

Il démarre le serveur de test et un Chrome sans fenêtre (profil jetable, arrêtés à la fin), capture
chaque écran de `ecrans.mjs` (393 × 852, zones sûres 54 / 34 simulées, thème sombre ou clair), capture
les maquettes de `docs/refonte-mobile/canvas/project/` à la même taille (un téléphone à la fois pour
les planches), puis mesure l'écart. Options : `--seulement Maison,Plan` (par fragments de nom),
`--sans-mesure`, `--sans-maquettes`, `--sans-app`, `--ecrans autre-table.mjs`, `--web <dossier>` (une
autre copie de `web/`, par exemple `git archive HEAD crates/server/web | tar -x -C /tmp/ref`).
Une exécution complète dure environ deux minutes.

Résultat dans le dossier de sortie : `rapport.md` (tableau écran par écran : écart global, par bande
— en-tête, contenu, barre d'onglets — et tranches de 71 px les plus écartées), `rapport.json`,
`captures.json` (état de chaque capture, erreurs de console de l'app), et les images `app/`,
`maquette/` et `ecart/` (app | maquette | écarts en rouge).

Position du texte, mot à mot : `--geo` écrit aussi `geo/app/<écran>.json` et `geo/maquette/<écran>.json` (chaque
texte visible avec sa boîte), et `node crates/server/web-mock/geodiff.mjs <sortie> [fragment de nom…]` liste, pour chaque
texte de la maquette, l'écart de position (dx, dy), de largeur, de police et de graisse avec l'app, puis les textes
manquants ou en trop (`BOITES=1` ajoute les boîtes des sections, boutons, liens…). C'est l'outil pour trouver pourquoi un
écran s'écarte de la maquette d'un pixel.

Vérifier un comportement qui n'a pas de maquette : `--ecrans crates/server/web-mock/ecrans-verif.mjs --sans-maquettes`
(grand titre qui se replie à 17 pt après défilement et revient en haut, feuille plafonnée sous la zone sûre dont le corps
défile). Une étape `{ verifier: "expression", message }` marque l'écran « non atteint » si l'expression est fausse.

`ecrans-finitions.mjs` fait de même pour les noms longs, les petits écrans (320, 375 et 393 px, bureau) et les états rares,
en sombre et en clair (scénario `noms-longs`).

Mesurer deux images à part : `node crates/server/web-mock/ecart.mjs a.png b.png [ecart.png]`.

## Corriger la table des écrans

Tout est dans `ecrans.mjs`, avec sa légende en tête. Un sélecteur introuvable ne casse rien : l'écran
est marqué « non atteint » avec l'étape qui a manqué. Les sélecteurs par texte (`{ texte: "Caméras",
dans: "nav" }`) survivent mieux aux refontes que les identifiants.

## Essai

```
node crates/server/web-mock/serveur.test.mjs
```

## Limites

- Les zones sûres sont simulées par `Emulation.setSafeAreaInsetsOverride` ; si une version de Chrome
  ne l'a pas, `captures.json` le dit et les écrans n'ont pas de marge haute.
- Chrome n'a pas le « Dynamic Type » d'iOS : « grand texte » est approché par une taille de police
  de 23 px sur `html`. Les polices sont celles du Mac, pas SF : l'écart de texte n'est jamais nul.
- Les caméras n'ont aucune vidéo : le flux annonce « en direct » sans image, les captures sont des
  dégradés. Les clips d'événements répondent 404.
- Pas de service worker (il épinglerait une vieille coquille) ni de notifications push réelles. Pour l'écran
  Réglages › Notifications, l'entrée `pwa: true` de `ecrans.mjs` fait croire à l'app qu'elle est installée sur l'écran
  d'accueil, notifications autorisées et déjà abonnée (faux service worker et faux abonnement injectés par la capture ;
  l'app n'est pas modifiée).
- L'heure affichée (« À jour à… ») est celle de la capture : elle diffère toujours de la maquette.
- Les données sont déterministes (aucun `Math.random`) ; seuls les repères relatifs à « aujourd'hui »
  suivent la date du jour, à l'heure de Paris.
