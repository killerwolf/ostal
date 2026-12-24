// Captures de vérification sans maquette : comportements que la mesure d'écart ne couvre pas.
//   node crates/server/web-mock/capture.mjs --sortie /tmp/verif --ecrans crates/server/web-mock/ecrans-verif.mjs --sans-maquettes
// Un écran « non atteint » dit quelle vérification a échoué. Légende : voir ecrans.mjs.
const lampe = { texte: "Plafonnier" };
const charge = [{ attendre: lampe }, { pause: 500 }];
const titre = "document.getElementById('title')";
// Glisser une pièce au doigt : des PointerEvent tactiles synthétiques sur la poignée (pointerdown, plusieurs pointermove, pointerup
// ou pointercancel). `window.__g` est posé par l'étape `{ js: aideGlisser }` ; `down` rend faux si l'app n'a pas annulé l'événement.
const aideGlisser = `window.__g = {
  pause: (ms) => new Promise((r) => setTimeout(r, ms)),
  grips: () => [...document.querySelectorAll(".rank-list .grip")],
  cles: () => [...document.querySelectorAll(".rank-list .rank")].map((l) => l.dataset.key),
  evt: (type, x, y) => new PointerEvent(type, { pointerId: 7, pointerType: "touch", isPrimary: true, bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, buttons: type === "pointermove" || type === "pointerdown" ? 1 : 0 }),
  async down(i) {
    const g = this.grips()[i], r = g.getBoundingClientRect();
    this.g = g; this.li = g.closest(".rank"); this.h = this.li.getBoundingClientRect().height; this.x = r.left + r.width / 2; this.y = r.top + r.height / 2; this.dy = 0;
    this.pris = !g.dispatchEvent(this.evt("pointerdown", this.x, this.y)); // vrai : l'app a bien pris le geste (preventDefault)
    await this.pause(30);
  },
  async move(dy, n = 8) {
    const from = this.dy;
    for (let k = 1; k <= n; k++) { this.g.dispatchEvent(this.evt("pointermove", this.x, this.y + from + ((dy - from) * k) / n)); await this.pause(16); }
    this.dy = dy;
  },
  async fin(type) { this.g.dispatchEvent(this.evt(type, this.x, this.y + this.dy)); await this.pause(120); },
  tr: (li) => (li.style.transform.match(/translateY\\((-?[\\d.]+)px\\)/)?.[1] ?? "0") * 1,
};`;
// Le mode Modifier s'ouvre par le menu Affichage › « Modifier mon ordre… » (décision du 8/12).
const ouvrirAffichage = [{ clic: "#affichage-open" }, { attendre: { texte: "Trier les pièces" } }, { pause: 300 }];
const modifierMonOrdre = [...ouvrirAffichage, { clic: { texte: "Modifier mon ordre" } }, { attendre: { texte: "Terminé" } }, { pause: 300 }];
const entrerModifier = [{ js: `localStorage.removeItem("ostal.rooms")` }, ...modifierMonOrdre, { js: aideGlisser }];
const vue = (o) => JSON.stringify({ vue: "liste", grouper: false, tri: "plan", dernierEtage: null, ...o });
// Les titres d'étage et les clés des cartes de la Liste, dans l'ordre de l'écran.
const liste = `[...document.querySelectorAll("#rooms > .floor-title, #rooms > .room")].map((n) => n.classList.contains("floor-title") ? "# " + n.textContent : n.dataset.room)`;

const barre = "document.getElementById('topbar')";

// Les tailles de texte calculées dans Chrome : html 17 px (1 rem), puis chaque style de l'échelle (GABARIT-MOBILE.md).
const tailles = `(() => {
  const mesure = (v) => { const p = document.createElement("span"); p.textContent = "x"; p.style.fontSize = v; document.body.append(p); const px = getComputedStyle(p).fontSize; p.remove(); return px; };
  const lu = { html: getComputedStyle(document.documentElement).fontSize, body: mesure("var(--fs-body)"), sub: mesure("var(--fs-sub)"), foot: mesure("var(--fs-foot)"), title2: mesure("var(--fs-title2)"), large: mesure("var(--fs-large-title)"), lhBody: getComputedStyle(document.body).lineHeight };
  window.__tailles = lu;
  return lu.html === "17px" && lu.body === "17px" && lu.sub === "15px" && lu.foot === "13px" && lu.title2 === "22px" && lu.large === "34px" && lu.lhBody === "22px";
})()`;

// Plan : boîtes à l'écran des pastilles visibles (.pbg), des noms d'appareil et des noms de pièce affichés.
// Le Plan est une vue de Maison (segment Liste · Plan) depuis le 8/12 ; l'onglet Plan n'existe plus.
const ongletPlan = { clic: '#vue-seg [data-vue="plan"]' };
const ongletListe = { clic: '#vue-seg [data-vue="liste"]' };
const boitesPlan = `(() => {
  const svg = document.querySelector('.plan-svg').getBoundingClientRect();
  const vis = (n) => n.style.visibility !== 'hidden' && n.closest('[style*="visibility: hidden"]') === null && n.textContent !== '';
  const r = (n) => n.getBoundingClientRect();
  return {
    svg,
    pastilles: [...document.querySelectorAll('.plan .pbg')].filter((n) => n.closest('.pi').style.visibility !== 'hidden').map(r),
    // le nom d'un appareil et sa valeur (état anormal) forment un seul bloc
    noms: [...document.querySelectorAll('.plan .pi')].map((g) => [...g.querySelectorAll('.pname, .pval')].filter(vis).map(r)).filter((l) => l.length)
      .map((l) => ({ left: Math.min(...l.map((b) => b.left)), right: Math.max(...l.map((b) => b.right)), top: Math.min(...l.map((b) => b.top)), bottom: Math.max(...l.map((b) => b.bottom)) })),
    pieces: [...document.querySelectorAll('.plan .plabel')].filter(vis).map(r),
  };
})()`;
const dedans = "(b, c, m = 0) => b.left >= c.left + m - 0.5 && b.right <= c.right - m + 0.5 && b.top >= c.top + m - 0.5 && b.bottom <= c.bottom - m + 0.5";
const touche = "(a, b) => a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5";
const verifPlan = [
  { verifier: `(() => { const B = ${boitesPlan}, d = ${dedans}; return B.pastilles.length > 0 && B.pastilles.every((p) => d(p, B.svg, 2)); })()`, message: "chaque pastille est entière dans le plan, à 2 px au moins du bord" },
  { verifier: `(() => { const B = ${boitesPlan}, d = ${dedans}; return [...B.noms, ...B.pieces].every((p) => d(p, B.svg)); })()`, message: "aucun nom ne sort du plan" },
  { verifier: `(() => { const B = ${boitesPlan}, t = ${touche}; const P = B.pastilles; return P.every((a, i) => P.every((b, j) => j <= i || !t(a, b))); })()`, message: "aucune pastille n'en chevauche une autre" },
  { verifier: `(() => { const B = ${boitesPlan}, t = ${touche}; const T = [...B.noms, ...B.pieces]; return T.every((a, i) => T.every((b, j) => j <= i || !t(a, b))) && T.every((a) => B.pastilles.every((p) => !t(a, p))); })()`, message: "aucun nom n'en chevauche un autre ni une pastille" },
];
const verifSegment = { verifier: "(() => { const s = document.querySelector('.plan-floors'); if (!s || s.hidden) return false; const r = s.getBoundingClientRect(); return r.left >= 16 - 0.5 && r.right <= innerWidth - 16 + 0.5 && [...s.querySelectorAll('span')].every((x) => x.scrollWidth <= x.clientWidth); })()", message: "segment d'étages en retrait de 16 px, texte entier" };

const SANS_ZONES = { top: 0, bottom: 0, left: 0, right: 0 };
const interrupteurMaison = "[...document.querySelectorAll('#sheet-body label.row')].find((r) => r.textContent === 'Notifications de la maison').querySelector('input')";
const demandeVisible = [{ attendre: { texte: "Autoriser" } }, { pause: 1200 },
  { verifier: "document.querySelectorAll('.request').length === 2 && document.querySelector('.request-left').textContent.startsWith('Expire dans ')", message: "les deux demandes, avec leur délai" },
  { verifier: "[...document.querySelectorAll('.request')].every((c) => { const k = c.getBoundingClientRect(); const [a, b] = [...c.querySelectorAll('.request-actions button')].map((x) => x.getBoundingClientRect()); return k.width > 0 && a.left >= k.left + 15 && b.right <= k.right - 15 && Math.round(b.left - a.right) === 8 && Math.abs(a.width - b.width) <= 1; })", message: "les deux boutons tiennent dans la carte" }];

/** Défile tout en bas, revient au bouton « Autoriser » voulu s'il n'est pas à l'écran, et le touche là où il est. */
const toucherDemande = (lieu, rang) => `(() => {
  const zone = ${lieu === "Reglages" ? "document.getElementById('sheet-requests')" : "document.scrollingElement"};
  zone.scrollTop = zone.scrollHeight;
  const b = document.querySelectorAll('.request .primary')[${rang}];
  const visible = () => { const r = b.getBoundingClientRect(); return document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === b; };
  if (!visible()) b.scrollIntoView({ block: "end" });
  const r = b.getBoundingClientRect();
  window.__point = [r.left + r.width / 2, r.top + r.height / 2];
  if (!visible()) throw new Error("bouton caché");
  b.click();
})()`;

export default [
  { nom: "Tailles-de-texte", etapes: [...charge, { verifier: tailles, message: "html 17, corps 17, sous-titre 15, note 13, titre 2 22, grand titre 34, interligne 22" }] },
  { nom: "Tailles-de-texte-xxxlarge", etapes: [...charge, { taillePolice: "23px" }, { pause: 200 }, { js: tailles }, { verifier: "(() => { const t = Object.fromEntries(Object.entries(window.__tailles).map(([k, v]) => [k, Math.round(parseFloat(v))])); return t.html === 23 && t.body === 23 && t.sub === 19 && t.title2 === 28 && t.large === 40 && t.lhBody === 29; })()", message: "xxxLarge : corps 23, sous-titre 19, titre 2 28, grand titre 40, interligne 29 (GABARIT-MOBILE.md)" }] },

  // (a) Le grand titre (34 pt) se replie en titre de 17 pt au centre quand on défile, et revient en haut.
  { nom: "Titre-grand-avant", scenario: "grande-maison", etapes: [...charge,
    { verifier: `getComputedStyle(${titre}).fontSize === "34px" && !${barre}.classList.contains("collapsed")`, message: "grand titre de 34 pt avant le défilement" },
    { verifier: "document.documentElement.scrollHeight > innerHeight + 200", message: "la maison dépasse l'écran (scénario grande-maison)" }] },
  { nom: "Titre-replie", scenario: "grande-maison", etapes: [...charge,
    { defiler: null, y: 300 }, { pause: 400 },
    { verifier: `${barre}.classList.contains("collapsed") && getComputedStyle(${titre}).fontSize === "17px" && ${titre}.textContent === "Maison"`, message: "titre replié à 17 pt après défilement" },
    { verifier: `Math.abs(${barre}.getBoundingClientRect().top) < 1 && ${barre}.getBoundingClientRect().height === 106`, message: "la rangée de titre reste collée en haut, sans changer de hauteur" }] },
  { nom: "Titre-deplie-apres-retour", scenario: "grande-maison", etapes: [...charge,
    { defiler: null, y: 300 }, { pause: 300 }, { defiler: null, y: -300 }, { pause: 400 },
    { verifier: `!${barre}.classList.contains("collapsed") && getComputedStyle(${titre}).fontSize === "34px"`, message: "grand titre rétabli en haut de page" }] },

  // Aux grandes tailles de texte, « Températures » n'est pas tronqué : la pastille de mode passe sous le titre.
  { nom: "Titre-temperatures-grand-texte", etapes: [...charge, { clic: '#tabs [data-tab="temps"]' }, { attendre: { texte: "Salon" } }, { taillePolice: "23px" }, { pause: 500 },
    { verifier: `${titre}.scrollWidth <= ${titre}.clientWidth && ${titre}.textContent === "Températures"`, message: "le titre n'est pas tronqué (…)" },
    { verifier: `document.getElementById("mode-chip").getBoundingClientRect().top >= ${titre}.getBoundingClientRect().bottom - 1`, message: "la pastille de mode est sous le titre" }] },

  // (b) Une feuille plus haute que l'écran est plafonnée sous la zone sûre, et son contenu défile dedans
  //     (la poignée et la barre de titre restent en place). Petit écran : 375 × 540.
  { nom: "Feuille-plafonnee", taille: [375, 540],
    etapes: [...charge,
      { ouvrirFiche: [{ texte: "Pile faible", dans: "main, #view, [role=main]" }, { texte: "Thermomètre", avec: "pile faible" }], marque: [{ texte: "Informations techniques" }] }, { pause: 500 },
      { clic: { texte: "Informations techniques" } }, { pause: 400 },
      { verifier: `(() => { const s = document.getElementById("sheet"), b = document.getElementById("sheet-body"); return b.scrollHeight > b.clientHeight + 20 && Math.abs(s.getBoundingClientRect().top - 62) <= 1; })()`, message: "feuille plafonnée à 8 pt sous la zone sûre, contenu plus haut que son corps" },
      { js: `document.getElementById("sheet-body").scrollTop = 9999` }, { pause: 300 },
      { verifier: `(() => { const s = document.getElementById("sheet"), b = document.getElementById("sheet-body"); const r = s.getBoundingClientRect(); return b.scrollTop > 20 && r.bottom === innerHeight && r.top >= 62 - 1 && document.getElementById("sheet-bar").getBoundingClientRect().top < r.top + 40; })()`, message: "le corps défile, la barre de titre reste en haut de la feuille" }] },

  // (c) L'ordre des pièces : le lien d'entrée, le mode Modifier, un déplacement au clavier, l'enregistrement local, « Rétablir ».
  { nom: "Ordre-des-pieces", etapes: [...charge,
    { js: `localStorage.removeItem("ostal.rooms")` },
    ...modifierMonOrdre,
    { verifier: `document.querySelectorAll(".rank-list .grip").length >= 2 && document.getElementById("rooms-done").hidden === false && document.getElementById("settings-open").hidden === true`, message: "chaque pièce a sa poignée « ≡ » ; « Terminé » remplace le mode et « ⋯ »" },
    { js: `document.querySelector(".rank-list .grip").focus(); document.querySelector(".rank-list .grip").dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }))` }, { pause: 400 },
    { verifier: `(() => { const k = JSON.parse(localStorage.getItem("ostal.rooms") || "null"); return Array.isArray(k) && k.length >= 2 && !!document.body.textContent.includes("Rétablir l'ordre du plan"); })()`, message: "l'ordre est enregistré (ostal.rooms) et « Rétablir l'ordre du plan » apparaît" },
    { clic: { texte: "Rétablir l'ordre du plan" } }, { pause: 300 },
    { verifier: `localStorage.getItem("ostal.rooms") === null`, message: "« Rétablir » efface la clé ostal.rooms" },
    { clic: { texte: "Terminé" } }, { pause: 300 },
    { verifier: `!!document.querySelector("#rooms .room") && document.getElementById("rooms-done").hidden === true && document.getElementById("maison-bar").hidden === false && JSON.parse(localStorage.getItem("ostal.vue")).tri === "perso"`, message: "« Terminé » ramène la liste et sa barre (Liste · Plan, Affichage) ; le tri est « Mon ordre »" }] },

  // (d) Glisser une pièce au doigt (mode Modifier de Maison) : suit le doigt, change l'ordre au relâchement, écrit ostal.rooms.
  { nom: "Glisser-piece-suit-le-doigt", etapes: [...charge, ...entrerModifier,
    { verifier: "__g.grips().length >= 4", message: "au moins quatre pièces avec poignée dans la démo" },
    { js: "window.__avant = __g.cles()" }, { js: "__g.down(0)" },
    { verifier: "__g.pris === true && __g.li.classList.contains('grabbed') && __g.g.getAttribute('aria-pressed') === 'true'", message: "le toucher sur la poignée prend le geste (preventDefault) et saisit la pièce" },
    { verifier: "getComputedStyle(__g.g).touchAction === 'none'", message: "la poignée a touch-action: none : la page ne défile pas pendant qu'on la tient" },
    { js: "__g.move(__g.h * 2.2)" },
    { verifier: "(() => { const l = [...document.querySelectorAll('.rank')]; return Math.abs(__g.tr(l[0]) - __g.h * 2.2) < 1 && __g.tr(l[1]) === -__g.h && __g.tr(l[2]) === -__g.h && __g.tr(l[3]) === 0; })()", message: "la pièce saisie suit le doigt (2,2 rangées), les deux suivantes remontent d'une rangée, la dernière reste" },
    { verifier: "scrollY === 0 && !!document.body.textContent.includes(\"Rétablir l'ordre du plan\")", message: "la page n'a pas bougé ; « Rétablir » apparaît dès que l'ordre diffère (pendant le glissement)" },
    { js: "__g.fin('pointerup')" },
    { verifier: "(() => { const a = window.__avant, k = __g.cles(); return JSON.stringify(k) === JSON.stringify([a[1], a[2], a[0], ...a.slice(3)]) && JSON.stringify(JSON.parse(localStorage.getItem('ostal.rooms'))) === JSON.stringify(k); })()", message: "au relâchement l'ordre change (la pièce passe en 3e position) et ostal.rooms est écrit" },
    { verifier: "![...document.querySelectorAll('.rank')].some((l) => l.style.transform || l.classList.contains('grabbed'))", message: "plus aucune transformation ni pièce saisie après le relâchement" }] },
  { nom: "Glisser-piece-annule", etapes: [...charge, ...entrerModifier,
    { js: "window.__avant = __g.cles()" }, { js: "__g.down(0)" }, { js: "__g.move(__g.h * 2.2)" }, { js: "__g.fin('pointercancel')" },
    { verifier: "JSON.stringify(__g.cles()) === JSON.stringify(window.__avant) && localStorage.getItem('ostal.rooms') === null", message: "pointercancel : l'ordre est inchangé et rien n'est écrit" },
    { verifier: "![...document.querySelectorAll('.rank')].some((l) => l.style.transform || l.classList.contains('grabbed')) && getComputedStyle(document.getElementById('rank-reset')).display === 'none'", message: "pointercancel : tout est remis en place (aucune transformation, « Rétablir » masqué)" },
    { js: "__g.down(1)" }, { js: "__g.move(__g.h * 1.1)" }, { js: "__g.fin('pointerup')" },
    { verifier: "(() => { const a = window.__avant, k = __g.cles(); return JSON.stringify(k) === JSON.stringify([a[0], a[2], a[1], ...a.slice(3)]); })()", message: "après l'annulation, un nouveau glissement marche (2e pièce descendue d'une place)" }] },
  { nom: "Glisser-piece-temps-reel", etapes: [...charge, ...entrerModifier,
    { js: "window.__avant = __g.cles()" }, { js: "__g.down(0)" }, { js: "__g.move(__g.h * 1.2)" },
    // Une mise à jour en direct (la lampe change : diffusée par le WebSocket) pendant qu'on tient la poignée.
    { js: "fetch('/api/devices/1/on-off', { method: 'POST', headers: { authorization: 'Bearer essai', 'content-type': 'application/json' }, body: JSON.stringify({ command: 'Off' }) }).then((r) => { window.__statut = r.status; })" },
    { pause: 700 },
    { verifier: "window.__statut === 202", message: "la commande de la lampe est acceptée (202) : la mise à jour en direct est bien émise pendant le glissement" },
    { verifier: "__g.li.isConnected && __g.li.classList.contains('grabbed') && Math.abs(__g.tr(__g.li) - __g.h * 1.2) < 1", message: "la mise à jour en direct ne refait pas la liste : la pièce tenue est toujours là et suit le doigt" },
    { js: "__g.move(__g.h * 1.1)" }, { js: "__g.fin('pointerup')" },
    { verifier: "(() => { const a = window.__avant, k = __g.cles(); return JSON.stringify(k) === JSON.stringify([a[1], a[0], ...a.slice(2)]) && !!document.getElementById('rank-list'); })()", message: "au relâchement : l'ordre est correct (la pièce descend d'une place) et la liste est bien refaite" },
    // « Terminé » : la liste revient avec l'état en direct — l'interrupteur du Plafonnier est éteint, preuve que la mise à jour reçue pendant le glissement a bien été prise en compte.
    { clic: { texte: "Terminé" } }, { attendre: { texte: "Plafonnier" } }, { pause: 400 },
    { verifier: "(() => { const i = [...document.querySelectorAll('.drow')].find((r) => r.textContent.includes('Plafonnier'))?.querySelector('input[type=checkbox]'); return !!i && i.checked === false; })()", message: "après « Terminé », le Plafonnier est éteint : la mise à jour reçue pendant le glissement n'a pas été perdue" }] },

  // (e) Températures : la bande de lecture est superposée, rien ne bouge sous le doigt.
  { nom: "Temperatures-curseur-sans-deplacement", scenario: "meteo", etapes: [...charge, { clic: '#tabs [data-tab="temps"]' }, { attendre: { texte: "Salon" } }, { pause: 1200 },
    { js: "window.__pos = { chart: document.querySelector('.chart-host').getBoundingClientRect().top, liste: document.querySelector('.trows').getBoundingClientRect().top, seg: document.querySelector('.temps .segment').getBoundingClientRect().top }" },
    { toucher: ["svg[tabindex='0']", "main svg", "svg"], dx: 0.5, dy: 0.5 }, { pause: 400 },
    { verifier: "(() => { const r = document.querySelector('.readout'); return !!r && !r.hidden && getComputedStyle(r).position === 'absolute'; })()", message: "la bande de lecture est visible et superposée (position absolute)" },
    { verifier: "(() => { const p = window.__pos, c = document.querySelector('.chart-host').getBoundingClientRect().top, l = document.querySelector('.trows').getBoundingClientRect().top, g = document.querySelector('.temps .segment').getBoundingClientRect().top; return c === p.chart && l === p.liste && g === p.seg; })()", message: "le graphique, la liste et le segment n'ont pas bougé d'un pixel" },
    { verifier: "(() => { const r = document.querySelector('.readout').getBoundingClientRect(), s = document.querySelector('.temps .segment').getBoundingClientRect(), c = document.querySelector('.chart-host').getBoundingClientRect(); return Math.abs(r.bottom - c.top) <= 1 && r.top <= s.top && r.height >= 72 && getComputedStyle(document.querySelector('.readout')).backgroundColor !== 'rgba(0, 0, 0, 0)'; })()", message: "la bande recouvre le segment, son bord bas touche le haut du graphique, fond opaque" }] },

  // (g) Plan : à l'ajustement, aucune pastille ni étiquette ne sort de l'écran ni n'en chevauche une autre, et les noms
  // de pièce ne sont pas couverts ; le segment d'étages a son retrait et son texte entier (scénario `etages` : vrais mètres).
  { nom: "Plan-ajuste", etapes: [...charge, ongletPlan, { attendre: { texte: "Salon" } }, { pause: 800 }, ...verifPlan] },
  { nom: "Plan-ajuste-clair", theme: "clair", etapes: [...charge, ongletPlan, { attendre: { texte: "Salon" } }, { pause: 800 }, ...verifPlan] },
  { nom: "Plan-etages", scenario: "etages", etapes: [...charge, ongletPlan, { attendre: { texte: "Chambre 1" } }, { pause: 800 }, ...verifPlan, verifSegment] },
  { nom: "Plan-etages-clair", scenario: "etages", theme: "clair", etapes: [...charge, ongletPlan, { attendre: { texte: "Chambre 1" } }, { pause: 800 }, ...verifPlan, verifSegment] },
  { nom: "Plan-etage-haut", scenario: "etages", etapes: [...charge, ongletPlan, { attendre: { texte: "Chambre 1" } }, { clic: { texte: "Étage", dans: ".plan-floors" } }, { attendre: { texte: "Chambre 2" } }, { pause: 800 }, ...verifPlan, verifSegment] },

  // (h) Maison › Plan (décisions du 8/12) : trois onglets, le segment Liste · Plan, le choix gardé sur l'appareil, l'ancienne
  // adresse `#plan` qui ouvre Maison › Plan, l'étage vu en dernier retrouvé.
  { nom: "Maison-Plan", scenario: "etages", etapes: [...charge, { js: `localStorage.removeItem("ostal.vue")` }, ongletPlan, { attendre: { texte: "Chambre 1" } }, { pause: 800 },
    { verifier: `document.querySelectorAll("#tabs [data-tab]").length === 3 && !document.querySelector('#tabs [data-tab="plan"]')`, message: "trois onglets : Maison, Températures, Caméras" },
    { verifier: `${titre}.textContent === "Maison" && document.querySelector('#vue-seg [data-vue="plan"]').getAttribute("aria-pressed") === "true" && document.querySelector('#tabs [data-tab="devices"]').getAttribute("aria-current") === "page"`, message: "titre Maison, segment sur Plan, onglet Maison actif" },
    { verifier: `JSON.parse(localStorage.getItem("ostal.vue")).vue === "plan"`, message: "le choix Plan est gardé dans ostal.vue" },
    { verifier: `(() => { const r = document.getElementById("vue-seg").getBoundingClientRect(); return Math.round(r.height) === 44 && r.left >= 16 - 0.5; })()`, message: "segment Liste · Plan : cible de 44, en retrait de 16 px" },
    ...verifPlan, verifSegment] },
  { nom: "Maison-Plan-etage-garde", scenario: "etages", etapes: [...charge, { js: `localStorage.removeItem("ostal.vue")` }, ongletPlan, { attendre: { texte: "Chambre 1" } }, { clic: { texte: "Étage", dans: ".plan-floors" } }, { attendre: { texte: "Chambre 2" } },
    { verifier: `JSON.parse(localStorage.getItem("ostal.vue")).dernierEtage === "2"`, message: "l'étage choisi est gardé (dernierEtage)" },
    ongletListe, { attendre: lampe }, { pause: 300 },
    { verifier: `!document.querySelector(".plan") && !!document.querySelector(".rooms") && !document.querySelector("#view .segment")`, message: "la Liste montre toute la maison, sans segment d'étage" },
    ongletPlan, { attendre: { texte: "Chambre 2" } }, { pause: 600 },
    { verifier: `document.querySelector('.plan-floors button[aria-pressed="true"]').textContent === "Étage"`, message: "de retour sur le Plan, l'étage vu en dernier revient" }] },
  { nom: "Maison-Plan-ancienne-adresse", etapes: [...charge, { js: `localStorage.removeItem("ostal.vue"); location.hash = "#plan"` }, { attendre: ".plan-svg" }, { pause: 600 },
    { verifier: `document.querySelector('#vue-seg [data-vue="plan"]').getAttribute("aria-pressed") === "true" && location.hash === ""`, message: "#plan ouvre Maison › Plan et l'adresse redevient celle de l'app" }] },

  // (i) Le menu Affichage (décisions du 8/12) : son contenu, le groupement par étage, les tris, Mon ordre par étage.
  { nom: "Affichage-menu", etapes: [...charge, { js: `localStorage.removeItem("ostal.vue"); localStorage.removeItem("ostal.rooms")` }, ...ouvrirAffichage,
    { verifier: `(() => { const t = document.getElementById("sheet-body").textContent; return ["Grouper par étage", "Trier les pièces", "Ordre du plan", "Mon ordre", "Nom (A → Z)", "Modifier mon ordre…", "Ces réglages restent sur cet appareil."].every((m) => t.includes(m)); })()`, message: "le menu a ses quatre parties, dans les mots de la planche" },
    { verifier: `document.querySelector("#sheet-body input[role=switch]").checked === false && document.querySelector('.sort-row[aria-pressed="true"]').textContent === "Ordre du plan"`, message: "par défaut : non groupé, ordre du plan" },
    { verifier: `parseFloat(getComputedStyle(document.getElementById("sheet")).borderTopLeftRadius) === 20 && document.getElementById("sheet").getBoundingClientRect().bottom === innerHeight`, message: "téléphone : une feuille en bas, haut arrondi à 20" },
    { verifier: `document.getElementById("sheet-close").textContent === "OK"`, message: "la feuille se ferme par « OK »" }] },
  { nom: "Maison-groupee-verif", scenario: "etages", graines: { "ostal.vue": vue({ grouper: true }) }, etapes: [...charge, { attendre: { texte: "Rez-de-chaussée ·" } },
    { js: `window.__l = ${liste}` },
    { verifier: `(() => { const l = window.__l, t = l.filter((x) => x.startsWith("# ")); return t.length >= 2 && (t.length === 2 || t[2] === "# Autres") && /^# Rez-de-chaussée · \\d pièces?$/.test(t[0]) && /^# Étage · \\d pièces?$/.test(t[1]) && l[0] === t[0]; })()`, message: "un titre par étage (« Rez-de-chaussée · N pièces », « Étage · N pièces »), au-dessus de ses cartes" },
    { verifier: `(() => { const l = window.__l, i = l.indexOf(l.find((x) => x.startsWith("# Étage"))); return l.slice(1, i).every((k) => k.startsWith("1/")) && l.slice(i + 1).filter((k) => !k.startsWith("# ") && k !== "loose" && k !== "bridges").every((k) => k.startsWith("2/")); })()`, message: "chaque carte est sous le titre de son étage" },
    { verifier: `![...document.querySelectorAll("#rooms .room")].some((r) => /Rez-de-chaussée|Étage/.test(r.querySelector(".room-head").textContent))`, message: "l'étage n'est jamais écrit sur la section (M-08)" }] },
  { nom: "Tri-nom-garde-mon-ordre", graines: { "ostal.rooms": '["1/4","1/1","1/2","1/3"]' }, etapes: [...charge,
    { verifier: `JSON.stringify(${liste}) === JSON.stringify(["1/4", "1/1", "1/2", "1/3"])`, message: "un appareil qui avait un ordre perso garde « Mon ordre » après la mise à jour" },
    ...ouvrirAffichage, { clic: { texte: "Nom (A → Z)" } }, { pause: 400 },
    { verifier: `(() => { const n = [...document.querySelectorAll("#rooms .room-name")].map((h) => h.textContent); return JSON.stringify(n) === JSON.stringify([...n].sort((a, b) => a.localeCompare(b, "fr"))) && n.length === 4; })()`, message: "Nom (A → Z) : les pièces par ordre alphabétique" },
    { verifier: `localStorage.getItem("ostal.rooms") === '["1/4","1/1","1/2","1/3"]' && JSON.parse(localStorage.getItem("ostal.vue")).tri === "nom"`, message: "choisir Nom n'efface pas Mon ordre (ostal.rooms intact)" },
    { clic: { texte: "Mon ordre", dans: "#sheet" } }, { pause: 400 },
    { verifier: `JSON.stringify(${liste}) === JSON.stringify(["1/4", "1/1", "1/2", "1/3"])`, message: "revenir à Mon ordre retrouve l'ordre perso" },
    { clic: "#sheet-close" }, { pause: 300 },
    { verifier: `document.getElementById("sheet").hidden && document.getElementById("sheet-close").textContent === "OK"`, message: "« OK » ferme le menu" }] },
  { nom: "Modifier-par-etage", scenario: "etages", graines: { "ostal.vue": vue({ grouper: true }) }, etapes: [...charge, { js: `localStorage.removeItem("ostal.rooms")` }, ...modifierMonOrdre,
    { js: aideGlisser },
    { verifier: `document.querySelectorAll(".rank-list").length === 2 && [...document.querySelectorAll("#view > .floor-title")].map((h) => h.textContent).join("|").startsWith("Rez-de-chaussée ·")`, message: "groupé : une liste à poignées par étage, sous son titre" },
    { js: `window.__avant = [...document.querySelectorAll(".rank-list .rank")].map((l) => l.dataset.key)` },
    { js: `(() => { const g = document.querySelectorAll(".rank-list")[1].querySelector(".grip"); g.focus(); g.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })); })()` }, { pause: 400 },
    { verifier: `(() => { const a = window.__avant, k = JSON.parse(localStorage.getItem("ostal.rooms")); const f1 = (l) => l.map((x, i) => x.startsWith("1/") ? i + ":" + x : "").join(); return Array.isArray(k) && f1(k) === f1(a) && k.filter((x) => x.startsWith("2/"))[1] === a.filter((x) => x.startsWith("2/"))[0]; })()`, message: "déplacer une pièce de l'étage ne change pas la place absolue des pièces du rez-de-chaussée dans ostal.rooms" },
    { verifier: `/, position 2 sur \\d+, Étage$/.test(document.getElementById("rank-live").textContent)`, message: "annonce « …, position 2 sur N, Étage »" },
    { verifier: `/^Déplacer .+, position \\d+ sur \\d+, Rez-de-chaussée$/.test(document.querySelector(".rank-list .grip").getAttribute("aria-label"))`, message: "la poignée dit sa position et son étage" }] },

  // (f) Choix du téléphone : une liste en carte à 16 px des bords (révision du 8/12), une coche à droite du choix (groupe
  // radio), pas de case ; le bouton aussi en retrait de 16 px.
  { nom: "Choix-telephone-carte", graines: { telephonePlusTard: false }, etapes: [{ attendre: { texte: "Lequel est votre téléphone" } }, { pause: 500 },
    { verifier: "(() => { const g = document.querySelector('.pick-list'); const r = g.getBoundingClientRect(); return g.getAttribute('role') === 'radiogroup' && r.left === 16 && r.right === innerWidth - 16 && parseFloat(getComputedStyle(g).borderTopLeftRadius) === 12 && g.querySelectorAll('input[type=radio]').length >= 2 && !document.querySelector('.pick-list .cb'); })()", message: "liste en carte de 16 à 377, arrondie à 12, groupe radio, aucune case" },
    { verifier: "(() => { const b = document.getElementById('pick-confirm').getBoundingClientRect(); return b.left === 16 && b.right === innerWidth - 16; })()", message: "le bouton est en retrait de 16 px" },
    { clic: { texte: "Pixel 8" } }, { pause: 200 },
    { verifier: "document.querySelectorAll('.pick-list .pick-check').length === 1 && document.querySelector('.pick-list input:checked').closest('label').querySelector('.pick-check') !== null && document.querySelector('.pick-list input:checked').value === 'pixel 8'", message: "une seule coche, sur la rangée choisie" }] },
  // (PR 3) Grands écrans : tablette 900 × 1180, bureau 1440 × 900, sans zones sûres.
  { nom: "Tablette-une-ligne", taille: [900, 1180], zonesSures: { top: 0, bottom: 0, left: 0, right: 0 }, scenario: "etages", etapes: [...charge,
    { verifier: "(() => { const s = document.getElementById('vue-seg').getBoundingClientRect(), b = document.getElementById('affichage-open').getBoundingClientRect(); return Math.abs((s.top + s.bottom) / 2 - (b.top + b.bottom) / 2) <= 2 && getComputedStyle(document.querySelector('#affichage-open .bar-label')).display !== 'none'; })()", message: "Liste · Plan et « Affichage » (avec son libellé) sur une même ligne" },
    { verifier: "new Set([...document.querySelectorAll('.rooms > .room')].map((n) => Math.round(n.getBoundingClientRect().left))).size === 2", message: "les cartes de pièce en 2 colonnes" },
    ongletPlan, { attendre: { texte: "Chambre 1" } }, { pause: 500 },
    { verifier: "(() => { const s = document.getElementById('vue-seg').getBoundingClientRect(), f = document.querySelector('.plan-floors').getBoundingClientRect(); return Math.abs(s.top - f.top) <= 1 && f.left > s.right; })()", message: "en Plan, le segment d'étages est sur la même ligne que Liste · Plan" }] },
  { nom: "Tablette-menu-ancre", taille: [900, 1180], zonesSures: { top: 0, bottom: 0, left: 0, right: 0 }, scenario: "etages", etapes: [...charge, ...ouvrirAffichage,
    { verifier: "(() => { const s = document.getElementById('sheet'), r = s.getBoundingClientRect(), b = document.getElementById('affichage-open').getBoundingClientRect(); return s.classList.contains('anchored') && Math.round(r.width) === 340 && r.top >= b.bottom && Math.abs(r.right - b.right) <= 1 && getComputedStyle(document.getElementById('sheet-backdrop')).backgroundColor === 'rgba(0, 0, 0, 0)'; })()", message: "menu ancré sous son bouton, 340 px, voile transparent" },
    { js: "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))" }, { pause: 200 },
    { verifier: "document.getElementById('sheet').hidden && !document.getElementById('app').inert", message: "Échap ferme le menu" }] },
  { nom: "Bureau-panneau", taille: [1440, 900], zonesSures: { top: 0, bottom: 0, left: 0, right: 0 }, scenario: "etages", etapes: [...charge,
    { verifier: "(() => { const t = document.getElementById('tabs').getBoundingClientRect(); return Math.round(t.top) === 0 && Math.round(t.height) === 42 && getComputedStyle(document.getElementById('title')).fontSize === '26px'; })()", message: "onglets en haut (42 px), titre de 26 px" },
    { verifier: "new Set([...document.querySelectorAll('.rooms > .room')].map((n) => Math.round(n.getBoundingClientRect().left))).size === 3", message: "les cartes de pièce en grille de 3 colonnes" },
    { verifier: "[...document.querySelectorAll('.room-floor')].length > 0 && [...document.querySelectorAll('.room-name')].every((h) => { const r = document.createRange(); r.selectNodeContents(h.firstChild); return r.getClientRects().length === 1; })", message: "note d'étage à côté du nom, sans retour à la ligne" },
    { clic: { texte: "Plafonnier" } }, { attendre: { texte: "Informations techniques" } }, { pause: 400 },
    { verifier: "(() => { const s = document.getElementById('sheet'), r = s.getBoundingClientRect(), v = document.getElementById('view').getBoundingClientRect(); return s.classList.contains('panel') && s.getAttribute('aria-modal') === 'false' && Math.round(r.width) === 360 && Math.round(r.right) === innerWidth && Math.round(r.top) === 42 && document.getElementById('sheet-backdrop').hidden && !document.getElementById('app').inert && v.right <= innerWidth - 360 + 0.5; })()", message: "fiche en panneau de 360 px, non modal, le contenu se resserre à côté" },
    { verifier: "[...document.querySelectorAll('.room-name')].every((h) => { const r = document.createRange(); r.selectNodeContents(h.firstChild); return r.getClientRects().length === 1; })", message: "panneau ouvert : les noms de pièce restent sur une ligne" },
    { verifier: "[...document.querySelectorAll('.room')].every((s) => { const c = s.getBoundingClientRect(); return [...s.querySelectorAll('.room-head a.sensor, .room-head .room-name')].every((n) => n.getBoundingClientRect().right <= c.right + 0.5); })", message: "panneau ouvert : la température et les capteurs restent entiers dans la carte" },
    { clic: { texte: "Températures", dans: "#tabs" } }, { attendre: { texte: "Salon" } }, { pause: 300 },
    { verifier: "document.getElementById('sheet').hidden && !document.body.classList.contains('panel-open')", message: "changer d'onglet ferme le panneau" }] },

  // Une demande d'agent à valider : visible dans toutes les vues, et la carte suivante n'est jamais autorisée par un double toucher.
  ...["sombre", "clair"].flatMap((theme) => [
    { nom: `Demande-Maison-${theme}`, theme, scenario: "demandes", etapes: [...charge, ...demandeVisible] },
    { nom: `Demande-Bureau-${theme}`, theme, taille: [1440, 900], zonesSures: SANS_ZONES, scenario: "demandes", etapes: [...charge, ...demandeVisible] },
    { nom: `Demande-Reglages-${theme}`, theme, scenario: "demandes", pwa: true, etapes: [...charge, { clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }, { pause: 400 }, ...demandeVisible,
      { clic: { texte: "Notifications" } }, { attendre: { texte: "Pour toute la maison" } }, { pause: 300 }, ...demandeVisible] },
  ]),
  { nom: "Demande-Plan", scenario: "demandes", etapes: [...charge, ongletPlan, { pause: 500 }, ...demandeVisible] },
  { nom: "Demande-Temperatures", scenario: "demandes", etapes: [...charge, { clic: { texte: "Températures", dans: "#tabs" } }, { pause: 800 }, ...demandeVisible] },
  { nom: "Demande-Cameras", scenario: "demandes", etapes: [...charge, { clic: { texte: "Caméras", dans: "#tabs" } }, { pause: 800 }, ...demandeVisible] },
  { nom: "Demande-double-toucher", scenario: "demandes", etapes: [...charge, { attendre: { texte: "Autoriser" } }, { pause: 1300 },
    { js: "window.__carte = document.querySelector('.request'); __carte.querySelector('.primary').click()" }, { pause: 400 },
    { verifier: "document.querySelectorAll('.request').length === 1 && document.querySelector('.request .primary').disabled", message: "la demande suivante, arrivée au même endroit, est grisée" },
    { js: "document.querySelector('.request .primary').click()" }, { pause: 200 },
    { verifier: "document.querySelectorAll('.request').length === 1", message: "le second toucher n'autorise rien" }, { pause: 1000 },
    { verifier: "!document.querySelector('.request .primary').disabled", message: "au bout d'une seconde, la demande répond" }] },
  // Trois demandes : deux touchers au même endroit de l'écran, 0,3 s d'écart, n'en décident qu'une ; que ce soit la
  // première, celle du milieu ou la dernière, page ou feuille défilée tout en bas. Un défilement ne gêne pas.
  ...[[393, 852], [375, 667]].flatMap((taille) => ["Maison", "Reglages"].flatMap((lieu) => [0, 1, 2].map((rang) => ({
    nom: `Demande-deux-touchers-${lieu}-${rang + 1}-${taille[0]}`, scenario: "demandes-trois", pwa: true, taille,
    etapes: [...charge, { attendre: { texte: "Autoriser" } },
      ...(lieu === "Reglages" ? [{ clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }] : []), { pause: 1400 },
      { js: toucherDemande(lieu, rang) }, { pause: 300 }, { js: "document.elementFromPoint(...__point)?.click()" }, { pause: 500 },
      { verifier: "document.querySelectorAll('.request').length === 2", message: "le premier toucher répond juste après un défilement, le second n'autorise rien" },
      { verifier: `![...document.querySelectorAll('.request-actions')].some((r) => r.dataset.request[0] === '${"abc"[rang]}')`, message: "c'est la demande touchée qui est partie" },
      { pause: 1000 }, { verifier: "[...document.querySelectorAll('.request .primary')].every((b) => !b.disabled)", message: "une seconde après, les autres répondent" }] })))),
  // Un ordre qui ne se passe pas comme prévu est dit, et l'état montré reste vrai.
  ...["sombre", "clair"].map((theme) => (
    { nom: `Ordre-non-execute-${theme}`, theme, scenario: "commande-refusee", etapes: [...charge, { clic: ["[role=switch]", lampe] }, { pause: 300 },
      { verifier: "document.querySelector('.toast') === null", message: "rien à dire tant que l'appareil n'a pas répondu" }, { attendre: { texte: "Ordre non exécuté" }, delai: 4000 }, { pause: 200 }] })),
  { nom: "Ordre-sans-reponse", scenario: "commande-sans-reponse", etapes: [...charge, { clic: ["[role=switch]", lampe] }, { attendre: { texte: "Ordre non confirmé" }, delai: 4000 }, { pause: 200 },
    { verifier: "!document.body.textContent.includes('Ordre non exécuté')", message: "un délai dépassé ne dit pas « non exécuté »" }] },
  { nom: "Ordre-non-confirme", scenario: "commande-figee", etapes: [...charge, { clic: ["[role=switch]", lampe] }, { attendre: { texte: "Ordre non confirmé" }, delai: 12000 }, { pause: 200 }] },
  // Couper les notifications de toute la maison : une confirmation qui le dit ; Annuler remet l'interrupteur.
  ...["sombre", "clair"].map((theme) => (
    { nom: `Notifications-couper-tout-${theme}`, theme, pwa: true, etapes: [...charge, { clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }, { clic: { texte: "Notifications" } }, { attendre: { texte: "Pour toute la maison" } }, { pause: 300 },
      { js: `${interrupteurMaison}.click()` }, { attendre: { texte: "Couper pour tous" } }, { js: "document.getElementById('confirm-cancel').click()" }, { pause: 200 },
      { verifier: `${interrupteurMaison}.checked`, message: "Annuler remet l'interrupteur" }, { js: `${interrupteurMaison}.click()` }, { attendre: { texte: "Couper pour tous" } }, { pause: 300 }] })),
  { nom: "Notifications-groupes", pwa: true, etapes: [...charge, { clic: "#settings-open" }, { attendre: { texte: "Se déconnecter" } }, { clic: { texte: "Notifications" } }, { attendre: { texte: "Pour toute la maison" } }, { pause: 400 }] },
  { nom: "Evenement-reseau", scenario: "normal", etapes: [...charge, { js: "window.__fetch = window.fetch; window.fetch = (u, o) => String(u).includes('/api/events/') ? Promise.reject(new TypeError('réseau')) : __fetch(u, o); navigator.serviceWorker.dispatchEvent(new MessageEvent('message', { data: { type: 'open', url: '/app/#evenement=1800000000-ab12' } }))" }, { attendre: { texte: "Réessayer" } }, { pause: 300 },
    { verifier: "!document.querySelector('.toast').textContent.includes(\"n'existe plus\")", message: "un réseau mauvais ne dit pas que l'événement est effacé" }] },
  // Au retour de la liaison : une courbe ratée et la liste des événements sont relues tout de suite.
  { nom: "Retour-temperatures", etapes: [...charge, { js: "window.__fetch = window.fetch; window.fetch = (u, o) => String(u).includes('/history') ? Promise.reject(new TypeError('réseau')) : __fetch(u, o)" },
    { clic: { texte: "Températures", dans: "#tabs" } }, { attendre: { texte: "Historique indisponible" } },
    { js: "window.fetch = __fetch; window.dispatchEvent(new Event('online'))" }, { pause: 1500 },
    { verifier: "document.querySelector('.temps-note').textContent === ''", message: "les courbes sont relues au retour" }] },
  { nom: "Retour-evenements", etapes: [...charge, { clic: { texte: "Caméras", dans: "#tabs" } }, { pause: 400 }, { clic: "#events-open" }, { attendre: ".ev" }, { pause: 300 },
    { js: "window.__lus = 0; window.__fetch = window.fetch; window.fetch = (u, o) => { if (String(u).startsWith('/api/events?')) window.__lus += 1; return __fetch(u, o); }; window.dispatchEvent(new Event('online'))" }, { pause: 1500 },
    { verifier: "window.__lus === 1", message: "la liste est relue une fois au retour" }] },
];
