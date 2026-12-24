// Les captures du README : l'app web sur le serveur de test, avec sa maison inventée. Jamais la vraie maison.
//   node crates/server/web-mock/capture.mjs --sortie /tmp/readme --ecrans crates/server/web-mock/ecrans-readme.mjs --sans-maquettes --sans-mesure
// puis copier /tmp/readme/app/*.png dans docs/screenshots/. Légende des étapes : voir ecrans.mjs.
const SANS_ZONES = { top: 0, bottom: 0, left: 0, right: 0 };
const bureau = { theme: "clair", taille: [1200, 750], zonesSures: SANS_ZONES };
const telephone = { theme: "clair", taille: [375, 667], zonesSures: SANS_ZONES };
const charge = [{ attendre: { texte: "Plafonnier" } }, { pause: 600 }];
const onglet = (nom) => ({ clic: { texte: nom, dans: "#tabs" } });

export default [
  { ...bureau, nom: "maison", scenario: "etages", etapes: [...charge, { clic: { texte: "Plafonnier" } }, { attendre: { texte: "Informations techniques" } }, { pause: 400 }] },
  { ...bureau, nom: "plan", scenario: "etages", etapes: [...charge, { clic: '#vue-seg [data-vue="plan"]' }, { attendre: { texte: "Chambre 1" } }, { pause: 900 }] },
  { ...bureau, nom: "temperatures", scenario: "meteo", etapes: [...charge, onglet("Températures"), { attendre: { texte: "Chambre" } }, { pause: 1200 }] },
  { ...telephone, nom: "alerte", scenario: "alerte", etapes: [...charge, { clic: "#alert-slot button" }, { attendre: { texte: "Vérifier maintenant" } }, { pause: 400 }] },
  { ...telephone, nom: "consommation", scenario: "gaz", etapes: [...charge, { clic: ".energy-row" }, { attendre: { texte: "12 mois" } }, { pause: 600 }] },
  { ...bureau, nom: "automatismes", etapes: [...charge, { clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }, { pause: 300 }, { clic: { texte: "Automatismes" } }, { attendre: { texte: "Entrée éclairée" } }, { pause: 400 }] },
];
