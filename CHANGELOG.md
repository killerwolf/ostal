# Journal des modifications

Les changements notables de chaque version sont décrits ici.

Le format suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) et le projet
respecte le [versionnage sémantique](https://semver.org/lang/fr/).

Les téléchargements de chaque version sont sur la
[page des versions](https://github.com/killerwolf/ostal/releases).

## [Unreleased]

> **À faire une fois.** Si la maison a plusieurs comptes, ouvrez Ostal Server › Comptes et choisissez qui est administrateur. Jusque-là, tout le monde le reste, comme avant.

### Sécurité

- **Deux rôles pour les comptes : administrateur et membre** ([doc](docs/comptes-droits.md)). Un membre commande la maison, change le mode et voit tout, sauf les visages des autres ; seul un administrateur peut exporter ou importer une sauvegarde, ajouter ou retirer un appareil, changer les automatismes et le plan, effacer un historique ou un événement, gérer les visages et avoir des agents d'IA. Le serveur le vérifie à chaque demande.
- **Un compte ajouté est membre**, sauf si vous cochez « Administrateur ». Il reste toujours au moins un administrateur.
- **L'adresse des webhooks est cachée aux membres** : elle porte souvent une clé.

### Corrections

- **Un volet ou une lampe qu'une règle n'a pas pu commander est bien réessayé, même si vous demandez la même chose entre-temps** ([doc](docs/automatisations.md)) : avant, votre ordre annulait le second essai de la règle, même quand il échouait lui aussi, et le volet restait ouvert. Demander le contraire l'annule toujours. Si le service Somfy reste en panne, le second essai peut encore échouer.
- **Un blocage rare du serveur est évité** quand il cherche le nom d'un contact.
- **App web : changer de compte sur le même appareil ne laisse plus rien du compte précédent.** Une réponse arrivée en retard est ignorée, et les automatismes sont oubliés à la déconnexion.

## [2.2.0] - 2026-12-24

Une version de fiabilité : elle corrige un audit complet d'Ostal 2.1.0. Rien à refaire dans vos réglages ; vos appareils restent appairés.

> **À faire une fois.** Ouvrez Ostal sur chaque iPhone, iPad ou ordinateur qui reçoit les alertes. Ceux qui ne l'ont pas fait sont prévenus une fois, puis ne reçoivent plus rien au bout de 30 jours.

### Sécurité

- **Changer un mot de passe coupe tout ce que le compte avait ouvert** : raccourcis, widget, agents d'IA et notifications, en plus des connexions. Il faut ensuite les réinstaller ou les reconnecter.
- **Couper un appareil arrête aussi ses notifications**, et révoque les agents d'IA créés depuis lui. Un accès aux notifications retiré ne revient plus tout seul.
- **Le widget ne reçoit plus que les appareils et le mode**, sans aucun événement de caméra.
- **Journal d'activité** : effacer un événement ou un historique, et changer le plan, y sont notés.
- **Webhooks** : leur adresse n'apparaît plus dans la liste des processus du Mac.
- **Publication** : la construction n'a plus le droit d'écrire sur le dépôt, et chaque DMG est accompagné de son empreinte `.sha256`.

### Alertes ([doc](docs/notifications.md))

- **Une alerte n'est plus perdue si Internet manque un moment** : elle attend, puis part avec l'heure de l'événement, ou pas du tout si elle n'est plus vraie. Une pile faible que personne n'a reçue est annoncée de nouveau.
- **Une caméra en Surveillance qui ne répond plus depuis 10 minutes vous prévient.** Quand plusieurs appareils tombent ensemble, un seul message les regroupe.

### Automatismes ([doc](docs/automatisations.md))

- **Une lampe s'éteint X minutes après le dernier passage**, et non après le premier.
- **Un redémarrage du serveur ne fait plus oublier où en sont les règles** ([#43](https://github.com/killerwolf/ostal/issues/43)) : une attente en cours reprend. Un horaire manqué de peu est rattrapé, une seule fois par jour ([#41](https://github.com/killerwolf/ostal/issues/41)).
- **« Pendant X minutes » ne part plus sur une vieille mesure** ([#42](https://github.com/killerwolf/ostal/issues/42)).
- **Un ordre raté est réessayé une fois, puis signalé.** L'ordre d'une personne annule toujours ce second essai.
- **Une règle impossible est refusée.** Disque plein : le plan et les règles d'avant restent, et l'app le montre ([#45](https://github.com/killerwolf/ostal/issues/45)).
- **Le journal d'une règle nomme le volet Somfy**, au lieu d'un numéro ([#46](https://github.com/killerwolf/ostal/issues/46)).
- **Une app trop ancienne ne peut plus effacer sans le dire** le filtre « qui » d'une règle.
- **Un nom d'appareil avec un espace** ne fait plus échouer un webhook ([#44](https://github.com/killerwolf/ostal/issues/44)).

### Volets Somfy, Bbox, électricité et ponts Matter

- **Volets Somfy : une courte coupure Internet ne bloque plus tous les volets** jusqu'à 15 minutes ; l'attente est de 30 secondes à une minute. Un volet refusé ne bloque plus les autres, un ordre resté trop longtemps en attente ne part plus en retard, et une réponse passagère n'est plus prise pour un mot de passe refusé.
- **Bbox** : quand la box limite les essais, Ostal attend 40 minutes et réessaie seul. Si elle n'ouvre pas de session trois fois de suite, il s'arrête et l'accueil demande de vérifier le mot de passe. La relier, même avec le même mot de passe, relance les relevés.
- **Électricité** : une réponse illisible n'arrête plus la reprise de l'historique.
- **Ponts Matter** : un appareil ajouté au pont après l'appairage apparaît à la prochaine connexion ou au redémarrage du serveur, et un appareil muet ne bloque plus les autres. L'historique d'un appareil disparu est mis de côté au lieu d'être effacé.

### App web

- **L'état montré est le vrai** : un ordre non exécuté ou sans réponse est signalé et n'est jamais renvoyé tout seul. Un appareil en panne reste « Ne répond plus » jusqu'à son vrai retour, et une liaison figée est détectée.
- **Page Automatismes**, en lecture seule : ce que fait chaque règle, sa dernière exécution, et ce qui l'empêche de partir.
- **Appareil ou caméra en panne** : depuis quand et pourquoi. « Vérifier maintenant » relance un appareil sans attendre.
- **Demandes d'un agent d'IA** dans toutes les vues ; un double toucher n'autorise plus la demande suivante.
- **Chaque mode dit ce qu'il fait** avant d'être choisi. Le niveau et l'heure d'un événement ne sont plus coupés.
- **L'app s'ouvre même si le réseau ne répond pas**, et ne mélange plus deux versions. À la première ouverture après cette mise à jour, l'ancienne version peut s'afficher un instant, puis l'app se recharge.

### App de bureau

- **Les demandes d'un agent d'IA se valident sur place**, sous les onglets ; Entrée n'y autorise jamais rien.
- **Échap et Entrée marchent dans les fenêtres** ; Entrée ne valide jamais une action qui efface.
- **Première connexion plus claire**, vignettes nommées pour VoiceOver, et un appareil en panne n'est plus montré normal pendant les nouveaux essais.

### Ostal Server

- **⌘Q demande confirmation** avant d'arrêter la maison.
- **S'il ne démarre pas, il dit pourquoi** et quoi faire, et réessaie seul quand son port est pris.

### Modifié

- **Les mêmes mots partout** : « ne répond plus » (et non « injoignable »), « automatisme », caméra « arrêtée ». La [charte](docs/design-system.md) et la documentation suivent.
- **À vérifier si vous avez un webhook** : dans une règle, `{valeur}` vaut maintenant « ne répond plus » au lieu de « injoignable », et `{source}` donne « automatisme « … » ».
- **Construction** : Rust 1.95 au minimum ; les tests de l'app web tournent aussi dans la CI.

### Limites connues

- Un ordre Matter sans réponse peut encore arriver jusqu'à 45 secondes plus tard.
- Un appareil enlevé d'un pont ne disparaît d'Ostal qu'en oubliant le pont.
- Les automatismes ne se mettent pas en pause depuis l'app web.

## [2.1.0] - 2026-12-18

- **Automatisations : un volet Somfy n'est plus noté « réussi » si l'ordre échoue** ([#40](https://github.com/killerwolf/ostal/issues/40) ; [doc](docs/automatisations.md)) : « fermer les volets à 21 h 30 » avec Internet coupé ou Somfy en panne était noté réussi (« demandé »), sans nouvel essai, et le volet restait ouvert. La règle attend maintenant la vraie réponse de Somfy (une minute au plus). Somfy ne répond pas : un seul nouvel essai, environ une minute plus tard, si la règle est toujours voulue ; puis échec dans le journal de la règle et notification « Volet non commandé ». Mot de passe refusé : jamais réessayé.

- **Automatisations : une règle désactivée pendant son attente s'arrête** ([#39](https://github.com/killerwolf/ostal/issues/39) ; [doc](docs/automatisations.md)) : « porte ouverte, attendre 30 min, fermer les volets » fermait les volets même si l'on avait désactivé ou supprimé la règle, ou changé de mode, pendant l'attente (jusqu'à une heure). Après chaque « Attendre », la règle est maintenant relue : désactivée, supprimée, modifiée, ou la maison sortie des modes de sa condition « mode », et la suite n'est pas faite ; le journal de la règle dit « arrêtée » et pourquoi. Les autres conditions ne sont pas revues (les actions de la règle les changent souvent), ni le mode d'une règle qui le change elle-même.

- **Présence : la maison ne reste plus en Présent quand tout le monde est parti** ([#37](https://github.com/killerwolf/ostal/issues/37) ; [doc](docs/comptes-presence.md)) : un départ n'arme la maison qu'au moment où il est compté. La dernière personne disait « Je pars » pendant que la box ne répondait pas, ou partait en mode Nuit puis une automatisation remettait Présent le matin : la maison restait en Présent, vide, et les caméras ne surveillaient pas. Avec l'interrupteur du mode automatique allumé, Ostal revoit maintenant à chaque tour du relevé (toutes les 2 minutes environ, avec ou sans box) si plus personne n'est à la maison alors qu'elle est en Présent, et la passe en Absent (journal : « maison vide »). Jamais tant que la box, quand elle sert de source, ne répond pas. Un Présent **choisi** (app, Ostal Server, raccourci de mode, widget, agent) est respecté jusqu'au départ suivant.

- **Présence : plusieurs téléphones (ou adresses) par personne** ([#36](https://github.com/killerwolf/ostal/issues/36) ; [doc](docs/comptes-presence.md), [problèmes connus](docs/problemes-connus.md)) : un iPhone a une adresse Wi-Fi privée différente sur chaque réseau de la box (« Bbox » et « Bbox-Plus »), souvent avec un autre nom. Ostal ne gardait qu'un appareil par personne : quand le téléphone passait sur l'autre réseau, il ne le voyait plus et mettait la maison en Absent alors que la personne était là. Chacun peut maintenant avoir **jusqu'à 3 appareils** : il est à la maison dès que l'un est vu, et un départ ne compte que si **aucun** ne l'est pendant tout le délai. Dans **Ostal Server**, « Attribuer… » sur un appareil libre l'**ajoute** à ceux de la personne ; « Modifier… » sur une personne en retire un ou en ajoute un. API : `PUT /api/wifi/phone` accepte `"add": true`, `GET /api/wifi/phones` rend `also`. `telephones.json` passe en version 2 (une ligne par appareil) ; l'ancien fichier se lit tel quel, sans rien refaire. Ostal n'associe jamais seul un appareil inconnu (ce pourrait être celui d'un invité). **À faire une fois** : associer le téléphone sur chacun des deux réseaux.

- **Présence : le téléphone est suivi par son adresse MAC** (demande d'Hamdi ; [doc](docs/comptes-presence.md)) : quand la box changeait le nom d'un téléphone (« host-003 »), Ostal ne le reconnaissait plus et laissait la maison en Absent. Il retient maintenant l'adresse MAC du téléphone choisi et le suit par elle ; le nom sert encore tant que l'adresse n'est pas connue. Sur l'iPhone, « Adresse Wi-Fi privée » doit être sur **Fixe**. L'adresse n'est ni affichée, ni journalisée, ni exportée. Nouvelle page [Problèmes connus et contournements](docs/problemes-connus.md).

- **Notifications : un seul message par événement et par caméra** (demande d'Hamdi ; [doc](docs/notifications.md)) : chaque reprise de mouvement ouvrait un nouveau passage, donc un nouveau message, doublé par la règle « Notifier » de la caméra. Chaque appareil n'est maintenant prévenu qu'une fois tant que les passages s'enchaînent devant une même caméra, détection et règles réunies ; un nouveau message part après 10 minutes de calme. Une **autre caméra** prévient toujours tout de suite, et la même caméra prévient encore si le niveau de menace monte, si le mode de la maison change, si une personne apparaît après un animal ou un véhicule, ou un visage inconnu après des gens reconnus. Tous les passages restent enregistrés.

- **Appareils Matter : retour automatique après une coupure réseau** : après une coupure, un appareil peut changer d'adresse ; Ostal Server gardait l'ancienne en mémoire (jusqu'à 75 min) et la réessayait sans interroger le réseau, jusqu'à son redémarrage. Quand aucune adresse connue ne répond, il oublie maintenant ces adresses, relance sa recherche d'appareils (au plus une fois par minute) et essaie la nouvelle adresse ; dès qu'un appareil revient, les autres réessaient aussitôt au lieu d'attendre jusqu'à 2 min. Vérifié avec un réseau simulé, pas encore par une vraie coupure.

- **Reconnaissance des visages : modèles livrés avec Ostal Server** ([doc](docs/reconnaissance-visages.md)) : YuNet (MIT) et SFace (Apache-2.0) sont dans l'application, vérifiés par empreinte SHA-256 ; plus rien à déposer à la main. La fonction reste **éteinte par défaut**. Dans Ostal Server, la section n'a plus de cadres dans le cadre, et son texte dit exactement ce qui sort du Mac : le nom reconnu, dans vos notifications et dans une règle qui emploie `{qui}`.

- **Le numéro de RC est affiché partout** (demande d'Hamdi) : le serveur annonce sa version complète (« 2.1.0-rc.10 », et non plus « 2.1.0 »), donc **À propos** et l'infobulle de l'app de bureau la montrent pour le serveur relié ; **Ostal Server** l'écrit sous le titre de la page **Ce Mac** ; l'**app web** l'écrit au bas de **Réglages** (service worker en `v35`). Une version stable s'affiche sans suffixe.

- **Ostal Server : « Créer un agent » dans Réglages › Agents IA** (décision d'Hamdi ; plus aucun écran ne permettait de créer un agent depuis la refonte iPhone de l'app web, qui renvoyait vers l'app de bureau, où il n'a jamais existé) : bouton **« Créer un agent »** en tête de la page, formulaire en feuille (compte concerné parmi les comptes actifs, présélectionné s'il n'y en a qu'un ; nom ; durée 7, 30, 90 par défaut, 180 jours ou 1 an ; droits : lecture toujours, occupation, commandes avec les appareils permis à cocher (20 au plus, « jamais » exclus, « sensible » marqués), mode qui suppose occupation). **Une seule validation** : nouveau module `ostal_server::agent_create`, appelé par la fenêtre **et** par la route `POST /api/agents` (mêmes limites, mêmes refus ; le compte ne donne que les droits qu'il a). Le **jeton s'affiche une seule fois**, avec « Copier le jeton » et trois « Copier » pour le branchement (Trousseau et variable, Claude Code, Cursor : aucune ligne ne contient le jeton) ; fermée, la feuille l'oublie (confirmation si rien n'a été copié) ; il n'est ni au journal, ni dans un fichier (l'empreinte seule), ni dans un message d'erreur (`Debug` masqué). L'adresse proposée vient de ce que l'app sait déjà (accès à distance Tailscale s'il est actif, sinon l'adresse du serveur, sinon un exemple à remplacer), sans ouvrir de connexion. Interrupteur éteint : dit au moment de créer, avec « Activer l'accès des agents… » (même confirmation que l'interrupteur). Page vide : dit quoi faire. Journal : `agent_created` au nom d'Ostal Server, avec le compte, sans jeton. Nouvelle feuille `--open creer-agent`. **Textes corrigés** : l'app web (« Agents IA et journal : dans Ostal Server, sur le Mac. Plan : à dessiner dans l'app de bureau. », l'ancienne phrase attribuait à tort le journal à l'app de bureau et le plan), `docs/agents-ia.md`, `docs/web-app.md`, `docs/comptes-audit.md`, `docs/protocole.md`. **Retiré** : le code mort de « Mes agents » dans `agents.js` et ses essais (les « Demandes à valider » et la route serveur restent) ; service worker en `v34`. Écran non vu (aucune fenêtre lancée) ; le formulaire est seulement dessiné sans fenêtre par un essai.

- **App de bureau : barre du haut sur une ligne** : la liaison avec le serveur n'est plus qu'une pastille verte, sans adresse ni version ; l'adresse, la version du serveur et « à distance » sont dans l'infobulle, et un clic propose « Copier l'adresse du serveur » ou « Changer de serveur… ». Liaison perdue : la pastille passe en orange avec le mot « injoignable ». La présence tient sur une ligne (« Personne n'est à la maison ») ; qui n'est pas là et la box muette passent dans l'infobulle (la ligne passe en orange avec ⚠ si la box ne répond pas).
- **App de bureau : barre de menus resserrée** : plus de menu Édition, où macOS ajoutait de lui-même Remplir, Démarrer Dictée, Emoji et symboles et Outils d'écriture ; ⌘Z, ⌘X, ⌘C, ⌘V et ⌘A marchent toujours, dans les champs comme dans le sélecteur de fichier. Nouveau menu **Mode** (Présent, Absent, Nuit, Vacances, le mode en cours coché), et dans Fichier **Ajouter un appareil… (⌘N)** et **Copier l'adresse du serveur** ; « Se déconnecter » devient « Changer de serveur… ». Fenêtre ne garde que Réduire et Zoom (plus les huit commandes de disposition en anglais ajoutées par macOS). Les onglets gardent ⌘1 à ⌘4 et ⌥⌘A.
- **App de bureau : fenêtre À propos** : la version complète (pré-version comprise, par exemple 2.1.0-rc.10) et le commit compilé, la version du serveur relié, « Conçu et développé par Hamdi LAADHARI », « © Hamdi LAADHARI · Licence MIT » et un lien vers [h4md1.fr/ostal](https://h4md1.fr/ostal/).
- **App de bureau, Caméras : marges** : le panneau Événements ne colle plus au trait qui le sépare des caméras (le titre et « Détection » n'étaient plus coupés) ; la mosaïque laisse le même écart de l'autre côté, et « Lire le clip » / « Ouvrir dans QuickTime » passent à la ligne au lieu de déborder.

- **Reconnaissance des visages : « si je suis avec un invité, je suis avec un invité »** (décision d'Hamdi) : en Présent et Nuit, **dès qu'au moins une personne de la maison est reconnue** dans le passage (compte actif, ou contact à la case « Compter comme gens de la maison » cochée), il n'y a **pas d'alerte**, même si des inconnus, des visages illisibles ou des contacts à la case décochée l'accompagnent. Aucune personne de la maison reconnue : alerte comme avant. Absent et Vacances : inchangé (l'alerte ou la question part toujours, et la question signale l'inconnu) ; la case par appareil « Ne pas me prévenir pour les gens de la maison » garde son rôle. `faces` compte toujours les inconnus (titre « Personnes · Anna, Inconnu »), les filtres des règles ne changent pas. `all_faces_known` devient `has_house_member`. La « limite restante » (un inconnu arrivé après une personne reconnue) devient un choix documenté. Textes de l'app web, de l'app de bureau et de la note des contacts mis à jour.

- **Reconnaissance des visages : corrections de la relecture de la PR 32** ([doc](docs/reconnaissance-visages.md)) : **(1)** un visage trouvé mais **inexploitable** (flou, profil, trop petit) compte maintenant comme un **inconnu** dans `faces` (sans signature, vignette ni groupe, « C'est… » dit clairement qu'il ne peut pas être nommé), et le passage retient le **plus de personnes vues en même temps** : s'il y en a plus que de visages sur l'image, les autres comptent comme inconnues. Un inconnu flou ne coupe donc plus l'alerte « tout le monde est reconnu » ; « quelqu'un de la maison » = au moins une personne et toutes de la maison. **(2)** un **compte désactivé** n'est plus reconnu ni compté comme la maison (il redevient reconnu à la réactivation) ; « Comptes désactivés » dans Réglages › Visages (web et bureau) permet d'**oublier son visage** (`DELETE /api/faces/accounts/{id}`, droit des commandes, refusé pour un compte actif) ; un compte disparu est effacé par la purge. **(3)** **course oubli / analyse** : après un oubli, un retrait d'accord, un contact oublié, « Tout effacer » ou l'interrupteur éteint pendant l'analyse, rien n'est réécrit (numéro d'effacement + comparaison, rangement et fiche sous un même verrou, ordre des verrous unique). **(4)** une règle déclenchée par un visage (« maison » ou « personne précise ») **ne peut ni changer le mode, ni appeler une adresse, ni ouvrir ou déplacer un volet, ni piloter autre chose qu'une lumière** (effet indirect par une lumière compris) : refus du serveur avec le nom de la règle, garde-fou à l'exécution, actions grisées dans l'éditeur de bureau. **(5)** le moteur ne se charge plus dans le fil d'écriture des événements : préchargé au démarrage et à l'allumage, les alertes partent sans attendre tant qu'il n'est pas prêt. **(6)** aucune signature ni vignette d'inconnu au-delà de 7 jours, **par âge de chaque signature**, purge périodique même sans passage. **(7)** un événement effacé pendant l'attente des visages n'arrête plus l'alerte (elle part sans nom) ; un événement non enregistré (disque plein) alerte quand même. Doc : `{qui}` dans un webhook envoie les noms à l'adresse choisie. Service worker en `v33`. Complément : le nombre de personnes vues en même temps est comparé aux personnes **distinctes** de `faces` (deux visages de l'image pris pour la même personne n'en cachent plus un inconnu) ; limite restante documentée (une seule image analysée par passage).

- **Reconnaissance des visages, lot 6 : « Est-ce bien vous ? » et contacts sans compte** ([doc](docs/reconnaissance-visages.md)) : **décision d'Hamdi : la caméra ne change jamais la présence ni le mode** (l'option « présence par la caméra » est abandonnée : une photo montrée à une caméra aurait fait passer Absent à Présent, éteint les caméras intérieures et coupé les alertes ; `follow_presence`, `apply_wifi_rule` et `others_at_home` ne la lisent pas, un essai le vérifie). **À la place, une question** : en **Absent ou Vacances**, une personne **avec un compte** reconnue par une caméra reçoit sur ses appareils « **Est-ce bien vous ? · Entrée** » **à la place** de l'alerte du passage ; les autres abonnés gardent l'alerte ordinaire (avec le nom) ; sans appareil abonné, rien de plus ; un inconnu dans le passage est dit dans le texte ; **au plus une question par personne toutes les 10 minutes**, ensuite l'alerte ordinaire. Le toucher ouvre dans l'app web un petit écran (`#question=<passage>` : capture, « Passer la maison en Présent », « Ce n'est pas moi », « Voir le passage ») ; question périmée (maison déjà en Présent ou Nuit, passage effacé) : l'écran le dit et ne propose plus de changer le mode. **Aucun jeton dans la notification, rien ne change sans un appui** dans une session connectée avec les droits habituels (`ChangeMode`, `ControlDevices`). Pas de bouton « Éteindre cette caméra » : aucune commande de session n'existe pour cela. **Contacts sans compte** (famille, aide à domicile, enfants) : ajoutés par un membre de la maison avec la case obligatoire **« La personne a donné son accord »** (celle d'un parent pour un enfant ; le compte qui atteste est gardé), reconnus comme un compte (« C'est… » les propose, marqués « sans compte »), jamais de question ni d'alerte à eux, **oubli complet** (signatures, vignettes, fichier, accord, nom des passages), case **« Compter comme gens de la maison »** cochée par défaut (décochée : le passage prévient en Présent et Nuit, et « quelqu'un de la maison » ne les compte pas ; champ `outside` de `faces[]`). Routes `POST /api/faces/contacts`, `PUT` et `DELETE /api/faces/contacts/{id}` (droit `ControlDevices`) ; `GET /api/faces/groups` rend `contacts` ; `GET /api/faces/status` rend `me`. Fichier `serveur/visages/contacts.json` (0600, jamais dans la sauvegarde). Écrans : app web (Réglages › Visages, service worker en `v32`) et app de bureau. Signatures « nuit » séparées et seuil par caméra : **plus tard**, après de vraies captures.

- **Reconnaissance des visages, lot 5 : alertes, notifications et automatisations** ([doc](docs/reconnaissance-visages.md)) : **notifications** : en Présent et Nuit, un passage dont **toutes** les personnes sont reconnues ne prévient plus les appareils qui ont gardé la case **« Ne pas me prévenir pour les gens de la maison »** (par appareil, cochée par défaut, Réglages › Notifications de l'app web, champ `skip_house` de `PushCategories`) ; un inconnu ou aucun visage exploitable : comme avant ; en Absent et Vacances : toujours, avec le nom (« Personne · Anna · Entrée »). **Quand** : la reconnaissance se fait après la fin du passage, le message **l'attend 5 secondes au plus** (puis part sans nom) ; **reconnaissance éteinte ou sans moteur : aucun retard**. **Automatisations** : le déclencheur « une caméra détecte… » gagne le filtre « de » (n'importe qui, quelqu'un d'inconnu, quelqu'un de la maison, une personne précise ; éditeur de règles de l'app de bureau) et la variable `{qui}` (« Anna », « Hamdi, Inconnu », « Inconnu ») ; seules les règles qui filtrent sur les visages ou emploient `{qui}` attendent la fin du passage (comme `{description}`), les autres partent toujours à l'ouverture. **Le nom n'est jamais envoyé à l'API d'Anthropic** (un essai le vérifie). Côté serveur : `Faces::will_analyse` / `is_awaiting`, commandes `Command::DetectionFaces` et `awaiting_faces`, `Hub::detection_faces_ready`.

- **Reconnaissance des visages, lot 4 : l'app de bureau et Ostal Server** ([doc](docs/reconnaissance-visages.md)) : **app de bureau** : page **Visages** dans la vue Caméras (bouton « Visages » du panneau Événements : état, « Les gens de la maison » avec « Ce n'est pas X », « À nommer » avec « C'est… », « Fusionner avec… » et « Ne pas me le proposer », « Ignorés »), noms sur les événements (« Personne · Anna ») avec « Ce n'est pas X » / « C'est… », et dans **Mes connexions** l'accord et « Oublier mon visage » ; mêmes mots que l'app web, mise à jour par `faces_changed`. **Ostal Server** : section « Reconnaissance des visages » (page Caméras) : interrupteur éteint par défaut, curseur « Plus prudent · Plus tolérant » (milieu 0,40 / 0,55 ; bornes 0,50 / 0,65 et 0,34 / 0,49), état du moteur (modèles présents ou non, sans bloquer la fenêtre) et « Tout effacer » confirmé. Côté serveur : `Faces::engine_state` (sans attente) et `load_engine` ; éteindre l'interrupteur lâche les modèles. **Pas encore vu à l'écran** (client en HTTPS épinglé, Ostal Server non lancé).

- **Reconnaissance des visages : la fusion de deux visages d'un événement garde tous les liens** : quand une correction nommait un visage déjà présent dans l'événement, les deux entrées n'en faisaient qu'une mais le lien de la signature déplacée visait un rang supprimé (une correction suivante n'en déplaçait qu'une, ou répondait « introuvable »). Les liens signature-événement passent maintenant au visage restant (les rangs suivants reculent d'un) et « Ce n'est pas lui » déplace toutes les signatures de ce visage. Formats et API inchangés ; essai qui reproduisait le défaut.

- **Reconnaissance des visages, lot 3 : les écrans de l'app web** ([doc](docs/reconnaissance-visages.md)) : **Réglages › Visages** (état et rappel que l'interrupteur se règle sur le Mac ; « Les gens de la maison » avec leurs photos et « Ce n'est pas Anna » ; « À nommer » : groupes d'inconnus avec « C'est… », « Fusionner avec… » et « Ne pas me le proposer », ignorés repliés ; mise à jour en direct par `faces_changed`), **Événements** (« Personne · Anna », « Personnes · Hamdi, Inconnu », et sur la fiche « Ce n'est pas Anna » et « C'est… » : chaque correction fait apprendre le serveur) et **Compte** (« M'enregistrer pour la reconnaissance » avec le texte de consentement, « Oublier mon visage » confirmé). Nouveau module `faces.js` (logique pure, 8 essais node) ; service worker en `v31`. **Serveur, pour ces écrans** : `POST /api/events/{id}/faces/{rang}/assign` (droit des événements des caméras), liens signature-événement gardés dans `personnes/<compte>.bin` (format `OSF2`, `OSF1` relu), `cameras` par groupe et `without_consent` dans `GET /api/faces/groups`. Le serveur de test (`web-mock`) gagne les scénarios `visages` et `visages-eteints` ; vérifié à l'écran à 375 px.

- **Reconnaissance des visages : orientation EXIF et seuil de jour à 0,40** ([doc](docs/reconnaissance-visages.md)) : un essai de `faces-essai` sur 29 photos de téléphone (2 personnes, de jour) a montré que le moteur ignorait l'orientation EXIF : les photos enregistrées couchées arrivaient tournées et seules 13 sur 29 avaient un visage. Le décodage (`faces::real::decode_jpeg`, commun au moteur et à `faces-essai`) lit maintenant la balise Orientation (0x0112, segment APP1, `II` et `MM`, EXIF absent ou abîmé = 1, petit lecteur sans crate) et applique les 8 orientations. Redressées : 29 sur 29, deux groupes nets (même personne : meilleure correspondance de 0,39 à 0,77 ; personnes différentes : 0,28 au plus). **Le seuil de jour par défaut passe de 0,45 à 0,40** (marge de 0,12 au-dessus de la plus haute paire de personnes différentes ; la nuit reste à 0,55) ; à revérifier sur de vraies captures de caméra et la nuit.

- **Reconnaissance des visages : moteur réel YuNet + SFace et banc d'essai `faces-essai`** ([doc](docs/reconnaissance-visages.md)) : `faces/real.rs` charge `face-detector.onnx` et `face-recognizer.onnx` (OpenCV Zoo, MIT et Apache-2.0) sur l'ONNX Runtime de la détection (CoreML d'abord, sinon processeur), après avoir vérifié leur **SHA-256 épinglé** (un fichier différent est refusé avec un message clair) ; absents : « moteur indisponible ». Entrées et sorties relues dans les modèles eux-mêmes ; décodage de YuNet (boîtes, 5 repères, score, suppression des doublons), alignement par similitude de Umeyama vers le gabarit 112 × 112 d'OpenCV, signature de 128 nombres normalisée, qualité (taille ≥ 64 px, score, de face, netteté). Décodage JPEG par `zune-jpeg`, déjà dans le `Cargo.lock`. Nouvel outil **`faces-essai`** (`cargo run --example faces-essai -- <images> <modèles>`) : visages, qualité, matrice de similarité et histogramme des scores pour choisir les seuils 0,45 / 0,55 sur de vraies captures ; il n'écrit rien. La partie pure est essayée sur des sorties fabriquées (aucune photo) ; un essai `#[ignore]` (`MH_FACE_MODELS`) charge les vrais modèles. **Lancé sur les vrais modèles avec ONNX Runtime 1.23.2** (x86_64) : chargement, formes, zéro visage sur image unie, dégradé et bruit, signature de 128 nombres de norme 1, déterminisme, CoreML et processeur identiques (cosinus 1,00000) ; **jamais sur un vrai visage** (alignement, ordre des repères, qualité, seuils à étalonner avec `faces-essai`).

- **Reconnaissance des visages, lot 2 (serveur, sans interface ni modèles)** ([doc](docs/reconnaissance-visages.md)) : éteinte par défaut, et l'interrupteur ne se règle que sur le Mac (`PUT /api/faces/settings` est refusé à tous, comme la box). **Aucun moteur réel pour l'instant** : YuNet et SFace attendent l'accord d'Hamdi pour être téléchargés ; allumée sans moteur, la reconnaissance dit « moteur indisponible » et rien ne tourne. Le trait `FaceEngine` (trouver les visages d'une capture et calculer une signature de 128 nombres normalisée, avec un indicateur de qualité) a une implémentation factice déterministe pour les essais et un `TODO` pour le moteur réel. **Module `faces/`** : après la fin d'un passage « Personne », un fil à part (file de 8) compare chaque visage net aux signatures des personnes (similarité cosinus, seuils de 0,45 le jour et 0,55 la nuit, la meilleure personne au-dessus du seuil, sinon « inconnu ») ; un inconnu rejoint le groupe dont le centre est assez proche, sinon en ouvre un (7 jours, comme les événements) ; au plus **50 signatures par personne** (la plus redondante part) ; un visage de qualité insuffisante ne compte pas (dans le doute, alerte). **Consentement par compte** (`POST /api/me/faces/consent`) : sans lui, on ne peut pas nommer quelqu'un ; le retirer efface aussi son visage. **« Oublier mon visage »** (`DELETE /api/me/faces`, toujours permis) efface signatures, vignettes et fichier, et retire la personne de ses anciens événements (ils repassent à « Personne »). **Champ `faces`** sur l'événement de détection (`[{person, score}]`, absent = vide, jamais de signature) et événement WebSocket `faces_changed`. **Routes** : `GET /api/faces/status`, `GET /api/faces/groups`, nommer, réunir et ignorer un groupe, corriger une vignette, `GET /api/faces/thumb/{id}` ; nommer et corriger demandent le droit des événements des caméras. **Fichiers** dans `serveur/visages/` (dossiers 0700, fichiers 0600), **jamais dans la sauvegarde `.ostal`** (un essai le vérifie), jamais de signature ni de score dans les journaux. Essais avec des visages factices seulement, aucune photo. Reste : moteur réel, écrans (lots 3 et 4), notifications, règles et `{qui}` (lot 5).

- **Gaz (GRDF) : la connexion marche à nouveau** ([doc](docs/energie.md)) : **cause trouvée par un essai réel le 9/12** avec le nouvel outil `gazpar-essai` : le `stateToken` de GRDF fait près de 4 500 caractères et Ostal refusait tout jeton de plus de 4 096 ; la limite passe à 32 Kio. Le même essai a fait tout le parcours (connexion, compteur, 29 jours de relevés). Au passage, la lecture du jeton a été assouplie : le serveur écrivait « étape « stateToken » : stateToken illisible ; HTTP 200 ; hôte connexion.grdf.fr ; type text/html », donc la page de connexion d'Okta portait bien le mot, mais sans valeur lisible pour Ostal. Ostal était plus strict que pygazpar (toujours sur ce parcours en novembre 2026, version 1.4.0) : il s'arrêtait à la première occurrence vide ou illisible, n'acceptait que lettres, chiffres et `-._~`, et que les échappements `\x` et `\u`. Il prend maintenant, comme pygazpar, la première valeur lisible (une `null` ou vide plus haut est sautée), accepte `+ / =`, les `\/` et les `\` doublés, une clé et une valeur entre guillemets échappés (`\"`, `\x22`, `\u0022`, `&quot;`), simples ou sans guillemets, puis en dernier recours un `?stateToken=…` d'une adresse ou un `stateHandle` de la page. Le cookie `ln` (l'identifiant) n'est posé qu'après la page de connexion, comme pygazpar. **Diagnostic plus précis** : le motif dit pourquoi le jeton manque (absent, valeur à caractère inattendu, vide, `null`, mot sans « : ») et la ligne ajoute `page : stateToken ×N (formes), stateHandle ×N, repères [interactionHandle, introspect, oktaData…]`, en mots fixes, jamais une valeur ni sa longueur ; des essais le vérifient avec de faux secrets dans la page. **Outil `gazpar-essai`** (`cargo run --example gazpar-essai`) : rejoue la vraie connexion avec des identifiants lus dans un fichier hors du dépôt, une tentative par lancement, et n'affiche que la forme des réponses (secrets masqués).

- **App de bureau : même structure et mêmes mots que l'app web** (décisions d'Hamdi du 8/12, planches `D-App-Maison-liste`, `D-App-Maison-plan`, `D-Bureau-Maison`, `App-Barre-menus`). **Onglets Maison · Températures · Caméras** : « Appareils » devient « Maison », l'onglet Plan disparaît ; Maison a un segment **Liste · Plan**. La **Liste** montre toute la maison en **cartes par pièce** (rayon `radius.group`, 12) en grille de 3 colonnes au plus : bande d'en-tête (nom, étage en petit quand la liste n'est pas groupée, lectures des capteurs, température moyenne collée à droite, qui ouvre Températures) et une rangée par appareil (interrupteur d'une lumière, flèche d'un volet ; une prise s'allume toujours depuis sa fiche). Le **Plan** est sans cadre (marge d'ajustement de 26 px), ses pastilles sont rondes de 36 pt, et il garde son propre segment d'étages (à partir de deux étages ; il ouvre le dernier étage choisi, sinon le premier non vide). Nouveau menu **Présentation** : Maison ⌘1, Maison › Plan ⌘2 (bascule Liste · Plan depuis Maison), Températures ⌘3, Caméras ⌘4, et **Automatisations ⌥⌘A**, qui n'ont plus d'onglet permanent (le leur apparaît quand elles sont ouvertes ; `--rules` marche toujours). Fenêtre : 1280 × 800 par défaut, **600 × 520 au minimum** ; au-dessus de 800 px de large la fiche est un panneau de 360 px, en dessous **une feuille** au haut arrondi (`radius.sheet`, 20). `crates/theme` lit les rayons `group` et `sheet`.
- **App de bureau, Maison : menu Affichage** (comme l'app web) : **Grouper par étage** (éteint par défaut ; titres « Rez-de-chaussée · 3 pièces », puis « Autres »), **Trier** : Ordre du plan · Mon ordre · Nom (A → Z), **Modifier mon ordre…** (poignées à glisser, ou ↑ ↓ au clavier ; en groupé, dans chaque étage, sans changer la place des pièces des autres étages ; « Rétablir l'ordre du plan ») et « Ces réglages restent sur cet appareil. ». Les réglages (Liste ou Plan, groupé, tri, Mon ordre, dernier étage du plan) sont gardés dans `affichage.json`, à côté du fichier de connexion (une déconnexion ne les efface pas ; rien ne part au serveur). Logique en fonctions pures (`ostal_client::affichage`), avec un **test de parité** (`crates/client/tests/affichage_parite.rs`) qui lit la même fixture que les tests node (`crates/server/web/fixtures/maison-groupes.json`) et vérifie les mêmes résultats. Le tri par nom ignore accents et majuscules et lit les nombres, sans ICU : la ponctuation peut se ranger autrement que dans le navigateur.
- **App web : tablette et bureau** (décisions d'Hamdi du 8/12, planches `D-Tablette-Maison` et `D-Bureau-Maison`) : seuils 768 et 1200 px écrits en dur dans `app.css` (commentés) et une constante `BREAKPOINTS` dans `app.js`. Le téléphone ne change pas. **Tablette** : barre d'outils en une ligne (le segment d'étages du Plan y est rangé), menu Affichage ancré de 340 px, cartes en 2 colonnes. **Bureau** : onglets soulignés en haut avec le mode et « ⋯ », titre de 26 px, une carte par pièce en grille (3 colonnes au plus) avec la note d'étage à côté du nom, et la **fiche d'un appareil en panneau latéral de 360 px**, non modal, le contenu et le Plan se resserrant à côté. Températures et Caméras passent de 1000 à 1200 px. Service worker en `v29`. Captures vérifiées `Tablette-une-ligne`, `Tablette-menu-ancre`, `Bureau-panneau`.
- **App web, Maison : menu Affichage** (décisions d'Hamdi du 8/12, planches `D-Affichage` et `D-Maison-groupee`) : un bouton « Affichage » dans la barre de la Liste ouvre une feuille avec **« Grouper par étage »** (éteint par défaut), **« Trier les pièces »** (Ordre du plan · Mon ordre · Nom (A → Z)), **« Modifier mon ordre… »** et « Ces réglages restent sur cet appareil. ». Groupée, la Liste a un titre par étage (« Rez-de-chaussée · 3 pièces ») et « Autres » à la fin pour Sans pièce et les ponts. Mon ordre reprend le mode à poignées : groupé, une pièce se déplace dans son étage seulement, sans bouger les autres étages dans `ostal.rooms` ; une pièce nouvelle va à la fin de son étage ; annonce « Salon, position 2 sur 3, Rez-de-chaussée ». Choisir Nom n'efface pas Mon ordre. Le lien de fin de liste est retiré. Logique pure dans `affichage.js`, essayée sur la fixture `crates/server/web/fixtures/maison-groupes.json` ; service worker en `v28`. Captures vérifiées `Affichage-menu`, `Maison-groupee-verif`, `Tri-nom-garde-mon-ordre`, `Modifier-par-etage`.
- **App web, Maison : Liste · Plan** (décisions d'Hamdi du 8/12, planches `D-*`) : **l'onglet Plan est retiré**, il reste trois onglets (Maison, Températures, Caméras). Maison a sous son titre un segment **Liste · Plan** ; la Liste montre toujours toute la maison, le Plan garde tout son comportement (sans cadre, pastilles, gestes) et son propre segment d'étages, un étage à la fois. Le choix est gardé sur l'appareil dans une seule clé `ostal.vue` (vue, regroupement, tri, dernier étage vu ; nouveau module `affichage.js`) ; `ostal.rooms` ne change pas. Une ancienne adresse `#plan` ouvre Maison › Plan. `design/tokens.json` gagne les rayons `radius.group` (12) et `radius.sheet` (20), repris par l'app web sans changer son rendu ; service worker en `v27`. Captures vérifiées `Maison-Plan`, `Maison-Plan-etage-garde`, `Maison-Plan-ancienne-adresse`.
- **Consommation : un graphique combiné électricité, gaz, maison vide et température dehors** (demande d'Hamdi, 8/12 ; [doc](docs/energie.md)) : la feuille Consommation montre sur un seul graphique, par jour (30 jours) ou par mois (12 mois), les kWh d'électricité et de gaz (chacun sa bande et son axe quand les deux sont affichés), en fond la **part du temps où la maison était vide** (mode Absent ou Vacances, opacité proportionnelle) et en tirets la **température extérieure moyenne** (axe en °C à droite), pour voir la corrélation. Légende à cases pour masquer ou afficher chaque série ; toucher le graphique lit le jour (kWh d'électricité, kWh de gaz, % vide, °C) ; une valeur inconnue s'écrit « — », jamais 0. Le zoom à la demi-heure de l'électricité reste (jour touché s'il a sa courbe, sinon la veille). Le choix du fluide disparaît : les chiffres des deux fluides sont listés sous le graphique. **Serveur** : nouvelle route en lecture `GET /api/mode/history?since=AAAA-MM-JJ` (pour toute personne connectée, comme `/api/energy`) : le mode de la maison jour par jour, tiré du journal d'audit, `{since, oldest, mode, intervals: [[début, fin, mode]], daily: [[date, part vide ou null]]}` ; **6 mois au plus** (la conservation du journal), inconnu (`null`) avant le premier changement connu, jamais qui l'a changé ni qui est là. **Extension Météo : historique quotidien** (`meteo-jours.json`, 0600, 3 ans) : à chaque relevé, les jours entiers de la série horaire donnent moyenne, minimum et maximum ; et, extension activée seulement, l'**archive d'Open-Meteo** (`archive-api.open-meteo.com`, mêmes coordonnées arrondies, `timezone=auto`) reprend une fois les 3 dernières années par tranches de 6 mois (une derrière chaque relevé réussi), puis au plus une tranche par jour pour les jours manquants, sans jamais remplacer un jour connu ; éteindre l'extension ou changer de lieu l'efface. Servi dans `GET /api/energy` (champ additif `outside: {enabled, daily: [[date, moyenne, min, max]]}`), la phrase « ce qui sort » de l'extension le dit. Essais sur une réponse d'archive reconstituée d'après le format documenté, jamais sur le réseau ; données de démonstration (`web-mock`, scénarios `energie` et `gaz`) : une semaine de vacances, le gaz qui suit le froid. Service worker : cache `ostal-shell-v27`.
- **Électricité (Linky) : la plage reçue au journal** : Ostal Server affichait « la veille n'est pas encore disponible » après un relevé reçu à 16 h 52. Le code a été relu sans trouver de décalage d'un jour : `dateFin` est exclue chez Conso API (sa doc), `d` est le jour mesuré (fichiers d'essai de bokub/linky), la première tranche finit bien à aujourd'hui (exclu) et la veille est comparée à la date locale du Mac (un essai le vérifie). Chaque relevé quotidien reçu écrit maintenant une ligne `linky : quotidien demandé du … au … (exclu)` avec la première et la dernière date reçues, le nombre de jours mesurés et si la veille est présente, reçue sans mesure ou absente ; des dates seulement, ni PRM ni jeton.
- **Gaz (GRDF) : diagnostic des réponses inattendues** : au premier vrai essai, le journal disait seulement « réponse inattendue de GRDF », sans dire laquelle des vingt causes possibles. Chaque réponse inattendue écrit maintenant une ligne `gazpar : diagnostic` avec l'étape (page d'accueil et redirection Okta, `stateToken`, `identify`, `challenge/answer`, `success.href` et redirections, cookie de session, liste des PCE, relevés), un motif fixe, le code HTTP, l'hôte, le type de la réponse, les noms des clés JSON de premier niveau et les codes d'Okta (`remediation`, `messages`). Jamais de corps, d'adresse complète, de cookie, de jeton, d'identifiant, de mot de passe ni de PCE (clés masquées), ce que des essais vérifient avec de faux secrets ; le parcours de connexion entier est essayé sur des réponses inventées, sans réseau. Le `stateToken` est cherché comme pygazpar (la première occurrence qui a une valeur, `\u002D` compris) et une redirection `Location: ?…` garde le chemin. Rien ne change dans l'app.
- **App web : les arrondis reviennent** (demande d'Hamdi après essai de la charte v2 sur iPhone) : les rayons d'avant la charte v2 reviennent sur la pastille de mode, les interrupteurs (piste ronde, curseur rond), les cases (7 pt), le segment (rail de 12 pt, case choisie de 9 pt, désormais en retrait de 16 px), les boutons de volet (8 pt), le haut des feuilles (20 pt) et leur poignée, le dialogue de confirmation (14 pt), les pastilles de capteur, les vignettes d'événement, les numéros d'étape, les boutons et les marqueurs des courbes (ronds). Ce qui était une carte en v1 le redevient (choix d'Hamdi sur capture) : **sections de pièce de Maison** décollées des bords de 16 px et arrondies à 12 (le bloc de température suit le coin), listes de Réglages, d'Événements et du choix du téléphone, ligne d'alerte, boutons principal et secondaire, champs, vignettes de caméra, liste de Températures, boutons et rangées de fin des feuilles, toast et bandeaux, avec 8 px entre deux cartes. La barre d'onglets, l'en-tête, les graphiques et le plan restent bord à bord ; le reste de la charte v2 reste (densité, ordre des pièces, courbe extérieure, énergie). `design/tokens.json` n'est pas touché (`--web-radius` reprend `--radius-card`) ; service worker en `v26`. Serveur de test : scénario `etages` (plan en vrais mètres sur deux étages).
- **App web, Plan : plus rien ne se chevauche ni ne sort de l'écran** (sur iPhone, les pastilles carrées de 48 pt se recouvraient, étaient coupées au bord gauche et cachaient « Chambre 1 » ; « Rez-de-chaussée » était coupé) : pastilles **rondes de 36 pt** (cible invisible de 48), qui **s'écartent** à l'ajustement quand elles se toucheraient (au plus 54 px, un objet décoratif d'abord, effacé s'il gêne encore) et reviennent à leur place en zoomant ; plan **sans cadre** (ni boîte autour ni boîte dans la boîte) avec une marge d'ajustement de 26 px ; noms de pièce dans le coin le moins encombré, dont les pastilles s'écartent ; noms d'appareil ramenés dans l'écran ; segment d'étages en retrait de 16 px, texte entier. Une variante « une seule boîte arrondie » reste dans l'historique (commit précédent). Captures vérifiées `Plan-ajuste`, `Plan-etages` et `Plan-etage-haut` (`ecrans-verif.mjs`).
- **Correctifs de l'audit (suite)** : les **jetons des personnes** sont comparés en entier, sans sortie anticipée qui trahirait la position d'un jeton ; le hub n'attend plus l'écriture sur disque (`fsync`) du plan, des règles et des caméras **en tenant le verrou de l'état** ; un échec d'enregistrement des caméras **laisse le carnet inchangé** (copie mise en place seulement après l'écriture réussie : plus d'annulation silencieuse ni de caméra fantôme).
- **Extension « Gaz (GRDF) »** (plan énergie, étape 2 ; [doc](docs/energie.md)) : la consommation de gaz par jour, en **kWh et en m³**, relevée par le compteur Gazpar et lue dans l'**espace client monespace.grdf.fr**, comme la bibliothèque libre pygazpar (GRDF ADICT est réservé aux entreprises). Éteinte par défaut ; l'identifiant, le mot de passe et le PCE (facultatif : vide pour le seul compteur du compte) se saisissent seulement dans **Ostal Server › Extensions** (mot de passe jamais réaffiché, jamais journalisé ; « Délier le compte… » efface tout) ; `PUT /api/extensions/gazpar` répond 403. **Une connexion par relevé, 3 au plus par jour** : un relevé à heure fixe entre 6 h et 10 h s'il manque la veille (GRDF publie avec 1 à 2 jours de retard), reprise de 3 ans par tranches de 365 jours dans une seule session, gardé dans `gazpar.json` (0600, atomique, sans identifiant, PCE ni mot de passe). Identifiants refusés, **CAPTCHA** ou code demandé, PCE inconnu : plus aucun appel tant que les réglages ne changent pas, et la raison s'affiche dans Ostal Server et dans l'app ; GRDF occupé (429/5xx, page HTML) : nouvel essai après 10 puis 20 minutes ; aucune boucle de réessais. Redirections suivies à la main (https et `*.grdf.fr` seulement), cookies en mémoire passés à `curl` par l'entrée standard. `GET /api/energy` renvoie aussi `gas` (factice en démo). **App web** : rangée « Hier : X kWh (gaz) » à côté de l'électricité (section « Énergie » quand il y a les deux ; le dernier jour relevé si la veille manque) et feuille **Consommation** à deux fluides (barres, total en kWh et m³) ; service worker en `v25`. Serveur de test : scénarios `gaz` et `gaz-identifiants-refuses`. **Fragile** : GRDF peut changer sa page de connexion ; le parcours est à confirmer avec un vrai compte (analyse essayée sur des exemples inventés).
- **Correctifs de l'audit** : un **SPS ou un PPS trop court** (SPS de moins de 4 octets, PPS de moins de 2) est refusé au lieu de faire paniquer le fil d'écriture de la détection, qui cessait d'enregistrer sans alerte (`build_avcc`, `parse_avcc` et VideoToolbox vérifient les longueurs ; le watcher garde l'`avcC` annoncé si celui de la caméra est inutilisable) ; le **fichier temporaire** des écritures JSON (dont `controller.json`) est **créé directement en 0600** au lieu d'être resserré juste avant le renommage, et ramené à 0600 s'il traînait d'une coupure.
- **Extension « Électricité (Linky) »** (plan énergie, étape 1 ; [doc](docs/energie.md)) : la consommation d'électricité relevée chez Enedis via **Conso API** (`conso.boris.sh`). Éteinte par défaut ; le numéro de compteur (PRM) et le jeton se saisissent seulement dans **Ostal Server › Extensions** (jeton jamais réaffiché, jamais journalisé ; « Délier le compteur… » efface tout) ; `PUT /api/extensions/linky` répond 403. **Un appel par jour** à heure fixe entre 6 h et 10 h (tirée du PRM), reprise de l'historique par morceaux à l'activation (3 ans de jours, 7 jours de courbe à la demi-heure), gardé dans `linky.json` (écriture atomique). Jeton refusé (401/403) : plus aucun appel tant qu'il ne change pas ; Conso API occupé (429/5xx) : nouvel essai espacé. Nouvelle route `GET /api/energy` (lecture, sans PRM ni jeton ; données factices en démo). **App web** : rangée « Hier : X kWh » en fin de Maison et feuille **Consommation** (barres 30 jours ou 12 mois, total, courbe de la veille) ; nouveau graphique en barres (`barChart`) ; service worker en `v24`. Serveur de test : scénarios `energie` et `energie-jeton-refuse`. Le format exact de Conso API reste à confirmer avec un vrai jeton (analyse tolérante, essayée sur des exemples inventés).
- **App web : charte v2, coins droits et pleine largeur** (demande d'Hamdi après essai de la rc.2 ; charte `docs/refonte-mobile/charte-v2.md`, 25 planches `Mob-*`) : **plus aucun arrondi** (pièces, mode, lectures de capteur, interrupteurs, cases, boutons, champs, feuilles, segments, plan) et **plus de boîte dans la boîte** : l'écran est le seul conteneur, tout va d'un bord à l'autre, séparé par des aplats et des traits de 1 px, avec un seul retrait de 16 px pour le texte. Maison de démo : 521 → 457 pt à contenu égal. L'interrupteur devient rectangulaire à curseur carré ; la température d'une pièce est un bloc teinté collé au bord droit ; le plan s'ajuste à la largeur de l'écran. Écart moyen avec les maquettes révisées : 12,15 % → 1,48 % sur 42 écrans.
- **App web, Maison : ordre des pièces modifiable** : le lien « Modifier l'ordre des pièces », en fin de liste, ouvre un mode à **poignées** (glisser, ou flèches haut/bas au clavier ; « Terminé » pour sortir ; « Rétablir l'ordre du plan »). L'ordre est gardé **sur l'appareil** (`localStorage`, clé `ostal.rooms`) : tant que rien n'est réorganisé, l'ordre du plan s'applique ; une pièce nouvelle se place à la fin.
- **App web, Températures : la température extérieure en courbe** : avec l'extension Météo, « À l'extérieur » est la première rangée et une courbe en tirets. Chaque rangée a une **case carrée** qui montre ou masque sa courbe (choix mémorisé sur l'appareil) ; l'axe s'adapte aux courbes cochées. Sans Météo, rien ne change. La lecture au toucher se superpose sans déplacer le graphique.
- **Extension Météo : relevés horaires** : le même appel Open-Meteo rapporte aussi les températures heure par heure des 7 derniers jours, gardées dans `meteo.json` et servies par `GET /api/weather` (champ additif `hourly`, paires `[secondes, °C]`). Aucun appel de plus, aucune nouvelle dépendance.

- **App web : nouvelle coquille iPhone** (refonte mobile, lot 1 ; maquettes `docs/refonte-mobile`) : **quatre onglets** Maison · Températures · Caméras · Plan (« Mode » n'est plus un onglet) ; une rangée de titre sans logo, avec un **grand titre de 34 pt qui se replie en titre de 17 pt** au défilement, la **pastille de mode** sur les quatre vues et « ⋯ » (Réglages) sur Maison ; le texte suit la **taille du texte de l'iPhone** (Dynamic Type, en `rem`), zones sûres et thèmes clair et sombre. **Maison** n'a plus rien avant la première pièce (ni carte d'état, ni présence, ni météo, ni « Installer sur l'iPhone ») : une **ligne d'alerte de 44 pt** quand un appareil ne répond plus (« Garage ne répond plus · Voir › » ; plusieurs : « 2 appareils ne répondent plus »). **Liaison perdue** : « Plus de connexion à la maison · Réessayer », les dernières valeurs restent, les commandes sont inertes ; au démarrage à froid, des squelettes pendant 3 s puis l'écran « Plus de connexion à la maison » (fini le « Chargement… » sans fin). **Feuilles** à la hauteur de leur contenu, qu'on ferme en les tirant vers le bas ; la feuille **Mode** (présence en une ligne, quatre rangées) se ferme au choix ; **Réglages** devient une liste groupée à deux groupes derrière « ⋯ » (Notifications avec « Autoriser », Mon téléphone, Raccourcis et widget, Extensions, Compte avec « Retirer l'accès », « Se déconnecter » avec confirmation), ses pages s'empilant dans la feuille. La connexion et le choix du téléphone suivent les maquettes (une seule phrase d'erreur, plus de texte d'explication), l'alerte de confirmation est une carte de 270 pt et une commande non envoyée est une ligne « Commande non envoyée. · Réessayer » au-dessus des onglets. Retiré du téléphone : « Mes agents » (jeton, `.mcp.json` : tout est dans l'app de bureau) et les sept boutons du bas de la page Maison. Les tuiles de pièce, les fiches d'appareil, Températures, Caméras et Plan sont refaits par les lots suivants. **À reprendre côté Mac** : la phrase d'effet d'un mode (`mode.js`, jumelle de `HomeMode::effect`) garde son texte actuel (la maquette dit « Intérieures arrêtées, extérieures en direct ») ; « La maison ne répond pas » (`api.js` `HOUSE_SILENT`, Ostal Server › Dépannage, script du widget `raccourcis/ostal.js`) n'est pas encore passé à « Plus de connexion à la maison » côté Mac. Aucune route ni code Rust changé : seul le test `crates/server/tests/webapp.rs` suit la nouvelle coquille (plus d'onglet « Mode », « Raccourcis et widget », « Retirer l'accès ») ; le service worker passe en `v21` et le manifeste prend le fond de lancement sombre.

- **App web : l'onglet Maison et les fiches d'appareil** (refonte mobile, lot 2) : **une tuile par pièce, une colonne**, avec les capteurs dans l'en-tête (« Pile faible », porte, humidité, température en grand teintée par palier, lien vers Températures) et une **rangée de 44 pt par appareil** : toucher la rangée ouvre la fiche, le contrôle à droite commande (interrupteur de lampe ou de prise, flèche de volet). Plus d'appui long, de chevron ni de deux colonnes ; lampe allumée : tuile teintée Lueur ; appareil muet : bord orange de 2 pt et « Ne répond plus » (le mot « injoignable » disparaît des tuiles et des fiches). **Couper une prise demande confirmation** (elle alimente parfois un frigo). Fiches en feuille à hauteur de contenu : lampe, volet (Ouvrir · Arrêter · Fermer), prise, thermomètre (courbe 24 h, min et max) et appareil muet (« depuis HH:MM », cause probable, « Vérifier maintenant »). Liaison perdue : tuiles inertes. Squelettes de la hauteur d'une tuile.

- **App web : Températures, Caméras, Événements et Plan** (refonte mobile, lot 3 ; maquettes `Mob-Temperatures`, `Mob-Cameras`, `Mob-Camera-grand`, `Mob-Evenements`, `Mob-Plan`) : **Températures** a un segment 1 h · 24 h · 7 j (« 1 semaine » devient « 7 j »), un graphique à axe en nombres seuls (plus de « °C » cinq fois) et une **liste par pièce** dans l'ordre du plan, à la place du tableau à quatre colonnes : toucher une rangée masque ou affiche sa courbe, le curseur donne les valeurs sur une ligne au-dessus du graphique, une pièce à plusieurs thermomètres a une ligne par thermomètre (« Pièce · Nom »), « Aucun thermomètre / Ajoutez-en sur le Mac. » sans thermomètre. La météo extérieure devient la rangée **« À l'extérieur »** en tête de cette liste, seulement quand l'extension Météo fournit une température (plus de ligne météo sur le plan). **Caméras** : une vignette pleine largeur par caméra, l'état au pied (**En direct, Surveillance, Arrêtée, Ne répond plus**), rien au centre, une ligne d'alerte « Garage ne répond plus · Voir › », « Vidéo non prise en charge · iOS 17 requis » dite une seule fois, l'icône Événements dans la rangée de titre ; la vignette est un vrai bouton nommé, la caméra en grand a « ‹ Caméras » et son pied. **Événements** : une page « ‹ Caméras » à grand titre, des rangées de 72 pt, le niveau seulement s'il est suspect ou critique, « Afficher plus » après 20, la fiche d'un événement en feuille et « Supprimer l'événement » confirmé. **Plan** : plein cadre, pièces teintées par palier, pastilles de 36 pt avec le nom seul dessous (une valeur seulement si l'état est anormal), segment d'étages seulement à partir de deux étages, double toucher pour recentrer ; les trois boutons de zoom, la légende et la ligne météo sont retirés. Lexique : « Ne répond plus » remplace « injoignable » dans ces vues. Essais : `temps.test.mjs` et `cameras.test.mjs` (nouveaux), `charts`, `events`, `plan` et `extensions` à jour.

- **App web : cotes alignées sur les maquettes** (refonte mobile, lot 4) : l'écart moyen avec les 39 écrans des maquettes passe de 6,3 % à environ 2,5 % (mesure et comparaison texte par texte dans `crates/server/web-mock`). Les **séparateurs de liste** occupent 1 pt entre deux rangées (44 + 1 = 45, comme les maquettes) ; les **interlignes** sont des pixels entiers (un interligne de 21,998 px faisait remonter le texte d'un pixel) et les styles de texte **grandissent d'un nombre de points** avec la taille du texte de l'iPhone (grand titre 40, titre 2 28, corps 23, sous-titre 19 à xxxLarge), la rangée de titre, la pastille de mode et le bouton « ⋯ » aussi ; la pile de polices garde « SF Pro Text » derrière `-apple-system`, comme les maquettes ; les quatre **icônes de l'onglet** (dont le Plan, la carte pliée) et celles des modes (maison, porte, lune, avion) sont celles des maquettes ; dans une tuile, les rangées vont **lampes, prises, volets** ; la ligne d'alerte précise la pièce quand le nom de l'appareil existe plusieurs fois (« Chambre · Volet ne répond plus ») ; aux grandes tailles de texte, la pastille de mode passe **sous** le grand titre au lieu de le tronquer ; « Choisir ce téléphone » reste actif (sans choix, un message le demande) et se pose à la même place ; Réglages › Notifications : la note en double sous la carte « Ajouter Ostal à l'écran d'accueil » disparaît ; poignée, barre de titre et marges des feuilles, rangées de deux lignes (52), titres de groupe, trait des rangées d'événements et des cases : cotes des maquettes.
- **Serveur de test de l'app web** : scénario `grande-maison` (dix pièces), abonnements aux notifications en mémoire, option `--geo` de la capture et outil `geodiff.mjs` (position du texte, mot à mot), entrée `pwa: true` d'`ecrans.mjs` (app installée, notifications autorisées), `ecrans-verif.mjs` (grand titre qui se replie, feuille plafonnée : vérifiés, tous deux fonctionnent).

- **Ostal Server : textes plus grands** (demande d'Hamdi) : +2 px sur toutes les tailles de texte de la fenêtre (légende 13, corps et boutons 15, titres 17, titre de page 20), posées en un seul endroit (`crates/server-app/src/ui/text.rs`) par-dessus le design system partagé ; l'app de bureau garde ses tailles. La fenêtre s'agrandit en conséquence : **900 × 720** (au lieu de 780 × 640, hauteur réglable de 680 à 900), barre latérale de **212 px** (au lieu de 184, « Raccourcis du mode » tient avec sa pastille, essayé par un test qui mesure chaque libellé), feuilles de 600 px. La feuille « Droits des agents » met le nom de l'appareil au-dessus du choix, qui ne déborde plus. Captures de la refonte refaites.

- **Les extensions se règlent seulement sur le Mac** (décision d'Hamdi) : Météo extérieure, Volets Somfy et Bbox s'activent et se règlent dans **Ostal Server › Extensions**, plus jamais dans l'app web ni le client. Une carte par extension : interrupteur Actif / Inactif (une alerte dit ce qui sort de la maison avant d'activer ; allumée sans réglage, sa feuille s'ouvre), état en une phrase (l'échec de la météo, Somfy qui ne répond pas ou refuse le compte restent visibles), ce qui sort, « Régler… ». Feuille **Météo extérieure** : recherche du lieu chez Open-Meteo (ville ou code postal) et choix. Feuille **Volets Somfy** : identifiant et mot de passe TaHoma (jamais réaffiché ; **un autre identifiant sans redonner le mot de passe l'efface**, comme l'adresse de la box), choix des volets montrés, « Actualiser » ; **« Délier le compte… »** (alerte native) éteint l'extension, efface l'identifiant, le mot de passe, le choix des volets et ce que le compte a appris (liste des appareils et leurs adresses dans `serveur/somfy.json`), en gardant les identifiants des volets (le plan les retrouve si le compte revient). La Bbox réemploie « Relier la box » et « Délier la box ». Le bouton « Modifier dans l'app web » disparaît. **Serveur** : `PUT /api/extensions/{id}` est refusé à tous pour la météo et Somfy comme pour la box (403, « … se règle dans Ostal Server, sur le Mac »), de même que `GET /api/extensions/weather/search`, `GET /api/extensions/somfy/devices` et `POST /api/extensions/somfy/refresh` ; `GET /api/extensions`, `GET /api/extensions/{id}` et `GET /api/weather` restent, sans identifiant Somfy, choix des volets ni adresse de la box, même pour un compte qui a le droit « extensions » ; le pilotage des volets (`/api/devices/{id}/cover`, automatisations) ne change pas. Les réglages passent par le hub (`hub/extensions.rs` : premier relevé, volets mis d'accord, journal d'audit sans valeur, au nom d'Ostal Server). **App web** : Extensions en lecture seule (état, ce qui sort, « Se règle dans Ostal Server, sur le Mac »), sans interrupteur, recherche, compte ni choix des volets.

- **Ostal Server réorganisé** : l'ancienne rangée d'onglets laisse place à une **barre latérale** de 13 pages en 4 groupes, dans une fenêtre de 780 points de large. Les actions (ajouter un compte, relier la box, caméras, téléphone) passent par des **feuilles** ; l'aperçu liste ce qui reste **« À faire »** (à régler, à terminer). Menu de la barre de menus, écran d'arrêt et installation en 4 étapes repensés. Vocabulaire harmonisé : Actif/Inactif, « À l'intérieur »/« À l'extérieur », « ne répond plus », « Retirer l'accès ». Contour des contrôles et icônes d'état plus lisibles. L'app web et le reste de la documentation citent encore les anciens écrans (« Réglages › … »).

- **La Bbox devient une extension** (ticket n° 24, point 1) : la box de la maison n'est plus câblée dans le cœur de la présence Wi-Fi. Une **interface commune « connecteur de box »** (`wifi/connector.rs`, trait `BoxConnector` : prête ou non, liste des appareils par leur nom et leur état, jamais d'adresse MAC ni d'IP) est lue par le cœur (`wifi/`, `hub/wifi.rs`), qui garde toute la logique de présence (téléphone associé à une personne, vote, délai, règle « Changer le mode de la maison selon la présence »). La Bbox (`extensions/bbox.rs`) en est le premier connecteur ; une SFR Box ou une Freebox s'ajouteront en écrivant leur extension. **L'adresse, le mot de passe d'administration et l'interrupteur de la box se règlent seulement sur le Mac, dans Ostal Server (Réglages › Présence), comme avant** : `PUT /api/extensions/bbox` est refusé pour tout compte, même vide et même avec le droit « extensions » (403, « La box se règle dans Ostal Server, sur le Mac ») ; la page **Réglages › Extensions › Bbox** de l'app web est en **lecture seule** : état en une phrase (box reliée, nombre d'appareils actifs et heure du dernier relevé, ne répond pas, mot de passe refusé, mot de passe manquant), sans adresse ni champ de mot de passe. Désactivée par défaut, mais reprise **activée** pour une box déjà reliée (voir ci-dessous). La Bbox est sur le réseau local : rien ne sort vers Internet (dit avant l'activation). Le relevé toutes les 2 minutes et le journal « présence Wi-Fi : … » continuent ; sans extension de box activée, la présence le dit (« aucune extension de box activée », dans le journal, l'aperçu et la page Présence d'Ostal Server) et ne suit que les raccourcis. Un mot de passe refusé n'est toujours pas rejoué tant qu'il ne change pas, et ce qui a été relevé d'une box est oublié dès que les réglages de l'extension changent. Lier ou délier la box dans Ostal Server relève la box aussitôt. **Reprise sans perte au premier démarrage** : l'adresse et le mot de passe qui étaient dans `serveur/box.json` sont repris dans `serveur/extensions.json` (extension Bbox, activée si la box était reliée) par le chemin normal des réglages d'extension (un fichier écrit en une fois), puis retirés de `box.json` ; une copie intacte de l'ancien `box.json` est gardée dans `serveur/box.json.avant-extension` (0600, jamais exportée) **jusqu'au premier relevé réussi de la box**, qui confirme la reprise (toutes les copies sont alors supprimées, comme quand on délie la box ou qu'on efface son mot de passe ; 10 copies au plus, le message dit quoi faire au-delà) ; si `box.json` porte de nouveau un mot de passe différent après un retour à une ancienne version, il est repris dans l'extension (copie d'abord) ; téléphones, interrupteur du mode automatique et délai ne bougent pas ; rejouée, la reprise n'écrit rien, et interrompue en route elle se termine sans écraser l'extension. Si elle échoue (extensions illisibles, disque plein, adresse refusée), `box.json` reste intact, la box reste lue comme avant et le journal dit pourquoi. Revenir à la version précédente avant le premier relevé réussi : remettre `box.json.avant-extension` sous le nom `box.json`. `--demo` ne fait aucune reprise. Délier la box (Ostal Server) retire aussi l'ancienne adresse et le mot de passe de `box.json` : une reprise échouée ou un fichier non nettoyé ne rallume pas la box au redémarrage. L'ancien réglage de la box d'Ostal Server (Réglages › Présence) écrit désormais dans l'extension ; les routes `/api/wifi/*` et `/api/presence/people` ne changent pas. Changer l'adresse **sans redonner le mot de passe l'efface** : le mot de passe gardé ne part jamais vers une autre adresse. Après un refus du mot de passe par la box, les essais depuis Ostal Server sont limités (un par minute, cinq par heure) et chaque refus est écrit au journal d'audit (« La box a refusé le mot de passe », jamais une valeur). Si `extensions.json` était illisible et a été mis de côté, la présence et le journal le disent, avec son nom.

- **Extensions** (ticket n° 24, premier pas) : le serveur gère une liste d'extensions **intégrées**, toutes **désactivées par défaut**, chacune avec sa configuration, gardée dans `serveur/extensions.json` (0600, jamais exporté). API : `GET /api/extensions` et `GET /api/extensions/{id}` (les réglages se font depuis sur le Mac, voir plus haut ; le droit « extensions », `ManageExtensions`, ne donne plus de réglage par l'API). Les secrets d'une extension (mots de passe, clés) ne sont **jamais renvoyés** (l'API dit seulement « défini » ou non), jamais écrits au journal ; le journal d'audit note chaque activation, désactivation, réglage ou changement de secret (action `extension_setting`, jamais une valeur). App web : **Extensions** en bas de l'accueil (liste et page par extension ; les réglages sont passés depuis sur le Mac, voir plus haut).
- **Extension « Météo extérieure »** (ticket n° 27) : température, humidité et pression dehors, relevées toutes les 15 minutes auprès d'**Open-Meteo** (gratuit, sans clé). Première sortie d'Ostal vers Internet : désactivée par défaut, et tant qu'elle l'est, aucun appel ne part. Une fois activée, Ostal envoie à Open-Meteo le texte cherché (ville ou code postal) pour le géocodage, puis la latitude et la longitude du lieu choisi (arrondies à 2 décimales, soit environ un kilomètre) pour les relevés, rien d'autre. Appels par le `curl` du système (environnement vide, `--proto =https`, délai de 10 s, réponse bornée), comme la box. Hors ligne ou en erreur, la dernière valeur est gardée avec son heure (réessai au bout de 5 minutes) ; désactiver l'extension efface le relevé. Affichée sur la carte « Dehors » de l'accueil et en étiquette sur le plan, à l'extérieur du dessin du logement ; `GET /api/weather` ; le lieu se cherche et se choisit dans Ostal Server, sur le Mac (voir plus haut). Pas de reconnaissance d'adresse précise : ville ou code postal. Essais sur des réponses enregistrées, jamais sur le réseau ; la démonstration utilise une météo fictive.

- **Extension « Volets Somfy »** (ticket n° 26, sans Homebridge ni Node : Ostal parle **directement au cloud Somfy**) : les volets roulants **RTS** du Kit de connectivité Somfy apparaissent dans Ostal (tuiles, plan, automatisations) et s'**ouvrent et se ferment** ; le Kit n'a pas d'API locale, les ordres passent par le cloud (l'API « Overkiz » de l'app TaHoma, hôte `ha101-1.overkiz.com`, comme la bibliothèque `overkiz-client` de `homebridge-tahoma`). Désactivée par défaut ; tant qu'elle l'est, ou sans identifiant et mot de passe, aucun appel ne part. Ostal Server › Extensions › Volets Somfy (sur le Mac, voir plus haut) : identifiant TaHoma (e-mail, visible des seuls comptes qui règlent les extensions), mot de passe (secret : jamais renvoyé ni journalisé, exclu des exports), liste des appareils du compte à cocher (les volets roulants sont cochés d'office ; le voyant du Kit et les appareils qui ne savent pas ouvrir et fermer ne se choisissent pas), « Actualiser ». Appels par le `curl` du système (environnement vide, `--proto =https`), corps de requête passés par l'entrée standard avec l'échappement de la configuration `curl` : un mot de passe contenant `"` ou `\` passe tel quel, **jamais dans les arguments du processus ni au journal**. Peu d'appels : la liste des appareils est lue à l'activation, quand le compte change et sur demande (une fois toutes les 20 s au plus), jamais en boucle ; les ordres partent **un par un**, 0,7 s entre deux, par un seul fil. **Identifiants refusés** : plus aucun appel tant que l'identifiant ou le mot de passe ne change pas (réessayer un mauvais mot de passe risque de faire bloquer le compte) ; hors ligne : la dernière liste connue reste, nouvel essai après 1, 2, 4… minutes (15 au plus). Un ordre qui n'est pas parti n'est **jamais rejoué** tout seul ; il est dit au journal, et l'état revient au dernier ordre réussi. **Pas de retour d'état** : l'état affiché d'un volet est **le dernier ordre qu'Ostal lui a donné** (« d'après le dernier ordre d'Ostal »), pas son état réel ; ni arrêt ni pourcentage (un volet RTS ne sait qu'ouvrir et fermer, l'API répond 400 aux autres commandes). Les volets sont des appareils d'Ostal dans une nouvelle plage d'identifiants (`EXTENSION_ID_MIN`, stables d'un démarrage à l'autre, gardés dans `serveur/somfy.json`, 0600, jamais exporté ; l'appairage Matter n'y tire plus rien) ; l'automatisation « commander un volet » les pilote (événement `CoverRequested` vers la pompe du serveur). Désactiver l'extension, ou effacer le mot de passe, retire les volets d'Ostal, vide la file des ordres, oublie la session et arrête tout appel ; le plan garde ses liens et tout revient à la réactivation. **Plan** : une porte ou une fenêtre existante peut être **équipée d'un volet** (`HomePlan::shutters`, champ facultatif lu par un ancien client comme absent et gardé par le serveur s'il l'efface) ; état « volet ouvert / fermé / état inconnu » sur le plan (app de bureau : liste « Volet roulant » dans le panneau de l'objet ; app web : sur l'ouverture, un tap ouvre la fiche du volet). Socle des extensions : les secrets arrivent aux extensions par `Settings` (jamais dans `status()`, visible de tous), un changement de réglage ne fait plus tourner que l'extension modifiée, `set_weather_api` quitte le trait commun. Essais sur des réponses JSON écrites à la main d'après le code de `overkiz-client` (aucun appel au vrai cloud) et sur un faux serveur HTTP de la boucle locale pour le transport ; la démonstration a un Somfy fictif.

- Présence Wi-Fi : le journal `serveur.log` dit enfin pourquoi rien ne bouge. Lignes « présence Wi-Fi : … » (sans changer le comportement) : l'état de la fonction (interrupteur du mode automatique, box reliée ou non, nombre de téléphones associés à un compte actif) au premier relevé puis à chaque changement de réglage ; chaque téléphone « vu » / « plus vu » et chaque arrivée ou départ effectif, avec le nom du compte (jamais d'adresse MAC ni d'IP) ; la raison pour laquelle la règle de mode est ignorée (interrupteur éteint, pas de box, aucun téléphone, box muette, arrivée ou départ sans effet selon le mode), écrite seulement quand la raison change ; et un téléphone associé qui n'apparaît dans aucun relevé alors que la box répond (nom d'appareil peut-être changé).
- Ostal Server › Réglages › **Relais de confiance**, à côté de l'adresse publique : une explication courte (à quoi sert un relais devant Ostal, vide par défaut, n'ajouter que l'adresse du relais, jamais le réseau de la maison, le risque si on se trompe), une case pour la liste des réseaux (adresse seule ou CIDR, séparés par virgule ou espace), « Enregistrer » et « Aucun relais », et la valeur actuelle. Même analyse, même écriture et même ligne d'audit que `ostal-server network trusted-proxies` ; pris en compte sans redémarrer.
- App Mac, accès par un nom de domaine : un **nom de domaine public sur le port 443** (`https://maison.exemple.fr`, comme `*.ts.net` avant lui) est jugé par la **chaîne de certificats publique** (autorités embarquées, nom et dates contrôlés) et non par l'empreinte du serveur, y compris quand il est saisi à la main comme adresse principale : l'écran « Approuver ce serveur ? » montre alors le nom vérifié, sans empreinte à comparer. Le mode se décide sur l'adresse seule (`net::tls::mode_for`) : une IP, un nom `.local` ou un autre port restent épinglés sur l'empreinte, et une chaîne invalide ou un nom qui ne correspond pas est refusé sans repli. `https://nom/` sans port veut dire 443 pour tout nom de domaine public (avant, seulement `.ts.net`) ; un serveur joint par un nom sur le 443 avec son certificat auto-signé n'est donc plus accepté (utiliser un autre port). L'adresse publique annoncée par le serveur (`public_url`) est gardée dans les autres adresses, après les connexions épinglées seulement, en `https://nom` sur le 443, au plus 3 adresses publiques, jamais avant l'adresse principale. Un nom public compte « à distance ». Guide pour passer de `.ts.net` à `https://maison.exemple.fr` sur Mac et sur iPhone dans `docs/acces-distant.md`.
- Accès à distance derrière un reverse proxy (lot serveur, facultatif) : **proxys de confiance** (`serveur/reseau.json`), **vides par défaut, loopback compris** : sans réglage, `X-Forwarded-For` reste ignoré comme avant. Quand le pair TCP est de confiance, le client est la dernière adresse de `X-Forwarded-For` qui n'est pas elle-même un proxy de confiance (toutes les lignes lues de droite à gauche, une valeur illisible arrête la lecture) ; un pair qui n'est pas de confiance ne choisit jamais son adresse. Une seule fonction décide, utilisée par le classement « sur place / à distance », le limiteur d'essais de connexion (par client et non plus par relais), le journal d'audit et le serveur MCP ; le plafond de connexions d'un proxy de confiance passe à 64. N'ajoutez que l'adresse de votre relais (voir « Derrière un reverse proxy » dans `docs/acces-distant.md`).
- **Adresse publique** (`https://nom`, sans chemin ni port) : réglable dans Ostal Server › Réglages et par `ostal-server network public-address`, sans redémarrage. Un `Host` égal à ce nom compte « à distance » ; le serveur l'annonce au client (`public_url` dans la réponse du login, en plus des adresses `100.x`, que le client range avant elle) ; l'app web, les raccourcis et le widget de l'iPhone l'acceptent comme le nom en `.ts.net` (et seulement exactement elle) ; les pages Connexion et raccourcis d'Ostal Server la montrent. Nouvelle commande `ostal-server network show|public-address|trusted-proxies`. Vide par défaut : sans elle, comportement inchangé. Un nom réservé au réseau local (`.local`, `.lan`, `.internal`…) est refusé, comme dans l'app. Chaque changement de ces réglages (Ostal Server ou ligne de commande) est inscrit au journal d'audit (action `network_settings`, jamais d'adresse ni de nom).
- Agents d'IA (étape E1a, lecture seule) : Ostal Server embarque un serveur MCP (`POST /mcp`, Streamable HTTP en JSON, sans état, sur l'écouteur HTTPS existant), **éteint par défaut** : tant que l'interrupteur n'est pas allumé, `/mcp` répond 404 comme une route inconnue. Jetons d'agent `ostal_agent_…` (256 bits, seule l'empreinte est gardée dans `serveur/agents.json`, 0600), rattachés à un compte, de durée limitée, révocables sans redémarrage ; ils ne valent que sur `/mcp` et aucun jeton de session, de mode ou de lecture n'y vaut. `ostal-server agent add|list|revoke|enable|disable` en est la seule interface pour l'instant : `add` ne crée que des jetons en lecture seule. Trois outils : `ostal_home_summary`, `ostal_list_devices`, `ostal_get_device` (ni mode, ni présence, ni adresse de caméra ou de webhook ; noms nettoyés champ par champ). Toute requête avec `Origin` : 403 ; 60 appels d'outil par minute et par jeton ; la création, la révocation et l'interrupteur sont au journal d'audit. Voir `docs/agents-ia.md`.
- Agents d'IA (étape E1b, toujours en lecture seule) : cinq outils de plus pour le droit de lecture, `ostal_list_rooms` (étages et pièces avec leur identifiant, sans coordonnées), `ostal_get_history` (points lissés par tranches, 500 au plus), `ostal_list_automations` (jamais une adresse de webhook, un corps de requête ni le texte d'une notification), `ostal_list_automation_runs` (nom, heure, réussite : jamais le compte rendu, qui peut citer un hôte de webhook ou le mode) et `ostal_list_cameras` (jamais une adresse, un flux ni une image). Un droit à part, **« occupation »**, éteint par défaut et jamais donné par la ligne de commande, ouvre `ostal_get_mode`, `ostal_get_presence` (prénoms, à la maison ou absent, depuis quand : jamais un téléphone ni la box), le mode dans `ostal_home_summary`, `behavior_now` des caméras et les exécutions des règles de mode ; le droit « mode » (étape E3) le suppose. Le compte du jeton doit avoir le droit de lire la maison. Journal d'audit : source `agent` (nouvelle origine, lue « autre » par un ancien lecteur) et libellé de l'agent ; lectures ordinaires regroupées en une ligne par agent et par 10 minutes (écrite à l'échéance ou à l'arrêt), lectures « occupation » une par une, appels refusés (outil inconnu, droit manquant, droit du compte, débit) au plus une ligne par minute et par motif. Voir `docs/agents-ia.md`.
- Agents d'IA (étape E2, premières commandes) : un outil, `ostal_set_on_off`, allume (`On`) ou éteint (`Off`) **une prise ou une lampe**, jamais un volet, un capteur ni le mode, et pas d'« inverser » (l'agent vise l'état final, l'appel est rejouable). Il demande le droit « commandes » du jeton (écrit à la main dans `agents.json`, jamais donné par la ligne de commande), le droit de commander du compte, **un appareil dans la liste des appareils permis du jeton** (`devices`, vide par défaut, 20 au plus : au-delà, aucun n'est permis) et **hors de la liste « jamais par un agent »** (`never`, congélateur, box, prise du Mac serveur ; une entrée illisible bloque toute commande). Les deux refus disent la même phrase et se font avant de chercher l'appareil. Une commande qui ferait partir une automatisation active qui change le mode, appelle une adresse web, commande un volet ou un appareil sensible, un appareil « jamais » ou un appareil hors des appareils permis du jeton est suivie de proche en proche (prise → autre appareil → adresse) et **attend l'accord d'une personne** (étape E3 ci-dessous). 20 commandes par minute et par jeton en plus des 60 appels. Une ligne `device_command` par commande (origine `agent`, libellé de l'agent), les refus en `agent_denied` (`device`, `control_rights`). La ligne de commande réécrit désormais `agents.json` sans perdre ces listes. Tests de bout en bout sur la démonstration. Voir [Agents d'IA](docs/agents-ia.md).
- Agents d'IA (étape E3, confirmations humaines) : une action sensible n'est plus refusée, elle **attend l'accord de la personne propriétaire de l'agent**. Le serveur met une demande en attente (en mémoire, **5 minutes, une seule fois**, liée au jeton et à une empreinte de l'outil, de ses arguments et de ce qu'il en déduit : appareils visés, mode de départ, règles qui partiraient ; 3 vivantes et 10 nouvelles par heure par jeton), répond `confirmation_required` à l'agent et prévient la personne : carte **« Demandes à valider »** en tête de l'accueil de l'app web (compte à rebours, phrase fabriquée par Ostal, motifs, automatisations qui partiraient, Autoriser / Refuser) et notification push **à ses appareils seulement** (`Push::notify_user`, catégorie « Demandes d'un agent d'IA à valider », texte générique : jamais le mode ni l'appareil). `GET /api/agent-requests` et `POST …/{id}/approve|refuse` sont sous une session : un jeton d'agent, de mode ou de lecture y reçoit 401, et pour toute autre personne que le propriétaire la demande n'existe pas (404). L'agent rappelle le même outil avec `confirmation_id` ; tous les contrôles sont refaits. Journal : `confirmation_requested`, `confirmation_approved`, `confirmation_refused` (au nom de la personne), `confirmation_expired`.
- Agents d'IA (étape E3, outils) : `ostal_set_cover` (ouvrir, fermer, arrêter, position), `ostal_set_room` (les prises et lampes, ou les volets, d'une pièce désignée par son identifiant : 20 appareils au plus, une ligne de journal par appareil, comptés un par un dans les 20 commandes par minute, ceux que le jeton ne peut pas commander sont sautés et listés sous un seul motif), `ostal_set_mode` (nouveau droit « mode », qui suppose « occupation ») et `ostal_confirmation_status` (seulement les demandes de ce jeton). Nouvelle liste **« sensible »** dans `agents.json` (porte de garage, baie vitrée) : toute commande demande l'accord, et une entrée illisible rend tout sensible. **Le mode se décide par l'effet réel** sur le tableau de chaque caméra : désarmement, caméra intérieure qui se mettrait à filmer alors que quelqu'un est là ou que la présence est inconnue, règles de mode qui appellent une adresse web, changent le mode ou commandent un appareil sensible ou « jamais » ; **Vacances toujours** ; Nuit → Présent en demande donc une avec les réglages d'origine. Le changement se fait sous le verrou du mode. Les commandes de prise qui déclenchent une règle de ce genre passent par confirmation. Un changement de mode d'un agent est lisible dans l'app web (« Mode Vacances · agent d'IA »).
- Agents d'IA (étape E4, les écrans) : **app web › « Mes agents »** (à côté de « Mes connexions ») : une personne crée, voit et révoque **ses** agents, avec un nom, une durée (90 jours par défaut, 365 au plus), les droits cochés (lecture toujours ; occupation, commandes, mode) et, pour les commandes, les appareils permis (prises, lampes et volets, 20 au plus, jamais ceux de la liste « jamais »). Le jeton s'affiche **une seule fois** (`Cache-Control: no-store`, jamais relu, jamais au journal), avec les lignes à copier pour Claude Code et Cursor : Trousseau, variable d'environnement, `.mcp.json` ; aucune ne contient le jeton, et l'option `--header` n'est jamais proposée. Nouvelles routes de session `GET`, `POST /api/agents` et `DELETE /api/agents/{id}` : un jeton d'agent, de mode ou de lecture y reçoit 401 ; le compte ne donne que les droits qu'il a lui-même ; tout corps hors forme, droit inconnu, appareil inexistant, « jamais » ou 17e agent est refusé sans rien écrire ; l'agent d'une autre personne répond comme un agent inconnu (404). **Ostal Server › Réglages › Agents IA** : avertissements (ce qui part chez le fournisseur ; un agent sur ce Mac peut contourner les protections), interrupteur général, **« Tout couper »** (éteint, révoque tous les agents et oublie les demandes en attente ou autorisées non utilisées), liste de tous les agents (personne, droits, appareils permis, dernier appel et appels du jour depuis le démarrage, expiration, « Révoquer »), listes « jamais » et « sensible » avec les propositions par défaut tirées du nom des appareils (cochées d'avance, écrites seulement à « Enregistrer »). L'onglet **Activité** gagne le filtre « Source › Agents d'IA » (appliqué avant la limite de 500 lignes) et dit « Agent d'IA · Claude Code » dans « Depuis » (comme `ostal-server audit`). Nouvelle ligne `agent_lists` au journal (nombre d'appareils, jamais leurs noms). `agents.json` a désormais trois écrivains (ligne de commande, app web, fenêtre) : chacun relit le fichier sur le disque sous un verrou (`agents.lock`), n'écrit rien quand rien ne change et ne réécrit jamais un fichier illisible. Documentation : `docs/agents-ia.md` (créer un agent, brancher Claude Code et Cursor par Tailscale serve ou en local, jeton jamais en clair), non essayée avec les vrais clients (étape E5).
- Agents d'IA (retouches de relecture) : **une box Wi-Fi liée qui ne répond plus** compte comme « quelqu'un est peut-être là » pour le changement de mode (ses déclarations « absent » sont figées) : une caméra intérieure qui se mettrait à surveiller demande donc l'accord ; **la marche des automatisations** revoit l'appareil commandé quand une règle le commande à son tour (minuterie « allumé → éteint » suivie d'une règle « éteint → adresse web ») : plus de contournement par le sens de la commande, pour les prises, les pièces et le mode ; un outil sans branche propre est refusé (inconnu) au lieu de répondre la présence ; **éteindre l'interrupteur** oublie aussi les demandes en attente ou autorisées (comme « Tout couper ») ; `POST /api/agents` refuse le droit de commander tant que les listes « jamais » et « sensibles » sont toutes deux vides alors qu'un appareil se commande (403, la personne qui gère le serveur règle d'abord les listes).
- Ostal Server : la première installation montre d'abord les prérequis (Mac allumé en permanence, appareils Matter déjà dans Apple Maison, HomePod ou Apple TV comme hub et routeur Thread, Tailscale pour l'extérieur) et la promesse de confidentialité avec ses exceptions.
- Ostal Server : « Essayer avec des appareils simulés » dans la première installation lance la démonstration (`--demo`) dans un autre processus, sans Terminal et sans toucher aux données réelles ; sa fenêtre porte un bandeau avec l'adresse, le compte de démonstration et « Quitter la démonstration » (sans confirmation) ; la démonstration s'arrête avec l'application qui l'a lancée.
- Documentation : « tout reste en local, sans cloud » devient « aucun cloud de l'éditeur ; rien de la maison ne part sans une option que vous activez », avec le tableau de ce qui sort (descriptions par IA, notifications push Apple, Google, Mozilla ou Microsoft, Tailscale, webhooks) et l'historique de 7 jours.
- Ostal Server : quand tous les appareils (ou 80 % au moins, et trois au minimum) sont injoignables en même temps, la phrase d'état dit « Tous les appareils ont décroché en même temps » et renvoie au Wi-Fi du Mac, pas à l'alimentation ; la logique commune est dans `protocol::status::devices_point`, reprise par l'app Mac et l'app web.
- Ostal Server : Réglages › Dépannage donne trois cas (tout injoignable, un seul injoignable, « La maison ne répond pas »), le journal technique en dernier.
- Ostal Server : les étapes de connexion citent la découverte automatique d'abord, l'adresse en secours, et ne parlent plus de Windows ni de Linux.
- Ostal Server : la vue d'ensemble montre la box de la maison (reliée, injoignable, mot de passe refusé, présence figée) avec un renvoi vers Réglages › Présence, qui dit où trouver le mot de passe de la Bbox.
- Ostal Server : l'onglet « Journal » devient « Activité » ; textes périmés corrigés (« d'Ostal Server », sauvegarde faite depuis l'app Mac).
- App Mac et web : plus d'erreur brute pour un appareil injoignable. Le serveur ne laisse passer que « pas d'adresse sur le réseau », « ne répond pas » ou « occupé » (`protocol::status::unreachable_reason`) ; le texte détaillé reste dans le journal technique.
- App Mac : « Changer de serveur » sur « Plus de connexion à la maison » revient à l'écran de connexion sans révoquer la session (le jeton reste dans le fichier de connexion) ; seule « Se déconnecter » la ferme.
- App Mac : la phrase d'état dit « Tous les appareils ont décroché en même temps » (Wi-Fi du Mac) quand presque tous sont injoignables ; l'état vide des caméras renvoie à l'onglet « Caméras » d'Ostal Server, sans « menu Caméras… » ni « flux RTSP » ; le menu Fichier montre « Compte : … » (le compte ouvert).
- App web : la phrase d'état dit aussi « Tous les appareils ont décroché en même temps » (jumelle de `protocol::status`, mêmes seuils).
- App web : la carte « Installer sur l'iPhone » ne s'affiche plus que sur iPhone et iPad, a un bouton « Plus tard » (une semaine) et ne rend plus les notifications obligatoires.
- App web : « La maison ne répond pas » est annoncé comme une alerte, avec deux pistes : Mac éteint, en veille ou hors du Wi-Fi à la maison, Tailscale de loin.
- App web : « Mode nuit » et « Mode vacances » dans la carte d'installation, l'état vide dit où ajouter un appareil, et « Mes connexions » montre le compte ouvert.
- Présence : un téléphone absent du Wi-Fi peut être relié à son compte à distance ; la liste montre d'abord ceux qui sont sur le Wi-Fi, puis les autres appareils connus de la box.
- App Mac : après « Changer de serveur », l'écran de connexion dit que la session de l'ancien serveur n'est pas fermée et propose « Revenir à ce serveur ».
- Appareil injoignable : la raison « le pont ne le voit plus » s'ajoute aux trois autres quand le pont le déclare injoignable.
- App web : l'état vide dit d'ajouter un appareil depuis l'app Ostal sur le Mac ; « Plus tard » sur l'étape facultative des notifications (la seule restante) masque la carte d'installation pour de bon.

### Présence par le Wi-Fi de la box et mode automatique (multi-comptes, étape 6)

- Ostal Server se relie à la box (Réglages › Présence) avec son mot de passe d'administration, gardé
  dans `serveur/box.json` (0600) : jamais affiché, journalisé ni exporté. Il relève les appareils actifs
  toutes les 2 minutes, en lecture seule ; seuls les **noms** des téléphones sont gardés
  (`telephones.json`), jamais une adresse MAC ni une IP. Box injoignable ou mot de passe refusé : le mode
  est figé, et un mot de passe refusé n'est plus rejoué.
- À sa première connexion, l'app web demande « Lequel est votre téléphone ? » (noms seulement, « plus
  tard » possible) ; « Mon téléphone » permet de le changer. iPhone et Android. L'administrateur corrige
  dans Ostal Server (Réglages › Présence, fiche d'un compte).
- La présence de chacun vient de son téléphone vu sur le Wi-Fi (un départ compte après 10 minutes) ou de
  « Je pars » / « Je rentre » : le plus récent l'emporte. L'accueil de l'app web et la barre de l'app Mac
  disent qui est à la maison.
- Nouvel interrupteur « Changer le mode de la maison selon la présence », **éteint par défaut** (aussi
  après la mise à jour) : Absent quand la dernière personne part, Présent dès qu'une arrive ; Nuit et
  Vacances restent à la main (une absence ne les quitte jamais, une arrivée pendant Vacances remet
  Présent). « Je pars » et « Je rentre » : interrupteur éteint, comme avant (« Je pars » met la maison
  en Absent, « Je rentre » en Présent, Nuit et Vacances respectés), et la présence est quand même
  notée ; allumé, un départ n'arme la maison que si personne d'autre n'est à la maison. L'interrupteur
  peut être allumé sans box reliée : la règle suit alors les seuls raccourcis (« aucun téléphone relié,
  jamais » ne vaut que pour le Wi-Fi), et délier la box ne l'éteint plus. Le raccourci dit ce que la
  maison est devenue. Chaque changement automatique est au journal avec la personne concernée, ainsi que
  le changement du délai de départ.
- La box : la vérification du certificat n'est désactivée que pour `mabbox.bytel.fr` ou une adresse IP
  privée ; toute autre adresse https garde la vérification. Un départ vu pendant qu'une déclaration « à la
  maison » arrive n'arme plus la maison (la décision se prend sous le verrou du mode).

### Préparation des droits (multi-comptes, étape 5)

- Invisible pour l'instant : chaque route qui modifie la maison (commande d'un équipement, mode,
  présence, plan, automatisations, appairage, export et import, réglage des notifications) demande
  d'abord si le compte en a le droit. Tous les comptes gardent les mêmes droits ; le code d'erreur
  `forbidden` (403) existe déjà pour le jour où l'on restreindra un compte. Rien à migrer.

### Journal d'audit (multi-comptes, étape 4)

- Un journal note qui a fait quoi, depuis quel téléphone ou ordinateur : connexion réussie ou
  refusée, nouvelle connexion, connexion coupée, mot de passe changé, compte créé, désactivé ou
  réactivé, changement de mode (avec sa source : personne, raccourci, automatisation ou automatique),
  commande d'un équipement, automatisations modifiées ou testées, appairage et suppression d'un
  équipement, export et import, « Je pars » et « Je rentre ». Chaque ligne porte la date, la
  personne, la connexion, l'adresse, l'action, la cible et le résultat. Jamais de mot de passe, de
  jeton, de code d'appairage ni de mesure ; un identifiant tapé lors d'une connexion refusée n'est
  gardé que s'il désigne un compte.
- Un fichier par mois, `serveur/audit/AAAA-MM.jsonl`, en ajout seul (dossier 0700, fichiers 0600),
  gardé 6 mois : les fichiers plus anciens sont supprimés. Le dossier reste dans `serveur/` : jamais
  exporté, jamais remplacé par un import. Rien d'ancien n'est modifié : le dossier se crée à côté des
  fichiers existants au premier événement, et les anciens clients continuent de se connecter (ligne
  « connexion inconnue »).
- Ostal Server : nouvel onglet **Journal** (filtres Personne et Période, par jour) ; la ligne de
  commande `ostal-server audit [--user COMPTE] [--days N]` relit les mêmes lignes.

### Raccourcis et notifications par personne (multi-comptes, étape 3)

- Raccourcis, widget et notifications deviennent personnels. Les jetons de mode et de lecture se
  rangent dans `jetons.json` : un par téléphone, avec un libellé (« iPhone de Hamdi »), révocables un
  par un sans toucher à ceux des autres. Chaque jeton est rattaché à la connexion d'où il a été
  préparé : réinstaller depuis la même connexion remplace son jeton (deux téléphones nommés
  « iPhone » gardent chacun le leur), et couper une connexion coupe aussi ses raccourcis et son
  widget. Les raccourcis et le widget d'un compte désactivé cessent de marcher tant qu'il l'est ; ils
  remarchent à la réactivation.
- Migration sans casse : `jeton-mode.json` et `jeton-lecture.json` deviennent des jetons du premier
  utilisateur (même empreinte) ; les raccourcis et le widget déjà installés continuent de marcher.
  Les anciens fichiers restent en place, intacts. Les abonnements aux notifications sont rattachés
  au premier utilisateur au démarrage (un champ s'ajoute dans `push.json`, rien d'autre ne change).
- Notifications : chaque personne voit, règle et révoque ses téléphones et ordinateurs ; chacun reçoit
  selon ses catégories. L'interrupteur général reste un réglage commun à toute la maison. Un
  téléphone qui change de compte passe à la nouvelle personne.
- App web, « Widgets et raccourcis » : « Installer mes raccourcis » (« Je pars », « Je rentre »,
  Mode nuit, Mode vacances) et « Votre widget », au jeton de la personne ; « Je pars » et « Je rentre »
  disent où elle est ; une note remplace les deux sections sur Android. Le widget propose
  « Je pars » et « Je rentre ». « Mode absent » et « Mode présent », déjà installés, marchent encore.
- Présence déclarée : `PUT /api/presence` (`{"state": "home" | "away"}`, jeton de mode ou session)
  garde ce que chacun a dit dans `presence.json`. En attendant la présence automatique, « Je pars » et
  « Je rentre » (jeton de mode) font ce que faisaient les raccourcis d'avant, sans rien à réinstaller,
  mais selon la règle de la maison : la maison passe en Absent seulement si personne d'autre n'est
  à la maison, et en Présent seulement depuis Absent ou Vacances (une arrivée la nuit ne réveille pas
  la maison). Une session ne fait que déclarer.
- « Je pars » et « Je rentre » disent ce que la maison est devenue : `PUT /api/presence` répond aussi
  `mode` (le mode actuel) et `message` (par exemple « Maison en mode Absent. » ou « Sam est encore à
  la maison : la maison reste en Présent. »), et la notification du raccourci affiche cette phrase au
  lieu d'un « C'est noté » fixe : on sait si la maison est armée. Les raccourcis déjà installés
  marchent encore (ils affichent l'ancien texte).
- Couper une connexion : les confirmations (app web, fenêtre du serveur) disent que les raccourcis et
  le widget installés depuis elle cessent aussi de marcher ; dans la fenêtre du serveur, la coupure
  se fait sans figer la fenêtre (« Coupure de … »). Une coupure qui arrive pendant la préparation de
  raccourcis ne laisse plus de jeton neuf pour la connexion coupée. Un identifiant de connexion ne
  peut plus avoir la forme d'un identifiant interne (32 caractères hexadécimaux).
- Ostal Server : le code secret et le widget de la fenêtre sont ceux du premier compte.
- Les commandes `user add`, `user passwd`, `user disable` et `user enable`, et la fenêtre du serveur,
  prennent un verrou (`serveur/comptes.lock`) : deux modifications simultanées des comptes ne se
  perdent plus. `create-account --replace` dit combien de jetons et d'abonnements des anciens comptes
  restent dans les fichiers, sans effet.

### Connexions (multi-comptes, étape 2)

- Chaque téléphone ou ordinateur où un compte est ouvert est une « connexion » : le login envoie
  son identifiant (gardé par l'app), son type (app web, app Mac) et son nom (« iPhone de Hamdi »).
  Protocole 4 : le serveur répond dans la version que parle le client, donc la 2.0.0 et la 2.1.0-beta.1
  (version 3, sans connexion) continuent de marcher et apparaissent comme « connexion inconnue ».
- Les connexions se rangent dans `sessions.json` (dernier accès, sur place ou par Tailscale), à côté
  de ce qui existe ; rien n'est migré ni supprimé. Se reconnecter depuis la même installation remplace
  sa session. Routes `GET /api/me/installations` et `DELETE /api/me/installations/{id}`.
- App web : feuille « Mes connexions » (nom, dernier accès, où, « Couper »). Le cache du service
  worker passe à `ostal-shell-v16`.
- App Ostal sur Mac : Fichier › « Mes connexions… » (page « ‹ Maison · Mes connexions »).
- Ostal Server : « Voir toutes les connexions » dans Réglages › Comptes, avec « Couper », et les
  connexions de chaque personne dans sa fiche.
- Le serveur donne au client ses adresses Tailscale directes après la connexion (même certificat,
  rien de nouveau à approuver) ; l'app Mac revient sur l'adresse de la maison dès qu'elle répond de
  nouveau.

### Découverte du serveur (multi-comptes, étape 2)

- Ostal Server s'annonce sur le réseau de la maison (Bonjour, service `_ostal._tcp`, nom du Mac,
  adresses privées seulement, version du protocole et empreinte du certificat en TXT), par l'API mDNS
  de `matc` : ni nouvelle caisse, ni sous-processus. Jamais d'annonce sur la boucle locale (démo,
  essais) ; « au revoir » envoyé à l'arrêt.
- App Mac : à la première ouverture, « Ostal Server trouvé » (nom du Mac, rien à taper) ;
  « Saisir une adresse à la main » en secours. Le certificat se confirme comme avant, par son
  empreinte. Mes connexions : carte « Comment ce Mac joint la maison » (réseau de la maison,
  Tailscale, détails, « Chercher à nouveau »).

### Comptes nominatifs (multi-comptes, étape 1)

- Serveur : plusieurs comptes, un par personne du foyer (`comptes.json` : identifiant, nom affiché,
  mot de passe haché argon2id, rôle administrateur pour tous en V1, actif ou désactivé). Au premier
  démarrage, l'ancien compte unique devient le premier utilisateur, avec le même identifiant
  interne : ses sessions, ses raccourcis et les anciens clients continuent de marcher. Les anciens
  fichiers (`compte.json`, `sessions.json`) restent en place.
- Sessions rattachées à leur utilisateur (32 au plus par personne). Un nouveau mot de passe ou une
  désactivation coupe tout de suite les sessions de ce compte, et d'elles seules, même serveur ouvert.
- Limiteur d'échecs de connexion aussi par identifiant, en plus de l'adresse.
- Ligne de commande : `ostal-server user add | list | passwd | disable | enable` (`create-account`
  reste, pour le premier compte).
- Ostal Server : Réglages › Comptes (liste, « Ajouter un compte », fiche d'un compte : nouveau mot de
  passe, désactiver ou réactiver). « Remplacer le compte » disparaît : le serveur ne redémarre plus.

### Refonte (préversion, finitions)

- App web : le plan de la maison est affiné (`plan.js` et ses tests).
- Notifications et caméra injoignable : le serveur (« Ostal Server ») signale mieux une caméra qui ne
  répond plus (`cameras.rs`, `cameras_ui.rs`, page des caméras).
- Intégration : formatage, clippy (`-D warnings`), tests Rust et tests node au vert.

### Refonte (préversion, itération 3)

- Intégration : formatage, clippy (`-D warnings`), tests Rust et tests node repris sur les trois
  surfaces ; le cache du service worker de l'app web est à `ostal-shell-v15` (tests du serveur
  alignés).
- Préversion : la version n'est toujours pas incrémentée.

### Refonte (préversion, itération 2)

- Intégration : formatage, clippy et tests repris sur les trois surfaces ; le cache du service worker
  de l'app web passe à `ostal-shell-v14` (tests du serveur alignés).
- Préversion : la version n'est toujours pas incrémentée.

### Refonte (préversion, itération 1)

- **Refonte complète selon la nouvelle charte**, sur les trois surfaces à la fois : app web,
  fenêtre du serveur (« Ostal Server ») et app de bureau. Socle commun : jetons de design, thème
  clair et sombre, phrase d'état, raccourcis Nuit et Vacances, widget.
- **Tailles de fenêtre fixes** : app de bureau 1280×800, fenêtre du serveur 640×700.
- **Fenêtre du serveur** : écrans Caméras, formulaire de caméra, Descriptions, Notifications,
  Raccourcis, Réglages et Confirmer (nouveau module de confirmation).
- **App de bureau** : nouvelle coquille (`shell`), caméras, appareils, règles, capteurs,
  thermomètre et lecteur remis à la charte.
- **App web** : tuiles, plan, températures, notifications push, manifeste et service worker mis à
  jour ; tests node ajoutés pour les tuiles.
- Documentation mise à jour (web, serveur, plan, utilisation, automatisations, installation).
- Préversion : la version n'est pas incrémentée.

### Modifié

- **Nouvelle palette « Nuit et Lueur »**, celle du logo Seuil, dans l'app de bureau, l'app web et
  la fenêtre du serveur : neutres légèrement bleutés, texte Nuit (`#10232d`) en clair, fond nuit
  profonde en sombre. Nouveaux tokens `lueur`, `on_lueur` et `lueur_text` : une lampe allumée et
  le mode **Présent** (pastille du mode) prennent la Lueur (`#f5b33f`). L'alerte (`warn`) passe à
  un orange plus rouge (`#b4500e`), pour ne plus se confondre avec une lampe allumée : Lueur veut
  dire « allumé », jamais « attention ». L'échelle de température ne change pas. Tous les textes
  gardent un contraste d'au moins 4,5 (testé).

### Ajouté

- **Logotype Ostal** : le logo Seuil et le mot « Ostal » en Outfit SemiBold, en tracés, en
  variantes claire et sombre (`assets/logo/ostal-logotype-*.svg`). Il apparaît en haut du README et
  sur l'écran de connexion de l'app web.
- **Chaque changement de mode dit d'où il vient** : raccourci iPhone (jeton de mode), app web, app
  de bureau, fenêtre du serveur, automatisation (avec le nom de la règle) ou autre. Le journal du
  serveur et celui de l'app de bureau l'écrivent (« Mode : Absent (raccourci iPhone) ») ; l'app web
  montre une notification brève quand le mode change ailleurs ; une règle « Quand le mode
  devient… » peut l'écrire dans sa notification avec la nouvelle variable `{source}`. Protocole
  compatible : `mode_changed` et `PUT /api/mode` gagnent un champ facultatif `source`, que les
  anciens clients ignorent ; un client ne peut annoncer que ce que son jeton permet.

## [2.0.0] - 2026-11-21

### Modifié

- **Matter Home s'appelle désormais Ostal.** L'application de bureau devient « Ostal »
  (`dev.ostal.app`), l'application de la barre de menus « Ostal Server » (`dev.ostal.server`),
  avec un nouveau logo, « Seuil » (une arche ouverte et un point allumé), y compris dans la
  barre de menus et pour l'app web. Le mot « Matter » ne désigne plus que le protocole.
  Binaires `ostal`, `ostal-server`, `ostal-server-app` ; variables `OSTAL_*` (au lieu de
  `MATTER_HOME_*`) ; sauvegardes `.ostal` ; fichiers de version `Ostal-<version>-<arch>.dmg`,
  `OstalServer-<version>-universal.dmg` et `ostal-server-<version>-macos.tar.gz` ; widget
  Scriptable `ostal.js` ; étiquette de fabric « Ostal Server » (réécrite une fois sur chaque
  appareil).
- **Rien n'est perdu au passage** : au premier lancement, Ostal Server **copie** le dossier de
  données de Matter Home (`dev.matter-home-desktop.MatterHomeDesktop` →
  `dev.ostal.OstalServer`), vérifie la copie et garde l'ancien dossier comme sauvegarde ; même
  identité Matter, aucun appareil à réappairer. Dans l'ancien dossier, seul `controller.json`
  est renommé (`controller.json.copie-vers-ostal`, réversible) : l'ancienne application rouverte
  par erreur ne repart pas avec la même fabric. L'application de bureau reprend de même sa
  connexion (`dev.ostal.OstalClient`), Ostal Server le réglage « ouverture à la connexion » (son
  agent remplace celui de Matter Home, qui est retiré). Les sauvegardes `.matterhome`
  s'importent toujours ; l'app web garde sa session et ses réglages. Voir
  [Données](docs/donnees.md#après-le-renommage-de-matter-home-en-ostal).
- **À faire après la mise à jour** : quitter Matter Home Server (tant qu'il tourne, Ostal
  Server refuse de démarrer et le dit), installer Ostal et Ostal Server depuis les DMG, ouvrir
  Ostal Server une fois, puis supprimer « Matter Home Server » et « Matter Home Desktop » du
  dossier Applications. Nouvel identifiant d'application : macOS redemande les autorisations
  (notifications, pare-feu, réseau local selon la version) et signale le nouvel élément ouvert
  à la connexion. Sur l'iPhone, l'adresse ne change pas : pour voir le nouveau nom et le
  nouveau logo, retirez l'app web de l'écran d'accueil puis ajoutez-la de nouveau (réabonnez
  ensuite l'appareil aux notifications), et réinstallez widget et raccourcis depuis l'app web
  si vous voulez qu'ils s'appellent Ostal (les anciens continuent de marcher). Pour le service
  installé au Terminal, `install.sh` remplace l'ancien service.

### Corrigé

- Ostal (application de bureau) : le Dock montre de nouveau l'icône de l'application au lieu
  du logo d'egui une fois l'application ouverte.

## [1.4.0] - 2026-11-21

### Ajouté

- **Raccourcis de mode en un geste** : dans l'app web, Widgets et raccourcis › « Installer les
  raccourcis » crée un nouveau jeton de mode et prépare « Mode absent » et « Mode present » avec
  l'adresse en .ts.net et le jeton écrits dedans, signés sur le Mac (`shortcuts sign`) : plus aucune
  question à l'import. Liens imprévisibles, en mémoire, valables 5 minutes. Si la signature échoue
  ou si la page est fermée avant la fin, l'ancien jeton reste valable. Une préparation à la fois
  (`409 busy` sinon, nouveau code d'erreur `busy`) ; l'adresse doit être celle de ce Mac.
- **Jeton de lecture** (`serveur/jeton-lecture.json`) pour le widget Scriptable : il n'ouvre que
  `GET /api/state` et `GET /api/events` (401 partout ailleurs, WebSocket et caméras compris).
  « Installer le widget » le crée et copie le script déjà rempli (adresse et jeton).
- Révocation de chaque jeton depuis l'app web ; état du jeton de lecture et bouton « Révoquer » dans
  la fenêtre du serveur (onglet Connexion).

### Modifié

- Les raccourcis s'appellent **« Mode absent »** et **« Mode present »** (sans accent) : le widget ne
  trouvait pas « Mode présent », iOS enregistrant l'accent du nom de fichier autrement. Supprimez les
  anciens raccourcis avant d'installer les nouveaux.
- Le widget Scriptable n'a plus de connexion par mot de passe ni de jeton de session gardé dans le
  trousseau ; sur un jeton révoqué, il affiche « Jeton révoqué : recopie le widget depuis l'app web ».
- Les raccourcis génériques (`/app/raccourcis/mode-absent.shortcut`, `mode-present.shortcut`) et le
  script vierge (`/app/raccourcis/matter-home.js`) ne sont plus servis. Service worker en version 9.

## [1.3.2] - 2026-11-20

### Corrigé

- Widget Scriptable : la connexion était redemandée sans fin (« Session expirée » juste après
  « Connecté ») : l'en-tête `Authorization` n'était pas envoyé, Scriptable ignorant les en-têtes
  ajoutés un par un.

## [1.3.1] - 2026-11-20

### Ajouté

- **Widgets et raccourcis** dans l'app web (Appareils › Widgets et raccourcis) : deux raccourcis
  Apple signés (« Mode absent », « Mode présent ») et le script du widget
  Scriptable, à installer depuis l'iPhone. La page affiche l'adresse de la maison (`location.origin`,
  avec « Copier »), explique le jeton de mode (onglet Connexion › Créer le code secret) et copie le
  script. Trois fichiers intégrés au binaire sous `/app/raccourcis/`, servis sans jeton (aucun
  secret dedans), avec le nom de fichier exact dans `Content-Disposition`. Aucune route d'API
  nouvelle. Service worker en version 8 (il
  ne garde pas les raccourcis). Voir `docs/web-app.md`.

## [1.3.0] - 2026-11-19

### Ajouté

- **Notifications sur iPhone et iPad** (ticket n° 17) : l'app web ajoutée à l'écran d'accueil
  (iOS 16.4 ou plus, adresse `.ts.net`) reçoit des alertes **même fermée**, par le web push standard
  (VAPID, message chiffré de bout en bout `aes128gcm`, RFC 8291 et 8292, avec `ring` déjà présent :
  aucune dépendance nouvelle). Quatre catégories, à cocher par appareil : actions « Notifier » des
  règles, **passages détectés** sur une caméra en Surveillance (un message par passage, avec sa
  description si elle est attendue ; le toucher ouvre la fiche de l'événement), **pile faible**
  (sous 15 %, une fois jusqu'à 20 %) et **appareil injoignable** depuis 10 minutes. Réglages dans
  l'app web (Appareils › Notifications : activer, essai, catégories, appareils abonnés révocables)
  et dans la fenêtre du serveur (onglet Connexion : interrupteur général, révocation). Envoi par le `curl` du système
  vers les seuls services de push connus (Apple, Google, Mozilla, Microsoft) ; jamais d'adresse, de
  mot de passe de caméra ni d'identifiant d'appareil brut dans le texte. Clé VAPID et abonnements
  dans `serveur/` (0600), jamais exportés. Nouvelles routes `/api/push…` (protocole inchangé,
  version 3) ; service worker de l'app web en version 7. Voir `docs/notifications.md`.

### Modifié

- **Client : les clips des événements se lisent dans l'application** (ticket n° 22). « Lire le clip »
  ne télécharge plus le fichier pour l'ouvrir dans QuickTime : le clip se lit sous l'événement, avec
  lecture / pause, barre de progression (on peut se déplacer dans le clip), temps écoulé et durée
  totale, boucle facultative, image à la largeur du panneau. Un démultiplexeur MP4 minimal lit le
  fichier du serveur et le décodeur VideoToolbox des flux en direct fait le reste, dans un fil à
  part : l'interface ne se bloque pas, les images sont montrées aux instants du MP4, et seules
  quelques images décodées sont gardées en mémoire. Un clip illisible ou un décodeur en échec
  affiche un message dans le panneau. « Ouvrir dans QuickTime » reste disponible. Aucune dépendance
  nouvelle.
- **Serveur : l'application de la barre de menus est réorganisée** (ticket n° 21). Le menu répond
  d'abord à « est-ce que tout va bien ? » : un titre (« Tout va bien », « 1 point à regarder »,
  « Le serveur est à l'arrêt »), une ligne par sujet (appareils, caméras et détection, accès à
  distance) et une seule action quand quelque chose ne va pas. L'icône gagne une forme « un point
  est à regarder » (maison avec une pastille). La fenêtre passe à cinq onglets, **Vue d'ensemble**,
  **Appareils**, **Caméras**, **Connexion**, **Réglages**, avec le même aspect que le client
  (tokens partagés). Les tâches rares sont guidées pas à pas : première installation en trois
  étapes, connecter un ordinateur, iPhone hors de la maison (Tailscale), changement de mode par
  Raccourcis, clé Anthropic, ajout d'un appareil. Vocabulaire revu (« accès à distance », « code de
  vérification », « code secret »). Rien n'est supprimé : copier l'adresse et l'empreinte, l'accès
  web, le journal, le lancement à l'ouverture de session et la version quittent le menu pour la
  fenêtre. Le comportement du serveur ne change pas. Détail : `docs/ux-serveur.md`.

## [1.2.1] - 2026-11-18

### Modifié

- **Client, macOS : barre de menus du Mac** (ticket n° 20). Le menu **Fichier** (Exporter mes
  données…, Importer des données…, Se déconnecter) quitte la fenêtre pour la barre de menus en haut
  de l'écran, avec le menu de l'application (À propos, Masquer, Quitter ⌘Q), **Édition** (Annuler,
  Couper, Copier, Coller, Tout sélectionner) et **Fenêtre** (Réduire ⌘M, Zoom). Les éléments de
  Fichier sont grisés comme avant (pas de connexion). Mêmes fonctions qu'avant, déclenchées depuis
  le menu natif (AppKit via objc2, aucune dépendance nouvelle). Les autres systèmes gardent le menu
  dans la fenêtre.

### Corrigé

- **Éditeur de règles** : le menu « Quand » ne propose plus « Inconnu (version plus récente du
  serveur) », que le serveur refusait avec un message vague. Une règle qui contient déjà un
  déclencheur, une condition ou une action d'une version plus récente du serveur reste un brouillon
  local, avec un message clair, au lieu d'être envoyée.

## [1.2.0] - 2026-11-18

### Ajouté

- **Descriptions des événements** (ticket n° 19) : une phrase en français (200 caractères au plus) et
  un niveau de menace (0 normal, 1 suspect, 2 critique) par événement de détection, comme la revue GenAI
  de Frigate, avec l'API Anthropic et la clé de l'utilisateur. **Désactivé par défaut.** Seule la capture
  JPEG (côté long 1 024 px au plus) part, avec le nom de la caméra et les classes : jamais le flux. Modèle
  au choix (Haiku 5.5, Sonnet 5.5, **Opus 5.5** par défaut, coût indiqué), caméras (toutes, extérieures,
  liste), classes, plafond quotidien (200 par défaut), « dès l'ouverture » facultatif (fenêtre du serveur,
  « Descriptions des événements… »). Appel HTTPS par `curl` (clé par l'entrée standard, jamais en
  argument), sortie structurée, un nouvel essai sur 429 / 5xx / réseau (`retry-after`), refus du modèle
  enregistré comme « description indisponible », file bornée et fil dédié (rien ne bloque l'analyse). La clé
  est dans `serveur/descriptions.json` (0600), jamais réaffichée ni journalisée, **jamais exportée** dans
  une sauvegarde. Champs facultatifs `description` et `niveau` de l'événement `detection` (protocole 3,
  nouvel envoi à l'arrivée), affichés dans l'app web et le client de bureau ; variables `{description}` et
  `{niveau}` des notifications et webhooks (la règle attend la description). Voir
  [docs/descriptions.md](docs/descriptions.md) (ce qui part, coûts, limite de dépense, désactivation).

- **Détection de personnes, d'animaux et de véhicules** (ticket n° 18) sur les caméras en **Surveillance**
  dans le mode actuel, sans enregistrement continu. Une seule session RTSP par caméra, **partagée** avec
  le direct et les vignettes (le registre des sessions est maintenant tenu par le hub) ; aucune connexion
  pour une caméra Éteinte ou en Diffusion. Pré-enregistrement des ~10 dernières secondes de H.264 brut en
  mémoire ; mouvement sur 2 images décodées par seconde (VideoToolbox décode tout mais ne convertit que
  celles-là) ; puis le modèle sur les images en mouvement : **ONNX Runtime + CoreML** par la caisse `ort`
  en chargement dynamique (rien de lié à la compilation ; `libonnxruntime.dylib` et les modèles sont
  embarqués dans l'application du serveur, `<données>/models/` reste un recours pour les utilisateurs
  avancés, voir [docs/detection.md](docs/detection.md)), YOLOX (sortie brute de la grille)
  et YOLOv8/YOLO11 reconnus, repli sur un petit modèle processeur (`detector-cpu.onnx`). Sans modèle : la
  détection est désactivée et le dit. Un passage = un événement (8 s sans détection le ferment) : fiche,
  capture JPEG et clip **MP4 sans réencodage** (avant + passage + après), dans `<données>/events/`, 7 jours
  et 2 Go au plus (réglable, `detection.json`), nettoyés au démarrage et toutes les heures ; pas dans la
  sauvegarde `.matterhome` (gardés à l'import). Classes, score minimal, zones et masques par caméra
  (fenêtre « Caméras… » du serveur, section « Détection », qui montre aussi le moteur et les caméras
  analysées). Pause de 30 s avec une ligne au journal si l'analyse ne suit plus.
- **Événements dans les clients** : `WireEvent::Detection` (`detection`) et les routes
  `GET /api/events`, `GET|DELETE /api/events/{id}`, `GET /api/events/{id}/snapshot`,
  `GET /api/events/{id}/clip` (avec `Range`), ajoutés **dans le protocole 3**. App web : liste
  « Événements » sous les caméras, capture et lecture du clip (cache du service worker en `v5`, la politique
  de sécurité autorise `media-src blob:` pour ce seul usage). Client de bureau : colonne « Événements » à
  côté de la mosaïque, le clip s'ouvre dans le lecteur du Mac.
- **Détection embarquée** : `Matter Home Server.app` contient les modèles YOLOX-s et YOLOX-nano
  (Apache-2.0) et ONNX Runtime 1.23.2 (MIT, roues PyPI officielles x86_64 et arm64 réunies, macOS 13
  minimum pour la détection), avec leurs licences (`Contents/Resources/licences`) :
  rien à installer. Ils sont téléchargés à la construction (`scripts/bundle-server-app.sh
  --with-detection`) et vérifiés par empreinte SHA-256 épinglée (`scripts/detection-assets.sha256`).
  Objets suivis d'une image à l'autre (un objet immobile depuis 10 s ne compte plus), détecteur
  lancé seulement s'il y a du mouvement, passage coupé à 2 minutes, événement annoncé « en cours »
  dès la première détection puis complété ; pause par caméra si l'analyse ne suit plus ou si le Mac
  chauffe ; pas de clip sur un disque presque plein.
- **Règles d'un serveur plus récent** : `Trigger`, `Condition` et `Action` ont une variante de repli
  (`Unknown`), refusée à l'enregistrement.
- **Automatisations** : « Quand une caméra détecte… » (`Trigger::Detection`, une caméra ou toutes, une ou
  plusieurs classes), avec `{appareil}` = la caméra et `{valeur}` = la classe ; utilisable avec « Seulement
  si le mode est… ».

- **Mode global de la maison** (ticket n° 8) : **Présent**, **Absent**, **Nuit** ou **Vacances** (Présent
  par défaut), tenu par le serveur (`mode.json`, atomique, droits 0600, inclus dans la sauvegarde
  `.matterhome`) et le même pour tous les clients. **Protocole en version 3** (les règles de mode n'ont pas
  de repli : un client 1.1.0 est refusé en 426 « version incompatible » au lieu de boucler sur une
  lecture impossible) : champ `mode` dans l'état complet (le sélecteur reste caché s'il manque),
  événement `mode_changed`, route `PUT /api/mode`. Une sauvegarde faite avec cette version est refusée
  par un serveur 1.1.0. Redemander le mode
  actuel ne change rien. Il se choisit dans la barre du haut du client de bureau, par la pastille « Mode : … »
  de l'app web (cache du service worker en `v4`), et par le sous-menu « Mode » de la barre de menus du serveur.
  Il apparaît au journal. Voir [docs/modes.md](docs/modes.md).
- **Jeton de mode pour Raccourcis (iPhone)** : un secret à part, généré par le serveur (fenêtre du serveur,
  affiché une seule fois, régénérable, révocable), qui ne sert **qu'à** `PUT /api/mode` (toute autre route le
  refuse en 401). Seule son empreinte SHA-256 est gardée (`serveur/jeton-mode.json`, 0600, jamais exportée),
  il n'est jamais journalisé, et il est vérifié en premier : un bon jeton n'est jamais refusé, un mauvais reçoit 401 après 250 ms
  (pas de blocage par adresse, qui aurait été partagé derrière `tailscale serve`).
  Guide pas à pas « Changer de mode automatiquement avec Raccourcis sur iPhone ».
- **Caméras selon le mode** : chaque caméra a un **emplacement** (Intérieure ou Extérieure) et un comportement par
  mode (**Éteinte**, **Diffusion**, **Surveillance**), réglés dans la fenêtre « Caméras… » du serveur ; choisir
  l'emplacement pré-remplit le tableau (Extérieure : Diffusion en Présent, Surveillance sinon ; Intérieure :
  Éteinte en Présent et Nuit, Surveillance en Absent et Vacances), modifiable ensuite. Pour une caméra éteinte,
  le serveur refuse le direct et l'image fixe (503 `unavailable`, « caméra éteinte en mode … ») et ferme les
  lectures en cours au changement de mode ; les clients n'ouvrent rien. « Surveillance » se comporte comme
  « Diffusion » (la détection viendra plus tard). Éteinte veut dire **aucune connexion** : plus de vérification de
  joignabilité non plus, l'état affiché est « Éteinte » (nouvel état `off`). Les caméras déjà enregistrées
  deviennent **Extérieures** : rien ne change pour elles.
- **Automatisations** : déclencheur « Le mode de la maison change » (`Trigger::Mode`), condition « le mode est … »
  (`Condition::Mode`, un ou plusieurs modes) et action « Changer le mode de la maison » (`Action::SetMode`, par
  exemple « à 23:00, passer en Nuit »). Une règle de mode qui change le mode garde un délai d'au moins 10 s :
  deux règles qui se renvoient le mode ne bouclent pas.

### Corrigé

- **Détection** : à l'arrêt propre du serveur, les passages en cours sont clos et écrits (attente de 3 s
  au plus) au lieu de rester « en cours » ; au démarrage, tout événement resté « en cours » est clos quel
  que soit son âge ; la vignette d'un passage en cours est rafraîchie à chaque mise à jour (client de
  bureau et app web, cache du service worker en `v6`) ; `models/detector.json` ne s'applique plus qu'à un
  modèle pris dans `<données>/models/` (jamais à un modèle embarqué) et le journal dit quelle
  configuration est prise.

## [1.1.0] - 2026-11-17

### Ajouté

- **App web : le plan de la maison en lecture** (ticket n° 15). Nouvel onglet « Plan » : les pièces dessinées en SVG (teintées selon leur température moyenne), les appareils placés dessus avec leur état en direct (allumé, éteint, température, ouvert, fermé, injoignable), les caméras et leur champ. Un tap sur un appareil ouvre la même feuille de détail que la page Appareils, avec ses commandes. Zoom au pincement (molette et boutons « + » « − » aussi), déplacement au doigt, bouton « Recentrer », un choix d'étage s'il y en a plusieurs. Le plan arrive déjà par le WebSocket (snapshot et `plan_changed`) : aucune nouvelle route. Pas d'édition (elle reste dans l'application de bureau).

### Modifié

- Écran Appareils (et plan) : le détail d'un appareil s'ouvre dans un panneau à droite, redimensionnable, à côté de la grille de tuiles, au lieu d'une fenêtre modale centrée. La tuile choisie est mise en évidence ; un clic sur une autre tuile change l'appareil, « Fermer » ou Échap referment le panneau. Sur une fenêtre étroite (moins de 800 px), le panneau prend toute la largeur à la place de la grille.

## [1.0.1] - 2026-11-17

### Modifié

- Capteurs sur pile : le rapport de vie de la souscription est demandé toutes les 15 min au plus (au lieu de 5 min), et le minimum passe à 60 s quand le nœud ne suit que des mesures lentes (température, humidité, pression, éclairement, niveau de pile), pour économiser les piles.

## [1.0.0] - 2026-11-13

Version 1 : l'application est séparée en deux parties, **sans aucun cloud**. Le **serveur**
tourne en continu sur un Mac du réseau local (service launchd, sans fenêtre) : il pilote les
appareils Matter, exécute les automatisations et garde les données. Le **client** (l'application
de bureau) affiche et commande, sans stocker de données. Reprise des données de la v0.2.1 sans
réappairer un seul appareil : [docs/migration.md](docs/migration.md). Installation du serveur :
[docs/installation-serveur.md](docs/installation-serveur.md).

### Ajouté

- **Image fixe des caméras** (ticket n° 12). `GET /api/cameras/{id}/snapshot` rend un JPEG récent,
  fabriqué en Rust pur (décodage VideoToolbox, encodage `jpeg-encoder`, sans FFmpeg). Cache partagé
  de 15 s entre tous les clients, une seule capture à la fois par caméra, délai de 12 s ; si la
  caméra est déjà regardée la capture se joint à la session en cours, sinon elle ouvre une session
  courte (attend une image clé puis ferme) en respectant le registre des spectateurs et le verrou de
  la caméra (jamais pendant un test). Le client de bureau et l'app web affichent cette image,
  rafraîchie toutes les 20 s, dans les vignettes qui ne lisent pas de flux (pas de flux réduit, ou
  au-delà de 4 flux). La CSP de l'app web ne change pas (l'image passe par `createImageBitmap`, pas
  par une URL `blob:`). Protocole toujours en version 2. Voir [docs/protocole.md](docs/protocole.md).
- **Accès à distance via Tailscale** (ticket n° 14). Le client de bureau accepte **plusieurs
  adresses par serveur** (champ « Adresse à distance » de l'écran de connexion, `alt_urls` dans
  `connexion.json`, `alt_urls` écrit après une connexion réussie) : il prend la première qui
  répond (empreinte du serveur, ou certificat public pour `https://nom.ts.net/`), la maison d'abord, et bascule seul à la reconnexion. « à distance » est indiqué
  dans la barre d'état ; les caméras restent sur le flux réduit par défaut, avec un rappel si
  « Haute » est choisie. **Certificats** : l'épinglage par empreinte ignore le nom (accès direct
  `nom.ts.net:8443`) ; une adresse `https://nom.ts.net/` (port 443, `tailscale serve`) est
  validée par la chaîne de confiance publique (nouvelle dépendance `webpki-roots`), sans
  épinglage (vérifiée par le nom, pas par l'empreinte du serveur) ; tout autre certificat
  invalide reste refusé. README : section « Accès à
  distance », et [docs/acces-distant.md](docs/acces-distant.md).
- **App web : refonte du style et des pages** (ticket n° 15). Style « tableau de bord » : coins
  carrés, marges minimales, tuiles jointives séparées par un trait de 1 px (variables `--web-*`
  dans `app.css`, `design/tokens.css` inchangé). **Appareils** : la pastille de température est
  à côté du nom de la pièce, et les pièces circulent en blocs (CSS grid) de 320 à 2560 px.
  **Températures** : tous les capteurs sur un seul graphique SVG (une couleur stable par
  capteur), durée 1 h / 24 h / 1 semaine, légende avec case à cocher (mémorisée), valeur
  actuelle, minimum et maximum, et curseur au survol ou au toucher. **Caméras** : plus de feuille
  modale ; un clic passe la vignette en plein écran (flux principal, retour au flux réduit en
  sortant), avec repli en plein écran CSS sur iPhone.
- **Accès web par Tailscale depuis le menu de Matter Home Server** : une case « Accès web
  (Tailscale) » active ou coupe `tailscale serve` pour le port du serveur, sans Terminal (jamais
  `funnel`). Elle se grise avec la raison quand Tailscale n'est pas installé ou déconnecté, ou
  quand un autre `serve` occupe déjà le port 443 (il n'est jamais écrasé) ; si Serve n'est pas
  autorisé sur le tailnet, un élément ouvre le lien d'autorisation. Actif, le menu propose
  d'ouvrir ou de copier `https://<nom>.ts.net/app/`. Voir [docs/web-app.md](docs/web-app.md).
- **Version dans le menu de Matter Home Server** : une ligne « Matter Home Server 1.0.0-rc.7 » en
  haut du menu. Le nom complet vient de `MATTER_HOME_VERSION`, posée par la CI sur un tag ; un
  build local affiche « 1.0.0 (dev) ».
- **Client de bureau : l'adresse du serveur dans la barre du haut** (« ● mac.ts.net:8443 · 1.0.0 »),
  tronquée par « … » si elle est longue (infobulle avec l'adresse complète). Un clic ouvre un petit
  menu : « Copier l'adresse » et « Se déconnecter / changer de serveur ».
- **App web mobile (PWA)** (ticket n° 15). Le serveur sert `/app/` : appareils en tuiles par pièce
  (tap sur une lumière ou un volet, appui long pour le détail), courbes de température sur 24 h,
  caméras en direct (WebCodecs), barre d'onglets iOS, thème clair ou sombre, installable. Fichiers
  intégrés au binaire, sans framework ni build ; couleurs et tailles de `design/tokens.css`. La
  coquille se sert sans jeton, avec une CSP stricte et sans CORS ; le WebSocket d'un navigateur
  s'authentifie par sous-protocole (`bearer.<jeton>`), jamais par l'URL. Le protocole reste en
  version 2 et le client de bureau ne change pas. Voir [docs/web-app.md](docs/web-app.md).
- **Caméras RTSP, 1/5 : les ajouter depuis le serveur** (ticket n° 4). Le menu de **Matter Home
  Server** gagne **« Caméras… »** : une fenêtre pour ajouter, modifier et supprimer des caméras
  (nom, adresse du flux principal, adresse du flux réduit facultative, identifiant, mot de passe)
  et un bouton **Tester**, qui se connecte à la caméra (un `DESCRIBE`, jamais de flux) et dit le
  codec et la résolution, ou une erreur compréhensible (caméra éteinte, mot de passe refusé,
  mauvaise adresse de flux). On peut coller `rtsp://identifiant:mot-de-passe@adresse/…` : les
  identifiants sont rangés dans leurs champs. Le serveur vérifie ensuite chaque caméra environ une
  fois par minute, sans garder de connexion ouverte, et le client voit pour chacune « joignable »
  ou « injoignable ». Une caméra qui ne répond pas n'a aucun effet sur les appareils Matter.
  Bibliothèque RTSP : [`retina`](https://docs.rs/retina) (Rust pur, MIT ou Apache-2.0).
- **Le mot de passe d'une caméra ne quitte jamais le serveur** : le client ne reçoit que
  l'identifiant, le nom, l'état et le codec, jamais l'adresse RTSP ni le mot de passe (`GET
  /api/cameras`, l'état complet et l'événement `cameras_changed`), et aucune route de l'API ne
  les modifie. Ils sont dans `cameras.json` (droits 0600, écriture atomique), masqués dans
  `Debug`, jamais dans les journaux. Ils sont **inclus en clair dans la sauvegarde `.matterhome`**,
  comme les clés de la maison : la fenêtre « Caméras… » et le message d'export du client le disent.
  L'export puis l'import conservent les caméras. Détails dans `docs/protocole.md`.
- Mode démo : trois caméras fictives (une injoignable, une sans flux réduit) pour essayer la
  fenêtre et les clients sans caméra ni trafic réseau.
- **Portes et fenêtres sur le plan** : un capteur d'ouverture s'affiche comme une porte ou une
  fenêtre, **ouverte ou fermée** (porte fermée, porte entrouverte avec son arc, fenêtre à
  croisillon, fenêtre aux battants ouverts), dessinée sur le plan. Seul l'état ouvert ressort (disque
  orange) ; sans mesure, une icône neutre. Matter ne distingue pas une porte d'une fenêtre : le
  réglage **« Porte / Fenêtre »** est dans l'inspecteur du plan (porte par défaut ; une fenêtre déjà
  choisie par son pictogramme le reste). Les plans existants s'ouvrent tels quels.
- **« Hors ligne depuis 14:02 »** : une caméra injoignable dit depuis quand, sur sa vignette, dans la
  vue en grand, au survol du plan et dans le lecteur (« depuis hier 22:15 », ou la date si c'est plus
  ancien). Le serveur note l'heure quand la caméra devient injoignable (après 2 échecs d'affilée) et
  la garde jusqu'au retour en ligne.
- **Caméras, 2/5 : le direct dans le client** (ticket n° 5). Le serveur relaie le H.264 de la
  caméra **sans le transcoder**. Une seule connexion à la caméra sert tous les spectateurs **d'un
  même flux** (la session est partagée par caméra et par type de flux, réduit ou principal) ; elle
  se ferme 5 s après le départ du dernier. Le client décode avec VideoToolbox. Le lecteur propose
  le flux réduit ou le flux principal, des messages d'erreur en français et une reprise
  automatique. Les journaux de `retina` sont coupés par défaut, parce qu'ils écrivaient les
  adresses des caméras.
- **Caméras, 3/5 : sur le plan** (ticket n° 6). Les caméras se placent et s'orientent sur le plan.
  Chacune montre son champ filmé en **cône ou en rectangle**, avec un angle et une portée
  réglables ; la rotation est enregistrée avec le plan. Le plan indique l'état de chaque caméra
  (en ligne, injoignable, inconnu), et un clic ouvre le direct dans une fenêtre. Les plans
  enregistrés avant cette version s'ouvrent tels quels : rotation 0, angle 90° et portée 3 m.
- **Caméras, 4/5 : la page Caméras** (ticket n° 7). Un nouvel onglet liste toutes les caméras par
  pièce, avec leur état et un aperçu sur le flux réduit. Un clic ouvre la caméra en grand, avec la
  possibilité de passer au flux principal. Au plus **4 caméras** lisent en même temps (une Aqara
  G100 ne tolère qu'environ deux canaux RTSP) ; les autres montrent une image d'attente. Fermer la
  fenêtre du plan ou quitter la page coupe le flux au bout de quelques secondes, et deux endroits
  qui montrent la même caméra sur le même flux partagent une seule session côté serveur (une par
  caméra et par flux). La mosaïque ne lit jamais le flux principal ; après une reconnexion, les
  lecteurs repartent d'eux-mêmes.

- **Onglet Températures** (ticket n° 3) : toutes les températures sur **un seul graphique**, une
  courbe de couleur par thermomètre, nommée d'après l'appareil et sa pièce sur le plan, pour
  comparer les pièces et vérifier le réglage de la chaudière. Période au choix : **1 h, 24 h ou
  1 semaine**. Légende cliquable (masquer ou afficher une courbe, avec la température actuelle),
  et au survol l'heure et la valeur de chaque courbe à cet instant. Les courbes sont coupées là où
  il manque des mesures (capteur injoignable, piles vides), jamais reliées à travers un trou. Les
  nouvelles mesures s'ajoutent en direct. Option `--temperatures` (avec `--period 1h|24h|1w`) pour ouvrir directement la page.
  La fiche d'un thermomètre gagne aussi la fenêtre « 24 h ».
- **Historique réduit par tranches** : `GET /api/devices/{id}/history` accepte `buckets=N` (au plus
  2 000). La fenêtre est découpée en N tranches et chaque grandeur garde le **minimum et le
  maximum** de chaque tranche, avant la limite de points. Une semaine d'un capteur qui rapporte
  toutes les 10 s (environ 60 000 mesures) tient ainsi en moins de 1 600 points, sans perdre les
  pointes de chauffe, au lieu de ne montrer que les derniers jours. **Compatible** : sans
  `buckets` la réponse est inchangée ; un serveur rc.4 ignore le paramètre (le client réduit alors
  lui-même et signale que la période peut être incomplète) et un client rc.4 ne l'envoie pas.
  Détails dans `docs/protocole.md`.
- Mode démo : une semaine de températures (salon, chambre avec une panne de 3 heures) est déjà
  là au démarrage, pour la page Températures.
- **Matter Home Server**, le serveur en application de la barre de menus (`crates/server-app`) :
  un DMG à glisser dans Applications, une icône en haut de l'écran (sans icône dans le Dock), toute
  la configuration dans une petite fenêtre, **jamais de Terminal ni de mot de passe
  administrateur**. Le serveur tourne dans le processus de l'application. Le menu montre l'état
  (« En marche · 12 appareils sur 13 en ligne »), les appareils injoignables, l'adresse du serveur
  et l'empreinte du certificat à copier, le journal, « Ouvrir à la connexion » et « Quitter »
  (avec confirmation). Fenêtre de première configuration : reprise d'une sauvegarde `.matterhome`
  (résumé, comparaison des identités, confirmation) ou nouvelle maison, puis compte ; mêmes gardes
  que `import`, `init` et `create-account`, désormais partagées dans la bibliothèque du serveur
  (`setup`). Démarrage direct quand l'identité et le compte existent déjà.
- **Cohabitation** : l'application ne démarre pas le serveur et l'explique si un autre serveur,
  le service launchd installé ou la v0.2.x de l'application de bureau tient les données ; une seule
  instance de l'application. Le verrou d'instance contient maintenant le numéro du processus.
- **Ouverture à la connexion** sans droits administrateur (LaunchAgent d'utilisateur, relance
  après plantage, pas de boucle), et **veille** empêchée tant que le serveur tourne
  (`caffeinate`) ; le capot fermé reste hors de portée.
- `scripts/bundle-server-app.sh` : `.app` universelle signée « ad hoc » (macOS 10.15 / 11.0
  minimum) et `MatterHomeServer-<version>-universal.dmg`, construits et publiés par la CI.
  L'archive en ligne de commande reste, comme option avancée.
- **Étiquette de fabric « Matter Home Serveur »** : le serveur l'écrit sur chaque appareil
  (commande UpdateFabricLabel), pour qu'Apple Maison l'affiche dans « Services connectés » à côté du
  numéro de fabricant « 101 ». Sans réappairage ni action : appareils déjà appairés et nouveaux,
  à la première connexion. Purement cosmétique : elle ne démarre qu'une fois la souscription
  établie (jamais en interrogation périodique ni sans souscription), dans la même tâche que la
  session (donc arrêtée avec elle, y compris quand l'appareil est oublié) ; une panique dans ce
  travail est journalisée sans toucher à la session ; elle n'influe ni sur l'état de l'appareil ni
  sur sa souscription ni sur un appairage. Les appareils sur pile sont ménagés : lecture de
  l'étiquette d'abord, écriture seulement si elle diffère (jamais si la lecture échoue), et plus
  aucun essai tant que le serveur tourne une fois l'étiquette posée ou refusée par l'appareil (tout
  statut IM, BUSY compris, vaut refus définitif : moins de trafic) ; entrée introuvable, lecture
  en échec, réponse illisible et échecs de transport sont retentés, 3 essais au total par appareil.
- **Mise en paquet** (étape 6). Chaque version publie le DMG du client et une archive du serveur,
  `matter-home-server-<version>-macos.tar.gz` : binaire universel (arm64 et x86_64), signé « ad
  hoc », compilé pour un ancien Mac (macOS 10.15 minimum pour Intel), avec `install.sh`,
  `uninstall.sh`, le gabarit du service launchd et une doc courte. `scripts/package-server.sh`
  la fabrique.
- **Service launchd** (LaunchDaemon, `dev.matter-home-desktop.server`) : démarre avec le Mac sans
  session ouverte, sous le compte de l'utilisateur qui l'installe (jamais root), relancé quand
  il sort en erreur (plantage, import appliqué, code 75) avec un délai de 30 s. `install.sh` et
  `uninstall.sh` (en français) retirent la quarantaine, demandent `sudo` seulement pour les
  gestes qui en ont besoin, valident le fichier avec `plutil -lint`, affichent l'empreinte du
  certificat, et ne règlent jamais la veille ni le pare-feu en silence : ils vérifient l'état
  quand c'est possible sans droits et affichent les commandes à lancer vous-même. Modes
  `--a-blanc` et `--prefixe` pour les essayer sans rien modifier. `uninstall.sh` ne supprime
  jamais les données sauf `--supprimer-donnees`, avec sa propre confirmation.
- Serveur : refuse de démarrer sans identité Matter (code 78, hors `--demo`) au lieu d'en créer
  une nouvelle par accident ; `--require-identity` reste accepté sans effet. Sous-commande `init`
  (installation neuve sans sauvegarde, seule façon de créer une identité). `import`, `init`,
  `create-account` et le serveur refusent de tourner en root, `--log-file` (journal en 0600 avec rotation à 5 Mo), `--version` (aussi
  sur le client).
- Import par l'API : une sauvegarde d'une autre identité (fabric) que celle du serveur est refusée
  (`identity_mismatch`, 409) sans `replace_identity=1` ; le client le dit clairement et demande une
  confirmation séparée. `install.sh` reprend le dossier de données du service installé, et
  refuse de continuer si l'application « Matter Home Desktop » (v0.2.1) est ouverte.
- `import --abandon` : renoncer à un import en attente ou interrompu ; `import --replace-identity` :
  seul moyen de remplacer une identité (fabric) différente de celle du dossier. Après une coupure
  en plein échange, `--abandon` remet les anciennes données en place.
- **Serveur : API réseau sécurisée** (étape 3 du découpage client-serveur). HTTPS (certificat
  auto-signé créé au premier lancement, empreinte SHA-256 affichée et journalisée) et
  WebSocket pour le temps réel ; compte unique créé en ligne de commande
  (`matter-home-server create-account`, mot de passe haché en argon2id, tentatives limitées),
  jetons de session stockés hachés. Le serveur tient l'état complet des appareils, le plan et
  les règles, diffuse chaque changement à tous les clients et envoie les notifications des
  règles aux clients connectés (plus de notification macOS sur le Mac du serveur). Export,
  import, historique et CSV sont servis à la demande. Protocole décrit dans
  `docs/protocole.md`.
- Options du serveur `--listen` et `--data-dir`.
- **Migration des données** (étape 5). `matter-home-server import FICHIER [--yes]` importe un
  `.matterhome` de la v0.2.1 (même identité Matter, sans réappairage), y compris dans un dossier
  vide ; il prend le verrou d'instance, affiche un résumé, puis quitte sans démarrer Matter ni le
  réseau. Les règles dont le webhook est incomplet (brouillons enregistrés par la v0.2.1) sont
  désactivées à l'import au lieu de le faire refuser, et nommées dans le résumé. Une coupure entre
  les deux renommages de l'import n'est plus suivie de la perte du dossier complet si
  `create-account` a été lancé avant la relance. Procédure : `docs/migration.md`.
- **Client branché sur le serveur** (étape 4). Écran de connexion (adresse, identifiant, mot de
  passe) ; à la première connexion l'empreinte SHA-256 du certificat est montrée puis épinglée,
  une empreinte changée est refusée sans contournement silencieux. Le client ne garde plus aucune
  donnée (seulement adresse, empreinte et jeton, en 0600, dans un dossier distinct de la v0.2.1) :
  état complet puis événements numérotés, historique lu à la demande, reconnexion automatique,
  « déconnecté » sans serveur. Appairage, volets, effacement d'historique, personnalisation, plan et
  règles (dernière modification gagnante), export `.matterhome` et CSV, import en deux temps
  (résumé puis confirmation) passent tous par le serveur ; notifications affichées dans
  l'interface.

### Modifié

- **Matter Home Server : refonte du menu et de la fenêtre Caméras** (ticket n° 16, suite du
  n° 13). **Menu** : l'état tient en une ligne (« 8 appareils en ligne » ; « 12 appareils en
  ligne, 1 injoignable » quand il en manque), un sous-menu « Connecter un client » regroupe
  l'adresse et les deux « Copier », puis « Caméras… », « Réglages… » (ex-« Compte et
  réglages… »), « Journal » (ex-« Ouvrir le journal »), « Ouvrir à la connexion » avec sa coche et
  « Quitter ». La ligne de version et la case « Accès web (Tailscale) » restent. Le menu ouvert
  n'est toujours jamais remplacé : les sous-menus se mettent à jour sur place, un changement de
  structure attend la fermeture du menu. **Liste des caméras** : une ligne par caméra (point de
  couleur et nom, seul un problème s'écrit ; le bouton « Modifier… » ouvre le formulaire), l'avertissement de
  sécurité en deux phrases en pied de fenêtre. **Formulaire** : le résultat du test sous chaque
  adresse, « Adresse de la caméra » et « Adresse pour la mosaïque (facultatif) », l'état détaillé
  de la caméra et la note « pas de flux réduit » dans le formulaire, l'aide Aqara repliable, mot
  de passe sur une ligne (« enregistré », « Changer », « Effacer »), et « Supprimer » (avec
  confirmation) dans le formulaire. Rien n'est retiré. L'app serveur utilise le design system
  partagé (`design/tokens.json`) via le crate `matter-home-theme`. L'aide de l'écran de connexion
  du client renvoie à « menu du serveur, Connecter un client ».

- **Refonte de l'interface du client, phase 1** (ticket n° 13). Nouveau design system :
  `design/tokens.json` (couleurs claires et sombres, échelle de température de 16 à 24 °C par
  paliers de 2 °C, espacements, rayons, tailles de texte) est lu par le client et le sera par la
  future app web ; `docs/design-system.md` l'explique. Le client suit le thème clair ou sombre du
  système. Une seule navigation : les onglets du haut, **Plan en premier** ; la colonne d'appairage
  permanente disparaît au profit d'un bouton **« + Ajouter »** qui ouvre l'appairage dans une
  fenêtre. L'onglet **Appareils** est en pleine largeur : une ligne par appareil (un nom, une
  valeur), rangée par pièce, le pont à part ; seuls « pile faible » et « hors ligne » sont signalés.
  Le détail (état, pile, type, nœud, dernière communication, fabricant, commandes, courbes)
  s'ouvre dans un panneau à droite au clic, jamais tout seul. Un appareil injoignable montre
  « — » et le mot « injoignable » (le même sur le plan). Rien n'est supprimé. Les autres onglets
  changent seulement de thème. `design/tokens.css` (généré, vérifié par un test) prépare l'app
  web ; `HomePlan::room_of` est la règle unique de la pièce d'un appareil.
- **Refonte de l'interface du client, phase 2** (ticket n° 13) : **Plan** et **Températures**.
  Sur le plan, chaque pièce est teintée selon la température moyenne de ses capteurs (paliers de
  2 °C, bleu à 16 °C, rouge à 24 °C), avec la valeur écrite ; un capteur injoignable ne compte pas,
  une pièce sans capteur reste grise. Caméras et volets sont plus discrets, le champ d'une caméra
  n'apparaît qu'au survol, à la sélection ou en mode Modifier. Un clic sur un appareil ouvre, à
  droite du plan, le même panneau de détail que l'onglet Appareils. Le dessin et le mode Modifier ne
  changent pas ; les couleurs du plan suivent les tokens (clair et sombre). Températures : le
  graphique prend tout l'écran, l'en-tête donne pour chaque pièce la valeur actuelle en grand avec
  le minimum et le maximum de la période (calculés par le client), des heures rondes sur l'axe, peu
  de lignes de grille, des noms de pièce courts et des couleurs de courbe issues des tokens. Un
  volet sans position n'a plus de valeur vide dans la liste (« — »). Options d'essai :
  `--edit-plan`, et `--device` combinable avec `--plan`. Le plan se recadre quand la largeur change
  (panneau de détail, fenêtre), une légende de l'échelle de température est sous le plan, les
  petites étiquettes sont sur une pastille lisible (contraste testé), les heures rondes suivent le
  changement d'heure et l'axe vertical a un repère tous les 1 ou 2 °C.
- **Écran Appareils en tuiles** : à la place d'une ligne par appareil (nom à gauche, valeur tout à
  droite sur une fenêtre large), une grille de cartes par pièce, d'environ 180 px, avec une grande
  icône d'état (ampoule allumée ou éteinte, prise, porte ou fenêtre ouverte ou fermée, volet et son
  pourcentage, thermomètre, télécommande), le nom et la valeur en grand. L'en-tête de pièce porte
  l'étage et la température moyenne, teintée comme sur le plan. Les pièces se rangent côte à côte
  (blocs de 3 ou 4 colonnes au plus). Un clic **allume ou éteint** une lumière et **ouvre, ferme ou
  arrête** un volet, avec un retour immédiat (un refus remet l'affichage et passe par le message
  d'erreur habituel ; un second clic trop proche ou pendant une commande est ignoré) ; pour le
  reste, prise comprise, il ouvre le détail, comme les trois points (au survol ou au focus) et le
  clic droit. Une pile faible remplace l'humidité sur la carte ; la fenêtre signale un appareil
  injoignable par un bandeau et défile quand l'écran est bas ; Échap annule d'abord la saisie du
  nom. Une carte injoignable est estompée, une pile faible
  a un petit point orange. Le détail devient une **fenêtre centrée** (Échap, « Fermer » ou un clic à
  côté la ferment), à la place du panneau latéral : en-tête avec la commande principale, la courbe
  seulement si l'appareil en a une, les actions, puis « Infos techniques » repliées. Le plan ouvre la
  même fenêtre et garde toute sa largeur. Nouveaux tokens `tile`. Le mode démo du serveur gagne,
  avec `MATTER_HOME_DEMO_HOUSE=1` seulement, des lampes, une télécommande et un capteur injoignable
  (pour les captures, lampes commandables) ; `MATTER_HOME_WINDOW=LxH` (800 à 8000) règle la taille de la fenêtre du client.
- **Refonte de l'interface du client, phase 3** (ticket n° 13) : **Caméras, Connexion,
  Automatisations**. Caméras : une grille de vignettes qui remplit la largeur (image, nom, pièce en
  légende ; seul « injoignable » est signalé, avec « Hors ligne depuis … ») ; en grand, une seule
  ligne d'en-tête (retour, nom, pièce) avec le réglage **Fluide / Haute** à la place de « flux
  réduit / principal », l'image sur toute la largeur et le codec et la résolution dans une barre
  d'état. Le lecteur ne change pas. Connexion : un formulaire centré, la dernière adresse
  préremplie, une aide qui dit où la trouver (menu du serveur, « Connecter un client »), les
  erreurs sous le champ concerné et une note de sécurité d'une ligne avec « Détails ».
  Automatisations : chaque règle se lit comme une phrase, avec un interrupteur et sa dernière
  exécution sur la ligne ; vocabulaire « Seulement si », « Essayer maintenant », « Appeler une
  adresse web » ; l'historique s'ouvre depuis la barre d'état. Une porte ou une fenêtre est
  « Ouverte » ou « Fermée » partout (liste et plan). Températures : la ligne a la même épaisseur
  sur toute la période (une moyenne par tranche de trois pixels, au lieu du minimum et du maximum
  qui faisaient des barres épaisses là où les mesures sont serrées et un trait fin ailleurs ; le
  minimum et le maximum affichés restent exacts, et un vrai trou de mesures reste un trou).
  Options d'essai : `--cameras`, `--camera X`. Corrections de revue : la ligne n'est plus coupée
  en morceaux sur une semaine (elle ne l'est que sur une vraie plage sans mesure) et une bande
  pâle du minimum au maximum garde les pics visibles ; l'interrupteur d'une règle bascule
  vraiment (le clic de la ligne ne le recouvre plus) ; une caméra hors ligne est signalée en
  orange et son nom grisé ; un seul champ d'heure « 22:00 » validé ; les règles disent leurs
  conditions et leur heure dans la phrase ; l'erreur de connexion est placée d'après sa nature.
- **Protocole version 2** : l'état complet gagne `cameras` et le WebSocket l'événement
  `cameras_changed` (une variante de plus : les énumérations `serde` refusent les variantes
  inconnues, un client de version 1 n'est donc plus accepté). Client et serveur sortent ensemble.
  Les nouveaux appareils derrière un pont ne sont plus tirés dans le dernier huitième de leur plage,
  où le serveur tire les caméras (les identifiants déjà attribués restent valables, et une caméra ne
  prend jamais l'identifiant d'un appareil connu). Les énumérations qui vont grandir ont une
  variante de repli (événement, état de caméra, motif) : un client ignore une nouveauté qu'il ne
  connaît pas au lieu de se déconnecter. Le plan gagne `ItemKind::Camera` et `rotation` (pour le
  ticket n° 6), la suppression d'une caméra la retire du plan, et un onglet **Caméras** (vide pour
  l'instant) apparaît dans le client.
- Caméras : un premier échec de vérification ne change pas l'état affiché, il en faut deux
  d'affilée ; le bouton **Annuler** du test arrête aussitôt la connexion ; une caméra regardée
  n'est ni vérifiée ni testée ; un mot de passe enregistré n'est pas réutilisé si l'adresse change
  de machine (il faut le ressaisir) ; un fichier de caméras illisible ou des caméras écartées au
  chargement sont conservés à part, jamais écrasés.
- Import (`matter-home-server import`) : le rappel dit d'arrêter la v0.2.1 sur **tous** les Mac,
  y compris celui-ci (elle ne prend pas le verrou d'instance), et de partir du Mac qui détient
  les données les plus récentes. Il affiche l'identité du fichier et celle du dossier. Le dossier
  de données est toujours en 0700. Les certificats DER de la sauvegarde sont décodés à la
  validation.
- Un dossier préparé par un import auquel on a renoncé est mis de côté
  (`…import-abandonne-<date>`) au lieu d'être supprimé.

### Corrigé

- **Matter Home Server : le menu de la barre de menus ne répondait plus une fois la fenêtre
  fermée.** « Quitter », « Ouvrir le journal », « Compte et réglages… », les copies et
  « Ouvrir à la connexion » ne faisaient rien, et l'icône, l'infobulle et la ligne d'état ne se
  mettaient plus à jour : eframe 0.37 ne lance plus `ui()` pour une fenêtre cachée, alors que tout
  ce travail s'y faisait. Il se fait désormais dans `App::logic`, que eframe appelle aussi fenêtre
  cachée (réveil par les clics du menu, puis toutes les 2 s). La confirmation « Quitter » s'ouvre
  hors de ce rappel, la fenêtre s'ouvre avec son contenu, et ne reste plus à l'écran, noire et vide, au lancement
  (eframe l'y montrait après sa première image : elle est recachée tout de suite, sans boucler).
- Relancer `import` après une coupure reprend l'import du même fichier au lieu de répondre
  « import demandé par l'API ? » ; un autre fichier en attente est refusé avec la marche à suivre.
- `--data-dir donnees` ou `donnees/` (chemin relatif) échouait à la synchronisation du dossier
  parent : le chemin est rendu absolu.
- `import --yes` ne remplace plus une identité Matter différente : il faut `--replace-identity`.
- Le serveur refuse de créer une nouvelle identité si un dossier `…avant-import-…` voisin en
  porte une.
- `fingerprint` pendant la reprise d'un import dit qu'un import attend d'être repris, au lieu de
  « le serveur n'a jamais été lancé ? ».
- Test du client : les points d'historique sont attendus avec un délai borné.
- Test du serveur « client lent » : il attend la fin de la rafale de démarrage de la démo avant
  d'ouvrir ses WebSockets (échec sporadique de la file de diffusion saturée).
- Client : plus de perte silencieuse de modifications. La fermeture de la fenêtre demande
  confirmation (« Rester » / « Quitter sans enregistrer ») quand un brouillon ne peut pas partir
  (adresse de webhook incomplète, liaison coupée, version d'un autre client en attente) ; un
  brouillon ou un choix en attente se voit dans la barre du haut depuis toutes les vues, avec un
  bouton « Revenir à la version du serveur » (règles et plan). Un jeton expiré, un certificat
  changé ou un changement de serveur qui abandonne un brouillon le dit sur l'écran de connexion,
  avec l'échec éventuel d'effacement du fichier de connexion. Les notifications du système passent
  par un seul fil et une file bornée : une rafale ne lance plus un processus par notification,
  le surplus est remplacé par un résumé. Cmd+Q ne passe pas par la demande de fermeture de la
  fenêtre (macOS), donc sans question : l'envoi borné à la sortie reste le filet.

## [0.2.1] - 2026-11-03

La 0.2.0 n'a jamais été publiée (échec de la fabrication du DMG sur la CI) ; elle est
reprise ici telle quelle.

### Ajouté

- **Changer de Mac** : menu Fichier → Exporter mes données… / Importer des données…. Un seul
  fichier `.matterhome` emporte appareils, plan, règles et historique ; l'import est appliqué
  au lancement suivant et garde une copie des anciennes données.
- **Volets et stores** (cluster Window Covering) : fiche avec ouverture, mouvement en cours,
  boutons ouvrir / stop / fermer, curseur de position, historique ; icône « Volet » ; état
  sur le plan ; action « Ouvrir / fermer un volet » et mesure « ouverture du volet » dans
  les automatisations.
- **Ponts Matter** (Somfy TaHoma…) : chaque appareil exposé par un pont devient un appareil
  à part entière, avec son nom, sa fiche, sa place sur le plan et ses règles ; la fiche du
  pont liste ses appareils ; un appareil déclaré injoignable par le pont est signalé.
  Écrit d'après la spécification, à valider avec une TaHoma réelle.
- Mode démo : une TaHoma et trois volets, dont un moteur RTS sans retour de position.

### Modifié

- **Fenêtre d'installation du DMG** : taille fixe, fond avec la consigne et une flèche vers
  le dossier Applications, grandes icônes bien placées, fond net sur écran Retina
  ([#1](https://github.com/killerwolf/ostal/issues/1)).

## [0.1.0] - 2026-10-29

Première version publiée : Matter Home Desktop se télécharge en DMG, une seule application
universelle pour les Mac Apple Silicon et Intel.

### Ajouté

- **Appairage** des appareils Matter over Thread ou Wi-Fi déjà installés dans Apple Maison,
  avec le code à 11 chiffres ou le code QR, sans Bluetooth.
- **Liste des appareils** avec leur état (en ligne, injoignable), reconnexion automatique,
  nom et icône personnalisables.
- **Thermomètres** : température et humidité en direct, graphique, min / max / moyenne sur
  15 min, 1 h ou tout l'historique, export CSV.
- **Détecteurs d'ouverture** : ouvert / fermé, depuis quand, chronologie des changements.
- **Prises** : puissance en watts, énergie consommée, état allumée / éteinte.
- **Piles** : niveau et alerte de pile faible.
- **Plan de la maison** : étages, pièces, appareils placés avec leur état en direct.
- **Automatisations** « Quand… Si… Alors… » : notifications macOS, marche / arrêt des prises
  et lampes, webhooks.
- **Historique** des mesures conservé 7 jours sur le Mac.
- **Mode démo** (`--demo`) pour découvrir l'application sans appareil.
