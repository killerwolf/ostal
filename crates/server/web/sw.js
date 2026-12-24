// Service worker minimal : garde la coquille (HTML, CSS, JS, icônes) pour que l'app s'ouvre
// instantanément, même sans réseau. Il ne touche jamais à l'API : /api/ passe toujours par le réseau
// (jeton, état, flux), rien de la maison n'est mis en cache.
const CACHE = "ostal-shell-v35";
const SHELL = [
  "./", "index.html", "app.css", "tokens.css", "logotype-clair.svg", "logotype-sombre.svg", "app.js", "api.js", "tiles.js", "icons.js",
  "charts.js", "temps.js", "cameras.js", "events.js", "plan.js", "mode.js", "push.js", "widgets.js", "connections.js", "presence.js", "extensions.js", "energie.js", "agents.js", "affichage.js", "faces.js", "manifest.webmanifest", "icon-192.png", "icon-512.png", "apple-touch-icon.png", "favicon.png",
];

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || url.origin !== self.location.origin) return;
  if (!url.pathname.startsWith("/app/")) return; // l'API n'est jamais interceptée
  // Les raccourcis préparés pour l'iPhone (ils portent un jeton) ne sont jamais gardés, et un
  // téléchargement ne passe pas par le service worker.
  if (url.pathname.startsWith("/app/raccourcis/")) return;
  event.respondWith(respond(event));
});

// Réseau d'abord (une nouvelle version du serveur se voit tout de suite), copie locale en secours : quand le réseau
// échoue, ou quand il ne dit rien (réseau figé). Un fichier attend plus longtemps que la page : une page venue du
// réseau ne doit pas recevoir trop vite des fichiers d'une version plus ancienne.
const PAGE_WAIT_MS = 2000;
const FILE_WAIT_MS = 10_000;
/** Les pages ouvertes depuis la copie : leurs fichiers en viennent aussi, sans attendre, donc de la même version. */
const fromCopy = new Set();
/** Un navigateur qui ne dit pas quelle page s'ouvre : pendant 30 s, les fichiers viennent d'abord de la copie. */
const COPY_WINDOW_MS = 30_000;
let copyFirstUntil = 0;

const silence = (ms) => new Promise((resolve) => { setTimeout(() => resolve(null), ms); });

async function respond(event) {
  const { request } = event;
  const page = request.mode === "navigate";
  const copy = async () => (await caches.match(request)) || (page ? caches.match("index.html") : undefined);
  if (!page && (fromCopy.has(event.clientId) || Date.now() < copyFirstUntil)) {
    const hit = await copy();
    if (hit) return hit;
  }
  const network = fetch(request);
  const first = await Promise.race([network.catch(() => null), silence(page ? PAGE_WAIT_MS : FILE_WAIT_MS)]);
  if (first) {
    if (first.ok) {
      const kept = first.clone();
      event.waitUntil(caches.open(CACHE).then((c) => c.put(request, kept)).catch(() => {}));
    }
    return first;
  }
  const hit = await copy();
  if (!hit) return network.catch(() => Response.error());
  if (page) {
    if (event.resultingClientId) fromCopy.add(event.resultingClientId);
    else copyFirstUntil = Date.now() + COPY_WINDOW_MS;
    // Dès que le réseau répond, la copie est refaite pour la prochaine ouverture : jamais une vieille version pour toujours.
    event.waitUntil(network.then((response) => (response.ok ? refreshCopy() : null)).catch(() => {}));
  }
  return hit;
}

/** Refait toute la copie, ou rien : jamais une page d'une version avec les fichiers d'une autre. */
async function refreshCopy() {
  const files = await Promise.all(SHELL.map(async (path) => [path, await fetch(path, { cache: "no-cache" })]));
  if (files.some(([, response]) => !response.ok)) return;
  const cache = await caches.open(CACHE);
  await Promise.all(files.map(([path, response]) => cache.put(path, response)));
}

// ---------------------------------------------------------------------------
// Notifications web push (ticket n° 17). Le message arrive chiffré de bout en bout (RFC 8291) ;
// le navigateur le déchiffre avant de le donner ici : { title, body, url, tag }.
// ---------------------------------------------------------------------------

/** Même règle que `clickTarget` (push.js) : même origine, sous /app/, sinon l'accueil. */
function clickTarget(url) {
  try {
    const target = new URL(url || "/app/", self.location.origin);
    if (target.origin === self.location.origin && target.pathname.startsWith("/app/")) return target.href;
  } catch { /* adresse illisible */ }
  return new URL("/app/", self.location.origin).href;
}

self.addEventListener("push", (event) => {
  let data = {};
  try { data = (event.data ? event.data.json() : {}) || {}; } catch { data = {}; }
  // Toujours une notification visible : Safari retire l'abonnement après des messages muets.
  const title = typeof data.title === "string" && data.title ? data.title : "Ostal";
  const options = {
    body: typeof data.body === "string" ? data.body : "",
    icon: "icon-192.png",
    badge: "icon-192.png",
    lang: "fr",
    data: { url: clickTarget(data.url) },
  };
  if (typeof data.tag === "string" && data.tag) options.tag = data.tag;
  event.waitUntil(self.registration.showNotification(title, options));
});

// Le service de push a renouvelé l'abonnement : on se réabonne avec la même clé du serveur. Le
// service worker n'a pas le jeton de session ; l'app renvoie le nouvel abonnement au serveur à son
// prochain démarrage (`syncOnStart`, push.js).
self.addEventListener("pushsubscriptionchange", (event) => {
  const key = event.oldSubscription && event.oldSubscription.options && event.oldSubscription.options.applicationServerKey;
  if (!key) return;
  event.waitUntil(
    self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key }).catch(() => {}),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const url = clickTarget(event.notification.data && event.notification.data.url);
  event.waitUntil((async () => {
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const open = windows.find((c) => new URL(c.url).pathname.startsWith("/app/"));
    if (open) {
      // L'app ouverte affiche la page demandée (fiche d'un événement) sans se recharger.
      open.postMessage({ type: "open", url });
      return open.focus();
    }
    return self.clients.openWindow(url);
  })());
});
