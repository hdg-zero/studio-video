# 0013. JSON au format de JavaScript

**Statut** : Acceptée (2026-11-26, phase P1)

## Contexte

`timeline.json` et `voice/manifest.json` sont hachés (empreinte du mix, du cache de rendu) : le moindre octet différent invalide le cache d'un projet.

## Décision

Écriture par `chronophone_core::json`, qui reproduit `JSON.stringify` : format des nombres de JavaScript (`ryu-js`), clés entières en premier, échappements, indentation. Lecture par `serde_json` avec `preserve_order` et `float_roundtrip`.

## Options écartées

`serde_json::to_string_pretty` : `1.0` au lieu de `1`, autre indentation, ordre des clés différent.

## Conséquences

Un projet passe d'un outil à l'autre sans rien régénérer.
