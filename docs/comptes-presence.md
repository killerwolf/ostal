# Présence par le Wi-Fi de la box et mode automatique

Ostal Server se relie à la box de la maison avec son mot de passe d'administration, relève
toutes les 2 minutes les appareils actifs, et en tire qui est à la maison. Lecture seule : rien n'est
jamais écrit sur la box, et aucun balayage du réseau n'est fait.

## Le connecteur de box et l'extension Bbox

La box est une **extension** (« Bbox », désactivée par défaut). Son adresse, son mot de passe
d'administration (secret, jamais renvoyé ni journalisé) et son interrupteur se règlent **seulement
sur le Mac, dans Ostal Server** (Réglages › Présence) : l'API refuse tout changement venant d'un
compte, même avec le droit « extensions » (403, « La box se règle dans Ostal Server, sur le Mac »).
La page Réglages › Extensions › Bbox de l'app web est en lecture seule : l'état (« box reliée »,
appareils actifs, heure du dernier relevé, « ne répond pas », « mot de passe refusé »…). Ce qui concerne la présence (quel téléphone est à qui, le
vote, le délai avant de compter un départ, l'interrupteur « Changer le mode de la maison selon la
présence ») reste dans le cœur d'Ostal Server, qui lit la box par une interface commune
(`wifi/connector.rs`, le trait `BoxConnector` : la liste des appareils, leur nom et leur état) et ne
connaît aucune marque. Une SFR Box ou une Freebox s'ajouteront en écrivant leur extension, sans
toucher au cœur. **Sans extension de box activée**, aucun relevé ne part, la présence ne suit que les
raccourcis « Je pars » et « Je rentre », et `serveur.log` le dit (« aucune extension de box activée »).
La Bbox reste sur le réseau de la maison : rien ne sort vers Internet. Changer l'adresse de la box
**efface le mot de passe gardé** (il faut le redonner) : il ne part jamais vers une autre adresse.
Après un refus du mot de passe (ou une box qui n'ouvre pas de session), les essais depuis Ostal Server sont limités (un par minute, cinq par
heure) et chaque refus est écrit au journal d'audit, sans valeur.

**Reprise des anciens réglages** (première version avec les extensions) : l'adresse et le mot de
passe qui étaient dans `serveur/box.json` sont repris, au premier démarrage, dans l'extension Bbox
(activée si la box était reliée). Un réglage de présence ne change pas (téléphones, interrupteur,
délai). `box.json` ne garde que l'interrupteur et le délai ; une copie de l'ancien fichier reste
dans `serveur/box.json.avant-extension` (0600, jamais exportée : pour revenir à la version précédente,
la remettre sous le nom `box.json`). Cette copie porte l'ancien mot de passe : elle est **supprimée**
dès qu'un premier relevé réussi confirme la reprise, et quand on délie la box ou efface son mot de
passe. Si `box.json` porte de nouveau un mot de passe différent (retour à une ancienne version, puis
nouvelle montée), il est repris dans l'extension (copie d'abord). `--demo` ne fait aucune reprise. Si la reprise échoue (extensions illisibles, disque plein), rien
n'est modifié, la box reste lue comme avant et le journal dit pourquoi.

## La box

- `POST /api/v1/login` (formulaire `password=…&remember=0`, cookie de session) puis
  `GET /api/v1/hosts`. Adresse par défaut `https://mabbox.bytel.fr`, certificat auto-signé : la
  vérification TLS n'est désactivée que pour cette adresse ou une adresse IP privée (RFC 1918,
  `fe80::/10`, `fd00::/8`) ; toute autre adresse https garde la vérification. Le `curl` du
  système, environnement vide, mot de passe par l'entrée standard (jamais en argument).
- Sont lus le nom (`hostname`), l'état (`active`) et l'adresse MAC des appareils connectés : jamais l'IP.
- Un téléphone choisi se reconnaît d'abord à son **adresse MAC**, apprise la première fois qu'on le voit,
  sinon à son nom (insensible à la casse). Si la box le renomme, il reste reconnu et Ostal retient son
  nouveau nom. Un nom inventé par la box (`host-003`) ne suffit plus dès que l'adresse est connue : il peut
  passer à un autre appareil. L'adresse apprise n'est remplacée que si l'on choisit de nouveau le téléphone.
  Elle reste dans `serveur/telephones.json` : ni affichée, ni journalisée, ni exportée.
- Pour que cela marche, l'iPhone doit garder une adresse **fixe** sur ce Wi-Fi (voir
  [Problèmes connus](problemes-connus.md)).
- **Plusieurs appareils par personne** (3 au plus). Un iPhone prend une adresse Wi-Fi privée
  **différente sur chaque réseau** (SSID) : si la box diffuse deux réseaux (« Bbox » et « Bbox-Plus »),
  le même téléphone y a deux adresses, et souvent deux noms. On l'associe une fois sur chaque réseau ;
  la personne est à la maison dès que **l'un** de ses appareils est vu, et un départ ne compte que si
  **aucun** n'est vu pendant tout le délai : passer d'un réseau à l'autre ne change rien. Ostal
  n'associe jamais tout seul un appareil inconnu à quelqu'un : un nom et une adresse nouveaux ne disent
  rien de leur propriétaire (ce pourrait être le téléphone d'un invité).
- Le mot de passe est dans `serveur/extensions.json` (0600, extension Bbox) : jamais affiché,
  journalisé ni exporté.
- **Box qui ne répond pas, mot de passe refusé, ou liste sans aucun appareil actif : rien n'est conclu**, le
  mode est figé (jamais lu comme « personne à la maison »), et les absences en cours de comptage
  repartent de zéro. Un mot de passe refusé (401 ou 403) n'est plus rejoué (la box pourrait bloquer
  l'accès) avant qu'on en donne un autre. Quand la box limite les essais (429), Ostal n'appelle plus
  pendant 40 minutes, puis réessaie seul. Quand elle n'ouvre pas de session sans dire pourquoi (le mot
  de passe est peut-être faux), il attend de même, mais s'arrête après trois échecs de suite, jusqu'à ce
  qu'on relie de nouveau la box (le même mot de passe suffit) ; l'accueil de l'app web demande alors de le
  vérifier.

## Qui a quel téléphone

À sa première connexion, l'app web demande « Lequel est votre téléphone ? » parmi les téléphones vus
sur le Wi-Fi et sans propriétaire : **noms seulement**, jamais d'adresse. « Plus tard » est possible
(redemandé au bout d'une semaine). Un membre ne voit que les noms qui ressemblent à un téléphone
(iPhone, Android, Galaxy, Pixel, Redmi…) ; l'administrateur corrige dans Ostal Server (Réglages ›
Présence, fiche d'un compte) et peut attribuer n'importe quel appareil libre. Fichier : `serveur/telephones.json`
(version 2 : une ligne par appareil ; un fichier de version 1, une ligne par personne, se lit tel quel).

- Dans Ostal Server, « À qui est … ? » **ajoute** l'appareil à ceux de la personne ; « Modifier… » sur
  une personne montre ses appareils, en retire un, ou en ajoute un.
- `GET /api/wifi/phones` (`mine` : le premier, `also` : les autres), `POST /api/wifi/refresh`,
  `PUT /api/wifi/phone {"phone": "nom" | null, "add": false}` (sans `add` : remplace tous ses
  appareils ; `"add": true` : en ajoute un ; 404 : plus vu ; 409 : déjà pris, ou 3 appareils déjà),
  `GET /api/presence/people` (prénoms et états, `auto_mode`).
- Retirer tous ses téléphones ou en choisir un autre efface ce que le Wi-Fi avait dit de la personne ;
  en ajouter un ou en retirer un seul (il en reste) ne l'efface pas.

## Présence de chacun

Le signal le plus récent l'emporte, entre le téléphone vu sur le Wi-Fi et le raccourci « Je pars » /
« Je rentre » :

- une arrivée vue sur le Wi-Fi compte tout de suite, sauf si un « Je pars » plus récent a été dit ;
- un départ vu seulement sur le Wi-Fi ne compte qu'après 10 minutes sans voir le téléphone (délai
  `away_delay_min`), et un « Je rentre » plus récent que le début de l'absence l'annule.

## Mode automatique

L'interrupteur « Changer le mode de la maison selon la présence » est **éteint par défaut**, y compris
après la mise à jour. Il peut être allumé **sans box reliée** : la règle suit alors les seuls raccourcis
« Je pars » et « Je rentre ». Il reste allumé quand on délie la box.

**Interrupteur éteint** : le comportement d'avant. « Je pars » met la maison en Absent et « Je rentre »
en Présent, directement, sans regarder qui d'autre est là ; Nuit et Vacances sont respectés comme dans le
tableau ci-dessous. La présence déclarée est quand même enregistrée. Le Wi-Fi, lui, ne change jamais le mode.

**Interrupteur allumé** :

| Événement | Présent | Absent | Nuit | Vacances |
|---|---|---|---|---|
| La dernière personne part | **Absent** | – | – | – |
| Quelqu'un arrive | – | **Présent** | – | **Présent** |

Un départ ne compte que si personne d'autre n'est déclaré à la maison (Wi-Fi, raccourci ou app), et cela
se vérifie **sous le verrou du mode**, au moment d'appliquer : une déclaration « à la maison » qui arrive
entre-temps empêche d'armer la maison. Une arrivée l'emporte sur un départ au même relevé. Un choix fait
à la main entre-temps n'est jamais écrasé. La règle « aucun téléphone relié à un compte actif : jamais »
ne vaut que pour la source Wi-Fi. Chaque arrivée ou départ vu sur le Wi-Fi, chaque changement automatique
et chaque changement du délai de départ sont écrits au journal. Box reliée mais qui ne répond pas : un « Je
pars » n'arme pas la maison (le raccourci le dit).

**Maison vide restée en Présent.** Un départ n'arme la maison qu'au moment où il est compté. S'il n'a
pas pu le faire (la box ne répondait pas, ou la maison était en Nuit et un automatisme l'a remise en
Présent ensuite), Ostal le revoit à chaque tour du relevé (toutes les 2 minutes environ, avec ou sans
box) : interrupteur allumé, maison en **Présent**, au moins une personne a dit où elle est et **aucune**
n'est à la maison, box qui répond quand elle sert de source : la maison passe en **Absent** (journal :
« maison vide »). Exception : un Présent **choisi** (app, Ostal Server, raccourci de mode, widget,
agent) est respecté, même maison vide, jusqu'au prochain départ dit après ce choix. Après un
redémarrage du serveur, le mode en cours compte comme choisi.

**Ce qui ne change jamais le mode ni la présence** : la **reconnaissance des visages**. Une caméra qui
reconnaît quelqu'un ne le déclare pas « à la maison » et ne change pas le mode (`follow_presence`,
`apply_wifi_rule` et `others_at_home` ne la lisent pas) : une photo montrée à une caméra ferait passer la
maison d'Absent à Présent. À la place, en Absent et Vacances, la personne reconnue reçoit la question
« Est-ce bien vous ? » et décide elle-même dans l'app ([détails : lot 6](reconnaissance-visages.md)).

Dans tous les cas, la réponse du raccourci dit ce que la maison est devenue (« Maison en mode Absent »,
« Léa est encore à la maison : la maison reste en Présent », « Mode Nuit : la maison ne change pas »…).

## Affichage

App web (accueil) et app Mac (barre du haut) : « À la maison : … », qui n'y est pas depuis quand, et
« Mode Présent, automatique ». Aucune phrase ne suppose un genre. Un serveur plus ancien n'a pas la
route : rien n'est montré, sans erreur.
