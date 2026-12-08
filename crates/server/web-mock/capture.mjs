// Capture des écrans de l'app (contre le serveur de test) et des maquettes, avec Chrome sans fenêtre
// piloté par le protocole DevTools (WebSocket natif de node 22, ni puppeteer ni autre dépendance),
// puis mesure de l'écart (ecart.mjs). Tout part d'ici :
//
//   node crates/server/web-mock/capture.mjs --sortie <dossier> [--seulement Maison,Plan] [--sans-mesure]
//        [--sans-maquettes] [--sans-app] [--ecrans autre-table.mjs] [--chrome <chemin>] [--web <copie de web/>]
//
// Il démarre son serveur de test (127.0.0.1, port libre) et son Chrome (profil jetable), et les arrête
// à la fin (aussi sur Ctrl-C ou erreur). Il ne touche à aucun autre Chrome ni au vrai serveur Ostal.
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { decodePng } from "./png.mjs";
import { start } from "./serveur.mjs";
import { mesurer } from "./ecart.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const MAQUETTES = path.resolve(HERE, "../../../docs/refonte-mobile/canvas/project");
const CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const UA_IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Mobile/15E148 Safari/604.1";
const SURES_PAR_DEFAUT = { top: 54, bottom: 34, left: 0, right: 0 };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------------------------------------------------------------------------
// Les options
// ---------------------------------------------------------------------------
function options(argv) {
  const o = { sortie: path.join(os.tmpdir(), "ostal-web-mock", "mesure"), seulement: null, mesure: true, maquettes: true, app: true, geo: false, ecrans: path.join(HERE, "ecrans.mjs"), chrome: CHROME, web: undefined };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--sortie") o.sortie = path.resolve(argv[++i]);
    else if (a === "--seulement") o.seulement = argv[++i].split(",").map((s) => s.trim().toLowerCase()).filter(Boolean);
    else if (a === "--sans-mesure") o.mesure = false;
    else if (a === "--sans-maquettes") o.maquettes = false;
    else if (a === "--sans-app") o.app = false;
    else if (a === "--geo") o.geo = true;
    else if (a === "--ecrans") o.ecrans = path.resolve(argv[++i]);
    else if (a === "--chrome") o.chrome = argv[++i];
    else if (a === "--web") o.web = path.resolve(argv[++i]);
    else { console.error(`Option inconnue : ${a}`); process.exit(2); }
  }
  return o;
}

// ---------------------------------------------------------------------------
// Chrome et le protocole DevTools
// ---------------------------------------------------------------------------
async function lancerChrome(chrome, profil) {
  const args = [
    "--headless=new", "--remote-debugging-port=0", "--remote-allow-origins=*", `--user-data-dir=${profil}`,
    "--no-first-run", "--no-default-browser-check", "--disable-background-networking", "--disable-component-update", "--disable-sync",
    "--use-mock-keychain", "--password-store=basic", "--disable-extensions", "--mute-audio", "--hide-scrollbars", "--force-color-profile=srgb",
    "--font-render-hinting=none", "--disable-features=Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions", "--window-size=1500,1200", "about:blank",
  ];
  const child = spawn(chrome, args, { stdio: "ignore" });
  child.on("error", (e) => { console.error(`Chrome ne démarre pas : ${e.message}`); });
  const fichierPort = path.join(profil, "DevToolsActivePort");
  for (let i = 0; i < 100; i++) {
    if (fs.existsSync(fichierPort)) {
      const [port, chemin] = fs.readFileSync(fichierPort, "utf8").trim().split("\n");
      if (port && chemin) return { child, wsUrl: `ws://127.0.0.1:${port}${chemin}` };
    }
    if (child.exitCode !== null) break;
    await sleep(100);
  }
  child.kill("SIGKILL");
  throw new Error("Chrome n'a pas annoncé son port DevTools");
}

async function connecter(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = () => reject(new Error("connexion DevTools refusée")); });
  let id = 0;
  const attente = new Map();
  const ecouteurs = new Set();
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id !== undefined) {
      const p = attente.get(d.id);
      if (!p) return;
      attente.delete(d.id);
      if (d.error) p.reject(new Error(`${p.methode} : ${d.error.message}`)); else p.resolve(d.result ?? {});
    } else for (const f of ecouteurs) f(d);
  };
  ws.onclose = () => { for (const p of attente.values()) p.reject(new Error("DevTools fermé")); attente.clear(); };
  return {
    send(methode, params = {}, sessionId) {
      return new Promise((resolve, reject) => {
        const n = ++id;
        const timer = setTimeout(() => { attente.delete(n); reject(new Error(`${methode} : pas de réponse`)); }, 20000);
        attente.set(n, { methode, resolve: (r) => { clearTimeout(timer); resolve(r); }, reject: (e) => { clearTimeout(timer); reject(e); } });
        ws.send(JSON.stringify({ id: n, method: methode, params, ...(sessionId ? { sessionId } : {}) }));
      });
    },
    ecouter(f) { ecouteurs.add(f); return () => ecouteurs.delete(f); },
    fermer() { try { ws.close(); } catch { /* déjà fermé */ } },
  };
}

// ---------------------------------------------------------------------------
// Le code injecté dans chaque page de l'app : trouver un élément par sélecteur ou par texte
// ---------------------------------------------------------------------------
const AIDE_PAGE = `(() => {
  const norm = (s) => String(s ?? "").replace(/[\\u00a0\\u202f]/g, " ").replace(/\\s+/g, " ").trim().toLowerCase();
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) return false;
    if (el.closest("[hidden]")) return false;
    const cs = getComputedStyle(el);
    return cs.visibility !== "hidden" && cs.display !== "none";
  };
  const CIBLE = 'button, a[href], [role=button], [role=tab], [role=switch], [role=link], [role=menuitem], summary, label, [data-tab], [tabindex]:not([tabindex="-1"])';
  const trouver = (spec) => {
    if (typeof spec === "string") {
      for (const el of document.querySelectorAll(spec)) if (visible(el)) return el;
      return null;
    }
    let candidats;
    if (spec.aria !== undefined) {
      const t = norm(spec.aria);
      candidats = [...document.querySelectorAll("[aria-label]")].filter((el) => visible(el) && norm(el.getAttribute("aria-label")).includes(t));
      if (spec.exact) candidats = candidats.filter((el) => norm(el.getAttribute("aria-label")) === t);
    } else {
      const t = norm(spec.texte);
      const avec = spec.avec === undefined ? null : norm(spec.avec);
      const racines = spec.dans ? [...document.querySelectorAll(spec.dans)] : [document.body];
      const tous = racines.flatMap((r) => (spec.interactif ? [...r.querySelectorAll(CIBLE)] : [r, ...r.querySelectorAll("*")]));
      const ok = (el) => {
        if (["SCRIPT", "STYLE", "NOSCRIPT", "HTML", "BODY", "HEAD"].includes(el.tagName) || !visible(el)) return false;
        const txt = norm(el.innerText || el.textContent);
        return spec.exact ? txt === t : txt.includes(t) && (avec === null || txt.includes(avec));
      };
      const bons = tous.filter(ok);
      const set = new Set(bons);
      candidats = bons.filter((el) => ![...el.children].some((c) => set.has(c)));
    }
    return candidats[spec.n ?? 0] ?? null;
  };
  const cible = (el) => (el.matches?.(CIBLE) ? el : el.closest(CIBLE) ?? el);
  window.__cap = {
    cherche(specs) {
      for (const spec of specs) {
        const el = trouver(spec);
        if (el) return { ok: true };
      }
      return { ok: false };
    },
    centre(specs, dx = 0.5, dy = 0.5, viser = true) {
      for (const spec of specs) {
        const trouve = trouver(spec);
        if (!trouve) continue;
        const el = viser ? cible(trouve) : trouve;
        el.scrollIntoView({ block: "center", inline: "nearest" });
        const r = el.getBoundingClientRect();
        return { ok: true, x: r.left + r.width * dx, y: r.top + r.height * dy, tag: el.tagName.toLowerCase() };
      }
      return { ok: false };
    },
    focus(specs) {
      for (const spec of specs) { const el = trouver(spec); if (el) { el.focus(); if ("value" in el) el.select?.(); return true; } }
      return false;
    },
  };
})();`;

// Géométrie : chaque morceau de texte visible avec sa boîte (relative à l'origine donnée), pour comparer
// l'app et la maquette au pixel près (geodiff.mjs). Les espaces sont normalisés.
const GEO = (ox, oy) => `(() => {
  const out = [];
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    const t = n.textContent.replace(/[\\u00a0\\u202f]/g, " ").replace(/\\s+/g, " ").trim();
    if (!t) continue;
    const el = n.parentElement; if (!el || el.closest("[hidden]")) continue;
    const cs = getComputedStyle(el); if (cs.visibility === "hidden" || cs.display === "none" || cs.opacity === "0") continue;
    const r = document.createRange(); r.selectNodeContents(n); const b = r.getBoundingClientRect();
    if (!b.width || !b.height) continue;
    out.push({ t, x: +(b.left - ${ox}).toFixed(1), y: +(b.top - ${oy}).toFixed(1), w: +b.width.toFixed(1), h: +b.height.toFixed(1), fs: cs.fontSize, fw: cs.fontWeight });
  }
  // Les boîtes : sections, en-têtes, listes, rangées… (clés « <tag> »), pour voir d'où vient un décalage.
  for (const el of document.querySelectorAll("section, header, main, nav, aside, h1, h2, [role=dialog], [role=switch], button, a, label, .room, .drow, .list, .row, #sheet, #sheet-body")) {
    if (el.closest("[hidden]")) continue;
    const b = el.getBoundingClientRect(); if (!b.width || !b.height) continue;
    out.push({ t: "<" + el.tagName.toLowerCase() + ">", box: true, x: +(b.left - ${ox}).toFixed(1), y: +(b.top - ${oy}).toFixed(1), w: +b.width.toFixed(1), h: +b.height.toFixed(1), fs: "", fw: "" });
  }
  return out;
})()`;

// App installée (écran d'accueil iPhone), notifications autorisées, abonnement existant.
const SIMULER_PWA = `(() => {
  try { Object.defineProperty(navigator, "standalone", { get: () => true }); } catch (e) { /* déjà défini */ }
  try { Object.defineProperty(Notification, "permission", { get: () => "granted" }); } catch (e) { /* déjà défini */ }
  const sub = { endpoint: "https://push.example.test/capture", options: { applicationServerKey: null },
    toJSON() { return { endpoint: this.endpoint, keys: { p256dh: "capture", auth: "capture" } }; }, unsubscribe: async () => true };
  const reg = { pushManager: { getSubscription: async () => sub, subscribe: async () => sub } };
  try { Object.defineProperty(navigator, "serviceWorker", { configurable: true, value: { ready: Promise.resolve(reg), register: async () => reg, addEventListener() {} } }); } catch (e) { /* déjà défini */ }
  if (!("PushManager" in window)) window.PushManager = function PushManager() {};
})();`;

// ---------------------------------------------------------------------------
// Une page de l'app
// ---------------------------------------------------------------------------
class EtapeManquee extends Error {}

const enTableau = (x) => (Array.isArray(x) ? x : [x]);
const decrire = (spec) => (typeof spec === "string" ? spec : spec.texte !== undefined ? `texte « ${spec.texte} »${spec.avec ? ` + « ${spec.avec} »` : ""}${spec.dans ? ` dans ${spec.dans}` : ""}` : `aria « ${spec.aria} »`);
const decrireEtape = (etape) => {
  const [cle] = Object.keys(etape).filter((k) => !["optionnel", "delai", "marque", "dx", "dy", "texte", "y", "message"].includes(k));
  const v = etape[cle];
  return `${cle} ${typeof v === "object" && v !== null ? enTableau(v).map(decrire).join(" | ") : v}`;
};

async function ouvrirPage(cdp, entree, serveur, surete) {
  const { browserContextId } = await cdp.send("Target.createBrowserContext", { disposeOnDetach: true });
  const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank", browserContextId });
  const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
  const s = (m, p) => cdp.send(m, p, sessionId);
  const [largeur, hauteur] = entree.taille ?? [393, 852];
  const erreurs = [];
  // Bruit sans intérêt : pas de service worker dans le serveur de test (404 voulu), vibration refusée sans geste.
  const BRUIT = [/fetching the script/, /navigator\.vibrate/, /favicon/];
  const noter = (texte) => { if (erreurs.length < 12 && !BRUIT.some((b) => b.test(texte))) erreurs.push(String(texte).slice(0, 300)); };
  const arret = cdp.ecouter((d) => {
    if (d.sessionId !== sessionId) return;
    if (d.method === "Runtime.exceptionThrown") noter(`exception : ${d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text}`);
    else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") noter(`console.error : ${d.params.args.map((a) => a.value ?? a.description ?? "").join(" ")}`);
    else if (d.method === "Log.entryAdded" && d.params.entry.level === "error") noter(`${d.params.entry.source} : ${d.params.entry.text} ${d.params.entry.url ?? ""}`);
    else if (d.method === "Page.javascriptDialogOpening") s("Page.handleJavaScriptDialog", { accept: true }).catch(() => {});
  });
  await Promise.all([s("Page.enable"), s("Runtime.enable"), s("Log.enable")]);
  await s("Emulation.setDeviceMetricsOverride", { width: largeur, height: hauteur, deviceScaleFactor: 1, mobile: !entree.bureau, screenWidth: largeur, screenHeight: hauteur });
  if (!entree.bureau) await s("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await s("Emulation.setEmulatedMedia", { media: "", features: [{ name: "prefers-color-scheme", value: entree.theme === "clair" ? "light" : "dark" }, { name: "prefers-reduced-motion", value: "reduce" }] });
  await s("Emulation.setTimezoneOverride", { timezoneId: "Europe/Paris" }).catch(() => {});
  await s("Emulation.setLocaleOverride", { locale: "fr-FR" }).catch(() => {});
  if ((entree.langueUA ?? "iphone") === "iphone") await s("Emulation.setUserAgentOverride", { userAgent: UA_IPHONE, platform: "iPhone", acceptLanguage: "fr-FR" });
  const sures = { ...SURES_PAR_DEFAUT, ...(entree.zonesSures ?? {}) };
  try { await s("Emulation.setSafeAreaInsetsOverride", { insets: sures }); surete.ok = true; } catch (e) { surete.ok = false; surete.raison = e.message; }

  const graines = {};
  if (entree.session !== false) graines["ostal.session"] = JSON.stringify({ token: "mock-capture", account: "Hamdi" });
  graines["ostal.installation"] = "mock-installation-0001";
  if (entree.graines?.telephonePlusTard !== false) graines["ostal.phone.later"] = String(Date.now());
  graines["ostal.install.later"] = String(Date.now());
  graines["ostal.install.notifications-dismissed"] = "1";
  for (const [k, v] of Object.entries(entree.graines ?? {})) if (k !== "telephonePlusTard") graines[k] = String(v);
  await s("Page.addScriptToEvaluateOnNewDocument", { source: `(() => { try { const g = ${JSON.stringify(graines)}; for (const k in g) if (localStorage.getItem(k) === null) localStorage.setItem(k, g[k]); } catch (e) { /* page sans stockage */ } })();` });
  await s("Page.addScriptToEvaluateOnNewDocument", { source: AIDE_PAGE });
  // `pwa: true` : l'app se croit installée sur l'écran d'accueil, notifications autorisées et déjà abonnée
  // (faux service worker, faux abonnement : le serveur de test les enregistre). Rien ne change dans l'app.
  if (entree.pwa) await s("Page.addScriptToEvaluateOnNewDocument", { source: SIMULER_PWA });

  const evaluer = async (expression) => {
    const r = await s("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const toucher = async (x, y, duree = 60) => {
    await s("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await sleep(duree);
    await s("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  // Un appui long à la souris : les événements tactiles émulés relâchent le pointeur trop tôt (le
  // chronomètre d'appui long de l'app, 500 ms, ne va alors jamais au bout).
  const appuyer = async (x, y, duree) => {
    await s("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await s("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", buttons: 1, clickCount: 1 });
    await sleep(duree);
    await s("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", buttons: 0, clickCount: 1 });
  };
  const attendre = async (specs, delai) => {
    const fin = Date.now() + delai;
    for (;;) {
      if ((await evaluer(`window.__cap.cherche(${JSON.stringify(specs)})`)).ok) return true;
      if (Date.now() > fin) return false;
      await sleep(120);
    }
  };
  const trouverPoint = async (specs, delai, dx, dy, viser = true) => {
    const fin = Date.now() + delai;
    for (;;) {
      const r = await evaluer(`window.__cap.centre(${JSON.stringify(specs)}, ${dx ?? 0.5}, ${dy ?? 0.5}, ${viser})`);
      if (r.ok) return r;
      if (Date.now() > fin) return null;
      await sleep(120);
    }
  };

  async function etape(e) {
    const delai = e.delai ?? 6000;
    const rater = (quoi) => { throw new EtapeManquee(`${quoi} : introuvable (${decrireEtape(e)})`); };
    if (e.pause !== undefined) { await sleep(e.pause); return; }
    if (e.scenario !== undefined) { serveur.setScenario(e.scenario); await sleep(300); return; }
    if (e.taillePolice !== undefined) { await evaluer(`document.documentElement.style.setProperty("font-size", ${JSON.stringify(e.taillePolice)}, "important")`); return; }
    if (e.js !== undefined) { await evaluer(e.js); return; }
    // { verifier: "expression", message } : l'écran est marqué « non atteint » avec ce message si l'expression est fausse.
    if (e.verifier !== undefined) { const ok = await evaluer(e.verifier); if (!ok) throw new EtapeManquee(`vérification : ${e.message ?? e.verifier}`); return; }
    if (e.attendre !== undefined) { if (!(await attendre(enTableau(e.attendre), delai))) rater("attente"); return; }
    if (e.attendreAbsent !== undefined) {
      const fin = Date.now() + delai;
      while ((await evaluer(`window.__cap.cherche(${JSON.stringify(enTableau(e.attendreAbsent))})`)).ok) { if (Date.now() > fin) rater("disparition"); await sleep(120); }
      return;
    }
    if (e.clic !== undefined) {
      const p = await trouverPoint(enTableau(e.clic), delai); if (!p) rater("clic");
      await toucher(p.x, p.y); await sleep(350); return;
    }
    if (e.appuiLong !== undefined) {
      const p = await trouverPoint(enTableau(e.appuiLong), delai); if (!p) rater("appui long");
      await appuyer(p.x, p.y, 700); await sleep(450); return;
    }
    if (e.ouvrirFiche !== undefined) {
      const marques = e.marque ?? [{ texte: "Informations techniques" }];
      const specs = enTableau(e.ouvrirFiche);
      const p = await trouverPoint(specs, delai); if (!p) rater("fiche");
      await appuyer(p.x, p.y, 700); // appui long : ouvre la fiche (ancienne app) sans rien commander
      if (await attendre(marques, 1500)) return;
      const q = await trouverPoint(specs, 1000); if (!q) rater("fiche");
      await toucher(q.x, q.y); // nouvelle app : toucher la rangée ouvre la fiche
      if (!(await attendre(marques, 3500))) rater("fiche (ni appui long ni toucher n'ouvre la fiche)");
      return;
    }
    if (e.saisir !== undefined) {
      if (!(await attendre(enTableau(e.saisir), delai))) rater("champ");
      await evaluer(`window.__cap.focus(${JSON.stringify(enTableau(e.saisir))})`);
      await s("Input.insertText", { text: e.texte });
      return;
    }
    if (e.toucher !== undefined) {
      const p = await trouverPoint(enTableau(e.toucher), delai, e.dx, e.dy, false); if (!p) rater("toucher");
      await s("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: p.x, y: p.y }] });
      await sleep(80);
      await s("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: p.x - 2, y: p.y }] });
      await sleep(80); // le curseur d'un graphique suit le doigt posé : on ne le relève pas
      return;
    }
    if (e.defiler !== undefined) {
      await evaluer(`(${e.defiler ? `window.__cap.centre(${JSON.stringify(enTableau(e.defiler))}, 0.5, 0.5, false), ` : ""}window.scrollBy(0, ${e.y ?? 0}))`);
      await sleep(250);
      return;
    }
    throw new Error(`étape inconnue : ${JSON.stringify(e)}`);
  }

  return {
    s, evaluer, etape, erreurs,
    async naviguer(url) {
      const charge = new Promise((resolve) => { const f = cdp.ecouter((d) => { if (d.sessionId === sessionId && d.method === "Page.loadEventFired") { f(); resolve(); } }); setTimeout(resolve, 10000); });
      await s("Page.navigate", { url });
      await charge;
    },
    async capturer(clip) {
      await evaluer("document.fonts?.ready");
      const r = await s("Page.captureScreenshot", { format: "png", fromSurface: true, captureBeyondViewport: false, ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
      return Buffer.from(r.data, "base64");
    },
    async fermer() {
      arret();
      await cdp.send("Target.closeTarget", { targetId }).catch(() => {});
      await cdp.send("Target.disposeBrowserContext", { browserContextId }).catch(() => {});
    },
  };
}

// ---------------------------------------------------------------------------
// L'app
// ---------------------------------------------------------------------------
async function capturerApp(cdp, serveur, entree, sortie, surete) {
  const resultat = { fichier: `app/${entree.nom}.png`, statut: "ok", raison: "", erreurs: [] };
  serveur.setScenario(entree.scenario ?? "normal");
  const page = await ouvrirPage(cdp, entree, serveur, surete);
  try {
    await page.naviguer(`${serveur.url.replace(/\/app\/$/, "")}${entree.url ?? "/app/"}`);
    for (const etape of entree.etapes ?? []) {
      try {
        await page.etape(etape);
      } catch (error) {
        if (etape.optionnel) continue;
        if (error instanceof EtapeManquee) { resultat.statut = "non atteint"; resultat.raison = error.message; break; }
        throw error;
      }
    }
    await sleep(entree.attente ?? 700);
    if (o.geo) { fs.mkdirSync(path.join(sortie, "geo", "app"), { recursive: true }); fs.writeFileSync(path.join(sortie, "geo", "app", `${entree.nom}.json`), JSON.stringify(await page.evaluer(GEO(0, 0)))); }
    const png = await page.capturer();
    fs.mkdirSync(path.join(sortie, "app"), { recursive: true });
    fs.writeFileSync(path.join(sortie, resultat.fichier), png);
    const { width, height } = decodePng(png);
    resultat.taille = [width, height];
    resultat.erreurs = page.erreurs;
  } catch (error) {
    resultat.statut = "non atteint";
    resultat.raison = `erreur : ${error.message}`;
  } finally {
    await page.fermer();
  }
  return resultat;
}

// ---------------------------------------------------------------------------
// Les maquettes : un fichier, ou un téléphone d'une planche
// ---------------------------------------------------------------------------
async function capturerMaquette(cdp, entree, sortie) {
  const m = entree.maquette;
  const resultat = { fichier: `maquette/${entree.nom}.png`, statut: "ok", raison: "", fichierSource: m.fichier, phone: m.phone ?? null };
  const source = path.join(MAQUETTES, m.fichier);
  if (!fs.existsSync(source)) return { ...resultat, statut: "absente", raison: `fichier introuvable : ${m.fichier}` };
  const texte = fs.readFileSync(source, "utf8");
  const apercu = /"\$preview":\{"width":(\d+),"height":(\d+)\}/.exec(texte);
  const vue = apercu ? [Number(apercu[1]), Number(apercu[2])] : [1500, 1000];
  const [pw, ph] = m.taille ?? [393, 852];
  const page = await ouvrirPage(cdp, { taille: vue, theme: "sombre", session: false, langueUA: "bureau", bureau: true, zonesSures: { top: 0, bottom: 0, left: 0, right: 0 } }, { setScenario() {} }, {});
  try {
    await page.naviguer(pathToFileURL(source).href);
    await sleep(500);
    // Les téléphones sont des cadres de la taille de l'écran, dans l'ordre de la page.
    const cadres = await page.evaluer(`(() => {
      const [w, h] = ${JSON.stringify([pw, ph])};
      const trouves = [...document.querySelectorAll("div")].map((el) => ({ el, r: el.getBoundingClientRect() }))
        .filter(({ r }) => Math.abs(r.width - w) < 0.6 && Math.abs(r.height - h) < 0.6 && r.width > 0)
        .sort((a, b) => a.r.left - b.r.left || a.r.top - b.r.top);
      const sans = trouves.filter(({ el }, i) => !trouves.some((o, j) => j !== i && o.el.contains(el)));
      window.__cadres = sans.map(({ el }) => el);
      return sans.map(({ r }) => ({ x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height }));
    })()`);
    const rang = m.phone ?? 0;
    const cadre = cadres[rang];
    if (!cadre) { resultat.statut = "absente"; resultat.raison = `téléphone ${rang + 1} introuvable (${cadres.length} cadre(s) de ${pw}×${ph} dans ${m.fichier})`; return resultat; }
    // Coins carrés comme ceux de l'app (le cadre dessiné a 40 px de rayon).
    await page.evaluer(`window.__cadres[${rang}].style.borderRadius = "0"`);
    if (o.geo) {
      const tout = await page.evaluer(GEO(cadre.x, cadre.y));
      fs.mkdirSync(path.join(sortie, "geo", "maquette"), { recursive: true });
      fs.writeFileSync(path.join(sortie, "geo", "maquette", `${entree.nom}.json`), JSON.stringify(tout.filter((g) => g.x >= -1 && g.y >= -1 && g.x < pw && g.y < ph)));
    }
    const png = await page.capturer({ x: Math.round(cadre.x), y: Math.round(cadre.y), width: pw, height: ph });
    fs.mkdirSync(path.join(sortie, "maquette"), { recursive: true });
    fs.writeFileSync(path.join(sortie, resultat.fichier), png);
    const { width, height } = decodePng(png);
    resultat.taille = [width, height];
  } catch (error) {
    resultat.statut = "absente";
    resultat.raison = `erreur : ${error.message}`;
  } finally {
    await page.fermer();
  }
  return resultat;
}

// ---------------------------------------------------------------------------
// Programme
// ---------------------------------------------------------------------------
const o = options(process.argv.slice(2));
const { default: tous } = await import(pathToFileURL(o.ecrans).href);
const ecrans = o.seulement ? tous.filter((e) => o.seulement.some((s) => e.nom.toLowerCase().includes(s))) : tous;
if (!ecrans.length) { console.error("Aucun écran ne correspond à --seulement."); process.exit(2); }

fs.mkdirSync(o.sortie, { recursive: true });
const profil = fs.mkdtempSync(path.join(os.tmpdir(), "ostal-web-mock-chrome-"));
let serveur = null;
let chrome = null;
let cdp = null;
let arrete = false;

async function nettoyer() {
  if (arrete) return;
  arrete = true;
  try { await cdp?.send("Browser.close"); } catch { /* déjà fermé */ }
  cdp?.fermer();
  if (chrome && chrome.exitCode === null) {
    await Promise.race([new Promise((r) => chrome.once("exit", r)), sleep(3000)]);
    if (chrome.exitCode === null) chrome.kill("SIGKILL");
  }
  // Les processus d'aide de Chrome portent notre profil jetable dans leur ligne de commande : ce sont les nôtres.
  try {
    const restes = execFileSync("pgrep", ["-f", profil], { encoding: "utf8" }).split("\n").filter(Boolean).map(Number).filter((p) => p !== process.pid);
    for (const pid of restes) { try { process.kill(pid, "SIGKILL"); } catch { /* déjà parti */ } }
  } catch { /* aucun reste */ }
  await serveur?.close();
  fs.rmSync(profil, { recursive: true, force: true });
}
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => { nettoyer().finally(() => process.exit(130)); });

let code = 0;
try {
  serveur = await start({ port: 0, quiet: true, ...(o.web ? { web: o.web } : {}) });
  const lance = await lancerChrome(o.chrome, profil);
  chrome = lance.child;
  cdp = await connecter(lance.wsUrl);
  const surete = {};
  const captures = { date: new Date().toISOString().replace("T", " ").slice(0, 16), ecrans: [] };
  for (const entree of ecrans) {
    const ligne = { nom: entree.nom, scenario: entree.scenario ?? "normal", theme: entree.theme ?? "sombre", maquette: { fichier: entree.maquette?.fichier, phone: entree.maquette?.phone } };
    if (o.app) ligne.app = await capturerApp(cdp, serveur, entree, o.sortie, surete);
    else ligne.app = { statut: "non atteint", raison: "--sans-app" };
    if (o.maquettes && entree.maquette) ligne.maquette = { ...ligne.maquette, ...(await capturerMaquette(cdp, entree, o.sortie)) };
    else ligne.maquette = { ...ligne.maquette, statut: "absente", raison: o.maquettes ? "pas de maquette" : "--sans-maquettes" };
    console.log(`${ligne.app.statut === "ok" ? "ok         " : "non atteint"} ${entree.nom}${ligne.app.raison ? `  (${ligne.app.raison})` : ""}${ligne.app.erreurs?.length ? `  [${ligne.app.erreurs.length} erreur(s) console]` : ""}`);
    captures.ecrans.push(ligne);
  }
  captures.zonesSures = surete.ok ? "simulées (Emulation.setSafeAreaInsetsOverride)" : `NON simulées : ${surete.raison ?? "?"}`;
  fs.writeFileSync(path.join(o.sortie, "captures.json"), `${JSON.stringify(captures, null, 2)}\n`);
  if (o.mesure) {
    const r = mesurer(o.sortie);
    console.log(`\n${r.mesures} écrans mesurés sur ${r.ecrans} (${r.nonAtteints} non atteints), écart moyen ${r.ecartMoyen ?? "n/a"} %\nRapport : ${path.join(o.sortie, "rapport.md")}`);
  } else console.log(`\nCaptures : ${o.sortie}`);
} catch (error) {
  console.error(error);
  code = 1;
} finally {
  await nettoyer();
}
process.exit(code);
