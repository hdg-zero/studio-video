# Écrire une capsule

Une capsule est un fichier `capsule.json` à la racine du projet. Les éditeurs le complètent et le valident grâce à `"$schema"` ([capsule.schema.json](../schemas/capsule.schema.json), qui fait foi). Un champ inconnu est refusé.

```bash
chronophone new ma-capsule --title "Ma capsule"   # --vertical pour du 9:16
chronophone timeline ma-capsule --estimate        # durées estimées, sans voix
chronophone stills ma-capsule                     # quelques images
chronophone render ma-capsule --draft             # brouillon 720p
```

## Tête de la capsule

| Champ         | Défaut  | Rôle                                                                   |
| ------------- | ------- | ---------------------------------------------------------------------- |
| `title`       | requis  | carton de titre, nom du fichier                                        |
| `kicker`      |         | surtitre du carton                                                     |
| `credits`     |         | générique ; `<b>` ouvre une ligne en gras                              |
| `closingLine` |         | phrase de fin, après la dernière voix                                  |
| `language`    | `fr`    | langue de la narration                                                 |
| `segments`    | requis  | la narration, dans l'ordre                                             |

## Un segment

| Champ    | Défaut | Rôle                                                                                       |
| -------- | ------ | ------------------------------------------------------------------------------------------ |
| `id`     | requis | minuscules, chiffres, `-` et `_` ; nomme la scène `scenes/<id>.rs` ; `credits` est réservé |
| `text`   | requis | ce que dit la voix ; écrire les nombres en toutes lettres                                  |
| `mood`   | `calm` | ambiance : `intro`, `calm`, `pulse`, `build`, `explosion`, `suspense`, `bright`, `dark`, `minimal`, `finale` |
| `label`  |        | chapitre, en haut à gauche                                                                 |
| `key`    |        | accroche à l'écran ; `<small>`, `<b>`, `<i>`, `<br>` admis                                 |
| `visual` |        | plan sans code (ci-dessous)                                                                |

Un segment montre sa scène ([scenes.md](scenes.md)), son plan sans code, ou les deux : un titre ou un graphique laisse voir la 3D derrière lui.

## Plans sans code

`"visual": { "type": …, … }`. Les fichiers se trouvent dans `media/`.

| `type`     | Champs (défaut)                                                                                                                             | Couvre l'image |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------- | -------------- |
| `image`    | `src`, `motion` (`zoom-in`, `zoom-out`, `pan-left`, `pan-right`, `pan-up`, `pan-down`, `still`), `focus` ([0.5, 0.5])                        | oui            |
| `video`    | `src`, `start` (0 s), `loop` (`true`) ; 120 s au plus                                                                                       | oui            |
| `gradient` | `colors` (2 à 4), `angle` (135), `motion` (`drift`, `pulse`, `still`)                                                                       | oui            |
| `pattern`  | `pattern` (`grid`, `dots`, `lines`, `waves`, `rings`), `color`, `background`, `speed` (1)                                                    | oui            |
| `title`    | `text`, `sub`                                                                                                                               | non            |
| `quote`    | `text`, `author`                                                                                                                            | non            |
| `stat`     | `value`, `decimals` (0), `prefix`, `suffix`, `label`                                                                                        | non            |
| `list`     | `items` (1 à 7), `numbered` (`false`)                                                                                                       | non            |
| `chart`    | `kind` (`bar`, `line`), `data` (1 à 12 `{label, value}`), `unit`, `title`                                                                   | non            |
| `dates`    | `events` (1 à 6 `{date, text}`)                                                                                                             | non            |

`image` et `video` acceptent aussi `fit` (`cover`, ou `contain` sur fond flouté), `dim` (0,35 : assombrissement), `caption` et `credit`.

Un segment dont le plan couvre l'image n'a pas besoin de scène.

## Réglages

| Bloc        | Champs (défaut)                                                                                                                                                        |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `format`    | `width` (1920), `height` (1080), pairs ; `fps` (30) ; `pixelRatio` (1,5 : mise en page 1280 × 720 rendue en 1080p) ; `container` (`mp4`, `mkv`)                         |
| `look`      | `background`, `accent`, `fogDensity`, `bloom`, `exposure`, `msaa`                                                                                                      |
| `voice`     | `model`, `voice` (voix fixe), `concurrency` (3), `credit`                                                                                                              |
| `timing`    | `introLead` (3,2 s), `lead` (0,9 s), `tail` (1,1 s), `outroTail` (1,8 s), `credits` (6 s, 0 : aucun), `readingSpeed` (15 car./s), `dips` (`true`), `clock` (`video`)     |
| `music`     | `enabled`, `root` (note MIDI), `major`, `gain`, `duck` (retrait sous la voix), `seed`                                                                                  |
| `subtitles` | `style` (`auto`, `line`, `words`), `burn` (`true`), `srt`, `track`                                                                                                     |

- `timing.dips` : à `false`, la vidéo s'ouvre sur sa première image et les segments s'enchaînent sans fondu au noir ; seul le générique garde le sien.
- `timing.clock` : à `segment`, les mouvements lents des scènes repartent à chaque segment, et retoucher une phrase ne refait que le sien ([performance.md](performance.md#le-cache)).
- `subtitles` : incrustés, en fichier `.srt` ou en piste ; les trois se combinent.

## Vidéos verticales

`chronophone new <nom> --vertical` crée un projet 1080 × 1920, aux sous-titres mot à mot. `chronophone short <projet> --segments a,b,c` en tire un d'un projet existant, sans nouvelle voix à payer. Toute vidéo plus haute que large prend la mise en page verticale ; `styles.css` l'ajuste avec le sélecteur `.portrait`.
