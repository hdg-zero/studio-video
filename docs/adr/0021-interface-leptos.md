# 0021. Interface web en Leptos : portage et contrôle de parité

**Statut** : Acceptée (2026-12-03, phase P8 ; met en œuvre l'ADR 0007)

## Contexte

Le front-end de la version TypeScript (Preact, environ 6 200 lignes) était servi par le serveur Rust depuis P7. La phase P8 le remplace par un front-end Rust sans changer ce que voit et fait l'utilisateur : mêmes écrans, mêmes textes, mêmes requêtes, même `capsule.json` écrit.

## Décision

- **Leptos 0.8 en rendu côté client**, crate binaire `chronophone-ui` compilé pour `wasm32-unknown-unknown`, puis `wasm-bindgen` (cible `web`). La version de la CLI `wasm-bindgen` doit être celle du verrou : la dépendance est épinglée (`=0.2.130`) et `cargo xtask ui` le vérifie. `opt-level = "s"`, section des noms retirée : 1,9 Mo de wasm, 650 Ko compressé.
- **Types partagés** : `chronophone-protocol` et `chronophone-core` (compilé pour wasm : le seul appel propre à Unix, `symlink`, est conditionnel) ; les nombres et arrondis affichés passent par `chronophone_core::js`, comme côté serveur.
- **Brouillon de capsule en `serde_json::Value`** (ordre des clés de `indexmap`) : une clé existante garde sa place, une clé nouvelle va à la fin, une clé retirée disparaît sans décaler les autres, comme l'opérateur de décomposition de JavaScript. C'est ce qui rend `capsule.json` identique à l'octet. Le brouillon n'est pas typé : il doit pouvoir être invalide (l'erreur s'affiche en rouge, comme avant).
- **État global** : quelques signaux (`RwSignal`, `Copy`) dans des `OnceLock`, créés sous un propriétaire racine qui vit autant que la page (`store::global`) ; créés sous le premier composant qui les lit, ils seraient libérés avec lui. Le flux SSE alimente le magasin (`store`) ; l'adresse (`#/projet/étape`) est un signal (`router`).
- **Styles et polices** : les feuilles de la version TypeScript, inchangées, concaténées dans l'ordre de `styles.css` ; polices woff2 servies depuis `assets/` (OFL, licences jointes).
- **Construction** : `cargo xtask ui [--dev]` écrit `ui/dist` (non versionné), servi par `studio-rs ui` (`STUDIO_UI_DIST` reste possible).
- **Assistant** : P9 (ADR 0022). En P8, le panneau montrait l'état « indisponible » que renvoyait le serveur.
- **Écarts de texte volontaires** (le studio Rust n'a ni navigateur, ni WebGL, ni scènes TypeScript) : `studio ui` → `studio-rs ui` ; diagnostic « GPU, ffmpeg, compilateur Rust » ; « workers » au lieu de « navigateurs » ; « Rendu » au lieu de « Rendu WebGL » ; « CPU (rasteriseur logiciel) » ; « · rendu : » au lieu de « · WebGL : » ; `scenes/<id>.rs` dans les infobulles et les consignes. Liste tenue dans le registre de parité et dans `WORDING` du script de parité.

## Contrôle de parité

`cargo xtask ui-parity` (`crates/chronophone-ui/e2e/parity.mjs`, Playwright de l'oracle) lance deux fois le même serveur Rust, l'un avec le front-end TypeScript, l'autre avec le front-end Rust, chacun sur sa copie des projets, et rejoue six scénarios (accueil et nouveau projet, édition de la narration, plans sans code, capsule invalide, réglages, étapes jusqu'au rendu partiel et au journal). À chacun des 19 points de contrôle il compare :

- les requêtes qui modifient (méthode, chemin, corps JSON) ;
- `capsule.json`, à l'octet ;
- le texte de la zone principale (heures, durées, débits, dossiers temporaires et empreintes de bibliothèque masqués ; écarts de texte volontaires appliqués au côté TypeScript) ;
- une capture d'écran (écart de pixels mesuré, seuil d'alerte à 2 %).

Toute erreur JavaScript ou panique wasm dans une page fait échouer la suite.

## Options écartées

- **Yew, Dioxus** : Leptos a la réactivité fine la plus proche des hooks de Preact (pas de rendu global à chaque changement) et le rendu côté client le plus léger.
- **Brouillon typé (`Capsule`)** : une capsule en cours d'édition est souvent invalide, et la sérialisation typée réordonnerait les clés.
- **Comparer les DOM** : la structure diffère légitimement (commentaires de Leptos, ordre des attributs) ; texte visible et captures suffisent et ne cassent pas pour rien.
- **Rapprocher les deux interfaces sous le serveur TypeScript** : les deux interfaces sous le même serveur Rust isolent le front-end, seul objet de la comparaison.

## Conséquences

- Une cible wasm32 et la CLI `wasm-bindgen` dans la chaîne (cible déclarée dans `rust-toolchain.toml`) ; `cargo xtask check` passe aussi clippy sur le code wasm.
- Plus de Node.js pour construire ni servir le studio ; Node ne sert plus qu'aux suites de parité.
- Piège de `reactive_graph` noté pour la suite : `Memo::track()` sur un mémo jamais lu ne s'abonne à rien ; dans un effet, lire par `.get()`.
