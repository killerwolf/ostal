# Contribuer

Merci de votre intérêt ! Ce projet est personnel et évolue au fil des besoins : les
rapports de bugs, idées et propositions de modification sont les bienvenus.

## Signaler un problème ou proposer une idée

Ouvrez une [issue](https://github.com/killerwolf/ostal/issues) en précisant :
la version de macOS, les appareils concernés (marque, modèle, Thread ou Wi-Fi), ce que vous
avez fait, ce qui s'est passé, et les journaux utiles
(`RUST_LOG=debug ./target/release/ostal`).

**Avant de coller des journaux, retirez vos données personnelles** : codes d'appairage,
adresses IP, identifiants de vos appareils et de votre fabric, chemins contenant votre nom.

## Préparer l'environnement

- macOS et [Rust](https://rustup.rs) (stable, 1.95 ou plus), outils en ligne de commande
  de Xcode (`xcode-select --install`) pour construire le `.app` et l'icône, et Python 3
  pour la mise en page du DMG.
- Pas besoin d'appareil Matter pour la plupart des modifications : le **mode démo** simule
  thermomètres, porte, prise et automatismes.

Le dépôt est un workspace Cargo de six crates :

| Dossier | Rôle |
|---|---|
| `crates/server` | le serveur (Matter, caméras, règles, historique, API ; binaire `ostal-server`, sans fenêtre) et l'app web, dans `crates/server/web` |
| `crates/server-app` | « Ostal Server », le même serveur en application de barre de menus |
| `crates/client` | « Ostal », l'application de bureau (egui ; binaire `ostal`), branchée sur le serveur |
| `crates/protocol` | les types partagés entre le serveur et ses clients |
| `crates/theme` | les couleurs et petits composants egui, tirés de `design/tokens.json` |
| `crates/video` | le décodage H.264 des caméras (VideoToolbox) |

`scripts/bundle.sh --dmg` fabrique le DMG du client, `scripts/bundle-server-app.sh --dmg` celui
d'Ostal Server, `scripts/package-server.sh` l'archive du serveur en ligne de commande (`scripts/server/` : `install.sh`, `uninstall.sh`, gabarit launchd) ; les scripts
d'installation s'essaient avec `--a-blanc` ou `--prefixe` (voir `scripts/test-server-package.sh`).

```bash
cargo build --workspace
```

```bash
cargo run -p ostal-server -- --demo
```

`--demo` ne touche à aucun fichier. Côté client, `cargo run -p ostal` lance
l'interface ; `--plan`, `--rules` et `--device <nom>` ouvrent directement un onglet ou une fiche.

## Avant de proposer une modification

Ces quatre commandes doivent passer sans erreur ni avertissement :

```bash
cargo fmt --check
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

```bash
node --test $(git ls-files | grep -E '\.test\.m?js$')   # l'app web ; Node suffit, rien à installer
```

Puis vérifiez votre modification à l'écran en mode démo et, si elle touche au protocole,
avec de vrais appareils.

## Conventions

- **Langue** : interface, commentaires, documentation et messages de commit en français.
- **Style** : `rustfmt` ; code dans le style des fichiers voisins, commentaires qui
  expliquent le *pourquoi*.
- **Interface jamais bloquée** : aucune entrée/sortie dans le thread egui. Le réseau passe par
  le backend tokio, les écritures disque par des threads ou tâches dédiés, et chaque attente
  réseau est bornée par un délai.
- **Tests** : toute logique pure (conversions, décodage, règles, plan, historique) a ses tests
  unitaires, à côté du code. L'API du serveur s'essaie dans `crates/server/tests/`, la connexion du
  client contre un vrai serveur de démonstration dans `crates/client/tests/`, l'écran du client sans
  fenêtre dans `crates/client/src/ui/tests.rs`, l'app web dans les `*.test.mjs` à côté de ses modules.
- **Données personnelles** : jamais de vraies données dans le dépôt, y compris dans les tests
  (identifiants d'appareils, adresses, codes) ; utilisez des valeurs inventées. Les données de
  l'application vivent dans le dossier de données local, ignoré par Git.
- **`vendor/matc`** : modifiez-le le moins possible, repérez chaque changement par un
  commentaire `[matter-home-desktop]` (l'ancien nom du projet, gardé comme repère) et documentez-le dans
  [docs/architecture.md](docs/architecture.md).
- **Captures d'écran** : jamais une vraie maison. Celles du README se refont avec le serveur de test
  (`crates/server/web-mock/ecrans-readme.mjs`) et sont rangées dans `docs/screenshots/`.

## Construire l'application et le DMG

```bash
scripts/bundle.sh --dmg
```

Le script compile un binaire universel (Apple Silicon + Intel) si les deux cibles Rust sont
installées (`rustup target add x86_64-apple-darwin aarch64-apple-darwin`), sinon pour ce Mac
seulement, puis assemble `dist/Ostal.app` (Info.plist, icône, signature ad hoc)
et `dist/Ostal-<version>-<arch>.dmg`. La fenêtre du DMG (taille, fond, position
des icônes) est mise en page par [dmgbuild](https://github.com/dmgbuild/dmgbuild), installé
automatiquement dans `target/`, à une version et des empreintes fixes
(`scripts/dmgbuild-requirements.txt`) ; réglages dans `scripts/dmg-settings.py`.

L'icône se régénère avec `scripts/make-icon.sh`, le fond du DMG avec
`swift scripts/make-dmg-background.swift assets/dmg/background.png 1` (et `…@2x.png 2`) ;
gardez la flèche alignée sur `icon_locations` de `scripts/dmg-settings.py`.

## Publier une version

La CI (`.github/workflows/release.yml`) vérifie chaque push et chaque pull request
(formatage, clippy, tests, construction du `.app`). Un tag `v*` publie en plus une version
GitHub avec le DMG universel :

1. Décrivez les changements dans `CHANGELOG.md`, sous un titre `## [x.y.z] - AAAA-MM-JJ` :
   c'est ce texte qui devient la note de version.
2. Commitez, puis créez et poussez le tag :

   ```bash
   git tag v0.2.0 && git push origin main v0.2.0
   ```

La version du tag est reportée dans `Cargo.toml` au moment du build. Un tag avec un tiret
(`v0.2.0-rc.1`) est publié comme pré-version. On peut aussi lancer le workflow à la main
(« Run workflow ») pour obtenir un DMG de test, sans publier de version. Chaque fichier publié a son
empreinte à côté (`shasum -a 256 -c <fichier>.sha256`).

La construction n'a que le droit de lire le dépôt ; un job séparé, qui ne compile rien, vérifie les
empreintes puis publie. Les actions sont désignées par identifiant de commit, avec leur version en
commentaire : pour en mettre une à jour, changez les deux.

## Commits et pull requests

- Un commit par modification qui fonctionne (compile, tests et clippy au vert), avec un
  message en français qui dit ce qui change et pourquoi.
- Utilisez votre adresse GitHub « noreply » si vous ne voulez pas publier votre e-mail.
- Ouvrez une pull request vers `main` en décrivant la modification et comment vous l'avez
  vérifiée (mode démo, appareils réels).

Pour comprendre le fonctionnement interne, commencez par
[docs/architecture.md](docs/architecture.md).

En contribuant, vous acceptez que votre code soit publié sous la licence MIT du projet.
