// Service worker minimal : garde la coquille (HTML, CSS, JS, icônes) pour que l'app s'ouvre
// instantanément, même sans réseau. Il ne touche jamais à l'API : /api/ passe toujours par le réseau
// (jeton, état, flux), rien de la maison n'est mis en cache.
const CACHE = "ostal-shell-v35";
const SHELL = [
  "./", "index.html", "app.css", "tokens.css", "logotype-clair.svg", "logotype-sombre.svg", "app.js", "api.js", "tiles.js", "icons.js",
  "charts.js", "temps.js", "cameras.js", "events.js", "plan.js", "mode.js", "push.js", "widgets.js", "connections.js", "presence.js", "extensions.js", "energie.js", "agents.js", "affichage.js", "faces.js", "rules.js", "manifest.webmanifest", "icon-192.png", "icon-512.png", "apple-touch-icon.png", "favicon.png",
];

/** L'empreinte de l'app, posée par le serveur à la place de « source » (net/webapp.rs) : un fichier changé, et le
 *  navigateur installe un nouveau service worker, avec sa propre copie. */
const BUILD = "source";
const COPY = `${CACHE}-${BUILD}`;

// Une copie est complète ou n'existe pas, et ne change jamais : une nouvelle version a la sienne, à côté. Le service
// worker qui l'a faite n'en lit pas d'autre. Une page ne mélange donc jamais deux versions.
self.addEventListener("install", (event) => { event.waitUntil(makeCopy()); });

/** Un réseau qui se fige pendant la copie ne bloque pas les suivantes. */
const COPY_LIMIT_MS = 60_000;

async function makeCopy() {
  const cache = await caches.open(COPY);
  const limit = new AbortController();
  const timer = setTimeout(() => limit.abort(), COPY_LIMIT_MS);
  const options = { cache: "reload", signal: limit.signal };
  try {
    await cache.addAll(SHELL.map((path) => new Request(path, options))); // tout, ou une erreur
    // Le serveur a pu changer de version pendant la lecture : la copie serait un mélange.
    const now = await (await fetch("sw.js", options)).text();
    if (!now.includes(`"${BUILD}"`)) throw new Error("version changée pendant la copie");
  } catch (error) {
    await caches.delete(COPY);
    throw error; // le navigateur réessaiera à la prochaine ouverture ; l'ancienne version sert toujours
  } finally {
    clearTimeout(timer);
  }
}

// Pas de prise de contrôle pendant qu'une page se charge avec l'ancienne version : la page le demande une fois chargée
// (app.js), et seulement s'il n'y en a pas d'autre. Sinon, c'est pour la prochaine ouverture.
self.addEventListener("message", (event) => {
  if (event.data?.type !== "take-over") return;
  event.waitUntil(self.clients.matchAll({ type: "window", includeUncontrolled: true })
    .then((pages) => (pages.length <= 1 ? self.skipWaiting() : null)));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== COPY).map((k) => caches.delete(k))))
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
  event.respondWith(respond(event.request));
});

/** La page et ses fichiers : toujours la copie, sans attendre le réseau (qui peut être figé). Le réseau ne sert que si
 *  le navigateur a jeté la copie, et alors pour tout. */
async function respond(request) {
  const cache = await caches.open(COPY);
  const hit = (await cache.match(request)) || (request.mode === "navigate" ? await cache.match("index.html") : undefined);
  return hit || fetch(request);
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
