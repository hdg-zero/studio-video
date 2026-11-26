# 0004. ffmpeg reste un processus

**Statut** : Acceptée (2026-11-26, décision D3)

## Contexte

L'encodage (x264, VAAPI, NVENC), le mux AAC et la normalisation passent aujourd'hui par ffmpeg.

## Décision

ffmpeg et ffprobe restent des processus externes, alimentés en images brutes par un tube.

## Options écartées

Lier libav (ffmpeg-next) : dépendance de compilation lourde, API instable, sans gain mesurable sur le débit.

## Conséquences

ffmpeg reste un prérequis d'installation, vérifié par `doctor`.
