# Migration du studio vers Rust

> **Avancement** : phase P1 livrée en `2.0.0-alpha.1`, phase P2 (audio) en `2.0.0-alpha.2`, phase P3 (couche 3D, `studio-demo` et modèle portés) en `2.0.0-alpha.3`, phase P4 (incrustations et plans sans code) en `2.0.0-alpha.4`, phase P5 (rendu vidéo, `make`, `check`, `doctor`) en `2.0.0-alpha.5`, phase P6 (`tout-est-code`, shaders WGSL) en `2.0.0-alpha.6`, phase P7 (serveur de l'interface, aperçu rendu par le serveur) en `2.0.0-alpha.7`, phase P8 (interface web en Leptos) en `2.0.0-alpha.8`, phase P9 (assistant) en `2.0.0-alpha.9`, partie interne de la bascule P10 (installation, paquet ; l'outil s'appelle désormais Chronophone, commande `chronophone`, ADR 0023) dans `main` (voir `CHANGELOG.md`) ; mesures et prototypes de P0 en attente de la machine de référence. Écarts et rattrapage : `docs/parity-backlog.md`.

|                      |                                                                          |
| -------------------- | ------------------------------------------------------------------------ |
| Statut               | proposition révisée : décisions D1 à D8 prises le 2026-11-26             |
| Rédigé le            | 2026-11-26                                                               |
| Version de référence | 1.8.1 (TypeScript + Python), gelée comme **oracle** de parité            |
| Version cible        | 2.0.0 (binaire Rust unique `studio`, scènes en Rust)                     |
| Machine de référence | Arch Linux, AMD Ryzen Renoir, GPU Radeon intégré, Mesa (RADV / radeonsi) |

Ce document est un plan, pas une implémentation : aucun code du studio n'est modifié par lui. Il fixe ce que « ISO fonctionnel » veut dire, inventorie tout ce qui doit être porté, choisit l'architecture cible et découpe la migration en phases vérifiables.

## Sommaire

1. [Résumé](#1-résumé)
2. [Objectif et définition de la parité](#2-objectif-et-définition-de-la-parité)
3. [Inventaire et matrice de parité](#3-inventaire-et-matrice-de-parité)
4. [Les scènes en Rust](#4-les-scènes-en-rust)
5. [Architecture cible](#5-architecture-cible)
6. [Choix techniques argumentés](#6-choix-techniques-argumentés)
7. [Phases](#7-phases)
8. [Non-régression](#8-non-régression)
9. [Performances](#9-performances)
10. [Risques](#10-risques)
11. [Décisions](#11-décisions)
12. [Qualité, documentation, historisation](#12-qualité-documentation-historisation)
13. [Annexes](#13-annexes)

## 1. Résumé

- **Tout est en Rust, scènes comprises.** Un binaire `studio` remplace la CLI Node, le paquet Python, Playwright, Chromium et three.js. Restent comme dépendances système : **ffmpeg** (H.264 / AAC, loudnorm, découpe des vidéos) et **Mesa** (pilote GPU), plus la **chaîne Rust** (`rustup`) pour compiler les scènes.
- **Une scène est du Rust compilé en bibliothèque native** (`cdylib`) et chargée par le studio (décision D7). Performance native et rechargement après compilation ; la frontière avec le studio est une ABI C versionnée (`chronophone-scene-abi`), et le déterminisme est imposé par des règles de compilation vérifiées à chaque `studio build` (pas de `unsafe`, pas d'horloge, de hasard, de fichiers, de réseau ni de dépendance hors du SDK). Le SDK `chronophone-scene` reprend l'API actuelle (`defineScene`, contexte, `FrameInfo`, utilitaires) et un sous-ensemble de three.js (scène, géométries, matériaux) avec les mêmes noms et les mêmes algorithmes, pour un portage mécanique.
- **Moteur de rendu natif `chronophone-gfx` sur `wgpu`** (Vulkan RADV sans écran ; repli OpenGL ES, puis lavapipe en logiciel). Il reproduit ce que les scènes utilisent de three.js : matériaux Basic, Lambert, Standard, lignes, points, sprites, instances, brouillard, transparence et ordre de rendu, bloom, ACES, MSAA.
- **Seuls deux projets sont portés** (décision D8) : la présentation du studio (`studio-demo`, 9 fichiers) et `tout-est-code` (13 fichiers, dont le seul `ShaderMaterial` du corpus), avec le modèle `templates/capsule`. Chaque scène est validée image par image contre l'oracle TS. Les autres projets ne sont pas portés ; leurs fichiers hors scènes servent encore au corpus de parité des étapes sans rendu.
- **L'interface web passe aussi en Rust** : front-end Leptos compilé en WebAssembly, types du contrat partagés avec le serveur dans un même crate.
- **L'assistant écrit des scènes Rust**, vérifiées par `cargo` (diagnostics JSON renvoyés au modèle) ; le format des propositions ne change pas.
- **La migration se fait dans un nouveau dépôt, dans un dossier à part** (`/Projets/videos/studio-rs`, renommé `/Projets/videos/chronophone` à la bascule), pendant que la version TypeScript continue d'évoluer : la cible de parité est la dernière version TS publiée, et chaque phase rattrape ce qui a changé depuis.
- **Les fichiers d'un projet restent compatibles** (`capsule.json`, `voice/` et son manifeste, `timeline.json`, `mix.json`) : les voix déjà payées restent en cache, et les deux outils travaillent sur le même projet pendant la migration. Le cache de rendu est invalidé une fois. Seul le dossier `scenes/` change de langage.
- **Migration en 11 phases** (P0 à P10), chacune livrable et vérifiée par une suite de parité boîte noire qui tourne contre l'oracle puis contre le binaire Rust. La phase 0 (mesures de référence, prototypes go / no-go) précède tout engagement.

## 2. Objectif et définition de la parité

**Objectif.** À la sortie de la dernière phase, tout ce que fait le studio 1.8.1 se fait avec le binaire Rust : mêmes commandes, options, sorties `--json`, codes de sortie, fichiers produits et écrans, sur les deux projets portés (`studio-demo`, `tout-est-code`) et sur tout nouveau projet.

« ISO » se décline par type d'artefact :

| Niveau             | Signification                                          | S'applique à                                                                                                                                                                  |
| ------------------ | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Octet**          | fichier identique octet pour octet                     | `timeline.json`, `voice/manifest.json`, capsule écrite par `new` / `short` / l'interface, JSON Schema, `--json` (hors champs volatils : durées mesurées, chemins temporaires) |
| **Sémantique**     | même contenu, représentation libre                     | messages d'erreur (même chemin JSON, même sens, en français), journal, aide, événements SSE                                                                                   |
| **Numérique**      | écart borné                                            | audio : ≤ 1 LSB en 16 bits avant loudnorm, niveaux par segment à ±0,1 dB                                                                                                      |
| **Perceptuel**     | écart visuel sous un seuil calibré, puis revue humaine | images 3D de chaque scène portée, incrustations, vidéos (section 8)                                                                                                           |
| **Comportemental** | même effet observable                                  | cache, reprise après Ctrl+C, annulation, file de tâches, surveillance des fichiers                                                                                            |

Le changement de langage des scènes est le seul écart de contrat assumé ; tout le reste (format de projet, commandes, interface) est identique.

**Non-objectifs** (possibles après 2.0.0) : nouvelles fonctionnalités, changement volontaire du rendu, Windows et macOS.

**Pas de gel.** La version TypeScript continue d'évoluer pendant la migration (décision D5). La cible de parité est donc **mobile** : chaque phase vise la dernière version TS publiée au début de la phase (`v1.x` étiquetée), et les changements publiés depuis sont rattrapés avant la sortie de la phase suivante (8.4). La bascule (P10) vise la dernière version TS du moment.

## 3. Inventaire et matrice de parité

Inventaire fait sur le dépôt local du 2026-11-26 (version 1.8.1) ; il est tenu à jour à chaque version TS (8.4). Volume à porter :

| Partie                                                        | Lignes                         | Langage     | Devient                                                                                                        |
| ------------------------------------------------------------- | ------------------------------ | ----------- | -------------------------------------------------------------------------------------------------------------- |
| `packages/runtime/src` (moteur navigateur)                    | 2 228                          | TS + CSS    | SDK de scène (`chronophone-scene`), moteur de rendu (`chronophone-gfx`), incrustations (`chronophone-overlay`) |
| three.js 0.160 (partie utilisée, annexe A)                    | ~70 classes                    | JS          | sous-ensemble porté dans `chronophone-scene` et `chronophone-gfx`                                              |
| `packages/cli/src/core` + `commands`                          | 3 846                          | TS          | Rust                                                                                                           |
| `packages/cli/src/ai` (assistant)                             | 2 071                          | TS          | Rust, prompts réécrits pour des scènes Rust                                                                    |
| `packages/cli/src/ui` (serveur)                               | 752                            | TS          | Rust                                                                                                           |
| `packages/ui/src` (front-end)                                 | 6 222                          | TSX + CSS   | Rust (Leptos, wasm) ; feuilles de style CSS reprises telles quelles                                            |
| `packages/audio/src`                                          | 652                            | Python      | Rust                                                                                                           |
| Tests                                                         | 1 297                          | TS + Python | portés en Rust, cas repris comme données                                                                       |
| Scènes des projets conservés (`studio-demo`, `tout-est-code`) | 22 fichiers (sur 181 au total) | TS          | Rust ; les 13 autres projets ne sont pas portés (D8)                                                           |
| Modèle `templates/capsule/scenes`                             | 4 fichiers                     | TS          | Rust                                                                                                           |

La colonne **Phase** renvoie à la section 7 ; **Niveau** à la section 2.

### 3.1 Commandes et contrat de la CLI

| Fonctionnalité                                                                                                                   | Aujourd'hui                                    | Cible Rust                                                                      | Niveau                                                                               | Phase  |
| -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------ |
| `studio new <nom> [--title] [--dir] [--vertical]`                                                                                | `scaffold.ts`, modèle `templates/capsule`      | `chronophone-core::scaffold` ; modèle avec scènes Rust et son `Cargo.toml`      | octet (capsule écrite)                                                               | P1, P3 |
| `studio short <projet> [--segments] [--name] [--title] [--dir]`, liste sans `--segments`, alerte > 60 s, copie des voix choisies | `short.ts`                                     | `chronophone-core::short` (copie aussi le crate de scènes)                      | octet (capsule, manifeste)                                                           | P1     |
| `studio projects`                                                                                                                | `status.ts::listProjects`                      | `chronophone-core::status`                                                      | octet (`--json`)                                                                     | P1     |
| `studio status <projet>` : `fresh/stale/missing` par étape, rendus, cache, `next`                                                | `status.ts`                                    | `chronophone-core::status`                                                      | octet (`--json`), sémantique (texte)                                                 | P1     |
| `studio voices [--lang] [--query] [--n]` (Fish Audio, sans clé)                                                                  | `tts.ts::searchVoices`                         | `chronophone-tts::fish`                                                         | sémantique                                                                           | P1     |
| `studio tts <projet> [--only] [--force] [--check]`                                                                               | `tts.ts`                                       | `chronophone-tts`                                                               | octet (manifeste, clips)                                                             | P1     |
| `studio voicecheck <projet>`                                                                                                     | `pitch.py`                                     | `chronophone-audio::pitch`                                                      | numérique (f0 ±0,5 Hz), même verdict (atteint en alpha.2)                            | P2     |
| `studio timeline <projet> [--estimate]`                                                                                          | `timeline.ts`, `steps.ts`                      | `chronophone-core::timeline`                                                    | octet                                                                                | P1     |
| `studio music <projet> [--no-voice]`                                                                                             | `audio.ts` → Python                            | `chronophone-audio`                                                             | numérique (identique à l'échantillon en alpha.2)                                     | P2     |
| `studio stills <projet> [t…] [--gpu]`                                                                                            | `stills.ts`                                    | `chronophone-render::stills`                                                    | perceptuel (images), octet (géométrie de la planche)                                 | P3, P4 |
| `studio preview <projet> [--port 8124]`                                                                                          | `preview.ts` (esbuild watch, rechargement SSE) | `chronophone-server::preview` (5.6)                                             | comportemental                                                                       | P7     |
| `studio render <projet> [--draft] [--only] [-j] [--gpu] [--codec] [--chunk-frames] [-o]`                                         | `render.ts`, `render-workers.ts`               | `chronophone-render`                                                            | perceptuel + comportemental                                                          | P5     |
| `studio make <projet> [options de render]`                                                                                       | `actions.ts`                                   | `chronophone-core::actions` (compile les scènes avant le rendu)                 | comportemental                                                                       | P5     |
| `studio check <video> t…`                                                                                                        | `stills.ts::checkVideo`                        | `chronophone-render::check`                                                     | octet (géométrie), perceptuel                                                        | P5     |
| `studio clean <projet>`                                                                                                          | `misc.ts`                                      | `chronophone-cli` (vide aussi la cible de compilation du projet)                | comportemental                                                                       | P1     |
| `studio schema`                                                                                                                  | `z.toJSONSchema`                               | générateur du schéma maison (ADR 0012)                                          | octet (atteint en alpha.1)                                                           | P1     |
| `studio doctor [--refresh-gpu]`                                                                                                  | `doctor.ts`                                    | ffmpeg, encodeurs, adaptateurs `wgpu`, `rustup` et cible wasm, cache `gpu.json` | sémantique (Node, Chromium, Python sans objet)                                       | P5     |
| `studio ui [--port 8123] [--host]`                                                                                               | `ui/server.ts`                                 | `chronophone-server`                                                            | comportemental                                                                       | P7     |
| `studio help [commande]`, `--help`, `-h`                                                                                         | `main.ts`                                      | analyseur compatible `parseArgs` (ADR 0011), textes repris                      | octet (atteint en alpha.1)                                                           | P1     |
| `--json` partout, `{"error": …}` en échec, stdout réservé au JSON                                                                | `main.ts`                                      | `chronophone-cli::output`                                                       | octet (structure)                                                                    | P1     |
| `--verbose` / `-v`, `STUDIO_DEBUG=1`, `NO_COLOR`                                                                                 | `log.ts`                                       | `tracing` + abonné maison                                                       | sémantique                                                                           | P1     |
| Codes 0 / 1 / 130 ; Ctrl+C arrêt propre, second Ctrl+C immédiat ; SIGTERM idem                                                   | `main.ts`                                      | `tokio::signal` + `CancellationToken`                                           | comportemental                                                                       | P1     |
| Résolution d'un projet : chemin, `$STUDIO_PROJECTS/<nom>`, `./projects/<nom>`                                                    | `project.ts`                                   | `chronophone-core::project`                                                     | comportemental                                                                       | P1     |
| Progression hors terminal toutes les 10 s, débit, ETA                                                                            | `log.ts`, `render-workers.ts`                  | `chronophone-core::events`                                                      | sémantique                                                                           | P1, P5 |
| Nouvelle : `studio build <projet>` (compile les scènes, diagnostics)                                                             | `tsc` / esbuild implicites                     | `chronophone-scenes::build`                                                     | sans équivalent direct ; `make`, `render`, `stills`, `preview` l'appellent eux-mêmes | P3     |

### 3.2 Fichiers et compatibilité

| Fichier                               | Rôle                                 | Exigence                                                                                                                     | Point d'attention                                                                             |
| ------------------------------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `capsule.json`                        | source de vérité                     | lu tel quel ; réécrit avec l'ordre des clés et l'indentation de `JSON.stringify(x, null, 2)`                                 | `serde_json` avec `preserve_order` ; nombres au format JavaScript (`1`, pas `1.0`) : `ryu-js` |
| `voice/<id>.pcm`                      | clips s16le mono 44,1 kHz            | inchangés, jamais régénérés par la migration                                                                                 | appels payants                                                                                |
| `voice/manifest.json`                 | `sha256(modèle, voix, texte)`, durée | **octet** ; chaque partie suivie de `\0` (`util.ts::sha256`) ; durée au millième ; indentation 1                             | sinon toutes les voix paraissent périmées                                                     |
| `.studio/timeline.json`               | timeline                             | **octet** : clés `id, mood, label, key, text, visual?, dur, t0, voice, t1`, arrondi `Math.round(x*1000)/1000`, indentation 1 | `status` la compare ; `mix.json` hache son contenu brut                                       |
| `.studio/audio/mix.json`              | empreinte des entrées du mixage      | **octet** (`mixInputs`)                                                                                                      | sinon la musique paraît à refaire                                                             |
| `.studio/audio/*.wav`                 | pistes                               | numérique                                                                                                                    |                                                                                               |
| `.studio/chunks/<qualité>/<clé>.mp4`  | cache de rendu                       | **invalidé une fois** (`PIPELINE_VERSION` 2 → 3)                                                                             | même logique de clé ensuite                                                                   |
| `.studio/frames/<clé>/`               | images des extraits vidéo            | réutilisable (même clé)                                                                                                      |                                                                                               |
| `.studio/assistant/undo/<id>.json`    | annulation                           | même format                                                                                                                  | contient désormais des fichiers `.rs`                                                         |
| `.studio/bundle/`, `.studio/preview/` | bundles esbuild                      | disparaissent                                                                                                                | remplacés par `.studio/build/` (module wasm, empreintes)                                      |
| `scenes/*.ts`                         | scènes                               | **remplacées** par `scenes/*.rs` + `scenes/Cargo.toml`                                                                       | portage, section 4.4                                                                          |
| `~/.cache/studio-video/gpu.json`      | détection GPU                        | nouveau contenu (adaptateur `wgpu`), même rôle                                                                               |                                                                                               |
| `out/<Titre>[_brouillon][_ids].mp4`   | livrables                            | même nommage (`outputName`)                                                                                                  |                                                                                               |
| `schemas/capsule.schema.json`         | complétion                           | même schéma                                                                                                                  |                                                                                               |

### 3.3 Schéma de `capsule.json`

Tout le schéma zod (`core/config.ts`) passe en types `serde` avec valeurs par défaut, plus une validation qui produit **les mêmes chemins JSON et des messages français équivalents**.

| Bloc         | Champs (défauts)                                                                                                                                                                          | Règles                                                 |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| racine       | `title` (requis), `kicker`, `credits` (HTML), `closingLine`, `language` (`fr`), `$schema`                                                                                                 | `segments` ≥ 1 ; ids uniques ; `width`, `height` pairs |
| `format`     | `width` 1920, `height` 1080, `fps` 30 (1-120), `pixelRatio` 1,5                                                                                                                           | portrait si `height > width` ; `layoutOf` = taille CSS |
| `look`       | `background` `#01030a`, `accent` `#ffb35c`, `fogDensity` 0,015, `bloom` 0,9, `exposure` 1,1, `msaa` 4 (0-8)                                                                               | `#rrggbb`                                              |
| `voice`      | `model` `fish-audio/s2.1-pro-free:free`, `voice?`, `concurrency` 3 (1-16), `credit`                                                                                                       | alerte Fish Audio sans voix fixe                       |
| `timing`     | `introLead` 3,2, `lead` 0,9, `tail` 1,1, `outroTail` 1,8, `credits` 6, `readingSpeed` 15                                                                                                  | vertical : `SHORT_TIMING`                              |
| `music`      | `enabled`, `root` 50 (24-84), `major`, `gain` 0,55, `duck` 0,55, `seed` 7                                                                                                                 |                                                        |
| `subtitles`  | `style` `auto` / `line` / `words`                                                                                                                                                         | `auto` = `words` en portrait                           |
| `segments[]` | `id` (`^[a-z0-9][a-z0-9_-]*$`, `credits` réservé), `mood` (10, défaut `calm`), `label`, `key` (HTML), `text` (requis), `visual?`                                                          |                                                        |
| `visual`     | `image` (`src`, `motion` ×7, `focus`, `fit`, `dim`, `caption`, `credit`), `video` (`start`, `loop`…), `title`, `quote`, `stat`, `list` (≤ 7), `chart` (`bar`/`line`, ≤ 12), `dates` (≤ 6) | `src` dans `media/`, sans `..`                         |

Les blocs absents reçoivent leurs défauts (`prefault({})`), les clés inconnues sont acceptées. Un corpus de capsules invalides (une par règle) fixe les messages attendus.

### 3.4 API des scènes : ce que le SDK Rust doit offrir

Tout ce que les scènes utilisent aujourd'hui a son équivalent dans `chronophone-scene` (section 4.2) :

- `defineScene(id, build)` et `defineCapsule({ setup, everyFrame, scenes, creditsScene, fonts })`.
- Contexte de construction : `group`, `camera` (perspective 45°, 45° horizontaux en portrait), `portrait`, `layout`, `bloom` (rayon 0,6, seuil 0,55), `fog` (exponentiel), `background`, `scene`, `rng` (graine = id), `timeline`, `segment(id)`. Accès direct au `renderer` : remplacé par les réglages explicites qu'il servait à changer.
- Image : `u`, `len`, `t`, `voiceAt`, `seg` ; sous le générique, `u` continue au-delà de `len` sur `creditsScene` (défaut : dernier segment parlé ayant une scène ou un plan).
- Remise à zéro avant chaque image de `bloom.strength`, `fog.density`, `fog.color`, `background` ; repli sans scène (dérive de caméra), fond de poussière derrière un plan non opaque.
- Chaîne de rendu : ACES filmique, `exposure`, cible flottante 16 bits avec MSAA `look.msaa` (0 en logiciel), bloom, sortie sRGB.
- Utilitaires, **bit pour bit** pour le hasard : `clamp`, `lerp`, `smooth`, `hashString`, `createRng`, `randomTable` ; et `makePoints`, `pointsMaterial`, `dotTexture`, `starfield`, `samplePoints` (dessin 2D → nuage de points), `drawLines`, `circleSegments`, `textSprite`, `splitSubtitles`, `splitWordCues`.
- Imports entre projets (deux cas dans le corpus TS) : dépendances de chemin entre crates si un projet porté en a besoin.
- Sous-ensemble de three.js réellement utilisé (annexe A) : environ 70 classes, un `ShaderMaterial` (une scène), du dessin 2D dans 56 fichiers (`fillRect`, `fillText`, `measureText`, chemins, `arc`, `roundRect`, `createLinearGradient`, `getImageData`), `CanvasTexture`, `DataTexture`, un `TextureLoader`.

### 3.5 Incrustations et plans sans code

Aujourd'hui en DOM + CSS (`overlays.ts`, `visuals.ts`, `subtitles.ts`, `styles.css` de 797 lignes). Tout passe en Rust (5.5) avec **les mêmes mises en page, horaires et fondus** :

| Élément                                                  | Comportement à reproduire                                                                                                                                        |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Carton de titre                                          | `kicker`, `title`, fondus sur l'amorce                                                                                                                           |
| Chapitre (`label`) et titre (`key`)                      | en haut à gauche, fondu `smooth(a, a+0,4)` ; HTML limité à `<small>`, `<b>`, `<i>`, `<br>` (seules balises du corpus) ; masqué pour les plans `title` et `quote` |
| Sous-titres `line`                                       | `splitSubtitles` : phrases réparties sur la voix, en bas                                                                                                         |
| Sous-titres `words`                                      | `splitWordCues` : 4 mots au plus, mot prononcé à l'accent, instants estimés d'après la longueur des mots, aux trois cinquièmes de la hauteur                     |
| Phrase finale, générique                                 | `closingLine` ; `credits` (HTML) ; en portrait, le plan du dernier segment s'efface en 0,6 s                                                                     |
| Fondu au noir entre segments, vignette                   | « dip », dégradé radial                                                                                                                                          |
| Plan `image`                                             | Ken Burns (7 mouvements, `focus`), `cover` / `contain` sur copie floutée (`blur(28px) brightness(0.5)`), `dim`, légende, crédit                                  |
| Plan `video`                                             | image n à n/fps depuis `.studio/frames`, boucle                                                                                                                  |
| Plans `title`, `quote`, `stat`, `list`, `chart`, `dates` | mises en page horizontale et verticale (720×1280 px CSS, marges des applications ~100 px haut, ~280 px bas)                                                      |
| Effets                                                   | ombres de texte floues, halos, `drop-shadow`, dégradés, `color-mix`, coins arrondis, opacités, transformations                                                   |
| Polices                                                  | Space Grotesk, JetBrains Mono (OFL), embarquées                                                                                                                  |

### 3.6 Rendu et cache

| Fonctionnalité                                                                                                                                                                                      | Exigence                                                                                                                                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Morceaux ≤ `--chunk-frames` (90), jamais à cheval sur deux segments, tailles équilibrées                                                                                                            | octet (`planChunks`)                                                                                                                          |
| Image i = instant i/fps ; `round(durée × fps)` images ; première image d'un segment `ceil(t·fps − 1e-6)`                                                                                            | octet                                                                                                                                         |
| Clé de cache : version du pipeline, bornes, données du segment (générique : segment source inclus), réglages de sortie, empreinte du code partagé, empreinte du code de la scène, empreinte du plan | comportemental : modifier `scenes/x.rs` ne re-rend que `x` ; modifier `shared.rs` re-rend les scènes qui s'en servent ; un titre re-rend tout |
| File partagée, plus longs morceaux d'abord ; workers = moitié des threads (max 8) par défaut                                                                                                        | comportemental                                                                                                                                |
| `*.part.mp4` puis renommage ; reprise ; première erreur = arrêt de tous                                                                                                                             | comportemental                                                                                                                                |
| Concat `-c copy`, AAC 192 k, `-shortest`, `+faststart` ; `--only` contigu garde sa tranche de son                                                                                                   | ffprobe identique                                                                                                                             |
| Élagage au dernier rendu complet                                                                                                                                                                    | comportemental                                                                                                                                |
| Final CRF 16 `medium`, brouillon 2/3 CRF 23 `veryfast` ; BT.709, plage TV, yuv420p                                                                                                                  | octet (paramètres)                                                                                                                            |
| `x264`, `vaapi` (`/dev/dri/renderD128`), `nvenc`                                                                                                                                                    | comportemental                                                                                                                                |
| `--gpu auto / gpu / cpu` ; MSAA coupé en logiciel                                                                                                                                                   | comportemental                                                                                                                                |
| Panique ou erreur d'une scène remontée avec le segment et la pile ; média manquant : échec du rendu, l'aperçu l'écarte                                                                              | sémantique                                                                                                                                    |
| Planche : 2 × 640×360 (16:9) ou 4 × 360×640 (9:16), une image au milieu de la voix de chaque segment                                                                                                | octet (géométrie)                                                                                                                             |

### 3.7 Audio

| Fonctionnalité                                                                                                                | Exigence                                                                                                           |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `Synth` (pads, progressions, arpèges, cordes pincées et cloches en cache par hauteur, sub, riser, boom, kick, tick), 44,1 kHz | numérique                                                                                                          |
| 10 ambiances, regroupement des segments de même ambiance sauf `intro` et `explosion`                                          | octet (blocs), numérique (signal)                                                                                  |
| Hasard `np.random.default_rng(seed)` : `random()`, `standard_normal()`                                                        | **bit pour bit** : port de `SeedSequence`, PCG64 (XSL-RR 128/64), ziggurat de numpy, validé sur des vecteurs numpy |
| Passe-bas et réverbération par FFT, pré-délai 20 ms, fondu 2,5 s                                                              | numérique                                                                                                          |
| Placement des voix, side-chain (moyenne glissante 0,25 s, centile 90)                                                         | numérique                                                                                                          |
| `loudnorm=I=-16:TP=-1.5:LRA=11`, 48 kHz                                                                                       | ffmpeg conservé                                                                                                    |
| Rapport de niveaux par segment                                                                                                | ±0,1 dB                                                                                                            |
| Contrôle de voix : f0 médiane par autocorrélation FFT, tolérance 30 %                                                         | même verdict                                                                                                       |

### 3.8 Voix

| Fonctionnalité                                                                                     | Exigence          |
| -------------------------------------------------------------------------------------------------- | ----------------- |
| `POST …/api/v1/audio/speech`, `response_format: pcm`, `voice` si fixée, `concurrency` en parallèle | comportemental    |
| Cache par hachage ; `--only`, `--force` ; clips finis gardés en cas d'échec ou d'annulation        | octet (manifeste) |
| 5 essais, attente exponentielle ; 400-404 fatals ; délai 180 s ; JSON au lieu d'audio = erreur     | comportemental    |
| Fréquence lue dans `content-type`, rééchantillonnage vers 44,1 kHz                                 | ffmpeg conservé   |
| Clé `OPENROUTER_API_KEY` / `OR_KEY` / `key_or`, jamais écrite ni envoyée au navigateur             | comportemental    |
| Recherche Fish Audio                                                                               | sémantique        |

### 3.9 Interface web et serveur

| Fonctionnalité                                                                                                                                                                           | Exigence                                                                                                                                                 |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Routes `events` (SSE), `projects`, `projects/:name`, `…/capsule`, `…/media` (≤ 512 Mo), `…/jobs`, `jobs`, `doctor`, `voices`, `…/scenes/…`, `ai/:name`, `/files/…` (Range), `/preview/…` | octet (JSON), comportemental                                                                                                                             |
| Contrat typé partagé (`protocol.ts`)                                                                                                                                                     | crate `chronophone-protocol` partagé par le serveur et le front-end : un changement d'un côté casse la compilation de l'autre                            |
| File de tâches, annulation, journal par tâche, `log` / `progress`                                                                                                                        | comportemental                                                                                                                                           |
| Clips PCM servis en WAV, vidéos avec `Range`                                                                                                                                             | octet                                                                                                                                                    |
| Surveillance des projets, bandeau de conflit                                                                                                                                             | comportemental (inclut `scenes/*.rs`)                                                                                                                    |
| Sécurité : 127.0.0.1, refus des autres hôtes (rebinding DNS) et des écritures d'une autre origine, `/files` limité aux livrables, `--host 0.0.0.0` avec avertissement                    | tests dédiés                                                                                                                                             |
| Front-end (Preact aujourd'hui)                                                                                                                                                           | réécrit en Leptos à l'identique : 5 étapes, éditeur, plans sans code, import de médias, réglages, lecteurs, planche, journal, assistant (5.7) ; même CSS |

### 3.10 Assistant

| Fonctionnalité                                                                                                                                                                              | Exigence                                                                                  |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Chat OpenRouter en flux, événements typés, coupure à la fermeture                                                                                                                           | comportemental                                                                            |
| Prompt : instructions fixes en cache (`cache_control`), projet compact, 12 derniers messages, code des scènes visées (3 au plus), règles du vertical                                        | même structure ; **documentation et exemples de scène réécrits pour le SDK Rust**         |
| Blocs `studio-edits`, `scene:<id>`, `scene-patch:<id>`, noms approchés                                                                                                                      | même format ; un bloc `rs` / `rust` contenant `define_scene!` est reconnu comme une scène |
| Réparation JSON, normalisation des opérations                                                                                                                                               | octet (corpus de tests)                                                                   |
| Vérification : capsule + schéma, scène déclarée avec le bon id, **compilation et typage par `cargo check`** (diagnostics JSON), 2 tours de correction, partie valide gardée, `plan.dropped` | comportemental ; nombre de tours réévalué en P9                                           |
| Application vérifiée, écriture des scènes et de `scenes/lib.rs` avant la capsule, annulation persistante                                                                                    | comportemental                                                                            |
| Pannes, recherche web (OpenRouter, Brave, Tavily), modèles, `STUDIO_AI_MODEL`, `OPENROUTER_BASE_URL`                                                                                        | comportemental                                                                            |

### 3.11 Variables d'environnement

Gardées : `OPENROUTER_API_KEY` (et alias), `STUDIO_AI_MODEL`, `OPENROUTER_BASE_URL`, `BRAVE_API_KEY`, `BRAVE_SEARCH_API_KEY`, `TAVILY_API_KEY`, `BRAVE_SEARCH_URL`, `TAVILY_SEARCH_URL`, `STUDIO_PROJECTS`, `STUDIO_HOME`, `STUDIO_DEBUG`, `NO_COLOR`, `XDG_CACHE_HOME`. Sans objet (avertissement si définies) : `CHROME_PATH`, `STUDIO_PYTHON`. Nouvelles si la phase 0 les justifie : `STUDIO_GPU_BACKEND` (`vulkan`, `gl`), `CARGO_TARGET_DIR` respecté pour la compilation des scènes.

### 3.12 Outillage des auteurs de scènes

| Aujourd'hui                                                            | Cible                                                                                                                                                                                                                                                                                                                                          |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Types `@studio/runtime` et `@types/three`, `tsc` sur `projects/`       | crate `chronophone-scene` documenté (rustdoc), `rust-analyzer` dans l'éditeur, `studio build`                                                                                                                                                                                                                                                  |
| ESLint : pas de `Math.random`, `Date.now`, `setTimeout` dans `scenes/` | `studio build` impose `#![forbid(unsafe_code)]`, un `clippy.toml` généré avec `disallowed-methods` / `disallowed-types` (`Instant::now`, `SystemTime`, `std::fs`, `std::net`, `std::env`, `std::thread`, générateurs aléatoires) et refuse toute dépendance autre que `chronophone-scene` dans `scenes/Cargo.toml` ; le hasard passe par `rng` |
| Prettier ignore les projets des utilisateurs                           | `rustfmt` jamais appliqué automatiquement aux projets des utilisateurs (reformater une scène changerait son empreinte si l'empreinte suivait le texte : elle suit le code compilé, voir 4.3)                                                                                                                                                   |

## 4. Les scènes en Rust

### 4.1 Comment une scène est chargée

| Option                                            | Principe                                                                                                          | Déterminisme                                                                                                  | Isolation                                                                                                                                                                                                                                                      | Recharge                                                                                                                                    | Verdict                                                                                   |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| WebAssembly (`wasmtime`)                          | chaque projet compile ses scènes en module `wasm32` ; l'hôte l'instancie par worker                               | garanti par construction                                                                                      | forte : une panique ou une boucle n'arrête que le rendu en cours                                                                                                                                                                                               | nouveau module chargé sans redémarrer                                                                                                       | écartée par D7 ; aurait aussi permis l'aperçu dans le navigateur                          |
| **Bibliothèque native (`cdylib` + `libloading`)** | chaque projet compile ses scènes en `.so` ; l'hôte la charge une fois, chaque worker construit sa propre instance | règles de compilation vérifiées par `studio build` (3.12) ; flottants natifs, identiques sur une même machine | paniques rattrapées à la frontière (`catch_unwind`, `panic = "unwind"`) ; pas de `unsafe` dans les scènes ; une boucle infinie est détectée par un chien de garde par worker, qui arrête le rendu (le processus se termine proprement, pas seulement la scène) | chaque compilation produit un fichier au nom unique, chargé à côté de l'ancien ; l'ancien est déchargé quand plus aucun worker ne l'utilise | **retenue (D7)**                                                                          |
| Compilation dans le binaire                       | scènes liées au `studio`                                                                                          | idem                                                                                                          | aucune                                                                                                                                                                                                                                                         | recompiler le studio à chaque modification                                                                                                  | écartée                                                                                   |
| Langage de script embarqué (Rhai, Lua)            | scènes interprétées                                                                                               | possible                                                                                                      | bonne                                                                                                                                                                                                                                                          | immédiate                                                                                                                                   | écartée : ce ne serait plus du Rust, et trop lent pour des milliers d'instances par image |

**ABI.** L'ABI Rust n'est pas stable entre versions du compilateur : la frontière est donc en C (`extern "C"`, types `#[repr(C)]` de `chronophone-scene-abi`), avec trois points d'entrée (`chronophone_abi_version`, `chronophone_new`, `chronophone_frame`) ; le reste du SDK est compilé dans la bibliothèque. Une version d'ABI différente est refusée avec un message qui dit de recompiler (`chronophone build`). Le studio et les scènes doivent seulement s'accorder sur la version d'ABI, pas sur le compilateur.

### 4.2 SDK `chronophone-scene`

Le SDK reprend l'API actuelle presque mot pour mot, pour que le portage soit mécanique et que l'assistant retrouve ses repères :

```rust
// scenes/regard.rs
use chronophone_scene::prelude::*;
use crate::shared::build_panopticon;

define_scene!("regard", |ctx| {
    // 1. construction : une seule fois
    let mut pan = build_panopticon(&mut ctx.group);

    // 2. mise à jour : à chaque image, fonction pure du temps
    move |f: &Frame, w: &mut World| {
        pan.pose(w, Pose { phi: -1.15 + f.u * 0.42 });
        w.camera.position.set(0.0, 4.4, lerp(6.6, 5.4, smooth(0.0, f.len, f.u)));
        w.camera.look_at(-1.5, 4.8, 0.0);
        w.bloom.strength = 0.9;
    }
});
```

```rust
// scenes/lib.rs (remplace scenes/index.ts)
chronophone_scene::capsule! {
    fonts: ["600 64px \"Space Grotesk\""],
    setup: shared::setup,
    every_frame: shared::every_frame,
    scenes: [intro, bentham, regard /* … */],
    credits_scene: "outro",
}
```

- **Graphe de scène et mathématiques** : `Object3D`, `Group`, `Mesh`, `InstancedMesh`, `Line`, `LineSegments`, `Points`, `Sprite`, lumières (`Ambient`, `Directional`, `Point`, `Hemisphere`), `PerspectiveCamera` ; `glam` pour les vecteurs, matrices, quaternions, couleurs. Les noms et les conventions (ordre de rotation XYZ, `look_at`, `scale`, `visible`, `render_order`) sont ceux de three.js.
- **Géométries** : `BufferGeometry` et attributs, et les générateurs utilisés (`Sphere`, `Box`, `Cylinder`, `Plane`, `Ring`, `Cone`, `Torus`, `TorusKnot`, `Circle`, `Icosahedron`, `Octahedron`, `Shape`, `Tube`, `Edges`, `Wireframe`, courbes `CatmullRom` et `QuadraticBezier`, `GridHelper`), **portés des algorithmes de three.js** (MIT) pour produire les mêmes sommets dans le même ordre.
- **Matériaux** : `MeshBasic`, `MeshLambert`, `MeshStandard`, `LineBasic`, `Points`, `Sprite`, et `ShaderMaterial` en WGSL (le seul shader du corpus est réécrit) ; propriétés `color`, `opacity`, `transparent`, `blending` (normal, additif), `side`, `depthWrite`, `depthTest`, `map`, `vertexColors`, `size`, `sizeAttenuation`, `fog`.
- **Textures** : `CanvasTexture` (dessin 2D du SDK), `DataTexture`, chargement d'image depuis `media/`, filtres et répétition.
- **Dessin 2D** (`Canvas2d`) : le sous-ensemble utilisé (rectangles, texte avec mesure, chemins, arcs, rectangles arrondis, dégradés linéaires, lecture des pixels), rendu par l'hôte (`vello_cpu` + `parley`) pour un résultat identique sur toutes les machines.
- **Utilitaires** : ceux de 3.4, avec `create_rng`, `hash_string`, `random_table` portés **bit pour bit** depuis `math.ts` (mêmes opérations 32 bits) pour que chaque scène tire les mêmes nombres qu'avant.

**Frontière hôte / bibliothèque.** Le graphe de scène vit dans l'instance de la bibliothèque. À la fin de chaque image, le SDK écrit une liste de rendu compacte (objets visibles, matrices, paramètres de matériau, données d'instances modifiées) que l'hôte lit d'un bloc ; les géométries et textures sont transmises une fois, à la construction, et désignées ensuite par un identifiant. Une image coûte donc un appel de l'hôte vers le module et quelques copies mémoire, pas des milliers d'appels.

### 4.3 Compilation et cache

- Un projet = un crate `scenes/` (`Cargo.toml` généré par `studio new`, qui dépend de `chronophone-scene` par chemin ou par version), compilé en `cdylib`, profil dédié (`opt-level = 2`, `debug = 1` pour des piles lisibles), cible de compilation (`target/`) partagée dans `~/.cache/studio-video/target/` pour réutiliser le SDK déjà compilé entre projets.
- `studio build` lance `cargo build --message-format=json` et traduit les diagnostics en erreurs nommant le fichier et la ligne ; `stills`, `render`, `make`, `preview` et l'assistant l'appellent.
- **Empreintes par scène** (équivalent du graphe d'imports d'esbuild) : `chronophone-scenes` analyse les sources avec `syn` (module de chaque scène, `use crate::…` et `mod` transitifs) pour obtenir la fermeture de fichiers de chaque scène ; l'empreinte hache les fichiers **après normalisation par `syn`** (jetons, sans commentaires ni mise en forme), donc reformater ou commenter une scène ne la re-rend pas. L'empreinte globale couvre `lib.rs`, la version du SDK, le compilateur et les réglages du profil. En cas de doute (macro, `include!`), la scène dépend de tout le crate : l'erreur possible est de re-rendre trop, jamais pas assez.
- Temps de compilation incrémentale d'une scène : objectif < 3 s, mesuré en P0 (S2).

### 4.4 Portage des scènes conservées

- **Périmètre** (D8) : le modèle `templates/capsule` et `studio-demo` (présentation du studio) en P3, `tout-est-code` en P6 (son `ShaderMaterial` est réécrit en WGSL). Les 13 autres projets ne sont pas portés ; `panoptique`, l'exemple publié du studio TS, est donc remplacé dans le nouveau dépôt par l'un des projets portés.
- **Méthode** : traduction assistée (agent Claude, sans appel d'API payante du studio) fichier par fichier, la plupart des constructions se traduisant une pour une grâce à l'API miroir ; un projet est porté entier (`shared.rs`, `lib.rs`, scènes) dans une branche.
- **Validation par scène** : stills aux instants 10 %, 50 % et 90 % de son segment et au générique s'il le prolonge, comparés à l'oracle (couche 3D seule) ; vidéo brouillon côte à côte ; revue du mainteneur pour chaque projet.
- **Coexistence** : tant qu'un projet n'est pas porté, il se rend avec la version TS ; un projet porté garde ses scènes `.ts` dans `scenes-ts/` jusqu'à validation, puis elles sont supprimées.
- **Outillage** : `cargo xtask scene-parity <projet> [<scène>]` produit le rapport d'écarts ; un tableau de suivi (scène, état, écart, revue) vit dans le rapport de parité.

## 5. Architecture cible

### 5.1 Vue d'ensemble

```
                     studio (binaire Rust unique)
 ┌─────────────┐   ┌──────────────────────────────────────────────────────────────────┐
 │ capsule.json│──▶│ chronophone-core : config · timeline · plan · status · short · actions │
 │ scenes/*.rs │   └──────┬──────────────┬──────────────┬───────────────┬─────────────┘
 │ media/      │          │              │              │               │
 │ voice/      │   chronophone-tts     chronophone-audio    chronophone-scenes    chronophone-server ── navigateur
 └─────────────┘   (OpenRouter)   (DSP natif)     (cargo → .so,    (axum, SSE,     (front-end
                                                   empreintes)      aperçu en flux)  Leptos)
                                                       │
                     ┌─────────────────────────────────┴──────────────────────────┐
                     │ chronophone-render : worker × N (un thread chacun)              │
                     │   instance de la bibliothèque de scènes (chronophone-scene)     │
                     │     └─ liste de rendu ─▶ chronophone-gfx (wgpu, device partagé) │
                     │   chronophone-overlay : titres, sous-titres, plans              │
                     │   compositing ─▶ lecture GPU asynchrone ─▶ RGBA / YUV      │
                     └──────────────────────────────┬─────────────────────────────┘
                                                    ▼
                           ffmpeg (processus) : x264 / VAAPI / NVENC, concat, mux AAC
```

### 5.2 Workspace cargo

```
studio/
├── Cargo.toml                 workspace, versions et lints communs
├── rust-toolchain.toml        stable épinglée, édition 2024 ; cible wasm32 pour le front-end
├── crates/
│   ├── chronophone-cli/            binaire `studio` : arguments façon parseArgs (ADR 0011), commandes, --json, signaux, doctor
│   ├── chronophone-core/           projet, capsule (serde, validation et JSON Schema façon zod, ADR 0012), timeline, plan, status,
│   │                          short, scaffold, media, actions, événements, utilitaires (écriture
│   │                          atomique, sha256 compatible, nombres au format JS)
│   ├── chronophone-tts/            OpenRouter speech, manifeste, recherche Fish Audio ; trait Provider
│   ├── chronophone-audio/          synth, moods, mix, pitch ; numpy-rng
│   ├── chronophone-scene/          SDK des scènes (compilé dans la bibliothèque du projet) : graphe de scène, géométries,
│   │                          matériaux, dessin 2D, utilitaires, macros define_scene! / capsule!,
│   │                          sérialisation de la liste de rendu
│   ├── chronophone-scene-abi/      format de la liste de rendu et des appels hôte / module, versionné
│   ├── chronophone-scenes/         côté hôte : compilation cargo, diagnostics, empreintes (syn),
│   │                          règles de déterminisme, chargement (libloading), chien de garde, erreurs de scène
│   ├── chronophone-gfx/            moteur wgpu : matériaux (WGSL), brouillard, transparence, ordre de
│   │                          rendu, MSAA, bloom, ACES, sortie sRGB, textures, lecture des pixels
│   ├── chronophone-canvas2d/       rendu du dessin 2D (vello_cpu + parley)
│   ├── chronophone-overlay/        incrustations et plans : gabarits, texte, effets, sous-titres
│   ├── chronophone-render/         workers, compositing, encodeurs, concat, stills, planche, check
│   ├── studio-media/          ffmpeg / ffprobe (encodage, mux, loudnorm, découpe, probe)
│   ├── chronophone-server/         axum : API, SSE, fichiers (Range), tâches, surveillance (notify),
│   │                          aperçu en flux
│   └── chronophone-ai/             assistant : openrouter, search, prompt, chat, blocks, edits,
│                              normalize, patch, check (cargo check), apply, undo
│   ├── chronophone-protocol/       types de l'API, des événements SSE et de l'assistant, partagés
│   │                          serveur / front-end (serde), compilés en natif et en wasm
│   ├── chronophone-ui/             front-end Leptos (CSR, wasm32), styles CSS repris ; servi depuis le binaire
├── xtask/                     check, schema, types TS, parité, scene-parity, bench, paquets
├── templates/  schemas/  projects/  docs/
```

Règles : `chronophone-core` ne dépend d'aucun crate lourd (wgpu, wasmtime, axum) ; `chronophone-scene` ne dépend que de `glam` et `chronophone-scene-abi` ; `chronophone-cli` et `chronophone-server` sont les seuls à parler à l'utilisateur ; les étapes restent une seule fonction `run_action(projet, type, options, annulation)` appelée par la CLI et la file de tâches.

### 5.3 Moteur de rendu `chronophone-gfx`

- **Backends** : Vulkan (RADV) sans surface d'affichage ; repli OpenGL ES (EGL) ; logiciel : lavapipe (Vulkan) ou llvmpipe (GL), qui remplacent SwiftShader. `--gpu gpu` refuse un adaptateur logiciel, `--gpu cpu` l'impose.
- **Fidélité à three.js** : mêmes équations d'éclairage pour les matériaux portés (ports des shaders de three.js, MIT), même ACES filmique, même brouillard exponentiel, même conversion de couleurs (espace de travail linéaire, sortie sRGB), même **ordre de rendu** (opaques puis transparents triés par profondeur, `render_order`, `depthWrite`), même bloom (`UnrealBloomPass` : chaîne de flous par niveaux, mêmes noyaux et poids). Ce sont les points qui décident de la parité visuelle, chacun a son test d'image de référence.
- **Points et lignes** : WebGPU ne dessine que des points d'un pixel ; les points à taille variable sont des quads instanciés (taille en pixels, atténuation avec la distance comme `PointsMaterial`), les lignes restent d'un pixel comme sous WebGL.
- **Parallélisme** : un `Device` partagé ; chaque worker a ses ressources, ses cibles et ses tampons de lecture ; les soumissions de plusieurs workers s'entrelacent sur la file du GPU.
- **Lecture des pixels** : copie de la cible vers un tampon, lecture asynchrone en double tampon : l'image n+1 se dessine pendant que l'image n part vers ffmpeg. Conversion YUV 4:2:0 BT.709 en compute shader si la mesure de P5 le justifie.

### 5.4 Exécution

- E/S (voix, assistant, serveur) : `tokio`.
- Rendu : N threads système ; chaque worker possède une instance de la bibliothèque de scènes (construite une fois, comme un navigateur par worker aujourd'hui, sans processus ni IPC).
- Encodage : un processus ffmpeg par morceau en cours, entrée `rawvideo`.
- Annulation : `CancellationToken` partout ; chien de garde par worker pour une scène qui boucle ; fermeture ordonnée (encodeurs, puis workers).

### 5.5 Incrustations natives

Chaque élément (titre, ligne de sous-titres, groupe de mots, carton, plan) est mis en page et rasterisé **une fois** (`parley`, `vello_cpu`, flous gaussiens séparables pour ombres et halos), puis composé à chaque image comme une texture avec son opacité et sa transformation. Images des plans (Ken Burns, flou `contain`) et extraits vidéo : quads texturés dans `chronophone-gfx`. Le CSS actuel devient un **jeu fixe de gabarits** (un par élément et par orientation), pas un moteur CSS. HTML de `key` et `credits` : `<small>`, `<b>`, `<i>`, `<br>` ; une autre balise produit un avertissement et s'affiche en texte.

### 5.6 Aperçu

L'aperçu est **rendu par le moteur Rust côté serveur** (décision D4), avec la même bibliothèque de scènes et le même `chronophone-gfx` que le rendu final : la page envoie l'instant voulu sur un WebSocket, le serveur rend l'image (720p, JPEG rapide) et la renvoie ; l'élément `<audio>` du mixage reste l'horloge, la dernière demande remplace les précédentes. L'aperçu est ainsi le rendu par construction. Les scènes étant des bibliothèques natives (D7), elles ne peuvent pas s'exécuter dans le navigateur : c'est la conséquence directe de ce choix. Une modification de scène déclenche `studio build` puis le chargement de la nouvelle bibliothèque (quelques secondes, contre ~100 ms aujourd'hui avec esbuild : c'est le prix des scènes compilées, mesuré en P0). Le composant d'aperçu de `chronophone-ui` affiche le flux ; `studio preview` sert la même page autonome. Cible de latence : < 50 ms en local, mesurée par le prototype S6.

## 6. Choix techniques argumentés

Versions épinglées en phase 0 sur les dernières stables, réévaluées à chaque phase (`cargo outdated`, `cargo deny`).

| Domaine                | Choix                                                                                                                                                                                        | Pourquoi                                                                                                                                                         | Écarté                                                                                                                                                                                                                             |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Outillage              | Rust stable, édition 2024, `clippy` (pedantic, `-D warnings`), `rustfmt`, `cargo-deny`, `cargo-nextest`, `insta`, `proptest`, `criterion`                                                    | standards actuels, même exigence que `npm run check`                                                                                                             |                                                                                                                                                                                                                                    |
| CLI                    | analyseur maison compatible `parseArgs`                                                                                                                                                      | sous-commandes, validation, démarrage instantané                                                                                                                 | `clap`, `argh` (ADR 0011)                                                                                                                                                                                                          |
| Asynchrone             | `tokio`, `tokio-util` (`CancellationToken`)                                                                                                                                                  | écosystème d'axum et reqwest                                                                                                                                     | `async-std` (abandonné)                                                                                                                                                                                                            |
| Journal                | `tracing` + abonné maison                                                                                                                                                                    | événements `log` / `progress` typés                                                                                                                              | `log`                                                                                                                                                                                                                              |
| Configuration          | `serde`, `serde_json` (`preserve_order`), validation maison façon zod (ADR 0012), `ryu-js`                                                                                                   | octets identiques à JavaScript, messages en français maîtrisés                                                                                                   | `validator`, `garde`                                                                                                                                                                                                               |
| Hachage                | `sha2`, séparateur `\0` reproduit                                                                                                                                                            | manifestes compatibles                                                                                                                                           |                                                                                                                                                                                                                                    |
| HTTP                   | `reqwest` (rustls), `eventsource-stream`                                                                                                                                                     | flux SSE, délais, annulation                                                                                                                                     |                                                                                                                                                                                                                                    |
| Rendu 3D               | **`wgpu`** + WGSL, `glam`                                                                                                                                                                    | API GPU moderne, Vulkan natif sur RADV sans écran (la limite actuelle `angle-vulkan` vient de Chromium, pas du pilote), repli GL et logiciel par la même API     | Bevy (moteur ECS complet : contrôle insuffisant sur l'ordre de rendu et la reproductibilité, mises à jour cassantes) ; `three-d` (matériaux et post-traitement différents de three.js) ; OpenGL direct (API ancienne)              |
| Exécution des scènes   | **`cdylib` + `libloading`**, ABI C versionnée (`chronophone-scene-abi`)                                                                                                                      | performance native, outillage Rust standard (débogueur, profileur) ; décision D7                                                                                 | `wasmtime` (isolation et déterminisme par construction, aperçu possible dans le navigateur, surcoût de 1,2 à 1,5 sur la logique de scène), `abi_stable` (plus lourd qu'une petite ABI C)                                           |
| Compilation des scènes | `cargo` de l'utilisateur via `rustup`                                                                                                                                                        | toolchain standard, diagnostics JSON                                                                                                                             | compilateur embarqué (impossible raisonnablement)                                                                                                                                                                                  |
| Analyse des sources    | `syn`                                                                                                                                                                                        | fermeture de fichiers par scène et empreintes insensibles à la mise en forme                                                                                     | dep-info de rustc (au niveau du crate seulement)                                                                                                                                                                                   |
| Dessin 2D, texte       | `vello_cpu` + `parley` (choix confirmé en S4 contre `tiny-skia`), polices embarquées                                                                                                         | rendu identique sur toutes les machines, sans fontconfig                                                                                                         | `skia-safe` (build C++ lourd)                                                                                                                                                                                                      |
| Images                 | `image`, `zune-jpeg`, `png`                                                                                                                                                                  | médias, stills, JPEG de l'aperçu                                                                                                                                 |                                                                                                                                                                                                                                    |
| Vidéo                  | **ffmpeg en processus**, mêmes arguments qu'en 1.8.1, entrée `rawvideo`                                                                                                                      | identique pour x264, VAAPI, NVENC, concat, mux, loudnorm ; licences GPL de x264 isolées                                                                          | `ffmpeg-next` / `rsmpeg` (couplage de version et de licence pour un gain faible) ; aucun encodeur H.264 de qualité en Rust pur                                                                                                     |
| Audio                  | `realfft` / `rustfft`, `hound`, port de numpy-rng, ffmpeg pour loudnorm et rééchantillonnage                                                                                                 | mêmes algorithmes, même hasard, normalisation identique                                                                                                          | `ebur128` seul (mesure, pas la normalisation d'ffmpeg), `rubato` (clips différents)                                                                                                                                                |
| Serveur                | `axum`, `tower-http`, `notify`, `rust-embed`                                                                                                                                                 | SSE et WebSocket natifs, fichiers avec Range                                                                                                                     | `actix-web`                                                                                                                                                                                                                        |
| Contrat UI             | crate `chronophone-protocol`                                                                                                                                                                 | mêmes types Rust des deux côtés                                                                                                                                  | `ts-rs` (inutile sans TypeScript)                                                                                                                                                                                                  |
| Front-end              | **Leptos** (rendu client, signaux fins), compilé par `trunk` ou `cargo-leptos`, `gloo` / `web-sys` pour SSE, WebSocket, audio et fichiers, `pulldown-cmark` pour les réponses de l'assistant | réactivité fine proche de Preact + signaux (portage composant par composant), écosystème le plus mûr pour une SPA en Rust ; le CSS actuel est réutilisé tel quel | Dioxus (modèle plus proche de React mais orienté multi-plateforme, moins utile ici), Yew (modèle à rendu virtuel, moins performant, moins actif), Tauri / egui (application de bureau : changerait le parcours dans le navigateur) |
| Aperçu                 | rendu serveur, images JPEG (`zune-jpeg` ou `turbojpeg`) sur WebSocket                                                                                                                        | même moteur et même bibliothèque que le rendu final                                                                                                              | moteur en wasm dans le navigateur (impossible avec des scènes natives)                                                                                                                                                             |
| Paquets                | PKGBUILD Arch, `cargo install`                                                                                                                                                               | une commande                                                                                                                                                     |                                                                                                                                                                                                                                    |

## 7. Phases

Chaque phase se termine par une préversion `2.0.0-alpha.N`, une entrée de CHANGELOG et la suite de parité verte pour son périmètre. Le travail se fait dans le nouveau dépôt `/Projets/videos/studio-rs` (D6) ; jusqu'à la bascule, son binaire s'installe sous le nom `studio-rs` à côté de `studio` (TS). Les fichiers étant compatibles, les deux s'utilisent sur le même projet ; le dossier `studio/` n'est jamais modifié par la migration. Tailles relatives (S < M < L < XL), recalibrées après P0.

### P0 : référence, mesures, prototypes (M)

- Créer le dépôt `studio-rs` (git, licence Apache 2.0, `NOTICE`, `CONTRIBUTING.md`, `SECURITY.md` repris du studio) ; y déplacer ce plan. Étiqueter la version TS courante comme premier **oracle** ; script qui produit, sur la machine de référence et pour les 15 projets : `--json` de toutes les commandes, `timeline.json`, manifestes, pistes audio, stills PNG (couche 3D seule, incrustations seules sur fond transparent, image complète) aux instants de 4.4, brouillons MP4.
- **Mesures de référence** (jamais faites sur cette machine) : débit de `studio render` en GPU (`angle-gl`) et en CPU, final et brouillon ; `stills` ; `music` ; démarrage. Publiées dans `docs/performance.md`.
- **Bruit de fond** : écarts entre deux rendus 1.8.1 (`angle-gl` contre `egl`, contre SwiftShader) pour calibrer les seuils (section 8).
- Prototypes avec critère de passage :
  - **S1, moteur** : `chronophone-gfx` minimal sur Vulkan RADV sans écran ; une scène de test avec `MeshStandardMaterial`, lumières, brouillard, points additifs, instances, transparence, MSAA, bloom, ACES ; comparée à la même scène en three.js 0.160. Passe sous le seuil de bruit et en < 10 ms par image 1080p (hors encodage).
  - **S2, chaîne de scène** : SDK minimal, `define_scene!`, bibliothèque chargée par `libloading`, ABI C, liste de rendu, rechargement après compilation ; portage manuel d'une scène de `studio-demo` et de ses modules partagés. Mesures : compilation incrémentale (< 3 s visé), temps de scène par image, écart d'image contre l'oracle.
  - **S3, incrustations** : titre, sous-titres `words`, plan `chart` en horizontal et vertical ; ꟻLIP contre l'oracle.
  - **S4, numpy-rng et dessin 2D** : 10⁶ tirages identiques bit pour bit à numpy pour 5 graines ; `textSprite` et `samplePoints` comparés à Chromium.
  - **S6, aperçu en flux** : la scène de S2 et un titre rendus par le serveur en 720p et affichés dans une page calée sur un `<audio>` ; latence < 50 ms et 30 i/s visés.
  - **S5, assistant** : écriture et correction de 5 scènes Rust par un modèle à partir de la documentation du SDK, sans appel payant (agent Claude du projet) ; nombre de tours de correction nécessaires.
- ADR des choix confirmés (section 12).

**Sortie** : corpus et mesures publiés, S1 à S6 tranchés, plan recalibré et validé par le mainteneur. Un échec de S1 fait réévaluer `chronophone-gfx` (par exemple un backend GL dédié) ; un échec de S2 (compilation trop lente) fait réévaluer le profil de compilation ou le découpage en crates.

### P1 : fondations et commandes sans rendu (L)

- Workspace, lints, `cargo xtask check`, harnais de parité boîte noire (8.3).
- `chronophone-core`, `chronophone-tts`, `chronophone-cli` : `new` (sans les scènes), `short`, `projects`, `status`, `timeline`, `tts`, `voices`, `clean`, `schema`, `help`, `--json`, signaux.
- Tests de propriétés : capsules aléatoires → `timeline.json` identique à l'oracle.

**Sortie** : parité octet sur ces commandes pour les 15 projets (ces étapes n'ont pas besoin des scènes) ; `studio-rs tts` sur un projet en cache n'émet **aucune requête** ; tests de `tts` contre un faux serveur seulement.

### P2 : audio (M)

- `chronophone-audio` : numpy-rng, synthèse, 10 ambiances, réverbération, side-chain, niveaux, loudnorm ; `music`, `voicecheck`, `tts --check`.

**Sortie** : `music.wav` à 1 LSB près, niveaux à ±0,1 dB, même verdict de `voicecheck` ; `mix.json` reconnu à jour par l'oracle ; durée mesurée.

### P3 : moteur, SDK de scène, premières scènes (XL)

- `chronophone-gfx` complet pour les matériaux et effets de l'annexe A ; `chronophone-scene` (graphe, géométries portées de three.js, matériaux, dessin 2D, utilitaires, macros) ; `chronophone-scene-abi` ; `chronophone-scenes` (compilation, règles, empreintes, chargement) ; `chronophone-canvas2d`.
- Portage du modèle `templates/capsule` (`studio new` complet) et de `studio-demo` (9 fichiers).
- `studio-rs build`, `studio-rs stills --layer 3d` (option de test).

**Sortie** : couche 3D de `studio-demo` et du modèle sous les seuils à tous les instants du corpus ; géométries identiques sommet pour sommet à three.js (tests) ; hasard des scènes identique (tests de `create_rng`, `random_table`).

### P4 : incrustations et plans sans code (L)

- `chronophone-overlay` : gabarits horizontaux et verticaux, sous-titres `line` et `words`, carton, générique, phrase finale, fondus, vignette, 8 types de plans, extraits vidéo, fond de poussière ; compositing ; `stills` complet et planche.

**Sortie** : stills complets sous les seuils (les deux orientations, les 57 plans sans code du corpus, rendus sans scène) ; planches côte à côte avec carte des écarts ; **revue visuelle du mainteneur**.

### P5 : rendu vidéo, `make`, `check`, `doctor` (L)

- Workers, file LPT, lecture asynchrone, encodeurs, préréglages, concat et mux, `--only` et tranche de son, élagage, reprise, annulation, progression ; `make` ; `check` ; `doctor`.

**Sortie** : vidéos de `studio-demo` et du modèle : même nombre d'images, mêmes métadonnées ffprobe, images échantillonnées sous les seuils ; scénarios de cache (modifier une scène, `shared.rs`, un titre, une image de `media/`, reformater une scène) donnent les mêmes morceaux re-rendus que l'oracle (reformater : aucun) ; Ctrl+C puis relance reprend ; objectifs de la section 9 atteints.

### P6 : portage de `tout-est-code` (M)

- Portage selon 4.4 ; le `ShaderMaterial` réécrit en WGSL (le SDK expose un matériau à shader personnalisé, qui reste une fonctionnalité du studio).
- Les besoins découverts en chemin (une méthode de three.js manquante dans le SDK) sont ajoutés au SDK avec un test, jamais contournés dans la scène.

**Sortie** : `studio-demo` et `tout-est-code` se rendent avec `studio-rs`, chaque scène sous les seuils ou acceptée explicitement par le mainteneur (écart listé dans le rapport).

### P7 : serveur de l'interface et aperçu (L)

- `chronophone-server` : routes, SSE, tâches, fichiers et Range, WAV, import de médias, surveillance (dont `scenes/*.rs`), sécurité ; types partagés (`chronophone-protocol`) ; `studio preview` (sert la page d'aperçu).

**Sortie** : suite d'API boîte noire verte contre l'oracle puis contre Rust ; l'interface TS actuelle fonctionne contre le serveur Rust (même API), ce qui découple P7 de P8 ; délai de rechargement après modification d'une scène mesuré.

### P8 : front-end en Rust (L)

- `chronophone-ui` (Leptos) : portage composant par composant des 6 222 lignes de `packages/ui/src` (parcours en 5 étapes, éditeur de narration, plans sans code, import de médias, réglages, lecteurs, planche, journal, panneau de l'assistant avec flux, reprise et annulation), mêmes feuilles de style ; magasin réactif alimenté par le flux SSE ; préférences gardées dans le navigateur comme aujourd'hui.
- Aperçu dans le navigateur (5.6).

**Sortie** : les mêmes scénarios E2E Playwright (outil de test) passent sur l'interface TS servie par l'oracle et sur l'interface Rust ; captures d'écran des écrans principaux comparées ; revue du mainteneur.

### P9 : assistant (L)

- `chronophone-ai` : port de `ai/` et de ses tests ; prompt et documentation des scènes réécrits pour le SDK ; vérification par `cargo check` (diagnostics JSON, les plus utiles d'abord) ; reconnaissance des blocs Rust ; retouches `scene-patch` sur du Rust.

**Sortie** : cas des tests `ai`, `blocks`, `check`, `chat` verts ; scénarios contre un faux serveur OpenRouter enregistré ; **aucun appel payant** dans les tests ; un essai réel court uniquement avec l'accord explicite du mainteneur.

### P10 : bascule 2.0.0 (M)

- Rattrapage final : parité contre la dernière version TS publiée (8.4).
- Le dépôt `studio-rs` devient le studio : binaire renommé `studio`, dépôt TS archivé (lecture seule, dernière étiquette `v1.x` conservée comme oracle historique). Le nom définitif du dépôt est à choisir à ce moment. _Réalisé autrement : l'outil s'appelle Chronophone, commande `chronophone`, dossier `/Projets/videos/chronophone` (ADR 0023)._
- Documentation complète (section 12), PKGBUILD, script d'installation (ffmpeg, Mesa, rustup, cible wasm du front-end, compilation du SDK), `AGENTS.md`.
- Rendu complet des deux projets portés en 2.0.0, comparé une dernière fois à l'oracle.
- _Ajouté : application de bureau native `chronophone app` (egui), sans navigateur ni serveur, à la demande du mainteneur (ADR 0024) ; l'interface web reste en place jusqu'à sa décision._

**Sortie** : `v2.0.0` étiquetée ; le mainteneur a produit une capsule de bout en bout (scène écrite avec l'assistant comprise) avec le binaire seul.

### Après 2.0.0 (au choix)

Encodage VAAPI sans copie, nouveaux formats déjà proposés (tutoriel captures, dialogue à deux voix, vidéo musicale, données).

## 8. Non-régression

### 8.1 Principes

- **Oracle étiqueté** : chaque phase compare à une version TS précise (`v1.x`), installée à part sur la machine de référence avec ses scènes TS ; jamais à une copie de travail.
- **Suite boîte noire écrite une fois, exécutée deux fois** : les tests ne connaissent que la commande (`STUDIO_BIN`) et les fichiers. Ils passent d'abord contre l'oracle, ce qui valide la suite, puis contre Rust.
- **Corpus** : pour le rendu, les deux projets portés et le modèle ; pour tout le reste (schéma, timeline, voix, audio, status, short, assistant), les 15 projets de la version TS, scènes non portées comprises, qui restent sur la machine de référence ; plus des capsules synthétiques couvrant chaque règle du schéma et chaque type de plan, rendues avec des plans sans code.
- **Tests différentiels** : logique pure (timeline, planification, sous-titres, status, short, normalisation de l'assistant, `createRng`) avec entrées `proptest`, sortie comparée à l'oracle appelé en sous-processus (Node pour les fonctions TS isolées).
- **Tests d'images unitaires du moteur** : une scène minimale par fonctionnalité (chaque matériau, chaque blending, brouillard, ordre des transparents, points, sprites, bloom, MSAA), rendue par three.js 0.160 dans Chromium (référence figée) et par `chronophone-gfx`.

### 8.2 Métriques et seuils

| Artefact                   | Méthode                                                                                          | Seuil                                                                                                                                       |
| -------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| JSON, manifestes, capsules | octets ; `--json` hors champs volatils listés                                                    | 0 écart                                                                                                                                     |
| Messages d'erreur          | même chemin JSON, même catégorie                                                                 | sémantique                                                                                                                                  |
| Audio                      | écart par échantillon, SNR, niveaux                                                              | ≤ 1 LSB ; SNR ≥ 90 dB ; ±0,1 dB                                                                                                             |
| Géométries                 | sommets, normales, UV, index contre three.js                                                     | identiques à 1e-6                                                                                                                           |
| Couche 3D par scène        | ꟻLIP (`nv-flip`) moyen et centile 99, SSIM                                                       | calibrés en P0 sur le bruit `angle-gl` / `egl` ; tolérance plus large acceptée scène par scène par le mainteneur, avec justification écrite |
| Incrustations              | ꟻLIP sur la couche seule, boîtes englobantes des textes                                          | calibrés en P0 ; positions à ±1 px CSS                                                                                                      |
| Image complète             | ꟻLIP moyen                                                                                       | ≤ 0,05 au départ, recalibré en P0                                                                                                           |
| Vidéo                      | ffprobe (durée, images, résolution, codec, BT.709, AAC 192 k, faststart), images échantillonnées | identique / seuils ci-dessus                                                                                                                |
| Cache                      | scénarios scriptés, morceaux re-rendus                                                           | identique à l'oracle (reformatage : aucun)                                                                                                  |
| Annulation, reprise        | SIGINT à 30 %, relance ; code 130 ; aucun `.part.mp4`                                            | comportemental                                                                                                                              |
| API de l'interface         | requêtes rejouées contre les deux serveurs                                                       | octet (JSON), comportemental (SSE)                                                                                                          |

Les images des vidéos ne sont pas comparées au bit près : l'entrée JPEG q95 de 1.8.1 disparaît (pixels lus directement), et les comparaisons se font sur des stills PNG des deux côtés.

### 8.3 Exécution

- `cargo xtask check` : format, clippy, nextest, `cargo deny`, tests du front-end, sur toute machine (rendu par lavapipe).
- `cargo xtask parity [--phase N]` et `cargo xtask scene-parity <projet>` : sur la machine de référence. Rapport HTML : tableau des écarts, planches côte à côte, cartes de différences, suivi du portage des scènes.
- Aucun test n'appelle un service payant : faux serveurs pour OpenRouter (voix, chat), Brave, Tavily, Fish Audio ; clé absente de l'environnement de test ; garde qui refuse les hôtes réels en mode test.

### 8.4 Suivre la version TypeScript

La version TS continue d'évoluer (D5). Pour que la cible reste nette :

- à chaque version TS publiée, l'inventaire (section 3) est mis à jour et chaque changement devient une entrée du **registre de rattrapage** (`docs/parity-backlog.md` du dépôt Rust : version TS, changement, crates touchés, test de parité, état) ;
- une phase vise la version TS publiée à son début ; elle ne sort qu'avec son registre soldé pour son périmètre ;
- un changement qui touche une partie déjà portée est porté avec son test de parité avant la sortie de la phase en cours ;
- un changement qui modifie le format de `capsule.json`, du manifeste ou de la timeline est porté en priorité, pour que les deux outils continuent de lire les mêmes projets ;
- les nouvelles scènes écrites en TS pendant la migration s'ajoutent au portage (P6 ou rattrapage).

## 9. Performances

### 9.1 Ce qui disparaît

| Coût actuel (`docs/performance.md`, mesuré en CPU)           | Cible                                                                        |
| ------------------------------------------------------------ | ---------------------------------------------------------------------------- |
| Lancement d'un Chromium par worker (secondes)                | chargement de la bibliothèque + ressources GPU : de l'ordre de 100 ms        |
| CDP `Runtime.evaluate` + capture JPEG ~115 ms                | appel direct de la bibliothèque ; lecture GPU asynchrone (1080p RGBA = 8 Mo) |
| JPEG dans Chromium puis mjpeg dans ffmpeg                    | aucun : pixels bruts                                                         |
| three.js en JS (mise à jour des matrices, tri, appels WebGL) | graphe de scène compilé, rendu natif                                         |
| DOM et CSS des incrustations                                 | textures mises en cache par élément                                          |

### 9.2 Budget visé par image 1080p (GPU Renoir, à valider en P0 et P5)

| Étape                                              | Budget                                                                  |
| -------------------------------------------------- | ----------------------------------------------------------------------- |
| Logique de scène (native)                          | 0,5 à 3 ms                                                              |
| Rendu `wgpu` (scène, bloom, sortie, incrustations) | 2 à 8 ms                                                                |
| Lecture des pixels                                 | masquée                                                                 |
| Encodage x264 `medium` CRF 16                      | **facteur limitant**, borné par les cœurs CPU ; VAAPI (VCN 2) en option |

### 9.3 Objectifs de sortie (P5), relatifs à la mesure de P0

- rendu final GPU au moins **3 fois** plus rapide que 1.8.1 en `angle-gl` sur `studio-demo` ; brouillon au moins 5 fois ;
- `music` au moins 3 fois plus rapide (~25 s aujourd'hui pour 2 min 30) ; `stills` au moins 5 fois ;
- commande sans rendu < 50 ms ; compilation incrémentale d'une scène < 3 s ;
- mémoire par worker mesurée et documentée.

Benchmarks `criterion` (timeline, DSP, liste de rendu, compositing) et `cargo xtask bench` de bout en bout, consignés dans `docs/performance.md` à chaque phase.

## 10. Risques

| Risque                                                                                          | Probabilité | Impact | Atténuation                                                                                                                                                       | Signal                                         |
| ----------------------------------------------------------------------------------------------- | ----------- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| **Portage des scènes plus long que prévu**                                                      | forte       | fort   | API miroir de three.js, traduction assistée, projets en parallèle, coexistence avec l'oracle tant qu'un projet n'est pas porté                                    | moins de 3 scènes validées par jour de portage |
| Écarts visuels entre `chronophone-gfx` et three.js (PBR, ordre des transparents, bloom, points) | forte       | moyen  | ports des shaders de three.js, tests unitaires d'image par fonctionnalité, revue scène par scène                                                                  | ꟻLIP au-dessus du seuil sur une fonctionnalité |
| Itération plus lente : compilation des scènes (secondes) au lieu d'esbuild (~100 ms)            | certaine    | moyen  | cible partagée, profil adapté, un crate par projet, mesure en S2 ; découpage en crates si nécessaire                                                              | compilation incrémentale > 5 s                 |
| L'assistant écrit moins bien du Rust que du TS (emprunts, durées de vie)                        | moyenne     | moyen  | SDK sans durées de vie apparentes (identifiants plutôt que références), exemples dans le prompt, diagnostics ciblés, tours de correction réévalués ; mesure en S5 | plus de 2 tours de correction en moyenne       |
| Nouvelle dépendance : `rustup` chez l'utilisateur                                               | certaine    | faible | `scripts/setup.sh` et `studio doctor` les installent et les vérifient                                                                                             |                                                |
| `wgpu` sans écran sur RADV / Renoir                                                             | faible      | fort   | Vulkan sans surface est standard ; replis GL et lavapipe ; S1                                                                                                     | échec S1                                       |
| Texte différent de Chromium                                                                     | certaine    | moyen  | mêmes polices, anticrénelage en niveaux de gris, seuils sur boîtes englobantes, revue                                                                             | écart de position > 1 px                       |
| Effets CSS mal reproduits                                                                       | moyenne     | moyen  | gabarits explicites, comparaison couche par couche                                                                                                                | ꟻLIP local élevé                               |
| Évolutions cassantes de `wgpu` / `libloading`                                                   | moyenne     | faible | versions épinglées, crates d'enveloppe, montées de version planifiées                                                                                             |                                                |
| Écart audio                                                                                     | faible      | faible | port pas à pas, vecteurs numpy                                                                                                                                    | SNR < 90 dB                                    |
| Cible mobile : la version TS évolue pendant la migration                                        | certaine    | moyen  | registre de rattrapage (8.4), oracle étiqueté par phase, formats de fichiers portés en priorité                                                                   |                                                |
| Aperçu en flux trop lent                                                                        | faible      | moyen  | 720p, JPEG rapide, dernière demande prioritaire                                                                                                                   | latence > 100 ms                               |
| Licences                                                                                        | faible      | moyen  | `cargo deny` ; shaders et géométries portés de three.js (MIT) cités dans `NOTICE` ; polices OFL ; ffmpeg et x264 en processus séparés                             |                                                |
| Appel payant involontaire en test                                                               | faible      | fort   | faux serveurs obligatoires, clé absente, garde en mode test                                                                                                       |                                                |
| Invalidation du cache de rendu                                                                  | certaine    | faible | annoncée dans le CHANGELOG                                                                                                                                        |                                                |

## 11. Décisions

|        | Question                                                 | État                                                                                                            |
| ------ | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **D1** | Scènes : garder TS / three.js ou tout réécrire en Rust ? | **décidé : tout en Rust** (SDK natif, scènes portées)                                                           |
| **D2** | Front-end : garder Preact ou le réécrire en Rust ?       | **décidé : Rust** (Leptos, P8)                                                                                  |
| **D3** | ffmpeg reste une dépendance système (processus) ?        | **décidé : oui**                                                                                                |
| **D4** | Moteur de l'aperçu ?                                     | **décidé : Rust**, le même moteur que le rendu final ; avec D7, il s'exécute côté serveur (5.6)                 |
| **D5** | Gel fonctionnel de la version TS ?                       | **décidé : non** ; la migration se fait à part et suit la version TS (8.4)                                      |
| **D6** | Même dépôt ou nouveau dépôt ?                            | **décidé : nouveau dépôt**, `/Projets/videos/studio-rs`                                                         |
| **D7** | Scènes en WebAssembly ou en bibliothèque native ?        | **décidé : bibliothèque native** (`cdylib`, ABI C versionnée, règles de déterminisme imposées à la compilation) |
| **D8** | Projets à porter                                         | **décidé : `studio-demo` (présentation du studio) et `tout-est-code`** ; les 13 autres ne sont pas portés       |

## 12. Qualité, documentation, historisation

**Versions.** SemVer. `2.0.0` : le format des scènes, l'installation et le moteur changent. Préversions `2.0.0-alpha.N` à la fin de chaque phase, `2.0.0-rc.N` pendant P10. Version unique dans `[workspace.package]`, affichée par `studio --version` avec le commit. Le SDK `chronophone-scene` et le format `chronophone-scene-abi` ont leur propre version : une scène compilée déclare la version d'ABI qu'elle attend, l'hôte refuse une version incompatible avec un message qui dit quoi faire.

**CHANGELOG.** Un `CHANGELOG.md` dans le nouveau dépôt, même style que celui du studio (français, ce qui change pour l'utilisateur d'abord). Une section « Migration Rust » par préversion : périmètre, écarts acceptés, mesures, état du portage des scènes. L'entrée 2.0.0 récapitule ce qui disparaît (Node, Python, Chromium, three.js), ce qui reste compatible, le nouveau format des scènes et l'invalidation unique du cache.

**Décisions (ADR).** `docs/adr/`, un fichier court par choix (contexte, décision, options écartées, conséquences) : 0001 scènes en Rust (D1), 0002 scènes en bibliothèque native et ABI C, 0003 `wgpu` et fidélité à three.js, 0004 ffmpeg en processus, 0005 aperçu en flux, 0006 numpy-rng, 0007 front-end en Leptos, 0008 aperçu rendu par le serveur, 0009 nouveau dépôt et cible mobile, 0010 projets conservés. Une ADR remplacée est marquée comme telle, jamais effacée.

**Git.** Nouveau dépôt `studio-rs` (D6), historique propre dès le premier commit ; une branche par phase (et par projet porté en P6), commits atomiques ; fusion seulement avec `cargo xtask check` vert et le rapport de parité joint. Étiquettes `v2.0.0-alpha.N`, `v2.0.0` ; le dépôt TS garde ses étiquettes `v1.x`, qui servent d'oracles.

**Documentation**, mise à jour dans le même commit que le code :

| Document                                                           | Changement                                                                                                                                                      |
| ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `README.md`                                                        | prérequis (ffmpeg, Mesa, rustup), installation, commandes                                                                                                       |
| `docs/architecture.md`                                             | réécrit : crates, moteur, chargement des scènes, incrustations, aperçu, choix                                                                                   |
| `docs/scenes.md`                                                   | **réécrit pour le SDK Rust** : anatomie, contexte, règles, recettes ; table de correspondance TS → Rust pour qui a écrit des scènes en 1.x                      |
| `docs/performance.md`                                              | mesures de P0 puis de chaque phase ; réglages GPU sous Arch                                                                                                     |
| `docs/development.md`                                              | outillage Rust, `cargo xtask`, suite de parité, recettes d'extension (ambiance, commande, encodeur, fournisseur de voix, plan sans code, fonctionnalité du SDK) |
| `docs/guide.md`, `docs/vertical.md`, `docs/plans.md`, `docs/ui.md` | exemples de scènes en Rust ; le reste inchangé                                                                                                                  |
| `AGENTS.md`                                                        | contrat de sortie inchangé ; scènes en Rust, `studio build`                                                                                                     |
| rustdoc                                                            | crates et éléments publics documentés (`#![warn(missing_docs)]`), en particulier tout `chronophone-scene`                                                       |

**Commentaires** en anglais dans le code, documentation en français.

## 13. Annexes

### A. Sous-ensemble de three.js à couvrir

Occurrences dans les scènes et le moteur (corpus du 2026-11-26) : `Mesh` 239, `MeshBasicMaterial` 183, `BufferGeometry` 144, `Group` 129, `LineBasicMaterial` 119, `Float32BufferAttribute` 93, `BufferAttribute` 93, `Line` 80, `Vector3` 71, `SphereGeometry` 64, `LineSegments` 64, `Color` 51, `BoxGeometry` 51, `MeshStandardMaterial` 41, `InstancedMesh` 40, `DoubleSide` 38, `CylinderGeometry` 32, `PlaneGeometry` 31, `PointsMaterial` 24, `Points` 23, `Object3D` 23, `AdditiveBlending` 20, `DirectionalLight` 17, `AmbientLight` 16, `RingGeometry` 15, `ConeGeometry` 11, `CanvasTexture` 11, `Matrix4` 10, `EdgesGeometry` 8, `TorusGeometry` 7, `CircleGeometry` 7, `SRGBColorSpace` 6, `Sprite` 5, `IcosahedronGeometry` 5, `DataTexture` 5, `ShapeGeometry` 4, `Shape` 4, `CatmullRomCurve3` 4, `BackSide` 4, puis moins de 4 : `Texture`, `RepeatWrapping`, `PointLight`, `OctahedronGeometry`, `HemisphereLight`, `TubeGeometry`, `GridHelper`, `FogExp2`, `WireframeGeometry`, `WebGLRenderTarget`, `TorusKnotGeometry`, `TextureLoader`, `SpriteMaterial`, `ShaderMaterial` (1), `Quaternion`, `QuadraticBezierCurve3`, `MeshLambertMaterial`, `HalfFloatType`, filtres `Nearest` / `Linear` / `LinearMipmapLinear`. Post-traitement du moteur : `EffectComposer`, `RenderPass`, `UnrealBloomPass`, `OutputPass`.

C'est la liste de ce que `chronophone-scene` et `chronophone-gfx` doivent offrir en P3 ; tout ajout en P6 passe par le SDK avec un test.

### B. Balises HTML des champs `key` et `credits`

`<small>` (101), `<b>` (16), `<br>` (16), `<i>` (5). Aucune autre.

### C. Corpus

Rendu : `studio-demo` (présentation du studio, 9 fichiers de scènes), `tout-est-code` (13 fichiers) et le modèle `templates/capsule`. Étapes sans rendu : les 15 projets de la version TS, dont `panoptique` (exemple publié) et 12 autres projets locaux non publiés.
