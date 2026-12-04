#!/usr/bin/env python3
"""Writes scenes.json: minimal scenes, one per engine feature, rendered by three.js r160 in Chromium
(scene-oracle.mjs) and by chronophone-gfx (tests/three_oracle.rs). Point positions are spelled out so
both sides read the same numbers."""
import json, math

def look(bg='#0b1020', fog=0.0, bloom=0.0, exposure=1.0):
    return {'background': bg, 'fog': fog, 'bloom': bloom, 'exposure': exposure}

def scene(name, objects, lights=(), camera=None, **kw):
    return {'name': name, 'width': 320, 'height': 180, 'pixelRatio': 1, 'msaa': 4,
            'look': look(**kw), 'camera': camera or {'fov': 45, 'position': [0, 1.2, 6], 'lookAt': [0, 0, 0]},
            'lights': list(lights), 'objects': objects}

spiral = []
colors = []
for i in range(400):
    a = i * 0.37
    r = 0.3 + i * 0.006
    spiral += [round(math.cos(a) * r, 4), round((i - 200) * 0.006, 4), round(math.sin(a) * r, 4)]
    colors += [round(0.5 + 0.5 * math.cos(i * 0.05), 4), round(0.5 + 0.5 * math.sin(i * 0.03), 4), 1.0]

circle = []
n = 48
for i in range(n):
    a, b = 2 * math.pi * i / n, 2 * math.pi * (i + 1) / n
    circle += [round(math.cos(a) * 1.6, 5), 0, round(math.sin(a) * 1.6, 5), round(math.cos(b) * 1.6, 5), 0, round(math.sin(b) * 1.6, 5)]
zigzag = [v for i in range(12) for v in (round(-2 + i * 0.36, 4), 0.9 + (0.25 if i % 2 else -0.25), 0)]
square = [-0.5, -1.3, 0, 0.5, -1.3, 0, 0.5, -0.5, 0, -0.5, -0.5, 0]

instances = []
for i in range(25):
    x, z = i % 5 - 2, i // 5 - 2
    instances.append({'position': [x * 0.9, math.sin(i) * 0.3, z * 0.9], 'rotation': [0, i * 0.3, 0],
                      'scale': [0.5, 0.5 + (i % 3) * 0.2, 0.5],
                      'color': '#%02x%02x%02x' % (60 + i * 7, 200 - i * 5, 120 + (i * 37) % 120)})

scenes = [
    scene('basic-fog', [
        {'type': 'mesh', 'geometry': ['box', 1, 1, 1], 'material': {'type': 'basic', 'color': '#ffb35c'}, 'position': [-1.6, 0, 0], 'rotation': [0.4, 0.6, 0]},
        {'type': 'mesh', 'geometry': ['box', 1, 1, 1], 'material': {'type': 'basic', 'color': '#7fe3ff'}, 'position': [0.2, 0, -4], 'rotation': [0.4, 0.6, 0]},
        {'type': 'mesh', 'geometry': ['sphere', 0.8, 32, 16], 'material': {'type': 'basic', 'color': '#ff5c8a', 'fog': False}, 'position': [2.5, 0, -8]},
    ], fog=0.12),
    scene('lambert-hemisphere', [
        {'type': 'mesh', 'geometry': ['icosahedron', 1.1, 0], 'material': {'type': 'lambert', 'color': '#9fe8ff'}, 'position': [-1.3, 0, 0], 'rotation': [0.3, 0.5, 0]},
        {'type': 'mesh', 'geometry': ['sphere', 1, 32, 16], 'material': {'type': 'lambert', 'color': '#ffcf8a'}, 'position': [1.3, 0, 0]},
    ], lights=[{'type': 'hemisphere', 'sky': '#bfe3ff', 'ground': '#302018', 'intensity': 1.2},
               {'type': 'directional', 'color': '#ffffff', 'intensity': 1.5, 'position': [3, 4, 2]}]),
    scene('standard', [
        {'type': 'mesh', 'geometry': ['torusKnot', 0.9, 0.3, 128, 16], 'material': {'type': 'standard', 'color': '#4a6cff', 'roughness': 0.35, 'metalness': 0.4, 'emissive': '#102040', 'emissiveIntensity': 0.5}, 'position': [-1.2, 0, 0]},
        {'type': 'mesh', 'geometry': ['box', 1.2, 1.2, 1.2], 'material': {'type': 'standard', 'color': '#223044', 'emissive': '#7fe3ff', 'emissiveIntensity': 0.2, 'flatShading': True}, 'position': [1.6, 0, 0], 'rotation': [0.5, 0.7, 0]},
    ], lights=[{'type': 'ambient', 'color': '#ffffff', 'intensity': 0.4},
               {'type': 'directional', 'color': '#ffffff', 'intensity': 2.2, 'position': [2, 3, 4]},
               {'type': 'point', 'color': '#ff8a3d', 'intensity': 6, 'distance': 0, 'decay': 2, 'position': [0, 1.5, 1.5]}]),
    scene('transparent', [
        {'type': 'mesh', 'geometry': ['plane', 6, 4], 'material': {'type': 'basic', 'color': '#203050'}, 'position': [0, 0, -2]},
        {'type': 'mesh', 'geometry': ['plane', 2, 2], 'material': {'type': 'basic', 'color': '#ff4060', 'transparent': True, 'opacity': 0.5}, 'position': [-0.6, 0, 0]},
        {'type': 'mesh', 'geometry': ['plane', 2, 2], 'material': {'type': 'basic', 'color': '#40ff90', 'transparent': True, 'opacity': 0.5}, 'position': [0.6, 0.3, 0.5]},
        {'type': 'mesh', 'geometry': ['sphere', 0.9, 32, 16], 'material': {'type': 'basic', 'color': '#ffb35c', 'transparent': True, 'opacity': 0.35, 'side': 'double', 'blending': 'additive', 'depthWrite': False}, 'position': [0, -0.4, 1]},
    ]),
    scene('points', [
        {'type': 'points', 'positions': spiral, 'material': {'type': 'points', 'color': '#ffffff', 'size': 0.12, 'opacity': 0.9, 'map': 'dot', 'transparent': True, 'blending': 'additive', 'depthWrite': False}},
        {'type': 'points', 'positions': spiral, 'colors': colors, 'material': {'type': 'points', 'color': '#ffffff', 'size': 3, 'sizeAttenuation': False, 'vertexColors': True}, 'position': [0, 0, -1.5]},
    ], camera={'fov': 45, 'position': [0, 0.5, 4], 'lookAt': [0, 0, 0]}, fog=0.05),
    scene('instanced', [
        {'type': 'instanced', 'geometry': ['box', 1, 1, 1], 'material': {'type': 'standard', 'color': '#ffffff', 'roughness': 0.5, 'metalness': 0.2}, 'instances': instances},
    ], lights=[{'type': 'ambient', 'color': '#ffffff', 'intensity': 0.5},
               {'type': 'directional', 'color': '#ffffff', 'intensity': 2, 'position': [-2, 4, 3]}],
       camera={'fov': 45, 'position': [0, 3.5, 5], 'lookAt': [0, 0, 0]}),
    scene('lines', [
        {'type': 'lineSegments', 'positions': circle, 'material': {'type': 'line', 'color': '#7fe3ff'}},
        {'type': 'line', 'positions': zigzag, 'material': {'type': 'line', 'color': '#ffb35c'}},
        {'type': 'lineLoop', 'positions': square, 'material': {'type': 'line', 'color': '#ff5c8a', 'transparent': True, 'opacity': 0.7}},
        {'type': 'mesh', 'geometry': ['icosahedron', 0.6, 1], 'material': {'type': 'basic', 'color': '#c8ff7f', 'wireframe': True, 'transparent': True}, 'position': [1.8, -0.4, 0]},
    ]),
    scene('bloom', [
        {'type': 'mesh', 'geometry': ['sphere', 0.6, 32, 16], 'material': {'type': 'basic', 'color': '#ffe0a0'}, 'position': [-1.4, 0, 0]},
        {'type': 'mesh', 'geometry': ['torus', 0.7, 0.12, 16, 64], 'material': {'type': 'standard', 'color': '#101820', 'emissive': '#7fe3ff', 'emissiveIntensity': 1.5}, 'position': [1.2, 0, 0], 'rotation': [0.6, 0, 0]},
        {'type': 'mesh', 'geometry': ['box', 0.5, 0.5, 0.5], 'material': {'type': 'basic', 'color': '#3050a0'}, 'position': [0, -0.2, 1]},
    ], lights=[{'type': 'ambient', 'color': '#ffffff', 'intensity': 0.3}], bloom=1.2, exposure=1.1),
    scene('sprite-text', [
        {'type': 'mesh', 'geometry': ['plane', 8, 5], 'material': {'type': 'basic', 'color': '#16223a'}, 'position': [0, 0, -1]},
        {'type': 'sprite', 'text': 'Vidéo 2.0', 'font': '600 64px "Space Grotesk"', 'color': '#e8f1ff', 'size': 0.8, 'position': [0, 0.4, 0]},
        {'type': 'sprite', 'text': 'tout est code', 'font': '400 64px "JetBrains Mono"', 'color': '#ffb35c', 'size': 0.45, 'position': [0, -0.6, 0.5]},
    ]),
]

json.dump({'comment': 'Generated by make-scenes.py; one scene per engine feature.', 'scenes': scenes},
          open(__file__.replace('make-scenes.py', 'scenes.json'), 'w'), indent=1)
print(len(scenes), 'scenes')
