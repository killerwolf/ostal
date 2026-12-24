# Les droits des comptes

Chaque compte a un rôle : **administrateur** ou **membre**. Un administrateur peut tout faire. Un membre
se sert de la maison tous les jours, sans pouvoir la régler, l'effacer ni en emporter les clés.

Le serveur vérifie le rôle à **chaque** demande (routes HTTP, WebSocket, agents d'IA) ; les apps cachent en
plus ce qui serait refusé. Un refus répond 403 `forbidden`, avec la phrase « réservé aux administrateurs
de la maison : demandez à l'un d'eux ».

## Choisir les rôles

Sur le Mac seulement, jamais par le réseau :

- **Ostal Server › Comptes** : la fiche d'une personne porte son rôle ;
- la ligne de commande : `ostal-server user promote --username …`, `user demote --username …`,
  `user add --admin …` ; `user list` montre le rôle.

Le changement vaut tout de suite et ne déconnecte personne : le flux temps réel de la personne se ferme en
2 secondes au plus, l'app le rouvre et relit ses droits. Il est écrit au journal d'audit
(`role_changed`). Un compte ajouté est membre ; le premier compte de la maison est administrateur.

**Il reste toujours un administrateur actif** : le dernier ne peut être ni désactivé, ni rendu membre.

Qui a la main sur le Mac du serveur est de fait administrateur : Ostal Server ne demande pas de mot de
passe. C'est aussi le recours si l'administrateur perd le sien.

## Mise à jour depuis la 2.2.0 ou avant

**Tous les comptes existants restent administrateurs** : choisir à la place du foyer risquait d'enlever à
quelqu'un ce qu'il faisait la veille, ou de garder le mauvais compte. S'il y en a plusieurs, l'accueil
d'Ostal Server demande « Choisir qui est administrateur » jusqu'à ce que ce soit fait. **Tant que personne
n'a choisi, rien n'est restreint.**

- Une sauvegarde `.ostal`, même ancienne, ne contient aucun compte : l'importer laisse les comptes et leurs
  rôles en place.
- Revenir à la 2.2.0 marche (elle lit le fichier), mais elle ne connaît pas les membres : **tout le monde y
  est administrateur**. Si elle réécrit les comptes, les rôles sont à choisir de nouveau après la mise à jour.

## Qui peut quoi

| Capacité | Membre | Ce qu'elle garde | Pourquoi |
|---|---|---|---|
| `View` | oui | état, plan, règles, caméras, événements, historiques, énergie, météo | la vie de tous les jours ; l'adresse des webhooks est cachée à un membre (elle porte souvent une clé) |
| `ControlDevices` | oui | allumer, éteindre, volets, réessayer un appareil | la vie de tous les jours |
| `ChangeMode` | oui | mode de la maison, « Je pars », « Je rentre » | la vie de tous les jours, et les raccourcis de l'iPhone |
| `EditPlan` | non | plan, nom, pièce et icône des appareils | commun à tous ; un nom changé trompe les autres |
| `EditAutomations` | non | règles, essai d'une règle, interrupteur commun des notifications | une règle agit seule, appelle des adresses, et peut couper une alerte pour tous |
| `Pair` | non | appairer, retirer un appareil | retirer oblige à réappairer |
| `ExportImport` | non | sauvegarde | elle contient les clés de la maison ; l'import remplace tout |
| `EraseRecords` | non | effacer un historique, un événement de caméra | ce qui s'est passé ne doit pas pouvoir être caché |
| `ManageFaces` | non | nommer, corriger, oublier les visages et les contacts | donnée biométrique d'autrui ; chacun peut toujours dire « Ce n'est pas moi » sur un passage à son nom |
| `UseAgents` | non | créer un agent d'IA ; ses jetons marchent | un jeton qui dure et lit toute la maison |
| `ManageAccounts`, `ReadJournal`, `ManageExtensions` | non | comptes, journal d'audit, extensions | aucune route : tout se fait dans Ostal Server, sur le Mac |

### Route par route

| Route | Capacité |
|---|---|
| `POST /api/devices/{id}/on-off`, `/cover`, `/retry` | `ControlDevices` |
| `PUT /api/mode`, `PUT /api/presence` | `ChangeMode` |
| `PUT /api/plan`, `PUT /api/devices/{id}/customization` | `EditPlan` |
| `PUT /api/rules`, `POST /api/rules/{id}/test`, `PUT /api/push` | `EditAutomations` |
| `POST /api/pairing`, `DELETE /api/devices/{id}` | `Pair` |
| `GET /api/export`, `POST /api/import` | `ExportImport` |
| `DELETE /api/devices/{id}/history`, `DELETE /api/events/{id}` | `EraseRecords` |
| `POST /api/faces/groups/{id}/assign`, `/merge`, `/ignore`, `POST /api/faces/{signature}/assign`, `POST /api/events/{id}/faces/{slot}/assign`, `POST /api/faces/contacts`, `PUT` et `DELETE /api/faces/contacts/{id}`, `DELETE /api/faces/accounts/{id}` | `ManageFaces` |
| `POST /api/agents` | `UseAgents`, plus le droit donné (`View`, `ControlDevices`, `ChangeMode`) |
| `POST /mcp`, chaque outil | `UseAgents` et `View`, plus `ControlDevices` ou `ChangeMode` pour agir |
| `POST /api/agent-requests/{id}/approve` | `UseAgents`, plus la capacité de l'action demandée |
| `PUT /api/extensions/{id}`, recherche de lieu, volets Somfy, `PUT /api/faces/settings` | refusé à **tous** : sur le Mac |
| lectures : `/api/state`, `/api/ws`, `/api/plan`, `/api/rules`, `/api/rule-runs`, `/api/cameras`, images, clips et flux, `/api/events`, historiques et CSV, `/api/mode/history`, `/api/energy`, `/api/weather`, `/api/extensions`, visages (état, noms ; un membre ne reçoit que ses propres vignettes, jamais les inconnus ni le visage d'un autre), présence | tout compte actif |
| ce qui est à soi : `/api/me…` (connexions, accord et oubli de son visage), `/api/tokens…` (raccourcis, widget), abonnements aux notifications et essai, son téléphone, voir et révoquer ses agents, refuser une demande | la personne elle-même |
| `/api/version`, `/api/login`, `/app…` | sans compte |

`crates/server/tests/rights.rs` tient cette table à jour : une route ajoutée sans y être rangée fait échouer
les tests, et chaque route protégée est essayée avec un vrai compte membre et un vrai compte administrateur.
