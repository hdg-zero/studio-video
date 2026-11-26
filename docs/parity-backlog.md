# Registre de parité

Deux parties : le **rattrapage** des changements de la version TypeScript publiés pendant la migration (section 8.4 du plan), et les **écarts** volontaires ou acceptés de la version Rust. Une phase ne sort qu'avec son rattrapage soldé pour son périmètre.

## Rattrapage de la version TypeScript

Version de référence des phases P1 et P2 : **1.8.1** (2026-11-10). Aucune version TypeScript publiée depuis.

| Version TS | Changement                                                 | Crates touchés | Test de parité | État                       |
| ---------- | ---------------------------------------------------------- | -------------- | -------------- | -------------------------- |
| À venir    | publication open source (licence, `.gitignore`, documents) | dépôt          | —              | repris (fichiers du dépôt) |

## Écarts de la version Rust

| Domaine       | Écart                                                                                                                                                       | Raison                                                              | Depuis        |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | ------------- |
| Erreurs       | La cause des erreurs de lecture (`cannot read <fichier>: …`) vient de `serde_json` ou du système, pas de V8 ni de Node ; le début du message est identique. | textes propres au moteur JavaScript, sans valeur pour l'utilisateur | alpha.1       |
| `tts`         | Après un échec, aucune nouvelle requête ; les requêtes en cours sont attendues et leurs clips inscrits au manifeste.                                        | la version TS pouvait payer des clips sans les enregistrer          | alpha.1       |
| Commandes     | `stills`, `render`, `make`, `check`, `doctor`, `preview`, `ui` : « pas encore porté (phase …) ».                                                            | périmètre des phases P1 et P2                                       | alpha.1 → P7  |
| Ajouts        | `studio-rs --version` (`-V`) ; variables `STUDIO_OPENROUTER_URL` et `STUDIO_FISH_URL` (faux serveurs des tests).                                            | plan, section 12 ; tests sans API payante                           | alpha.1       |
| Binaire       | `studio-rs` au lieu de `studio`.                                                                                                                            | cohabitation jusqu'à la bascule                                     | alpha.1 → P10 |
| `new`         | Le modèle copie encore les scènes TypeScript de la version 1.8.1.                                                                                           | identique à la version TS tant que les scènes Rust n'existent pas   | alpha.1 → P3  |
| `music`       | Sans `timeline.json` : « no timeline: run `studio timeline <projet>` first » au lieu de la trace Python et de « python3 exited with code 1 ».                   | message utile ; plus de processus Python                            | alpha.2       |
| `music`       | `music.seed` négatif refusé avec un message (« must be a non-negative integer ») ; numpy levait `ValueError` (trace Python).                                 | même refus, message lisible                                         | alpha.2       |
| `music`       | Les avertissements de numpy (`RuntimeWarning` : moyenne d'une tranche vide…) ne sont plus écrits dans le journal.                                            | bruit propre à numpy                                                | alpha.2       |
| `music`       | Lignes de niveaux sur les mêmes calculs ; une valeur pile à mi-chemin d'un dixième de dB peut s'arrondir de l'autre côté (somme des carrés dans un autre ordre). | tolérance du plan : ±0,1 dB                                          | alpha.2       |
| `voicecheck`  | Clip suspect : « voice check failed: N suspicious clip(s) » au lieu de « python3 exited with code 1 » ; aucun clip : « no voice clip to check… » au lieu de l'erreur d'argparse. | message utile                                                       | alpha.2       |
| `voicecheck`  | Un clip d'exactement 2 048 échantillons donne « nan » ; numpy plantait (`np.stack` d'une liste vide).                                                        | cas limite                                                          | alpha.2       |
| `--verbose`   | `music` donne la durée de chaque étape (synthèse, réverbération, mixage, loudnorm).                                                                          | mesure des performances                                             | alpha.2       |
| `status`      | `scene` vaut vrai pour `scenes/<id>.rs` comme pour `scenes/<id>.ts`.                                                                                        | projets des deux formats                                            | alpha.1       |

## Comportements de la version TypeScript reproduits volontairement

Ils surprennent, mais les changer casserait la compatibilité des fichiers ou des scripts :

- l'analyse des arguments suit `node:util.parseArgs` (messages en anglais, `-v=1` refusé, valeur commençant par `-` ambiguë) ;
- `OPENROUTER_API_KEY` définie mais vide masque `OR_KEY` et `key_or` (opérateur `??`) ;
- un objet JSON écrit place ses clés entières (`"2"`, `"10"`) en premier, comme tout objet JavaScript ;
- un tableau trop long n'affiche pas les erreurs de ses éléments, un tableau trop court si (zod 4) ;
- les liens symboliques copiés par `short` et `new` pointent vers leur cible résolue, comme `fs.cp`.
