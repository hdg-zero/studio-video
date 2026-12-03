# Registre de parité

Deux parties : le **rattrapage** des changements de la version TypeScript publiés pendant la migration (section 8.4 du plan), et les **écarts** volontaires ou acceptés de la version Rust. Une phase ne sort qu'avec son rattrapage soldé pour son périmètre.

## Rattrapage de la version TypeScript

Version de référence des phases P1 à P5 : **1.8.1** (2026-11-10). Aucune version TypeScript publiée depuis.

| Version TS | Changement                                                 | Crates touchés | Test de parité | État                       |
| ---------- | ---------------------------------------------------------- | -------------- | -------------- | -------------------------- |
| À venir    | publication open source (licence, `.gitignore`, documents) | dépôt          | —              | repris (fichiers du dépôt) |

## Écarts de la version Rust

| Domaine       | Écart                                                                                                                                                       | Raison                                                              | Depuis        |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | ------------- |
| Erreurs       | La cause des erreurs de lecture (`cannot read <fichier>: …`) vient de `serde_json` ou du système, pas de V8 ni de Node ; le début du message est identique. | textes propres au moteur JavaScript, sans valeur pour l'utilisateur | alpha.1       |
| `tts`         | Après un échec, aucune nouvelle requête ; les requêtes en cours sont attendues et leurs clips inscrits au manifeste.                                        | la version TS pouvait payer des clips sans les enregistrer          | alpha.1       |
| Commandes     | `preview`, `ui` : « pas encore porté (phase P7) ».                                                                                                          | périmètre des phases P1 à P5                                        | alpha.1 → P7  |
| `render`      | Cache invalidé une fois (`PIPELINE_VERSION` 3). Une scène reformatée, ou dont seul un commentaire change, ne refait aucun morceau (la version TypeScript les refaisait) ; un module partagé refait les scènes qui l'utilisent par `crate::…`. | empreintes sur les jetons (ADR 0017) | alpha.5 |
| `render`      | Images passées à ffmpeg en RGBA brut au lieu de JPEG (qualité 95 ou 85) : métadonnées identiques, couleurs fidèles à l'image rendue. Le passage par JPEG de la version TypeScript teintait la vidéo (gris neutre 123 de `stills` devenu 120, 122, 119), d'où un écart de 2 à 3 sur 255 entre les deux vidéos sur les aplats ; comparée à l'image avant encodage, la vidéo Rust est aussi fidèle ou plus (`render-parity`). | ADR 0017 | alpha.5 |
| `render`      | `studio-demo` : 45 images échantillonnées sur 48 passent. Hors seuils : l'ouverture à mi-morphose (écart de P3, voir `stills`) et deux images de nuages de particules (8,3 s et 94,6 s) où les deux vidéos dépassent 1 % de pixels au-delà de 24 par le bruit d'encodage x264, la vidéo Rust à 0,06 point de la vidéo TypeScript. | encodage avec pertes ; revue du mainteneur | alpha.5 |
| `render`      | Un worker qui ne finit aucune image pendant 2 minutes arrête le rendu avec le segment et l'instant en cause ; la version TypeScript attendait indéfiniment. | scène qui boucle | alpha.5 |
| `render`      | `-j` règle des workers natifs (une instance des scènes et une couche 2D chacun) et non des navigateurs ; même nombre par défaut. Variable `STUDIO_VAAPI_DEVICE` pour un autre nœud que `/dev/dri/renderD128`. | plus de navigateur | alpha.5 |
| `doctor`      | Vérifie ffmpeg, ffprobe, les encodeurs, les adaptateurs `wgpu`, celui que choisirait un rendu et `cargo` ; plus Node.js, Chromium ni Python. `--refresh-gpu` accepté sans effet (pas de cache de détection). Résumé de `help` : « (ffmpeg, GPU, Rust) ». | plus de navigateur ni de Python | alpha.5 |
| `check`       | Un instant négatif ou non numérique est refusé avec un message ; un instant après la fin de la vidéo est une erreur (la version TypeScript échouait dans la planche contact). | message utile | alpha.5 |
| Ajouts        | `studio-rs --version` (`-V`) ; variables `STUDIO_OPENROUTER_URL` et `STUDIO_FISH_URL` (faux serveurs des tests).                                            | plan, section 12 ; tests sans API payante                           | alpha.1       |
| Binaire       | `studio-rs` au lieu de `studio`.                                                                                                                            | cohabitation jusqu'à la bascule                                     | alpha.1 → P10 |
| Messages      | Les commandes suggérées dans les messages et l'aide (« lancez `studio-rs music` ») nomment `studio-rs`.                                                     | le binaire réellement installé ; `studio` à nouveau en P10          | alpha.7 → P10 |
| `new`         | Le modèle copie des scènes Rust (`scenes/lib.rs`, `intro.rs`, `idee.rs`, `outro.rs`), portées de celles de la version 1.8.1.                                 | format des scènes de la version 2 (ADR 0001)                        | alpha.3       |
| `music`       | Sans `timeline.json` : « no timeline: run `studio timeline <projet>` first » au lieu de la trace Python et de « python3 exited with code 1 ».                   | message utile ; plus de processus Python                            | alpha.2       |
| `music`       | `music.seed` négatif refusé avec un message (« must be a non-negative integer ») ; numpy levait `ValueError` (trace Python).                                 | même refus, message lisible                                         | alpha.2       |
| `music`       | Les avertissements de numpy (`RuntimeWarning` : moyenne d'une tranche vide…) ne sont plus écrits dans le journal.                                            | bruit propre à numpy                                                | alpha.2       |
| `music`       | Lignes de niveaux sur les mêmes calculs ; une valeur pile à mi-chemin d'un dixième de dB peut s'arrondir de l'autre côté (somme des carrés dans un autre ordre). | tolérance du plan : ±0,1 dB                                          | alpha.2       |
| `voicecheck`  | Clip suspect : « voice check failed: N suspicious clip(s) » au lieu de « python3 exited with code 1 » ; aucun clip : « no voice clip to check… » au lieu de l'erreur d'argparse. | message utile                                                       | alpha.2       |
| `voicecheck`  | Un clip d'exactement 2 048 échantillons donne « nan » ; numpy plantait (`np.stack` d'une liste vide).                                                        | cas limite                                                          | alpha.2       |
| `--verbose`   | `music` donne la durée de chaque étape (synthèse, réverbération, mixage, loudnorm).                                                                          | mesure des performances                                             | alpha.2       |
| `status`      | `scene` vaut vrai pour `scenes/<id>.rs` comme pour `scenes/<id>.ts`.                                                                                        | projets des deux formats                                            | alpha.1       |
| `stills`      | `sample_points` (nuage tiré d'un dessin 2D) : sur les bords en biais, la couverture de tiny-skia diffère de l'anticrénelage analytique de Skia (au plus 13/255) ; un pixel qui passe le seuil de 128 d'un seul côté décale le tirage. Même forme, autres points : ouverture de `studio-demo` à mi-morphose (écart moyen 2,9) ; `miroir` de `tout-est-code` à mi-morphose (3,8), nuage tiré sur du texte, dont les masques suivent Chromium depuis alpha.6 (ADR 0019) mais pas au pixel près. | à lever en portant `SkScan_AAAPath` et le calage de FreeType ; revue du mainteneur | alpha.3       |
| Aide          | `render` : « workers en parallèle » au lieu de « navigateurs », `cpu (rendu logiciel)` au lieu de `cpu (SwiftShader)`.                                     | plus de navigateur                                                  | alpha.5       |
| Ajouts        | `studio-rs build` ; `stills --layer 3d|ui|all` (`ui` : plans et textes sur fond noir, sans GPU) ; `cargo xtask scene-parity <projet> [--all]`, `overlay-parity`, `render-parity`. | plan, sections 3.1 et 4.4 ; contrôle des couches séparément | alpha.3 à alpha.5 |
| `styles.css`  | Seules les règles des accroches et sous-titres sont appliquées (sélecteurs `.key`, `.sub`, `.words`, `.portrait`, balises `small`, `span` ; tailles, graisses, interlignes, espacements, couleurs, marges intérieures, positions, fond et arrondi du `span`). Toute autre règle est signalée et sans effet. | pas de moteur CSS (ADR 0016) ; couvre les projets connus | alpha.4 |
| HTML          | Dans `key`, `label` et `credits`, seules `<small>`, `<b>`/`<strong>`, `<i>`/`<em>`, `<br>` et les références de caractères sont interprétées ; une autre balise est affichée telle quelle, avec un avertissement. | gabarits fermés (ADR 0016) | alpha.4 |
| Images        | Formats lus : PNG, JPEG, WebP, GIF (première image). AVIF et SVG, que Chromium affichait, sont refusés avec un message. | décodeurs du crate `image` sans dépendance C | alpha.4 |
| Images        | Rééchantillonnage bicubique de tiny-skia au lieu du filtre de Skia : écart moyen 0,2 à 0,3 sur 255 sur les plans image et clip. | sous les seuils | alpha.4 |
| Polices       | Caractères absents des polices du studio (grec, cyrillique, flèches, signes mathématiques…) : dessinés avec Inter, embarquée (sous-ensemble), au lieu de la fonte de secours du système que prenait Chromium (variable d'une machine à l'autre). Les espaces fines (U+202F, U+2009, U+200A) gardent la chasse mesurée dans Chromium ; les écritures non couvertes (CJK, emoji) ne sont pas dessinées. | rendu identique sur toute machine | alpha.4 |
| Shaders       | `ShaderMaterial` : le fragment shader s'écrit en WGSL (`fn fragment(in: ShaderInput) -> vec4f`, uniformes `f32`, `vec2f`, `vec3f` dans `u`) au lieu de GLSL ; pas de texture en uniforme ; un shader invalide est signalé et sauté au lieu d'arrêter le rendu. | WGSL natif de wgpu (ADR 0018) | alpha.6 |
| `stills`      | Pas de filtrage anisotrope ; profondeur 24 bits même sans MSAA ; taille des points bornée à [1, 8192] px.                                                     | sous les seuils sur tout le corpus (ADR 0015)                       | alpha.3       |

## Comportements de la version TypeScript reproduits volontairement

Ils surprennent, mais les changer casserait la compatibilité des fichiers ou des scripts :

- l'analyse des arguments suit `node:util.parseArgs` (messages en anglais, `-v=1` refusé, valeur commençant par `-` ambiguë) ;
- `OPENROUTER_API_KEY` définie mais vide masque `OR_KEY` et `key_or` (opérateur `??`) ;
- un objet JSON écrit place ses clés entières (`"2"`, `"10"`) en premier, comme tout objet JavaScript ;
- un tableau trop long n'affiche pas les erreurs de ses éléments, un tableau trop court si (zod 4) ;
- les liens symboliques copiés par `short` et `new` pointent vers leur cible résolue, comme `fs.cp`.
