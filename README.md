# Studio vidéo (Rust)

Réécriture native, en Rust de bout en bout, du studio de capsules vidéo narrées (version TypeScript 1.8.1). Une capsule est écrite dans `capsule.json` ; le studio produit la voix off, la timeline, la musique et la vidéo.

**État : `2.0.0-alpha.9`, phase P9 du [plan de migration](docs/migration-rust.md).** Toutes les commandes et l'interface web sont portées, sans navigateur, Node.js ni Python : mêmes fichiers, au même octet, que la version TypeScript pour les étapes sans image, même musique échantillon pour échantillon, scènes écrites en Rust et rendues sur le GPU, incrustations et vidéo natives, aperçu rendu par le serveur, interface en Rust (Leptos), assistant qui écrit et vérifie des scènes Rust. Reste la bascule (P10) ; les deux outils s'utilisent sur les mêmes projets.

## Prérequis

- Linux, [rustup](https://rustup.rs) (la chaîne est épinglée par `rust-toolchain.toml`) ;
- ffmpeg et ffprobe : encodage des vidéos, rééchantillonnage des voix, normalisation du mixage (EBU R128) ;
- un GPU Vulkan ou OpenGL (sinon rendu logiciel, plus lent) ;
- `OPENROUTER_API_KEY` dans l'environnement, seulement pour générer des voix (jamais dans un fichier).

## Installation

```bash
cargo install --locked --path crates/studio-cli   # installe `studio-rs` dans ~/.cargo/bin
studio-rs --version
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # une fois, pour l'interface web
cargo xtask ui                                      # construit l'interface dans ui/dist
```

Jusqu'à la bascule (phase P10), le binaire s'appelle `studio-rs` pour cohabiter avec `studio` (TypeScript). `STUDIO_HOME` désigne ce dépôt quand le binaire est installé ailleurs (modèle de projet, schéma) ; `STUDIO_PROJECTS` désigne le dossier des projets.

## Commandes portées

| Commande                                                     | Rôle                                                    |
| ------------------------------------------------------------ | ------------------------------------------------------- |
| `new <nom> [--title] [--dir] [--vertical]`                   | crée un projet depuis `templates/capsule`               |
| `short <projet> [--segments a,b] [--name] [--title] [--dir]` | tire une vidéo verticale courte de quelques segments    |
| `projects`, `status <projet>`                                | liste les projets ; état et prochaine étape d'un projet |
| `tts <projet> [--only] [--force] [--check]`                  | voix off, en parallèle, avec cache par contenu          |
| `voicecheck <projet>`                                        | détecte un clip prononcé par une autre voix             |
| `voices [--lang] [--query] [--n]`                            | cherche une voix fixe dans la bibliothèque Fish Audio   |
| `timeline <projet> [--estimate]`                             | calcule la timeline (la voix pilote les durées)         |
| `music <projet> [--no-voice]`                                | synthétise la musique et la mixe sous la voix           |
| `build <projet>`                                             | compile les scènes Rust du projet                       |
| `stills <projet> [t…] [--layer 3d\|ui\|all]`                 | quelques images et une planche contact                  |
| `render <projet> [--draft] [--only] [-j] [--gpu] [--codec]`  | vidéo MP4, en parallèle, avec cache par morceaux        |
| `make <projet> [options de render]`                          | voix (avec une clé), timeline, musique, rendu           |
| `check <vidéo> t…`, `doctor`                                 | images de la vidéo finale ; vérification de l'installation |
| `preview <projet> [--port 8124]`                             | aperçu dans le navigateur, rechargé à chaque modification |
| `ui [--port 8123] [--host 127.0.0.1]`                        | interface web                                           |
| `clean <projet>`, `schema`, `help [commande]`                | cache, schéma JSON de `capsule.json`, aide              |

Toutes acceptent `--json` (stdout ne contient alors qu'un document JSON, le résultat ou `{"error": …}`) et `--verbose`. Codes de sortie : `0`, `1` en erreur, `130` interrompu. Le contrat est celui de la version TypeScript, décrit dans [AGENTS.md](AGENTS.md).

`ui` sert l'interface construite par `cargo xtask ui` (`<STUDIO_HOME>/ui/dist`, ou le dossier désigné par `STUDIO_UI_DIST`). Son assistant passe par OpenRouter : lancer `ui` depuis un terminal où `OPENROUTER_API_KEY` est définie (`BRAVE_API_KEY` ou `TAVILY_API_KEY` pour la recherche web) ; il vérifie ses propositions (capsule, `cargo check` des scènes) avant de les proposer. Écrire une scène : [docs/scenes.md](docs/scenes.md).

## Développement

```bash
cargo xtask check                                   # format, clippy, tests (et cargo deny s'il est installé)
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask parity   # parité contre la version TypeScript
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask ui-parity   # les deux interfaces, mêmes scénarios
```

Voir [docs/development.md](docs/development.md) et [CONTRIBUTING.md](CONTRIBUTING.md). Documentation : [docs/README.md](docs/README.md). Historique : [CHANGELOG.md](CHANGELOG.md).

## Licence

[Apache 2.0](LICENSE).
