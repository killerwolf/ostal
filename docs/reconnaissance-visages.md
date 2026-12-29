# Reconnaissance des visages de la maison (spécification)

[← Retour au README](../README.md) · [Détection](detection.md) · [Présence](comptes-presence.md) · [Notifications](notifications.md) · [Automatismes](automatisations.md) · [Données](donnees.md)

**Statut : lots 1 (moteur), 2 (serveur), 3 (app web), 4 (app de bureau et Ostal Server), 5 (alertes et automatismes) et 6 (« Est-ce bien vous ? » et contacts sans compte) faits ; le moteur n'a pas encore vu de vrai visage en production.** Cible : version 2.2 (après la 2.1.0). Rédigée le
9/12/2026 à partir de la discussion avec Hamdi.

### Ce qui est fait (lot 2, branche `claude/visages-serveur`)

- Trait `FaceEngine` et **moteur factice** pour les essais (`crates/server/src/faces/`), et le
  **moteur réel** YuNet + SFace (`faces/real.rs`, `yunet.rs`, `geometry.rs`), écrit mais **jamais
  lancé sur les vrais modèles** (voir « Moteur réel » plus bas). Sans modèles, ou si un fichier est
  refusé, l'interrupteur allumé dit « moteur indisponible » (avec la raison quand un fichier est
  refusé) et rien ne tourne.
- Réglages (`serveur/visages/reglages.json`, éteinte par défaut, seuils 0,40 / 0,55), interrupteur
  **refusé à l'API** (`PUT /api/faces/settings` : 403 pour tous, il se règle sur le Mac).
- Analyse après la fin du passage, sur la **capture** du passage (une image ; « quelques images du
  passage » viendra avec le moteur réel), dans un fil à part ; comparaison cosinus, meilleure
  personne au-dessus du seuil, sinon inconnu ; qualité minimale 0,5.
- Signatures par compte (50 au plus, la plus redondante part, un doublon à 0,98 ou plus n'est pas
  gardé), groupes d'inconnus (rattachement au centre le plus proche au-dessus du seuil, 50 au plus,
  7 jours), vignettes, consentement par compte, « oublier mon visage ».
- Champ `faces` de l'événement (`[{person, score}]`, absent = vide) et événement `faces_changed`.
- Routes de la section « API » ci-dessous, toutes écrites ; essais de bout en bout avec visages
  factices ; la sauvegarde `.ostal` n'en contient rien (essai dans `backup.rs`).

### Lot 3 : les écrans de l'app web (`crates/server/web/faces.js`, `app.js`)

- **Réglages › Visages** (rangée cachée si le serveur n'a pas la reconnaissance) : l'état (éteinte,
  moteur indisponible, active) avec le rappel que l'interrupteur se règle sur le Mac ;
  « Les gens de la maison » (une carte par compte qui a donné son accord, ses photos ; toucher une
  photo : « Ce n'est pas Anna », confirmé) ; « À nommer » (groupes d'inconnus : 4 vignettes, photos,
  caméras, dernière vue ; « C'est… » avec le menu des comptes, ceux sans accord grisés « pas d'accord
  donné » ; « Fusionner avec… » ; « Ne pas me le proposer ») ; « Ignorés » replié, avec « Proposer de
  nouveau ». Mise à jour en direct par l'événement `faces_changed`.
- **Événements** : « Personne · Anna », « Personnes · Hamdi, Inconnu » ; sur la fiche, chaque visage a
  « Ce n'est pas Anna » et « C'est… » : **c'est là que le serveur apprend** (la signature d'où vient le
  visage change de fiche).
- **Compte** : « M'enregistrer pour la reconnaissance » avec le texte de consentement (ce qui est gardé,
  où, jamais envoyé), et « Oublier mon visage » avec confirmation.
- **Côté serveur, ajouté pour ces écrans** : `POST /api/events/{id}/faces/{rang}/assign {person|null}`
  (droit des événements des caméras) ; les signatures gardent le lien vers leur événement
  (`personnes/<compte>.bin` passe à `OSF2`, `OSF1` se relit) ; `GET /api/faces/groups` ajoute
  `cameras` par groupe et `without_consent` (comptes actifs sans accord) ; 12 vignettes par personne.
- Pas de « Ce n'est pas lui/elle » : la maison n'écrit aucun genre, le bouton porte le prénom.
- Vérifié à l'écran dans le serveur de test (`node crates/server/web-mock/serveur.mjs 8765`, scénarios
  `visages` et `visages-eteints`) à 375 px de large. Pas encore dans l'app de bureau (lot 4).
- Quand une correction réunit deux visages d'un même événement (même personne nommée deux fois), tous
  les liens signature-événement suivent la fusion : « Ce n'est pas lui » renvoie alors toutes les
  signatures de ce visage aux inconnus.

### Lot 4 : l'app de bureau et Ostal Server

- **App de bureau** (`crates/client` : `faces.rs` logique pure, `net/faces.rs` réseau, `ui/faces.rs` écrans),
  mêmes mots que l'app web (les essais reprennent les cas de `faces.test.mjs`) :
  - **page Visages**, dans la vue Caméras (bouton « Visages » du panneau Événements, à la place de la
    mosaïque) : état et rappel que l'interrupteur se règle sur le Mac, « Les gens de la maison »
    (vignettes ; toucher une photo : « Ce n'est pas X », confirmé sur place), « À nommer » (« C'est… » avec
    le menu des comptes, ceux sans accord grisés ; « Fusionner avec… » ; « Ne pas me le proposer »),
    « Ignorés » replié ;
  - **panneau Événements** : « Personne · Anna », « Personnes · Hamdi, Inconnu », et sous chaque événement
    « Ce n'est pas X » / « C'est… » ;
  - **Mes connexions** (le « compte » du client) : « M'enregistrer pour la reconnaissance » avec le texte de
    consentement, et « Oublier mon visage » confirmé ;
  - mise à jour par `faces_changed` (`Model::faces_epoch`). Aucun raccourci ni entrée de menu nouvelle.
- **Ostal Server** (`crates/server-app` : `faces.rs`, `faces_ui.rs`) : section « Reconnaissance des
  visages » de la page Caméras : l'interrupteur (éteint par défaut, avec ce que ça fait et que rien ne sort
  du Mac), le curseur « Plus prudent · Plus tolérant » (milieu : jour 0,40, nuit 0,55 ; prudent jusqu'à
  0,50 / 0,65 ; tolérant jusqu'à 0,34 / 0,49 : le seuil de jour reste sous le seuil publié de SFace (0,363)
  sans descendre sous le plus haut score mesuré entre deux personnes (0,28)), l'état du moteur (modèles
  présents ou absents, sans jamais attendre le chargement : `Faces::engine_state`), et « Tout effacer »
  confirmé ; éteindre propose d'effacer ce qui a été appris. Enregistré dès qu'on change.
- **Vérifié** : essais unitaires (phrases, tri, menu, seuils, état du moteur, dessin sans fenêtre des écrans
  du client). **Pas vérifié à l'écran** : le client parle en HTTPS à un serveur épinglé (le serveur de test
  `web-mock` est en HTTP) et Ostal Server ne se lance pas ici (port 8443, vraies données) : les deux écrans
  n'ont jamais été vus dessinés.

### Lot 5 : alertes, notifications et automatismes

- **Quand part quoi** : le message web push d'un passage part à la fin du passage ; la reconnaissance se
  fait juste après, dans un fil à part. Le message **attend donc ses résultats, 5 secondes au plus**
  (`Faces::is_awaiting`, `Push::detection_closed_with` / `detection_faces_ready`, comme il attend déjà la
  description) ; passé le délai, il part **sans nom**. Reconnaissance éteinte ou sans moteur : aucune
  attente, aucun changement. Les règles de détection partent à l'ouverture du passage : **seules** celles
  qui filtrent sur les visages ou emploient `{qui}` attendent la fin du passage (plafond existant, comme
  `{description}`).
- **Règle par défaut** : en Présent et Nuit, pas de notification dès qu'**au moins une personne de la
  maison** est reconnue (même accompagnée d'inconnus : voir « Lot 6 ter »), pour les appareils qui ont gardé la case « Ne pas me prévenir pour les gens de la maison » (par
  appareil abonné, `PushCategories.skip_house`, cochée par défaut, app web seulement : Réglages ›
  Notifications). En Absent et Vacances, la notification part toujours, avec le nom (« Personne · Anna ·
  Entrée »). Aucune personne de la maison reconnue (que des inconnus, aucun visage exploitable), délai dépassé :
  comme avant.
- **Automatismes** : filtre « de » du déclencheur de détection (`faces` : inconnu, maison, personne
  précise) et variable `{qui}`, réglés dans l'éditeur de règles de l'app de bureau.
- **Jamais envoyé à Anthropic** : seule l'image part pour la description ; un essai le vérifie avec un nom
  de compte reconnaissable.
- Pas de page Notifications dans l'app de bureau (elle n'en a pas) ; pas d'éditeur de règles dans l'app web.

### Lot 6 : « Est-ce bien vous ? » et contacts sans compte

**Décision d'Hamdi (12/12/2026) : la caméra ne change jamais la présence ni le mode.** L'option « une
caméra qui reconnaît quelqu'un compte comme sa présence » est **abandonnée**. La raison : avec le code
actuel, une présence déclarée « à la maison » fait passer **Absent ou Vacances à Présent tout de suite**
(`presence::auto_mode`, arrivée) ; une reconnaissance fausse, ou une photo de la personne montrée à une
caméra extérieure, arrêterait alors les caméras intérieures (Présent : « Arrêtée »), arrêterait les règles
« seulement en Absent ou Vacances » et, depuis le lot 5, ne préviendrait plus pour les gens reconnus. Une
présence déclarée par une caméra bloquerait aussi l'armement (`others_at_home` compte toute déclaration
« à la maison », quelle qu'en soit la source). **Aucun de ces chemins ne lit la reconnaissance** :
`follow_presence`, `apply_wifi_rule` et `others_at_home` n'ont pas bougé, et un essai vérifie que mode et
présence déclarée restent tels quels après une reconnaissance.

À la place, **une question posée à la personne** :

- **Quand** : en **Absent ou Vacances**, quand une personne **avec un compte** est reconnue par une
  caméra (toutes les caméras), ses **propres appareils abonnés aux passages** reçoivent « **Est-ce bien
  vous ? · Entrée** » **à la place** de l'alerte ordinaire du passage ; les autres abonnés gardent
  l'alerte ordinaire du lot 5 (avec le nom). Sans appareil abonné (ou sans la catégorie « Détections »),
  rien de plus : la personne ne reçoit pas de question et le délai ci-dessous ne démarre pas. Un contact sans
  compte n'en reçoit **jamais**. Le texte reste générique (écran verrouillé : ni le mode, ni ce que la
  réponse change) ; si le passage contient aussi un inconnu, il le dit : « Une personne inconnue était
  aussi là. »
- **Pas de rafale** : au plus **une question par personne toutes les 10 minutes** ; pendant ce délai, les
  passages suivants redonnent l'alerte ordinaire (`Push::take_question`, `QUESTION_GAP`).
- **L'écran** (app web, adresse `/app/#question=<id du passage>`, ouverte au toucher de la notification) :
  la capture, la phrase de la question, puis **« Passer la maison en Présent »** (`PUT /api/mode`) et
  **« Ce n'est pas moi »** (la correction existante, `POST /api/events/{id}/faces/{rang}/assign`) ;
  « Voir le passage » ouvre la fiche. **Question périmée** (maison déjà en Présent ou en Nuit, ou
  passage effacé) : l'écran le dit et ne propose plus de changer le mode. Les boutons d'action dans la
  notification ne marchent pas partout (iPhone) : l'écran de l'app est la voie principale.
- **« Éteindre cette caméra » n'existe pas** : aucune commande de session ne coupe une caméra (le réglage
  des caméras se fait dans Ostal Server, sur le Mac ; la pause de la détection est une protection de
  charge, pas un réglage). Le bouton est donc **laissé de côté**, sans commande inventée.
- **Sécurité** : la notification ne porte **que l'identifiant du passage**, aucun jeton, aucune action ;
  seul un appui, dans une session connectée, avec les droits que le serveur exige déjà (`ChangeMode` pour le
  mode, « Ce n'est pas moi » : ouvert à la personne nommée), agit ; sans réponse, rien ne se passe. Un compte sans le
  droit voit le refus du serveur sur l'écran.

**Contacts sans compte** (famille, aide à domicile, enfants) :

- Un administrateur (droit `ManageFaces`) ajoute un contact (nom de 40 caractères au plus,
  20 contacts au plus) en cochant **« La personne a donné son accord »** (obligatoire : sans la case,
  l'API refuse) ; pour un enfant, la case « C'est un enfant : un parent a donné son accord ». Le compte qui
  atteste et la date restent écrits avec le contact (`agreed_by`, `agreed_at`).
- Il est **reconnu comme un compte** (mêmes signatures, mêmes groupes, « C'est… » le propose, marqué
  « sans compte »), mais **ne peut ni se connecter ni recevoir quoi que ce soit** (jamais de question, jamais
  d'alerte à lui). Identifiant `c-` et 16 chiffres hexadécimaux : il ne se confond pas avec un compte.
- **Oubli complet** (« Oublier ce contact », `DELETE /api/faces/contacts/{id}`, confirmé) : signatures,
  vignettes, fichier, accord, fiche, et son nom disparaît des passages (ils repassent à « Personne »).
  Rien ne reste sur le disque (essai qui liste le dossier). « Tout effacer » (Ostal Server) emporte aussi
  les contacts. Un contact ne peut pas s'effacer lui-même : il n'a pas de compte, seuls les membres de la
  maison le font.
- Case **« Compter comme gens de la maison »** (cochée par défaut) : cochée, un passage où il est reconnu
  (même avec des inconnus) ne prévient pas en Présent ou Nuit, et le filtre « quelqu'un de la maison » le compte. Décochée (une aide à
  domicile qu'on veut voir signalée), le passage prévient comme celui d'un inconnu en Présent et Nuit, avec son
  nom. Elle est posée sur chaque visage au moment de la reconnaissance (`FaceMatch.outside`) : la
  changer ne vaut que pour les passages suivants. En Absent et Vacances, la notification part toujours.
- Fichier `serveur/visages/contacts.json` (0600, jamais dans la sauvegarde `.ostal`). Écrans : Réglages ›
  Visages de l'app web, et page Visages de l'app de bureau.

**Plus tard, rien à coder** : les **signatures « nuit » séparées** et le **seuil par caméra** attendent de
**vraies captures** (jour et infrarouge) passées dans `faces-essai` : aujourd'hui les seuils n'ont été mesurés
que sur 29 photos de téléphone de jour, et on ne sait pas encore si les signatures de nuit se comparent mal à
celles du jour. La comparaison actuelle mélange jour et nuit (`Sig.night` est déjà gardé, seul le seuil
change). À décider avec les mesures, pas avant.

### Lot 6 ter : « si je suis avec un invité, je suis avec un invité »

La règle de notification est simplifiée (voir « Choix » ci-dessous, dans le lot 6 bis) : en Présent et Nuit, une
personne de la maison reconnue suffit à faire taire l'alerte (`DetectionEventView::has_house_member`, qui
remplace `all_faces_known`). Rien d'autre ne change : `faces` compte toujours les inconnus et les personnes
en trop, les filtres des règles sont inchangés.

### Lot 6 bis : corrections de la relecture de la PR 32

- **Un visage inexploitable compte comme un inconnu.** Un visage trouvé mais trop flou, de profil ou trop
  petit (qualité sous 0,5) figure maintenant dans `faces` comme **inconnu**, **sans** signature, vignette ni
  groupe (il ne peut donc pas être nommé : « C'est… » sur lui répond « ce visage est inexploitable… »).
  Avant, il était ignoré, et un passage « Anna + un inconnu de profil » pouvait passer pour « tout
  le monde est reconnu » et couper l'alerte. De plus, le passage retient **le plus de personnes vues en
  même temps** (`Passage.max_people`) : s'il y en a plus que de visages trouvés sur l'image, les personnes
  en trop comptent comme inconnues (seulement si quelqu'un a été reconnu : sinon `faces` reste vide, et
  l'alerte part de toute façon). Le filtre **« quelqu'un de la maison » veut dire : au moins une personne
  vue, et toutes sont des gens de la maison** (aucun inconnu, aucun visage inexploitable, aucune
  personne de trop) ; pour « au moins une personne de la maison, même avec un inconnu », prenez
  « une personne précise ». Un passage dont le seul visage est inexploitable s'affiche « Personne ·
  Inconnu ».
- **Compte désactivé** : plus reconnu, ne compte plus comme la maison (il devient inconnu) ; ses signatures
  sont gardées, il est reconnu de nouveau à la réactivation. Il apparaît sous « Comptes désactivés »
  (Réglages › Visages, et page Visages de l'app de bureau), où un administrateur (droit `ManageFaces`)
  peut **oublier son visage** à sa place (`DELETE /api/faces/accounts/{id}`, refusé pour un compte actif :
  il s'oublie seul). Un compte **disparu** (il n'y a pas de suppression de compte aujourd'hui ; fichier de
  comptes restauré autrement) est effacé par la purge périodique.
- **Course oubli / analyse** : l'analyse (lente) n'a aucun verrou ; ce qu'elle écrit ne s'écrit que si
  aucun effacement (oubli, retrait d'accord, contact oublié, « Tout effacer ») n'a eu lieu entre-temps
  (numéro d'effacement de la bibliothèque) et si l'interrupteur est encore allumé. La comparaison, le
  rangement et la fiche de l'événement se font sous le même verrou : **ordre unique des verrous,
  bibliothèque puis événements**, comme l'oubli.
- **Règles déclenchées par un visage** (filtre « quelqu'un de la maison » ou « une personne précise ») :
  **ni changer le mode, ni appeler une adresse web, ni ouvrir ou déplacer un volet (seule la fermeture),
  ni piloter autre chose qu'une lumière** (une prise peut commander un garage). Permis : notifications,
  attente, lumières, fermer un volet. L'effet indirect compte : une lumière que ces règles allument ne
  peut pas déclencher, de proche en proche, une règle qui ouvre ou change le mode. Refusé par le serveur
  (`PUT /api/rules`, avec le nom de la règle et la raison), vérifié encore à l'exécution (garde-fou), et
  l'éditeur de règles de l'app de bureau grise ces actions et explique. Le filtre « inconnu » et les règles
  sans filtre ne changent pas. Une « lumière » est un appareil dont l'icône est « Lumière ».
- **Choix : « si je suis avec un invité, je suis avec un invité »** (Hamdi, 13/12/2026). En Présent et Nuit,
  **dès qu'au moins une personne de la maison est reconnue dans le passage, il n'y a pas d'alerte**, même si
  des inconnus, des visages illisibles ou des contacts à la case décochée l'accompagnent, ou arrivent après
  elle dans le même passage (une seule image est analysée par passage : on ne cherche plus à les compter pour
  alerter). `faces` continue pourtant de les compter (titre « Personnes · Anna, Inconnu », filtres des
  règles inchangés). Aucune personne de la maison reconnue : alerte, comme avant. **Absent et Vacances :
  inchangé** (l'alerte ou la question part toujours, et la question signale l'inconnu). La case par appareil
  « Ne pas me prévenir pour les gens de la maison » garde son rôle.
- **Moteur** : jamais chargé dans le fil d'écriture des événements. Il est préchargé au démarrage de la
  détection et à l'allumage (fil « visages-moteur ») ; tant qu'il n'est pas prêt, les alertes partent sans
  attendre.
- **Conservation** : aucune signature ni vignette d'inconnu au-delà de 7 jours, **par âge de chaque
  signature** (avant : par groupe, un groupe revu rafraîchissait tout). La purge tourne avec celle des
  événements, au démarrage puis toutes les heures, **même sans passage**.
- **Attentes jamais levées** : événement effacé pendant l'attente des visages : **l'alerte part quand même**
  (dans le doute on alerte), sans nom, avec la fiche telle qu'elle était à la fin du passage ; événement
  qui n'a pas pu être enregistré (disque plein) : l'alerte de fin de passage part quand même, sans nom
  ni capture.

### Ce qui reste

- **Essayer le moteur sur de vrais visages** et **choisir les seuils** avec `faces-essai` sur de
  vraies captures (lot 1) : la netteté et les seuils 0,40 / 0,55 ne sont pas étalonnés.
- Voir les deux écrans du lot 4 dessinés (captures sur le Mac).
- Signatures « nuit » séparées et seuil par caméra : seulement après de vraies captures (voir lot 6).
- Voir les écrans du lot 6 dans l'app de bureau (l'app web a été vue sur le serveur de test).

## Le but

Aujourd'hui, toute personne vue par une caméra en **Surveillance** fait un événement « Personne »,
et donc une alerte, même quand c'est Hamdi ou Anna qui rentre. Le but : **reconnaître les visages
des gens de la maison**, les rattacher à leur compte, et ne plus alerter pour eux.

- Le serveur apprend seul à **regrouper** les photos d'une même personne ; on lui dit qui c'est **une
  fois**, depuis l'app.
- Un événement dit **qui** : « Personne · Anna » au lieu de « Personne ».
- Un visage connu ne déclenche pas d'alerte (sauf exceptions plus bas) ; un inconnu, si.

## Ce que ça ne fait pas

- **La reconnaissance se fait sur le Mac** : aucun service en ligne ne reçoit de signature ni de vignette. Le nom reconnu apparaît dans les notifications de vos appareils. **Une seule exception, choisie par vous** : une règle dont le texte emploie `{qui}` dans une action « Appeler une adresse web » envoie les noms à l'adresse que vous avez écrite (et seulement pour une règle sans filtre « maison » ni « personne précise », qui n'ont pas le droit d'appeler une adresse, voir plus bas).
- **Pas d'identification d'inconnus** : un visage non nommé reste « Inconnu », jamais rapproché
  d'une base extérieure.
- **Pas une clé** : un visage reconnu n'ouvre rien, ne désarme rien et **ne coupe jamais une alerte
  en mode Absent ou Vacances** (une photo tenue devant la caméra pourrait tromper le modèle). Il ne
  change **ni le mode, ni la présence** : voir « Présence ».
- **Pas de suivi** : pas de « où était Anna à 15 h » ni de journal de passages par personne au-delà
  des événements, qui gardent leur rétention actuelle (7 jours).

## Principes

1. **Éteint par défaut.** Un interrupteur « Reconnaître les visages de la maison », **seulement sur
   le Mac** dans Ostal Server (comme la box : l'API refuse de l'allumer).
2. **Consentement de chacun.** Une personne n'est reconnue que si **son compte** l'a accepté (case
   « M'enregistrer pour la reconnaissance » dans Mon compte). Sans elle, ses visages restent
   « Inconnu » et ne peuvent pas lui être rattachés. Le visage est une donnée biométrique : Anna doit
   pouvoir dire non, et tout effacer seule.
3. **Effaçable.** « Oublier mon visage » efface tout de suite toutes les signatures et vignettes de
   la personne. Éteindre l'interrupteur propose d'effacer tout le dossier.
4. **Dans le doute, alerte.** Un visage trop petit, flou, de profil, ou un score sous le seuil, compte
   comme « Inconnu » : sans personne de la maison reconnue dans le passage, l'alerte part. Exception
   choisie : avec **au moins une** personne de la maison reconnue, les inconnus qui l'accompagnent ne
   déclenchent pas d'alerte en Présent et Nuit (voir « Lot 6 ter »).
5. **Aucune nouvelle crate.** On réutilise ONNX Runtime (CoreML), déjà embarqué pour la
   [détection](detection.md), avec deux petits modèles de plus.

## Comment ça marche

Pour chaque événement « Personne » (sur la capture, puis sur quelques images du passage) :

1. **Trouver le visage** dans la boîte de la personne : **YuNet** (détecteur de visages, 5 repères :
   yeux, nez, coins de la bouche).
2. **Vérifier la qualité** : visage d'au moins 64 px de haut, de face (écart des yeux / repères),
   net (variance du laplacien). Sinon : pas de visage exploitable, l'événement reste « Personne ».
3. **Redresser et recadrer** à 112 × 112 à partir des repères (alignement standard).
4. **Calculer la signature** : **SFace**, un vecteur de 128 nombres, normalisé.
5. **Comparer** aux signatures connues (similarité cosinus) : la meilleure personne au-dessus du
   seuil gagne ; sinon « Inconnu ».
6. **Ranger** la signature : chez la personne reconnue, ou dans un groupe d'inconnus.

Un passage peut donner plusieurs visages : on garde le meilleur score par personne ; l'événement
liste toutes les personnes vues (« Hamdi, Inconnu »).

### Modèles

| Rôle | Modèle | Taille | Licence | Source |
|---|---|---|---|---|
| Trouver le visage | YuNet (`face_detection_yunet_2023mar.onnx`) | ~230 Ko | MIT | OpenCV Zoo |
| Signature | SFace (`face_recognition_sface_2021dec.onnx`) | ~37 Mo | Apache-2.0 | OpenCV Zoo |

- **Pas d'InsightFace** (ArcFace, SCRFD, buffalo) : leurs poids pré-entraînés sont réservés à la
  recherche non commerciale.
- Comme YOLOX : téléchargés par `scripts/fetch-detection-assets.sh`, **empreintes SHA-256
  épinglées**, licences copiées dans l'app. **Le premier téléchargement demande l'accord d'Hamdi**
  (règle du dépôt).
- À vérifier au premier lot : que les deux modèles passent par CoreML (sinon processeur : SFace fait
  ~10 ms par visage sur un Mac récent, acceptable).

### Seuils

- Similarité cosinus SFace : **0,363** est le seuil publié pour « même personne » ; on part plus
  strict (**0,40**) et on règle sur nos propres images (lot 1). Mesure du 11/12/2026 (faces-essai,
  orientation EXIF corrigée) : 29 photos de téléphone, 2 personnes, de jour ; même personne :
  meilleure correspondance de 0,39 à 0,77, personnes différentes : 0,28 au plus. Le seuil de jour
  passe de 0,45 à 0,40, soit une marge de 0,12 au-dessus de la plus haute paire de personnes
  différentes ; **à revérifier sur de vraies captures de caméra et la nuit**.
- **Nuit (infrarouge, image grise)** : les signatures sont moins fiables. Seuil plus strict de nuit
  (**0,55** de départ) et, si besoin, des signatures « nuit » séparées par personne.
- Le seuil se règle dans Ostal Server (curseur « Plus prudent · Plus tolérant »), jamais à distance.

## Apprendre sans entraînement

Il n'y a pas d'entraînement au sens strict : on accumule des signatures.

1. **Regroupement automatique.** Les visages inconnus se regroupent entre eux (regroupement par
   proximité : un visage rejoint le groupe dont le centre est assez proche, sinon en ouvre un).
   L'app montre « Inconnu 1 · 14 photos », « Inconnu 2 · 3 photos », avec des vignettes.
2. **Nommer.** Sur un groupe : « C'est… » → choisir un **compte** de la maison (Hamdi, Anna). Seuls
   les comptes qui ont donné leur accord sont proposés. Tout le groupe passe à cette personne.
3. **Corriger.** Sur une vignette ou sur un événement : « Ce n'est pas Anna » (la signature sort de sa
   fiche et retourne aux inconnus), « C'est Hamdi » (elle entre dans la sienne).
4. **Fusionner / séparer** deux groupes d'inconnus.
5. **Ignorer** un groupe (« Ne pas me le proposer ») : affiches, télévision, photo au mur.
6. **Garder la fiche propre.** Au plus 50 signatures par personne (jour et nuit), les plus variées ;
   au-delà, la plus redondante est retirée. Les groupes d'inconnus suivent la rétention des événements
   (7 jours) ; un groupe nommé est gardé.

On peut aussi **inscrire** quelqu'un exprès : « Ajouter des photos » depuis l'app (3 à 5 photos de
face, prises sur place ou choisies dans les événements), utile pour démarrer sans attendre les passages.

## Ce que ça change

### Événements

- Un champ `faces` sur l'événement : `[{ "person": "<id de compte>" | null, "score": 0.62 }]`.
  `null` = inconnu. Pas de signature dans l'événement.
- Titre : « Personne · Anna », « Personnes · Hamdi, Inconnu », ou « Personne » sans visage exploitable.
- Le visage reconnu s'ajoute **après coup** (l'analyse se fait à la fin du passage, comme la
  description) : l'événement « en cours » reste « Personne ».

### Alertes et notifications

Nouvelle règle par défaut pour les **détections caméra** :

| Mode | Au moins une personne de la maison reconnue (même avec des inconnus) | Aucune personne de la maison reconnue (inconnus, pas de visage) |
|---|---|---|
| Présent, Nuit | **pas de notification** | notification, comme aujourd'hui |
| Absent, Vacances | **notification quand même**, avec le nom (« Personne · Anna ») | notification |

- Le choix « Ne pas me prévenir pour les gens de la maison » se règle **par personne** dans
  Notifications (coché par défaut en Présent et Nuit).
- Si une description est attendue, la notification part toujours avec elle ; le nom n'est jamais
  envoyé à l'API Anthropic (seule l'image part, comme aujourd'hui).

### Automatismes

- Le déclencheur « une caméra détecte une personne » gagne un filtre : **quelqu'un d'inconnu**,
  **quelqu'un de la maison**, ou **une personne précise** (Anna).
- Nouvelle variable `{qui}` : « Anna », « Inconnu ».

### Présence

**La caméra ne déclare jamais la présence de personne, et ne change jamais le mode** (décision du
12/12/2026, détails au lot 6). L'idée d'une option « une caméra qui reconnaît quelqu'un compte comme sa
présence » est abandonnée : une fausse reconnaissance, ou une photo montrée à la caméra, ferait passer la
maison d'Absent à Présent (caméras intérieures éteintes, alertes coupées). À la place, en Absent et Vacances,
la personne reconnue reçoit la question « Est-ce bien vous ? » et **décide elle-même**, dans l'app, de passer
la maison en Présent ou non.

## Interface

- **App web et bureau** : Réglages › **Visages** (groupes d'inconnus, personnes, « C'est… »,
  « Ce n'est pas… », fusionner, ignorer, effacer). Sur la fiche d'un événement : le nom sous la
  vignette et les boutons de correction.
- **Mon compte** : « M'enregistrer pour la reconnaissance » et « Oublier mon visage ».
- **Ostal Server (Mac)** : l'interrupteur général, le seuil, l'état du moteur (« visages : prêt,
  CoreML »), « Tout effacer ».
- Droit : nommer et corriger demandent le droit **caméras** ; chacun peut toujours effacer **son**
  visage.
- **Contacts sans compte** : dans « Les gens de la maison », une carte par contact (marquée « sans compte »,
  accord attesté, case « Compter comme gens de la maison », « Oublier ce contact ») et « Ajouter un contact
  sans compte » (nom, « La personne a donné son accord », enfant, case).
- **Question « Est-ce bien vous ? »** : écran de l'app web ouvert par la notification (lot 6).

## Moteur réel (lot 1)

- **Où mettre les modèles** : dans le dossier des modèles (celui de l'application, sinon
  `<données>/models/`, comme `detector.onnx`), sous ces noms, depuis l'OpenCV Zoo :

  | Fichier | Modèle | Licence | Taille | SHA-256 (épinglé dans `faces/real.rs`) |
  |---|---|---|---|---|
  | `face-detector.onnx` | `face_detection_yunet_2023mar.onnx` | MIT | 232 589 o | `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4` |
  | `face-recognizer.onnx` | `face_recognition_sface_2021dec.onnx` | Apache-2.0 | 38 696 353 o | `0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79` |

  Un fichier dont l'empreinte diffère, qui n'est pas à l'utilisateur ou que d'autres peuvent
  modifier, est **refusé** avec un message clair. Les deux sont **embarqués dans
  l'application** (`bundle-server-app.sh --with-detection`, empreintes dans `detection-assets.sha256`). ONNX Runtime est celui de la
  détection (`libonnxruntime.dylib`, `ORT_DYLIB_PATH`).
- **Ce que lit chaque modèle** (relu dans les fichiers, pas deviné) : YuNet, entrée `input`
  `[1, 3, 640, 640]` en BGR 0 à 255, douze sorties `cls`, `obj`, `bbox`, `kps` aux pas 8, 16, 32
  (sigmoïdes dans le modèle) ; image mise à l'échelle dans le carré (coin haut gauche), score
  `√(cls·obj)` ≥ 0,6, doublons supprimés à 0,3, 5 visages au plus. SFace, entrée `data`
  `[1, 3, 112, 112]` en RGB 0 à 255 (soustraction et division dans le modèle), sortie `fc1`
  `[1, 128]`, normalisée.
- **Alignement** : similitude de Umeyama des 5 repères vers le gabarit 112 × 112 d'`alignCrop`
  d'OpenCV, rééchantillonnage bilinéaire.
- **Qualité** (0 à 1, le plus faible de cinq critères, chacun à 0,5 à sa limite ; le serveur
  retient à partir de 0,5) : hauteur du cadre (64 px), score de YuNet, nez centré entre les yeux
  (décalage de 0,3 fois l'écart des yeux), inclinaison (35°), netteté (variance du laplacien de
  l'imagette, 20). **La netteté est une valeur de départ non étalonnée.** Vérifié sur les vrais modèles sans visage : zéro visage sur image unie, dégradé et bruit ; signature de 128 nombres de norme 1 et déterministe ; CoreML et processeur donnent le même cosinus (1,00000). **Invérifiable sans vrai visage** : le bon ordre des repères, l'alignement, les conventions BGR / RGB, la qualité et les seuils. « Nuit » : imagette
  quasi grise.
- **CoreML** d'abord (cache dans `models/coreml-cache`), sinon processeur. **Décodage JPEG** :
  `zune-jpeg`, déjà dans le `Cargo.lock` (le client s'en sert).
- **Banc d'essai `faces-essai`** : `ORT_DYLIB_PATH=<libonnxruntime.dylib> cargo run --offline
  --release -p ostal-server --example faces-essai -- <dossier d'images JPEG> <dossier des
  modèles>`. Pour chaque image : visages, taille, score, netteté, jour ou nuit, qualité, retenu ou
  écarté ; puis la matrice de similarité et l'histogramme des scores (jour et nuit) avec les
  seuils 0,40 et 0,55 repérés. N'écrit que sur la sortie (processeur seul, aucun cache), ne lit
  que les deux dossiers donnés.
- **Essai manuel** (`#[ignore]`, deux essais dont CoreML contre processeur) : `MH_FACE_MODELS=<dossier des deux modèles> ORT_DYLIB_PATH=~/Library/Caches/ostal-dev-models/ort/libonnxruntime.dylib
  cargo test --offline -p ostal-server faces::real -- --ignored --nocapture --test-threads=1` : charge les vrais
  modèles, vérifie qu'une image synthétique sans visage n'en donne aucun et qu'une imagette donne
  128 nombres de norme 1. Aucune photo de personne dans le dépôt.

## Données

| Fichier | Contenu |
|---|---|
| `serveur/visages/reglages.json` | interrupteur et seuils ; 0600 (l'ancienne « option présence » est abandonnée) |
| `serveur/visages/personnes/<compte>.bin` | signatures de la personne (128 nombres chacune, jour / nuit), 0600 |
| `serveur/visages/vignettes/<id>.jpg` | une petite vignette (112 × 112) par signature gardée, pour l'app ; 0600 |
| `serveur/visages/inconnus.json` | groupes d'inconnus (centres, ids des signatures, événements d'origine) ; suit la rétention des événements |
| `serveur/visages/consentements.json` | les comptes qui ont accepté d'être reconnus ; 0600 |
| `serveur/visages/contacts.json` | les contacts sans compte : nom, compte qui atteste l'accord, date, enfant, case « gens de la maison » ; 0600 ; effacé avec le dernier contact |

- Comme le reste de `serveur/` : **propre à ce Mac, jamais dans la sauvegarde `.ostal`**, jamais
  dans les journaux (ni signature, ni score par personne au-delà du niveau debug).
- À ajouter à [Données et confidentialité](donnees.md) et au tableau « ce qui sort du serveur » du
  README (réponse : rien).

## API (écrite dans le lot 2)

Droits : lire (statut, groupes, vignettes) est ouvert à toute personne connectée, comme les captures
d'événement ; nommer, réunir, ignorer et corriger demandent le droit
`ManageFaces`, réservé aux [administrateurs](comptes-droits.md), sauf « Ce n'est pas moi » sur un passage à son nom ; l'accord et « oublier mon visage »
ne concernent que son propre compte et sont toujours permis. Détails dans `crates/server/src/net/faces.rs`.
`POST /api/faces/groups/{id}/assign {person}` : `person` obligatoire (compte actif qui a accepté).
`POST /api/faces/{signature}/assign {person|null}` : `null` renvoie la signature aux inconnus ; corriger
une signature **ne change pas** l'événement quand elle vient de la fiche d'une personne (seuls les
groupes d'inconnus gardent le lien vers l'événement d'origine). `POST /api/me/faces/consent {consent}` :
retirer l'accord efface aussi le visage.

Contacts sans compte (lot 6) : `POST /api/faces/contacts {display_name, agreed, child, counts_as_house}`
(`agreed` doit être vrai ; le compte de la session atteste) · `PUT /api/faces/contacts/{id}
{display_name?, counts_as_house?}` · `DELETE /api/faces/contacts/{id}` (oubli complet), tous trois avec le
droit `ManageFaces`. `GET /api/faces/groups` rend aussi `contacts` (et les contacts dans `consenting` et
`people`, avec `contact: true`) ; `POST …/assign` accepte l'identifiant d'un contact ; `GET
/api/faces/status` rend `me` (le compte qui interroge). Le champ `outside` de `faces[]` (absent = faux) dit
qu'un contact reconnu ne compte pas parmi les gens de la maison.

Esquisse d'origine :

- `GET /api/faces/status` : moteur, interrupteur (lecture seule).
- `GET /api/faces/groups` · `POST /api/faces/groups/{id}/assign {person}` ·
  `POST /api/faces/groups/{a}/merge {b}` · `POST /api/faces/groups/{id}/ignore`.
- `POST /api/faces/{signature}/assign {person|null}` (corriger une vignette).
- `GET /api/faces/thumb/{id}` (vignette, même contrôle d'accès que les captures d'événement).
- `POST /api/me/faces/consent {bool}` · `DELETE /api/me/faces` (oublier mon visage).
- Événement `faces_changed` sur le WebSocket, pour mettre à jour les écrans ouverts.

## Charge machine

Seulement sur les événements « Personne », après le passage : 1 à 5 images, YuNet (~2 ms) puis
SFace par visage (~10 ms en processeur). Négligeable devant la détection continue. Rien ne tourne
quand l'interrupteur est éteint.

## Lots

1. **Banc d'essai, sans interface** : outil `faces-essai` (comme `gazpar-essai`) qui passe les
   captures des 7 derniers jours dans YuNet + SFace et sort des groupes et une matrice de
   similarité. Sert à choisir les seuils jour / nuit sur nos vraies caméras. Accord d'Hamdi pour
   télécharger les modèles.
2. **Serveur** : interrupteur, analyse après passage, groupes, fichiers, API, consentement, effacer.
3. **App web** : Réglages › Visages, Mon compte, nom sur les événements.
4. **App de bureau** : même écran, mêmes mots (test de parité avec l'app web).
5. **Alertes et automatismes** : règle par défaut des notifications, filtre du déclencheur,
   `{qui}`.
6. **« Est-ce bien vous ? » et contacts sans compte** (fait) ; la présence par la caméra est abandonnée.
7. **(Plus tard, après de vraies captures)** signatures « nuit » séparées, seuil par caméra.

## Questions ouvertes

- Faut-il **garder les vignettes**, ou seulement les signatures (plus discret, mais impossible de
  revoir ce qui a été appris) ? Proposition : les garder, effaçables.
- ~~**Invités réguliers** (famille, ménage) sans compte~~ : **décidé** (lot 6) : un contact sans compte, avec
  « La personne a donné son accord » attesté par un compte de la maison.
- ~~**Enfants**~~ : **décidé** : l'accord est celui d'un parent (case dédiée, notée sur le contact).
- Le seuil se règle-t-il **par caméra** (une caméra loin de la porte voit des visages plus petits) ? **Plus
  tard**, après de vraies captures de chaque caméra (`faces-essai`) : rien à coder avant.

## Essais

- Faux visages générés (aucune photo réelle dans le dépôt) : même personne / personnes différentes,
  jour / infrarouge simulé, visage trop petit, flou, de profil.
- Un visage reconnu en Absent **notifie quand même** ; en Présent, ne notifie pas.
- « Oublier mon visage » : plus aucun fichier de la personne, et ses anciens événements repassent à
  « Personne ».
- Sauvegarde `.ostal` : ne contient rien de `serveur/visages/`.
- Interrupteur éteint : aucun modèle chargé, aucun fichier écrit.
