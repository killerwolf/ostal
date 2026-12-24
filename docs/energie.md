# Consommation d'électricité et de gaz (extensions « Électricité (Linky) » et « Gaz (GRDF) »)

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
  change pas ; 429 ou 5xx → nouvel essai espacé (1 à 15 min) ; 400 pendant la reprise → on
  passe au morceau d'avant ; réponse illisible → même morceau redemandé une heure puis un jour après,
  puis sauté ; deux morceaux sautés de suite → fin de l'historique disponible ; un refus de la courbe ne bloque jamais les jours.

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

`dateFin` est **exclue** (doc de conso.boris.sh) et `d` est le jour mesuré (fichiers d'essai de
`bokub/linky`) : la demande finit à aujourd'hui pour recevoir la veille. Chaque relevé quotidien reçu
écrit au journal (INFO) une ligne `linky : quotidien demandé du … au … (exclu) : N date(s) reçue(s) du …
au …, M jour(s) mesuré(s) du … au … ; veille (…) présente | reçue sans mesure | absente` : des dates
seulement, ni PRM ni jeton. Elle dit si Enedis n'a pas encore publié la veille ou l'a envoyée sans
valeur.

# Gaz (extension « Gaz (GRDF) »)

Ostal montre la consommation de gaz par jour, en kWh et en m³, relevée par le compteur **Gazpar** : une
rangée « Hier : X kWh (gaz) » en fin de Maison (section « Énergie » avec l'électricité) et la feuille
**Consommation**, qui passe de l'électricité au gaz.

## Pourquoi l'espace client

GRDF est le distributeur (quel que soit le fournisseur, TotalEnergies ou un autre). Son API officielle
(ADICT) est réservée aux entreprises. Un particulier n'a que son **espace client monespace.grdf.fr** :
Ostal s'y connecte comme la bibliothèque libre [pygazpar](https://github.com/ssenart/pygazpar) (et
l'intégration Home Assistant « gazpar » qui l'utilise). C'est **fragile** : GRDF peut changer sa page de
connexion ou demander un CAPTCHA (signalé en 2023, pas systématique depuis). Ostal s'arrête alors et le
dit, sans insister.

## Réglage (sur le Mac seulement)

**Ostal Server › Extensions › Gaz (GRDF)** : l'identifiant (adresse e-mail) et le mot de passe de
l'espace client GRDF, et le **PCE** seulement si le compte a plusieurs compteurs (14 chiffres, sur la
facture ; vide : le seul compteur du compte). Le mot de passe est gardé sur le Mac (fichier `0600`),
jamais réaffiché, jamais écrit dans les journaux, jamais servi par l'API. Un autre identifiant sans
redonner le mot de passe efface le mot de passe. « Délier le compte… » éteint l'extension et efface
identifiant, PCE, mot de passe et relevés.

`PUT /api/extensions/gazpar` répond 403 pour tous les comptes. `GET /api/energy` (champ `gas`) ne donne
jamais l'identifiant, le PCE ni le mot de passe.

## Connexion et appels

1. `GET https://monespace.grdf.fr/` : redirection vers la page de connexion Okta de
   `connexion.grdf.fr`, qui porte un `stateToken` (les `-` écrits `\x2D`). Comme pygazpar, on prend
   la première occurrence qui a une valeur lisible (une `null` ou vide plus haut est sautée) ; la clé
   et la valeur peuvent aussi être entre guillemets échappés (`\"`, `\x22`, `\u0022`, `&quot;`, d'une
   configuration écrite dans une chaîne ou un attribut), simples ou sans guillemets, avec des `\`
   doublés et des `\/` ; en dernier recours un `?stateToken=…` d'une adresse, puis un `stateHandle`
   de la page. Le cookie `ln` (l'identifiant) n'est posé qu'après cette page, comme pygazpar.
2. `POST https://connexion.grdf.fr/idp/idx/identify` (`identifier`, `stateHandle`), puis
   `POST …/idp/idx/challenge/answer` (`credentials.passcode`, `stateHandle`).
3. `success.href` est suivi jusqu'à monespace.grdf.fr, qui pose le cookie de session.
4. Relevés : `GET /api/e-conso/pce/consommation/informatives?dateDebut=…&dateFin=…&pceList[]=<PCE>`
   (et `GET /api/e-conso/pce` pour trouver le PCE s'il n'est pas donné).

Les redirections sont suivies à la main (10 au plus), en https et chez `*.grdf.fr` seulement ; les
cookies restent en mémoire, le temps d'une session, et passent à `curl` par son entrée standard, comme
le mot de passe.

- **Une connexion par relevé, 3 au plus par jour.** À l'activation, quelle que soit l'heure, l'historique
  (1 095 jours) est repris en trois tranches de 365 jours, **dans la même session**. Ensuite, un relevé
  par jour à une heure fixe entre 6 h 10 et 7 h 50, tirée du compte, seulement s'il manque la veille ;
  il redemande la dernière semaine (GRDF publie avec 1 à 2 jours de retard). Rien après 10 h.
- **Erreurs** : identifiants refusés (401, `E0000004`) → plus aucun appel tant que l'identifiant ou le
  mot de passe ne change pas ; **CAPTCHA**, code par e-mail ou SMS, ou autre étape demandée → pareil
  (message « vérification ») ; PCE inconnu ou à choisir → pareil tant que le PCE ne change pas ; 429,
  5xx, page HTML au lieu des données ou pas de réponse → nouvel essai après 10 puis 20 minutes, dans la
  limite de 3 connexions par jour ; réponse d'une forme inattendue → plus rien ce jour-là. Aucune boucle
  de réessais. Le blocage est gardé dans `gazpar.json` (une empreinte) et tient après un redémarrage.

## Données gardées

`gazpar.json` dans le dossier du serveur, écrit de façon atomique (`0600`) : 3 ans de jours en kWh et
en m³. Sans `energieConsomme`, l'énergie est `volume × coefficient de conversion`. Plus de 500 kWh ou
de 60 m³ par jour, un relevé de plusieurs jours (données publiées) ou « Absence de données » sont
écartés. Ni identifiant, ni PCE, ni mot de passe : des empreintes seulement.

## À vérifier avec un vrai compte

L'analyse (`crates/server/src/extensions/gazpar.rs`) est faite de fonctions pures essayées sur des
exemples **inventés**, dans la forme des fichiers d'essai publics de pygazpar
(`crates/server/src/extensions/fixtures/gazpar-*`). Au premier vrai relevé, vérifier :

- que la page d'accueil redirige bien vers Okta et porte `"stateToken"` (et rien qui demande JavaScript) ;
- les cookies nécessaires (dont `ln`, posé par pygazpar avec l'identifiant) et la chaîne de
  redirections de `success.href` jusqu'à monespace.grdf.fr (moins de 10, toutes chez `*.grdf.fr`) ;
- l'en-tête `User-Agent` de navigateur (repris de pygazpar) : s'il peut devenir « Ostal » ;
- la forme réelle de l'étape `identify` (`challenge-authenticator`, `currentAuthenticatorEnrollment`)
  et d'un refus (401 et `E0000004`), et ce que renvoie un CAPTCHA ;
- la liste des PCE (`idObject`) et le comportement avec un PCE étranger au compte (403 supposé) ;
- les relevés : `journeeGaziere`, `energieConsomme` (kWh entiers ?), `volumeBrutConsomme` (m³), si
  `dateFin` est inclus, la profondeur réelle (1 095 jours) et le retard de publication ;
- ce que renvoie l'API quand la session a expiré (page HTML supposée), et l'adresse où mènent ses
  redirections : Ostal tient pour « parcours changé » une réponse de l'API renvoyée hors de
  `https://monespace.grdf.fr/api/`, et une connexion qui ne finit pas sur `monespace.grdf.fr` ;
- que `GET /api/e-conso/pce?details=false` convient (pygazpar envoie `False`) ;
- puis remplacer les exemples par une vraie réponse rendue anonyme.

**Diagnostic.** Chaque « réponse inattendue » écrit d'abord au journal une ligne
`gazpar : diagnostic, étape « … » : <motif> ; HTTP <statut> ; hôte <hôte> ; type <type> ; JSON {<clés>} ;
codes Okta [<noms>]` (plus, selon le cas, l'hôte vers lequel on était renvoyé, le nombre de redirections
suivies et le nombre de cookies reçus pour monespace.grdf.fr). Étapes : page d'accueil et redirection Okta,
`stateToken`, `identify`, `challenge/answer`, `success.href` et redirections, cookie de session, liste des
PCE, relevés. Jamais de corps de réponse, d'adresse complète, de cookie, de jeton (`stateToken`,
`stateHandle`), d'identifiant, de mot de passe ni de PCE : les clés qui ressemblent à un PCE ou à une
donnée sont écrites `<masqué>`. À l'étape `stateToken`, le motif dit pourquoi le jeton manque
(`absent de la page`, ou `illisible :` valeur à caractère inattendu, valeur vide, sans valeur entre
guillemets (null ?), mot sans « : ») et la ligne ajoute
`page : stateToken ×N (formes), stateHandle ×N (formes), repères […]` : le nombre d'occurrences, leurs
formes et des mots connus présents dans la page (`interactionHandle`, `introspect`, `oktaData`,
`OktaSignIn`, `captcha`, `<form`, `<noscript`…), en mots fixes, jamais une valeur ni sa longueur.

**Outil de mise au point `gazpar-essai`.** Pour voir la connexion en direct, sans le serveur :
`cargo run --offline -p ostal-server --example gazpar-essai -- [--jusqua accueil|identify|challenge|session|releves] [--brut DOSSIER] [--pce PCE] [--jours N]`.
Il passe par le même code que le serveur (`gazpar::fetch_observed`, la session de `CurlGazpar`) : une
correction trouvée ici vaut pour le serveur. Les identifiants sont lus dans
`~/.config/ostal/gazpar-essai.env` (ou `--env FICHIER`), hors du dépôt, en `chmod 600` :
`GRDF_LOGIN=…` et `GRDF_PASSWORD=…`. **Une seule** tentative par lancement, sans nouvel essai ; les
connexions du serveur comptent aussi chez GRDF. `--jusqua accueil` n'envoie aucun identifiant : c'est le
premier essai à faire. Pour chaque requête : méthode, hôte et chemin (sans requête), statut, `Location`,
type, taille, noms des cookies reçus, clés JSON de premier et second niveau, codes Okta (`remediation`,
clés et classes des `messages`) ; pour la page de connexion, les repères du diagnostic et un « squelette »
de chaque `stateToken`/`stateHandle` avec 40 caractères de contexte, où chaque valeur est remplacée par sa
longueur et sa classe de caractères ; pour les relevés, le nombre de jours et les dates extrêmes. Tout
l'affichage est masqué (identifiant, mot de passe, jetons et cookies vus, e-mails, suites de 14 chiffres,
longs jetons). `--brut DOSSIER` enregistre les réponses entières, **avec leurs secrets**, dans un dossier
`0700` hors du dépôt, pour soi seul : à effacer après usage. Jamais par défaut.

# La feuille Consommation : un graphique combiné

La feuille **Consommation** de l'app web montre sur un seul graphique, jour par jour (30 jours) ou mois par
mois (12 mois) :

- les **kWh d'électricité** (couleur de série 1) et **de gaz** (série 2). Les deux cochées, chacune a sa
  bande et son axe (le gaz pèse souvent dix fois l'électricité : sur un axe commun, l'électricité serait
  illisible) ;
- en **fond**, la part du temps où la maison était **vide** (mode Absent ou Vacances) : plus le fond est
  foncé, plus elle l'a été ; aucun fond pour un jour inconnu ;
- en **tirets**, la **température extérieure moyenne** du jour (ou du mois), sur un axe en °C à droite.

Une légende à cases masque ou affiche chaque série ; toucher le graphique lit le jour (ou le mois) : kWh
d'électricité, kWh de gaz, % du temps vide, °C. Le zoom à la demi-heure de l'électricité reste en
dessous : la courbe du jour touché quand elle existe (7 derniers jours), sinon celle de la veille. Une
valeur inconnue s'écrit « — » et n'entre jamais dans une moyenne ; elle ne vaut jamais 0.

## Maison vide : `GET /api/mode/history?since=AAAA-MM-JJ`

Aucune série n'est tenue à part : le serveur relit le **journal d'audit** (`serveur/audit/AAAA-MM.jsonl`),
où chaque changement de mode laisse une ligne. Réponse :

```json
{
  "since": "2026-06-09", "oldest": "2026-06-09", "mode": "present",
  "intervals": [[1765000000.0, 1765030000.0, "absent"], [1765030000.0, 1765190000.0, "present"]],
  "daily": [["2026-06-09", null], ["2026-12-01", 0.417], ["2026-12-02", 1.0]]
}
```

- `daily` : un jour local par entrée, de `since` à aujourd'hui (en cours), avec la part du temps en mode
  **Absent ou Vacances** (de 0 à 1), ou `null` si le mode n'est pas connu ce jour-là (moins d'une heure
  connue). `intervals` : `[début, fin, mode]` en secondes Unix, contigus, coupés à la période.
- **6 mois au plus** : c'est la durée de conservation du journal. Un `since` plus ancien est ramené à
  `oldest` ; sans `since`, 30 jours ; une date mal formée répond 400.
- **Avant le premier changement connu, le mode est inconnu** : la ligne d'un changement ne dit pas quel
  était le mode d'avant. Sans aucun changement dans le journal, le mode est celui d'aujourd'hui depuis la
  plus ancienne ligne du journal.
- Un mode remis par l'import d'une sauvegarde n'est pas noté au journal : il n'apparaît pas.
- Lisible par toute personne connectée, comme `/api/energy`. Seulement le **mode de la maison** et ses
  heures : jamais qui l'a changé, d'où, par quel raccourci, ni qui est présent.

## Température dehors : `outside` de `GET /api/energy`

`"outside": {"enabled": true, "daily": [["2026-12-01", 7.4, 3.1, 11.0]]}` : moyenne, minimum et maximum
du jour (°C), 3 ans au plus ; vide tant que l'extension **Météo extérieure** est éteinte ou sans lieu.
Servie ici plutôt que dans `/api/weather` : l'app relit la météo chaque minute (étiquette du plan) mais
les consommations toutes les 10 minutes, et la feuille lit tout d'une requête.

D'où viennent les jours (fichier `meteo-jours.json` du dossier `serveur/`, `0600`, écrit d'un coup) :

1. **Nos relevés** : à chaque relevé réussi (toutes les 15 minutes), la série horaire des 7 derniers
   jours donne la moyenne, le minimum et le maximum de chaque jour local **entier** qu'elle couvre (le
   premier et le dernier jour de la série, coupés, sont laissés de côté). Ces jours remplacent ceux de
   l'archive.
2. **L'archive d'Open-Meteo** (`archive-api.open-meteo.com/v1/archive`, seulement si l'extension Météo est
   activée) : les mêmes coordonnées arrondies au kilomètre, deux dates et `timezone=auto` (les jours du
   lieu). D'abord **une fois** les 3 dernières années, par tranches de 6 mois (une tranche derrière chaque
   relevé réussi, soit 6 appels en une heure et demie ; une heure d'attente après un échec), puis **au
   plus une tranche par jour** pour les jours qui manquent encore (plus vieux que 7 jours). L'archive ne
   remplace jamais un jour connu ; un jour qu'elle ne donne pas n'est plus redemandé.

Éteindre l'extension Météo ou changer de lieu efface cet historique (comme le relevé) ; la reprise
recommence à la réactivation.

Essais : réponse d'archive **reconstituée d'après le format documenté** par Open-Meteo
(`extensions/fixtures/archive.json`, jamais appelée d'ici), faux client qui compte les appels (6 tranches,
puis au plus une par jour, même quand l'archive ne rend rien ou ne répond pas).
