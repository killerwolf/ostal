# Ostal Server : inventaire complet de l'interface actuelle

Source de vérité : `crates/server-app/src` (lu en entier : `ui.rs`, `ui/pages.rs`, `ui/widgets.rs`, `menu.rs`, `overview.rs`, `status.rs`, `startup.rs`, `confirm.rs`, `welcome.rs`, `controller.rs` pour les phases, et les sept `*_ui.rs`). Les chemins `fichier:ligne` sont relatifs à `crates/server-app/src/`. Les numéros de capture renvoient aux PNG de `.../scratchpad/ecrans/` (préfixe numérique du nom, par ex. « 17b » = `17b-reglages-milieu.png`). Les captures datent de la beta.4 en démo : tout ce qui a été ajouté depuis (Relais de confiance, texte « Bbox = extension ») est marqué « pas capturé ».

Conventions : `E` écran/page, `A` alerte native, `M` menu, `C` composant transversal. Les états sont notés `E07.a`, `E07.b`… (tableaux de la section 1).

---

## 0. Squelette de la fenêtre (valable pour tous les écrans)

- Fenêtre unique 640×700 (barre de titre macOS « Ostal Server » 28 px comprise), taille fixe, non redimensionnable, cachée au lancement (`ui.rs:60-81`). Pas d'icône dans le Dock : l'app ne vit que dans la barre de menus.
- Barre d'onglets 42 px en haut (`ui.rs:~1000`, `pages.rs:104`) : **Vue d'ensemble · Appareils · Caméras · Connexion · Activité · Réglages** (`overview.rs:Tab`). Elle n'existe que si `tabs_visible` : pas d'opération en cours (`busy`), phase différente de `NeedsSetup`, et écran de fin (E06) fermé (`pages.rs:100`).
- Pied de fenêtre : seulement sur l'onglet Caméras quand le serveur tourne et hors page Descriptions : `BACKUP_NOTE` (`ui.rs` panneau `cameras_footer`, `cameras_ui.rs:59`).
- Corps : défilement vertical, marges 20 px / 16 px. Le contenu qui déborde est masqué par le défilement (en démo, le débordement est mesuré au journal).
- Zones transversales dessinées par `content()` (`pages.rs:266`) :
  - C01 **Spinner « busy »** (voir E01) qui remplace tout.
  - C02 **Bandeau « migré »** (`st.migrated`, `pages.rs:276`) : texte vert, demande de supprimer l'ancienne application « Matter Home Server ». Pas capturé.
  - C03 **Bandeau « Démonstration : appareils simulés »** (`pages.rs:423`, démo seulement) : texte, adresse + compte « demo » + mot de passe tiré au sort, bouton **Quitter la démonstration** (quitte sans confirmation). Visible sur toutes les captures.
  - C04 **Notice locale** en bas de page (`pages.rs:301`) : info verte d'une ligne, ou bandeau d'erreur rouge avec **Réessayer** (si reprise possible) et **✕**. Causes : appareil, notifications, révocations, code secret, démarrage à la connexion, mode.
- Les deux seules fermetures de la fenêtre : la croix rouge (`ui.rs:~960`, cache la fenêtre, le serveur continue) et **Terminer** (E06). ⌘Q (fenêtre au premier plan ou menu de l'icône ouvert) pose la question de « Quitter Ostal Server » (A01) ; en démo, ou quand le serveur est à l'arrêt, il quitte tout de suite.

---

## 1. Écrans, pages, sous-pages, plis, formulaires

### E01 Opération en cours (écran plein)
`pages.rs:267-272`. Un spinner + une phrase, rien d'autre (pas d'onglets, pas de bouton, pas d'annulation).
| état | contenu | capture |
|---|---|---|
| E01.a Reprise de la sauvegarde… | `Cmd::Import` (controller.rs:643) | pas capturé |
| E01.b Abandon de l'import… | `Cmd::AbandonImport` | pas capturé |
| E01.c Création de la maison… | `Cmd::NewHome` | pas capturé |
| E01.d Création du compte… | `Cmd::CreateAccount` | pas capturé |
Sortie : succès → le contrôleur relance la décision de démarrage (`Next::Reboot`) ; échec → retour à l'écran d'origine avec `st.notice` en rouge.

### E02 Première installation, étape 1 sur 3 « Bienvenue : votre maison » (`Page::Start`)
`pages.rs:486-` (fonction `identity_page`). En-tête « Première installation · étape 1 sur 3 ». Phase `NeedsSetup` + `SetupNeed::Identity`. La fenêtre s'ouvre toute seule (`ui.rs:147`).
Contenu : paragraphe d'intro ; carte **Avant de commencer** (4 prérequis + promesse de confidentialité + 3 exceptions) ; phrase de situation ; carte **J'utilisais déjà Ostal (ou Matter Home)** avec **Reprendre une sauvegarde…** ; carte **C'est ma première installation** avec **Créer une nouvelle maison…** ; carte **Pas encore d'appareils ? Essayez d'abord** avec **Essayer avec des appareils simulés** (démo).
| état | différences | capture |
|---|---|---|
| E02.a Aucune donnée | « Aucune donnée n'a été trouvée… Choisissez votre situation » ; 3 cartes | 30, 30b |
| E02.b Données illisibles | phrase rouge « illisibles (raison)… Vous pouvez reprendre une sauvegarde » ; **la carte « première installation » disparaît** | pas capturé |
| E02.c Lecture de la sauvegarde en cours | le bouton est remplacé par spinner « Lecture de la sauvegarde… » | pas capturé |
| E02.d Import interrompu en attente | ligne « Un import précédent n'est pas terminé. » + bouton rouge **Abandonner la reprise de sauvegarde…** (→ A04) | pas capturé |
| E02.e Fichier inutilisable | notice rouge « Ce fichier n'est pas une sauvegarde Ostal utilisable. » (sans Réessayer) | pas capturé |
| E02.f Erreur du serveur | `st.notice` (rouge ou vert) au-dessus des cartes | pas capturé |
| E02.g Démo : essai ouvert | texte « La démonstration est ouverte : son icône est dans la barre de menus. » + **Fermer la démonstration** | pas capturé |
| E02.h Démo : lancement raté | rouge « La démonstration n'a pas pu s'ouvrir. Quittez puis rouvrez Ostal Server… » | pas capturé |

### E03 « Reprendre cette sauvegarde » (`Page::Restore`)
`pages.rs:~560-650`. Résumé : Fichier, Contenu, Maison de la sauvegarde, Maison actuelle ; cases à cocher ; **Reprendre cette sauvegarde** (grisé tant que les cases ne sont pas cochées) ; **Retour**.
| état | différences |
|---|---|
| E03.a Même maison | « C'est la même maison : vos appareils restent reconnus. » ; une seule case (« L'ancienne application est arrêtée sur tous mes Mac ») |
| E03.b Maison différente | texte rouge `replace_refusal_for_app` + case « Je veux bien remplacer la maison actuelle (l'ancien dossier est conservé) » en plus |
| E03.c Pas de maison actuelle | « Maison actuelle de ce Mac : aucune (rien n'est remplacé). » |
| E03.d Maison actuelle illisible | « illisible (raison) » |
| E03.e Bouton grisé | tant que `stopped_ack` (et `replace_ack` si différente) ne sont pas cochées, sans phrase d'explication |
Tout : pas capturé (le sélecteur de fichier natif A13 précède).

### E04 « Créer une nouvelle maison » (`Page::NewHome`)
`pages.rs:~540`. Carte avec avertissement (nouvelle identité Matter, aucun appareil repris), **Créer une nouvelle maison** (primaire) et **Retour**. Capture 31. Un seul état.

### E05 Étape 2 sur 3 « Créez votre compte »
`pages.rs:689`. Phase `NeedsSetup` + `SetupNeed::Account`. Champs : Identifiant, Mot de passe (10 caractères mini), Confirmez le mot de passe ; bouton **Créer le compte**.
| état | différences | capture |
|---|---|---|
| E05.a Vide | phrase d'aide grise « Choisissez un identifiant pour continuer. », bouton grisé | 32 |
| E05.b Saisie incomplète/invalide | même phrase mais en rouge (mots de passe différents, trop court…) | pas capturé |
| E05.c Rempli valide | phrase disparue, bouton actif | 33 |
| E05.d Erreur serveur | `st.notice` rouge sous l'intro | pas capturé |

### E06 Étape 3 sur 3 « C'est prêt : le serveur tourne » (écran de fin)
`pages.rs:730`. S'ouvre automatiquement quand le serveur démarre à la fin d'une configuration (`show_done`, `ui.rs:153-158`). Onglets masqués. Contenu : intro (icône « arche avec un point »), carte **Connecter votre ordinateur** (4 étapes `desktop_steps` : installer Ostal, choisir ce Mac dans la liste ou saisir l'adresse (champ copiable), comparer l'empreinte du certificat (champ copiable), identifiant + mot de passe), carte **Sur ce Mac** (case « Lancer Ostal Server à l'ouverture de session de ce Mac » + `SLEEP_NOTE`), phrase « Tout ceci se retrouve plus tard : icône… → Ouvrir Ostal Server… (onglets Connexion et Réglages) », bouton **Terminer** (primaire).
| état | différences | capture |
|---|---|---|
| E06.a Normal | case démarrage active, adresse/empreinte présentes | 34, 34c |
| E06.b Démarrage à la connexion indisponible | case absente (démo, ou app hors /Applications) | (en démo) |
| E06.c Échec du démarrage à la connexion | notice rouge + Réessayer | pas capturé |
| E06.d Adresse/empreinte absentes | champs copiables absents (`st.url`/`fingerprint` = None) | pas capturé |
Sortie : **Terminer** ou la croix = `hide_window` : la fenêtre disparaît sans transition ni indication de ce qu'il reste (l'icône de la barre de menus).

### E07 Vue d'ensemble (onglet 1)
`pages.rs:762` (cadre), `pages.rs:848` (`overview_running`). Phrase d'état (`headline`) + détail, puis contenu selon la phase.
| état | contenu | capture |
|---|---|---|
| E07.a Maison va bien | « La maison va bien. » + « Le serveur tourne. Vous pouvez fermer cette fenêtre… » ; carte **État** (lignes Appareils, Caméras, Accès à distance, Présence, chacune avec un bouton « Voir »/« Configurer ») ; carte **Mode de la maison** (4 boutons Présent/Absent/Nuit/Vacances + phrase d'effet) ; pli **Que voulez-vous faire ?** déplié (6 liens) | 01, 02, 03 |
| E07.b Une ou plusieurs choses à regarder | titre « Une chose à regarder »/« Deux choses… » ; détail « Le serveur tourne, mais quelque chose demande un coup d'œil. » ; lignes en alerte avec bouton d'action et conseil (appareils injoignables) ; pli **Que voulez-vous faire ?** **replié** | 04 |
| E07.c Ancienne application détectée | ligne « Ancienne application : un programme « ostal » tourne… » sans bouton | pas capturé |
| E07.d Aucun appareil / aucune caméra | lignes `Info` : « aucun pour l'instant » + bouton « Ajouter un appareil… »/« Ajouter une caméra… » (le menu ne les propose pas, car niveau Info) | pas capturé |
| E07.e Accès à distance : 9 variantes | vérification… / activé / désactivé / pas configuré / Tailscale déconnecté (alerte) / autorisation à donner (alerte) / port occupé / Funnel (alerte) / état inconnu | partiellement : 04 |
| E07.f Présence : 4 variantes | aucune box reliée (facultatif) / box reliée · N appareils vus / la box ne répond pas (alerte) / la box a refusé le mot de passe (alerte) | pas capturé |
| E07.g Démarrage / arrêt en cours | titre « Démarrage en cours… » ou « Arrêt en cours… » + spinner « Un instant… » | pas capturé |
| E07.h Configuration à terminer | `NeedsSetup` hors écrans de configuration : titre « Configuration à terminer », spinner (rare : la fenêtre montre plutôt E02/E05) | pas capturé |
| E07.i Serveur à l'arrêt (Blocked, 6 causes) | titre rouge « Le serveur est à l'arrêt » + la cause en une phrase ; **Réessayer maintenant** ; **Pourquoi** (conseil) ; **Quoi faire** (étapes numérotées, 0 à 5 commandes Terminal copiables si service installé) ; **Ouvrir le journal technique**. Causes : déjà ouvert, service installé, autre serveur, ancienne application, inconnu, ancienne application de bureau v0.2 | 40 |
| E07.j Problème (Problem) | même page qu'E07.i, avec la cause : port pris (Ostal Server réessaie aussi tout seul, et la page le dit), disque plein, données inaccessibles, reprise de sauvegarde ou copie des données ratée, arrêt sur erreur, relance ratée. **Réessayer maintenant**, ou **Quitter Ostal Server** quand il faut quitter avant d'agir (reprise, copie, relance) | pas capturé |
Plis : **Que voulez-vous faire ?** (ouvert si tout va bien, fermé sinon, état mémorisé par egui, `pages.rs:~920`).

### E08 Appareils (onglet 2)
`pages.rs:966`. Lecture seule : l'ajout et le pilotage se font dans l'app client.
| état | contenu | capture |
|---|---|---|
| E08.a Serveur arrêté | carte « Le serveur ne tourne pas… » + **Voir la vue d'ensemble** | 41 |
| E08.b Aucun appareil | titre « Aucun appareil pour l'instant » | pas capturé |
| E08.c Tout va bien | phrase « N appareils sur N sont joignables. » ; carte **Vos appareils** (liste simple si aucune pièce, sinon groupes par pièce en 2 colonnes, pastille « joignable ») ; pli **Ajouter un appareil — 3 étapes** (replié) ; phrase « Pour voir et piloter… » | 05, 05b |
| E08.d Un ou plusieurs injoignables | carte **Injoignables en ce moment** : nom · pièce · « injoignable depuis HH:MM » + **Réessayer** ; conseil (Wi-Fi du Mac si tous décrochent ensemble, sinon alimentation + pile) | 06c |
| E08.e Aucun joignable | « Aucun appareil sur N n'est joignable. » + suspicion Wi-Fi | pas capturé |
| E08.f Connexion en cours | « Les autres se connectent. » | pas capturé |
| E08.g Pli « Ajouter un appareil » déplié | 3 étapes (Maison → mode jumelage → Ostal « + Ajouter ») | 06 |
| E08.h Réessayer échoue | notice rouge « L'appareil n'a pas répondu à cet essai… » + Réessayer | pas capturé |

### E09 Caméras (onglet 3), liste
`pages.rs:1084`, `cameras_ui.rs:127-180`. Trois cartes : **Vos caméras** (liste puis **Ajouter une caméra…**), **Détection (personnes, animaux, véhicules)** (point + phrase d'état + conseil), **Décrire les événements par IA (facultatif)** (point + phrase + **Configurer…**). Pied de fenêtre fixe `BACKUP_NOTE`.
| état | contenu | capture |
|---|---|---|
| E09.a Serveur arrêté | idem E08.a | pas capturé (`needs_server`) |
| E09.b Aucune caméra | « Aucune caméra pour l'instant. » + aide (adresse rtsp://…) | pas capturé |
| E09.c Liste normale | une ligne par caméra : point coloré + nom + **Modifier…** | 07, 07b |
| E09.d Caméra injoignable / éteinte / pas vérifiée | phrase de problème sous le nom (seul un problème s'écrit) | pas capturé |
| E09.e Détection : indisponible / suspendue / N caméras analysées / aucune | `detection_line` (4 tons) | 07 |
| E09.f Erreur d'une opération | ligne rouge au-dessus du bouton Ajouter (`self.error`) | pas capturé |

### E10 Caméra : Ajouter / Modifier (formulaire, remplace l'onglet)
`cameras_ui.rs:182-355`. Titre « Ajouter une caméra » ou « Modifier la caméra » ; si modification, ligne d'état de la caméra (point + `status_line`). Champs : Nom ; Adresse rtsp:// ; Adresse pour la mosaïque (facultatif) ; Identifiant ; Mot de passe ; tableau **Emplacement et modes de la maison** (liste Emplacement + 4 listes Éteinte/Diffusion/Surveillance, une par mode) ; pli **Détection** (classes + sliders de certitude, sous-pli « Limiter à une partie de l'image (avancé) » avec 2 zones de texte) ; pli **Aide pour une caméra Aqara G100** ; boutons **Enregistrer · Tester · Annuler** ; en modification, séparateur + **Supprimer cette caméra…** (→ A06).
| état | différences | capture |
|---|---|---|
| E10.a Ajout vide | boutons grisés + phrase « Donnez un nom et l'adresse du flux principal pour continuer. » | 08, 08b |
| E10.b Modification | formulaire prérempli, mot de passe « enregistré » + **Changer** / **Effacer** | 09, 09b |
| E10.c Mot de passe : 4 sous-états | champ saisi / « enregistré » / « sera effacé à l'enregistrement » (+ Annuler) / « Changer » avec « Garder l'ancien » | 09 |
| E10.d Test en cours | spinner « Connexion à la caméra… », boutons grisés | pas capturé |
| E10.e Résultat du test | une ligne verte/rouge sous l'adresse de chaque flux, ou ligne générale (« Rien à tester. », erreur) | pas capturé |
| E10.f Refus d'enregistrement | ligne rouge (texte du serveur) | pas capturé |
| E10.g Mot de passe collé dans l'adresse | extrait automatiquement vers son champ | pas capturé |
| E10.h Plis Détection / zones / Aqara | repliés par défaut ; zones dépliées d'office si remplies | 09b |

### E11 Descriptions IA (sous-page de Caméras)
`descriptions_ui.rs:37`, ouverte par **Configurer…** de E09 ; remplace l'onglet. Bouton **‹ Retour aux caméras** ; titre ; statut (point + phrase) ; confidentialité ; **Étape 1** clé Anthropic (lien **Ouvrir la console Anthropic**, champ masqué, **Enregistrer la clé**, **Retirer la clé…** → A07) ; **Étape 2** « Activez, choisissez, puis enregistrez » (2 cases, 3 modèles, 3 filtres de caméras + liste, 3 classes, plafond quotidien, **Enregistrer les réglages**).
| état | capture |
|---|---|
| E11.a Sans clé (étape 1 courante, étape 2 à faire) | 11, 11a |
| E11.b Clé enregistrée, désactivé | pas capturé |
| E11.c Clé + activé (étapes faites) | 11b |
| E11.d Plafond invalide (rouge, bouton grisé) | pas capturé |
| E11.e Résultat d'enregistrement (vert/rouge, sous le bloc) | pas capturé |

### E12 Connexion (onglet 4)
`pages.rs:1164`. Quatre cartes dépliables, **une seule ouverte à la fois** (`connect_open`, 0 par défaut, état conservé tant que l'app tourne). Résumé à droite de chaque carte repliée.
| carte | résumé replié | contenu déplié (`fichier:ligne`) |
|---|---|---|
| E12.1 Depuis un ordinateur de la maison | « Adresse et code de vérification » | 4 étapes `desktop_steps` (`pages.rs:1142`) + « Mot de passe oublié ? Il se remplace dans l'onglet Réglages. » |
| E12.2 Depuis l'iPhone, même hors de la maison | « Activé » / « vérification… » / « pas activé » / « Adresse publique réglée » | 4 étapes `remote_steps` (`pages.rs:1235`) |
| E12.3 Notifications sur l'iPhone et l'iPad | « aucun appareil abonné » / « N appareils abonnés » | `push_section` (`pages.rs:1392`) : case d'envoi, liste d'appareils abonnés avec **Révoquer…** (→ A05), aide |
| E12.4 Changer de mode automatiquement | « Code secret : en service » / « pas encore de code secret » | `shortcuts_steps` (`pages.rs:1434`) : jeton de lecture du widget (**Révoquer…** → A03), 3 étapes |
Captures : 12 (carte 1 ouverte), 12b (bas), 12c (toutes repliées), 13/13b (carte 2), 14 (carte 3), 15 (carte 4).
Serveur arrêté : carte « Le serveur ne tourne pas… » + **Voir la vue d'ensemble** (pas capturé).

États de la carte E12.2 (étapes 1 à 4, chacune Todo/Current/Done) :
| état | étape 1 « Tailscale sur ce Mac » | étape 2 « Activer l'accès à distance » |
|---|---|---|
| E12.2.a Vérification | spinner « Vérification… » | « Après l'étape 1. » |
| E12.2.b Pas installé | texte + **Ouvrir le site de Tailscale** + **C'est fait, vérifier** | idem a |
| E12.2.c Déconnecté | texte + **C'est fait, vérifier** | idem a |
| E12.2.d Ne répond pas | texte + **Vérifier de nouveau** | idem a |
| E12.2.e Désactivé | « Installé et connecté. » | **Activer l'accès à distance** (primaire) |
| E12.2.f Autorisation à donner | idem e | **Ouvrir la page d'autorisation** (primaire, lien Tailscale) + **C'est fait, activer** |
| E12.2.g Activé | idem e | texte vert + **Désactiver l'accès à distance** |
| E12.2.h Port 443 occupé | idem e | texte orange + **Vérifier de nouveau** |
| E12.2.i Funnel actif | idem e | texte rouge + **Vérifier de nouveau** |
| E12.2.j Opération en cours | idem | spinner « Un instant… » |
Étape 3 : « Tailscale sur l'iPhone » (texte). Étape 4 : « Ouvrir Ostal dans Safari » (adresse copiable + **Essayer sur ce Mac** + astuce « Sur l'écran d'accueil »), ou « L'adresse à ouvrir s'affichera ici une fois l'accès activé. » Une adresse publique réglée remplace Tailscale pour les étapes 3-4.
Captures de ces variantes : 13 et 13b seulement (une variante).

États de la carte E12.4 : étape 1 « Accès à distance activé » (Done/Current + invite à activer d'abord) ; étape 2 « Créer le code secret » :
| état | contenu |
|---|---|
| E12.4.a Aucun code, accès à distance non prêt | bouton « Créer le code secret » grisé + « Activez d'abord l'accès à distance. » |
| E12.4.b Aucun code, prêt | bouton actif |
| E12.4.c Code qui vient d'être créé | texte vert « Voici votre code secret… », champ copiable, **C'est copié, masquer le code** (affiché une seule fois ; disparaît si on ferme la carte ou la fenêtre) |
| E12.4.d Code existant | **Créer un nouveau code…** + **Supprimer le code…** (→ A02) |
| E12.4.e Confirmation de nouveau code (en ligne, pas une alerte native) | texte rouge « L'ancien code cessera… » + **Oui, créer un nouveau code** / **Annuler** |
| E12.4.f Serveur occupé | notice « Une préparation est en cours depuis l'iPhone… » + Réessayer |
Étape 3 « Créer l'automatisation dans Raccourcis » : tableau URL/Méthode/En-tête/Corps, **Copier l'URL :**, **Ouvrir le guide illustré** (GitHub).
Capture : 15 (carte ouverte, étapes 1 à 3).

### E13 Activité (onglet 5, journal d'audit)
`journal_ui.rs:60`. Trois listes déroulantes **Personne · Période (Aujourd'hui et hier / Aujourd'hui / 7 derniers jours) · Source (Toutes les sources / Agents d'IA)** ; carte à 4 colonnes **Heure · Qui · Depuis · Quoi** groupées par jour ; pied « N entrées · FOOTER ». Relue toutes les 2 s. Quitter l'onglet remet les filtres à zéro.
| état | capture |
|---|---|
| E13.a Liste normale (colonnes tronquées, point de ton Info/Appareil/Alerte) | 16 |
| E13.b Vide (phrase selon filtres, 6 variantes) | pas capturé |
| E13.c Compte filtré supprimé entre-temps | retour à « Toutes les personnes » (pas capturé) |
| E13.d Plafond « Les N plus récentes » | pas capturé |
Pas de bouton de sortie, aucun lien vers une ligne. Serveur arrêté : la page s'affiche quand même (lecture du fichier d'audit).

### E14 Réglages (onglet 6)
`pages.rs:1592`. Sections dans l'ordre (les quatre premières groupes n'existent que si le serveur tourne) :
1. **Comptes** (+ `st.notice`) → **Gérer les comptes…** (E15)
2. **Présence** → **Régler la présence…** (E19)
3. **Agents IA** → **Régler les agents IA…** (E20)
4. **Adresse publique** (`pages.rs:167`) : champ, **Enregistrer**, **Effacer**, message, aide
5. **Relais de confiance** (`pages.rs:219`, nouveau depuis les captures) : champ, **Enregistrer**, **Aucun relais**, « Actuellement : … », message, aide
6. **Démarrage et veille** : case « Lancer Ostal Server à l'ouverture de session de ce Mac » + conseil ; en démo « le lancement… est désactivé » ; hors /Applications, phrase de refus ; `SLEEP_NOTE`
7. **Sauvegarde** : texte de renvoi vers l'app client (menu Fichier → « Exporter mes données… »), conseil de reprise
8. **Dépannage** : 3 pannes courantes, « Dans tous les cas », **Ouvrir le journal**, **Montrer le dossier des données**, tableau Version / Données
| état | contenu | capture |
|---|---|---|
| E14.a Serveur en marche | sections 1 à 8 | 17, 17b, 17c |
| E14.b Serveur arrêté | seulement 6, 7, 8 | 42 |
| E14.c Adresse publique : enregistrée / effacée / erreur | message gris ou rouge | pas capturé |
| E14.d Relais : enregistré / erreur | message gris ou rouge | pas capturé (section postérieure aux captures) |
| E14.e Démarrage : échec | notice rouge + Réessayer | pas capturé |

### E15 Comptes, liste (sous-page de Réglages)
`accounts_ui.rs:309`. Fil d'Ariane **‹ Réglages › Comptes** ; titre « Comptes du foyer » + **+ Ajouter un compte** ; carte de lignes (pastille initiale, nom, identifiant, état actif/désactivé, nombre de connexions, **Modifier**) ; lien **Voir toutes les connexions (N) ›** ; notice.
| état | capture |
|---|---|
| E15.a Liste | 18 |
| E15.b Aucun compte | pas capturé |
| E15.c Erreur de lecture (rouge) | pas capturé |
| E15.d Après création (notice verte « Compte de X créé… ») | pas capturé |
| E15.e Opération en cours (spinner « Un instant… ») | pas capturé |

### E16 Ajouter un compte
`accounts_ui.rs:392`. Fil **‹ Comptes › Ajouter un compte** ; champs Nom affiché, Identifiant, Mot de passe, Confirmez ; phrase de validation ; **Annuler** + **Créer le compte**. États : vide (gris) 19, 19b ; invalide (rouge) ; valide (« Les deux mots de passe sont identiques. ») ; en cours ; erreur serveur (rouge).

### E17 Fiche d'un compte
`accounts_ui.rs:456`. Fil **‹ Comptes › Prénom**. En-tête avatar + identifiant ; bandeau orange si désactivé ; cartes **Téléphone relié** (`presence_ui.rs:132`), **Connexions de X** (liste avec **Couper**), **Gérer le compte** (mot de passe + accès).
| état | capture |
|---|---|
| E17.a Compte actif, normal | 20, 20b |
| E17.b Formulaire « Nouveau mot de passe… » ouvert (champs, **Annuler**, **Enregistrer le mot de passe**) | 21 |
| E17.c Compte désactivé (bandeau, bouton **Réactiver le compte**) | pas capturé |
| E17.d Seul compte actif : « Désactiver le compte… » grisé + phrase | pas capturé |
| E17.e Téléphone relié : aucune box / pas de téléphone / téléphone / sélecteur ouvert (radios, **Annuler**, **Enregistrer**, erreur) | pas capturé |
| E17.f Aucune connexion ouverte | pas capturé |
| E17.g Coupure en cours (spinner « Coupure de « X »… ») puis notice | pas capturé |
| E17.h Le compte a disparu | retour automatique à la liste |

### E18 Toutes les connexions
`accounts_ui.rs:660`. Fil **‹ Comptes › Toutes les connexions** ; phrase de synthèse ; tableau **Personne · Connexion · Dernier accès · Où · [Couper]** ; deux aides. États : liste (22), vide (centré gris), coupure en cours, notice.

### E19 Présence, box et téléphones
`presence_ui.rs:285`. Fil **‹ Réglages › Présence** ; titre « Présence, box et téléphones » ; quatre blocs : **Box de la maison** (état coloré, rappel « extension Bbox, réglable seulement ici », champs, boutons), case **Changer le mode de la maison selon la présence** + « qui est là », **Téléphones reliés** (tableau + sélecteur), **Téléphones libres sur le Wi-Fi** (+ « À qui est « X » ? »).
| état | contenu | capture |
|---|---|---|
| E19.a Box non reliée | texte d'explication, champs Adresse + Mot de passe d'administration, **Relier la box** (grisé si mot de passe vide) | pas capturé |
| E19.b Box reliée | « mot de passe jamais réaffiché » ; **Changer le mot de passe…** · **Délier la box…** (→ A11) · **Relever maintenant** | 23, 23b (avant le changement « extension ») |
| E19.c Changement du mot de passe | champs + **Annuler** / **Enregistrer le mot de passe** | pas capturé |
| E19.d Opération en cours | spinner « Un instant… » ; tous les boutons grisés | pas capturé |
| E19.e Résultat | notice verte (« La box est reliée. », « La box est déliée : le mode automatique est désactivé. », « Wi-Fi relevé. ») ou rouge | pas capturé |
| E19.f Sélecteur de téléphone / attribution d'un téléphone libre | encadré avec radios, ou liste de prénoms | pas capturé |
| E19.g Serveur absent | « La présence se règle quand le serveur tourne. » | pas capturé |
| E19.h Aucun compte / aucun téléphone libre | phrases grises | pas capturé |

### E20 Agents IA
`agents_ui.rs:104`. Fil **‹ Réglages › Agents IA** ; titre ; intro ; carte **À savoir avant d'allumer** (2 avertissements) ; carte **Accès des agents** (case **Autoriser les agents IA**, `switch_text`, **Tout couper** → A12) ; carte **Ce que les agents ne touchent pas** ; carte **Tous les agents** ; notice ; aide « Ce que font les agents se lit dans l'onglet Activité, filtre « Agents d'IA ». »
| état | capture |
|---|---|
| E20.a Éteint, listes vides | 24, 24b |
| E20.b Édition des listes (tableau Appareil · Jamais · Sensible, propositions cochées d'avance, **Annuler · Cocher les propositions · Enregistrer**) | 25, 25b |
| E20.c Allumé, listes réglées, agents listés (nom, propriétaire · droits, appareils, dernier appel · expiration, **Révoquer** → A10) | 26, 26b |
| E20.d Listes illisibles (rouge « entrée illisible… ») | pas capturé |
| E20.e Aucun agent | pas capturé |
| E20.f Agent expiré (pastille « expiré ») | pas capturé |
| E20.g Notice (listes enregistrées, agent révoqué, erreur) | pas capturé |
| E20.h Serveur arrêté | « Le serveur ne tourne pas : les agents se règlent quand il tourne. » |
| E20.i Aucun appareil à classer | phrase d'aide |
Relecture automatique toutes les 2 s (l'édition en cours n'est pas écrasée).

### Alertes natives (rfd, bloquent le fil principal)
| id | titre | boutons | déclencheur | fichier | capture |
|---|---|---|---|---|---|
| A01 | Quitter Ostal Server ? (pendant l'installation : Quitter avant la fin de l'installation ?) | Annuler / Quitter | menu « Quitter Ostal Server… » (⌘Q), serveur en marche, au démarrage ou en installation ; aucune alerte à l'arrêt | `confirm.rs` | pas capturé |
| A02 | Supprimer le code ? | Annuler / Supprimer | E12.4 « Supprimer le code… » | `confirm.rs` | pas capturé |
| A03 | Révoquer le jeton de lecture ? | Annuler / Révoquer | E12.4 | idem | pas capturé |
| A04 | Abandonner la reprise de sauvegarde ? | Annuler / Abandonner | E02.d | idem | pas capturé |
| A05 | Révoquer cet appareil ? | Annuler / Révoquer | E12.3 | idem | pas capturé |
| A06 | Supprimer la caméra X ? | Annuler / Supprimer | E10 | idem | 10 |
| A07 | Retirer la clé ? | Annuler / Retirer | E11 | idem | pas capturé |
| A08 | Désactiver le compte de X ? | Annuler / Désactiver | E17 | idem | pas capturé |
| A09 | Couper la connexion « X » ? | Annuler / Couper | E17, E18 | idem | pas capturé |
| A10 | Révoquer l'agent « X » ? | Annuler / Révoquer | E20 | idem | pas capturé |
| A11 | Délier la box ? | Annuler / Délier | E19 | idem | pas capturé |
| A12 | Tout couper ? (3 variantes selon le nombre d'agents) | Annuler / Tout couper | E20 | idem | 27 |
| A13 | Sélecteur de fichier « Choisir une sauvegarde Ostal » (Finder) | Ouvrir / Annuler | E02 « Reprendre une sauvegarde… » | `pages.rs:651` | pas capturé |
Règle : Annuler est le bouton par défaut (premier) ; Échap et fermeture annulent. Aucune alerte pour : Délier une adresse publique (« Effacer »), « Aucun relais », « Créer un nouveau code… » (confirmation en ligne), Désactiver l'accès à distance, Supprimer des listes, annulation d'un formulaire de caméra non enregistré.

### Autres surfaces externes ouvertes par l'app
- Console Anthropic, site Tailscale, page d'autorisation Tailscale (navigateur) : `system::open_help`/`open_url`.
- « Essayer sur ce Mac » (adresse web de l'app web) : navigateur.
- Guide illustré Raccourcis (GitHub, `docs/modes.md`) : navigateur.
- Journal (fichier de log) : éditeur/Console par défaut ; dossier des données : Finder.

---

## 2. Menu de la barre de menus

Icône : 4 variantes (`status.rs:IconKind`) : Démarrage/arrêt en cours, En marche, À regarder (Attention), Problème. Infobulle : « Ostal Server : titre » puis une ligne « Titre : texte » par sujet en alerte. Un clic sur l'icône ouvre le menu (pas la fenêtre).
Le menu est calculé par `menu::build` (`menu.rs:92`) et mis à jour sur place (jamais reconstruit pendant qu'il est ouvert).

### M01 Menu, serveur en marche
| ligne | type | note |
|---|---|---|
| Titre : « La maison va bien. » / « Une chose à regarder » / « Deux choses à regarder » / « N choses à regarder » | info grisée | |
| (si alerte) phrase du problème prioritaire | info grisée | remplace la ligne du sujet concerné |
| Appareils : N sur N joignables | info grisée | |
| Caméras : … (jusqu'à 5 fragments : en service, injoignables, éteintes, pas vérifiées, détection active/indisponible/suspendue) | info grisée | absente tant que le résumé caméras n'est pas lu |
| Accès à distance : vérification… / activé / désactivé / pas configuré / (alertes) | info grisée | |
| Présence : … (4 variantes) | info grisée | toujours présente quand le serveur tourne |
| Ancienne application : … | info grisée | seulement en cas de doute |
| **Action unique** (si une ligne exige l'attention) | cliquable | libellés ci-dessous |
| séparateur | | |
| **Mode de la maison : X** | sous-menu | Présent / Absent / Nuit / Vacances, coche sur l'actuel (M02) |
| séparateur | | |
| **Ouvrir Ostal Server…** | cliquable | ouvre la fenêtre sur Vue d'ensemble |
| **Connecter un Mac ou un iPhone…** | cliquable | ouvre Connexion |
| **Caméras…** | cliquable | ouvre Caméras |
| **Réglages…** (⌘,) | cliquable | ouvre Réglages |
| séparateur | | |
| **Quitter Ostal Server…** (⌘Q) | cliquable | A01 |
Aucune entrée pour Appareils, Activité (onglet absent du menu) ni pour les sous-pages (Comptes, Présence, Agents IA).
Libellés de l'action unique (la première ligne en alerte l'emporte) : « Voir l'appareil injoignable… » / « Voir les appareils injoignables… » (→ Appareils) ; « Voir la caméra injoignable… » / « Voir les caméras injoignables… » / « Voir la détection… » (→ Caméras) ; « Voir l'accès à distance… » (Tailscale déconnecté, Funnel) / « Terminer l'accès à distance… » (autorisation) (→ Connexion) ; « Voir la présence… » / « Donner le nouveau mot de passe… » (→ Réglages, onglet seulement, la sous-page Présence n'est pas ouverte, contrairement à la Vue d'ensemble). Les lignes de niveau Info (« Ajouter un appareil… », « Ajouter une caméra… », « Relier la box… ») n'apparaissent pas dans le menu.
| état du menu | différences | capture |
|---|---|---|
| M01.a Tout va bien | titre + 4 lignes + sous-menu + 4 items | 28 |
| M01.b Une ou deux choses à regarder | titre + phrase + lignes + **action** | pas capturé (la Vue d'ensemble 04 montre le même contenu) |
| M01.c Démo | identique à M01.a ; Quitter sans alerte (A01 absente) | (toutes les captures) |
| M01.d Mode en échec | aucun changement visible dans le menu ; l'erreur n'est montrée que dans la fenêtre si elle est ouverte | pas capturé |

### M02 Sous-menu « Mode de la maison : X »
Quatre cases à cocher (Présent, Absent, Nuit, Vacances), coche sur le mode actuel. Un clic change le mode tout de suite (`hub.set_mode`, source « ServerApp »). Cliquer sur le mode déjà coché ne fait rien (la coche est remise). Capture 29.

### M03 Menu, serveur à l'arrêt (Blocked / Problem / NeedsSetup / Starting / Stopping)
- Titre : « Démarrage en cours… » / « Arrêt en cours… » / « Installation à terminer » / « Le serveur est à l'arrêt » (Blocked et Problem).
- Ligne de cause : « Il reste : votre compte » (ou « votre maison ») ; à l'arrêt, une phrase courte selon la cause (`Blocker` ou `Failure.menu`).
- Actions : « Reprendre l'installation… » ; à l'arrêt, **Réessayer maintenant** (absent quand il faut quitter avant d'agir), « Voir comment le relancer… » et « Ouvrir le journal technique ».
- Pas de sous-menu Mode, pas de « Connecter… », pas de « Caméras… ».
- Items : **Ouvrir Ostal Server…**, **Réglages…** (⌘,), **Quitter Ostal Server…** (⌘Q).
Capture 43 (Blocked). Les autres variantes : pas capturées.

### Ce que fait chaque clic (`ui.rs:845`, `do_action`)
- **Action unique** (`Fix`) : `open_from_menu(onglet de la ligne)` : amène la fenêtre au premier plan sur cet onglet.
- **Ouvrir / Connecter / Caméras / Réglages** : `open_from_menu(onglet)`. Si une saisie est en cours (formulaire caméra, page Descriptions, ajout de compte ou nouveau mot de passe en cours, mot de passe de la box, édition des listes d'agents), la fenêtre revient au premier plan **sans changer de page** : le clic sur l'entrée est donc ignoré en silence (`ui.rs:166`).
- **Mode X** : change le mode ; en cas d'échec, la notice rouge n'apparaît que dans la fenêtre (cachée, donc non vue).
- **Quitter…** : A01 (bloque le fil principal), sauf serveur à l'arrêt ou démo : sortie directe ; confirmation → arrêt propre du serveur (jusqu'à 20 s) puis sortie.
- La fenêtre s'ouvre aussi toute seule : à la phase `NeedsSetup`, et à la fin d'une configuration (E06) ; `--open <onglet>` au lancement (essais).

---

## 3. Graphe de navigation actuel

Notation : `source → cible : déclencheur`. « auto » = sans action de l'utilisateur. « tab » = clic sur l'onglet de la barre.

### 3.1 Entrées, fermetures, global
1. (lancement) → icône seule, fenêtre cachée : auto
2. icône → M01/M03 : clic sur l'icône de la barre de menus
3. M01/M03 « Ouvrir Ostal Server… » → E07 (ou la page en cours si saisie non enregistrée)
4. M01 « Connecter un Mac ou un iPhone… » → E12
5. M01 « Caméras… » → E09
6. M01/M03 « Réglages… » (⌘,) → E14
7. M01/M03 action unique « Voir/Terminer/Donner… » → E08, E09, E12 ou E14 (selon la ligne) ; M03 « Terminer la configuration… / Voir pourquoi… / Voir le problème… » → E07
8. M01 sous-menu Mode → changement de mode (reste sur place, aucune fenêtre)
9. M01/M03 « Quitter Ostal Server… » (⌘Q) → A01 → (Quitter) → sortie ; (Annuler) → retour
10. phase NeedsSetup → E02 (ou E05 si l'identité existe) : auto, la fenêtre s'ouvre
11. phase Running à la fin d'une configuration → E06 : auto, la fenêtre s'ouvre
12. toute page → fenêtre cachée : croix rouge (le serveur continue ; le jeton de mode éventuel affiché est perdu)
13. E06 → fenêtre cachée : « Terminer » (sans transition)
14. toute page, C03 → sortie de l'app : « Quitter la démonstration » (sans confirmation)
15. barre d'onglets → E07/E08/E09/E12/E13/E14 : tab ; **efface sans demander** tout formulaire en cours et ferme toute sous-page ; cliquer l'onglet déjà actif depuis une sous-page de Réglages, Descriptions revient à la racine ; cliquer l'onglet Caméras depuis le formulaire E10 ne fait rien (la condition `open_tab` ne regarde pas le formulaire de caméra)
16. E08/E09/E12/E20(serveur arrêté) → E07 : « Voir la vue d'ensemble » (carte `needs_server`)
17. C04 notice → même page : « Réessayer » (rejoue l'opération) ou « ✕ » (ferme)

### 3.2 Première installation
18. E02 → A13 : « Reprendre une sauvegarde… »
19. A13 → E02 (annulation) ; A13 → E02.c (lecture) → E03 : fichier valide, auto ; → E02.e : fichier inutilisable, auto
20. E02 → E04 : « Créer une nouvelle maison… »
21. E02 → A04 → E01.b → E02 : « Abandonner la reprise de sauvegarde… »
22. E02 → (autre processus, démo) : « Essayer avec des appareils simulés » ; E02 → ferme la démo : « Fermer la démonstration »
23. E03 → E02 : « Retour »
24. E03 → E01.a → (relance de la décision de démarrage) : « Reprendre cette sauvegarde » (case(s) cochées) ; puis E03 se referme sur E02
25. E04 → E02 : « Retour »
26. E04 → E01.c → E05 : « Créer une nouvelle maison »
27. E05 → E01.d → E06 : « Créer le compte » (le serveur démarre, phase Running, auto)
28. E06 → fenêtre cachée : « Terminer » ou croix

### 3.3 Vue d'ensemble
29. E07 → E08 : bouton « Voir » / « Voir l'appareil injoignable… » de la ligne Appareils
30. E07 → E09 : bouton de la ligne Caméras (« Voir », « Voir la caméra injoignable… », « Ajouter une caméra… », « Voir la détection… »)
31. E07 → E12 : bouton de la ligne Accès à distance (« Voir », « Configurer », « Voir l'accès à distance… », « Terminer l'accès à distance… »)
32. E07 → E19 : tout bouton de la ligne Présence (« Voir », « Voir la présence… », « Donner le nouveau mot de passe… », « Relier la box… ») ouvre Réglages puis la sous-page Présence (`go_presence`, `pages.rs:~940`). Le menu, lui, n'ouvre que la racine E14 pour les mêmes libellés
33. E07 → E07 : boutons Présent/Absent/Nuit/Vacances (change le mode)
34. E07 → E12 : « Connecter un ordinateur de la maison » et « Utiliser l'iPhone même hors de la maison » (même cible, la carte ouverte reste celle de l'état précédent, **la carte iPhone ne s'ouvre pas**)
35. E07 → E08 : « Ajouter un appareil » (pli Ajouter un appareil non déplié)
36. E07 → E09 : « Ajouter ou régler une caméra » (liste, pas le formulaire)
37. E07 → E14 : « Changer mon mot de passe » et « Comprendre une panne » (racine de Réglages ; il faut ensuite aller dans Comptes puis la fiche, ou défiler jusqu'à Dépannage)
38. E07.i → E07.i : « Réessayer maintenant » (retente le démarrage, `Cmd::Retry`) ; E07.j → idem : « Réessayer »
39. E07.i/E07.j → éditeur de log : « Détail technique dans le journal »

### 3.4 Appareils, Caméras
40. E08 → E08 : « Réessayer » d'un appareil ; pli « Ajouter un appareil » (déplier)
41. E09 → E10 : « Ajouter une caméra… » (ajout) ou « Modifier… » (modification)
42. E09 → E11 : « Configurer… » (Descriptions)
43. E10 → E09 : « Enregistrer » (succès) / « Annuler » (sans confirmation si saisie non enregistrée) / « Supprimer cette caméra… » → A06 → (Supprimer)
44. E10 → E10 : « Tester » (résultat sous chaque adresse) ; « Enregistrer » en échec
45. E11 → E09 : « ‹ Retour aux caméras » ; E11 → A07 : « Retirer la clé… » ; E11 → console Anthropic : « Ouvrir la console Anthropic »

### 3.5 Connexion
46. E12 carte N → carte M : clic sur l'en-tête (une seule ouverte ; cliquer l'ouverte la replie)
47. E12.2 → navigateur : « Ouvrir le site de Tailscale », « Ouvrir la page d'autorisation », « Essayer sur ce Mac »
48. E12.2 → E12.2 : « C'est fait, vérifier », « Vérifier de nouveau », « Activer… », « Désactiver… »
49. E12.3 → A05 : « Révoquer… » (appareil abonné)
50. E12.4 → A03 : « Révoquer… » (jeton de lecture) ; → A02 : « Supprimer le code… » ; → inline : « Créer un nouveau code… » ; → navigateur : « Ouvrir le guide illustré »
51. E12.1 / E12.4 → (texte) « Mot de passe oublié ? … dans l'onglet Réglages » : aucun lien, renvoi textuel

### 3.6 Réglages et sous-pages
52. E14 → E15 : « Gérer les comptes… »
53. E14 → E19 : « Régler la présence… »
54. E14 → E20 : « Régler les agents IA… »
55. E14 → éditeur de log / Finder : « Ouvrir le journal » / « Montrer le dossier des données »
56. E14 → E14 : « Enregistrer », « Effacer », « Aucun relais », case de démarrage
57. E15 → E14 : « ‹ Réglages » ; E15 → E16 : « + Ajouter un compte » ; E15 → E17 : « Modifier » ; E15 → E18 : « Voir toutes les connexions (N) ›»
58. E16 → E15 : « Annuler », « ‹ Comptes », ou « Créer le compte » (succès, notice verte)
59. E17 → E15 : « ‹ Comptes » ; E17 → E17 : « Nouveau mot de passe… », « Annuler », « Enregistrer le mot de passe », « Réactiver le compte », sélecteur de téléphone (« Changer », « Enregistrer », « Annuler ») ; E17 → A08 : « Désactiver le compte… » ; E17 → A09 : « Couper »
60. E18 → E15 : « ‹ Comptes » ; E18 → A09 : « Couper »
61. E19 → E14 : « ‹ Réglages » ; E19 → A11 : « Délier la box… » ; E19 → E19 : « Changer le mot de passe… », « Relier la box », « Relever maintenant », « Attribuer… », « Changer »
62. E20 → E14 : « ‹ Réglages » ; E20 → A12 : « Tout couper » ; E20 → A10 : « Révoquer » ; E20 → E20 : case « Autoriser les agents IA » (allumer avec listes vides ouvre l'édition des listes automatiquement) ; « Régler les listes… », « Cocher les propositions », « Annuler », « Enregistrer »
63. E17 (carte Téléphone relié, sans box) → texte « Reliez-la dans Réglages › Présence » : renvoi textuel sans lien
64. E20 → E13 : renvoi textuel « onglet Activité, filtre Agents d'IA » sans lien ; E13 n'a aucun lien sortant

### 3.7 Boucles et impasses relevées
- Les sous-pages (Comptes, Présence, Agents IA) ne sont ouvrables que depuis Réglages ou, pour Présence, depuis la ligne Présence de la Vue d'ensemble ; le menu n'y mène jamais.
- Le menu ne mène pas à Appareils ni à Activité, et pas à une sous-page.
- Le menu garde la saisie en cours (ignore le clic) ; la barre d'onglets la jette sans demande : deux règles opposées.
- Nouvelle confirmation « inline » (nouveau code secret, remplacement de maison) et alertes natives pour les autres gestes : deux grammaires de confirmation.
- Sans serveur, Appareils, Caméras et Connexion montrent la même carte d'impasse ; Activité et Réglages restent affichés.

---

## 4. Zones du produit hors de l'app du Mac

| zone | où elle se règle | trace dans l'app du Mac |
|---|---|---|
| **Extension Météo** (Open-Meteo) : interrupteur, recherche de lieu, relevé affiché | app web, Réglages de compte > « Extensions » (`crates/server/web/app.js:1682-2025`, `extensions.js`) ; API `PUT /api/extensions/weather` | **aucune** : le Mac ne mentionne pas la météo. Phrases d'état : « Désactivée : Ostal n'appelle pas Open-Meteo. », « Premier relevé en cours… », « Dernier relevé à HH:MM… » |
| **Extension Somfy** (cloud TaHoma/Overkiz) : identifiant + mot de passe du compte, choix des appareils, « Actualiser » | app web, même page « Extensions » ; secrets jamais relus | **aucune** : le Mac ne dit pas qu'un cloud tiers est appelé ; ses confidentialités (`welcome.rs`: PRIVACY_EXCEPTIONS) ne citent ni Open-Meteo ni Somfy |
| **Extension Bbox** : état en lecture seule dans l'app web | liaison/déliaison **seulement** sur le Mac : E19 « Box de la maison » ; l'app web renvoie à « Ostal Server (Réglages › Présence) » | présente (E19, E07 ligne Présence, E17 carte Téléphone relié) ; seule extension du Mac |
| Sauvegarde / export (`.ostal`) | app client Mac Ostal, menu Fichier → « Exporter mes données… » (`crates/client/src/ui/native_menu.rs:415`, `shell.rs:159`) | E14 section **Sauvegarde** (texte seul, aucun bouton) ; l'import se fait au premier lancement (E02/E03) |
| Pilotage et ajout d'appareils, plan, règles, historique des capteurs | app client Mac et app web | E08 « Pour voir et piloter vos appareils, utilisez Ostal… » ; pli « Ajouter un appareil » (3 étapes dans l'app Maison puis Ostal) |
| Création des agents d'IA (« Mes agents ») | app web (Réglages de compte) | E20 : « Chaque personne crée ses agents dans l'app web » |
| Abonnement aux notifications push | app web de l'appareil (Appareils › Notifications) | E12.3 : liste et révocation seulement |
| Installation des raccourcis par personne (« Widgets et raccourcis ») | app web | E12.4 : renvoi vers l'app web ; l'URL à saisir est donnée à la main |
| Mon téléphone (association Wi-Fi par personne) | app web (« Mon téléphone ») et E17 | doublon : assigné depuis l'app web ET depuis les fiches de comptes du Mac |
| Raccourcis/automatisations sur iPhone (Absent/Présent) | iPhone, app Raccourcis | E12.4 étape 3 (tableau URL/Méthode/En-tête/Corps) |

---

## 5. Totaux

| mesure | total |
|---|---|
| Écrans et pages de la fenêtre (E01 à E20, sous-pages et formulaires plein écran compris) | **20** : 6 de première installation (E01 à E06), 6 onglets racines (E07 Vue d'ensemble, E08, E09, E12, E13, E14), 2 sous-pages de Caméras (E10, E11), 6 sous-pages de Réglages (E15 à E20) |
| Plis et cartes dépliables | 4 cartes de Connexion + 1 pli Vue d'ensemble + 1 pli Appareils + 3 plis du formulaire de caméra (Détection, zones, Aqara) = **9** |
| Alertes natives | **13** (A01 quitter, A02 à A12 onze confirmations, A13 sélecteur de fichier) |
| Menus | **3** (M01 principal en marche, M02 sous-menu Mode, M03 principal à l'arrêt) |
| Composants transversaux | **4** (C01 spinner, C02 bandeau migré, C03 bandeau démo, C04 notice locale) |
| États recensés dans les écrans (tableaux E01 à E20) | **132** |
| États du menu (M01 : 4, M02 : 1, M03 : 5 titres) | **10** |
| États d'alertes (13 alertes, A12 en 3 variantes) | **15** |
| **Total des états** | **157** (hors 4 composants) |
| Lignes du graphe de navigation (section 3) | **64** lignes (environ 110 arêtes distinctes, les lignes groupant des boutons de même cible) |
| Captures existantes | 58 PNG, qui couvrent environ 38 des 157 états ; ceux qui ne sont pas capturés sont signalés « pas capturé » (les états d'erreur, de chargement, d'arrêt hors Blocked, de formulaire invalide, les alertes sauf A06 et A12, le menu en alerte, la Phase Problem, la section Relais de confiance, la page Présence version « extension ») |
| Écrans sans aucune capture | E01, E03 (2 sur 20) ; tous les autres ont au moins une capture |

Points saillants relevés en lisant le code (pour la phase de conception) :
1. Deux règles opposées pour la saisie en cours : le menu l'épargne (clic ignoré), la barre d'onglets la jette sans prévenir.
2. Le menu ne mène ni à Appareils, ni à Activité, ni aux sous-pages ; la ligne Présence du menu n'ouvre que la racine de Réglages.
3. Sur la Vue d'ensemble, « Utiliser l'iPhone même hors de la maison » ouvre Connexion sans ouvrir la carte iPhone ; « Changer mon mot de passe » ouvre Réglages à la racine (trois clics plus loin).
4. Notices d'erreur de réglage de mode : seulement dans la fenêtre, jamais dans le menu ; cachée, elle est invisible.
5. Deux grammaires de confirmation : alerte native et confirmation en ligne (nouveau code secret, remplacement de maison).
6. L'app du Mac ne mentionne ni Météo ni Somfy (cloud Overkiz) alors qu'elles appellent des services tiers ; seule la Bbox y est réglable.
7. « Terminer » (E06) et la croix cachent la fenêtre sans transition ni rappel de ce qu'il reste.
8. Réglages empile 8 sections et 3 sous-pages ; Connexion mélange la configuration (Tailscale, jeton) et l'aide (étapes de l'ordinateur).
9. Beaucoup de renvois sont textuels (« dans Réglages › Présence », « onglet Activité, filtre Agents d'IA », « dans l'onglet Réglages ») : aucun lien.
