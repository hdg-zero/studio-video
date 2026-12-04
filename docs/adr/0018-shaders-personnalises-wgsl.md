# 0018. Shaders personnalisés en WGSL

**Statut** : Acceptée (2026-11-29)

## Contexte

La scène `shader` de `tout-est-code` dessine un plan avec un `THREE.ShaderMaterial` : un fragment shader GLSL, deux uniformes (`uTime`, `uReveal`) modifiés à chaque image. Le plan (section 4.4, P6) demande de réécrire ce shader en WGSL et d'offrir le matériau dans le SDK, comme une fonctionnalité du studio et non comme un contournement propre à une scène. Les scènes vivent dans une bibliothèque native (ADR 0002) : le GPU n'est connu que de l'hôte, qui doit donc recevoir le code du shader et les valeurs des uniformes.

## Décisions

1. **WGSL, pas GLSL.** L'auteur écrit `fn fragment(in: ShaderInput) -> vec4f` ; `in.uv` est le `vUv` de three.js, avec `in.view_position`, `in.view_normal` et `in.front_facing`. Les uniformes sont les champs de `u` (`u.uTime`). Traduire du GLSL à la volée (naga sait lire le GLSL) a été écarté : messages d'erreur sur du code engendré, dialecte de three.js (`#include`, varyings implicites) à émuler, et une seconde langue de shader à documenter.
2. **SDK** : `ctx.shader_material(ShaderDef::new(WGSL).uniform("uTime", 0.0)…)` renvoie un matériau ; `material.set_uniform(nom, valeur)` remplace `material.uniforms.nom.value = …`. Uniformes `f32`, `vec2f`, `vec3f` (vecteur ou couleur linéaire). Un nom inconnu est ignoré, comme dans three.js. Le même code enregistré deux fois est un seul shader.
3. **ABI version 2** : `CapsuleInfo.shaders` liste les shaders (code et type de chaque uniforme) une fois la capsule construite ; chaque image transmet les valeurs des uniformes avec le matériau. Une bibliothèque compilée avec l'ABI 1 est recompilée par `studio build`.
4. **Côté GPU**, `chronophone-gfx` assemble un module par shader : `scene.wgsl` (sommets et varyings communs), la structure des uniformes (un emplacement de 16 octets chacun), le code de l'auteur et un point d'entrée `fs_custom`. Le module est compilé une fois par worker, dans une portée d'erreur : un shader invalide devient un avertissement (`shader personnalisé N : …`) et ses dessins sont sautés, au lieu d'arrêter le rendu. La couleur rendue est linéaire, avant bloom et tonalité, comme la sortie d'un `ShaderMaterial` avant l'`OutputPass` ; pas de brouillard (défaut de three.js).
5. **Les shaders se déclarent à la construction** (dans `define_scene` ou `setup`), comme le `ShaderMaterial` de la version TypeScript : un shader créé pendant une image n'est pas connu de l'hôte et n'est pas dessiné (avertissement).

## Conséquences

- Les fonctions de `scene.wgsl` sont visibles du shader de l'auteur ; un nom qui entre en collision donne une erreur de compilation, signalée comme ci-dessus.
- Texture en uniforme (`sampler2D`) non prise en charge : aucun projet connu n'en a besoin ; un tel shader est refusé avec un avertissement qui nomme l'uniforme, au lieu d'échouer plus loin.
- La scène `shader` de `tout-est-code` est sous les seuils aux trois instants (`scene-parity`) ; `chronophone-gfx` a un test du matériau (coordonnées de texture, uniformes d'une image à l'autre, shader invalide).
