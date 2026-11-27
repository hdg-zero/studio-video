# Historique

Le format suit celui du studio TypeScript : ce qui change pour l'utilisateur d'abord. Chaque préversion a une section « Migration Rust » : périmètre, écarts acceptés, mesures, état du portage des scènes.

## 2.0.0-alpha.3 — 2026-11-27

Rendu natif de la couche 3D (phase P3 du [plan](docs/migration-rust.md)) : plus de Chromium ni de three.js pour les scènes. Oracle : studio TypeScript 1.8.1.

- **Scènes en Rust** : `scenes/lib.rs` et un fichier par scène, avec le SDK `studio-scene`, qui reprend les noms de three.js et de `@studio/runtime` (une ligne TypeScript devient une ligne Rust). `studio-rs new` crée un projet aux scènes Rust ; le projet d'exemple `projects/studio-demo` est porté.
- **Nouvelle commande `studio-rs build`** : compile les scènes du projet et affiche les erreurs de compilation avec fichier et ligne. `stills` la lance lui-même ; une deuxième compilation sans changement prend moins d'une seconde.
- **`stills` porté pour la couche 3D** : `studio-rs stills <projet> [t…] [--gpu auto|gpu|cpu] [--layer 3d]` ; titres, sous-titres, plans sans code et vignette arrivent en P4 (sans `--layer 3d`, un avertissement le rappelle). Images et planche contact aux mêmes chemins que la version TypeScript.
- **Plus rapide** : 21 images de `studio-demo` en 3,9 à 5,2 s contre 9,8 à 10,6 s (rendu logiciel des deux côtés, machine de développement à 4 cœurs).

### Migration Rust

- **Crates** : `studio-canvas2d` (canevas 2D : tiny-skia, rustybuzz, 27 faces de police embarquées), `studio-gfx` (wgpu : matériaux Basic, Lambert, Standard, points, sprites, lignes, instances, brouillard, transparence triée, bloom et sortie ACES de three.js), `studio-scenes` (compilation des scènes, chargement de la bibliothèque, ABI C), `studio-scene` (SDK) et `studio-scene-abi` complétés. ADR 0015.
- **Parité vérifiée** : canevas 2D contre Chromium (dégradés, tracés, textes ; `measureText` à 0,001 px) ; 9 scènes de fonctionnalités contre three.js r160 (écart moyen 0,06 à 0,99) ; gabarit (4 instants, écart moyen 0,006 à 0,17, test `stills`) ; `studio-demo` avec `cargo xtask scene-parity` : 20 images sur 21 sous les seuils (écart moyen 0,002 à 0,34 sur 255).
- **Écart accepté en attente de revue** : l'ouverture de `studio-demo` à mi-morphose (écart moyen 2,9) ; le nuage qui dessine le bouton lecture est un autre tirage de la même forme, parce que l'anticrénelage du canevas diffère de celui de Skia sur 60 pixels de bord (ADR 0015, registre de parité).
- **Pas encore fait** : P0 (machine de référence, GPU matériel : seul l'adaptateur logiciel a été essayé) ; incrustations (P4) ; rendu vidéo (P5) ; `tout-est-code` et le shader personnalisé (P6).
- **Scènes portées** : modèle `templates/capsule` (4 fichiers) et `studio-demo` (9 fichiers ; les originaux restent dans `scenes-ts/` jusqu'à la revue du mainteneur).

## 2.0.0-alpha.2 — 2026-11-26

Audio en Rust (phase P2 du [plan](docs/migration-rust.md)) : plus de Python ni de numpy. Oracle : studio TypeScript 1.8.1.

- **Commandes portées** : `music [--no-voice]`, `voicecheck`, `tts --check`. Même musique, échantillon pour échantillon, que la version TypeScript pour la même graine : `music.wav`, `mix.wav` et `mix_norm.wav` sont identiques sur les 15 projets du corpus. Le `mix.json` écrit est reconnu à jour par la version TypeScript (et inversement) : changer d'outil ne refait pas le mixage.
- **Plus rapide** : sur le corpus, `music` prend 46,7 s au total contre 115,6 s (2,5 fois moins ; synthèse, réverbération et mixage environ 4 fois plus rapides). Le reste est la normalisation EBU R128 d'ffmpeg, identique dans les deux versions (ADR 0014).
- **Messages plus utiles** : `music` sans timeline, `music.seed` négatif, `voicecheck` sans clip ou avec un clip suspect donnent un message explicite au lieu d'une trace Python suivie de « python3 exited with code 1 ».
- `--verbose` donne la durée de chaque étape de `music`.

### Migration Rust

- **Crate** `studio-audio` : hasard de numpy (`SeedSequence`, PCG64, ziggurat de `standard_normal`) identique au bit près, synthèse et 10 ambiances, réverbération, piste voix, side-chain, fondus, WAV, `loudnorm` (ffmpeg), niveaux, contrôle de voix. Rendu parallèle avec l'ordre des sommes du moteur séquentiel (ADR 0014) ; ADR 0006 acceptée.
- **Parité vérifiée** : 6 × 10⁶ tirages comparés bit pour bit à numpy 2.5.3 ; les 15 projets mixés par les deux moteurs avec des voix synthétiques (0 LSB d'écart sur les trois fichiers, mêmes lignes, niveaux identiques) ; `voicecheck` sur 4 projets, avec et sans voix étrangère (même verdict, mêmes hauteurs) ; `music` et `voicecheck` lancés par les deux binaires sur `studio-demo` (même `--json`, même `mix.json` à l'octet, état « à jour » dans la version TypeScript). Aucune voix payée.
- **Écarts acceptés** (détail dans [docs/parity-backlog.md](docs/parity-backlog.md)) : messages d'erreur ci-dessus ; avertissements de numpy non reproduits ; clip d'exactement 2 048 échantillons.
- **Objectif de performance** (`music` 3 fois plus rapide, section 9) : pas atteint sur la machine de développement (2,5 fois), borné par `loudnorm` ; à mesurer sur la machine de référence, dont les cœurs supplémentaires profitent à la synthèse.
- **Pas encore fait** : P0 (machine de référence) ; scènes et rendu (P3 et suivantes).
- **Scènes portées** : aucune.

## 2.0.0-alpha.1 — 2026-11-26

Première préversion : fondations et commandes sans rendu (phase P1 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **Commandes portées** : `new`, `short`, `projects`, `status`, `timeline`, `tts`, `voices`, `clean`, `schema`, `help`, avec `--json`, `--verbose`, Ctrl+C (arrêt propre, second Ctrl+C immédiat, code 130). Mêmes textes, mêmes messages d'erreur, mêmes fichiers que la version TypeScript.
- **Binaire `studio-rs`**, qui cohabite avec `studio` ; `studio-rs --version` affiche la version et le commit.
- **Validation de `capsule.json`** identique à celle de zod 4 : mêmes messages en français, même ordre, mêmes valeurs par défaut ; `studio-rs schema` écrit le même `schemas/capsule.schema.json` à l'octet.
- **Fichiers compatibles** : `timeline.json`, `voice/manifest.json` et les capsules écrites par `new` et `short` sont identiques à ceux de la version TypeScript (format des nombres de JavaScript, ordre des clés, empreintes sha256). Un projet passe d'un outil à l'autre sans rien régénérer ni payer.
- **Voix** : après un échec, aucune nouvelle requête n'est lancée et les clips en cours de génération sont attendus et gardés en cache (la version TypeScript pouvait payer des clips sans les inscrire au manifeste).

### Migration Rust

- **Crates** : `studio-core` (capsule, validation, timeline, état, projets courts, modèle), `studio-tts` (OpenRouter, Fish Audio), `studio-cli` (binaire), `xtask` (`check`, `parity`, `schema`).
- **Parité vérifiée** contre l'oracle : 122 cas de validation (erreurs et capsules normalisées) ; 3 000 capsules aléatoires (erreurs, capsule normalisée, `timeline.json`) ; 63 lignes de commande rejouées dans un même dossier par les deux outils (sorties, code de sortie, fichiers écrits) ; `status`, `timeline` et `short` sur les 15 projets de la version TypeScript (75 exécutions). Aucun écart.
- **Voix** : testées uniquement contre de faux serveurs locaux (requête, clé, cache, reprise après erreur 503, erreurs 4xx définitives, rééchantillonnage, manifeste) ; sur un projet en cache, `tts` n'émet aucune requête.
- **Écarts acceptés** (détail dans [docs/parity-backlog.md](docs/parity-backlog.md)) : texte de la cause des erreurs de lecture JSON et d'entrées-sorties ; `tts --check` refusé avant toute requête jusqu'à la phase P2 (levé en alpha.2) ; `STUDIO_OPENROUTER_URL` et `STUDIO_FISH_URL` pour les tests.
- **Pas encore fait** : mesures de référence et prototypes S1 à S6 de la phase P0, qui demandent la machine de référence (GPU) ; le modèle de projet copie encore les scènes TypeScript (scènes Rust en P3).
- **Scènes portées** : aucune (P3 et P6).
