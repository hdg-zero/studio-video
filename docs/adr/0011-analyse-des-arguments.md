# 0011. Analyse des arguments compatible avec node:util

**Statut** : Acceptée (2026-11-26, phase P1)

## Contexte

La version TypeScript analyse ses arguments avec `node:util.parseArgs` (strict). Scripts et agents dépendent de ses messages et de ses cas limites.

## Décision

Un analyseur propre (`chronophone-cli/src/args.rs`, ~200 lignes) qui reproduit l'algorithme et les messages de `parseArgs`, testé contre ses sorties.

## Options écartées

clap : aide, messages et cas limites différents (groupes d'options courtes, valeurs commençant par `-`), donc une parité impossible sans le contourner.

## Conséquences

Pas de complétion de shell générée ; l'aide reste le texte de la version TypeScript.
