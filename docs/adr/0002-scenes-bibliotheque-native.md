# 0002. Scènes en bibliothèque native et ABI C

**Statut** : Acceptée (2026-11-26, décision D7)

## Contexte

Les scènes Rust doivent être compilées et rechargées pendant l'édition, sans recompiler le studio.

## Décision

Les scènes d'un projet sont compilées en `cdylib`, chargées par `libloading` à travers une ABI C versionnée (`chronophone-scene-abi`) qui échange une liste de rendu. Le déterminisme est imposé à la compilation : `unsafe` interdit, `clippy.toml` généré avec `disallowed-methods`, aucune dépendance hors du SDK. `catch_unwind` et un chien de garde traitent les paniques et les boucles.

## Options écartées

WebAssembly (wasmtime) : isolation forte, mais coût de compilation et d'appel, et SDK plus contraint.

## Conséquences

Une scène fautive ne peut pas être isolée comme dans un processus séparé : les règles de compilation et le chien de garde sont la protection. L'ABI a sa propre version, vérifiée au chargement.
