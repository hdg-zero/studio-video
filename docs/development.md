# Développement

## Organisation

```
Cargo.toml                workspace : version unique, dépendances et lints communs
crates/
  chronophone-core/       capsule (schéma, validation, JSON Schema), timeline, projets, état, courts,
                          modèle, journal, utilitaires au comportement de JavaScript (json, js)
  chronophone-tts/        voix off OpenRouter (cache par contenu, reprises, rééchantillonnage), Fish Audio
  chronophone-audio/      hasard de numpy (PCG64, ziggurat), synthèse et 10 ambiances, réverbération,
                          mixage sous la voix, loudnorm (ffmpeg), contrôle de voix ; `music`, `voicecheck`
  chronophone-scene-abi/  frontière entre le studio et une bibliothèque de scènes : configuration, liste
                          de rendu, commandes du canevas 2D, ABI C (versionnée)
  chronophone-scene/      SDK des scènes : graphe d'objets, géométries, courbes, matériaux et textures de
                          three.js, canevas 2D, utilitaires de `@studio/runtime`, macro `capsule!`
  chronophone-scenes/     compilation des scènes d'un projet (cargo, diagnostics) et chargement de la
                          bibliothèque (libloading)
  chronophone-canvas2d/   canevas 2D côté studio : tiny-skia, mise en forme harfrust, polices lues par skrifa, polices embarquées
  chronophone-gfx/        moteur wgpu : matériaux, brouillard, transparence, bloom, sortie ACES de three.js
  chronophone-cli/        binaire `chronophone` : analyse des arguments, commandes, --json, signaux
  chronophone-protocol/   contrat de l'API de l'interface (types partagés avec le front-end)
  chronophone-pipeline/   étapes partagées par la CLI et la file de travaux (`run_action`)
  chronophone-ai/         assistant : conversation OpenRouter, vérification des propositions (cargo check),
                          application et annulation, recherche web
  chronophone-studio/     services des interfaces, hors HTTP : projets, capsule, import de médias, file de
                          travaux, surveillance des fichiers, aperçu
  chronophone-app/        application de bureau (egui, wgpu) : `chronophone app` (ADR 0024)
  chronophone-server/     serveur de l'interface web et de l'aperçu (axum)
  chronophone-ui/         front-end Leptos (wasm32) ; styles, polices et scénarios de parité (`e2e/`)
xtask/                    cargo xtask check | parity | scene-parity | schema | ui | ui-parity …
templates/                modèle de projet (`chronophone new`), scènes Rust
projects/studio-demo/     projet d'exemple publié, porté en Rust (scènes TypeScript d'origine dans scenes-ts/)
assets/fonts/             faces TTF embarquées par chronophone-canvas2d (OFL), faces.json
schemas/                  capsule.schema.json (écrit par `cargo xtask schema`)
```

`chronophone-core` ne dépend d'aucun crate lourd et ne fait aucune requête réseau ; seuls `chronophone-tts` (réseau) et `chronophone-cli` (utilisateur) ont des effets visibles.

## Vérifications

```bash
cargo xtask check     # fmt --check, clippy --all-targets -D warnings, tests ; cargo deny s'il est installé
cargo xtask parity    # avec STUDIO_ORACLE_HOME : suites qui appellent le studio TypeScript
cargo xtask bench <projet>   # coût d'une image, étape par étape (docs/performance.md)
cargo xtask schema    # régénère schemas/capsule.schema.json
cargo xtask scene-parity projects/studio-demo [scène…]   # couche 3D des deux studios, image par image
cargo xtask ui [--dev]  # construit l'interface web dans ui/dist (servie par `chronophone ui`)
cargo xtask ui-parity   # avec STUDIO_ORACLE_HOME : les deux interfaces dans les mêmes scénarios
```

**Intégration continue.** [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) lance `cargo xtask check` (avec `cargo deny` et lavapipe) sur `main` et sur chaque _pull request_. Le dépôt vit sur un compte gratuit : un seul job, aucun artefact téléversé, cache Rust écrit seulement depuis `main`, exécutions obsolètes annulées, documentation seule ignorée, 75 minutes au plus. Garder ces règles en ajoutant une étape. Les actions sont épinglées par empreinte ; Dependabot propose leur mise à jour une fois par mois.

**Version de Rust.** `rust-version` (1.90) est le minimum qu'il faut pour compiler les scènes d'un projet, hors du dépôt, avec la chaîne par défaut de la machine. Le dépôt lui-même se construit avec une version épinglée : `rust-toolchain.toml` épingle une version exacte (1.100.0) : `cargo xtask check` refuse tout avertissement, et chaque version stable ajoute des lints clippy. On la change volontairement, dans un commit à part : nouvelle version dans `rust-toolchain.toml`, `cargo xtask check` et `cargo xtask ui-parity` verts, lints corrigés (ou écartés avec une raison écrite, comme `manual_midpoint` là où l'arrondi doit rester celui de l'original).

L'interface demande la cible `wasm32-unknown-unknown` (déclarée dans `rust-toolchain.toml`, installée par rustup) et la CLI `wasm-bindgen` de la version du verrou : `cargo install wasm-bindgen-cli --version 0.2.130 --locked`. `wasm-opt` (binaryen), s'il est installé, réduit encore le module. Pendant le développement : `cargo xtask ui --dev` (sans optimisation, paniques localisées dans la console), puis recharger la page.

`scene-parity` rend chaque scène portée à 10, 50 et 90 % de son segment avec les deux studios (adaptateur logiciel, incrustations masquées côté TypeScript), puis écrit `target/scene-parity/<projet>/report.md`, les images et les cartes d'écarts (× 4). Seuils : écart moyen ≤ 1 et au plus 1 % de pixels au-delà de 24 sur 255.

Lints : `unsafe_code = "forbid"` (sauf `chronophone-scene-abi` et `chronophone-scenes`, en `deny`, dont les seuls blocs `unsafe` sont la frontière C avec la bibliothèque de scènes), `missing_docs`, clippy pédantique (quelques exceptions justifiées dans `Cargo.toml`). Les crates de scènes engendrés refusent `unsafe` (`deny`, et le mot `unsafe_code` est interdit dans leurs sources).

## Suites de tests

| Suite                                           | Ce qu'elle vérifie                                                                                                                                                                                                                                                                             | Oracle requis |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| tests unitaires                                 | arrondis, formats de nombres et de chaînes de JavaScript, chemins de Node, analyse des arguments                                                                                                                                                                                               | non           |
| `chronophone-core/tests/validation.rs`          | 122 capsules : message d'erreur exact ou capsule normalisée exacte ; JSON Schema à l'octet                                                                                                                                                                                                     | non (figés)   |
| `chronophone-cli/tests/tts_fake_server.rs`      | `tts` et `voices` contre de faux serveurs : requêtes, cache, reprises, erreurs, rééchantillonnage                                                                                                                                                                                              | non           |
| `chronophone-core/tests/differential.rs`        | 3 000 capsules aléatoires passées aux deux implémentations : erreurs, capsule, `timeline.json`                                                                                                                                                                                                 | oui           |
| `chronophone-cli/tests/parity.rs`               | mêmes lignes de commande lancées par les deux binaires dans le même dossier : stdout, stderr, code de sortie, fichiers ; et le corpus des 15 projets                                                                                                                                           | oui           |
| `chronophone-audio/tests/numpy_rng.rs`          | 10⁶ tirages par graine (6 graines) comparés bit pour bit à numpy                                                                                                                                                                                                                               | numpy         |
| `chronophone-audio/tests/oracle_parity.rs`      | `music.wav`, `mix.wav`, `mix_norm.wav` (≤ 1 LSB, SNR ≥ 90 dB), niveaux (±0,1 dB) et `voicecheck` sur les 15 projets, voix synthétiques ; durées                                                                                                                                                | oui + numpy   |
| `chronophone-canvas2d/tests/chromium_oracle.rs` | dégradés, tracés, textes et `measureText` comparés aux images de Chromium (`fixtures/canvas-oracle.mjs`)                                                                                                                                                                                       | non (figés)   |
| `chronophone-gfx/tests/three_oracle.rs`         | 9 scènes de fonctionnalités (matériaux, brouillard, points, lignes, instances, transparence, bloom) comparées à three.js r160 (`scene-oracle.mjs`)                                                                                                                                             | non (figés)   |
| `chronophone-gfx/tests/custom_shader.rs`        | matériau à shader WGSL : coordonnées de texture, uniformes d'une image à l'autre, shader invalide ou uniforme non pris en charge signalés                                                                                                                                                      | non           |
| `chronophone-canvas2d` (`mask`, unitaires)      | couverture à aire exacte des masques de glyphes, tables de pré-mélange de Skia                                                                                                                                                                                                                 | non           |
| `chronophone-scenes/tests/template.rs`          | compilation du modèle, chargement de la bibliothèque, images à 4 instants                                                                                                                                                                                                                      | non           |
| `chronophone-cli/tests/stills.rs`               | `new` puis `stills --layer 3d` et `--layer all` sur le modèle, comparés aux images du studio TypeScript (`fixtures/template/make-oracle.sh`)                                                                                                                                                   | non (figés)   |
| `chronophone-overlay/tests/overlay_oracle.rs`   | titres, chapitres, accroches, sous-titres ligne et mot à mot, phrase de fin, générique, fondus, avec et sans `styles.css` de projet, paysage et portrait (`fixtures/make-oracle.sh`)                                                                                                           | non (figés)   |
| `chronophone-overlay/tests/visuals_oracle.rs`   | les dix plans sans code à 21 instants, paysage et portrait (`fixtures/visuals/make-oracle.sh`) ; demande ffmpeg (clip)                                                                                                                                                                         | non (figés)   |
| `chronophone-render` (tests unitaires)          | découpage en morceaux, clés de cache en temps local, tranche de son, arguments d'ffmpeg ; empreintes des scènes insensibles au reformatage, fermeture des modules                                                                                                                                             | non           |
| `chronophone-cli/tests/render.rs`               | `render --draft --only` sur le modèle : nombre d'images, métadonnées, morceaux, cache au second rendu ; `check` ; `doctor --json`                                                                                                                                                              | non           |
| `chronophone-cli/tests/api_parity.rs`           | `chronophone ui` des deux studios sur des copies des mêmes projets : 48 requêtes (projets, capsule, médias, fichiers et plages d'octets, tâches, erreurs, hôte et origine) et le premier message du flux d'événements : statut, type, en-têtes, corps ; fichiers écrits par la tâche           | oui           |
| `chronophone-ai` (tests unitaires)              | lecture du flux OpenRouter et des erreurs HTTP, normalisation des opérations, retouches SEARCH/REPLACE, inscription d'une scène dans `lib.rs`, historique et marques de cache, recherche web                                                                                                   | non           |
| `chronophone-ai/tests/check.rs`                 | propositions sur une copie du modèle : opérations gardées ou écartées, sens évident corrigé, plans et médias, id de scène, compilation réelle (`cargo check`), retouche, application puis annulation                                                                                           | non           |
| `chronophone-cli/tests/assistant.rs`            | `chronophone ui` contre un faux OpenRouter et un faux Brave : correction automatique, recherche web, prompt et cache, réponse coupée, nouvel essai et erreur fatale, corrections épuisées, connexion perdue, reprise, application et annulation                                                | non           |
| `chronophone-server` (tests unitaires)          | chemins lisibles, noms d'import, plages d'octets, contrôle de l'hôte et de l'origine, file de travaux (ordre, échecs, annulation), surveillance (rafale = un événement)                                                                                                                        | non           |
| `chronophone-server/tests/preview.rs`           | `preview` sur le modèle : page, image JPEG 720p par WebSocket, rechargement après une modification de la capsule, erreur puis dernier aperçu gardé, socket refusé à une autre origine                                                                                                          | non           |
| `chronophone-app` (tests de la fenêtre)         | fenêtre pilotée par `egui_kittest`, rendu wgpu réel : accueil et nouveau projet, étapes, narration enregistrée d'elle-même, chaque écran, aperçu dessiné par le moteur, assistant sans clé, proposition appliquée puis annulée ; `CHRONOPHONE_APP_SHOTS=<dossier>` écrit les captures | non           |
| `chronophone-ui` (tests unitaires, natifs)      | chemins JSON et ordre des clés du brouillon, formats (durées, octets), adresses, réglages, plans sans code ; conversation (format de `localStorage`, lecture du flux, corps des requêtes), Markdown                                                                                            | non           |
| `cargo xtask ui-parity`                         | les deux interfaces, servies par le serveur Rust sur des copies des projets, dans 7 scénarios (25 points de contrôle, dont l'assistant contre un faux OpenRouter) : requêtes qui modifient, `capsule.json` à l'octet, texte affiché, captures d'écran ; erreur ou panique dans la page = échec | oui           |
| `cargo xtask render-parity`                     | vidéos des deux studios (`template` ou un projet porté) : métadonnées ffprobe, images échantillonnées ; `--cache` : scénarios de cache ; `--resume` : reprise après SIGINT                                                                                                                     | oui           |

Les fixtures de `validation.rs` ont été produites par l'oracle ; pour les régénérer après un changement du schéma TypeScript, rejouer les capsules de `tests/fixtures/validation.json` dans `parseCapsule` de l'oracle.

L'oracle est le studio TypeScript de référence, construit, avec ses `node_modules` : `STUDIO_ORACLE_HOME` désigne son dossier. Sans cette variable, les suites qui en ont besoin se signalent et passent. Les suites audio demandent aussi `python3` avec numpy (`STUDIO_PYTHON` pour un autre interpréteur) et ffmpeg ; `STUDIO_AUDIO_PROJECTS=a,b` réduit le corpus. Les suites demandent à Chronophone une timeline à la milliseconde (`CHRONOPHONE_TIMELINE=ms`), comme celle de l'oracle (ADR 0026). Aucune voix n'est payée : les clips sont synthétiques.

## Compatibilité des fichiers

Les fichiers lus par les deux outils (et hachés pour le cache) doivent être identiques à l'octet :

- **JSON** : `chronophone_core::json::stringify` et `stringify_pretty` reproduisent `JSON.stringify` : nombres au format de JavaScript (`ryu-js`), clés entières en premier comme dans un objet JavaScript, échappements. `serde_json` ne sert qu'à lire (avec `float_roundtrip`, sinon certains nombres sont mal arrondis) et à construire des valeurs.
- **Arrondis et textes** : `js::math_round` (arrondi vers +∞ des demis), `js::to_fixed`, longueurs et `padEnd` en unités UTF-16 (`js::str_len`), tri des noms en unités UTF-16 (`js::cmp_utf16`).
- **Empreintes** : `util::sha256` termine chaque partie par un octet nul, comme la version TypeScript.
- **Validation** : `schema.rs` reproduit la sémantique de zod 4 (voir l'ADR 0012) ; la moindre règle nouvelle du schéma TypeScript se reporte dans `capsule.rs` et dans les fixtures.

## Recettes

- **Nouvelle commande** : une entrée dans `COMMANDS` (`chronophone-cli/src/commands.rs`), textes repris de la version TypeScript, un cas dans `tests/parity.rs`.
- **Nouvelle fonction de three.js pour une scène** : dans `chronophone-scene` (même nom, même arithmétique en `f64`, tampons en `f32`), avec un test ; si elle touche au rendu, un cas dans `chronophone-gfx/tests/fixtures/make-scenes.py` et l'image de three.js.
- **Porter une scène** : la garder dans `scenes-ts/`, écrire `scenes/<id>.rs`, puis `cargo xtask scene-parity <projet> <id>` jusqu'à passer les seuils ou documenter l'écart dans le registre de parité.
- **Changement du rendu qui doit refaire les morceaux en cache** : rien à faire si le changement touche les crates de dessin (leur empreinte est calculée par `chronophone-render/build.rs`, avec les versions verrouillées des bibliothèques de dessin : liste `DRAWING`) ; sinon (encodage, découpage), incrémenter `plan::PIPELINE_VERSION`.
- **Écran ou contrôle de l'interface** : porter le composant de `packages/ui/src` dans `crates/chronophone-ui/src` en gardant classes et textes ; un brouillon se modifie par `Ctx::set_draft` (ordre des clés) ; un signal lu dans un effet se lit par `.get()` ; une suite après `await` vérifie `is_disposed()`. Étendre un scénario de `e2e/parity.mjs`, puis `cargo xtask ui-parity`.
- **Nouveau champ de capsule** : la règle dans `capsule_spec`, le champ dans les types (dans l'ordre du schéma), des cas dans `validation.json` produits par l'oracle, `cargo xtask schema`.

## Versions et publication

Le dépôt continue celui du studio TypeScript : son premier commit est la version 1.8.1 (étiquette `v1.8.1`), la réécriture en Rust commence juste après. Les versions suivent [SemVer](https://semver.org/lang/fr/) ; `2.0.0` est la première version de Chronophone, après les préversions `2.0.0-alpha.1` à `2.0.0-alpha.9` (une par phase du [plan](migration-rust.md)).

Une version se publie ainsi, dans un seul commit sur `main` :

1. `version` de `[workspace.package]` dans `Cargo.toml` (et `Cargo.lock`, mis à jour par `cargo build`) ; le `PKGBUILD` la reprend seul ;
2. dans `CHANGELOG.md`, la section « Non publié » devient `## [X.Y.Z] — AAAA-MM-JJ`, avec son lien de comparaison en bas du fichier ; README et documentation décrivent cette version ;
3. `cargo xtask check` vert, puis une étiquette annotée : `git tag -a vX.Y.Z -m "X.Y.Z : résumé"` ;
4. `git push --follow-tags origin main`. Ne pousser ni les branches de phase ni les références locales (`incoming/*`).

Une étiquette publiée ne se déplace jamais : une correction devient `X.Y.Z+1`.

