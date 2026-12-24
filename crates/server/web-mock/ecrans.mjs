// La table des écrans à capturer et à comparer aux maquettes. À CORRIGER ICI quand l'app change :
// un sélecteur qui ne trouve rien ne casse rien, l'écran est marqué « non atteint » (avec l'étape
// qui a manqué) dans le rapport.
//
// Un écran :
//   nom        nom du fichier PNG (app/<nom>.png et maquette/<nom>.png) et de la ligne du rapport
//   scenario   scénario du serveur de test (voir serveur.mjs), « normal » par défaut
//   theme      "sombre" (défaut) ou "clair"
//   session    false : pas de jeton enregistré (écrans de connexion)
//   taille     [largeur, hauteur], [393, 852] par défaut
//   zonesSures { top, bottom, left, right }, { 54, 34, 0, 0 } par défaut (GABARIT-MOBILE.md)
//   pwa        true : l'app se croit installée (écran d'accueil), notifications autorisées et abonnée
//   langueUA   "iphone" (défaut) : l'app se croit sur un iPhone (cartes « Installer »…)
//   graines    { clé: valeur } en plus dans le stockage local ; `telephonePlusTard: false` pour que la
//              question « Lequel est votre téléphone ? » s'ouvre d'elle-même
//   etapes     voir ci-dessous
//   attente    pause avant la capture (ms), 700 par défaut
//   maquette   { fichier, phone, taille } : le fichier de docs/refonte-mobile/canvas/project/ ;
//              `phone` : numéro (à partir de 0, de gauche à droite) du téléphone d'une planche
//
// Une étape est un objet ; un sélecteur est une chaîne CSS, ou { texte, avec, dans, exact, n } (le
// plus petit élément visible dont le texte contient `texte` — et `avec` — dans `dans`, le n-ième),
// (`interactif: true` : seulement parmi les boutons et liens) ou { aria } (aria-label). Plusieurs sélecteurs dans un tableau : le premier qui existe.
//   { attendre: sel, delai }      attend un élément visible (6 s par défaut)
//   { clic: sel }                 touche l'élément (événements tactiles)
//   { appuiLong: sel }            appui de 650 ms
//   { ouvrirFiche: sel }          appui long, sinon toucher : ce qui ouvre la fiche d'un appareil
//   { saisir: sel, texte }        tape du texte dans un champ
//   { toucher: sel, dx, dy }      touche à (dx, dy) ∈ [0, 1] de l'élément (curseur d'un graphique)
//   { defiler: sel | null, y }    fait défiler
//   { scenario: nom }             change de scénario en cours de route
//   { verifier: expr, message }   l'écran est « non atteint » (avec le message) si l'expression est fausse
//   { pause: ms }  { taillePolice: "23px" }  { js: "expression" }
//   { attendreAbsent: sel }       attend qu'un élément disparaisse
// `optionnel: true` sur une étape : un échec est ignoré.

const lampe = { texte: "Plafonnier" };
const charge = [{ attendre: lampe }, { pause: 500 }];

const barre = "nav, [role=tablist], #tabs";
/** Un onglet de la barre du bas, d'après son nom (ancien et nouveau libellés). */
const onglet = (id, ...noms) => ({ clic: [`#tabs [data-tab="${id}"]`, ...noms.map((n) => ({ texte: n, dans: barre }))] });
const onglets = {
  maison: onglet("devices", "Maison", "Appareils"),
  temperatures: onglet("temps", "Températures", "Temp."),
  cameras: onglet("cameras", "Caméras"),
  // Plus d'onglet Plan (8/12) : le Plan est la vue « Plan » de Maison (segment Liste · Plan sous le titre).
  plan: { clic: ['#vue-seg [data-vue="plan"]', { texte: "Plan", dans: ".maison-bar" }, '#tabs [data-tab="plan"]'] },
};

const reglages = { clic: [{ aria: "Réglages" }, { texte: "Réglages", dans: "header, #topbar, [role=banner]" }, { texte: "Réglages" }] };
const ouvrirReglages = [reglages, { attendre: [{ texte: "Se déconnecter" }, { texte: "Notifications" }] }, { pause: 400 }];

// Le menu Affichage (bouton de la barre de Maison, Liste seulement) et le mode Modifier qu'il ouvre (« Modifier mon ordre… »).
const ouvrirAffichage = [{ clic: ["#affichage-open", { aria: "Affichage" }] }, { attendre: { texte: "Trier les pièces" } }, { pause: 400 }];
const groupe = JSON.stringify({ vue: "liste", grouper: true, tri: "plan", dernierEtage: null });
const TABLETTE = [900, 1180];
const BUREAU = [1440, 900];
const SANS_ZONES = { top: 0, bottom: 0, left: 0, right: 0 };

const fiche = (cible, marque) => [...charge, { ouvrirFiche: cible, marque: marque ?? [{ texte: "Informations techniques" }, "#sheet:not([hidden])"] }, { pause: 500 }];

const pageReglages = (rang, attendu) => [...charge, ...ouvrirReglages, { clic: { texte: rang } }, { attendre: attendu }];
const planche = (fichier, phone) => ({ fichier, phone });

export default [
  // ---- les écrans à un téléphone ----
  { nom: "Maison", maquette: { fichier: "Mob-Maison.dc.html" }, etapes: charge },
  { nom: "Maison-clair", theme: "clair", maquette: { fichier: "Mob-Maison-clair.dc.html" }, etapes: charge },
  { nom: "Maison-alerte", scenario: "alerte", maquette: { fichier: "Mob-Maison-alerte.dc.html" }, etapes: [{ attendre: lampe }, { attendre: { texte: "ne répond plus" }, optionnel: true }, { pause: 500 }] },
  { nom: "Temperatures", scenario: "meteo", maquette: { fichier: "Mob-Temperatures.dc.html" }, etapes: [...charge, onglets.temperatures, { attendre: { texte: "Salon" } }, { pause: 1200 }] },
  { nom: "Cameras", maquette: { fichier: "Mob-Cameras.dc.html" }, etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 800 }] },
  { nom: "Plan", maquette: { fichier: "Mob-Plan.dc.html" }, etapes: [...charge, onglets.plan, { attendre: { texte: "Salon" } }, { pause: 800 }] },
  { nom: "Evenements", maquette: { fichier: "Mob-Evenements.dc.html" }, etapes: [...charge, onglets.cameras, { clic: [{ aria: "Événements" }, { texte: "Événements", dans: "main, #view, [role=main]" }] }, { attendre: { texte: "Personne" } }, { pause: 800 }] },
  { nom: "Fiche-lampe", maquette: { fichier: "Mob-Fiche-lampe.dc.html" }, etapes: fiche({ texte: "Plafonnier" }) },
  { nom: "Fiche-volet", maquette: { fichier: "Mob-Fiche-volet.dc.html" }, etapes: fiche({ texte: "Volet", avec: "35 %" }) },
  { nom: "Fiche-prise", maquette: { fichier: "Mob-Fiche-prise.dc.html" }, etapes: fiche({ texte: "Frigo" }) },
  { nom: "Fiche-capteur", maquette: { fichier: "Mob-Fiche-capteur.dc.html" }, etapes: [...fiche([{ texte: "Pile faible", dans: "main, #view, [role=main]" }, { texte: "Thermomètre", avec: "pile faible" }]), { pause: 800 }] },
  { nom: "Fiche-muet", scenario: "alerte", maquette: { fichier: "Mob-Fiche-muet.dc.html" }, etapes: fiche([{ texte: "Volet", avec: "ne répond plus", interactif: true }, { texte: "Volet", avec: "injoignable", interactif: true }]) },
  { nom: "Mode", maquette: { fichier: "Mob-Mode.dc.html" }, etapes: [...charge, { clic: ["#mode-chip", { aria: "Mode de la maison" }, { texte: "Présent", dans: "header, #topbar, [role=banner]" }] }, { attendre: { texte: "Vacances" } }, { pause: 500 }] },
  { nom: "Reglages", pwa: true, maquette: { fichier: "Mob-Reglages.dc.html" }, etapes: [...charge, ...ouvrirReglages] },
  { nom: "Connexion", session: false, maquette: { fichier: "Mob-Connexion.dc.html" }, etapes: [{ attendre: { texte: "Se connecter" } }] },
  { nom: "Camera-grand", taille: [852, 393], zonesSures: { top: 0, bottom: 21, left: 59, right: 59 }, maquette: { fichier: "Mob-Camera-grand.dc.html", taille: [852, 393] },
    etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 600 }, { clic: [".cam.ok", { texte: "Garage" }] }, { pause: 1200 }] },

  // ---- Mob-Maison-etats : sans plan, chargement, grand texte ----
  { nom: "Maison-sans-plan", scenario: "sans-plan", maquette: planche("Mob-Maison-etats.dc.html", 0), etapes: charge },
  { nom: "Maison-chargement", scenario: "froid", maquette: planche("Mob-Maison-etats.dc.html", 1), etapes: [{ pause: 900 }], attente: 100 },
  { nom: "Maison-grand-texte", maquette: planche("Mob-Maison-etats.dc.html", 2), etapes: [...charge, { taillePolice: "23px" }, { pause: 600 }] },

  // ---- Mob-Maison-modifier : l'ordre des pièces (le téléphone 3, Chambre saisie en plein glissement, n'est pas atteignable : la capture ne sait que toucher) ----
  // Depuis le 8/12, le lien est dans le menu Affichage (« Modifier mon ordre… ») : l'écran du lien montre ce menu.
  { nom: "Maison-modifier-lien", maquette: planche("Mob-Maison-modifier.dc.html", 0), etapes: [...charge, ...ouvrirAffichage] },
  { nom: "Maison-modifier-repos", maquette: planche("Mob-Maison-modifier.dc.html", 1), etapes: [...charge, ...ouvrirAffichage, { clic: { texte: "Modifier mon ordre" } }, { attendre: { texte: "Terminé" } }, { pause: 500 }] },

  // ---- Décisions du 8/12 (planches D-* du canevas « Refonte d'Ostal », pas de maquette ici) ----
  { nom: "Maison-Plan", scenario: "etages", etapes: [...charge, onglets.plan, { attendre: { texte: "Chambre 1" } }, { pause: 800 }] },
  { nom: "Affichage", scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, ...ouvrirAffichage] },
  { nom: "Maison-groupee", scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, { attendre: { texte: "Rez-de-chaussée ·" } }, { pause: 400 }] },
  { nom: "Maison-groupee-modifier", scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, ...ouvrirAffichage, { clic: { texte: "Modifier mon ordre" } }, { attendre: { texte: "Terminé" } }, { pause: 500 }] },

  // ---- Grands écrans (PR 3) : tablette 900 × 1180 et bureau 1440 × 900, sans zones sûres ----
  { nom: "Tablette-Maison", taille: TABLETTE, zonesSures: SANS_ZONES, scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, { attendre: { texte: "Rez-de-chaussée ·" } }, { pause: 600 }] },
  { nom: "Tablette-Affichage", taille: TABLETTE, zonesSures: SANS_ZONES, scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, ...ouvrirAffichage] },
  { nom: "Tablette-Plan", taille: TABLETTE, zonesSures: SANS_ZONES, scenario: "etages", etapes: [...charge, onglets.plan, { attendre: { texte: "Chambre 1" } }, { pause: 800 }] },
  { nom: "Bureau-Maison", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "etages", etapes: [...charge, { pause: 600 }] },
  { nom: "Bureau-Maison-groupee", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "etages", graines: { "ostal.vue": groupe }, etapes: [...charge, { attendre: { texte: "Rez-de-chaussée ·" } }, { pause: 600 }] },
  { nom: "Bureau-Fiche", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "etages", etapes: [...charge, { clic: { texte: "Plafonnier" } }, { attendre: { texte: "Informations techniques" } }, { pause: 600 }] },
  { nom: "Bureau-Plan-Fiche", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "etages", etapes: [...charge, onglets.plan, { attendre: { texte: "Chambre 1" } }, { pause: 600 }, { clic: ".plan .pi[data-id]" }, { attendre: { texte: "Informations techniques" } }, { pause: 900 }] },
  { nom: "Bureau-Affichage", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "etages", etapes: [...charge, ...ouvrirAffichage] },
  { nom: "Bureau-Temperatures", taille: BUREAU, zonesSures: SANS_ZONES, scenario: "meteo", etapes: [...charge, onglets.temperatures, { attendre: { texte: "Salon" } }, { pause: 1200 }] },
  { nom: "Bureau-Cameras", taille: BUREAU, zonesSures: SANS_ZONES, etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 800 }] },

  // ---- Mob-Temperatures-etats ----
  { nom: "Temperatures-curseur", scenario: "meteo", maquette: planche("Mob-Temperatures-etats.dc.html", 0), etapes: [...charge, onglets.temperatures, { attendre: { texte: "Salon" } }, { pause: 1200 }, { toucher: ["svg[tabindex='0']", "main svg", "svg"], dx: 0.536, dy: 0.5 }, { pause: 500 }] },
  { nom: "Temperatures-7j", scenario: "meteo", maquette: planche("Mob-Temperatures-etats.dc.html", 1), etapes: [...charge, onglets.temperatures, { attendre: { texte: "Salon" } }, { clic: [{ texte: "7 j", exact: true }, { texte: "1 semaine" }, { texte: "7 j" }] }, { pause: 1500 }] },
  { nom: "Temperatures-masquee", scenario: "meteo", maquette: planche("Mob-Temperatures-etats.dc.html", 2), etapes: [...charge, onglets.temperatures, { attendre: { texte: "Chambre" } }, { pause: 1000 }, { clic: { texte: "À l'extérieur", dans: "main, #view, [role=main]" } }, { pause: 600 }] },
  { nom: "Temperatures-sans-meteo", scenario: "normal", maquette: planche("Mob-Temperatures-etats.dc.html", 3), etapes: [...charge, onglets.temperatures, { attendre: { texte: "Chambre" } }, { pause: 1200 }] },
  { nom: "Temperatures-vide", scenario: "vide-temperatures", maquette: planche("Mob-Temperatures-etats.dc.html", 4), etapes: [{ attendre: { texte: "Plafonnier" } }, onglets.temperatures, { attendre: { texte: "Aucun thermomètre" } }, { pause: 400 }] },

  // ---- Mob-Cameras-etats ----
  { nom: "Cameras-connexion", scenario: "camera-connexion", maquette: planche("Mob-Cameras-etats.dc.html", 0), etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 1000 }] },
  { nom: "Cameras-panne", scenario: "camera-panne", maquette: planche("Mob-Cameras-etats.dc.html", 1), etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 1000 }] },
  { nom: "Cameras-codec", scenario: "camera-codec", maquette: planche("Mob-Cameras-etats.dc.html", 2), etapes: [...charge, onglets.cameras, { attendre: { texte: "Garage" } }, { pause: 1000 }] },

  // ---- Mob-Connexion-etats ----
  { nom: "Connexion-erreur", session: false, scenario: "erreur-connexion", maquette: planche("Mob-Connexion-etats.dc.html", 0),
    etapes: [{ attendre: { texte: "Se connecter" } }, { saisir: ["input[name=username]", "input[autocomplete=username]", "input[type=text]"], texte: "Hamdi" }, { saisir: ["input[type=password]"], texte: "mauvais" }, { clic: { texte: "Se connecter", dans: "button" } }, { attendre: { texte: "incorrect" } }, { pause: 300 }] },
  { nom: "Connexion-trop-d-essais", session: false, scenario: "trop-d-essais", maquette: planche("Mob-Connexion-etats.dc.html", 1),
    etapes: [{ attendre: { texte: "Se connecter" } }, { saisir: ["input[name=username]", "input[autocomplete=username]", "input[type=text]"], texte: "Hamdi" }, { saisir: ["input[type=password]"], texte: "mauvais" }, { clic: { texte: "Se connecter", dans: "button" } }, { attendre: { texte: "Trop d'essais" } }, { pause: 300 }] },
  { nom: "Connexion-choix-telephone", graines: { telephonePlusTard: false }, maquette: planche("Mob-Connexion-etats.dc.html", 2), etapes: [{ attendre: { texte: "Lequel est votre téléphone" } }, { pause: 500 }] },

  // ---- Mob-Liaison-perdue ----
  { nom: "Liaison-perdue", maquette: planche("Mob-Liaison-perdue.dc.html", 0), etapes: [...charge, { scenario: "hors-ligne" }, { attendre: [{ texte: "Plus de connexion" }, { texte: "ne répond pas" }], delai: 12000 }, { pause: 600 }] },
  { nom: "Demarrage-froid-0-3s", scenario: "froid", maquette: planche("Mob-Liaison-perdue.dc.html", 1), etapes: [{ pause: 1500 }], attente: 100 },
  { nom: "Demarrage-froid-apres-3s", scenario: "froid", maquette: planche("Mob-Liaison-perdue.dc.html", 2), etapes: [{ pause: 5000 }], attente: 100 },

  // ---- Mob-Alertes ----
  { nom: "Alerte-deconnexion", maquette: planche("Mob-Alertes.dc.html", 0), etapes: [...charge, ...ouvrirReglages, { clic: { texte: "Se déconnecter", exact: true } }, { attendre: { texte: "Il faudra saisir" } }, { pause: 400 }] },
  { nom: "Alerte-retirer-acces", maquette: planche("Mob-Alertes.dc.html", 1), etapes: [...pageReglages("Hamdi", { texte: "Connexions ouvertes" }), { clic: { texte: "Retirer l'accès" } }, { attendre: { texte: "déconnecté tout de suite" } }, { pause: 400 }] },
  { nom: "Alerte-supprimer-evenement", maquette: planche("Mob-Alertes.dc.html", 2), etapes: [...charge, onglets.cameras, { clic: [{ aria: "Événements" }, { texte: "Événements", dans: "main, #view, [role=main]" }] }, { attendre: { texte: "Personne" } }, { clic: { texte: "Personne", avec: "Garage" } }, { clic: { texte: "Supprimer l'événement" } }, { attendre: { texte: "effacés" } }, { pause: 400 }] },
  { nom: "Alerte-commande-refusee", scenario: "commande-erreur", maquette: planche("Mob-Alertes.dc.html", 3), etapes: [...charge, { clic: ["[role=switch]", { texte: "Plafonnier" }] }, { attendre: [{ texte: "Commande non envoyée" }, { texte: "n'a pas pu être envoyée" }], delai: 4000 }, { pause: 200 }] },

  // ---- Mob-Reglages-pages ----
  { nom: "Reglages-notifications", pwa: true, maquette: planche("Mob-Reglages-pages.dc.html", 0), etapes: [...pageReglages("Notifications", { texte: "Me prévenir pour" }), { pause: 400 }] },
  { nom: "Reglages-raccourcis", maquette: planche("Mob-Reglages-pages.dc.html", 1), etapes: pageReglages("Raccourcis et widget", { texte: "Mes raccourcis" }) },
  { nom: "Reglages-compte", maquette: planche("Mob-Reglages-pages.dc.html", 2), etapes: pageReglages("Hamdi", { texte: "Connexions ouvertes" }) },
];
