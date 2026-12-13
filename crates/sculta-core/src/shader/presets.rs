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
        "glass",
        "clear window glass (transmission)",
        r##"{
  "name": "glass",
  "output": { "base_color": "#ffffff", "roughness": 0.0, "transmission": 1.0, "ior": 1.5 }
}"##,
    ),
    (
        "frosted_glass",
        "frosted glass that blurs what is behind it",
        r##"{
  "name": "frosted_glass",
  "nodes": {
    "n": { "type": "noise", "scale": 30, "detail": 4 },
    "r": { "type": "map_range", "value": "@n", "to_min": 0.3, "to_max": 0.45 }
  },
  "output": { "base_color": "#f4f7f8", "roughness": "@r", "transmission": 1.0, "ior": 1.5,
              "height": "@n", "bump_strength": 0.2 }
}"##,
    ),
    (
        "tinted_glass",
        "green bottle glass that darkens with thickness",
        r##"{
  "name": "tinted_glass",
  "output": { "base_color": "#d9f2df", "roughness": 0.02, "transmission": 1.0, "ior": 1.52,
              "thickness": 0.01, "attenuation_color": "#4fae6b", "attenuation_distance": 0.03 }
}"##,
    ),
    (
        "water",
        "clear water with small ripples",
        r##"{
  "name": "water",
  "nodes": {
    "big":   { "type": "noise", "scale": 3, "detail": 3, "roughness": 0.5 },
    "small": { "type": "noise", "scale": 12, "detail": 2 },
    "h":     { "type": "math", "op": "multiply_add", "a": "@small", "b": 0.3, "c": "@big" }
  },
  "output": { "base_color": "#e6f4fb", "roughness": 0.02, "transmission": 1.0, "ior": 1.333,
              "height": "@h", "bump_strength": 1.2, "thickness": 0.5,
              "attenuation_color": "#7fc4dc", "attenuation_distance": 2.0 }
}"##,
    ),
    (
        "plastic",
        "glossy red plastic",
        r##"{
  "name": "plastic",
  "nodes": {
    "n": { "type": "noise", "scale": 20, "detail": 3 },
    "r": { "type": "map_range", "value": "@n", "to_min": 0.22, "to_max": 0.3 }
  },
  "output": { "base_color": "#c42a2a", "roughness": "@r" }
}"##,
    ),
    (
        "rubber",
        "matte black rubber",
        r##"{
  "name": "rubber",
  "nodes": { "n": { "type": "noise", "scale": 60, "detail": 2 } },
  "output": { "base_color": "#1c1c1c", "roughness": 0.85, "specular": 0.3,
              "height": "@n", "bump_strength": 0.3 }
}"##,
    ),
    (
        "car_paint",
        "metallic red car paint with clear coat",
        r##"{
  "name": "car_paint",
  "nodes": {
    "flake": { "type": "white_noise" },
    "m":     { "type": "map_range", "value": "@flake", "to_min": 0.5, "to_max": 0.9 },
    "r":     { "type": "map_range", "value": "@flake", "to_min": 0.25, "to_max": 0.45 },
    "tone":  { "type": "noise", "scale": 2, "detail": 2 },
    "col":   { "type": "color_ramp", "fac": "@tone", "stops": [[0.3, "#7a0d12"], [0.7, "#9c1419"]] }
  },
  "output": { "base_color": "@col", "metallic": "@m", "roughness": "@r",
              "clearcoat": 1.0, "clearcoat_roughness": 0.03 }
}"##,
    ),
    (
        "gold",
        "polished gold",
        r##"{
  "name": "gold",
  "nodes": {
    "n": { "type": "noise", "scale": 8, "detail": 5 },
    "r": { "type": "map_range", "value": "@n", "to_min": 0.12, "to_max": 0.25 }
  },
  "output": { "base_color": "#f7cd5d", "metallic": 1.0, "roughness": "@r" }
}"##,
    ),
    (
        "copper",
        "copper with darker tarnish",
        r##"{
  "name": "copper",
  "nodes": {
    "n":   { "type": "noise", "scale": 5, "detail": 6, "roughness": 0.6 },
    "col": { "type": "color_ramp", "fac": "@n", "stops": [[0.35, "#9c5a3c"], [0.6, "#f2b08f"]] },
    "r":   { "type": "map_range", "value": "@n", "to_min": 0.5, "to_max": 0.25 }
  },
  "output": { "base_color": "@col", "metallic": 1.0, "roughness": "@r" }
}"##,
    ),
    (
        "brushed_steel",
        "brushed stainless steel",
        r##"{
  "name": "brushed_steel",
  "nodes": {
    "stretch": { "type": "mapping", "scale": [1, 80, 1] },
    "lines":   { "type": "noise", "vector": "@stretch", "scale": 6, "detail": 4 },
    "r":       { "type": "map_range", "value": "@lines", "to_min": 0.22, "to_max": 0.38 },
    "col":     { "type": "color_ramp", "fac": "@lines", "stops": [[0.3, "#a9adb1"], [0.7, "#d1d4d6"]] }
  },
  "output": { "base_color": "@col", "metallic": 1.0, "roughness": "@r",
              "height": "@lines", "bump_strength": 0.15 }
}"##,
    ),
    (
        "chrome",
        "mirror chrome",
        r##"{
  "name": "chrome",
  "output": { "base_color": "#f2f2f2", "metallic": 1.0, "roughness": 0.03 }
}"##,
    ),
    (
        "velvet",
        "deep red velvet with a soft sheen",
        r##"{
  "name": "velvet",
  "nodes": {
    "n":   { "type": "noise", "scale": 6, "detail": 4 },
    "col": { "type": "color_ramp", "fac": "@n", "stops": [[0.3, "#3d0a1f"], [0.7, "#5e1430"]] }
  },
  "output": { "base_color": "@col", "roughness": 0.9, "specular": 0.2,
              "sheen_color": "#ff8fb0", "sheen_roughness": 0.3 }
}"##,
    ),
    (
        "fabric",
        "woven denim-like cloth",
        r##"{
  "name": "fabric",
  "nodes": {
    "warp":  { "type": "wave", "scale": 40, "direction": "x", "profile": "sine" },
    "weft":  { "type": "wave", "scale": 40, "direction": "y", "profile": "sine" },
    "weave": { "type": "math", "op": "maximum", "a": "@warp", "b": "@weft" },
    "fuzz":  { "type": "noise", "scale": 25, "detail": 5 },
    "f":     { "type": "math", "op": "multiply_add", "a": "@fuzz", "b": 0.3, "c": "@weave" },
    "col":   { "type": "color_ramp", "fac": "@f", "stops": [[0.4, "#1f3557"], [1.1, "#5b7aa6"]] }
  },
  "output": { "base_color": "@col", "roughness": 0.85, "specular": 0.3,
              "sheen_color": "#9db4d6", "sheen_roughness": 0.5,
              "height": "@weave", "bump_strength": 0.6 }
}"##,
    ),
    (
        "ceramic",
        "glazed white ceramic",
        r##"{
  "name": "ceramic",
  "nodes": {
    "n":   { "type": "noise", "scale": 4, "detail": 3 },
    "col": { "type": "color_ramp", "fac": "@n", "stops": [[0.3, "#ece7dc"], [0.7, "#f7f4ee"]] }
  },
  "output": { "base_color": "@col", "roughness": 0.35, "clearcoat": 0.8, "clearcoat_roughness": 0.05 }
}"##,
    ),
    (
        "metal_grate",
        "steel grate with see-through holes (cut-out alpha)",
        r##"{
  "name": "metal_grate",
  "nodes": {
    "holes": { "type": "brick", "scale": 6, "offset": 0, "brick_width": 0.25, "row_height": 0.25,
               "mortar_size": 0.035, "mortar_smooth": 0.0 },
    "rust":  { "type": "noise", "scale": 10, "detail": 6 },
    "col":   { "type": "color_ramp", "fac": "@rust", "stops": [[0.45, "#55585b"], [0.75, "#6b4a35"]] },
    "r":     { "type": "map_range", "value": "@rust", "to_min": 0.4, "to_max": 0.8 }
  },
  "output": { "base_color": "@col", "metallic": 0.8, "roughness": "@r", "alpha": "@holes.fac",
              "alpha_mode": "clip", "alpha_cutoff": 0.5, "double_sided": true }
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
