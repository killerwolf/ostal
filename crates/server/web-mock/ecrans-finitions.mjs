// Captures de vérification des finitions de l'interface : des noms longs, des petits écrans, des états rares.
//   node crates/server/web-mock/capture.mjs --sortie /tmp/finitions --ecrans crates/server/web-mock/ecrans-finitions.mjs --sans-maquettes
// Un écran « non atteint » dit quelle vérification a échoué. Légende : voir ecrans.mjs.
const PETIT = [320, 568];
const ANCIEN = [375, 667];
const IPHONE = [393, 852];
const BUREAU = [1440, 900];
const SANS_ZONES = { top: 0, bottom: 0, left: 0, right: 0 };
const sansZones = (taille) => (taille === IPHONE ? {} : { zonesSures: SANS_ZONES });
const lampe = { texte: "Plafonnier" };
const charge = [{ attendre: lampe }, { pause: 500 }];
const onglet = (nom) => ({ clic: { texte: nom, dans: "#tabs" } });
const reglages = [{ clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }, { pause: 300 }];
const nomTaille = (t) => (t === PETIT ? "320" : t === ANCIEN ? "375" : t === IPHONE ? "393" : "bureau");
/** Le même écran sur plusieurs tailles, en sombre et en clair. */
const partout = (nom, entree, tailles = [ANCIEN, IPHONE, BUREAU]) => tailles.flatMap((taille) => ["sombre", "clair"].map((theme) => (
  { ...entree, nom: `${nom}-${nomTaille(taille)}-${theme}`, theme, taille, ...sansZones(taille) })));

/** Vrai si chaque élément visible du sélecteur est montré en entier : rien de coupé, rien hors de l'écran en largeur. */
const entiers = (sel) => `(() => { const l = [...document.querySelectorAll(${JSON.stringify(sel)})].filter((n) => n.getClientRects().length);
  return l.length > 0 && l.every((n) => { let r = n.getBoundingClientRect(); if (r.left < -0.5 || r.right > innerWidth + 0.5 || n.scrollWidth > n.clientWidth + 1 && getComputedStyle(n).display !== "inline") return false;
    for (let p = n.parentElement; p && p !== document.body; p = p.parentElement) { const c = getComputedStyle(p); if (c.overflowX === "visible") continue; const q = p.getBoundingClientRect(); if (r.right > q.right + 0.5 || r.left < q.left - 0.5) return false; }
    return true; }); })()`;
const pasDeDebord = { verifier: "document.documentElement.scrollWidth <= innerWidth && document.getElementById('sheet-body').scrollWidth <= document.getElementById('sheet-body').clientWidth", message: "rien ne déborde en largeur" };

const evenements = [...charge, onglet("Caméras"), { pause: 300 }, { clic: "#events-open" }, { attendre: ".ev" }, { pause: 500 }];

export default [
  // Le niveau d'alerte d'un événement est toujours lisible en entier, même avec un long nom et « en cours ».
  ...partout("Evenements", { scenario: "noms-longs", etapes: [...evenements,
    { verifier: entiers(".ev-level"), message: "le niveau est montré en entier" }, pasDeDebord] }, [PETIT, ANCIEN, IPHONE, BUREAU]),
  // L'en-tête de pièce : un capteur muet se lit, le nom de la pièce n'est jamais coupé.
  ...partout("Piece", { scenario: "noms-longs", etapes: [...charge,
    { verifier: entiers(".room-name, .sensor-text"), message: "le nom de la pièce et ce que disent les capteurs sont entiers" },
    { verifier: "[...document.querySelectorAll('.sensor-text')].filter((n) => n.textContent === 'Ne répond plus').length === 2", message: "les deux capteurs muets sont dits" }, pasDeDebord] }),
  // La feuille du mode dit ce que fait chacun des quatre modes avant de le choisir.
  ...partout("Mode", { scenario: "noms-longs", etapes: [...charge, { clic: "#mode-chip" }, { attendre: { texte: "Vacances" } }, { pause: 400 },
    { verifier: "document.querySelectorAll('.mode-list .mode-effect').length === 8", message: "deux lignes sous chaque mode" }, pasDeDebord] }),
  ...partout("Automatismes", { scenario: "noms-longs", etapes: [...charge, ...reglages, { clic: { texte: "Automatismes" } }, { attendre: { texte: "Entrée éclairée" } }, { pause: 300 },
    { verifier: "!document.getElementById('sheet-body').textContent.includes('secret-jamais-montre')", message: "l'adresse web n'est pas montrée" },
    { verifier: "document.querySelectorAll('#sheet-body .list button, #sheet-body .list input').length === 0", message: "lecture seule" }, pasDeDebord] }),
];
