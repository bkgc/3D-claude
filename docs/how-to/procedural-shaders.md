# Shaders procedurales (texturas tipo Blender)

3D-claude añade a Sculta un sistema de shaders procedurales parecido al editor de nodos de
Blender: describes un grafo de nodos en JSON (ruido, voronoi, ondas, ladrillos, rampas de
color, matemáticas, mezclas...) y Sculta lo "hornea" a mapas PBR listos para usar en Unity,
Godot, Blender o cualquier motor que lea glTF.

![Presets incluidos](../images/shaders/presets.png)

## Uso rápido

```sh
# Ver los presets incluidos
sculta shader --list

# Hornear un preset a mapas de 1024 px y una vista previa en esfera
sculta shader rock --size 1024 --out tex/rock --preview rock_preview.png

# Copiar un preset como punto de partida y editarlo
sculta shader --print marble > mi_marmol.json
sculta shader mi_marmol.json --out tex/mi_marmol --preview mi_marmol.png

# Referencia de todos los nodos (entradas, valores por defecto, salidas)
sculta shader --reference
```

`--out tex/rock` escribe:

| Archivo | Contenido |
| --- | --- |
| `rock_albedo.png` | Color base (sRGB; RGBA si el shader usa `alpha`) |
| `rock_normal.png` | Normal map en espacio tangente, convención OpenGL / glTF / Unity (+Y arriba) |
| `rock_height.png` | Altura en escala de grises (si el shader tiene `height`) |
| `rock_roughness.png`, `rock_metallic.png` | Solo cuando varían por píxel |
| `rock_emission.png` | Emisión (si el shader tiene `emission`) |
| `rock_metallic_roughness.png` | Empaquetado glTF: G = roughness, B = metallic |
| `rock_unity_metallic.png` | Empaquetado Unity Standard / URP: R = metallic, A = smoothness |

![Mapas del preset rock](../images/shaders/rock_maps.png)

Todos los mapas son **tileables** por defecto: se repiten sin costuras, así que puedes
usarlos con tiling en Unity.

### En Unity (URP Lit)

1. Importa `*_albedo.png` como **Base Map**.
2. Importa `*_normal.png` con **Texture Type = Normal map** y asígnalo a **Normal Map**.
3. Importa `*_unity_metallic.png` con **sRGB desmarcado** y asígnalo a **Metallic Map**
   (deja **Source = Metallic Alpha**).
4. Si hay `*_emission.png`, actívalo en **Emission**.

## Aplicar un shader a un modelo y exportar `.glb`

En un script Sculta-Pipe, `| shader(...)` hornea el shader y lo pone como material del objeto.
El `.glb` exportado ya lleva las texturas (color, metallic-roughness, normal y emisión), las UVs
y las tangentes, así que Unity lo importa texturizado sin pasos extra.

```text
crate  = box(1, 1, 1) | bevel(all, 0.03) | shader("wood", size=512)
barrel = cylinder(0.4, 1.1) | move(1.6, 0, 0) | shader("rusty_metal", size=512, tile=0.8)
floor  = box(6, 6, 0.1) | move(0, 0, -0.6) | shader("stone_tiles", tile=2.0)
```

```bash
sculta eval --scene examples/shaders/props.sculta -o props.glb
```

![Escena de ejemplo exportada a glb con texturas procedurales](../images/shaders/props_glb.png)

| Argumento | Por defecto | Qué hace |
| --- | --- | --- |
| primer argumento / `preset=` / `file=` / `src=` | (obligatorio) | Nombre de un preset, ruta a un `.json`, o el grafo JSON entre comillas simples: `shader('{"nodes":{...}}')` |
| `size` | el del grafo (máx. 2048) | Resolución en píxeles de cada mapa (8 a 2048) |
| `tile` | 1 metro | Tamaño en unidades del modelo que cubre una repetición de la textura |
| `faces` | todas | Selector de caras, igual que en `mat(...)`, por ejemplo `faces="top"` |
| `name` | nombre del shader | Nombre del material en el `.glb` |
| `seed`, `bump` | los del grafo | Cambian la semilla del ruido y la fuerza del relieve |

Si las caras ya tienen UVs (por ejemplo después de `| unwrap()`), se respetan. Si no, Sculta usa
una proyección en caja: cada cara toma la textura desde el eje al que más mira.

En Unity, importa el `.glb` con el paquete **glTFast** (`com.unity.cloud.gltfast`) y arrástralo a
la escena. Los materiales salen con sus texturas asignadas.

Limitación actual: la salida `alpha` del grafo no se convierte en transparencia en el `.glb`.

## Formato del grafo

```json
{
  "name": "rock",
  "size": 512,
  "tileable": true,
  "seed": 0,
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
}
```

- Cada nodo tiene un `type` y sus entradas. Una entrada puede ser un número, un color
  (`"#rrggbb"` o `[r, g, b]` en sRGB), un vector `[x, y, z]`, `"uv"`, o un enlace a otro nodo:
  `"@nodo"` (primera salida) o `"@nodo.salida"` (por ejemplo `"@n.color"`).
- Los colores se mezclan en espacio lineal, como en Blender.
- `output` acepta `base_color`, `roughness`, `metallic`, `alpha`, `height`, `emission`,
  y los números `bump_strength` (fuerza del normal map, `0` lo desactiva) y
  `emission_strength`.
- `seed` cambia el patrón aleatorio sin tocar el grafo (`--seed` en la CLI).
- Con `tileable: true` (por defecto) las escalas de ruido, voronoi, ondas, damero y ladrillos
  se redondean para que el patrón cierre exactamente en el borde. Si usas `mapping`, deja sus
  escalas en números enteros para mantenerlo tileable.

## Nodos

| Nodo | Equivale en Blender | Salidas |
| --- | --- | --- |
| `texcoord` | Texture Coordinate (UV) | `uv` |
| `value`, `rgb` | Value, RGB | `value` / `color` |
| `mapping` | Mapping (location, rotation en grados, scale) | `vector` |
| `noise` | Noise Texture (`noise_type`: fbm, multifractal, ridged) | `fac`, `color` |
| `voronoi` | Voronoi Texture (`feature`: f1, f2, smooth_f1, distance_to_edge; `metric`) | `distance`, `color`, `position` |
| `wave` | Wave Texture (`wave_type`: bands, rings; `direction`; `profile`: sine, saw, triangle) | `fac`, `color` |
| `gradient` | Gradient Texture (linear, quadratic, easing, diagonal, spherical, quadratic_sphere, radial) | `fac`, `color` |
| `checker` | Checker Texture | `color`, `fac` |
| `brick` | Brick Texture | `color`, `fac` (1 en la junta) |
| `white_noise` | White Noise | `value`, `color` |
| `color_ramp` | Color Ramp (`stops`, `interpolation`: linear, constant, ease) | `color`, `alpha` |
| `math` | Math (28 operaciones, `clamp`) | `value` |
| `mix` | Mix Color (15 modos de fusión, `clamp`) | `color` |
| `map_range` | Map Range (linear, stepped, smoothstep, smootherstep) | `result` |
| `invert`, `hsv`, `rgb_to_bw` | Invert, Hue/Saturation/Value, RGB to BW | `color` / `value` |
| `separate_color`, `combine_color` | Separate / Combine Color (RGB) | `r`, `g`, `b` / `color` |
| `vector_math` | Vector Math | `vector`, `value` |

`sculta shader --reference` lista cada entrada con su valor por defecto.

## Desde Rust

```rust
use sculta_core::shader::{presets, preview, Shader};

let shader = Shader::parse(&std::fs::read_to_string("mi_marmol.json")?)?;
let baked = shader.bake_size(1024);
for (suffix, png) in baked.maps() {
    std::fs::write(format!("tex/mi_marmol_{suffix}.png"), png)?;
}
std::fs::write("preview.png", preview::render_sphere(&baked, 512))?;
let rock = presets::get("rock").expect("preset");
```

Los ejemplos en [`examples/shaders/`](../../examples/shaders) son los mismos presets en archivos
JSON, para copiarlos y modificarlos.
