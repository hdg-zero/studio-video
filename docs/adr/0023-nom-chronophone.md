# 0023. Le nom : Chronophone

**Statut** : Acceptée (2026-12-04, phase P10)

## Contexte

La version TypeScript s'appelait « Studio vidéo » et sa commande `studio`. Le nom est générique : il ne dit pas ce que fait l'outil, ne se distingue pas dans une recherche et entre en collision avec d'autres outils (`studio` est un nom courant de binaire). La bascule vers 2.0.0 est le dernier moment où renommer ne coûte presque rien : aucune version stable de la réécriture n'est publiée.

Noms examinés le 2026-12-04, vérifiés sur le web, GitHub, crates.io, npm, PyPI et les dépôts officiels d'Arch Linux :

- **Praxino** (praxinoscope d'Émile Reynaud) : écarté, trop proche de Praxinos, coopérative française qui édite des logiciels d'animation 2D ;
- **Mutoscope** : écarté, `mutoscope.app` et un projet d'explications animées portent déjà ce nom ;
- **Kinora** : écarté, nom d'un outil de tableaux de bord de tests et d'un logiciel média ;
- **Zootrope** : libre, mais peu distinctif ;
- **Chronophone** : libre partout (aucun paquet, aucun logiciel trouvé).

## Décision

L'outil s'appelle **Chronophone**, d'après le chronophone Gaumont (1902), qui synchronisait l'image projetée et la voix enregistrée : exactement ce que fait l'outil, une narration synchronisée à des images animées.

Ce qui change de nom :

- la commande : `chronophone` (crate `chronophone-cli`) ;
- les crates : `chronophone-core`, `chronophone-scene` (SDK des scènes : `use chronophone_scene::prelude::*`), etc. ;
- les symboles exportés par une bibliothèque de scènes : `chronophone_abi_version`, `chronophone_new`, `chronophone_frame`, `chronophone_free` (les paquets de scènes et leur cache changent aussi de nom, `chronophone-scenes-<projet>-<clé>` dans `~/.cache/chronophone` : chaque projet est recompilé une fois, et une ancienne bibliothèque n'est jamais chargée) ;
- les variables d'environnement : `CHRONOPHONE_HOME`, `CHRONOPHONE_PROJECTS`, `CHRONOPHONE_UI_DIST`, `CHRONOPHONE_AI_MODEL`, `CHRONOPHONE_SCENE_SDK`, `CHRONOPHONE_VAAPI_DEVICE`, `CHRONOPHONE_DEBUG`, `CHRONOPHONE_OPENROUTER_URL`, `CHRONOPHONE_FISH_URL` ;
- le cache utilisateur : `~/.cache/chronophone` (au lieu de `~/.cache/studio-video`, qui peut être supprimé) ;
- le titre de l'interface et l'en-tête `X-Title` envoyé à OpenRouter ;
- le paquet Arch (`chronophone`, installé dans `/usr/share/chronophone`).

Ce qui garde l'ancien nom, pour la compatibilité des projets et des données :

- le dossier de travail des projets, `.studio/` : un projet reste utilisable par les deux versions ;
- le bloc `studio-edits` de l'assistant et ses messages au modèle : c'est le format de réponse du modèle, partagé avec la version TypeScript ;
- les clés `localStorage` de l'interface (`studio.chat.<projet>`, `studio.ai.model`, `studio.ai.web`, `studio.assistant`) : une conversation commencée dans l'une ou l'autre version se poursuit ;
- la graine `studio:backdrop` du fond des capsules : la changer changerait les images ;
- le type `StudioEdit` (une opération sur la capsule), interne ;
- `STUDIO_ORACLE_HOME`, qui désigne le studio TypeScript, l'oracle des suites de parité.

**Anciennes variables lues en repli.** Chaque variable `CHRONOPHONE_<NOM>` est lue d'abord, puis `STUDIO_<NOM>` (`chronophone_core::env`) : une configuration de shell existante continue de fonctionner, et les suites de parité, qui lancent les deux versions avec les mêmes variables `STUDIO_*`, vérifient ce repli à chaque passage.

## Contrôle

Les suites de parité ramènent `chronophone` à `studio` dans la sortie Rust avant de la comparer à celle de la version TypeScript (CLI, API) et, dans l'autre sens, les commandes suggérées par l'interface TypeScript (`ui-parity`) : c'est le seul écart de texte ajouté. `cargo xtask check`, `api_parity` (57 sur 57), la parité de la CLI et `ui-parity` (25 points de contrôle) passent.

## Options écartées

- **Garder `studio`** : générique et sans identité.
- **Renommer aussi `.studio/` et les clés du navigateur** : casserait la compatibilité des projets et des conversations avec la version TypeScript, pour un gain nul (ces noms ne se voient pas).
- **Renommer les variables sans repli** : obligerait à modifier chaque configuration de shell le jour de la mise à jour.

## Conséquences

- Les ADR précédentes nomment désormais les crates `chronophone-*` (chemins à jour) ; leurs décisions ne changent pas. Les sections publiées de `CHANGELOG.md` gardent les noms de leur époque.
- Le dossier du dépôt est renommé `/Projets/videos/chronophone` : le code ne dépend pas de son nom. Après le déplacement, cargo recompile tout une fois (ses empreintes contiennent les chemins absolus), et le lien `~/.local/bin/chronophone` est à refaire (`bash scripts/setup.sh`).
