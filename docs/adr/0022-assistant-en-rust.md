# 0022. Assistant en Rust : vérification des scènes par cargo, contrat partagé

**Statut** : Acceptée (2026-12-04, phase P9)

## Contexte

L'assistant de la version TypeScript (`packages/cli/src/ai/`, environ 2 300 lignes, et son panneau, environ 1 000 lignes) converse avec un modèle par OpenRouter, le projet en contexte. Ses propositions (blocs `studio-edits`, `scene:<id>`, `scene-patch:<id>`) sont vérifiées avant que l'utilisateur les valide : capsule validée par le schéma, scènes empaquetées par esbuild puis typées par le compilateur TypeScript. En cas d'erreur, le studio renvoie les erreurs au modèle (deux corrections au plus) et garde ce qui passe. La version 2 écrit les scènes en Rust (ADR 0001) : la vérification, le prompt et l'inscription d'une nouvelle scène changent ; le reste doit rester identique, côté API comme côté interface.

## Décision

- **Contrat partagé** dans `chronophone_protocol::assistant` : lecture d'une réponse en parties (`parse_answer`, analyseur de blocs écrit à la main), opérations sur la capsule (`StudioEdit`, `apply_edits`, `describe_edit`), plan vérifié, événements du flux (`ChatEvent`), corps des requêtes et leurs schémas (messages de zod). Le serveur et l'interface wasm lisent les réponses avec le même code.
- **Crate serveur `chronophone-ai`** : normalisation tolérante des opérations (`normalize`, port de `normalize.ts`), vérification (`check`), application avec instantané d'annulation dans `.studio/assistant/undo/` (`apply`), client OpenRouter en flux (`openrouter`), recherche web Brave, Tavily ou greffon OpenRouter (`search`), prompt (`prompt`) et conversation (`chat`). Les clés viennent de l'environnement seulement ; les adresses se remplacent par `OPENROUTER_BASE_URL`, `BRAVE_SEARCH_URL`, `TAVILY_SEARCH_URL` (faux serveurs des tests).
- **Scènes vérifiées par `cargo check`** (`chronophone_scenes::check`) : copie de `scenes/` dans le cache, fichiers proposés par-dessus, paquet propre à la vérification, même dossier de compilation que les rendus (le SDK n'est vérifié qu'une fois). Les erreurs du compilateur deviennent « compilation : scenes/x.rs:l:c message », avec l'extrait et l'aide de rustc ; elles sont attribuées à la scène en cause, les autres scènes proposées passent. Le code `unsafe` est refusé avant toute compilation.
- **Nouvelle scène inscrite dans `scenes/lib.rs`** : déclaration `mod` à sa place alphabétique (`#[path]` pour un identifiant à tiret), entrée de `CapsuleDef::new(vec![…])` dans l'ordre des segments ; un `lib.rs` d'une autre forme n'est pas modifié. La version TypeScript faisait de même dans `scenes/index.ts`.
- **Prompt** : mêmes règles et même format de blocs ; le gabarit de scène et le guide sont ceux du SDK Rust (`docs/scenes.md`, lu au lancement), `define_scene("<id>", …)` au lieu de `defineScene('<id>', …)`.
- **Flux** : la conversation envoie ses événements dans un canal ; le corps SSE de la réponse HTTP les lit et porte un `DropGuard` : fermer le flux (bouton stop, page quittée) annule l'appel au modèle, comme `res.on('close')`.
- **Panneau Leptos** : conversation gardée dans `localStorage` sous la même clé et au même format que la version TypeScript (`studio.chat.<projet>`, `studio.ai.model`, `studio.ai.web`), réponse lue en flux (`ReadableStream`), Markdown construit en éléments (jamais de HTML), carte de validation, reprise d'une réponse interrompue.

## Contrôle

- `crates/chronophone-ai/tests/check.rs` : les cas de `check.test.ts` sur une copie du modèle, compilation réelle des scènes.
- `crates/chronophone-cli/tests/assistant.rs` : `studio-rs ui` contre un faux OpenRouter et un faux Brave (les cas de `chat.test.ts`) : correction automatique, recherche web, prompt et cache, réponse coupée, nouvelle tentative et erreur fatale, corrections épuisées, connexion perdue, reprise, puis application et annulation par l'API.
- `api_parity` : routes de l'assistant sans clé, identiques à la version TypeScript (statut et corps), sauf le message du chat qui nomme `studio-rs ui`.
- `cargo xtask ui-parity` : un scénario de l'assistant sur les deux interfaces, contre un faux OpenRouter (proposition, validation, annulation, Markdown, conversation gardée).

Aucun test n'appelle une API payante : les variables de clé sont retirées de l'environnement des serveurs lancés.

## Options écartées

- **Garder esbuild et tsc pour vérifier** : les scènes sont en Rust.
- **Compiler la bibliothèque complète** (`cargo build`) : `cargo check` suffit pour la syntaxe, les types et l'usage du SDK, en une fraction du temps ; le rendu recompile de toute façon.
- **Vérifier dans le dossier de compilation du projet** : un aperçu ouvert le recompilerait ; une copie isole la proposition.

## Conséquences

- Les paquets des scènes portent désormais le nom de leur dossier de cache (`chronophone-scenes-<projet>-<clé>`) : cargo nomme les sorties d'un `cdylib` sans empreinte, et deux projets de même nom (dans deux dossiers) partageaient la même bibliothèque et ses données de fraîcheur dans le dossier de compilation commun. Une recompilation par projet au premier rendu après la mise à jour.
- Écart volontaire : une opération `update` avec `"visual": null` retire le plan du segment ; la version TypeScript échouait sur cette entrée (registre de parité).
