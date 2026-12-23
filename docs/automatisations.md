# Automatisations

[← Retour au README](../README.md)

Onglet **« Automatisations »** (anciennement « Règles ») : à gauche, une liste de 420 px où chaque
règle s'écrit en phrase, avec son interrupteur et sa **dernière exécution** (« aujourd'hui 18:30 »).
Une règle dont la dernière exécution a échoué le dit (icône, cause) et propose **Réessayer**, qui
relance un essai. À droite, l'éditeur de la règle sélectionnée (**Quand**, **Seulement si**,
**Alors**, **Essayer maintenant**) ; en bas, la dernière exécution et **Historique ▸**.

## Composer une règle

| | Possibilités |
|---|---|
| **Quand** | le mode de la maison devient Présent, Absent, Nuit ou Vacances (voir [Modes](modes.md)) ; une caméra (ou n'importe laquelle) détecte une personne, un chat, un chien ou un véhicule (voir [Détection](detection.md)) ; une porte / fenêtre s'ouvre ou se ferme ; une mesure (température, humidité, puissance, pile, ouverture d'un volet) dépasse ou descend sous un seuil, éventuellement pendant N minutes ; une prise / lampe s'allume ou s'éteint ; un appareil reste injoignable N minutes ; à une heure donnée, certains jours |
| **Si** (toutes les conditions) | plage horaire (elle peut passer minuit : 22:00 → 07:00) ; le mode de la maison est l'un des modes cochés (« Absent ou Vacances ») ; porte ouverte / fermée ; prise allumée / éteinte ; mesure au-dessus / en dessous d'une valeur |
| **Alors** (dans l'ordre) | notification macOS ; allumer / éteindre / inverser une prise ou lampe ; ouvrir / fermer / arrêter un volet ou l'amener à N % d'ouverture ; appeler une URL (webhook) ; attendre N secondes ; changer le mode de la maison (voir [Modes](modes.md)) |

**« ▶ Tester »** exécute les actions tout de suite, sans vérifier « Quand » ni « Si ».

## Exemples

- **Porte ouverte la nuit** — Quand : la porte d'entrée s'ouvre. Si : entre 23:00 et 06:00.
  Alors : notifier « {appareil} ouverte à {heure} ».
- **Veilleuse du soir** — Quand : à 19:30, du lundi au vendredi. Alors : allumer la prise de
  la lampe.
- **Frigo en surconsommation** — Quand : la puissance de la prise du frigo dépasse 150 W
  pendant 15 min. Alors : notifier.
- **Capteur muet** — Quand : le thermomètre reste injoignable 60 min. Alors : notifier.
- **Volets du soir** — Quand : à 21:30. Alors : fermer le volet du salon, ouvrir à 20 % celui
  de la cuisine. L'ouverture d'un volet ne sert de seuil que si le moteur connaît sa position.

- **Alerte de porte selon le mode** — Quand : la porte d'entrée s'ouvre. Si : le mode est Absent
  ou Vacances. Alors : notifier « {appareil} ouverte à {heure} ».
- **Accueil** — Quand : le mode devient Présent. Alors : allumer la lampe de l'entrée.
- **Quelqu'un dans l'allée** — Quand : la caméra « Allée » détecte une personne. Si : le mode est
  Absent ou Vacances. Alors : notifier « {valeur} détectée sur {appareil} à {heure} ».

## Textes et variables

Les textes des notifications et des webhooks acceptent :

| Variable | Remplacée par |
|---|---|
| `{appareil}` | nom de l'appareil qui a déclenché la règle (de la caméra pour une détection) |
| `{valeur}` | valeur ou état (« ouverte », « 26,40 °C », « allumée »…, le nom du mode pour « Quand le mode devient… », la classe pour une détection : « personne », « chat », « chien », « véhicule ») |
| `{heure}` | heure du déclenchement (HH:MM) |
| `{regle}` | nom de la règle |
| `{description}` | pour une détection : la phrase qui décrit l'événement (voir [Descriptions](descriptions.md)) ; vide sans description |
| `{niveau}` | pour une détection : `normal`, `suspect` ou `critique` ; vide sans description |
| `{qui}` | pour une détection : les noms des personnes vues, séparés par des virgules (« Anna », « Hamdi, Inconnu ») ; « Inconnu » sans visage reconnu (voir [Reconnaissance des visages](reconnaissance-visages.md)) |
| `{source}` | pour « Quand le mode devient… » : d'où vient le changement (« raccourci iPhone », « app web », « app de bureau », « fenêtre du serveur », « automatisation « Nuit à 23 h » », « autre ») ; vide sinon |

Une règle dont le texte emploie `{description}` ou `{niveau}` **attend la description** de l'événement
(à la fin du passage, ou dès la première description si « Décrire dès l'ouverture » est coché) avant de
partir ; sans description (fonction désactivée, plafond atteint, erreur), elle part avec ces variables
vides. Voir [Descriptions](descriptions.md).

**Visages.** Le déclencheur « une caméra détecte… » a un filtre **« de »** : n'importe qui (par défaut),
**quelqu'un d'inconnu** (un visage non reconnu, ou aucun visage exploitable : dans le doute, la règle part),
**quelqu'un de la maison** (au moins un visage, tous reconnus : c'est le filtre des **règles**, plus strict que la règle de notification, qui se tait dès qu'une personne de la maison est reconnue ; un contact sans compte compte, sauf si sa case « Compter comme gens de la maison » est décochée ; un tel contact décoché n'est **pas** non plus « inconnu » : seul le filtre « une personne précise » le retrouve) ou **une personne précise** (un compte ou un contact qui a
donné son accord). Une règle qui **filtre sur les visages** ou dont le texte emploie `{qui}` **attend la fin du
passage et le résultat de la reconnaissance** (5 secondes au plus après la fin) avant de partir : elle part
donc **plus tard** que les autres règles de détection, qui, elles, partent toujours à l'ouverture. Si la
reconnaissance est éteinte ou sans moteur, rien n'attend : la règle est évaluée tout de suite, sans visage
(« quelqu'un d'inconnu » part, « quelqu'un de la maison » non). Une règle qui emploie aussi `{description}`
attend les deux. Le filtre se règle dans l'éditeur de règles de l'app de bureau (il n'y a pas d'éditeur de
règles dans l'app web).

**Un visage n'est pas une clé.** Une règle dont le déclencheur a le filtre « quelqu'un de la maison » ou
« une personne précise » **ne peut ni changer le mode, ni appeler une adresse web, ni ouvrir ou déplacer
un volet (seule la fermeture est permise), ni piloter autre chose qu'une lumière** (une prise peut commander
une porte, un garage ou une vanne) : une photo montrée à la caméra ne doit rien ouvrir. Permis :
notifications, attente, lumières, fermeture d'un volet. Une lumière allumée par une telle règle ne doit pas non
plus déclencher, de proche en proche, une règle qui ouvre ou change le mode. Le serveur refuse l'enregistrement
(message qui nomme la règle), l'exécution revérifie, et l'éditeur de l'app de bureau grise ces actions.
Le filtre « inconnu » et les règles sans filtre ne changent pas.

## Webhooks

L'action « Appeler une URL » fait un GET, ou un POST si un corps est saisi (envoyé en JSON
s'il commence par `{`, en texte sinon). Seules les adresses `http://` et `https://` sont
acceptées ; délai maximal de 10 s. Pratique pour IFTTT, ntfy, Slack, Home Assistant…

**Variables dans l'adresse** : leur valeur est encodée (« Porte d'entrée » devient
`Porte%20d%27entr%C3%A9e`), donc un espace, un accent, `&` ou `#` dans un nom ne casse plus l'appel. Ce que
vous tapez autour ne change pas : un espace tapé dans l'adresse reste à écrire `%20`. Une variable ne
peut donc pas fournir un morceau d'adresse avec ses `/`. Dans le corps, les valeurs partent telles quelles,
caractères de contrôle compris ; seul un caractère nul est refusé, à l'enregistrement de la règle.

L'adresse (qui porte souvent une clé) et le corps sont donnés à `curl` par son entrée standard : ils
n'apparaissent pas dans la liste des processus du Mac. Un proxy réglé dans l'environnement ou dans
`~/.curlrc` n'est pas employé. En cas d'échec, l'historique dit pourquoi sans citer l'adresse.

**`{qui}` dans une adresse ou un corps de webhook envoie les noms des personnes vues à l'adresse que vous avez
choisie** (un service extérieur, dont vous êtes responsable) : c'est la seule façon dont un nom quitte le Mac,
et c'est vous qui la décidez, règle par règle. N'employez pas `{qui}` dans un webhook si vous ne voulez pas que
ces noms sortent.

Une règle **activée** doit avoir une adresse complète : tant qu'elle est vide ou à moitié saisie,
l'ensemble des règles reste un brouillon (bandeau orange, et « ⚠ Règles non enregistrées » dans la
barre du haut) et rien n'est envoyé au serveur. Le bouton « Revenir à la version du serveur »
abandonne ce brouillon. Une règle **désactivée** peut garder une adresse incomplète ; c'est aussi
ce que fait l'import d'une sauvegarde de la v0.2.1 pour ses brouillons (voir
[migration.md](migration.md)).

## Quand une règle se déclenche

- **Anti-rafale** : « pas plus d'une exécution toutes les N minutes » (1 min par défaut).
- **Seuils** : une règle ne se déclenche qu'une fois tant que le seuil reste franchi ; elle
  se réarme quand la mesure repasse de l'autre côté. Un seuil déjà franchi au démarrage se
  déclenche à la première mesure reçue.
- **Mode** : une règle « Quand le mode devient X » ne se lance que sur un **changement** : redemander
  le mode actuel, ou le mode lu au démarrage du serveur, ne déclenche rien. Dans « Seulement si », au
  moins un mode doit être coché (le serveur refuse une condition sans mode).
- **Détection** : une règle part **une fois par passage**, pas à chaque image : à son début (dès la
  première détection), ou, pour une règle qui suit une classe précise, quand cette classe **apparaît**
  en cours de passage (une personne sort de la voiture, le maître suit le chien). L'anti-rafale
  s'applique en plus. Sans case cochée, n'importe quelle classe compte (une fois, à l'ouverture).
  Sur les téléphones, les messages « Notifier » de ces règles sont regroupés avec ceux de la caméra
  (voir [Notifications](notifications.md#ce-que-lon-reçoit)) ; les autres actions ne changent pas.
- **Changements uniquement** : au démarrage ou à la reconnexion, la première valeur connue
  d'un appareil ne déclenche rien, pas plus que les mesures relues de l'historique.
- **Commandes** : une prise, une lampe ou un volet ne peut être commandé que si l'appareil
  (ou son pont) est connecté à ce moment-là ; sinon l'action échoue et le journal l'indique.
- **Volets Somfy (extension)** : la règle attend la réponse de Somfy (une minute au plus) avant de
  se dire réussie. Si Somfy ne répond pas, l'ordre est réessayé **une fois**, environ une minute plus
  tard, et seulement si la règle est toujours voulue (comme après « Attendre ») ; en cas d'échec, le
  journal de la règle le dit et une notification « Volet non commandé » part. Un mot de passe refusé
  n'est jamais réessayé. Un ordre plus récent pour le même volet remplace celui qui attend : la règle
  dont l'ordre est remplacé le dit (« abandonné »).
- **Après « Attendre »** : la règle est relue. Si elle a été désactivée, supprimée ou modifiée pendant
  l'attente, ou si la maison n'est plus dans un des modes de sa condition « mode », la suite n'est pas
  faite et le journal de la règle dit « arrêtée » et pourquoi. Les autres conditions ne sont pas revues :
  les actions de la règle elle-même les changent souvent (« si la lampe est éteinte : allumer, attendre
  5 min, éteindre »), et une plage horaire a été vérifiée au départ. Une règle qui change elle-même le
  mode ne revoit pas sa condition « mode ». « Tester » ne regarde ni l'interrupteur ni le mode : seule
  une règle supprimée ou modifiée l'arrête.

## Limites

- Les règles sont exécutées par **le serveur**, en continu, même quand aucun client n'est ouvert.
  Elles s'arrêtent si le serveur s'arrête (Mac en veille, service arrêté).
- Les notifications partent vers les clients connectés au serveur et s'affichent dans leur
  interface, **et** vers les iPhone et iPad abonnés en web push, même app fermée (catégorie
  « Règles », voir [Notifications](notifications.md)). Un client de bureau fermé ne reçoit rien.
- Pas encore de déclencheur « appui sur un bouton » (BILRESA…).

## Sauvegarde

Les règles sont dans `regles.json` (voir [Données](donnees.md)). Le mode démo utilise
`regles-demo.json`, avec trois règles d'exemple.
