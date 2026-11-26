# Registre de parité

Deux parties : le **rattrapage** des changements de la version TypeScript publiés pendant la migration (section 8.4 du plan), et les **écarts** volontaires ou acceptés de la version Rust. Une phase ne sort qu'avec son rattrapage soldé pour son périmètre.

## Rattrapage de la version TypeScript

Version de référence de la phase P1 : **1.8.1** (2026-11-10).

| Version TS | Changement                                                 | Crates touchés | Test de parité | État                       |
| ---------- | ---------------------------------------------------------- | -------------- | -------------- | -------------------------- |
| À venir    | publication open source (licence, `.gitignore`, documents) | dépôt          | —              | repris (fichiers du dépôt) |

## Écarts de la version Rust

| Domaine       | Écart                                                                                                                                                       | Raison                                                              | Depuis        |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | ------------- |
| Erreurs       | La cause des erreurs de lecture (`cannot read <fichier>: …`) vient de `serde_json` ou du système, pas de V8 ni de Node ; le début du message est identique. | textes propres au moteur JavaScript, sans valeur pour l'utilisateur | alpha.1       |
| `tts`         | Après un échec, aucune nouvelle requête ; les requêtes en cours sont attendues et leurs clips inscrits au manifeste.                                        | la version TS pouvait payer des clips sans les enregistrer          | alpha.1       |
| `tts --check` | Refusé avant toute requête tant que l'audio n'est pas porté.                                                                                                | ne pas payer des voix pour échouer ensuite                          | alpha.1 → P2  |
| Commandes     | `music`, `voicecheck`, `stills`, `render`, `make`, `check`, `doctor`, `preview`, `ui` : « pas encore porté (phase …) ».                                     | périmètre de la phase P1                                            | alpha.1 → P7  |
| Ajouts        | `studio-rs --version` (`-V`) ; variables `STUDIO_OPENROUTER_URL` et `STUDIO_FISH_URL` (faux serveurs des tests).                                            | plan, section 12 ; tests sans API payante                           | alpha.1       |
| Binaire       | `studio-rs` au lieu de `studio`.                                                                                                                            | cohabitation jusqu'à la bascule                                     | alpha.1 → P10 |
| `new`         | Le modèle copie encore les scènes TypeScript de la version 1.8.1.                                                                                           | identique à la version TS tant que les scènes Rust n'existent pas   | alpha.1 → P3  |
| `status`      | `scene` vaut vrai pour `scenes/<id>.rs` comme pour `scenes/<id>.ts`.                                                                                        | projets des deux formats                                            | alpha.1       |

## Comportements de la version TypeScript reproduits volontairement

Ils surprennent, mais les changer casserait la compatibilité des fichiers ou des scripts :

- l'analyse des arguments suit `node:util.parseArgs` (messages en anglais, `-v=1` refusé, valeur commençant par `-` ambiguë) ;
- `OPENROUTER_API_KEY` définie mais vide masque `OR_KEY` et `key_or` (opérateur `??`) ;
- un objet JSON écrit place ses clés entières (`"2"`, `"10"`) en premier, comme tout objet JavaScript ;
- un tableau trop long n'affiche pas les erreurs de ses éléments, un tableau trop court si (zod 4) ;
- les liens symboliques copiés par `short` et `new` pointent vers leur cible résolue, comme `fs.cp`.
