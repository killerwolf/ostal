# Automatismes

[← Retour au README](../README.md)

Onglet **« Automatismes »** (anciennement « Règles », puis « Automatisations ») : à gauche, une liste de 420 px où chaque
règle s'écrit en phrase, avec son interrupteur et sa **dernière exécution** (« aujourd'hui 18:30 »).
Une règle dont la dernière exécution a échoué le dit (icône, cause) et propose **Réessayer**, qui
relance un essai. À droite, l'éditeur de la règle sélectionnée (**Quand**, **Seulement si**,
**Alors**, **Essayer maintenant**) ; en bas, la dernière exécution et **Historique ▸**.

Dans l'app web, **Réglages › Automatismes** montre les mêmes règles en lecture seule (voir
[App web](web-app.md)).

## Composer une règle

| | Possibilités |
|---|---|
| **Quand** | le mode de la maison devient Présent, Absent, Nuit ou Vacances (voir [Modes](modes.md)) ; une caméra (ou n'importe laquelle) détecte une personne, un chat, un chien ou un véhicule (voir [Détection](detection.md)) ; une porte / fenêtre s'ouvre ou se ferme ; une mesure (température, humidité, puissance, pile, ouverture d'un volet) dépasse ou descend sous un seuil, éventuellement pendant N minutes ; une prise / lampe s'allume ou s'éteint ; un appareil reste injoignable N minutes ; à une heure donnée, certains jours |
| **Si** (toutes les conditions) | plage horaire (elle peut passer minuit : 22:00 → 07:00) ; le mode de la maison est l'un des modes cochés (« Absent ou Vacances ») ; porte ouverte / fermée ; prise allumée / éteinte ; mesure au-dessus / en dessous d'une valeur |
| **Alors** (dans l'ordre) | notification macOS ; allumer / éteindre / inverser une prise ou lampe ; ouvrir / fermer / arrêter un volet ou l'amener à N % d'ouverture ; appeler une URL (webhook) ; attendre N secondes ; changer le mode de la maison (voir [Modes](modes.md)) |

**« Essayer maintenant »** exécute les actions tout de suite, sans vérifier « Quand » ni « Si ».

## Exemples

- **Porte ouverte la nuit** — Quand : la porte d'entrée s'ouvre. Si : entre 23:00 et 06:00.
  Alors : notifier « {appareil} ouverte à {heure} ».
- **Veilleuse du soir** — Quand : à 19:30, du lundi au vendredi. Alors : allumer la prise de
  la lampe.
- **Frigo en surconsommation** — Quand : la puissance de la prise du frigo dépasse 150 W
  pendant 15 min. Alors : notifier.
- **Capteur muet** — Quand : le thermomètre ne répond plus depuis 60 min. Alors : notifier.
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
| `{valeur}` | valeur ou état (« ouverte », « 26,40 °C », « allumée », « ne répond plus »…, le nom du mode pour « Quand le mode devient… », la classe pour une détection : « personne », « chat », « chien », « véhicule ») |
| `{heure}` | heure du déclenchement (HH:MM) |
| `{regle}` | nom de la règle |
| `{description}` | pour une détection : la phrase qui décrit l'événement (voir [Descriptions](descriptions.md)) ; vide sans description |
| `{niveau}` | pour une détection : `normal`, `suspect` ou `critique` ; vide sans description |
| `{qui}` | pour une détection : les noms des personnes vues, séparés par des virgules (« Anna », « Hamdi, Inconnu ») ; « Inconnu » sans visage reconnu (voir [Reconnaissance des visages](reconnaissance-visages.md)) |
| `{source}` | pour « Quand le mode devient… » : d'où vient le changement (« raccourci iPhone », « app web », « app de bureau », « fenêtre du serveur », « automatisme « Nuit à 23 h » », « autre ») ; vide sinon |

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

Une règle **activée** qui ne partirait jamais n'est pas enregistrée non plus : une heure **sans aucun
jour coché**, ou une plage horaire **qui commence et finit à la même heure**. Le message nomme la règle.
Une règle déjà enregistrée ainsi par une ancienne version ne bloque rien : ni le démarrage, ni l'import
d'une sauvegarde, ni l'enregistrement des autres règles.

Si le Mac ne peut pas écrire les règles (disque plein), rien ne change : les anciennes règles restent en
service, chez tout le monde, et l'app dit que l'enregistrement a échoué. Il en va de même pour le plan.

## Quand une règle se déclenche

- **Anti-rafale** : « pas plus d'une exécution toutes les N minutes » (1 min par défaut).
- **Seuils** : une règle ne se déclenche qu'une fois tant que le seuil reste franchi ; elle
  se réarme quand la mesure repasse de l'autre côté. Un redémarrage ne la fait pas repartir si elle
  l'a déjà fait ; si le seuil a été franchi pendant l'arrêt, elle part à la première mesure reçue.
  « Pendant N minutes » ne compte que le temps où l'appareil répond : s'il ne répond plus, le décompte
  est suspendu, puis reprend à son retour (une minute d'écoute au moins). Un redémarrage remet ce décompte
  à zéro.
- **Appareil qui ne répond plus** : le décompte continue pendant un redémarrage, et la règle ne prévient
  qu'une fois par absence. Après un redémarrage, l'appareil doit rester sans réponse encore 5 minutes
  (moins si la règle demande moins) avant qu'elle parte : le réseau du Mac met parfois un moment à
  revenir. Les volets Somfy comptent aussi (compte refusé).
- **À heure fixe** : une fois par jour, même si le serveur redémarre. Un horaire manqué de **10 minutes
  au plus** (redémarrage, Mac en veille) est rattrapé, et le journal le dit ; au-delà, la règle ne part
  pas et une notification « Règle non exécutée » le signale (sauf si le mode de la maison ne convient
  pas). Plusieurs règles manquées ou inachevées après un même arrêt donnent **une seule** notification
  (4 noms, puis « et N autres ») ; le journal garde une ligne par règle. Les conditions sont regardées une seule fois, à ce moment-là. Une règle créée, déplacée ou
  réactivée après son heure attend le lendemain. **Changement d'heure** : une heure qui n'existe pas
  (2 h 30 en mars) devient une heure plus tard (3 h 30) ; une heure qui existe deux fois (2 h 30 en
  octobre) ne compte que la première fois.
- **Mode** : une règle « Quand le mode devient X » ne se lance que sur un **changement** : redemander
  le mode actuel, ou le mode lu au démarrage du serveur, ne déclenche rien. Dans « Seulement si », au
  moins un mode doit être coché (le serveur refuse une condition sans mode).
- **Détection** : une règle part **une fois par passage**, pas à chaque image : à son début (dès la
  première détection), ou, pour une règle qui suit une classe précise, quand cette classe **apparaît**
  en cours de passage (une personne sort de la voiture, le maître suit le chien). L'anti-rafale
  s'applique en plus. Sans case cochée, n'importe quelle classe compte (une fois, à l'ouverture).
  Sur les téléphones, les messages « Notifier » de ces règles sont regroupés avec ceux de la caméra
  (voir [Notifications](notifications.md#ce-que-lon-reçoit)) ; les autres actions ne changent pas.
- **Changements uniquement** (porte, prise, lampe) : une règle part quand l'état reçu est différent du
  **dernier état connu**. La toute première valeur d'un appareil ne déclenche rien, pas plus que les
  mesures relues de l'historique au démarrage. Mais un changement survenu pendant une coupure (appareil
  qui ne répond plus, serveur arrêté) est vu **au retour** : une porte fermée avant la panne et trouvée ouverte
  fait partir « Quand la porte s'ouvre » à ce moment-là, avec l'heure du retour. Ouverte puis refermée
  pendant la coupure, elle ne déclenche rien.
- **Commandes** : si une prise, une lampe ou un volet Matter n'est pas connecté ou ne répond pas,
  l'ordre est réessayé **une fois**, dès que l'appareil est revenu, dans les 3 minutes. Les autres
  actions n'attendent pas ; l'étape suivante (après « Attendre ») et la fin de la règle, si. En cas
  d'échec, le journal le dit et une notification « Appareil non commandé » (ou « Volet non commandé »)
  part. Jamais de second essai pour un ordre refusé par l'appareil, pour « Arrêter » un volet, ni pour
  « Inverser » quand l'ordre est **peut-être** passé : inverser deux fois ne ferait rien. « Essayer maintenant »
  répond tout de suite, sans second essai.
- **Le second essai ne défait rien.** Il est abandonné si la règle n'est plus voulue, si un ordre **plus
  récent** a été donné à l'appareil (dans l'app ou par une autre règle : le dernier ordre demandé gagne),
  même si cet ordre a échoué. Une personne qui demande **la même chose** que la règle n'annule rien : si
  son ordre échoue aussi, la règle réessaie quand même. Pour un volet Somfy dont le service reste en
  panne, ce second essai peut être refusé sans être envoyé : la notification le dit. Il est aussi abandonné,
  pour « Quand le mode devient X », si la maison n'est plus en X. À son retour, l'appareil dit
  d'abord son état (30 secondes au plus) : le même qu'avant la panne, l'ordre part ; déjà celui voulu, il
  n'y a rien à faire ; un autre, quelqu'un y a touché (au mur, par exemple) et l'ordre est abandonné. Une
  prise ou une lampe qui ne dit rien est commandée. Un **volet**, lui, n'est renvoyé que si sa position
  est connue et n'a pas bougé : dans le doute, il reste où il est et une notification le signale.
- **Changer le mode** : la règle ne se dit réussie que si le mode est vraiment enregistré. Sinon le
  journal en donne la cause et une notification « Mode non changé » part.
- **Volets Somfy (extension)** : la règle attend la réponse de Somfy (une minute au plus) avant de
  se dire réussie. Si Somfy ne répond pas, l'ordre est réessayé **une fois**, environ une minute plus
  tard, et seulement si la règle est toujours voulue et si aucun autre ordre n'a été donné depuis à ce
  volet (la même demande faite par une personne ne compte pas ; Ostal ne voit pas la télécommande Somfy) ; en cas d'échec, le
  journal de la règle le dit et une notification « Volet non commandé » part. Un mot de passe refusé
  n'est jamais réessayé. Un ordre plus récent pour le même volet remplace celui qui attend : la règle
  dont l'ordre est remplacé le dit (« abandonné »).
- **Quand Somfy ne répond pas** : une panne compte une seule fois, quel que soit le nombre de volets
  commandés. Les ordres encore en file ne partent pas (« non exécuté ») et un nouvel ordre est refusé
  pendant 30 s, puis une minute au plus si la panne dure. Un volet que Somfy refuse attend 30 s, sans
  bloquer les autres. « Trop de demandes » garde une longue attente (1, 2, 4… 15 minutes), pour tout le
  compte.
- **Une seule exécution à la fois par règle** : si elle se déclenche de nouveau pendant « Attendre »,
  elle repart du début et l'attente aussi. « Mouvement : allumer, attendre 5 min, éteindre » éteint donc
  5 minutes après le **dernier** passage. Les actions d'avant l'attente sont refaites (allumer une lampe
  allumée ne change rien), sauf « Inverser », déjà fait. Si l'anti-rafale ou une condition retient ce
  nouveau déclenchement (souvent parce que la règle a elle-même allumé la lampe), rien n'est refait,
  seule l'attente repart ; cela vaut pour les portes, prises, détections, modes et horaires, pas pour
  les seuils ni « ne répond plus ». Pendant qu'une action se fait, les déclenchements attendent leur tour :
  tous (5 au plus) pour une règle sans « Attendre », seulement le dernier pour une règle avec.
- **Redémarrage pendant « Attendre »** : la suite est gardée sur le disque et reprend. Une échéance
  passée depuis **15 minutes au plus** est faite tout de suite ; plus vieille, elle ne l'est pas (la
  maison a pu changer) et une notification « Règle non terminée » dit ce qui reste à vérifier. De même
  si le serveur s'arrête au milieu des actions : rien n'est refait, pour ne pas agir deux fois. La même
  limite vaut après une longue veille du Mac.
- **Après « Attendre »** : la règle est relue. Si elle a été désactivée, supprimée ou modifiée pendant
  l'attente, ou si la maison n'est plus dans un des modes de sa condition « mode », la suite n'est pas
  faite et le journal de la règle dit « arrêtée » et pourquoi. Les autres conditions ne sont pas revues :
  les actions de la règle elle-même les changent souvent (« si la lampe est éteinte : allumer, attendre
  5 min, éteindre »), et une plage horaire a été vérifiée au départ. Une règle qui change elle-même le
  mode ne revoit pas sa condition « mode ». « Essayer maintenant » ne regarde ni l'interrupteur ni le mode : seule
  une règle supprimée ou modifiée l'arrête.

## Limites

- Les règles sont exécutées par **le serveur**, en continu, même quand aucun client n'est ouvert.
  Rien ne part pendant que le serveur est arrêté ou que le Mac est en veille ; ce qui est repris
  ensuite est décrit ci-dessus.
- Les notifications partent vers les clients connectés au serveur et s'affichent dans leur
  interface, **et** vers les iPhone et iPad abonnés en web push, même app fermée (catégorie
  « Règles », voir [Notifications](notifications.md)). Un client de bureau fermé ne reçoit rien.
- Le temps de veille du Mac compte dans « pendant N minutes » et « ne répond plus depuis N minutes » : au réveil,
  une telle règle peut partir un peu trop tôt.
- Des passages qui se suivent sans arrêt prolongent « Attendre » sans limite.
- Une règle modifiée pendant son attente est abandonnée : seul le journal le dit.
- Pas encore de déclencheur « appui sur un bouton » (BILRESA…).

## Sauvegarde

Les règles sont dans `regles.json` (voir [Données](donnees.md)). Ce que le serveur retient de leur
exécution (dernière fois, « déjà signalé », suites en attente) est dans `regles-etat.json`, qui n'est
**pas** dans la sauvegarde. Sans ce fichier (première fois avec cette version, import), les règles
repartent sans mémoire et sans rafale : aucun horaire passé n'est rattrapé, et un seuil déjà franchi est
tenu pour signalé. Le mode démo utilise
`regles-demo.json`, avec trois règles d'exemple.
