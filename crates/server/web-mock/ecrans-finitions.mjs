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

const marge = { verifier: "[...document.querySelectorAll('.room-head .sensor-text')].every((n) => n.closest('.room').getBoundingClientRect().right - n.getBoundingClientRect().right >= 16 && n.closest('.sensor').getBoundingClientRect().left - n.closest('.room').getBoundingClientRect().left >= 16)", message: "les capteurs restent à 16 px du bord de la carte" };

/** Un appel à l'API du serveur de test depuis la page : `${x}` est la valeur de `lireX` (`lire` : un GET). */
const appel = (methode, lireX, chemin, corps) => `(async () => {
  const entetes = { Authorization: "Bearer " + (JSON.parse(localStorage.getItem("ostal.session") ?? "{}").token ?? "x"), "Content-Type": "application/json" };
  const lire = async (p) => (await fetch(p, { headers: entetes })).json();
  const x = ${lireX};
  const r = await fetch(\`${chemin}\`, { method: "${methode}", headers: entetes, body: JSON.stringify(${corps}) });
  if (!r.ok) throw new Error("appel refusé : " + r.status);
})()`;

export default [
  ...partout("Maison", { etapes: [...charge, marge, pasDeDebord] }, [PETIT, ANCIEN, IPHONE, BUREAU]),
  // Le plan avec des noms longs : sur un grand écran, un nom a la place d'être entier.
  ...partout("Plan-longs", { scenario: "noms-longs", etapes: [...charge, { clic: '#vue-seg [data-vue="plan"]' }, { pause: 900 }, pasDeDebord] }),
  // Le niveau d'alerte d'un événement est toujours lisible en entier, même avec un long nom et « en cours ».
  ...partout("Evenements", { scenario: "noms-longs", etapes: [...evenements,
    { verifier: entiers(".ev-level, .ev-when, .ev-now"), message: "le niveau, l'heure et « en cours » sont montrés en entier" },
    { verifier: "[...document.querySelectorAll('.ev-when')].every((n) => /\\d\\d:\\d\\d/.test(n.textContent))", message: "chaque rangée dit son heure" },
    { verifier: "(() => { const t = document.getElementById('title'); return Math.round(t.getBoundingClientRect().left + parseFloat(getComputedStyle(t).paddingLeft)) === 16; })()", message: "le titre est à 16 px du bord" }, pasDeDebord] }, [PETIT, ANCIEN, IPHONE, BUREAU]),
  // L'en-tête de pièce : un capteur muet se lit, le nom de la pièce n'est jamais coupé.
  ...partout("Piece", { scenario: "noms-longs", etapes: [...charge,
    { verifier: entiers(".room-name, .sensor-text"), message: "le nom de la pièce et ce que disent les capteurs sont entiers" },
    { verifier: "[...document.querySelectorAll('.sensor-text')].filter((n) => n.textContent === 'Ne répond plus').length === 2", message: "les deux capteurs muets sont dits" },
    { verifier: `[...document.querySelectorAll(".room-name")].every((n) => { const r = document.createRange(); r.selectNodeContents(n); return n.closest(".room").getBoundingClientRect().right - r.getBoundingClientRect().right >= 16; })`, message: "le nom de la pièce s'arrête à 16 px du bord" }, marge, pasDeDebord] }),
  // La feuille du mode dit ce que fait chacun des quatre modes avant de le choisir.
  ...partout("Mode", { scenario: "noms-longs", etapes: [...charge, { clic: "#mode-chip" }, { attendre: { texte: "Vacances" } }, { pause: 400 },
    { verifier: "document.querySelectorAll('.mode-list .mode-effect').length === 8", message: "deux lignes sous chaque mode" }, pasDeDebord] }),
  ...partout("Automatismes", { scenario: "noms-longs", etapes: [...charge, ...reglages, { clic: { texte: "Automatismes" } }, { attendre: { texte: "Entrée éclairée" } }, { pause: 300 },
    { verifier: `["#sheet-back", "#sheet-close"].every((s) => document.querySelector(s).getBoundingClientRect().height >= 44)`, message: "« Retour » et « OK » font 44 px" },
    { verifier: "!/non connecté|cluster|statut|HTTP/.test(document.getElementById('sheet-body').textContent)", message: "aucun texte technique" },
    { verifier: "document.getElementById('sheet-body').textContent.includes(\"aucune caméra n'est en surveillance\")", message: "la caméra qui ne peut pas déclencher est dite" },
    { verifier: "!document.getElementById('sheet-body').textContent.includes('secret-jamais-montre')", message: "l'adresse web n'est pas montrée" },
    { verifier: "document.querySelectorAll('#sheet-body .list button, #sheet-body .list input').length === 0", message: "lecture seule" }, pasDeDebord] }),
  // « Vérifier maintenant » : la cause reste, puis le résultat est dit ; le bouton est à 16 px des bords.
  ...partout("Fiche-muette", { scenario: "alerte", etapes: [...charge, { clic: "#alert-slot button" }, { attendre: { texte: "Vérifier maintenant" } }, { pause: 300 },
    { verifier: `(() => { const b = document.querySelector(".sheet-primary").getBoundingClientRect(), s = document.getElementById("sheet-body").getBoundingClientRect(); return Math.round(b.left - s.left) === 16 && Math.round(s.right - b.right) === 16; })()`, message: "le bouton est à 16 px des bords" },
    { clic: ".sheet-primary" }, { pause: 700 },
    { verifier: "!!document.querySelector('.sheet-cause') && document.querySelector('.sheet-primary').textContent === 'Vérification…'", message: "la cause reste pendant la vérification" },
    { pause: 1500 }, { verifier: "/^Vérifié à .* ne répond toujours pas/.test(document.querySelector('.sheet-verdict')?.textContent ?? '')", message: "le résultat est dit" }, pasDeDebord] }),
  // Aucun résultat : après 30 s, la fiche le dit et le bouton revient.
  { nom: "Fiche-lente", taille: IPHONE, scenario: "verification-lente", etapes: [...charge, { clic: "#alert-slot button" }, { attendre: { texte: "Vérifier maintenant" } }, { clic: ".sheet-primary" }, { pause: 31000 },
    { verifier: "/^À .* toujours pas de réponse/.test(document.querySelector('.sheet-verdict')?.textContent ?? '') && document.querySelector('.sheet-primary').textContent === 'Vérifier maintenant'", message: "un verdict sans résultat du serveur" }] },
  { nom: "Fiche-revient", taille: IPHONE, scenario: "revient", etapes: [...charge, { clic: "#alert-slot button" }, { attendre: { texte: "Vérifier maintenant" } }, { clic: ".sheet-primary" }, { pause: 2300 },
    { verifier: "document.getElementById('sheet-body').textContent.includes('répond de nouveau')", message: "le retour est dit" }] },
  // Un volet sans position : deux boutons, jamais « ▲ ▼ ».
  ...partout("Volet-sans-position", { scenario: "noms-longs", etapes: [...charge,
    { verifier: "document.querySelectorAll('.cover-btn.also').length === 1 && !document.getElementById('view').textContent.includes('▲ ▼')", message: "ouvrir et fermer, sans fausse valeur" },
    { js: "document.querySelector('.cover-btn.also').scrollIntoView({ block: 'center' })" }, { pause: 200 }, pasDeDebord] }),
  { nom: "Volet-sans-position-fiche", taille: ANCIEN, zonesSures: SANS_ZONES, scenario: "noms-longs", etapes: [...charge, { clic: '[data-open="8"]' }, { attendre: { texte: "Informations techniques" } }, { pause: 300 }, pasDeDebord] },
  // Une caméra muette : sa fiche dit pourquoi et depuis quand.
  ...partout("Camera-muette", { scenario: "camera-panne", etapes: [...charge, onglet("Caméras"), { pause: 500 }, { clic: "[data-trouble]" }, { attendre: { texte: "revérifie" } }, { pause: 300 }, pasDeDebord] }),
  // En grand, sans image encore : le pied dit « Connexion… », pas « En direct ».
  { nom: "Camera-plein-connexion", taille: IPHONE, scenario: "camera-connexion", etapes: [...charge, onglet("Caméras"), { pause: 500 }, { clic: ".cam.ok .cam-open" }, { pause: 700 },
    { verifier: "document.querySelector('.cam.full .cap-state').textContent === 'Connexion…'", message: "le pied dit Connexion…" }] },
  ...partout("Compte", { etapes: [...charge, ...reglages, { clic: { texte: "Hamdi" } }, { attendre: { texte: "Connexions ouvertes" } }, { pause: 300 }, pasDeDebord] }, [ANCIEN, BUREAU]),
  // Le plan : un nom n'est coupé que s'il manque de place.
  ...partout("Plan-noms", { scenario: "etages", etapes: [...charge, { clic: '#vue-seg [data-vue="plan"]' }, { attendre: { texte: "Chambre 1" } }, { pause: 800 }] }),
  // 12 mois : « lire un mois » ; Maison : « Électricité, hier » et « Gaz, hier ».
  ...partout("Energie-mois", { scenario: "gaz", etapes: [...charge, { verifier: "[...document.querySelectorAll('.energy-row .row-text')].map((n) => n.textContent).join() === 'Électricité, hier,Gaz, hier'", message: "chaque rangée nomme son fluide" },
    { clic: ".energy-row" }, { attendre: { texte: "12 mois" } }, { clic: { texte: "12 mois" } }, { attendre: { texte: "pour lire un mois" } }, { pause: 300 }, pasDeDebord] }, [ANCIEN, BUREAU]),
  { nom: "Courbe-fiche", taille: IPHONE, etapes: [...charge, { clic: '[data-open="7"]' }, { attendre: { texte: "maintenant" } }, { pause: 500 },
    { verifier: "!!document.querySelector('.spark.s2')", message: "la couleur du capteur dans Températures" }] },
  // Une caméra voit un visage pendant qu'on tape un nom : le champ garde le curseur et le texte.
  { nom: "Focus-contact", taille: IPHONE, scenario: "visages", etapes: [...charge, ...reglages, { clic: { texte: "Visages" } }, { attendre: { texte: "Ajouter un contact sans compte" } }, { clic: { texte: "Ajouter un contact sans compte" } }, { pause: 300 },
    { js: `(window.__champ = document.querySelector(".face-field input"), window.__champ.focus(), document.execCommand("insertText", false, "Mami"))` },
    { js: appel("POST", "(await lire('/api/faces/groups')).groups[0].id", "/api/faces/groups/${x}/ignore", "{ ignored: true }") }, { pause: 900 },
    { js: `document.execCommand("insertText", false, "e")` },
    { verifier: `document.activeElement === window.__champ && window.__champ.isConnected && window.__champ.value === "Mamie"`, message: "le nom continue de s'écrire" }] },
  // Un passage arrive : le focus reste sur l'événement choisi.
  { nom: "Focus-evenements", taille: IPHONE, scenario: "visages", etapes: [...evenements,
    { js: `(window.__ev = document.querySelectorAll(".ev")[2], window.__id = window.__ev.dataset.event, window.__ev.focus())` },
    { js: appel("POST", "1", "/api/faces/groups/" + "${(await lire('/api/faces/groups')).groups[0].id}" + "/ignore", "{ ignored: true }") }, { pause: 900 },
    { verifier: `!window.__ev.isConnected && document.activeElement?.dataset.event === window.__id`, message: "la liste est refaite, le focus est resté" }] },
  // Un interrupteur grisé le temps de la requête reprend le focus ensuite.
  { nom: "Focus-notifications", taille: IPHONE, etapes: [...charge, ...reglages, { clic: { texte: "Notifications" } }, { attendre: { texte: "Notifications de la maison" } }, { pause: 300 },
    { js: `(window.__sw = [...document.querySelectorAll("#sheet-body input")].at(-1), window.__sw.focus(), window.__sw.click())` }, { pause: 300 }, { clic: "#confirm-ok" }, { pause: 900 },
    { verifier: `!window.__sw.isConnected && document.activeElement?.closest("label")?.textContent.includes("Notifications de la maison")`, message: "le focus revient sur l'interrupteur" }] },
  // Une règle coupée ailleurs : « n actifs » suit, Réglages ouvert.
  { nom: "Reglages-actifs", taille: IPHONE, etapes: [...charge, ...reglages, { js: "window.__avant = document.getElementById('sheet-body').textContent" }, { js: "fetch('/__mock/regle/1/couper', { method: 'POST' })" }, { pause: 500 },
    { verifier: "window.__avant.includes('4 actifs') && document.getElementById('sheet-body').textContent.includes('3 actifs')", message: "le compte suit" }] },
  // Le titre d'une page et le bandeau de connexion sont à 16 px, comme le reste.
  { nom: "Session-expiree", taille: IPHONE, scenario: "connexion", etapes: [{ attendre: "#login-form" }, { js: "document.querySelector('#login .notice').hidden = false" }, { pause: 200 },
    { verifier: "(() => { const r = document.querySelector('#login .notice').getBoundingClientRect(); return Math.round(r.left) === 16 && Math.round(innerWidth - r.right) === 16; })()", message: "le bandeau est à 16 px des bords" }] },
];
