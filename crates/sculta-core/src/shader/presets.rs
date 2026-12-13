//! Built-in shader graphs, ready to bake or to copy as a starting point.

use super::Shader;

/// `(name, one-line description, JSON graph)`.
const PRESETS: &[(&str, &str, &str)] = &[
    (
        "rock",
        "grey rock with fractal detail and cracks",
        r##"{
  "name": "rock",
  "nodes": {
    "detail": { "type": "noise", "scale": 4, "detail": 8, "roughness": 0.6 },
    "cells":  { "type": "voronoi", "scale": 5, "feature": "distance_to_edge" },
    "crack":  { "type": "map_range", "value": "@cells", "from_min": 0.0, "from_max": 0.06 },
    "tone":   { "type": "color_ramp", "fac": "@detail",
                "stops": [[0.25, "#3a3835"], [0.55, "#77726a"], [0.8, "#a39d92"]] },
    "col":    { "type": "mix", "blend": "multiply", "fac": 0.8, "a": "@tone", "b": "@crack" },
    "h":      { "type": "math", "op": "multiply", "a": "@detail", "b": "@crack" }
  },
  "output": { "base_color": "@col", "roughness": 0.85, "height": "@h", "bump_strength": 3 }
}"##,
    ),
    (
        "wood",
        "light wood with long grain",
        r##"{
  "name": "wood",
  "nodes": {
    "rings":   { "type": "wave", "scale": 1.5, "direction": "x", "profile": "sine",
                 "distortion": 6, "detail": 4, "detail_scale": 2, "detail_roughness": 0.55 },
    "stretch": { "type": "mapping", "scale": [12, 1, 1] },
    "fibres":  { "type": "noise", "vector": "@stretch", "scale": 5, "detail": 6, "roughness": 0.6 },
    "grain":   { "type": "math", "op": "multiply_add", "a": "@fibres", "b": 0.9, "c": "@rings" },
    "f":       { "type": "map_range", "value": "@grain", "from_min": 0.4, "from_max": 1.6 },
    "col":     { "type": "color_ramp", "fac": "@f",
                 "stops": [[0.0, "#6e4527"], [0.45, "#9c6a3d"], [1.0, "#c5925a"]] },
    "rough":   { "type": "map_range", "value": "@f", "to_min": 0.65, "to_max": 0.45 }
  },
  "output": { "base_color": "@col", "roughness": "@rough", "height": "@f", "bump_strength": 0.25 }
}"##,
    ),
    (
        "marble",
        "polished white marble with grey veins",
        r##"{
  "name": "marble",
  "nodes": {
    "wave":  { "type": "wave", "scale": 1, "direction": "diagonal", "profile": "sine",
               "distortion": 7, "detail": 6, "detail_scale": 1.5, "detail_roughness": 0.6 },
    "centre": { "type": "math", "op": "subtract", "a": "@wave", "b": 0.5 },
    "dist":  { "type": "math", "op": "absolute", "a": "@centre" },
    "vein":  { "type": "map_range", "value": "@dist", "from_min": 0.0, "from_max": 0.08,
               "to_min": 1.0, "to_max": 0.0, "interpolation": "smoothstep" },
    "cloud": { "type": "noise", "scale": 3, "detail": 6 },
    "faint": { "type": "math", "op": "multiply", "a": "@vein", "b": "@cloud", "clamp": true },
    "base":  { "type": "color_ramp", "fac": "@cloud", "stops": [[0.3, "#d9d6cf"], [0.8, "#f5f3ef"]] },
    "col":   { "type": "mix", "fac": "@faint", "a": "@base", "b": "#4f535a" }
  },
  "output": { "base_color": "@col", "roughness": 0.1, "height": "@faint", "bump_strength": 0.15 }
}"##,
    ),
    (
        "bricks",
        "red brick wall with mortar",
        r##"{
  "name": "bricks",
  "nodes": {
    "b":     { "type": "brick", "scale": 4, "color1": "#8a3b26", "color2": "#b5603f",
               "mortar": "#b9b2a4", "mortar_size": 0.03, "mortar_smooth": 0.3 },
    "dirt":  { "type": "noise", "scale": 12, "detail": 6, "roughness": 0.65 },
    "col":   { "type": "mix", "blend": "overlay", "fac": 0.45, "a": "@b", "b": "@dirt.color" },
    "solid": { "type": "invert", "color": "@b.fac" },
    "h":     { "type": "math", "op": "multiply_add", "a": "@dirt", "b": 0.15, "c": "@solid" }
  },
  "output": { "base_color": "@col", "roughness": 0.9, "height": "@h", "bump_strength": 2.5 }
}"##,
    ),
    (
        "rusty_metal",
        "bare steel with patches of rust",
        r##"{
  "name": "rusty_metal",
  "nodes": {
    "n":     { "type": "noise", "scale": 3, "detail": 8, "roughness": 0.65 },
    "mask":  { "type": "map_range", "value": "@n", "from_min": 0.5, "from_max": 0.58,
               "interpolation": "smoothstep" },
    "spots": { "type": "noise", "scale": 20, "detail": 4 },
    "rust":  { "type": "color_ramp", "fac": "@spots",
               "stops": [[0.3, "#4a2210"], [0.6, "#8b4513"], [0.8, "#b8682c"]] },
    "col":   { "type": "mix", "fac": "@mask", "a": "#8f969c", "b": "@rust" },
    "metal": { "type": "invert", "color": "@mask" },
    "rough": { "type": "map_range", "value": "@mask", "to_min": 0.3, "to_max": 0.9 },
    "h":     { "type": "math", "op": "multiply", "a": "@mask", "b": "@spots" }
  },
  "output": { "base_color": "@col", "metallic": "@metal", "roughness": "@rough",
              "height": "@h", "bump_strength": 1.5 }
}"##,
    ),
    (
        "lava",
        "cooled black crust over glowing cracks",
        r##"{
  "name": "lava",
  "nodes": {
    "warp":  { "type": "noise", "scale": 3, "detail": 3 },
    "cells": { "type": "voronoi", "scale": 4, "feature": "distance_to_edge" },
    "glow":  { "type": "map_range", "value": "@cells", "from_min": 0.0, "from_max": 0.08,
               "to_min": 1.0, "to_max": 0.0, "interpolation": "smoothstep" },
    "crust": { "type": "color_ramp", "fac": "@warp", "stops": [[0.3, "#121010"], [0.7, "#2d2622"]] },
    "heat":  { "type": "color_ramp", "fac": "@glow",
               "stops": [[0.0, "#000000"], [0.4, "#c21d00"], [0.8, "#ff7a00"], [1.0, "#ffd35c"]] },
    "col":   { "type": "mix", "fac": "@glow", "a": "@crust", "b": "@heat" },
    "h":     { "type": "invert", "color": "@glow" }
  },
  "output": { "base_color": "@col", "roughness": 0.75, "emission": "@heat", "emission_strength": 4,
              "height": "@h", "bump_strength": 2 }
}"##,
    ),
    (
        "stone_tiles",
        "square stone floor tiles",
        r##"{
  "name": "stone_tiles",
  "nodes": {
    "t":     { "type": "brick", "scale": 4, "offset": 0, "brick_width": 1, "row_height": 1,
               "color1": "#6f6a62", "color2": "#9a948a", "mortar": "#2e2b28",
               "mortar_size": 0.04, "mortar_smooth": 0.2 },
    "n":     { "type": "noise", "scale": 8, "detail": 6, "roughness": 0.6 },
    "col":   { "type": "mix", "blend": "soft_light", "fac": 0.8, "a": "@t", "b": "@n" },
    "solid": { "type": "invert", "color": "@t.fac" },
    "h":     { "type": "math", "op": "multiply_add", "a": "@n", "b": 0.2, "c": "@solid" }
  },
  "output": { "base_color": "@col", "roughness": 0.7, "height": "@h", "bump_strength": 2 }
}"##,
    ),
    (
        "grass",
        "patchy green ground",
        r##"{
  "name": "grass",
  "nodes": {
    "big":   { "type": "noise", "scale": 3, "detail": 4 },
    "thin":  { "type": "mapping", "scale": [1, 4, 1] },
    "blade": { "type": "noise", "vector": "@thin", "scale": 30, "detail": 2 },
    "f":     { "type": "math", "op": "multiply_add", "a": "@blade", "b": 0.5, "c": "@big" },
    "col":   { "type": "color_ramp", "fac": "@f",
               "stops": [[0.35, "#2c4a14"], [0.7, "#4f7d22"], [1.0, "#7a9a3a"]] }
  },
  "output": { "base_color": "@col", "roughness": 0.95, "height": "@blade", "bump_strength": 1.5 }
}"##,
    ),
    (
        "checker",
        "UV test checkerboard",
        r##"{
  "name": "checker",
  "nodes": { "c": { "type": "checker", "scale": 8, "color1": "#e6e6e6", "color2": "#303030" } },
  "output": { "base_color": "@c", "roughness": 0.5 }
}"##,
    ),
];

/// Names of the built-in presets.
pub fn names() -> Vec<&'static str> {
    PRESETS.iter().map(|p| p.0).collect()
}

/// `(name, description)` of every preset.
pub fn list() -> Vec<(&'static str, &'static str)> {
    PRESETS.iter().map(|p| (p.0, p.1)).collect()
}

/// The JSON source of a preset.
pub fn source(name: &str) -> Option<&'static str> {
    PRESETS.iter().find(|p| p.0 == name).map(|p| p.2)
}

/// A compiled preset. Presets are tested to compile, so `None` means an unknown name.
pub fn get(name: &str) -> Option<Shader> {
    source(name).and_then(|s| Shader::parse(s).ok())
}
