# Développement

## Organisation

```
Cargo.toml            workspace : version unique, dépendances et lints communs
crates/
  studio-core/        capsule (schéma, validation, JSON Schema), timeline, projets, état, courts,
                      modèle, journal, utilitaires au comportement de JavaScript (json, js)
  studio-tts/         voix off OpenRouter (cache par contenu, reprises, rééchantillonnage), Fish Audio
  studio-audio/       hasard de numpy (PCG64, ziggurat), synthèse et 10 ambiances, réverbération,
                      mixage sous la voix, loudnorm (ffmpeg), contrôle de voix ; `music`, `voicecheck`
  studio-cli/         binaire `studio-rs` : analyse des arguments, commandes, --json, signaux
xtask/                cargo xtask check | parity | schema
templates/            modèle de projet (`studio-rs new`)
schemas/              capsule.schema.json (écrit par `cargo xtask schema`)
```

`studio-core` ne dépend d'aucun crate lourd et ne fait aucune requête réseau ; seuls `studio-tts` (réseau) et `studio-cli` (utilisateur) ont des effets visibles.

## Vérifications

```bash
cargo xtask check     # fmt --check, clippy --all-targets -D warnings, tests ; cargo deny s'il est installé
cargo xtask parity    # avec STUDIO_ORACLE_HOME : suites qui appellent le studio TypeScript
cargo xtask schema    # régénère schemas/capsule.schema.json
```

Lints : `unsafe_code = "forbid"`, `missing_docs`, clippy pédantique (quelques exceptions justifiées dans `Cargo.toml`).

## Suites de tests

| Suite                                 | Ce qu'elle vérifie                                                                                                                                   | Oracle requis |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| tests unitaires                       | arrondis, formats de nombres et de chaînes de JavaScript, chemins de Node, analyse des arguments                                                     | non           |
| `studio-core/tests/validation.rs`     | 122 capsules : message d'erreur exact ou capsule normalisée exacte ; JSON Schema à l'octet                                                           | non (figés)   |
| `studio-cli/tests/tts_fake_server.rs` | `tts` et `voices` contre de faux serveurs : requêtes, cache, reprises, erreurs, rééchantillonnage                                                    | non           |
| `studio-core/tests/differential.rs`   | 3 000 capsules aléatoires passées aux deux implémentations : erreurs, capsule, `timeline.json`                                                       | oui           |
| `studio-cli/tests/parity.rs`          | mêmes lignes de commande lancées par les deux binaires dans le même dossier : stdout, stderr, code de sortie, fichiers ; et le corpus des 15 projets | oui           |
| `studio-audio/tests/numpy_rng.rs`     | 10⁶ tirages par graine (6 graines) comparés bit pour bit à numpy                                                                                     | numpy         |
| `studio-audio/tests/oracle_parity.rs` | `music.wav`, `mix.wav`, `mix_norm.wav` (≤ 1 LSB, SNR ≥ 90 dB), niveaux (±0,1 dB) et `voicecheck` sur les 15 projets, voix synthétiques ; durées      | oui + numpy   |

Les fixtures de `validation.rs` ont été produites par l'oracle ; pour les régénérer après un changement du schéma TypeScript, rejouer les capsules de `tests/fixtures/validation.json` dans `parseCapsule` de l'oracle.

L'oracle est le studio TypeScript de référence, construit, avec ses `node_modules` : `STUDIO_ORACLE_HOME` désigne son dossier. Sans cette variable, les suites qui en ont besoin se signalent et passent. Les suites audio demandent aussi `python3` avec numpy (`STUDIO_PYTHON` pour un autre interpréteur) et ffmpeg ; `STUDIO_AUDIO_PROJECTS=a,b` réduit le corpus. Aucune voix n'est payée : les clips sont synthétiques.

## Compatibilité des fichiers

Les fichiers lus par les deux outils (et hachés pour le cache) doivent être identiques à l'octet :

- **JSON** : `studio_core::json::stringify` et `stringify_pretty` reproduisent `JSON.stringify` : nombres au format de JavaScript (`ryu-js`), clés entières en premier comme dans un objet JavaScript, échappements. `serde_json` ne sert qu'à lire (avec `float_roundtrip`, sinon certains nombres sont mal arrondis) et à construire des valeurs.
- **Arrondis et textes** : `js::math_round` (arrondi vers +∞ des demis), `js::to_fixed`, longueurs et `padEnd` en unités UTF-16 (`js::str_len`), tri des noms en unités UTF-16 (`js::cmp_utf16`).
- **Empreintes** : `util::sha256` termine chaque partie par un octet nul, comme la version TypeScript.
- **Validation** : `schema.rs` reproduit la sémantique de zod 4 (voir l'ADR 0012) ; la moindre règle nouvelle du schéma TypeScript se reporte dans `capsule.rs` et dans les fixtures.

## Recettes

- **Nouvelle commande** : une entrée dans `COMMANDS` (`studio-cli/src/commands.rs`), textes repris de la version TypeScript, un cas dans `tests/parity.rs`.
- **Nouveau champ de capsule** : la règle dans `capsule_spec`, le champ dans les types (dans l'ordre du schéma), des cas dans `validation.json` produits par l'oracle, `cargo xtask schema`.
