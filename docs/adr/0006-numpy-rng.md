# 0006. Générateur aléatoire de numpy reproduit au bit près

**Statut** : Acceptée (2026-11-26, phase P2)

## Contexte

La musique est synthétisée en Python avec numpy ; ses tirages aléatoires (graine `music.seed`) fixent le résultat.

## Décision

Port bit pour bit de `SeedSequence`, PCG64 et des tirages utilisés (ziggurat compris) dans `chronophone-audio` (`rng.rs`, tables `ziggurat.rs` extraites mécaniquement de numpy 2.5.3, licence BSD-3-Clause).

## Options écartées

Un autre générateur : la musique de chaque projet changerait et le mix en cache serait invalide.

## Conséquences

La musique d'un projet reste identique à la version TypeScript. Vérifié par `crates/chronophone-audio/tests/numpy_rng.rs` : 10⁶ tirages (uniformes et normaux alternés par blocs) pour 6 graines, dont une de 2 mots de 32 bits et 2⁵³ − 1, comparés bit pour bit à numpy.
