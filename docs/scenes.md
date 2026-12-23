# Écrire des scènes

Les scènes sont du Rust, compilé en bibliothèque native par `chronophone build` (et automatiquement avant un aperçu, `stills` ou `render`). Le SDK, `chronophone_scene`, reprend l'API de three.js et du moteur de la version TypeScript sous des noms Rust.

## Anatomie

```rust
// scenes/regard.rs
use chronophone_scene::prelude::*;

pub fn scene() -> SceneDef {
    define_scene("regard", |ctx| {
        // 1. construction : une seule fois, au chargement
        let form = ctx.mesh(
            geometry::icosahedron_geometry(3.0, 1),
            Material { color: 0xffb35c.into(), wireframe: true, transparent: true, ..Material::mesh_basic() },
        );
        let group = ctx.group;
        ctx.add(group, form);

        // 2. mise à jour : à chaque image, fonction pure de l'instant
        move |f: &Frame<'_>, w: &mut World| {
            w[form].rotation.set(f.t * 0.2, f.t * 0.3, 0.0);
            w.mat(form).opacity = smooth(0.0, 1.0, f.u) * (1.0 - smooth(f.len - 0.6, f.len, f.u));
            w.camera.position.set(0.0, 4.4, lerp(6.6, 5.4, smooth(0.0, f.len, f.u)));
            w.camera.look_at(0.0, 0.0, 0.0);
            w.bloom.strength = 0.9;
        }
    })
}
```

Puis dans `scenes/lib.rs`, une déclaration `mod` et une entrée de la liste par scène, dans l'ordre des segments :

```rust
use chronophone_scene::prelude::*;

mod intro;
mod regard;
mod outro;

fn capsule() -> CapsuleDef {
    CapsuleDef::new(vec![intro::scene(), regard::scene(), outro::scene()])
        .fonts(&["600 64px \"Space Grotesk\""]) // polices à charger avant de dessiner sur un canevas
        .setup(|ctx| {
            // lumières, ciel, éléments communs ; renvoie l'animation commune
            let ambient = ctx.ambient_light(0x8090b0, 0.4);
            let root = ctx.scene;
            ctx.add(root, ambient);
            move |_t: f64, _w: &mut World| {}
        })
        .credits_scene("outro") // scène prolongée sous le générique (défaut : la dernière)
}

chronophone_scene::capsule!(capsule());
```

Un identifiant de segment avec un tiret (`la-fin`) se déclare `#[path = "la-fin.rs"] mod la_fin;`. L'assistant de l'interface écrit ces déclarations lui-même.

## Contexte de construction (`ctx`)

| Champ ou méthode                                                            | Description                                                                    |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `ctx.group`                                                                 | groupe de la scène, visible seulement pendant son segment                      |
| `ctx.portrait`, `ctx.layout`                                                | vidéo verticale (hauteur > largeur) et taille du cadre en px CSS               |
| `ctx.rng`                                                                   | générateur aléatoire dont la graine est l'id de la scène (`ctx.rng.next()`)    |
| `ctx.timeline`, `ctx.segment(id)`                                           | toute la timeline, ou un segment par id                                        |
| `ctx.mesh(géométrie, matériau)`                                             | maillage ; aussi `points`, `line`, `line_segments`, `sprite`, `instanced_mesh` |
| `ctx.add(parent, enfant)`                                                   | rattache un objet (`ctx.add_all(parent, &[a, b])`)                             |
| `ctx.ambient_light`, `directional_light`, `point_light`, `hemisphere_light` | lumières                                                                       |
| `ctx[obj]`                                                                  | l'objet : `position`, `rotation`, `scale`, `visible`                           |
| `ctx.mat(obj)`                                                              | son matériau : `color`, `opacity`, `emissive`…                                 |

`ctx` donne accès au monde entier (`World`) : tout ce qui sert à la construction sert aussi dans la mise à jour, par `w`.

## Informations d'image (`f: &Frame`)

| Champ        | Description                                                                                                                   |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `f.u`        | secondes depuis le début du segment                                                                                           |
| `f.len`      | durée du segment                                                                                                              |
| `f.t`        | temps global, pour les dérives lentes ; avec `timing.clock` à `segment`, il repart à chaque segment                          |
| `f.voice_at` | instant local où la voix commence : synchroniser un événement avec un mot = `smooth(f.voice_at + 2.5, f.voice_at + 3.0, f.u)` |
| `f.seg`      | le segment (`dur`, `t0`, `t1`, `spec.text`, `spec.key`…)                                                                      |

Le monde (`w: &mut World`) : `w.camera` (caméra perspective partagée, 45° de champ horizontal : chaque scène la place à chaque image), `w.bloom.strength` (remis à `look.bloom` avant chaque image), `w.fog.density`, `w.fog.color`, `w.background` (remis par défaut avant chaque image), `w[obj]`, `w.mat(obj)`, `w.geo(obj)`.

**Vidéo verticale.** En 9:16 (`ctx.portrait` vrai), la caméra garde un champ horizontal de 45° : le centre d'une scène cadrée pour le 16:9 reste visible et les bords sortent du cadre. Pour recadrer, reculer la caméra ou rapprocher les éléments quand `ctx.portrait` est vrai, en le lisant à la construction : `let recul = if ctx.portrait { 1.4 } else { 1.0 };`.

Sous le générique, la scène de `credits_scene` reçoit un `f.u` qui continue au-delà de `f.len` : un mouvement écrit avec `smooth(0.0, f.len + 6.0, f.u)` se poursuit naturellement.

## Règles

**Une scène est une fonction pure de l'instant.** Les images sont rendues dans le désordre, par plusieurs workers en parallèle, chacun avec sa propre instance des scènes.

- Pas d'horloge ni de hasard du système (`std::time`, `rand`) : le hasard vient de `ctx.rng` (construction), de `create_rng("graine")` ou de `random_table(n, "graine")` (lecture `table.get(i)` dans les boucles).
- Pas d'état accumulé d'une image à l'autre (vitesse intégrée, simulation pas à pas). Précalculer pendant la construction, puis lire selon `f.u`.
- Tout ce que la mise à jour modifie doit être reposé à chaque image (positions, opacités, couleurs d'instances).
- Les nombres sont des `f64` (`1.0`, pas `1`) ; les tampons de géométrie des `f32`. Pas de `unsafe`.

**Un fichier par scène**, nommé comme le segment : le cache de rendu suit chaque fichier et les modules qu'il utilise. Le code partagé va dans un module (`scenes/shared.rs`, déclaré `mod shared;` dans `lib.rs`, utilisé par `crate::shared::…`) ; le modifier ne refait que les scènes qui l'utilisent. Reformater une scène ou changer un commentaire ne refait aucun rendu. Une scène qui lit `ctx.timeline` est refaite dès que la timeline change ([performance.md](performance.md#le-cache)).

## Briques du SDK (`chronophone_scene::prelude`)

| Fonction                                                                                                                                       | Usage                                                                                                             |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `clamp`, `clamp01`, `lerp`, `smooth(a, b, x)`                                                                                                  | rampes et fondus ; `smooth(b, a, x)` pour une rampe descendante                                                   |
| `sin`, `cos`, `atan2`, `sqrt`, `pow`, `floor`, `PI`…                                                                                           | mathématiques identiques à celles de JavaScript (mêmes arrondis)                                                  |
| `create_rng(graine)`, `random_table(n, graine)`                                                                                                | hasard reproductible                                                                                              |
| `geometry::box_geometry`, `sphere_geometry`, `plane_geometry`, `torus_geometry`, `icosahedron_geometry`, `cylinder_geometry`, `tube_geometry`… | géométries de three.js, mêmes paramètres                                                                          |
| `Material { …, ..Material::mesh_basic() }`                                                                                                     | matériaux : `mesh_basic`, `mesh_lambert`, `mesh_standard`, `line_basic`, `points`, `sprite`                       |
| `make_points(w, positions, couleur, taille, opacité)`                                                                                          | nuage de points ronds additifs                                                                                    |
| `starfield(n, &mut rng, r_min, r_max)`                                                                                                         | points sur une coquille sphérique (ciel étoilé)                                                                   |
| `sample_points(\|c, w, h\| …, n, &mut rng, &opts)`                                                                                             | nuage de points tiré d'un dessin sur canevas 2D (silhouette, glyphe, logo) ; morpher en interpolant deux tableaux |
| `draw_lines(w, parent, &segments, couleur, opacité)`                                                                                           | lignes révélées progressivement : `lines.reveal(w, k)` avec `k ∈ [0, 1]`                                          |
| `circle_segments(&mut out, r, y, n, cx, cz)`                                                                                                   | cercle horizontal en segments, pour `draw_lines`                                                                  |
| `text_sprite(w, texte, &TextSpriteOptions { … })`                                                                                              | étiquette dans l'espace 3D                                                                                        |
| `w.shader_material(ShaderDef::new(WGSL).uniform("uTime", 0.0))`                                                                                | matériau à shader WGSL ; `w.mat(obj).set_uniform("uTime", f.t)` à chaque image                                    |

Le texte que le spectateur lit (titres, sous-titres) est dessiné par la couche 2D du studio, plus nette. Les sprites de texte servent aux étiquettes situées dans la scène.

## Apparence

- Bloom (~0,9, seuil 0,55) + tone mapping ACES + vignette donnent l'aspect « premium ». Monter le bloom seulement pour un flash.
- Attention aux matériaux blancs émissifs avec le bloom : une grille de cellules émissives blanchit toute l'image. Préférer `Material::mesh_basic()` avec des couleurs d'instance de luminosité modérée (≤ 0,45).
- Un soleil vif + lumière directionnelle forte + bloom brûlent l'image : garder le terme solaire ≲ 0,6 et baisser `w.bloom.strength` (~0,45) pour cette scène.
- Masquer une instance : échelle ≈ 0,0001 sur les trois axes (écraser seulement Y laisse des tuiles lumineuses au sol).
- Texte et sujet ne se chevauchent pas : sujet à droite quand le titre est en haut à gauche.
- Chaque segment a son mouvement de caméra (travelling, orbite, grue). Une caméra fixe ressemble à une diapositive.
- Le moteur insère un court fondu au noir entre les segments, ce qui masque les changements de scène.
- L'anticrénelage (`look.msaa`, 4 par défaut) n'est appliqué que sur GPU.

## Exemples

`projects/studio-demo/scenes/` (cerveau en nuage de points, réseau, ondes musicales, panoptique) et `projects/tout-est-code/scenes/` (panneaux de code qui se tapent, nuage tiré d'un texte, champ de uns et de zéros, shader WGSL) montrent les briques en situation ; `templates/capsule/scenes/` est le point de départ de `chronophone new`.
