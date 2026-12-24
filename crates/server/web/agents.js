// « Demandes à valider » : ce qu'un agent d'IA (Claude Code, Cursor…) demande par le serveur MCP et
// qui attend l'accord d'une personne (docs/agents-ia.md). Que de la logique pure et des phrases
// françaises, sans DOM, pour l'essayer à la main : node --test crates/server/web/agents.test.mjs
//
// Le serveur ne rend que du texte qu'il a fabriqué lui-même (phrase de l'action, motifs, noms
// d'automatismes nettoyés) et le libellé de l'agent. Rien de tout cela n'est une consigne : l'app
// l'affiche en texte brut (`textContent`), jamais en HTML.

/** Une personne ne voit que ses propres demandes ; un serveur plus ancien n'a pas la route. */
export const isMissingRoute = (error) => error?.status === 404 || error?.status === 405;

/** Au plus ce qu'on montre : un texte venu du serveur ne déborde jamais de la carte. */
const TEXT_MAX = 300;
const UNKNOWN_AGENT = "Un agent d'IA";
const LIST_MAX = 8;

/** Un texte coupé finit par « … » : on sait qu'il en manque. */
const text = (value) => {
  const letters = typeof value === "string" ? [...value] : [];
  return letters.length > TEXT_MAX ? `${letters.slice(0, TEXT_MAX - 1).join("")}…` : letters.join("");
};
const strings = (value) => (Array.isArray(value) ? value.filter((x) => typeof x === "string") : []);
const others = (count) => `${count} autre${count > 1 ? "s" : ""}`;

/** Le temps qui reste, en toutes lettres : « 4 min 12 s », « 45 s », « expirée ». */
export function remainingText(expires, now = Date.now() / 1000) {
  const left = Math.ceil(Number(expires) - now);
  if (!Number.isFinite(left) || left <= 0) return "expirée";
  if (left < 60) return `${left} s`;
  const minutes = Math.floor(left / 60);
  const seconds = left % 60;
  return seconds ? `${minutes} min ${seconds} s` : `${minutes} min`;
}

/** Ce que dit la carte : « Expire dans 4 min 12 s ». */
export const expiryText = (expires, now) => {
  const left = remainingText(expires, now);
  return left === "expirée" ? "Expirée" : `Expire dans ${left}`;
};

/** Les cartes à montrer : seulement celles qui ont un identifiant et une échéance, pas encore
 *  expirées, les plus anciennes d'abord. Les champs sont ramenés à du texte court. */
export function requestCards(response, now = Date.now() / 1000) {
  const items = Array.isArray(response?.requests) ? response.requests : [];
  return items
    .filter((r) => r && typeof r.id === "string" && /^[0-9a-f]{32}$/.test(r.id) && Number.isFinite(Number(r.expires)) && Number(r.expires) > now)
    .map((r) => ({ r, details: strings(r.details), rules: strings(r.rules) }))
    .map(({ r, details, rules }) => ({
      id: r.id,
      agent: text(r.agent) || UNKNOWN_AGENT,
      text: text(r.text),
      details: [...details.slice(0, LIST_MAX).map(text), ...(details.length > LIST_MAX ? [`et ${others(details.length - LIST_MAX)}`] : [])],
      rules: rules.slice(0, LIST_MAX).map(text),
      rulesCount: rules.length, // le vrai nombre, même quand tous les noms ne sont pas montrés
      created: Number(r.created) || 0,
      expires: Number(r.expires),
    }))
    .sort((a, b) => a.created - b.created);
}

/** Le titre de la carte : « Claude Code demande ». */
export const titleOf = (card) => `${card.agent} demande`;

/** « de Claude Code », ou « d'un agent d'IA » quand il n'a pas de nom. */
export const ofAgent = (card) => (card.agent === UNKNOWN_AGENT ? "d'un agent d'IA" : `de ${card.agent}`);

/** « Elle ferait partir 2 automatismes : A, B. » (rien quand il n'y en a pas). `count` : leur vrai nombre. */
export function rulesText(rules, count = rules.length) {
  if (!rules.length) return "";
  const names = rules.map((n) => `« ${n} »`).join(", ") + (count > rules.length ? ` et ${others(count - rules.length)}` : "");
  return count === 1 ? `Elle ferait partir l'automatisme ${names}.` : `Elle ferait partir ${count} automatismes : ${names}.`;
}

/** Ce que dit l'app quand « Autoriser » ou « Refuser » échoue. */
export function decisionError(error) {
  if (error?.status === 404) return "Cette demande n'existe plus (expirée, déjà traitée ou agent révoqué).";
  if (error?.status === 400) return "Cette demande n'est plus à valider.";
  if (error?.status === 403) return "Ce compte n'a pas le droit d'autoriser cette demande.";
  if (error?.status === 0) return "La maison ne répond pas : réessayez dans un instant.";
  return "Impossible de répondre pour l'instant.";
}

/** Le temps pendant lequel les cartes ne répondent pas au toucher après un changement. */
export const GUARD_MS = 1000;

/**
 * La garde des cartes : toutes à la fois, car la suivante peut glisser sous le doigt. `place()` compare à la fois
 * d'avant et garde 1 s dès qu'une carte arrive ou part (`key`), ou change de place à l'écran sans que la personne ait
 * fait défiler. Rend le temps (ms) qui reste à garder. `hold()` : une décision vient d'être prise.
 *
 * `cards` : [[id, y]], la place dans la page ; `scrolls` : [[position, position la plus basse]] de chaque zone qui
 * défile autour d'elles. Un défilement ramené par une page devenue plus courte n'est pas un geste de la personne.
 */
export function createGuard(now = () => Date.now()) {
  let last = null;
  let until = 0;
  const hold = () => { until = now() + GUARD_MS; };
  const moved = (a, b) => {
    if (a.scrolls.length !== b.scrolls.length) return true;
    const by = (s) => s.scrolls.reduce((sum, [top]) => sum + top, 0);
    const pulledBack = b.scrolls.some(([top, max], i) => top < a.scrolls[i][0] && max < a.scrolls[i][1] && top >= max - 2);
    return b.cards.some(([, y], i) => {
      const before = a.cards[i][1];
      const onScreen = Math.abs((y - by(b)) - (before - by(a))) >= 2;
      return onScreen && (pulledBack || Math.abs(y - before) >= 2);
    });
  };
  return {
    hold,
    place(next) {
      if (!last || last.key !== next.key || moved(last, next)) hold();
      last = next;
      return Math.max(0, until - now());
    },
    /** Rien n'a encore été posé : gardé aussi. */
    held: () => !last || until > now(),
  };
}

/** Dans combien de millisecondes revoir la liste : vite quand une demande attend, doucement sinon. */
export const refreshDelay = (cards) => (cards.length ? 5_000 : 20_000);
