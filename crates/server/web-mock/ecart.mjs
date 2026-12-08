// Mesure de l'écart entre les captures de l'app et celles des maquettes. Sans dépendance (le décodeur
// PNG est dans png.mjs). Deux emplois :
//
//   node crates/server/web-mock/ecart.mjs <sortie>             lit <sortie>/captures.json (écrit par capture.mjs),
//                                                                écrit rapport.md, rapport.json et ecart/*.png
//   node crates/server/web-mock/ecart.mjs a.png b.png [diff.png]  compare deux images, affiche le résultat en JSON
//
// Un pixel « diffère » quand l'un de ses canaux s'écarte de plus de SEUIL (24 sur 255). L'image
// d'écart place côte à côte l'app, la maquette, puis les pixels différents en rouge sur la maquette.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { decodePng, encodePng } from "./png.mjs";

export const SEUIL = 24;
/** Les bandes d'un écran de téléphone de 393 × 852 : en-tête (54 de zone sûre + 52 de titre), contenu, barre d'onglets. */
export const BANDES = [
  { nom: "en-tête", y0: 0, y1: 106 },
  { nom: "contenu", y0: 106, y1: 769 },
  { nom: "barre d'onglets", y0: 769, y1: 852 },
];
const PAS_FIN = 71; // 852 / 12 : douze tranches pour dire où est le pire

const pct = (n, total) => (total === 0 ? 0 : Math.round((n / total) * 10000) / 100);

/** Compare deux images décodées de même taille. Rend les pourcentages et l'image d'écart (RVBA). */
export function comparer(a, b, seuil = SEUIL) {
  const { width, height } = a;
  const diff = Buffer.alloc(width * height * 4);
  const lignes = new Uint32Array(height); // pixels différents par ligne
  let total = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      const d = Math.max(Math.abs(a.rgba[i] - b.rgba[i]), Math.abs(a.rgba[i + 1] - b.rgba[i + 1]), Math.abs(a.rgba[i + 2] - b.rgba[i + 2]));
      const differs = d > seuil;
      if (differs) { total++; lignes[y]++; }
      // la maquette éclaircie, les écarts en rouge
      diff[i] = differs ? 255 : 90 + b.rgba[i] * 0.35;
      diff[i + 1] = differs ? 30 : 90 + b.rgba[i + 1] * 0.35;
      diff[i + 2] = differs ? 30 : 90 + b.rgba[i + 2] * 0.35;
      diff[i + 3] = 255;
    }
  }
  const somme = (y0, y1) => { let s = 0; for (let y = Math.max(0, y0); y < Math.min(height, y1); y++) s += lignes[y]; return s; };
  const portrait = width === 393 && height === 852;
  const bandes = portrait ? BANDES.map((b) => ({ nom: b.nom, ecart: pct(somme(b.y0, b.y1), (b.y1 - b.y0) * width) })) : [];
  const fines = [];
  for (let y = 0; y < height; y += PAS_FIN) fines.push({ y0: y, y1: Math.min(height, y + PAS_FIN), ecart: pct(somme(y, y + PAS_FIN), (Math.min(height, y + PAS_FIN) - y) * width) });
  return {
    ecart: pct(total, width * height),
    bandes,
    pire: [...fines].sort((p, q) => q.ecart - p.ecart).slice(0, 3).filter((t) => t.ecart > 0),
    diff,
  };
}

/** L'image d'écart : app | maquette | écarts, séparées de 8 px. */
export function triptyque(a, b, diff) {
  const gap = 8;
  const w = a.width * 3 + gap * 2;
  const out = Buffer.alloc(w * a.height * 4, 40);
  const put = (src, ox) => {
    for (let y = 0; y < a.height; y++) src.copy(out, (y * w + ox) * 4, y * a.width * 4, (y + 1) * a.width * 4);
  };
  put(a.rgba, 0);
  put(b.rgba, a.width + gap);
  put(diff, (a.width + gap) * 2);
  return encodePng(w, a.height, out);
}

export function comparerFichiers(fichierApp, fichierMaquette, fichierEcart) {
  const a = decodePng(fs.readFileSync(fichierApp));
  const b = decodePng(fs.readFileSync(fichierMaquette));
  if (a.width !== b.width || a.height !== b.height) return { taille: { app: [a.width, a.height], maquette: [b.width, b.height] } };
  const r = comparer(a, b);
  if (fichierEcart) {
    fs.mkdirSync(path.dirname(fichierEcart), { recursive: true });
    fs.writeFileSync(fichierEcart, triptyque(a, b, r.diff));
  }
  const { diff, ...mesure } = r;
  return mesure;
}

const fmt = (n) => (n === undefined ? "" : `${String(n).replace(".", ",")} %`);

/** Lit captures.json, mesure chaque écran, écrit rapport.md et rapport.json. Rend les lignes. */
export function mesurer(sortie) {
  const captures = JSON.parse(fs.readFileSync(path.join(sortie, "captures.json"), "utf8"));
  const lignes = [];
  for (const c of captures.ecrans) {
    const ligne = { nom: c.nom, maquette: c.maquette?.fichier ? `${c.maquette.fichier}${c.maquette.phone != null ? ` #${c.maquette.phone + 1}` : ""}` : "", erreursConsole: c.app?.erreurs?.length ?? 0 };
    if (c.app?.statut !== "ok") {
      Object.assign(ligne, { statut: "non atteint", raison: c.app?.raison ?? "" });
    } else if (c.maquette?.statut !== "ok") {
      Object.assign(ligne, { statut: "maquette absente", raison: c.maquette?.raison ?? "" });
    } else {
      try {
        const r = comparerFichiers(path.join(sortie, c.app.fichier), path.join(sortie, c.maquette.fichier), path.join(sortie, "ecart", `${c.nom}.png`));
        if (r.taille) Object.assign(ligne, { statut: "tailles différentes", raison: `app ${r.taille.app.join("×")}, maquette ${r.taille.maquette.join("×")}` });
        else Object.assign(ligne, { statut: "mesuré", ...r, image: `ecart/${c.nom}.png` });
      } catch (error) {
        Object.assign(ligne, { statut: "erreur", raison: error.message });
      }
    }
    lignes.push(ligne);
  }
  const mesures = lignes.filter((l) => l.statut === "mesuré");
  const moyenne = mesures.length ? Math.round((mesures.reduce((s, l) => s + l.ecart, 0) / mesures.length) * 100) / 100 : null;
  const resume = {
    date: captures.date, seuil: SEUIL, ecrans: lignes.length, mesures: mesures.length,
    nonAtteints: lignes.filter((l) => l.statut === "non atteint").length, ecartMoyen: moyenne, zonesSures: captures.zonesSures, lignes,
  };
  fs.writeFileSync(path.join(sortie, "rapport.json"), `${JSON.stringify(resume, null, 2)}\n`);

  const bande = (l, nom) => fmt(l.bandes?.find((b) => b.nom === nom)?.ecart);
  const md = [
    "# Écart entre l'app et les maquettes",
    "",
    `Mesuré le ${captures.date}. Un pixel « diffère » quand un canal s'écarte de plus de ${SEUIL} sur 255. ${resume.mesures} écrans mesurés sur ${resume.ecrans}, ${resume.nonAtteints} non atteints.${moyenne !== null ? ` Écart moyen : ${fmt(moyenne)}.` : ""}`,
    captures.zonesSures ? `Zones sûres : ${captures.zonesSures}.` : "",
    "",
    "| Écran | Maquette | État | Écart | En-tête | Contenu | Barre d'onglets | Où (tranches de 71 px) | Console |",
    "|---|---|---|---|---|---|---|---|---|",
    ...lignes.map((l) => {
      if (l.statut !== "mesuré") return `| ${l.nom} | ${l.maquette} | **${l.statut}** | | | | | ${(l.raison ?? "").replace(/\|/g, "/")} | ${l.erreursConsole || ""} |`;
      const ou = l.pire?.map((t) => `${t.y0}–${t.y1} : ${fmt(t.ecart)}`).join(" ; ") ?? "";
      return `| ${l.nom} | ${l.maquette} | mesuré | **${fmt(l.ecart)}** | ${bande(l, "en-tête")} | ${bande(l, "contenu")} | ${bande(l, "barre d'onglets")} | ${ou} | ${l.erreursConsole || ""} |`;
    }),
    "",
    "Images : `app/`, `maquette/` et `ecart/` (app | maquette | écarts en rouge). « Console » : erreurs de la console de l'app (CSP, exceptions, routes en erreur), détail dans `captures.json`.",
    "",
  ].filter((x) => x !== null).join("\n");
  fs.writeFileSync(path.join(sortie, "rapport.md"), md);
  return resume;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args.length >= 2 && args[0].endsWith(".png")) {
    console.log(JSON.stringify(comparerFichiers(args[0], args[1], args[2]), null, 2));
  } else if (args.length === 1) {
    const r = mesurer(path.resolve(args[0]));
    console.log(`${r.mesures} écrans mesurés sur ${r.ecrans} (${r.nonAtteints} non atteints), écart moyen ${r.ecartMoyen ?? "n/a"} % : ${path.resolve(args[0], "rapport.md")}`);
  } else {
    console.error("Usage : node ecart.mjs <dossier-de-sortie>   |   node ecart.mjs a.png b.png [ecart.png]");
    process.exit(2);
  }
}
