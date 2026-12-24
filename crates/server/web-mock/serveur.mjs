// Serveur de test de l'app web d'Ostal : sert `crates/server/web/` comme le vrai serveur (mêmes
// routes sous /app/, même politique de sécurité) et simule son API avec les données de démo des
// maquettes. Aucune dépendance, node 22. Il ne se lie qu'à 127.0.0.1 et refuse le port 8443 (celui
// du vrai serveur Ostal). Rien ici ne parle à une vraie maison, à une caméra ni à un service.
//
//   node crates/server/web-mock/serveur.mjs [port] [--scenario=normal] [--web=<dossier>]
//   (--web : servir une autre copie de crates/server/web/, par exemple une version du dépôt exportée avec git archive)
//
// Scénarios : voir SCENARIOS. On en change par `?scenario=<nom>` sur n'importe quelle adresse, ou
// par `GET /__mock/scenario/<nom>` ; le serveur le retient et repart de l'état de départ du
// scénario (les clients connectés sont coupés et se resynchronisent). Les commandes (allumer, fermer,
// mode…) modifient l'état en mémoire et diffusent leurs événements par le WebSocket.
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { paintPng } from "./png.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../../..");
const WEB = path.join(ROOT, "crates/server/web");

export const SCENARIOS = {
  normal: "Les données des maquettes : tout va bien.",
  alerte: "Le volet de la chambre ne répond plus.",
  "verification-lente": "Comme « alerte », mais « Vérifier maintenant » reste sans résultat.",
  revient: "Le volet de la chambre ne répond plus, mais « Vérifier maintenant » le retrouve.",
  "sans-plan": "Aucune pièce dessinée : tous les appareils sont « Sans pièce ».",
  "vide-temperatures": "Aucun thermomètre sur le serveur.",
  "historique-vide": "Les thermomètres existent mais l'historique est vide.",
  "hors-ligne": "L'API ne répond plus (connexions coupées) ; les fichiers de l'app restent servis.",
  froid: "L'API ne répond jamais (requêtes laissées ouvertes) : démarrage à froid.",
  connexion: "Pas de session : seul un jeton obtenu par /api/login est reconnu.",
  "erreur-connexion": "Le login répond « Identifiant ou mot de passe incorrect ».",
  "trop-d-essais": "Le login répond « Trop d'essais » (30 s).",
  "camera-panne": "La caméra Garage ne répond plus.",
  "camera-connexion": "Les flux vidéo ne répondent jamais (« Connexion… »).",
  "camera-codec": "Les flux vidéo annoncent un codec non pris en charge.",
  "commande-erreur": "Toute commande d'appareil est refusée (erreur 500).",
  "commande-refusee": "Une commande est acceptée, puis l'appareil la refuse (une seconde après).",
  "commande-sans-reponse": "Une commande est acceptée, puis l'appareil ne répond pas (une seconde après) : la fin est inconnue.",
  "commande-figee": "Une commande ne reçoit jamais de réponse (réseau figé) ; le reste marche.",
  "demandes-trois": "Trois demandes courtes d'un agent d'IA (la première, la dernière et celle du milieu).",
  demandes: "Deux demandes d'un agent d'IA attendent l'accord d'une personne (la première, longue, avec 11 automatismes).",
  meteo: "L'extension Météo a un relevé : « À l'extérieur » 8,4 °C, et sa courbe horaire sur 7 jours.",
  "sans-evenement": "Aucun événement de détection.",
  visages: "La reconnaissance des visages est active : trois comptes (Hamdi et Anna ont donné leur accord, Léa non), trois groupes à nommer dont un ignoré, des événements avec des visages ; nommer, fusionner, corriger et « Oublier mon visage » marchent en mémoire.",
  membre: "Le compte est membre : comme « visages », sans la page Visages ni « Effacer », et l'interrupteur commun des notifications est grisé.",
  "visages-eteints": "La reconnaissance des visages est éteinte sur le Mac.",
  energie: "L'extension Électricité (Linky) a 400 jours de relevés et la courbe de la veille : section « Électricité » de Maison, page Consommation (avec la température dehors par jour et le mode de la maison : une semaine de vacances il y a 9 à 15 jours).",
  "energie-jeton-refuse": "Électricité : le jeton Conso API est refusé ; les relevés d'avant restent montrés.",
  gaz: "Les extensions Électricité (Linky) et Gaz (GRDF) ont 400 jours de relevés (kWh et m³ pour le gaz, la veille comprise) : section « Énergie » de Maison, page Consommation à deux fluides (température dehors et mode de la maison jour par jour ; le gaz suit le froid).",
  "gaz-identifiants-refuses": "Gaz seul : identifiant ou mot de passe GRDF refusés ; les relevés d'avant restent montrés, la veille manque (dernier jour relevé).",
  "grande-maison": "Dix pièces (six de plus que la démo, chacune avec une lampe) : l'écran Maison défile, le grand titre se replie.",
  "sans-automatisme": "Aucun automatisme.",
  "noms-longs": "Des noms longs partout (pièces, appareils, caméras, automatismes) ; un thermomètre et une porte ne répondent plus dans la même pièce, le volet de la chambre ne dit jamais sa position, une caméra ne répond plus sans qu'on sache depuis quand, un passage critique est en cours.",
  etages: "Un plan en vrais mètres sur deux étages (Rez-de-chaussée et Étage, 13 × 9 m) : appareils à un mètre l'un de l'autre, volets et fenêtres sur les murs du bord.",
};

const CSP = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; media-src blob:; "
  + "connect-src 'self'; manifest-src 'self'; worker-src 'self'; object-src 'none'; base-uri 'none'; "
  + "form-action 'self'; frame-ancestors 'none'";
const SECURITY = {
  "Content-Security-Policy": CSP,
  "Referrer-Policy": "no-referrer",
  "X-Frame-Options": "DENY",
  "Cross-Origin-Resource-Policy": "same-origin",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  "Cache-Control": "no-store",
};
const TYPES = {
  ".html": "text/html; charset=utf-8", ".css": "text/css; charset=utf-8", ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8", ".svg": "image/svg+xml", ".png": "image/png",
  ".webmanifest": "application/manifest+json", ".json": "application/json",
};
/** Les fichiers que le vrai serveur sert hors de `web/` (voir crates/server/src/net/webapp.rs). */
const OUTSIDE = {
  "tokens.css": path.join(ROOT, "design/tokens.css"),
  "logotype-clair.svg": path.join(ROOT, "assets/logo/ostal-logotype-clair.svg"),
  "logotype-sombre.svg": path.join(ROOT, "assets/logo/ostal-logotype-sombre.svg"),
};

// ---------------------------------------------------------------------------
// Le temps : tout est calculé à l'heure de Paris, comme les maquettes (« aujourd'hui 14:05 »)
// ---------------------------------------------------------------------------
const TZ = "Europe/Paris";
function parisParts(ms) {
  const parts = new Intl.DateTimeFormat("en-CA", { timeZone: TZ, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(ms);
  const get = (type) => Number(parts.find((p) => p.type === type).value);
  return { y: get("year"), m: get("month"), d: get("day"), h: get("hour"), mi: get("minute") };
}
/** L'instant (secondes Unix) de `h:mi` à Paris, `daysAgo` jours avant aujourd'hui. */
function parisClock(nowMs, daysAgo, h, mi) {
  const p = parisParts(nowMs);
  const guess = Date.UTC(p.y, p.m - 1, p.d - daysAgo, h, mi);
  let ms = guess;
  for (let i = 0; i < 2; i++) { // le décalage dépend de l'instant lui-même
    const q = parisParts(ms);
    ms += guess - Date.UTC(q.y, q.m - 1, q.d, q.h, q.mi);
  }
  return Math.round(ms / 1000);
}

// ---------------------------------------------------------------------------
// Les données de démo (celles des maquettes)
// ---------------------------------------------------------------------------
const CAM_BASE = 0xfffffff800000000n;
const camId = (n) => String(CAM_BASE + BigInt(n));
const reading = (metric, value, at) => ({ metric, value, at });
const CAPS = { temperature: false, humidity: false, contact: false, battery: false, power: false, energy: false, on_off: false, cover: false, cover_position: false };

function device(id, name, types, caps, latest, now, extra = {}) {
  const { icon = null, ...rest } = extra;
  extra = rest;
  return {
    device: { node_id: id, name, device_name: name, custom_name: null, icon, vendor: "Démo", product: types[0] ?? "Appareil", device_types: types, caps: { ...CAPS, ...caps }, bridge: null },
    status: { state: "online" },
    last_seen: now - 20,
    mode: { mode: "subscription", max_interval_s: 300 },
    latest,
    open_since: null,
    cover_motion: null,
    ...extra,
  };
}

function seedDevices(now) {
  const t = now - 30;
  return [
    device("1", "Plafonnier", ["Lampe"], { on_off: true, power: true }, [reading("on_off", 1, t), reading("power", 9, t)], now, { icon: "Light" }),
    device("2", "Thermomètre", ["Capteur de température"], { temperature: true, humidity: true, battery: true }, [reading("temperature", 21.8, t), reading("humidity", 46, t), reading("battery", 82, t)], now),
    device("3", "Volet", ["Volet roulant"], { cover: true, cover_position: true }, [reading("position", 100, t)], now, { cover_motion: "stopped" }),
    device("4", "Frigo", ["Prise"], { on_off: true, power: true, energy: true }, [reading("on_off", 1, t), reading("power", 86, t), reading("energy", 412.6, t)], now),
    device("5", "Volet", ["Volet roulant"], { cover: true, cover_position: true }, [reading("position", 35, t)], now, { cover_motion: "stopped" }),
    device("6", "Porte d'entrée", ["Capteur d'ouverture"], { contact: true, battery: true }, [reading("open", 0, t), reading("battery", 95, t)], now, { open_since: now - 3 * 3600 }),
    device("7", "Thermomètre", ["Capteur de température"], { temperature: true, humidity: true, battery: true }, [reading("temperature", 19.3, t), reading("humidity", 52, t), reading("battery", 8, t), reading("battery_low", 1, t)], now),
    device("8", "Volet", ["Volet roulant"], { cover: true, cover_position: true }, [reading("position", 100, t)], now, { cover_motion: "stopped" }),
  ];
}

const item = (id, nodeId, x, y) => ({ id: String(id), kind: { type: "Device", node_id: nodeId, symbol: null }, x, y, rotation: 0 });
function seedPlan() {
  return {
    version: 1,
    floors: [{
      id: "1",
      name: "Rez-de-chaussée",
      // La disposition de Mob-Plan (un cadre de 393 × 663, bord à bord) : un salon en haut sur toute la largeur, la cuisine
      // et l'entrée au milieu, la chambre en bas ; 1 unité = 39,3 pt (10 unités = la largeur de l'écran).
      rooms: [
        { id: "1", name: "Salon", x: 0, y: 0, w: 10, h: 5.6 },
        { id: "2", name: "Cuisine", x: 0, y: 5.6, w: 4.99, h: 5.34 },
        { id: "3", name: "Entrée", x: 4.99, y: 5.6, w: 5.01, h: 5.34 },
        { id: "4", name: "Chambre", x: 0, y: 10.94, w: 10, h: 5.93 },
      ],
      items: [
        item(1, "1", 1.78, 2.44), item(2, "2", 4.99, 2.44), item(3, "3", 8.19, 2.44),
        item(4, "4", 1.43, 7.79), item(5, "5", 3.56, 7.79),
        item(6, "6", 6.41, 7.79),
        { id: "9", kind: { type: "Camera", camera_id: camId(1), range: 0.5, fov: 90, shape: "Cone" }, x: 8.65, y: 7.79, rotation: 0 },
        item(7, "7", 2.8, 13.84), item(8, "8", 7.28, 13.84),
      ],
    }],
    shutters: [],
  };
}

/** Une maison en vrais mètres, sur deux étages (13 × 9 m) : des appareils à un mètre l'un de l'autre, des volets et des
 *  fenêtres posés sur les murs du bord, comme un plan dessiné sur le Mac. À l'ajustement (30 pt par mètre environ),
 *  des pastilles de taille fixe se touchent : c'est le cas à régler sur l'onglet Plan. */
function seedEtages(devices, now) {
  const t = now - 30;
  const lampe = (id, nom, allumee) => device(id, nom, ["Lampe"], { on_off: true, power: true }, [reading("on_off", allumee ? 1 : 0, t), reading("power", allumee ? 9 : 0, t)], now, { icon: "Light" });
  devices = [...devices,
    lampe("20", "Lampe cuisine", false), lampe("21", "Lampe chevet", true), lampe("22", "Lampe bureau", false),
    lampe("23", "Plafonnier ch. 2", false), lampe("24", "Plafonnier ch. 3", true), lampe("25", "Miroir", false)];
  const fenetre = (id, x, y) => ({ id: String(id), kind: { type: "Decor", symbol: "Window", label: "Fenêtre" }, x, y, rotation: 0 });
  const rdc = {
    id: "1", name: "Rez-de-chaussée",
    rooms: [
      { id: "1", name: "Salon", x: 0, y: 0, w: 7, h: 5 },
      { id: "2", name: "Cuisine", x: 7, y: 0, w: 6, h: 4 },
      { id: "3", name: "Entrée", x: 7, y: 4, w: 6, h: 5 },
      { id: "4", name: "Chambre 1", x: 0, y: 5, w: 7, h: 4 },
    ],
    items: [
      item(1, "1", 2, 2.2), item(2, "2", 3, 2.4), item(3, "3", 0, 2.5), fenetre(50, 3.5, 0),
      item(4, "4", 8.5, 1.5), item(5, "20", 9.3, 1.8),
      item(6, "6", 13, 6.5),
      { id: "9", kind: { type: "Camera", camera_id: camId(1), range: 2, fov: 90, shape: "Cone" }, x: 11, y: 7, rotation: 0 },
      item(7, "7", 1.2, 7), item(8, "21", 1.8, 6.8), item(10, "8", 0, 7.5), fenetre(51, 3, 9),
    ],
  };
  const etage = {
    id: "2", name: "Étage",
    rooms: [
      { id: "11", name: "Chambre 2", x: 0, y: 0, w: 6.5, h: 5 },
      { id: "12", name: "Chambre 3", x: 6.5, y: 0, w: 6.5, h: 5 },
      { id: "13", name: "Bureau", x: 0, y: 5, w: 6, h: 4 },
      { id: "14", name: "Salle de bain", x: 6, y: 5, w: 7, h: 4 },
    ],
    items: [
      item(20, "23", 3, 2.5), item(21, "5", 0, 2), fenetre(52, 6.5, 0),
      item(22, "24", 9.5, 2.5), fenetre(53, 13, 2.5),
      item(23, "22", 2.5, 7), fenetre(54, 0, 7),
      item(24, "25", 9, 6.6), fenetre(55, 9.6, 9),
    ],
  };
  return { devices, plan: { version: 1, floors: [rdc, etage], shutters: [] } };
}

function seedCameras(now) {
  const modesInterieure = { present: "eteinte", absent: "surveillance", nuit: "eteinte", vacances: "surveillance" };
  const modesExterieure = { present: "diffusion", absent: "surveillance", nuit: "surveillance", vacances: "surveillance" };
  const cam = (n, name, emplacement, modes) => ({
    id: camId(n), name, status: { state: "online" }, has_sub_stream: true, stream: { codec: "h264", width: 1280, height: 720 }, emplacement, modes,
  });
  return [cam(1, "Entrée", "interieure", modesInterieure), cam(2, "Garage", "exterieure", modesExterieure), cam(3, "Jardin", "exterieure", modesExterieure)];
}

/** Les visages du serveur de test : trois comptes, des signatures (par identifiant de vignette), trois groupes. */
function seedFaces(now, scenario) {
  const hex = (n) => n.toString(16).padStart(16, "0");
  const sigs = (from, count) => Array.from({ length: count }, (_, i) => hex(from + i));
  return {
    on: scenario !== "visages-eteints",
    accounts: [
      { person: "u1", display_name: "Hamdi", consent: true },
      { person: "u2", display_name: "Anna", consent: true },
      { person: "u3", display_name: "Léa", consent: false },
    ],
    people: { u1: sigs(0x100, 9), u2: sigs(0x200, 5), u3: [], "c-00000000000000c1": sigs(0x600, 4) },
    // Les contacts sans compte (leurs signatures sont dans `people`, sous leur identifiant).
    disabled: [{ person: "u7", display_name: "Sam", sigs: sigs(0x700, 3) }],
    contacts: [{ person: "c-00000000000000c1", display_name: "Marie", agreed_by: "Hamdi", agreed_at: now - 86400 * 4, child: false, counts_as_house: true }],
    groups: [
      { id: hex(0xa1), sigs: sigs(0x300, 14), ignored: false, cameras: [camId(1), camId(2)], last_seen: now - 3600 * 5 },
      { id: hex(0xa2), sigs: sigs(0x400, 3), ignored: false, cameras: [camId(3)], last_seen: now - 86400 * 2 },
      { id: hex(0xa3), sigs: sigs(0x500, 6), ignored: true, cameras: [camId(2)], last_seen: now - 86400 * 3 },
    ],
  };
}

function seedEvents(now, scenario) {
  const ev = (id, cam, name, classes, daysAgo, h, mi, niveau, description) => {
    const start = parisClock(now * 1000, daysAgo, h, mi);
    return { id, camera_id: camId(cam), camera_name: name, classes, score: 0.9, start, end: start + 24, has_clip: false, clip_s: 0, in_progress: false, ...(niveau != null ? { niveau } : {}), ...(description ? { description } : {}) };
  };
  const faces = scenario === "visages" || scenario === "membre" ? { e1: [{ person: "u1", score: 0.71 }], e4: [{ person: null, score: 0.21 }], e5: [{ person: "u2", score: 0.58 }, { person: null, score: 0.12 }], e8: [{ person: "u1", score: 0.66 }, { person: null, score: 0.14 }] } : {};
  const withFaces = (e) => (faces[e.id.slice(0, 2)] ? { ...e, faces: faces[e.id.slice(0, 2)] } : e);
  return [
    ev("e1-garage-personne", 2, "Garage", ["personne"], 0, 14, 5, 1, "Une personne s'approche de la porte du garage."),
    ev("e2-garage-vehicule", 2, "Garage", ["vehicule"], 0, 12, 48),
    ev("e3-jardin-animal", 3, "Jardin", ["chat"], 0, 9, 31),
    ev("e4-jardin-personne", 3, "Jardin", ["personne"], 1, 22, 17, 2, "Une personne traverse le jardin de nuit."),
    ev("e5-entree-personne", 1, "Entrée", ["personne"], 1, 17, 45, 1),
    ev("e6-garage-vehicule", 2, "Garage", ["vehicule"], 1, 8, 12),
    ev("e7-jardin-animal", 3, "Jardin", ["chien"], 1, 6, 40),
    ev("e8-entree-personne", 1, "Entrée", ["personne"], 0, 15, 2),
  ].map(withFaces);
}

/** Des automatismes inventés (`rules` et `rule_runs` de l'état complet), un par cas de la page Automatismes : réussi,
 *  échoué, arrêté pendant son attente, inactif, jamais parti et empêché par le mode, appareil disparu. */
function seedRules(now, scenario) {
  if (scenario === "sans-automatisme") return { rules: [], runs: [] };
  const all = Array(7).fill(true);
  const rule = (id, name, trigger, actions, conditions = [], enabled = true) => ({ id, name, enabled, trigger, conditions, actions, cooldown_s: 60 });
  const long = scenario === "noms-longs";
  const rules = [
    rule("1", long ? "Fermer tous les volets du rez-de-chaussée à la tombée de la nuit en semaine" : "Volets du soir", { type: "Time", hour: 21, minute: 30, days: [true, true, true, true, true, false, false] }, [{ type: "SetCover", node_id: "3", command: "Close" }, { type: "SetCover", node_id: "5", command: { Position: 20 } }]),
    rule("2", "Entrée éclairée", { type: "Contact", node_id: "6", open: true }, [{ type: "SetOnOff", node_id: "1", command: "On" }, { type: "Delay", seconds: 600 }, { type: "SetOnOff", node_id: "1", command: "Off" }], [{ type: "TimeBetween", from: [20, 0], to: [7, 0] }]),
    rule("3", "Alerte absence", { type: "Detection", camera_id: null, classes: ["personne"] }, [{ type: "Notify", title: "{regle}", message: "{description}" }, { type: "Webhook", url: "https://example.org/secret-jamais-montre", body: "" }], [{ type: "Mode", is: ["absent", "vacances"] }]),
    rule("4", "Chambre trop chaude", { type: "Threshold", node_id: "7", measure: "Temperature", above: true, value: 26, for_s: 600 }, [{ type: "Notify", title: "t", message: "m" }], [], false),
    rule("5", "Ancienne prise", { type: "Time", hour: 23, minute: 0, days: all }, [{ type: "SetOnOff", node_id: "999", command: "Off" }]),
  ];
  const run = (rule_id, at, ok, detail) => ({ rule_id, name: rules.find((r) => r.id === rule_id).name, at, ok, detail });
  const runs = [
    run("2", now - 3 * 86400, true, "Plafonnier : allumer ; attente 600 s ; Plafonnier : éteindre"),
    run("1", now - 86400, false, "Volet : fermer ; échec : Volet : ouvrir à 20 %: appareil non connecté pour l'instant"),
    run("2", now - 7200, true, "Plafonnier : allumer ; attente 600 s ; arrêtée : la règle a été modifiée pendant l'attente"),
  ];
  return { rules, runs };
}

const PUSH_KEY = "BM3Vbjq0mG2SyqW9v4q1c3o0k8m2l5n7p9r1t3v5x7z9B1D3F5H7J9L1N3P5R7T9V1X3Z5b7d9f1h3j5l7n9p1r3t5";
const INSTALLATION = "mock-installation-0001";
/** Les demandes d'un agent d'IA du scénario « demandes » (GET /api/agent-requests). */
function seedRequests(scenario, now = Date.now() / 1000) {
  if (scenario === "demandes-trois") {
    return ["Ouvrir le volet de la chambre.", "Allumer la prise du salon.", "Mettre la maison en mode Absent."].map((text, i) => (
      { id: "abc"[i].repeat(32), agent: "Claude Code", text, details: ["Un motif court."], rules: [], created: now + i, expires: now + 280 + i }));
  }
  if (scenario !== "demandes") return [];
  return [
    {
      id: "a".repeat(32), agent: "Claude Code", text: "Mettre la maison en mode Vacances.", created: now, expires: now + 276,
      details: ["Le mode Vacances dit que la maison est vide.", `Un long motif : ${"les volets se ferment et les lampes s'éteignent, ".repeat(9)}fin.`],
      rules: ["Volets du soir", "Lampes éteintes", "Chauffage réduit", "Prise du salon", "Alarme caméra", "Volet de la chambre", "Simulation", "Rappel du soir", "Arrosage", "Portail", "Veilleuse"],
    },
    { id: "b".repeat(32), agent: "Claude Code", text: "Ouvrir le volet de la chambre.", details: [], rules: [], created: now + 1, expires: now + 290 },
  ];
}

function seedState(scenario, nowMs = Date.now()) {
  const now = Math.floor(nowMs / 1000);
  let devices = seedDevices(now);
  let plan = seedPlan();
  let cameras = seedCameras(now);
  if (["alerte", "revient", "verification-lente"].includes(scenario)) {
    const v = devices.find((d) => d.device.node_id === "8");
    v.status = { state: "unreachable", code: "device_unreachable", detail: null, retry_in_s: 30 };
    v.last_seen = parisClock(nowMs, 0, 18, 2);
    v.mode = { mode: "polling", every_s: 60 };
  }
  if (scenario === "grande-maison") {
    // Six pièces de plus, sous la Chambre : une lampe chacune (la dernière allumée), pour que Maison dépasse l'écran.
    const noms = ["Bureau", "Couloir", "Garage", "Cave", "Terrasse", "Atelier"];
    noms.forEach((nom, i) => {
      const id = String(20 + i);
      devices.push(device(id, `Lampe ${nom.toLowerCase()}`, ["Lampe"], { on_off: true, power: true }, [reading("on_off", i === noms.length - 1 ? 1 : 0, now - 30), reading("power", 0, now - 30)], now, { icon: "Light" }));
      plan.floors[0].rooms.push({ id: String(10 + i), name: nom, x: 0, y: 16.9 + i * 3, w: 10, h: 3 });
      plan.floors[0].items.push(item(100 + i, id, 5, 18.4 + i * 3));
    });
  }
  const events = scenario === "sans-evenement" ? [] : seedEvents(now, scenario);
  if (scenario === "noms-longs") {
    const by = (id) => devices.find((d) => d.device.node_id === id);
    const rename = { 2: "Thermomètre à côté de la bibliothèque du grand salon", 6: "Détecteur de la porte d'entrée principale", 7: "Thermomètre de la chambre des parents", 4: "Réfrigérateur et congélateur de la cuisine", 5: "Volet de la fenêtre au-dessus de l'évier", 8: "Volet de la baie vitrée côté jardin" };
    for (const [id, name] of Object.entries(rename)) by(id).device.name = name;
    for (const id of ["2", "6"]) { by(id).status = { state: "unreachable", code: "device_unreachable", detail: null, retry_in_s: 30 }; by(id).last_seen = parisClock(nowMs, 2, 18, 2); }
    // Un volet qui reçoit les ordres mais ne dit pas où il est (Somfy RTS).
    by("8").device.caps.cover_position = false;
    by("8").latest = [];
    const rooms = plan.floors[0].rooms;
    rooms[0].name = "Grand salon et salle à manger du rez-de-chaussée";
    rooms[3].name = "Chambre des parents";
    plan.floors[0].items.find((i) => i.kind.node_id === "6").x = 1.5; // la porte d'entrée est dans le salon
    plan.floors[0].items.find((i) => i.kind.node_id === "6").y = 4.6;
    cameras[1].name = "Portail du jardin côté rue des Lilas";
    cameras[1].status = { state: "unreachable", problem: "unreachable", detail: null };
    for (const e of events) if (e.camera_name === "Garage") e.camera_name = cameras[1].name;
    Object.assign(events[0], { niveau: 2, in_progress: true, classes: ["personne", "chien"] });
  }
  if (scenario === "etages") ({ devices, plan } = seedEtages(devices, now));
  if (scenario === "sans-plan") plan ={ version: 1, floors: [{ id: "1", name: "Rez-de-chaussée", rooms: [], items: [] }], shutters: [] };
  if (scenario === "vide-temperatures") {
    const gone = new Set(["2", "7"]);
    devices = devices.filter((d) => !gone.has(d.device.node_id));
    for (const f of plan.floors) f.items = f.items.filter((i) => !gone.has(i.kind.node_id));
  }
  if (scenario === "camera-panne") {
    const j = cameras.find((c) => c.name === "Garage");
    j.status = { state: "unreachable", problem: "unreachable", detail: null, since: now - 4 * 3600 };
  }
  return {
    scenario,
    seq: 1,
    now,
    devices,
    plan,
    cameras,
    mode: "present",
    events,
    rules: seedRules(now, scenario),
    faces: ["visages", "membre", "visages-eteints"].includes(scenario) ? seedFaces(now, scenario) : null,
    presence: [{ name: "Hamdi", me: true, state: "home" }, { name: "Léa", me: false, state: "away", since: parisClock(nowMs, 0, 17, 20) }],
    phones: { linked: true, box_link: "ok", mine: null, free: ["iPhone de Hamdi", "Pixel 8", "Téléphone inconnu"] },
    weather: scenario === "meteo"
      ? { enabled: true, place: "Lyon", reading: { temperature: 8.4, humidity: 82, pressure: 1014, at: now - 600 }, failing: false, hourly: outsideHourly(now) }
      : { enabled: true, place: "Lyon", reading: null, failing: false },
    energy: { electricity: seedElectricity(scenario === "gaz" ? "energie" : scenario, nowMs), gas: seedGas(scenario, nowMs), outside: seedOutside(scenario, nowMs) },
    pushEnabled: true,
    pushSubs: [],
    connections: [
      { id: INSTALLATION, name: "iPhone · Safari", kind: "web", device: "iphone", via: "local", last_seen: parisClock(nowMs, 0, 18, 31), current: true },
      { id: "mock-installation-0002", name: "iPad · Safari", kind: "web", device: "ipad", via: "tailscale", last_seen: parisClock(nowMs, 1, 21, 4), current: false },
    ],
    tokens: new Set(),
  };
}

// ---------------------------------------------------------------------------
// Historique de température : déterministe, sur une grille de 10 minutes comptée depuis `until`
// ---------------------------------------------------------------------------
const CURVES = {
  // [heure du jour (0 à 24, 24 = maintenant), °C] ; les extrêmes sont ceux des maquettes
  2: [[0, 20.4], [3, 19.0], [6, 18.2], [11, 20.5], [15, 23.1], [19, 22.6], [24, 21.8]],
  7: [[0, 18.4], [4, 16.1], [10, 18.2], [15, 20.4], [20, 19.9], [24, 19.3]],
};
function curveAt(anchors, h) {
  for (let i = 1; i < anchors.length; i++) {
    const [h0, v0] = anchors[i - 1];
    const [h1, v1] = anchors[i];
    if (h <= h1) {
      const k = (1 - Math.cos(Math.PI * ((h - h0) / (h1 - h0)))) / 2;
      return v0 + (v1 - v0) * k;
    }
  }
  return anchors[anchors.length - 1][1];
}
function historyPoints(id, since, until) {
  const anchors = CURVES[id];
  if (!anchors) return [];
  const step = until - since <= 3 * 3600 ? 300 : 600;
  const out = [];
  for (let at = until; at >= since; at -= step) {
    const hoursAgo = (until - at) / 3600;
    const day = Math.max(0, Math.ceil(hoursAgo / 24) - 1);
    const h = 24 - (hoursAgo - day * 24);
    const wobble = day === 0 ? 0 : 0.5 * Math.sin(day * 1.7 + Number(id));
    out.push({ metric: "temperature", at, value: Math.round((curveAt(anchors, h) + wobble) * 100) / 100 });
  }
  return out.reverse();
}

// La température extérieure, une valeur par heure sur 7 jours (`hourly` de GET /api/weather :
// paires [t, °C], triées, jamais dans le futur). Grille comptée depuis `now` : le dernier point est
// le relevé (8,4 °C) ; sur les dernières 24 h, min 3,1 et max 9,6 comme la planche Mob-Temperatures.
const OUTSIDE_DAY = [[0, 5.2], [4, 3.1], [9, 4.6], [15, 9.6], [20, 9.0], [24, 8.4]];
function outsideHourly(now) {
  const out = [];
  for (let k = 167; k >= 0; k--) {
    const day = Math.floor(k / 24);
    const h = 24 - (k - day * 24);
    const wobble = day === 0 ? 0 : 1.2 * Math.sin(day * 1.7 + 3) + 0.6 * Math.sin(k * 0.9);
    out.push([now - k * 3600, Math.round((curveAt(OUTSIDE_DAY, h) + wobble) * 10) / 10]);
  }
  return out;
}

// La consommation d'électricité (GET /api/energy) : 400 jours jusqu'à la veille (date locale), plus en hiver, et
// la courbe à la demi-heure des 7 derniers jours (nuit basse, pics le matin et le soir). Déterministe.
const pad2 = (n) => String(n).padStart(2, "0");
const localKey = (d) => `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
const ENERGY_SCENARIOS = new Set(["energie", "energie-jeton-refuse", "gaz", "gaz-identifiants-refuses"]);

// Le jour `k` jours avant aujourd'hui (date locale, à midi) : la température dehors (`outside` de GET /api/energy,
// saisons plus un écart d'un jour à l'autre) et la part du temps où la maison était vide (GET /api/mode/history) :
// une semaine de vacances il y a 9 à 15 jours, les jours de semaine vides de 8 h 30 à 18 h 30, le week-end deux
// heures et demie l'après-midi. Le gaz suit le froid et l'électricité baisse quand la maison est vide. Déterministe.
function mockDay(nowMs, k) {
  const d = new Date(nowMs);
  d.setHours(12, 0, 0, 0);
  d.setDate(d.getDate() - k);
  const doy = Math.floor((d - new Date(d.getFullYear(), 0, 0)) / 86400000);
  const mean = Math.round((12 - 9 * Math.cos((2 * Math.PI * (doy - 15)) / 365) + 2.6 * Math.sin(k * 0.9) + 1.1 * Math.cos(k * 2.3)) * 10) / 10;
  const weekend = d.getDay() === 0 || d.getDay() === 6;
  const vacation = k >= 9 && k <= 15;
  const away = vacation ? 1 : weekend ? 0.104 : 0.417;
  return { d, key: localKey(d), mean, min: Math.round((mean - 3.5 - Math.abs(Math.sin(k)) * 2) * 10) / 10, max: Math.round((mean + 4 + Math.abs(Math.cos(k)) * 2) * 10) / 10, away, vacation, weekend };
}

// La température dehors jour par jour (`outside` de GET /api/energy) : 400 jours jusqu'à la veille.
function seedOutside(scenario, nowMs) {
  if (!ENERGY_SCENARIOS.has(scenario)) return { enabled: false, daily: [] };
  const daily = [];
  for (let k = 400; k >= 1; k--) {
    const m = mockDay(nowMs, k);
    daily.push([m.key, m.mean, m.min, m.max]);
  }
  return { enabled: true, daily };
}

// GET /api/mode/history?since=AAAA-MM-JJ : 6 mois au plus (183 jours), aujourd'hui compris (en cours) ; rien de connu
// hors des scénarios d'énergie. Comme le vrai serveur : seulement le mode, jamais qui.
function modeHistory(scenario, nowMs, since) {
  const oldest = mockDay(nowMs, 183).key;
  const from = /^\d{4}-\d{2}-\d{2}$/.test(since ?? "") ? (since > oldest ? since : oldest) : mockDay(nowMs, 29).key;
  const known = ENERGY_SCENARIOS.has(scenario);
  const intervals = [];
  const daily = [];
  for (let k = 183; k >= 0; k--) {
    const m = mockDay(nowMs, k);
    if (m.key < from) continue;
    const midnight = new Date(m.d);
    midnight.setHours(0, 0, 0, 0);
    const t0 = midnight.getTime() / 1000;
    const at = (h) => Math.min(t0 + h * 3600, nowMs / 1000);
    if (!known) { daily.push([m.key, null]); continue; }
    const spans = m.vacation ? [[0, 24, "vacances"]] : m.weekend ? [[0, 14, "present"], [14, 16.5, "absent"], [16.5, 24, "present"]] : [[0, 8.5, "present"], [8.5, 18.5, "absent"], [18.5, 24, "present"]];
    let total = 0;
    let away = 0;
    for (const [a, b, mode] of spans) {
      const s = at(a);
      const e = at(b);
      if (e <= s) continue;
      intervals.push([s, e, mode]);
      total += e - s;
      if (mode !== "present") away += e - s;
    }
    daily.push([m.key, total >= 3600 ? Math.round((away / total) * 1000) / 1000 : null]);
  }
  // Des intervalles contigus du même mode sont fusionnés, comme le serveur qui ne note que les changements.
  const merged = [];
  for (const iv of intervals) {
    const last = merged.at(-1);
    if (last && last[2] === iv[2] && Math.abs(last[1] - iv[0]) < 1) last[1] = iv[1];
    else merged.push([...iv]);
  }
  return { since: from, oldest, mode: "present", intervals: merged, daily };
}
function seedElectricity(scenario, nowMs) {
  if (scenario !== "energie" && scenario !== "energie-jeton-refuse") {
    return { enabled: false, state: "off", yesterday: null, daily: [], curve: [], last_ok: null, backfilling: false, curve_unavailable: false };
  }
  const daily = [];
  for (let k = 400; k >= 1; k--) {
    const m = mockDay(nowMs, k);
    // Plus en hiver (éclairage) ; la maison vide consomme le talon (frigo, box) : -55 % le temps vide.
    const base = 10 + 0.25 * (12 - m.mean) + 1.2 * Math.sin(k * 1.7) + 0.5 * Math.cos(k * 0.37);
    const kwh = Math.max(2.5, base * (1 - 0.55 * m.away));
    daily.push([m.key, Math.round(kwh * 1000) / 1000]);
  }
  const midnight = new Date(nowMs);
  midnight.setHours(0, 0, 0, 0);
  const end = midnight.getTime() / 1000;
  const bump = (h, c, w, a) => a * Math.exp(-(((h - c) / w) ** 2));
  const curve = [];
  for (let t = end - 7 * 86400; t < end; t += 1800) {
    const h = new Date(t * 1000).getHours() + new Date(t * 1000).getMinutes() / 60 + 0.5;
    const w = 180 + bump(h, 7.5, 1, 1400) + bump(h, 12.5, 1.2, 700) + bump(h, 19.5, 1.6, 2100) + 120 * Math.abs(Math.sin(t / 1800 * 0.9));
    curve.push([t, Math.round(w) / 1000]);
  }
  const last = daily[daily.length - 1];
  return {
    enabled: true,
    state: scenario === "energie" ? "ok" : "rejected",
    yesterday: { date: last[0], kwh: last[1] },
    daily,
    curve,
    last_ok: Math.floor(nowMs / 1000) - (scenario === "energie" ? 3 * 3600 : 3 * 86400),
    backfilling: false,
    curve_unavailable: false,
  };
}

// Le gaz (GET /api/energy, « gas ») : 400 jours jusqu'à la veille (« gaz ») ou jusqu'à l'avant-veille
// (« gaz-identifiants-refuses » : GRDF ne répond plus), le chauffage l'hiver, m³ entiers et kWh = m³ × 11,2. Déterministe.
function seedGas(scenario, nowMs) {
  if (scenario !== "gaz" && scenario !== "gaz-identifiants-refuses") {
    return { enabled: false, state: "off", yesterday: null, latest: null, daily: [], volume: [], last_ok: null, backfilling: false };
  }
  const refused = scenario === "gaz-identifiants-refuses";
  const daily = [];
  const volume = [];
  for (let k = 400; k >= (refused ? 2 : 1); k--) {
    const m = mockDay(nowMs, k);
    // Le chauffage suit le froid (sous 17 °C dehors) ; en vacances, le thermostat est baissé (hors-gel).
    const heating = Math.max(0, 17 - m.mean) * 0.6 * (m.vacation ? 0.3 : 1);
    const m3 = Math.round(0.8 + heating + 0.6 * Math.abs(Math.sin(k * 1.3)));
    daily.push([m.key, Math.round(m3 * 11.2)]);
    volume.push([m.key, m3]);
  }
  const last = daily.length - 1;
  const lastDay = { date: daily[last][0], kwh: daily[last][1], m3: volume[last][1] };
  return {
    enabled: true,
    state: refused ? "rejected" : "ok",
    yesterday: refused ? null : lastDay,
    latest: lastDay,
    daily,
    volume,
    last_ok: Math.floor(nowMs / 1000) - (refused ? 2 * 86400 : 4 * 3600),
    backfilling: false,
  };
}

// ---------------------------------------------------------------------------
// Images factices (aucune vidéo réelle) : un dégradé par caméra
// ---------------------------------------------------------------------------
const pngCache = new Map();
// La vignette d'un événement : un aplat gris sombre uni (#141414), comme le « carré » de la planche Mob-Evenements.
function eventPng() {
  if (!pngCache.has("evenement")) pngCache.set("evenement", paintPng(320, 180, () => [20, 20, 20]));
  return pngCache.get("evenement");
}
function placeholderPng(seed) {
  if (!pngCache.has(seed)) {
    const hue = [[22, 46, 58], [38, 52, 40], [54, 42, 36], [30, 36, 62]][seed % 4];
    pngCache.set(seed, paintPng(320, 180, (x, y) => {
      const k = 0.55 + 0.45 * (y / 180);
      const bar = ((x >> 5) + (y >> 5)) % 2 ? 6 : 0;
      return hue.map((c) => Math.min(255, Math.round(c * k) + bar));
    }));
  }
  return pngCache.get(seed);
}

// ---------------------------------------------------------------------------
// WebSocket minimal (le serveur HTTP de node n'en a pas) : trames texte, ping, fermeture
// ---------------------------------------------------------------------------
const GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
function textFrame(text) {
  const payload = Buffer.from(text, "utf8");
  const n = payload.length;
  const head = n < 126 ? Buffer.from([0x81, n]) : n < 65536 ? Buffer.from([0x81, 126, n >> 8, n & 255]) : (() => { const b = Buffer.alloc(10); b[0] = 0x81; b[1] = 127; b.writeBigUInt64BE(BigInt(n), 2); return b; })();
  return Buffer.concat([head, payload]);
}
const controlFrame = (opcode, payload = Buffer.alloc(0)) => Buffer.concat([Buffer.from([0x80 | opcode, payload.length]), payload]);

function readFrames(socket, onFrame) {
  let buffer = Buffer.alloc(0);
  socket.on("data", (chunk) => {
    buffer = Buffer.concat([buffer, chunk]);
    for (;;) {
      if (buffer.length < 2) return;
      const opcode = buffer[0] & 15;
      const masked = (buffer[1] & 128) !== 0;
      let length = buffer[1] & 127;
      let offset = 2;
      if (length === 126) { if (buffer.length < 4) return; length = buffer.readUInt16BE(2); offset = 4; }
      else if (length === 127) { if (buffer.length < 10) return; length = Number(buffer.readBigUInt64BE(2)); offset = 10; }
      if (buffer.length < offset + (masked ? 4 : 0) + length) return;
      const mask = masked ? buffer.subarray(offset, offset + 4) : null;
      offset += masked ? 4 : 0;
      const payload = Buffer.from(buffer.subarray(offset, offset + length));
      if (mask) for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i & 3];
      buffer = buffer.subarray(offset + length);
      onFrame(opcode, payload);
    }
  });
}

// ---------------------------------------------------------------------------
// Le serveur
// ---------------------------------------------------------------------------
export function start({ port = 0, scenario = "normal", quiet = true, web = WEB } = {}) {
  if (Number(port) === 8443) return Promise.reject(new Error("Le port 8443 est celui du vrai serveur Ostal : refusé."));
  if (!(scenario in SCENARIOS)) return Promise.reject(new Error(`Scénario inconnu : ${scenario}`));
  let S = seedState(scenario);
  S.requests = seedRequests(S.scenario);
  const sockets = new Set(); // toutes les connexions TCP, pour les couper à l'arrêt
  const held = new Set(); // les requêtes laissées ouvertes (scénario « froid »)
  const wsClients = new Set(); // les WebSocket /api/ws
  const streams = new Set(); // les flux de caméra (muets)
  const timers = new Set();
  let closed = false;
  const log = (...args) => { if (!quiet) console.error("[mock]", ...args); };

  const later = (ms, fn) => {
    const timer = setTimeout(() => { timers.delete(timer); if (!closed) fn(); }, ms);
    timer.unref?.();
    timers.add(timer);
  };

  const setScenario = (name) => {
    S = seedState(name);
    S.requests = seedRequests(name);
    for (const t of timers) clearTimeout(t);
    timers.clear();
    for (const c of wsClients) c.destroy();
    wsClients.clear();
    for (const c of streams) c.destroy();
    streams.clear();
    for (const s of held) s.destroy();
    held.clear();
    log("scénario", name);
  };

  const broadcast = (event) => {
    S.seq += 1;
    const frame = textFrame(JSON.stringify({ type: "event", seq: S.seq, event }));
    for (const c of wsClients) c.write(frame);
  };

  const sendJson = (res, status, body, headers = {}) => {
    const payload = body === undefined ? "" : JSON.stringify(body);
    res.writeHead(status, { ...SECURITY, "Content-Type": "application/json", ...headers });
    res.end(status === 204 ? undefined : payload);
  };
  const apiError = (res, status, code, detail, extra = {}) => sendJson(res, status, { error: { code, ...(detail ? { detail } : {}), ...extra } });

  const snapshot = () => ({
    type: "snapshot", seq: S.seq, server_time: Date.now() / 1000, devices: S.devices, plan: S.plan, rules: { version: 1, rules: S.rules.rules },
    rule_runs: S.rules.runs, pairing_busy: false, cameras: S.cameras, mode: S.mode,
  });

  // ---- l'API ----
  const dev = (id) => S.devices.find((d) => d.device.node_id === id);
  const setReading = (d, metric, value) => {
    const at = Date.now() / 1000;
    const existing = d.latest.find((r) => r.metric === metric);
    if (existing) { existing.value = value; existing.at = at; } else d.latest.push({ metric, value, at });
    broadcast({ type: "reading", node_id: d.device.node_id, metric, value, at });
  };
  const setMotion = (d, motion) => { d.cover_motion = motion; broadcast({ type: "cover_motion", node_id: d.device.node_id, motion }); };

  function api(req, res, url, body) {
    const { pathname, searchParams } = url;
    const method = req.method;
    const bearer = /^Bearer (.+)$/.exec(req.headers.authorization ?? "")?.[1] ?? null;
    let m;

    if (method === "POST" && pathname === "/api/login") {
      if (S.scenario === "erreur-connexion") return apiError(res, 401, "invalid_credentials", "Identifiant ou mot de passe incorrect.");
      if (S.scenario === "trop-d-essais") return apiError(res, 429, "too_many_attempts", "Trop d'essais.", { retry_after_s: 30 });
      if (!body?.username || !body?.password) return apiError(res, 400, "bad_request", "Identifiant et mot de passe requis.");
      if (body.protocol_version !== 4) return apiError(res, 400, "version_incompatible", "Version du protocole différente.");
      const token = `mock-${crypto.randomBytes(8).toString("hex")}`;
      S.tokens.add(token);
      return sendJson(res, 200, { token });
    }
    // Tout le reste exige un jeton (n'importe lequel, sauf en scénario « connexion »).
    const authorized = bearer !== null && (S.scenario !== "connexion" || S.tokens.has(bearer));
    if (!authorized) return apiError(res, 401, "unauthorized", "Jeton absent, invalide ou expiré.");

    if (method === "POST" && pathname === "/api/logout") { S.tokens.delete(bearer); return sendJson(res, 204); }
    if (method === "GET" && pathname === "/api/cameras") return sendJson(res, 200, { cameras: S.cameras });
    if (method === "GET" && (m = /^\/api\/cameras\/(\d+)\/snapshot$/.exec(pathname))) {
      const cam = S.cameras.find((c) => c.id === m[1]);
      if (!cam) return apiError(res, 404, "not_found", "Caméra inconnue.");
      if (cam.status.state !== "online") return apiError(res, 502, "device_unreachable", "La caméra ne répond pas.");
      res.writeHead(200, { ...SECURITY, "Content-Type": "image/png" });
      return res.end(placeholderPng(Number(BigInt(cam.id) - CAM_BASE)));
    }
    // ---- reconnaissance des visages (en mémoire) ----
    if (pathname.startsWith("/api/faces") || pathname.startsWith("/api/me/faces") || /^\/api\/events\/[0-9a-z-]+\/faces\//.test(pathname)) {
      const F = S.faces;
      if (!F) return apiError(res, 404, "not_found");
      const contactPeople = () => F.contacts.map((c) => ({ person: c.person, display_name: c.display_name, count: F.people[c.person].length, thumbs: F.people[c.person].slice(0, 12), contact: true }));
      const people = () => [...F.accounts.filter((a) => a.consent).map((a) => ({ person: a.person, display_name: a.display_name, count: F.people[a.person].length, thumbs: F.people[a.person].slice(0, 12) })), ...contactPeople()];
      const canBeNamed = (id) => F.accounts.find((a) => a.person === id)?.consent || F.contacts.some((c) => c.person === id);
      const outsideOf = (id) => F.contacts.some((c) => c.person === id && !c.counts_as_house);
      const changed = () => broadcast({ type: "faces_changed" });
      const done = () => { changed(); return sendJson(res, 202, { accepted: true }); };
      const move = (sig, to) => {
        for (const k of Object.keys(F.people)) F.people[k] = F.people[k].filter((x) => x !== sig);
        for (const g of F.groups) g.sigs = g.sigs.filter((x) => x !== sig);
        F.groups = F.groups.filter((g) => g.sigs.length);
        if (to) F.people[to].push(sig);
        else F.groups.push({ id: sig, sigs: [sig], ignored: false, cameras: [camId(1)], last_seen: Math.floor(Date.now() / 1000) });
      };
      if (method === "GET" && pathname === "/api/faces/status") {
        return sendJson(res, 200, { enabled: F.on, available: F.on, engine: F.on ? "YuNet + SFace, CoreML" : "éteinte", threshold_day: 0.4, threshold_night: 0.55, unknown_groups: F.groups.length, my_consent: F.accounts[0].consent, my_signatures: F.people.u1.length, me: "u1" });
      }
      if (pathname === "/api/faces/settings") return apiError(res, 403, "forbidden", "La reconnaissance des visages se règle dans Ostal Server, sur le Mac");
      if (method === "GET" && pathname === "/api/faces/groups") {
        return sendJson(res, 200, {
          groups: F.groups.map((g) => ({ id: g.id, count: g.sigs.length, ignored: g.ignored, first_seen: g.last_seen - 3600, last_seen: g.last_seen, thumbs: g.sigs.slice(0, 6), cameras: g.cameras })),
          people: people(),
          consenting: people(),
          without_consent: F.accounts.filter((a) => !a.consent).map((a) => ({ person: a.person, display_name: a.display_name, count: 0, thumbs: [] })),
          contacts: F.contacts.map((c) => ({ ...c, count: F.people[c.person].length, thumbs: F.people[c.person].slice(0, 12) })),
          disabled: F.disabled.map((d) => ({ person: d.person, display_name: d.display_name, count: d.sigs.length, thumbs: d.sigs.slice(0, 12) })),
        });
      }
      if (method === "GET" && (m = /^\/api\/faces\/thumb\/([0-9a-f]{16})$/.exec(pathname))) {
        res.writeHead(200, { ...SECURITY, "Content-Type": "image/png" });
        return res.end(placeholderPng(parseInt(m[1].slice(-4), 16)));
      }
      if (method === "POST" && (m = /^\/api\/faces\/groups\/([0-9a-f]{16})\/(assign|merge|ignore)$/.exec(pathname))) {
        const g = F.groups.find((x) => x.id === m[1]);
        if (!g) return apiError(res, 404, "not_found", "introuvable");
        if (m[2] === "ignore") { g.ignored = body?.ignored !== false; return done(); }
        if (m[2] === "merge") {
          const other = F.groups.find((x) => x.id === body?.b);
          if (!other || other === g) return apiError(res, 404, "not_found", "introuvable");
          g.sigs.push(...other.sigs);
          F.groups = F.groups.filter((x) => x !== other);
          return done();
        }
        const account = F.accounts.find((a) => a.person === body?.person) ?? F.contacts.find((c) => c.person === body?.person);
        if (!account) return apiError(res, 404, "not_found", "compte inconnu");
        if (account.consent === false) return apiError(res, 400, "bad_request", "ce compte n'a pas accepté d'être reconnu");
        F.people[account.person].push(...g.sigs);
        F.groups = F.groups.filter((x) => x !== g);
        return done();
      }
      if (method === "POST" && (m = /^\/api\/faces\/([0-9a-f]{16})\/assign$/.exec(pathname))) {
        const to = body?.person ?? null;
        if (to && !canBeNamed(to)) return apiError(res, 400, "bad_request", "ce compte n'a pas accepté d'être reconnu");
        move(m[1], to);
        return done();
      }
      if (method === "POST" && (m = /^\/api\/events\/([0-9a-z-]+)\/faces\/(\d+)\/assign$/.exec(pathname))) {
        const event = S.events.find((e) => e.id === m[1]);
        const slot = Number(m[2]);
        if (!event?.faces?.[slot]) return apiError(res, 404, "not_found", "introuvable");
        const to = body?.person ?? null;
        if (to && !canBeNamed(to)) return apiError(res, 400, "bad_request", "ce compte n'a pas accepté d'être reconnu");
        event.faces[slot] = { score: event.faces[slot].score, person: to, ...(to && outsideOf(to) ? { outside: true } : {}) };
        broadcast({ type: "detection", event });
        return done();
      }
      if (method === "DELETE" && (m = /^\/api\/faces\/accounts\/([\w-]+)$/.exec(pathname))) {
        if (!F.disabled.some((d) => d.person === m[1])) return apiError(res, 400, "bad_request", "ce compte est actif : la personne efface son visage elle-même");
        F.disabled = F.disabled.filter((d) => d.person !== m[1]);
        return done();
      }
      if (method === "POST" && pathname === "/api/faces/contacts") {
        if (body?.agreed !== true) return apiError(res, 400, "bad_request", "l'accord de la personne est requis");
        const name = String(body?.display_name ?? "").trim();
        if (!name || name.length > 40) return apiError(res, 400, "bad_request", "nom invalide (1 à 40 caractères)");
        const id = `c-${(0xc2 + F.contacts.length).toString(16).padStart(16, "0")}`;
        const contact = { person: id, display_name: name, agreed_by: "Hamdi", agreed_at: Math.floor(Date.now() / 1000), child: body?.child === true, counts_as_house: body?.counts_as_house !== false };
        F.contacts.push(contact);
        F.people[id] = [];
        changed();
        return sendJson(res, 201, { ...contact, count: 0, thumbs: [] });
      }
      if ((m = /^\/api\/faces\/contacts\/(c-[0-9a-f]{16})$/.exec(pathname))) {
        const contact = F.contacts.find((c) => c.person === m[1]);
        if (!contact) return apiError(res, 404, "not_found", "introuvable");
        if (method === "PUT") {
          if (typeof body?.display_name === "string") contact.display_name = body.display_name.trim() || contact.display_name;
          if (typeof body?.counts_as_house === "boolean") contact.counts_as_house = body.counts_as_house;
          changed();
          return sendJson(res, 200, { ...contact, count: F.people[contact.person].length, thumbs: F.people[contact.person].slice(0, 12) });
        }
        if (method === "DELETE") {
          F.contacts = F.contacts.filter((c) => c !== contact);
          delete F.people[contact.person];
          for (const e of S.events) if (e.faces) e.faces = e.faces.filter((f) => f.person !== contact.person);
          return done();
        }
      }
      if (method === "POST" && pathname === "/api/me/faces/consent") {
        F.accounts[0].consent = body?.consent === true;
        if (!F.accounts[0].consent) { F.people.u1 = []; for (const e of S.events) if (e.faces) e.faces = e.faces.filter((f) => f.person !== "u1"); }
        return done();
      }
      if (method === "DELETE" && pathname === "/api/me/faces") {
        F.people.u1 = [];
        for (const e of S.events) if (e.faces) e.faces = e.faces.filter((f) => f.person !== "u1");
        return done();
      }
      return apiError(res, 404, "not_found");
    }
    if (method === "GET" && pathname === "/api/events") {
      const limit = Number(searchParams.get("limit") ?? 100);
      return sendJson(res, 200, {
        events: S.events.slice(0, limit),
        detection: { available: true, engine: "démo", watched: S.cameras.filter((c) => c.status.state === "online").map((c) => c.id), paused: false, paused_cameras: [], pause_reason: null },
      });
    }
    if ((m = /^\/api\/events\/([0-9a-z-]+)(\/snapshot|\/clip)?$/.exec(pathname))) {
      const event = S.events.find((e) => e.id === m[1]);
      if (!event) return apiError(res, 404, "not_found", "Événement inconnu.");
      if (m[2] === "/snapshot" && method === "GET") {
        res.writeHead(200, { ...SECURITY, "Content-Type": "image/png" });
        return res.end(eventPng());
      }
      if (m[2] === "/clip") return apiError(res, 404, "not_found", "Pas de clip dans le serveur de test.");
      if (method === "GET") return sendJson(res, 200, event);
      if (method === "DELETE") { S.events = S.events.filter((e) => e.id !== event.id); return sendJson(res, 204); }
    }
    if (method === "GET" && pathname === "/api/presence/people") return sendJson(res, 200, { people: S.presence, auto_mode: false, box_link: "ok", updated_at: Date.now() / 1000 });
    if (method === "GET" && pathname === "/api/wifi/phones") return sendJson(res, 200, S.phones);
    if (method === "POST" && pathname === "/api/wifi/refresh") return sendJson(res, 200, S.phones);
    if (method === "PUT" && pathname === "/api/wifi/phone") {
      if (!S.phones.free.includes(body?.phone) && S.phones.mine !== body?.phone) return apiError(res, 404, "not_found", "Ce téléphone n'est plus vu sur le Wi-Fi.");
      S.phones = { ...S.phones, mine: body.phone, free: S.phones.free.filter((n) => n !== body.phone) };
      return sendJson(res, 200, S.phones);
    }
    if (method === "GET" && pathname === "/api/weather") return sendJson(res, 200, S.weather);
    if (method === "GET" && pathname === "/api/energy") return sendJson(res, 200, S.energy);
    if (method === "GET" && pathname === "/api/mode/history") {
      const since = searchParams.get("since");
      if (since !== null && !/^\d{4}-\d{2}-\d{2}$/.test(since)) return apiError(res, 400, "bad_request", "since : une date AAAA-MM-JJ");
      return sendJson(res, 200, modeHistory(S.scenario, Date.now(), since));
    }
    if (method === "GET" && pathname === "/api/extensions") {
      return sendJson(res, 200, {
        extensions: [
          { id: "weather", name: "Météo extérieure", description: "La température dehors, relevée sur Open-Meteo.", disclosure: "Ostal appelle open-meteo.com avec le lieu choisi.", enabled: true, status: { place: S.weather.place, reading: S.weather.reading, failing: false } },
          { id: "somfy", name: "Volets Somfy", description: "Les volets RTS, par le cloud de Somfy.", disclosure: "Ostal appelle le cloud de Somfy avec le compte TaHoma.", enabled: false, status: { state: "off", devices: 0 } },
          { id: "bbox", name: "Bbox", description: "La présence par le Wi-Fi de la box.", disclosure: "Ostal interroge la box sur le réseau de la maison.", enabled: false, status: { state: "off", devices: 0 } },
          { id: "gazpar", name: "Gaz (GRDF)", description: "La consommation de gaz jour par jour (kWh et m³), relevée par le compteur Gazpar.", disclosure: "Ostal se connecte à l'espace client GRDF (monespace.grdf.fr) avec l'identifiant et le mot de passe, une fois par jour.", enabled: S.energy.gas.enabled, status: { state: S.energy.gas.state, yesterday: S.energy.gas.yesterday, latest: S.energy.gas.latest, days: S.energy.gas.daily.length, last_ok: S.energy.gas.last_ok, backfilling: false } },
          { id: "linky", name: "Électricité (Linky)", description: "La consommation d'électricité de la veille, relevée chez Enedis.", disclosure: "Ostal interroge Conso API (conso.boris.sh) avec le jeton et le numéro de compteur, une fois par jour.", enabled: S.energy.electricity.enabled, status: { state: S.energy.electricity.state, yesterday: S.energy.electricity.yesterday, days: S.energy.electricity.daily.length, last_ok: S.energy.electricity.last_ok, backfilling: false, curve_unavailable: false } },
        ],
      });
    }
    // Notifications : l'état du serveur, et les abonnements (un abonnement par appareil, créé par POST, comme le vrai serveur).
    const pushView = () => ({ enabled: S.pushEnabled, public_key: PUSH_KEY, subscriptions: S.pushSubs.map(({ endpoint, ...vue }) => vue) });
    if (method === "GET" && pathname === "/api/push") return sendJson(res, 200, pushView());
    if (method === "PUT" && pathname === "/api/push") { S.pushEnabled = Boolean(body?.enabled); return sendJson(res, 200, pushView()); }
    if (method === "POST" && pathname === "/api/push/subscriptions") {
      let sub = S.pushSubs.find((p) => p.endpoint === body?.endpoint);
      if (!sub) {
        sub = { id: `mock-abonnement-${S.pushSubs.length + 1}`, endpoint: body?.endpoint, label: String(body?.label ?? "iPhone"), service: "Apple", created_at: Math.floor(Date.now() / 1000) - 86400 * 3, last_error: null,
          categories: { detections: true, battery: true, unreachable: true, agent_requests: false, rules: true } };
        S.pushSubs.push(sub);
      }
      const { endpoint, ...vue } = sub;
      return sendJson(res, 200, vue);
    }
    if ((m = /^\/api\/push\/subscriptions\/([\w-]+)(\/test)?$/.exec(pathname))) {
      const sub = S.pushSubs.find((p) => p.id === m[1]);
      if (!sub) return apiError(res, 404, "not_found");
      if (m[2] && method === "POST") return sendJson(res, 204);
      if (method === "PUT") { sub.categories = { ...sub.categories, ...(body?.categories ?? {}) }; const { endpoint, ...vue } = sub; return sendJson(res, 200, vue); }
      if (method === "DELETE") { S.pushSubs = S.pushSubs.filter((p) => p.id !== sub.id); return sendJson(res, 204); }
    }
    if (method === "GET" && pathname === "/api/me") return sendJson(res, 200, { name: "Hamdi", admin: S.scenario !== "membre" });
    if (method === "GET" && pathname === "/api/me/installations") return sendJson(res, 200, { connections: S.connections });
    if (method === "DELETE" && (m = /^\/api\/me\/installations\/([\w-]+)$/.exec(pathname))) {
      if (!S.connections.some((c) => c.id === m[1])) return apiError(res, 404, "not_found");
      S.connections = S.connections.filter((c) => c.id !== m[1]);
      return sendJson(res, 204);
    }
    if (method === "GET" && pathname === "/api/version") return sendJson(res, 200, { protocol_version: 4, server_version: "2.1.0-rc.10", server_time: Date.now() / 1000 });
    if (method === "GET" && pathname === "/api/tokens") return sendJson(res, 200, { mode: { exists: false }, read: { exists: false }, items: [], label: "iPhone", public_origin: null });
    if (method === "GET" && pathname === "/api/agent-requests") return sendJson(res, 200, { requests: S.requests });
    if (method === "POST" && (m = /^\/api\/agent-requests\/([0-9a-f]{32})\/(approve|refuse)$/.exec(pathname))) {
      if (!S.requests.some((r) => r.id === m[1])) return apiError(res, 404, "not_found", "Demande inconnue.");
      S.requests = S.requests.filter((r) => r.id !== m[1]);
      return sendJson(res, 204);
    }
    if (method === "PUT" && pathname === "/api/mode") {
      if (!["present", "absent", "nuit", "vacances"].includes(body?.mode)) return apiError(res, 400, "bad_request", "Mode inconnu.");
      const changed = body.mode !== S.mode;
      S.mode = body.mode;
      if (changed) broadcast({ type: "mode_changed", mode: S.mode, source: body.source ?? { kind: "web" } });
      return sendJson(res, 200, { mode: S.mode });
    }
    if (method === "POST" && (m = /^\/api\/devices\/(\d+)\/(on-off|cover)$/.exec(pathname))) {
      if (S.scenario === "commande-erreur") return apiError(res, 500, "internal", "Erreur interne (scénario commande-erreur).");
      const d = dev(m[1]);
      if (!d) return apiError(res, 404, "not_found", "Appareil inconnu.");
      if (d.status.state !== "online") return apiError(res, 502, "device_unreachable", "L'appareil ne répond pas.");
      if (S.scenario === "commande-figee") { held.add(req.socket); return; }
      const command = body?.command;
      // Comme le vrai serveur : « 202 » avec un numéro, puis la fin de l'ordre par l'événement `command_result`.
      S.command = (S.command ?? 0) + 1;
      const accepted = { accepted: true, command: String(S.command) };
      const refused = S.scenario === "commande-refusee";
      const refusedLate = refused || S.scenario === "commande-sans-reponse";
      const why = refused ? { detail: "l'appareil a refusé l'ordre" } : { unknown: true, detail: "ne répond pas" };
      const result = { type: "command_result", command: accepted.command, node_id: m[1], ok: !refusedLate, ...(refusedLate ? why : {}) };
      later(refusedLate ? 1000 : 50, () => broadcast(result));
      if (refusedLate) return sendJson(res, 202, accepted);
      if (m[2] === "on-off") {
        const current = (d.latest.find((r) => r.metric === "on_off")?.value ?? 0) > 0.5;
        const on = command === "On" ? true : command === "Off" ? false : !current;
        setReading(d, "on_off", on ? 1 : 0);
        if (d.device.caps.power) setReading(d, "power", on ? (d.device.node_id === "4" ? 86 : 9) : 0);
        return sendJson(res, 202, accepted);
      }
      if (command === "Stop") { setMotion(d, "stopped"); return sendJson(res, 202, accepted); }
      const opening = command === "Open";
      setMotion(d, opening ? "opening" : "closing");
      later(700, () => { setReading(d, "position", opening ? 100 : 0); setMotion(d, "stopped"); });
      return sendJson(res, 202, accepted);
    }
    if (method === "POST" && (m = /^\/api\/devices\/(\d+)\/retry$/.exec(pathname))) {
      // « Vérifier maintenant » : le serveur accepte et essaie. Comme le vrai, il n'annonce pas l'essai (« connecting ») d'un
      // appareil déjà muet (hub/mod.rs, `aggregate`) : seul le résultat arrive. L'appareil ne revient pas, sauf le volet 8
      // du scénario « revient » ; « verification-lente » : l'essai dure, aucun résultat n'arrive.
      const d = dev(m[1]);
      if (!d) return apiError(res, 404, "not_found", "Appareil inconnu.");
      const before = d.status;
      const tell = (status) => { d.status = status; broadcast({ type: "status", node_id: m[1], status }); };
      if (before.state !== "unreachable") later(300, () => tell({ state: "connecting" }));
      if (S.scenario !== "verification-lente") later(1500, () => tell(S.scenario === "revient" ? { state: "online" } : before));
      return sendJson(res, 202);
    }
    if (method === "GET" && (m = /^\/api\/devices\/(\d+)\/history$/.exec(pathname))) {
      if (!dev(m[1])) return apiError(res, 404, "not_found", "Appareil inconnu.");
      if (S.scenario === "historique-vide") return sendJson(res, 200, { points: [] });
      const until = Number(searchParams.get("until")) || Math.floor(Date.now() / 1000);
      const since = Number(searchParams.get("since")) || until - 86400;
      const wanted = (searchParams.get("metrics") ?? "temperature").split(",");
      return sendJson(res, 200, { points: wanted.includes("temperature") ? historyPoints(m[1], since, until) : [] });
    }
    log("404 (route non simulée)", method, pathname);
    return apiError(res, 404, "not_found");
  }

  // ---- les fichiers de l'app, sous /app/ ----
  function serveStatic(res, name) {
    if (name === "") name = "index.html";
    if (!/^[\w.-]+$/.test(name) || name === "sw.js") { log("404", name); return apiError(res, 404, "not_found"); }
    // Toujours relu : l'app change pendant qu'on la mesure.
    const file = OUTSIDE[name] ?? path.join(web, name);
    let data;
    try { data = fs.readFileSync(file); } catch { log("404", name); return apiError(res, 404, "not_found"); }
    res.writeHead(200, { ...SECURITY, "Content-Type": TYPES[path.extname(name)] ?? "application/octet-stream" });
    res.end(data);
  }

  const server = http.createServer((req, res) => {
    let url;
    try { url = new URL(req.url, "http://127.0.0.1"); } catch { res.writeHead(400); return res.end(); }
    const forced = url.searchParams.get("scenario");
    if (forced) {
      if (!(forced in SCENARIOS)) return sendJson(res, 400, { error: { code: "bad_request", detail: `Scénario inconnu : ${forced}` } });
      if (forced !== S.scenario) setScenario(forced);
    }
    const { pathname } = url;
    if (pathname === "/" || pathname === "/app") { res.writeHead(302, { Location: `/app/${url.search}` }); return res.end(); }
    if (pathname === "/__mock/scenarios") return sendJson(res, 200, { scenario: S.scenario, scenarios: SCENARIOS });
    if (pathname === "/__mock/etat") return sendJson(res, 200, { scenario: S.scenario, seq: S.seq, devices: S.devices.length, mode: S.mode, clients: wsClients.size });
    // Une règle coupée depuis l'app de bureau : `rules_changed` arrive à toutes les apps ouvertes.
    const cut = /^\/__mock\/regle\/(\d+)\/couper$/.exec(pathname);
    if (cut && req.method === "POST") {
      S.rules.rules = S.rules.rules.map((r) => (r.id === cut[1] ? { ...r, enabled: false } : r));
      broadcast({ type: "rules_changed", rules: { version: 1, rules: S.rules.rules } });
      return sendJson(res, 204);
    }
    if ((req.method === "GET") && (pathname.startsWith("/__mock/scenario/"))) {
      const name = decodeURIComponent(pathname.slice("/__mock/scenario/".length));
      if (!(name in SCENARIOS)) return sendJson(res, 404, { error: { code: "not_found", detail: `Scénario inconnu : ${name}` } });
      setScenario(name);
      return sendJson(res, 200, { scenario: name });
    }
    if (pathname.startsWith("/app/")) return serveStatic(res, pathname.slice(5));
    if (pathname.startsWith("/api/")) {
      if (S.scenario === "hors-ligne") { req.socket.destroy(); return; }
      if (S.scenario === "froid") { held.add(req.socket); return; }
      const chunks = [];
      let size = 0;
      req.on("data", (c) => { size += c.length; if (size <= 1_000_000) chunks.push(c); });
      req.on("end", () => {
        let body;
        if (chunks.length) { try { body = JSON.parse(Buffer.concat(chunks).toString("utf8")); } catch { return apiError(res, 400, "bad_request", "JSON illisible."); } }
        try { api(req, res, url, body); } catch (error) { console.error("[mock] erreur", error); apiError(res, 500, "internal"); }
      });
      return;
    }
    log("404", req.method, pathname);
    apiError(res, 404, "not_found");
  });

  server.on("connection", (socket) => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });

  server.on("upgrade", (req, socket) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (S.scenario === "hors-ligne") { socket.destroy(); return; }
    if (S.scenario === "froid") { held.add(socket); return; }
    const offered = String(req.headers["sec-websocket-protocol"] ?? "").split(",").map((p) => p.trim());
    const bearer = offered.find((p) => p.startsWith("bearer."))?.slice(7) ?? null;
    const key = req.headers["sec-websocket-key"];
    const refuse = (status, text) => { socket.end(`HTTP/1.1 ${status} ${text}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`); };
    if (!key || !offered.includes("ostal.v1")) return refuse(400, "Bad Request");
    if (bearer === null || (S.scenario === "connexion" && !S.tokens.has(bearer))) return refuse(401, "Unauthorized");
    const isEvents = url.pathname === "/api/ws";
    const stream = /^\/api\/cameras\/(\d+)\/stream$/.exec(url.pathname);
    if (!isEvents && !stream) { log("404 WebSocket", url.pathname); return refuse(404, "Not Found"); }
    socket.write([
      "HTTP/1.1 101 Switching Protocols", "Upgrade: websocket", "Connection: Upgrade",
      `Sec-WebSocket-Accept: ${crypto.createHash("sha1").update(key + GUID).digest("base64")}`,
      "Sec-WebSocket-Protocol: ostal.v1", "", "",
    ].join("\r\n"));
    socket.setNoDelay(true);
    readFrames(socket, (opcode, payload) => {
      if (opcode === 8) { socket.end(controlFrame(8)); } else if (opcode === 9) socket.write(controlFrame(10, payload));
    });
    socket.on("error", () => {});
    socket.on("close", () => { wsClients.delete(socket); streams.delete(socket); });
    if (isEvents) {
      wsClients.add(socket);
      socket.write(textFrame(JSON.stringify({ type: "hello", protocol_version: 4, server_version: "2.1.0-rc.10" })));
      socket.write(textFrame(JSON.stringify(snapshot())));
      if (url.searchParams.get("alive") === "1") {
        const beat = () => { if (!socket.destroyed) { socket.write(textFrame('{"type":"alive"}')); later(20_000, beat); } };
        beat();
      }
    } else {
      // Un flux de caméra : aucune image, seulement l'état annoncé.
      const cam = S.cameras.find((c) => c.id === stream[1]);
      if (!cam || cam.status.state !== "online" || S.scenario === "camera-connexion") return; // reste ouvert, muet
      streams.add(socket); // coupé avec les autres au changement de scénario
      socket.write(textFrame(JSON.stringify(S.scenario === "camera-codec" ? { state: "unsupported", codec: "h265" } : { state: "live" })));
    }
  });

  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(Number(port), "127.0.0.1", () => {
      const actual = server.address().port;
      resolve({
        port: actual,
        url: `http://127.0.0.1:${actual}/app/`,
        setScenario,
        get scenario() { return S.scenario; },
        close() {
          closed = true;
          for (const t of timers) clearTimeout(t);
          for (const s of sockets) s.destroy();
          return new Promise((done) => server.close(() => done()));
        },
      });
    });
  });
}

// ---------------------------------------------------------------------------
// En ligne de commande
// ---------------------------------------------------------------------------
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const scenario = args.find((a) => a.startsWith("--scenario="))?.slice(11) ?? "normal";
  const port = args.find((a) => /^\d+$/.test(a)) ?? 0;
  const web = args.find((a) => a.startsWith("--web="))?.slice(6);
  try {
    const server = await start({ port, scenario, quiet: false, ...(web ? { web: path.resolve(web) } : {}) });
    console.log(`Serveur de test d'Ostal : ${server.url}  (scénario « ${scenario} », 127.0.0.1 seulement, Ctrl-C pour arrêter)`);
    console.log(`Changer de scénario : ${server.url.replace("/app/", "")}/__mock/scenario/<nom>  ou  ?scenario=<nom>\n  ${Object.keys(SCENARIOS).join(", ")}`);
    const stop = () => server.close().then(() => process.exit(0));
    process.on("SIGINT", stop);
    process.on("SIGTERM", stop);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
