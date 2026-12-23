# Chronophone

Chronophone fabrique des capsules vidéo narrées : une capsule est écrite dans `capsule.json`, avec des scènes en Rust, et Chronophone produit la voix off, la timeline, la musique et la vidéo. Le nom vient du chronophone Gaumont (1902), qui synchronisait l'image projetée et la voix enregistrée. C'est la réécriture native, en Rust de bout en bout, du « studio vidéo » TypeScript (version 1.8.1).

**État : bascule (phase P10 du [plan de migration](docs/migration-rust.md)), après `2.0.0-alpha.9`.** Toutes les commandes et l'interface web sont portées, sans navigateur, Node.js ni Python, et une application de bureau native (`chronophone app`) remplace la page web : mêmes fichiers que la version TypeScript pour les étapes sans image (écarts voulus : [registre de parité](docs/parity-backlog.md)), même musique échantillon pour échantillon, scènes écrites en Rust et rendues sur le GPU, incrustations et vidéo natives, aperçu rendu par le serveur, interface en Rust (Leptos), assistant qui écrit et vérifie des scènes Rust. La commande s'appelle `chronophone` ; les deux versions s'utilisent sur les mêmes projets.

## Prérequis

- Linux, [rustup](https://rustup.rs) (la chaîne est épinglée par `rust-toolchain.toml`) ;
- ffmpeg et ffprobe : encodage des vidéos, rééchantillonnage des voix, normalisation du mixage (EBU R128) ;
- un GPU Vulkan ou OpenGL (sinon rendu logiciel, plus lent) ; pour `--gpu cpu` et la suite de tests complète, le rasteriseur logiciel lavapipe (Arch : `vulkan-swrast`) ;
- pour l'application de bureau : ALSA (Arch : `alsa-lib`), `libxkbcommon`, Wayland ou X11 ; `xdg-desktop-portal` pour le sélecteur de fichiers ;
- `OPENROUTER_API_KEY` dans l'environnement, seulement pour générer des voix et pour l'assistant (jamais dans un fichier).

## Installation

```bash
bash scripts/setup.sh   # chaîne Rust et cible wasm, wasm-bindgen, chronophone en release, interface web,
                        # SDK des scènes en cache, lien ~/.local/bin/chronophone, diagnostic
chronophone --version
```

Le script se relance sans risque. À la main : `cargo build --release --locked -p chronophone-cli`, `cargo install wasm-bindgen-cli --version 0.2.130 --locked` (une fois), `cargo xtask ui`. Paquet Arch : `makepkg -si` dans `packaging/arch/` (installation dans `/usr/share/chronophone`, projets par défaut dans `~/Projets/videos`).

Le binaire trouve son installation (modèle, interface, SDK des scènes) à partir de son propre chemin ; `CHRONOPHONE_HOME` la désigne autrement, `CHRONOPHONE_PROJECTS` désigne le dossier des projets (les anciens noms `STUDIO_HOME`, `STUDIO_PROJECTS`… restent lus quand les nouveaux sont absents). Le studio TypeScript (commande `studio`) peut rester installé à côté : les deux commandes ne portent plus le même nom.

## Commandes portées

| Commande                                                     | Rôle                                                       |
| ------------------------------------------------------------ | ---------------------------------------------------------- |
| `new <nom> [--title] [--dir] [--vertical]`                   | crée un projet depuis `templates/capsule`                  |
| `short <projet> [--segments a,b] [--name] [--title] [--dir]` | tire une vidéo verticale courte de quelques segments       |
| `projects`, `status <projet>`                                | liste les projets ; état et prochaine étape d'un projet    |
| `tts <projet> [--only] [--force] [--check]`                  | voix off, en parallèle, avec cache par contenu             |
| `voicecheck <projet>`                                        | détecte un clip prononcé par une autre voix                |
| `voices [--lang] [--query] [--n]`                            | cherche une voix fixe dans la bibliothèque Fish Audio      |
| `timeline <projet> [--estimate]`                             | calcule la timeline (la voix pilote les durées)            |
| `music <projet> [--no-voice]`                                | synthétise la musique et la mixe sous la voix              |
| `build <projet>`                                             | compile les scènes Rust du projet                          |
| `stills <projet> [t…] [--layer 3d\|ui\|all]`                 | quelques images et une planche contact                     |
| `render <projet> [--draft] [--only] [-j] [--gpu] [--codec]`  | vidéo MP4 ou MKV, sous-titres incrustés, en `.srt` ou en piste |
| `make <projet> [options de render]`                          | voix (avec une clé), timeline, musique, rendu              |
| `check <vidéo> t…`, `doctor`                                 | images de la vidéo finale ; vérification de l'installation |
| `preview <projet> [--port 8124]`                             | aperçu dans le navigateur, rechargé à chaque modification  |
| `app [projet]`                                               | application de bureau (fenêtre native, sans navigateur)    |
| `ui [--port 8123] [--host 127.0.0.1]`                        | interface web                                              |
| `clean <projet>`, `schema`, `help [commande]`                | cache, schéma JSON de `capsule.json`, aide                 |

Toutes acceptent `--json` (stdout ne contient alors qu'un document JSON, le résultat ou `{"error": …}`) et `--verbose`. Codes de sortie : `0`, `1` en erreur, `130` interrompu. Le contrat est celui de la version TypeScript, décrit dans [AGENTS.md](AGENTS.md).

`app` ouvre la fenêtre de Chronophone (ADR 0024) : projets, les cinq étapes, aperçu dessiné par le moteur, planche contact, rendus, tâches et journal, assistant. Tout s'exécute dans le processus, sans serveur ni navigateur ; une vidéo rendue s'ouvre dans le lecteur du système. Son : ALSA ; import de médias : portail XDG. Lancer `app` depuis un terminal où `OPENROUTER_API_KEY` est définie pour les voix et l'assistant ; les conversations sont gardées dans `~/.local/share/chronophone/conversations/`, le modèle et la recherche web choisis dans `~/.config/chronophone/app.json`.

`ui` sert l'interface construite par `cargo xtask ui` (`<CHRONOPHONE_HOME>/ui/dist`, ou le dossier désigné par `CHRONOPHONE_UI_DIST`). Son assistant passe par OpenRouter : lancer `ui` depuis un terminal où `OPENROUTER_API_KEY` est définie (`BRAVE_API_KEY` ou `TAVILY_API_KEY` pour la recherche web) ; il vérifie ses propositions (capsule, `cargo check` des scènes) avant de les proposer. Écrire une scène : [docs/scenes.md](docs/scenes.md).

## Développement

```bash
cargo xtask check                                   # format, clippy, tests (et cargo deny s'il est installé)
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask parity   # parité contre la version TypeScript
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask ui-parity   # les deux interfaces, mêmes scénarios
```

Voir [docs/development.md](docs/development.md) et [CONTRIBUTING.md](CONTRIBUTING.md). Documentation : [docs/README.md](docs/README.md). Historique : [CHANGELOG.md](CHANGELOG.md).

## Licence

[Apache 2.0](LICENSE).
