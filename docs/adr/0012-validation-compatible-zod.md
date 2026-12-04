# 0012. Validation compatible avec zod 4

**Statut** : Acceptée (2026-11-26, phase P1)

## Contexte

Le schéma de `capsule.json` est écrit en zod 4 ; ses messages d'erreur (en français), leur ordre, les valeurs par défaut et le JSON Schema généré font partie du contrat.

## Décision

Un petit langage de schéma (`chronophone-core/src/schema.rs`) qui valide, complète les valeurs par défaut et produit le JSON Schema, avec la sémantique de zod 4 : clés inconnues ignorées, `prefault`, problèmes qui arrêtent ou non la suite des vérifications, longueurs en unités UTF-16. Les types Rust sont ensuite lus par serde depuis la valeur normalisée.

## Options écartées

serde avec `deny_unknown_fields` et schemars : messages, ordre des erreurs et JSON Schema différents ; une seule erreur à la fois.

## Conséquences

Chaque règle nouvelle du schéma TypeScript se reporte à la main ; 122 fixtures et un test différentiel aléatoire le vérifient.
