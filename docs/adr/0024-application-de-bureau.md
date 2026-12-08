# 0024. Application de bureau native (egui)

**Statut** : Acceptée (2026-12-04, phase P10)

## Contexte

Depuis P8, l'interface de Chronophone est une page web : `chronophone ui` lance un serveur HTTP local (`chronophone-server`), qui sert un front-end Leptos compilé en wasm (`chronophone-ui`, ADR 0021) et un aperçu rendu par le serveur (ADR 0020). C'était le chemin le plus court vers la parité avec la version TypeScript, dont l'interface était une page web.

Le mainteneur veut une application autonome, entièrement en Rust, sans navigateur. La page web impose un navigateur ouvert à côté, une cible wasm et la CLI `wasm-bindgen` dans la chaîne de construction, un serveur HTTP avec ses contrôles d'hôte et d'origine, et une sérialisation de chaque échange entre deux processus qui partagent pourtant le même code.

## Décision

- **Une fenêtre native, `chronophone app [projet]`**, crate `chronophone-app` (egui et eframe 0.38, rendu wgpu). Mise en page de l'interface web : la liste des projets à gauche, le projet ouvert au milieu avec les cinq étapes, le tiroir de l'assistant à droite, les tâches et le journal en bas.
- **Tout dans le processus, sans HTTP** : les projets sont lus et écrits par `chronophone-studio` (services que partagent le serveur et l'application : lecture du projet, validation et écriture de `capsule.json`, import de médias, file des tâches, surveillance des fichiers) ; les étapes tournent dans la même file de tâches que sous `ui` ; l'assistant appelle `chronophone-ai` directement (même flux d'événements, mêmes vérifications, même application et annulation).
- **Aperçu dessiné par le moteur lui-même** (`chronophone_studio::preview`) : une image RGBA du moteur devient une texture egui, sans JPEG ni WebSocket. Pendant la lecture, l'horloge est celle du son (le mixage joué par rodio), comme le lecteur de la page suivait l'élément audio.
- **Son** : rodio (lecture seule, ALSA sous Linux). Le périphérique s'ouvre au premier son joué : une machine sans sortie audio ouvre quand même la fenêtre.
- **Travail en arrière-plan** : lectures, écritures, décodage d'images et compilations passent par le runtime Tokio de la CLI (`spawn_blocking`) ; leur résultat revient par une case (`Slot`) relevée à l'image suivante, et réveille la fenêtre. Rien de lent ne s'exécute dans la boucle d'affichage.
- **Brouillon de la capsule en `serde_json::Value`**, comme dans l'interface web (ADR 0021) : même ordre des clés, même `capsule.json` à l'octet ; enregistrement automatique 800 ms après la dernière modification, Ctrl+S immédiat, bannière de conflit quand le fichier change ailleurs.
- **Données de l'utilisateur** : conversations de l'assistant dans `$XDG_DATA_HOME/chronophone/conversations/<projet>.json` (même JSON que celui que la page gardait dans `localStorage`) ; choix du modèle et de la recherche web dans `$XDG_CONFIG_HOME/chronophone/app.json`. Les clés d'API restent dans l'environnement, jamais dans un fichier.
- **Polices et icônes** : les polices de l'interface web (Space Grotesk, JetBrains Mono), avec Inter en secours pour les symboles ; icônes vectorielles de l'interface web, rastérisées par tiny-skia à la taille d'affichage.
- **Tests** : `egui_kittest` pilote la fenêtre comme un utilisateur (clics, saisie, accessibilité exigée de chaque contrôle) avec un rendu wgpu réel ; `CHRONOPHONE_APP_SHOTS=<dossier>` écrit une capture de chaque écran vérifié. Aucun test n'appelle d'API payante : l'assistant y est testé sans clé, puis sur une proposition déjà vérifiée (application et annulation).

## Options écartées

- **Tauri, Wry, Electron** : une vue web dans une fenêtre reste un navigateur (WebKitGTK sous Linux), avec le même front-end wasm et un pont entre deux mondes.
- **Dioxus desktop** : même vue web sous Linux.
- **Iced, Slint** : viables ; egui l'emporte par la maturité de ses tests pilotés (`egui_kittest`), son intégration wgpu (le moteur de rendu est déjà en wgpu) et le coût de portage le plus faible d'une interface à formulaires denses.
- **Garder la page et l'ouvrir dans une fenêtre minimale** : ne retire ni le serveur ni la chaîne wasm.

## Conséquences

- Le parcours complet se fait sans navigateur : écrire, voix, musique, aperçu, planche contact, rendus, assistant. Une vidéo rendue s'ouvre dans le lecteur du système (`xdg-open`) ; l'image de couverture d'un rendu est extraite par ffmpeg, déjà requis.
- Dépendances système de la fenêtre : ALSA (`alsa-lib`) pour le son, `libxkbcommon` et Wayland ou X11 pour la fenêtre ; le sélecteur de fichiers de l'import de médias passe par le portail XDG (`xdg-desktop-portal`).
- L'interface web (`chronophone ui`, `chronophone-server`, `chronophone-ui`) est gardée (décision du mainteneur, 2026-12-08) pour le mode serveur : piloter depuis un navigateur une machine de rendu distante. La logique dupliquée (brouillon, ambiances, plans sans code, Markdown, conversation) passera dans un crate commun ; d'ici là, toute nouveauté des formulaires est ajoutée aux deux interfaces.
- La parité visuelle avec la version TypeScript n'est plus contrôlée image par image pour l'application : ses textes et son parcours suivent l'interface web, contrôlée elle par `ui-parity` ; `capsule.json` reste identique à l'octet (même code d'écriture).
