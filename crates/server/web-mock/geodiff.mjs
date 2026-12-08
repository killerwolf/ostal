// Compare, texte par texte, la géométrie de l'app et de la maquette (capture.mjs --geo) :
//   node crates/server/web-mock/geodiff.mjs <sortie> [Nom ...]
// Pour chaque texte de la maquette, cherche le même texte dans l'app (le plus proche) et affiche l'écart
// de position (dx, dy), de largeur et de taille de police. Les textes sans équivalent sont listés.
import fs from "node:fs";
import path from "node:path";

const sortie = path.resolve(process.argv[2] ?? ".");
const filtres = process.argv.slice(3).map((s) => s.toLowerCase());
const dir = (k) => path.join(sortie, "geo", k);
const noms = fs.readdirSync(dir("maquette")).map((f) => f.replace(/\.json$/, "")).filter((n) => !filtres.length || filtres.some((f) => n.toLowerCase().includes(f)));
for (const nom of noms) {
  const lire = (k) => { try { return JSON.parse(fs.readFileSync(path.join(dir(k), `${nom}.json`), "utf8")); } catch { return null; } };
  const mq = lire("maquette"), ap = lire("app");
  if (!mq || !ap) { console.log(`\n## ${nom} : géométrie absente`); continue; }
  console.log(`\n## ${nom}`);
  const boites = process.env.BOITES === "1";
  const pris = new Set();
  if (!boites) { for (const l of [mq, ap]) for (let i = l.length - 1; i >= 0; i--) if (l[i].box) l.splice(i, 1); }
  for (const m of mq) {
    let meilleur = -1, d = 1e9;
    ap.forEach((a, i) => { if (pris.has(i) || a.t !== m.t) return; const e = Math.abs(a.y - m.y) + Math.abs(a.x - m.x) / 4; if (e < d) { d = e; meilleur = i; } });
    if (meilleur < 0) { console.log(`  manque dans l'app : « ${m.t.slice(0, 50)} » (x ${m.x}, y ${m.y}, ${m.fs})`); continue; }
    pris.add(meilleur);
    const a = ap[meilleur];
    const dx = +(a.x - m.x).toFixed(1), dy = +(a.y - m.y).toFixed(1), dw = +(a.w - m.w).toFixed(1);
    const notes = [];
    if (Math.abs(dx) >= 1) notes.push(`dx ${dx}`);
    if (Math.abs(dy) >= 1) notes.push(`dy ${dy}`);
    if (Math.abs(dw) >= 1.5) notes.push(`largeur ${dw}`);
    if (m.box && Math.abs(a.h - m.h) >= 1) notes.push(`hauteur ${a.h} (maquette ${m.h})`);
    if (a.fs !== m.fs) notes.push(`police ${a.fs} (maquette ${m.fs})`);
    if (a.fw !== m.fw) notes.push(`graisse ${a.fw} (maquette ${m.fw})`);
    if (notes.length) console.log(`  « ${m.t.slice(0, 40)} » (y ${m.y}) : ${notes.join(", ")}`);
  }
  ap.forEach((a, i) => { if (!pris.has(i)) console.log(`  en trop dans l'app : « ${a.t.slice(0, 50)} » (x ${a.x}, y ${a.y}, ${a.fs})`); });
}
