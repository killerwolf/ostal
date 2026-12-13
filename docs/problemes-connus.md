# Problèmes connus et contournements

[← Retour au README](../README.md) · [Dépannage](depannage.md)

Ce qui peut mal se passer, pourquoi, et quoi faire en attendant ou à la place d'une correction.

## Je suis rentré, mais Ostal me croit toujours dehors

**Ce qu'on voit.** Le téléphone est sur le Wi-Fi de la maison, mais la maison reste en **Absent** et les
caméras préviennent pour chaque passage.

**Pourquoi.** L'iPhone peut changer d'adresse Wi-Fi (adresse MAC) tout seul : Réglages › Wi-Fi › (i) ›
**Adresse Wi-Fi privée** sur **Renouvellement**. La box le prend alors pour un nouvel appareil et peut lui
donner un autre nom (`host-003`, par exemple) : Ostal, qui cherche l'ancien, ne le voit plus. Les téléphones
Android ont un réglage semblable (adresse MAC aléatoire).

**Tout de suite.** Dans l'app, touchez la pastille du mode et choisissez **Présent** : les alertes du mode
Absent s'arrêtent.

**Une fois pour toutes.**

1. Sur l'iPhone, Réglages › Wi-Fi › (i) à côté du réseau de la maison › **Adresse Wi-Fi privée** :
   choisissez **Fixe**. La vraie adresse du téléphone reste cachée, mais elle ne change plus sur ce réseau.
   Gardez « Renouvellement » pour les Wi-Fi publics.
2. Attendez 2 à 3 minutes (Ostal lit la box toutes les 2 minutes).
3. Si Ostal ne vous voit toujours pas : sur le Mac, **Ostal Server** › **Présence**, choisissez le nouveau
   nom du téléphone. Pour le trouver, comparez l'adresse IP affichée par l'iPhone avec la liste des
   appareils de la box. L'app web ne propose que les noms qui ressemblent à un téléphone : un `host-003`
   ne se choisit que dans Ostal Server.

**Ce qu'Ostal fait de son côté** (versions après la 2.1.0-rc.11). Une fois le téléphone choisi et vu sur le Wi-Fi, Ostal retient son adresse
MAC et le suit par elle : si la box change son nom, il le reconnaît quand même
([détails](comptes-presence.md)). Cela ne marche que si l'adresse est **fixe** : en « Renouvellement »,
aucun des deux repères n'est sûr.

**À refaire** si vous oubliez le réseau sur l'iPhone, réinitialisez ses réglages réseau ou changez de
téléphone : l'adresse change, choisissez de nouveau le téléphone dans Ostal Server.

## Les appareils Matter ne reviennent pas après une coupure du réseau

**Ce qu'on voit.** Le réseau est revenu, mais les appareils restent injoignables.

**Pourquoi.** Cause très probable : un appareil a changé d'adresse pendant la coupure et Ostal Server
essayait toujours l'ancienne.

**Que faire.** Depuis la 2.1.0-rc.11, Ostal relance sa recherche tout seul : comptez 2 à 3 minutes pour le
premier appareil, puis les autres suivent. Cette correction n'a été vérifiée qu'avec un réseau simulé. Si rien
n'est revenu après 5 minutes, ou avec une version plus ancienne : quittez puis rouvrez Ostal Server.
