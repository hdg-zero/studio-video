# Historique

Le format suit celui du studio TypeScript : ce qui change pour l'utilisateur d'abord. Chaque préversion a une section « Migration Rust » : périmètre, écarts acceptés, mesures, état du portage des scènes. Versions selon [SemVer](https://semver.org/lang/fr/) ; publication décrite dans [docs/development.md](docs/development.md#versions-et-publication).

## [Non publié] — bascule (phase P10)

Préparation de la version 2.0.0 (phase P10 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **L'outil s'appelle Chronophone** (ADR 0023), d'après le chronophone Gaumont (1902) qui synchronisait l'image et la voix. La commande est `chronophone` : `chronophone make demo`, `chronophone ui`… Les messages, l'aide et l'interface suggèrent ces commandes. Le studio TypeScript (`studio`) peut rester installé à côté.
- **Variables d'environnement** `CHRONOPHONE_HOME`, `CHRONOPHONE_PROJECTS`, `CHRONOPHONE_AI_MODEL`, `CHRONOPHONE_UI_DIST`, `CHRONOPHONE_DEBUG`… Les anciennes `STUDIO_*` restent lues quand les nouvelles sont absentes : rien à changer dans une configuration existante.
- **Projets inchangés** : même `capsule.json`, même dossier de travail `.studio/`, conversations de l'assistant gardées. Les scènes importent le SDK sous son nouveau nom (`use chronophone_scene::prelude::*;`, `chronophone_scene::capsule!`) : les projets fournis et le modèle sont à jour ; un projet aux scènes Rust écrites avant le renommage remplace `studio_scene` par `chronophone_scene` dans `scenes/`. Chaque projet est recompilé une fois, dans `~/.cache/chronophone` (`~/.cache/studio-video` peut être supprimé).
- **Installation en une commande** : `bash scripts/setup.sh` (chaîne Rust et cible wasm, `wasm-bindgen`, compilation en release, interface web, SDK des scènes compilé en cache, lien `~/.local/bin/chronophone`, diagnostic ; un ancien lien `~/.local/bin/studio` vers ce dépôt est retiré). Paquet Arch : `packaging/arch/PKGBUILD` (paquet `chronophone`, installation dans `/usr/share/chronophone`, projets par défaut dans `~/Projets/videos`).
- **Application de bureau** : `chronophone app [projet]` ouvre une fenêtre native, sans navigateur ni serveur (ADR 0024). Le même parcours que l'interface web : projets et nouveau projet, diagnostic de la machine, éditeur de narration (plans sans code, import de médias, lecture des voix), voix, musique (écoute du mixage), aperçu dessiné par le moteur et synchronisé sur le son, planche contact, rendus (image de couverture, ouverture dans le lecteur du système), options de rendu, réglages, tâches et journal, assistant (suggestions par étape, réponse en direct, arrêt, reprise, recherche web, validation et annulation des propositions). Enregistrement automatique, Ctrl+S, conflit signalé quand `capsule.json` change ailleurs. Les conversations de l'assistant sont gardées dans `~/.local/share/chronophone/conversations/`. Dépendances : ALSA pour le son, `xdg-desktop-portal` pour le sélecteur de fichiers. L'interface web (`chronophone ui`) reste disponible.
- **Sous-titres au choix** (section « Sous-titres » des réglages, bloc `subtitles` de la capsule) : incrustés dans l'image (`burn`, par défaut, comme avant), fichier `.srt` à côté de la vidéo (`srt`), piste de sous-titres dans la vidéo (`track` : `mov_text` en MP4, SubRip en MKV, langue de la capsule). Les trois se combinent ; sans incrustation, l'image ne porte plus de texte de narration. Une sélection de segments discontinue (`--only a,c`) n'a ni fichier ni piste, avec un avertissement.
- **Fondu au noir entre les segments facultatif** : `timing.dips` (`true` par défaut, comme avant). À `false`, la vidéo s'ouvre directement sur sa première image et ne garde que le fondu du générique : utile quand une même scène continue d'un segment à l'autre, ou pour une vidéo de réseau social qui doit montrer quelque chose dès la première image. Réglage « Fondu au noir entre les segments » de la section « Rythme ».
- **Couleurs correctement déclarées** : depuis FFmpeg 7.1, les vidéos n'indiquaient que la matrice bt709, sans les primaires ni la courbe de transfert. Elles déclarent de nouveau les trois. Une vidéo existante se répare sans réencodage : `ffmpeg -i avant.mp4 -map 0 -c copy -bsf:v h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1 -movflags +faststart apres.mp4`.
- **Retoucher une phrase ne refait plus la suite de la vidéo** (ADR 0026) : un segment déplacé garde ses morceaux en cache quand un plan couvre l'image (image, vidéo, dégradé, motif). Pour les scènes 3D, choisir `"timing": { "clock": "segment" }` (réglage « Horloge des mouvements lents ») : sur `studio-demo`, un ajout au deuxième segment refait 341 images sur 3 242, contre plus de neuf sur dix avant. Par défaut, l'horloge reste celle de la vidéo et les images ne changent pas.
- **Segments en images entières** : chaque segment s'allonge de moins d'une image. Sur un projet existant, relancer `chronophone make` (timeline, musique, un rendu complet ; les voix en cache sont gardées).
- **Rendu plus rapide** : la 3D n'est plus dessinée sous un plan qui couvre l'image, le calque 2D passe de 13 à 8 ms par image 1080p, et de 104 à 30 ms pour une image fixe (mesures et méthode : [docs/performance.md](docs/performance.md)).
- **Cache sûr après une mise à jour** : l'empreinte des morceaux couvre les versions des bibliothèques de dessin. Ajouter un segment à la fin refait l'ancien dernier, qui gardait la phrase de fin.
- **Documentation** : [écrire une capsule](docs/capsule.md), [architecture](docs/architecture.md), [performances](docs/performance.md).
- **Conteneur MKV** : `format.container` (`mp4` par défaut, ou `mkv`) ; les rendus `.mkv` sont listés, servis et ouverts comme les `.mp4` (ADR 0025).
- **Plans sans texte**, choisis comme les autres plans sans code : **Dégradé** (2 à 4 couleurs, angle, mouvement : dérive, respiration ou fixe ; par défaut le fond et l'accent du thème) et **Motif** (grille, points, rayures, vagues ou cercles en mouvement ; couleur, fond, vitesse). Ils couvrent toute l'image : la scène 3D du segment n'est pas dessinée dessous. L'assistant les connaît (noms français acceptés : « dégradé », « motif », « cercles »…).
- **L'interface web reste** (`chronophone ui`), pour le mode serveur : une machine de rendu pilotée depuis un navigateur. L'application de bureau est l'interface par défaut d'un poste.
- `--gpu cpu` sans rasteriseur logiciel : le message dit quoi installer (lavapipe, paquet Arch `vulkan-swrast`). La suite de tests saute la comparaison d'images qui en a besoin, et `cargo xtask check` le signale.
- Une installation ailleurs que dans son dépôt compile les scènes contre son propre SDK (`crates/chronophone-scene` sous son installation, ou `CHRONOPHONE_SCENE_SDK`).

### Migration Rust

- Chaîne Rust épinglée à une version exacte (1.100.0) au lieu de `stable` : une nouvelle version de clippy ne casse plus `cargo xtask check` (lints de 1.100 corrigés : `as_chunks` au lieu de `chunks_exact` à taille constante, assertions qui affichent la valeur).
- Crates `chronophone-*` (anciennement `studio-*`) ; symboles des bibliothèques de scènes `chronophone_abi_version`, `chronophone_new`, `chronophone_frame`, `chronophone_free` (`chronophone_core::env` pour la lecture des variables avec repli).
- `cargo xtask bench <projet>` : coût d'une image, étape par étape. ABI des scènes 3 (horloge par segment).
- Suites de parité : `api_parity` compare aussi le corps du chat sans clé (57 sur 57 identiques) ; seul écart de texte, le nom de la commande, ramené à `studio` avant comparaison (CLI, API) ou traduit dans l'autre sens (`ui-parity`, 25 points de contrôle).
- **Mise en forme du texte par harfrust** (projet HarfBuzz) au lieu de rustybuzz, et polices lues par skrifa au lieu de ttf-parser : les deux crates ne sont plus maintenus (RUSTSEC-2026-0206, RUSTSEC-2026-0192). Les métriques verticales suivent les mêmes règles qu'avant (OS/2 si `USE_TYPO_METRICS`, sinon `hhea`). Rendu inchangé : les comparaisons d'images aux références Chromium (canevas, incrustations, plans sans code) passent aux mêmes seuils.
- `cargo deny check` vert : crates marqués non publiables (`publish = false` hérité de l'espace de travail, les chemins entre crates sont permis), licences CC0, BSL, IJG et OFL admises (polices d'egui : licence Ubuntu Font pour ce seul crate), versions retirées de `pin-project-lite` et `sha2` mises à jour. `serde` 1.0.229, retirée de crates.io, passe en 1.0.230.
- **Publication** : le dépôt prend la suite du studio TypeScript sur GitHub (`hdg-zero/studio-video`) ; son premier commit est la version 1.8.1 (étiquette `v1.8.1`). Intégration continue économe (`cargo xtask check` sur `main` et les _pull requests_, sans artefact, cache écrit depuis `main` seulement), actions épinglées par empreinte et tenues à jour par Dependabot ; procédure de version dans [docs/development.md](docs/development.md#versions-et-publication) ; liens de comparaison entre versions en bas de ce fichier.
- **Reste, avec l'accord du mainteneur** : étiquette `v2.0.0` après les essais du mainteneur, archivage du dépôt TypeScript, installation sur la machine de référence (P0), capsule de bout en bout produite avec le binaire seul (scène écrite par l'assistant comprise), rendu complet des deux projets comparé une dernière fois.

## [2.0.0-alpha.9] — 2026-12-04

Assistant en Rust (phase P9 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **Assistant de l'interface** : le panneau converse avec le modèle choisi (OpenRouter), le projet en contexte, comme dans la version TypeScript : suggestions par étape, réponse en direct, arrêt, reprise d'une réponse interrompue, recherche web (OpenRouter, Brave Search ou Tavily), conversation gardée dans le navigateur (au même format : une conversation commencée dans la version TypeScript se poursuit). Lancer `studio-rs ui` depuis un terminal où `OPENROUTER_API_KEY` est définie.
- **Scènes Rust écrites et vérifiées par l'assistant** : il écrit ou retouche `scenes/<id>.rs` avec le SDK Rust ; chaque proposition est compilée (`cargo check`) avant d'être montrée, et les erreurs du compilateur (ligne, extrait, aide) lui sont renvoyées pour correction, deux fois au plus. Une nouvelle scène est inscrite dans `scenes/lib.rs` à sa place. Les modifications de la capsule sont validées par le schéma, comme avant.
- **Valider, annuler** : la carte de validation applique la proposition (puis, au choix, met à jour la vidéo : voix, musique, brouillon 720p) ; « Annuler ces modifications » remet les fichiers tels qu'ils étaient.
- **Guide des scènes** : [docs/scenes.md](docs/scenes.md) décrit l'écriture d'une scène en Rust (anatomie, contexte, règles, briques du SDK) ; l'assistant le lit aussi.
- **Correction** : deux projets de même nom dans deux dossiers partageaient la bibliothèque compilée de leurs scènes ; chacun a désormais la sienne (une recompilation par projet au premier rendu).
- Une opération de l'assistant qui retire un plan (`"visual": null`) est désormais appliquée ; la version TypeScript échouait.

### Migration Rust

- **Crate** `studio-ai` (2 600 lignes pour les 2 070 de `packages/cli/src/ai`) : normalisation des opérations, vérification, application et annulation, client OpenRouter en flux, recherche web, prompt, conversation. Contrat des réponses (blocs, opérations, plan, événements) dans `studio_protocol::assistant`, partagé avec l'interface. `studio_scenes::check` : `cargo check` d'une copie des scènes avec les fichiers proposés. Panneau Leptos (conversation, Markdown, carte de validation). ADR 0022.
- **Parité vérifiée, sans appel payant** : cas des tests `ai`, `blocks`, `check` et `chat` de la version TypeScript portés (`studio-ai`, `tests/check.rs`, `studio-cli/tests/assistant.rs` contre un faux OpenRouter et un faux Brave) ; `api_parity` étendue aux routes de l'assistant (57 sur 57) ; `ui-parity` étendue à un scénario de l'assistant contre un faux OpenRouter : 25 points de contrôle (6 pour l’assistant), 20 requêtes de modification identiques, `capsule.json` identique à l’octet, captures à 0,93 % de pixels différents au plus (0,03 % pour l’assistant).
- **Pas encore fait** : un essai réel court contre OpenRouter (avec l'accord du mainteneur) ; P0 (machine de référence) ; bascule (P10).

## [2.0.0-alpha.8] — 2026-12-03

Interface web en Rust (phase P8 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **Interface en Rust** : `studio-rs ui` sert désormais sa propre interface, construite par `cargo xtask ui` (une fois : `cargo install wasm-bindgen-cli --version 0.2.130 --locked`). Mêmes écrans, mêmes textes et même parcours que la version TypeScript : accueil et nouveau projet, les cinq étapes (écrire, voix, musique, vérifier, exporter), éditeur de narration, plans sans code et import de médias, réglages, lecteur d'aperçu, planche contact, rendus, file des tâches et journal. Plus besoin de Node.js ni du studio TypeScript pour s'en servir.
- **Textes ajustés au studio natif** : « workers » au lieu de « navigateurs », « Rendu » au lieu de « Rendu WebGL », « rasteriseur logiciel » au lieu de « SwiftShader », diagnostic « GPU, ffmpeg, compilateur Rust », scènes `scenes/<id>.rs`.
- **Aperçu des formats à largeur impaire** : un format comme 1280 × 1080 (853,3 × 720 en brouillon) s'affichait en erreur ; l'aperçu prend désormais la taille de la couche 2D. Le rendu brouillon de ces formats échoue toujours, comme dans la version TypeScript (registre de parité).
- L'assistant reste à venir (P9) : son panneau dit qu'il est indisponible.

### Migration Rust

- **Crate** `studio-ui` (Leptos 0.8, rendu côté client, wasm32) : 4 950 lignes pour les 6 222 de `packages/ui/src` ; styles et polices de la version TypeScript inchangés ; wasm de 1,9 Mo (650 Ko compressé). `studio-core` compile pour wasm ; les types de diagnostic et de recherche de voix passent dans `studio-protocol`. ADR 0021.
- **Parité vérifiée** (`cargo xtask ui-parity`, nouvelle) : les deux interfaces servies par le serveur Rust sur des copies des projets, six scénarios, 19 points de contrôle : 16 requêtes de modification identiques (corps compris), `capsule.json` identique à l'octet partout, texte affiché identique (écarts de texte volontaires exceptés), captures à 0,93 % de pixels différents au plus ; aucune erreur dans les pages. Deux passes consécutives vertes.
- **`cargo xtask check`** passe aussi clippy sur le code wasm de l'interface ; la cible `wasm32-unknown-unknown` est déclarée dans `rust-toolchain.toml`.
- **Pas encore fait** : P0 (machine de référence) ; assistant (P9) ; bascule (P10).

## [2.0.0-alpha.7] — 2026-12-03

Serveur de l'interface et aperçu (phase P7 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **`studio-rs ui`** : la même API que la version TypeScript (projets, édition de la capsule, import de médias, tâches et leur journal en direct, fichiers et lecture des vidéos par plages, clips de voix, diagnostic), avec les mêmes contrôles d'hôte et d'origine. Jusqu'au front-end Rust (P8), il sert celui de la version TypeScript : construire `packages/ui` et le désigner par `STUDIO_UI_DIST`. L'assistant n'est pas encore porté (P9) : l'interface le montre indisponible.
- **Aperçu rendu par le serveur** : `studio-rs preview <projet>` et l'onglet Vérifier de l'interface montrent l'image du rendu (scènes, plans, titres, sous-titres), envoyée en 720p ; plus de différence entre ce que montre l'aperçu et ce que produit le rendu. Il se recharge seul : en moins d'une seconde après la modification d'une scène (recompilation comprise), en 0,3 s après celle de la capsule, des voix ou des médias. Une capsule invalide ou une scène qui ne compile pas affiche l'erreur et garde le dernier aperçu.
- **`studio-demo` se rend tel quel** : ses quatre clips et son image sont versionnés en versions légères (7,9 Mo au lieu de 37 Mo : x264 CRF 26 sans son, JPEG recompressé), au lieu de manquer au rendu.
- **Étapes partagées** : la CLI et les tâches de l'interface exécutent le même code (`tts`, `timeline`, `music`, `stills`, `render`, `make`).

### Migration Rust

- **Crates** `studio-protocol` (contrat de l'API, schémas des requêtes validés avec les messages de zod), `studio-pipeline` (`run_action`), `studio-server` (axum ; file de travaux, flux SSE, fichiers, surveillance, aperçu). ADR 0020 ; ADR 0005 acceptée.
- **Parité vérifiée** (`api_parity`, ajoutée à `cargo xtask parity`) : les deux serveurs sur des copies des mêmes projets, 48 requêtes, le premier message du flux d'événements et la tâche lancée : 51 sur 51 identiques (statut, type, en-têtes, corps ; heures, ports et identifiants masqués), corps des routes de l'assistant exceptés. L'interface TypeScript, servie par le serveur Rust, parcourt les projets et joue l'aperçu (vérifié dans Chromium). Parité de la CLI inchangée (3 sur 3).
- **Aperçu mesuré** (machine de développement à 4 cœurs, rendu logiciel, `tout-est-code`) : 58 ms par image 720p ; rechargement 0,28 à 0,34 s après `capsule.json`, 0,86 à 0,92 s après `scenes/shared.rs`. Sur GPU : à mesurer sur la machine de référence.
- **Pas encore fait** : P0 (machine de référence) ; front-end Rust (P8) ; assistant (P9).

## [2.0.0-alpha.6] — 2026-11-29

Portage de `tout-est-code` et shaders personnalisés (phase P6 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **`tout-est-code` porté** (rendu 2,8 fois plus rapide que la version TypeScript en logiciel) : `projects/tout-est-code`, 11 scènes et le module commun (panneaux de code qui se tapent, nuage tiré du code affiché, champ de uns et de zéros) en Rust ; les originaux restent dans `scenes-ts/` jusqu'à la revue du mainteneur. Les voix ne sont pas versionnées : `make` les régénère avec une clé, ou estime les durées sans clé.
- **Shaders personnalisés** : `ctx.shader_material(ShaderDef::new(WGSL).uniform("uTime", 0.0))`, puis `material.set_uniform("uTime", t)` à chaque image, l'équivalent du `THREE.ShaderMaterial`. Le shader s'écrit en WGSL (`fn fragment(in: ShaderInput) -> vec4f`, `in.uv`, uniformes dans `u`). Un shader qui ne compile pas est signalé avec le message du compilateur, et seuls ses dessins sont sautés.
- **Texte des toiles 2D plus fidèle** : les glyphes sont rendus comme Chromium les rend sous Linux (couverture exacte, correction selon la luminance du texte) ; ils étaient un peu trop fins. Concerne les textes des scènes (`text_sprite`, panneaux, chiffres) et les nuages de points tirés sur du texte.
- **Mémoire de l'audio bornée** : `music` et `mix` gardaient les tables de FFT de chaque longueur rencontrée ; un processus qui mixe plusieurs projets à la suite (la suite de parité audio, le futur serveur de l'interface) grossissait de plusieurs gigaoctets. Seules les longueurs courtes sont désormais gardées : la suite de parité culmine à 3,1 Go au lieu d'être arrêtée faute de mémoire passé 12 Go.
- **ABI des scènes en version 2** : les bibliothèques de scènes sont recompilées automatiquement au premier `build`, `stills` ou `render`.

### Migration Rust

- **SDK** `studio-scene` : `ShaderDef`, `World::shader_material`, `Material::set_uniform`, uniformes `f32`, `vec2f`, `vec3f` (vecteurs et couleurs). **ABI** : `CapsuleInfo.shaders`. **`studio-gfx`** : un module WGSL par shader, compilé une fois par worker. ADR 0018.
- **`studio-canvas2d`** : masques de glyphes à aire exacte et table de pré-mélange de Skia (gamma 1,2, contraste 0,2) pour le texte non tourné de 256 px au plus. Contre Chromium, sur 9 lignes de code : 19 410 pixels au-delà d'une demi-couverture contre 19 456 (16 660 avant). ADR 0019.
- **Parité vérifiée** (`scene-parity`) : `tout-est-code`, 32 images sur 33 sous les seuils (écart moyen 0,001 à 0,37 sur 255), dont la scène `shader` aux trois instants (0,03 à 0,13) ; l'écart restant est `miroir` à mi-morphose (3,8), un autre tirage du même nuage, comme l'ouverture de `studio-demo` (registre de parité). `studio-demo` inchangé : 20 sur 21.
- **Vidéo vérifiée** (`render-parity`, rendu final 1080p, 251 s, 7 546 images) : métadonnées ffprobe identiques ; 59 images échantillonnées sur 60 sous les seuils, l'écart restant étant le même instant de `miroir`. Rendu en 9 min 16 s contre 25 min 54 s (rendu logiciel des deux côtés, machine de développement à 4 cœurs).
- **Pas encore fait** : P0 (machine de référence, GPU matériel) ; aperçu et interface (P7).
- **Scènes portées** : modèle, `studio-demo` et `tout-est-code` : tout le périmètre D8.

## [2.0.0-alpha.5] — 2026-11-29

Rendu vidéo natif (phase P5 du [plan](docs/migration-rust.md)) : `render`, `make`, `check` et `doctor` sans navigateur. Oracle : studio TypeScript 1.8.1.

- **`render`** : `studio-rs render <projet> [--draft] [--only id1,id2] [-j N] [--gpu auto|gpu|cpu] [--codec x264|vaapi|nvenc] [--chunk-frames N] [-o fichier]`, mêmes options, mêmes noms de sortie (`out/<Titre>[_brouillon][_ids].mp4`), même son (tranche contiguë pour `--only`) que la version TypeScript. Vidéos identiques à ffprobe près : codec, profil, taille, format de pixels, étiquettes BT.709, cadence, nombre d'images, durée.
- **Cache de morceaux plus juste** : modifier une scène, un module partagé, le titre ou une image de `media/` refait les mêmes morceaux que la version TypeScript ; reformater une scène ou n'en changer qu'un commentaire n'en refait aucun. Les morceaux de la version TypeScript ne sont pas repris (un rendu complet la première fois).
- **Ctrl+C puis relance reprend** : les morceaux finis restent, aucun fichier partiel ; l'arrêt est immédiat.
- **Couleurs fidèles** : les images vont à ffmpeg sans passer par JPEG ; la légère teinte verte que la version TypeScript donnait aux gris disparaît.
- **Plus rapide** (rendu logiciel des deux côtés, machine de développement à 4 cœurs) : `studio-demo` (103 s, 3 094 images 1080p) en 4 min contre 10 min ; le modèle en 57 s contre 151 s, et en brouillon 27 s contre 72 s. Le gain sur GPU reste à mesurer sur la machine de référence.
- **`make`** : voix (avec une clé), timeline, musique, rendu, comme avant. **`check <vidéo> t…`** : planche des images de la vidéo finale. **`doctor`** : ffmpeg, ffprobe, encodeurs, adaptateurs GPU vus par `wgpu`, celui que prendrait un rendu, Rust ; plus de Node.js, Chromium ni Python.
- Une scène qui boucle n'immobilise plus le rendu : après 2 minutes sans image, il s'arrête en nommant le segment et l'instant.

### Migration Rust

- **Crate** `studio-render` : découpage et clés de cache (`PIPELINE_VERSION` 3), empreintes des scènes sur les jetons et la fermeture des modules (`proc-macro2`), empreinte des crates de dessin calculée à la compilation, workers à deux fils (scène et GPU, couche 2D et ffmpeg) sur un périphérique `wgpu` partagé, encodeurs ffmpeg en RGBA brut, concaténation et mixage, `stills`, `check`, `doctor`. ADR 0017. `studio-cli` ne dépend plus que de lui pour l'image.
- **Parité vérifiée** (`cargo xtask render-parity`) : métadonnées ffprobe identiques pour le modèle et `studio-demo` ; images échantillonnées à 10, 50 et 90 % de chaque segment comparées à l'image du studio TypeScript avant encodage : modèle 12 sur 12, `studio-demo` 45 sur 48 (l'ouverture à mi-morphose connue depuis P3, et deux nuages de particules où les deux vidéos dépassent le seuil par le bruit d'x264) ; scénarios de cache sur `studio-demo` : scène 277 images re-rendues des deux côtés, `shared.rs` 671, titre 3 094, image 124, scène reformatée 277 contre 0 ; reprise : code 130, aucun morceau partiel, seuls les morceaux manquants rendus à la relance.
- **Mémoire** : 295 Mo pour un worker, environ 140 Mo par worker de plus (hors processus ffmpeg), sur `studio-demo` en 1080p.
- **Pas encore fait** : P0 (machine de référence, GPU matériel : les objectifs de vitesse de la section 9 du plan se mesurent là) ; `tout-est-code` et le shader personnalisé (P6) ; aperçu et interface (P7).
- **Scènes portées** : inchangé (modèle et `studio-demo`).

## [2.0.0-alpha.4] — 2026-11-27

Incrustations et plans sans code natifs (phase P4 du [plan](docs/migration-rust.md)) : `stills` donne l'image complète sans navigateur. Oracle : studio TypeScript 1.8.1.

- **`stills` complet** : `studio-rs stills <projet> [t…] [--gpu auto|gpu|cpu] [--layer 3d|ui|all]`. Par défaut l'image de la vidéo : scène, plan sans code, carton de titre, chapitre, accroche, sous-titres (ligne ou mot à mot), phrase de fin, générique, fondus au noir et vignette. `--layer ui` donne la couche 2D seule sur fond noir, sans GPU ni compilation des scènes ; `--layer 3d` la scène seule.
- **Les dix plans sans code** : image (mouvements de caméra, `cover` et `contain` avec fond flouté), clip vidéo (découpé par ffmpeg en cache dans `.studio/frames/`), titre, citation, chiffre clé qui compte, liste, étapes, barres, courbe, frise. Légende et crédit d'image compris.
- **`styles.css` du projet appliqué** aux accroches et sous-titres (tailles, graisses, marges, position, fond) ; une règle hors de ce périmètre est signalée au lieu d'être ignorée en silence.
- **Italique** (`<i>`, `<em>`) dans les accroches, chapitres et génériques, incliné comme Chromium le fait pour Space Grotesk.
- **Grec, flèches, signes mathématiques** : dessinés avec une police de secours embarquée (Inter) au lieu d'un carré vide ; même rendu sur toute machine.
- **Plus rapide** : planche de `studio-demo` (16 images complètes) en 3,3 à 4,0 s contre 6,8 à 6,9 s, et 1,8 s pour la couche 2D seule (rendu logiciel des deux côtés, machine de développement à 4 cœurs).
- `cargo xtask scene-parity <projet> --all` compare l'image complète ; `cargo xtask overlay-parity` compare la couche 2D de tout le corpus.

### Migration Rust

- **Crate** `studio-overlay` : mise en page façon Blink (pixels CSS, `LayoutUnit`, demi-interligne, calage des glyphes), peinture tiny-skia en couches, cascade des règles des accroches et sous-titres, plans sans code, découpe des clips. ADR 0016.
- **Parité vérifiée** (écart moyen sur 255) : incrustations en paysage et portrait, avec et sans `styles.css` de `studio-demo`, 7 instants chacun (0,01 à 0,09) ; dix plans à 21 instants dans les deux orientations (0,004 à 0,36) ; image complète du modèle à 4 instants (0,20 à 0,37) ; couche 2D des 16 projets du corpus, chaque segment à 10, 50 et 90 % (`cargo xtask overlay-parity`) : 593 images sur 600 sous les seuils ; image complète de `studio-demo` (`scene-parity --all`) : 44 sur 45, l'écart restant étant celui de P3.
- **Écarts acceptés** (registre de parité) : règles de `styles.css` hors périmètre ; balises HTML autres que `small`, `b`, `i`, `br` ; images AVIF et SVG ; police de secours embarquée au lieu de celle du système (les 7 images du corpus hors seuils montrent « γ » et « × », que le Chromium de comparaison prenait dans Carlito) ; rééchantillonnage des images par tiny-skia.
- **Pas encore fait** : P0 (machine de référence, GPU matériel) ; rendu vidéo, `make`, `check`, `doctor` (P5) ; `tout-est-code` et le shader personnalisé (P6) ; aperçu et interface (P7).
- **Scènes portées** : inchangé (modèle et `studio-demo`).

## [2.0.0-alpha.3] — 2026-11-27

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

## [2.0.0-alpha.2] — 2026-11-26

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

## [2.0.0-alpha.1] — 2026-11-26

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

## [1.8.1] — 2026-11-10

Dernière version du studio TypeScript (`studio`), premier commit de ce dépôt. Son historique (versions 1.0 à 1.8.1) est dans le `CHANGELOG.md` de l'étiquette `v1.8.1`.

[Non publié]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.9...HEAD
[2.0.0-alpha.9]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.8...v2.0.0-alpha.9
[2.0.0-alpha.8]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.7...v2.0.0-alpha.8
[2.0.0-alpha.7]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.6...v2.0.0-alpha.7
[2.0.0-alpha.6]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.5...v2.0.0-alpha.6
[2.0.0-alpha.5]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.4...v2.0.0-alpha.5
[2.0.0-alpha.4]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.3...v2.0.0-alpha.4
[2.0.0-alpha.3]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.2...v2.0.0-alpha.3
[2.0.0-alpha.2]: https://github.com/hdg-zero/studio-video/compare/v2.0.0-alpha.1...v2.0.0-alpha.2
[2.0.0-alpha.1]: https://github.com/hdg-zero/studio-video/compare/v1.8.1...v2.0.0-alpha.1
[1.8.1]: https://github.com/hdg-zero/studio-video/releases/tag/v1.8.1
