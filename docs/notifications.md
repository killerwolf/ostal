# Notifications sur iPhone et iPad (web push)

[← Retour au README](../README.md) · [App web](web-app.md) · [Automatismes](automatisations.md) · [Détection](detection.md) · [Données](donnees.md)

Ticket n° 17. L'app web installée sur l'écran d'accueil reçoit une alerte **même fermée** : une
porte qui s'ouvre en mode Absent, une personne devant la caméra, une pile faible… C'est le « web
push » standard (VAPID, RFC 8292 ; message chiffré de bout en bout, RFC 8291), sans application à
installer et sans compte chez qui que ce soit.

## Activer sur l'iPhone ou l'iPad

**Il faut** : iOS ou iPadOS **16.4 ou plus**, et l'app **ajoutée à l'écran d'accueil**. Safari, dans
un onglet ordinaire, ne reçoit pas de notifications : c'est une règle d'Apple.

1. Ouvrez l'app web par l'adresse **`https://<nom-du-mac>.<tailnet>.ts.net/app/`** (voir
   [Accès à distance](acces-distant.md)). L'adresse directe en `:8443` ne convient pas : son
   certificat est auto-signé, et iOS n'accepte ni service worker ni notifications sans un certificat
   reconnu.
2. Dans Safari : **Partager** → **Sur l'écran d'accueil** → **Ajouter**.
3. Ouvrez **Maison** depuis l'écran d'accueil (pas depuis Safari) et connectez-vous.
4. Onglet **Appareils**, tout en bas : **Notifications** → **Activer les notifications sur cet
   appareil** → **Autoriser**.
5. **Envoyer un essai** : la notification « Notifications activées » arrive en quelques secondes.

L'app dit elle-même ce qui manque (version d'iOS trop ancienne, app ouverte dans Safari au lieu de
l'écran d'accueil, notifications refusées dans Réglages). Sur un Mac ou un PC, Safari, Chrome, Firefox
et Edge marchent aussi (même bouton).

## Ce que l'on reçoit

Chaque appareil choisit ses catégories (toutes cochées au départ) :

| Catégorie | Quand | Texte |
|---|---|---|
| **Règles « Notifier »** | une règle exécute « Notifier » | le titre et le message de la règle (variables remplacées) |
| **Détections caméra** | un passage détecté sur une caméra en **Surveillance** ([Détection](detection.md)) : **un seul message par événement** (voir plus bas), à la fin du passage ; si une [description](descriptions.md) est attendue, avec elle (45 s au plus après la fin) | « Personne · Entrée » ; la description et le niveau de menace, ou « Passage détecté à 14:05. » ; le toucher ouvre la fiche de l'événement |
| **Pile faible** | une pile passe sous **15 %** ; un seul message, jusqu'à ce qu'elle remonte à 20 % ou plus (retenu même après un redémarrage du serveur). Si aucun appareil n'a pu le recevoir, l'alerte revient à la mesure suivante. Un appareil qui ne donne pas de pourcentage : son signal « pile faible » (un message, jusqu'à ce qu'il redevienne correct). Dès qu'un pourcentage a été lu, c'est lui qui fait foi | « Capteur salon : pile à 12 %. » |
| **Un appareil ou une caméra ne répond plus** | un appareil, ou une **caméra en Surveillance**, ne répond plus depuis **10 minutes** ; un message par panne, **un seul pour une panne commune** (voir plus bas) | « Prise du four ne répond plus depuis 10 minutes. » ; « La caméra Entrée ne répond plus depuis 10 minutes : elle ne surveille plus. » ; « 6 appareils ne répondent plus : caméra Entrée, Prise du four, Lampe, Volet et 2 autres. La caméra ne surveille plus. » |
| **Demandes d'un agent d'IA à valider** | un [agent d'IA](agents-ia.md#les-confirmations-e3) demande une action sensible (changer le mode, commander un appareil sensible…) ; **seulement les appareils de la personne à qui appartient l'agent**, jamais ceux des autres ; urgence haute, valable 5 minutes (la durée de la demande) | « Demande à valider : « Claude Code » attend votre accord dans l'app Ostal. » **Rien de plus** : ni le mode demandé, ni l'appareil, car le texte s'affiche sur l'écran verrouillé et « Vacances » dit que la maison est vide. Le toucher ouvre l'accueil, où la carte « Demandes à valider » attend |

- **Un seul message par événement et par caméra** : tant que les passages s'enchaînent devant une même
  caméra, chaque appareil n'est prévenu qu'**une fois**, détection et règles « Notifier » déclenchées par
  cette caméra réunies. Un nouveau message part : pour une **autre caméra** (tout de suite) ; après
  **10 minutes de calme** devant la caméra ; si le **mode de la maison** a changé ; si le **niveau de
  menace** monte ; si une **personne** apparaît alors que le message ne parlait que d'un animal ou d'un
  véhicule ; si un **visage inconnu** apparaît alors qu'il ne nommait que des gens reconnus. Devant une
  caméra où ça bouge sans arrêt, il n'y a donc pas de rappel. Tous les passages restent enregistrés dans
  l'app. La question « Est-ce bien vous ? » part toujours et compte comme le message de l'événement.
- **Reconnaissance des visages** ([détails](reconnaissance-visages.md#alertes-et-notifications)) : quand elle
  est allumée sur le Mac, le message d'un passage attend ses résultats, **5 secondes au plus** après la fin du
  passage (rien ne change, aucun retard, si elle est éteinte ou sans moteur). Puis : en **Présent** et **Nuit**,
  si **au moins une personne de la maison** est reconnue (compte actif, ou contact dont la case « Compter
  comme gens de la maison » est cochée), l'appareil **ne reçoit pas** le message, **même si des inconnus,
  des visages illisibles ou des contacts à la case décochée l'accompagnent** (« si je suis avec un invité, je
  suis avec un invité ») ; aucune personne de la maison reconnue, ou un délai dépassé : il part comme avant
  (sans nom si les visages n'étaient pas prêts). En **Absent** et **Vacances**, il part **toujours**, avec le nom dans le titre (« Personne · Anna ·
  Entrée »). Le choix **« Ne pas me prévenir pour les gens de la maison »** (Réglages › Notifications, sous
  « Me prévenir pour ») est **par appareil**, coché par défaut. Le nom reste dans la maison : il n'est jamais
  envoyé à l'API d'Anthropic (seule l'image part, pour la description).
- **« Est-ce bien vous ? »** (en **Absent** et **Vacances** seulement, [détails : lot 6](reconnaissance-visages.md)) :
  quand une personne **avec un compte** est reconnue par une caméra, **ses** appareils reçoivent « Est-ce bien
  vous ? · Entrée » **à la place** de l'alerte du passage ; les autres appareils gardent l'alerte ordinaire
  (avec le nom). Un inconnu dans le passage est dit dans le texte. Au plus **une question par personne toutes
  les 10 minutes** (ensuite, l'alerte ordinaire) ; sans appareil abonné aux passages : rien de plus ; un
  contact sans compte n'en reçoit jamais. Le toucher ouvre un petit écran de l'app (capture, « Passer la
  maison en Présent », « Ce n'est pas moi ») : **la notification ne porte aucun jeton et rien ne change sans
  un appui** dans une session connectée, avec les droits habituels. Le texte ne dit pas le mode de la maison
  (écran verrouillé).
- **Panne commune** (box, routeur Thread, disjoncteur) : quand un appareil atteint les 10 minutes, le même
  message annonce aussi les appareils et caméras qui ne répondent plus depuis **4 minutes** ou plus (une coupure
  commune n'est vue qu'au bout de 5 minutes par certains appareils branchés). Il les compte et en nomme quatre
  au plus, caméras d'abord ; rien n'est retardé. Le texte est refait au moment d'envoyer : ce qui répond de
  nouveau n'y est plus. Les capteurs à pile, dont le silence se voit jusqu'à 15 minutes après la coupure,
  peuvent faire un ou deux messages de plus.
- **Caméra qui ne répond plus** : seulement si elle doit surveiller, c'est-à-dire en **Surveillance** dans le mode du
  moment avec au moins une chose à détecter. Rien pour une caméra arrêtée ou seulement en direct, ni avant son
  premier essai au démarrage du serveur. Les 10 minutes comptent à partir du moment où elle devrait surveiller
  et ne répond pas : une caméra débranchée le matin est annoncée 10 minutes après le passage en Absent. Une
  fois l'annonce reçue, elle n'est refaite qu'après un vrai retour (ou une adresse modifiée), même si le mode
  change. Une caméra qui répond mais refuse le mot de passe ou le chemin : « refuse la connexion ».
- **Panne que personne n'a reçue** (Internet coupé plus de 6 heures, refus du service de push) : elle est
  annoncée de nouveau, une fois par heure au plus, jusqu'à ce qu'un appareil la reçoive ou qu'elle finisse. Une
  fois reçue par un appareil, elle n'est pas refaite pour un autre qui l'aurait manquée (son service de push
  était coupé et le mode a changé entre-temps). Si
  personne ne voulait cette catégorie, elle s'annonce dès que quelqu'un la coche. Ce qui est déjà annoncé
  n'est pas retenu sur le disque : **un redémarrage du serveur annonce de nouveau**, après 10 minutes, une
  panne toujours en cours.
- Pour une alerte plus fine (seulement en mode Absent, seulement la porte d'entrée…), décochez
  « Détections caméra » et faites une règle « Quand une détection… seulement si le mode est Absent →
  Notifier » : elle arrive par la catégorie « Règles ».
- **Internet coupé un moment** : le message attend et part au retour du réseau (voir
  [plus bas](#internet-coupé-ou-service-saturé)).
- Les alertes et détections partent en urgence **haute** (affichées tout de suite), valables 1 heure
  chez le service de push ; pile et pannes en urgence normale (24 h et 6 h).
- **Jamais** dans le texte : l'adresse d'une caméra, un identifiant ou un mot de passe de caméra, un
  identifiant d'appareil brut, une adresse `rtsp://` ou IP, un chemin du Mac. Le serveur masque ce
  qui y ressemble (« <adresse> », « <appareil> », « ••• ») avant l'envoi, y compris dans les textes
  des règles. Un appareil sans nom s'appelle « Un appareil ».

## Internet coupé ou service saturé

Un message que le réseau n'a pas laissé passer (box qui redémarre, Internet coupé), ou que le service
de push refuse pour l'instant (429, 5xx), **attend et repart** :

- un nouvel essai 2 secondes après, puis 4, 8, 16, 32 et enfin toutes les 60 secondes ; si le service
  dit combien de temps attendre (`Retry-After`), Ostal le respecte (10 minutes au plus, pour ne pas laisser périr une alerte). Un message neuf
  fait essayer tout de suite. Dès qu'un message passe, les autres suivent ;
- **chaque appareil a sa propre attente**, et les messages neufs passent avant les nouveaux essais : un
  service muet ne retarde les autres appareils que de l'essai en cours (15 secondes au plus). Seule
  exception, le premier message d'une panne : chaque appareil dont le service ne répond pas est essayé
  une fois, à son tour, et les suivants attendent jusqu'à 15 secondes pour chacun ;
- un message attend au plus **sa durée de vie** : 1 heure pour les règles et les détections (comptée
  depuis le dernier passage de l'événement), 24 heures pour une pile, 6 heures pour un appareil
  qui ne répond plus, 5 minutes pour une demande d'agent, 10 minutes pour un essai, 5 jours pour « Ouvrez Ostal… ». **32 messages** au plus par
  appareil : au-delà, sont abandonnés d'abord ceux dont un autre message en attente dit déjà
  l'événement, puis les moins urgents (piles, appareils qui ne répondent plus), puis les plus anciens ;
- parti avec plus d'une minute de retard, il **dit l'heure de l'événement** : « À 14:05 : … » (« Le 22/12
  à 14:05 : … » un autre jour), sauf si son texte la donne déjà ;
- un message **devenu faux** ne part pas : l'appareil répond de nouveau, la pile a été changée, la demande
  de l'agent a été traitée ou a expiré. Les choix de l'appareil sont relus avant chaque essai ;
- un appareil **coupé, retiré, d'une personne désactivée ou passé à une autre personne** pendant l'attente ne
  reçoit rien de ce qui l'attendait ;
- **toujours un seul message par événement et par caméra** : les passages qui suivent pendant la coupure
  s'ajoutent au message qui attend ; un passage plus grave le remplace. Une autre caméra a son propre
  message. Si une règle et la détection parlent du même passage, une seule part ; décocher « Règles » ou
  « Détections » pendant l'attente laisse partir l'autre ;
- la question **« Est-ce bien vous ? »** remplace une alerte plus ancienne du même événement qui
  attendait encore ; une alerte ne remplace jamais une question ;
- si la connexion est coupée juste après l'envoi, Ostal ne sait pas si le message est arrivé : il le
  renvoie. Les deux portent la même étiquette, pour que l'appareil n'en montre qu'un ;
- un refus définitif n'est pas réessayé : abonnement disparu (404, 410), autre refus (400, 403…). Un
  incident passager du Mac (disque plein, envoi impossible à lancer) est réessayé comme une coupure ;
- l'attente est **en mémoire seulement** : si le serveur s'arrête ou redémarre, ces messages sont perdus
  (l'arrêt n'attend pas). Une pile faible non reçue revient à la mesure suivante.

L'erreur du dernier essai s'affiche sur la ligne de l'appareil dans la fenêtre du serveur, jusqu'au
prochain envoi réussi.

## Renouvellement de l'abonnement

Le service de push renouvelle parfois un abonnement : le service worker se réabonne de lui-même,
et l'app web renvoie l'abonnement au serveur **à chaque démarrage** (sans rien demander). Le nom
d'un appareil abonné n'est donné qu'à la création : un renvoi ne l'écrase pas.

**Un abonnement est rattaché à la connexion qui l'a créé.** Il s'arrête tout de suite, et il est oublié dans
la minute, dans ces cas : déconnexion, « Retirer l'accès » à la connexion depuis un autre écran, nouveau mot
de passe, compte désactivé. Quand le même appareil se reconnecte, l'app renvoie son abonnement et il retrouve
son nom et ses choix.

**Une connexion qui expire n'arrête pas les notifications** (30 jours sans ouvrir l'app, ou 180 jours en
tout) : ce serait perdre les alertes sans le savoir. L'appareil n'est plus dans les connexions ouvertes, mais
il reste dans « Appareils abonnés », où on peut lui retirer l'accès, et il se rattache à la nouvelle connexion
quand la personne se reconnecte. Si l'app a été supprimée du téléphone, le service de push le dit et
l'abonnement est oublié.

## Ce qui sort du serveur

C'est le seul passage par un service extérieur, et il est réduit au minimum :

- le serveur envoie au **service de push de l'appareil** — pour un iPhone ou un iPad,
  `web.push.apple.com` (Apple) ; pour un navigateur de bureau, celui de Google, Mozilla ou Microsoft —
  et **à aucune autre adresse** (une adresse d'abonnement d'un autre domaine est refusée) ;
- **le message est chiffré de bout en bout** (AES-128-GCM, clé propre à chaque message, RFC 8291) :
  seul l'appareil abonné peut le lire, pas Apple ;
- Apple voit l'adresse d'abonnement, l'heure, la taille du message chiffré et un jeton signé par la
  clé du serveur (VAPID), dont le contact est l'adresse du projet sur GitHub (pas la vôtre) ;
- l'envoi passe par le `curl` du système (environnement vide, sans proxy, https seulement) ; le
  message en clair n'est jamais écrit dans le journal.

Pour que rien ne parte : **couper** « Notifications activées sur le serveur » (feuille Notifications
de l'app web, ou fenêtre du serveur, onglet Connexion). Les abonnements restent, rien n'est envoyé. Tant
qu'aucun appareil n'est abonné, rien ne part non plus. En mode démonstration, rien n'est jamais
envoyé.

## Révoquer un appareil

- Depuis l'appareil : **Notifications** → **Désactiver sur cet appareil**.
- Depuis n'importe quel appareil connecté : **Appareils abonnés** → **Révoquer** (un iPhone perdu,
  par exemple).
- Depuis la fenêtre du serveur (onglet Connexion, « Notifications sur l'iPhone et l'iPad ») : **Révoquer** sur la ligne de l'appareil.
- Supprimer l'app de l'écran d'accueil, ou retirer l'autorisation dans Réglages › Notifications :
  le service de push répond alors « abonnement inconnu » (404 ou 410) au prochain envoi, et le
  serveur l'oublie de lui-même.

Un accès retiré **ne revient pas tout seul** : l'app renvoie son abonnement à chaque ouverture, mais le
serveur refuse ce renvoi (403) tant que personne n'a touché **« Autoriser »** sur l'appareil, même après
une reconnexion. Il retrouve alors les choix qu'il avait.

## Fichiers

Dans `serveur/` (dossier 0700, fichiers 0600), **jamais exportés** dans une sauvegarde
`.ostal` (voir [Données](donnees.md)) :

- `push-vapid.json` : la clé privée VAPID du serveur, créée au premier lancement. Si elle disparaît
  ou devient illisible, une nouvelle est créée et **les abonnements sont oubliés** (ils étaient liés
  à l'ancienne) : rouvrez la feuille Notifications sur chaque appareil et touchez « Activer ».
  Après l'import d'une sauvegarde sur un autre Mac, il faut aussi réabonner les appareils.
- `push.json` : le réglage général, les abonnements (adresse, clés de l'appareil, nom, date,
  catégories, dernier envoi, connexion qui l'a créé) et les appareils déjà signalés pour leur pile. Il
  garde aussi les 64 derniers abonnements partis (personne, connexion, **empreinte** de l'adresse, nom,
  catégories, accès retiré ou non), pour reconnaître un appareil qui revient.

## Limites

- **iOS 16.4 ou plus, app sur l'écran d'accueil, adresse `.ts.net`** : sinon pas de notifications.
- Le Mac du serveur doit être allumé et joindre Internet (le service d'Apple) ; l'iPhone, lui, n'a
  pas besoin d'être sur le tailnet pour **recevoir** une notification, seulement pour ouvrir la
  fiche ensuite.
- **Appareils abonnés avant cette règle** (jusqu'à la 2.1.0) : rien ne dit de quelle connexion ils viennent.
  Ils reçoivent comme avant et se rattachent en ouvrant l'app. Cinq jours avant la fin d'un délai de 30 jours,
  ceux qui ne l'ont pas fait reçoivent une fois « Ouvrez Ostal pour continuer à recevoir les alertes. » ;
  sans réponse, ils s'arrêtent. Tant que ce message n'a pas pu partir (serveur éteint, réseau ou notifications
  coupés), rien ne s'arrête : il est retenté, et laisse cinq jours. Entre-temps, **couper une connexion** ou changer le mot de passe
  oublie aussi ceux de la personne : la confirmation les nomme, et ils reviennent en ouvrant l'app.
- 20 appareils abonnés au plus. Un message trop long est coupé (80 caractères de titre, 240 de corps).
- Une coupure d'Internet plus longue que la durée de vie d'un message, ou un redémarrage du serveur
  pendant la coupure, le fait perdre ([détails](#internet-coupé-ou-service-saturé)).
- **Une détection suspendue ne prévient pas** : si la caméra répond mais que le Mac est trop chaud ou trop
  chargé pour l'analyser, ou que le moteur de détection manque, aucune notification ne le dit (l'app et la
  fenêtre du serveur l'affichent).
- Les seuils (15 % de pile, 10 minutes d'absence) ne se règlent pas : pour d'autres valeurs, faites
  une règle (« Quand la pile passe sous… », « Quand l'appareil ne répond plus depuis N minutes ») avec
  « Notifier ».
- Le client de bureau (macOS) ne reçoit pas ces notifications : il affiche celles des règles quand il
  est ouvert, comme avant.

## Par personne

Chaque appareil abonné appartient à la personne qui l'a abonné : elle ne voit, ne règle, n'essaie et ne
révoque que les siens (`404` pour celui d'un autre), et il reçoit selon **ses** catégories. Les messages
de la maison (règles, détections, piles, pannes) partent vers les appareils de **toutes** les
personnes actives ; ceux d'une personne désactivée ne reçoivent plus rien (réactivée, elle se
reconnecte et ils reprennent). Un téléphone qui s'abonne
depuis un autre compte passe à la nouvelle personne (avec les choix par défaut ; ce qui attendait pour
l'ancienne est abandonné). Au démarrage, les
abonnements d'avant les comptes nominatifs sont rattachés au premier utilisateur (le champ `user_id`
s'ajoute dans `push.json`, rien d'autre ne change). La fenêtre du serveur voit tous les appareils. Le
réglage général « activé » reste commun à la maison.

## Routes

Sous le jeton de session (voir [Protocole](protocole.md#notifications-web-push)) : `GET` et `PUT
/api/push`, `POST /api/push/subscriptions`, `PUT` et `DELETE /api/push/subscriptions/{id}`,
`POST /api/push/subscriptions/{id}/test`.
