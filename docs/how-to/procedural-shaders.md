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

La salida `alpha` del grafo se exporta como transparencia (`BLEND`) o como recorte (`MASK`,
con `alpha_mode: "clip"`), según [Tipos de material](#tipos-de-material).

## Tipos de material

Además de los mapas, el `output` del grafo puede pedir las propiedades de material de Blender
que glTF sabe guardar. Así se hacen vidrio, agua, pintura de auto, terciopelo o rejillas
recortadas, y Unity (glTFast) y Blender las leen al importar el `.glb`.

![Materiales incluidos](../images/shaders/materials.png)

| Clave en `output` | Rango | Equivale en Blender (Principled BSDF) | glTF |
| --- | --- | --- | --- |
| `transmission` | 0 a 1 | Transmission Weight (vidrio, agua) | `KHR_materials_transmission` |
| `ior` | 1 a 3 | IOR (1.5 vidrio, 1.333 agua) | `KHR_materials_ior` |
| `thickness`, `attenuation_color`, `attenuation_distance` | metros, color | Volume Absorption (color del vidrio grueso) | `KHR_materials_volume` |
| `clearcoat`, `clearcoat_roughness` | 0 a 1 | Coat Weight, Coat Roughness (barniz, pintura de auto) | `KHR_materials_clearcoat` |
| `sheen_color`, `sheen_roughness` | color, 0 a 1 | Sheen (terciopelo, tela) | `KHR_materials_sheen` |
| `specular` | 0 a 1 (1 por defecto) | Specular IOR Level, que vale la mitad (goma, materiales sin brillo) | `KHR_materials_specular` |
| `alpha_mode` | `auto`, `opaque`, `blend`, `clip` | Transparencia mezclada o recorte | `alphaMode` |
| `alpha_cutoff` | 0 a 1 | Umbral del recorte (implica `clip`) | `alphaCutoff` |
| `double_sided` | `true` / `false` | Backface Culling desactivado | `doubleSided` |

Los 15 materiales nuevos son presets: `glass`, `frosted_glass`, `tinted_glass`, `water`,
`plastic`, `rubber`, `car_paint`, `gold`, `copper`, `brushed_steel`, `chrome`, `velvet`,
`fabric`, `ceramic` y `metal_grate`. Se usan igual que los demás:

```text
ventana = box(1, 0.02, 1.2) | shader("frosted_glass")
auto    = box(4, 1.8, 1.2) | bevel(all, 0.1) | shader("car_paint")
rejilla = box(1, 0.05, 1) | shader("metal_grate", tile=0.5)
```

Para crear el tuyo, copia uno (`sculta shader --print car_paint > mi_pintura.json`), cambia los
nodos o las propiedades, y úsalo con `shader("mi_pintura.json")`.

Un color plano (por ejemplo `"base_color": "#ffffff"` en el vidrio) se exporta como color del
material, sin textura. La piel con dispersión bajo la superficie (subsurface) no existe en glTF,
así que no se incluye.

## Seguir trabajando en Blender

Cada material hecho con `| shader(...)` guarda su grafo dentro del `.glb` (en `extras` del
material). Con eso, Blender puede reconstruirlo como **nodos editables**: Noise, Voronoi,
Wave, Brick, Color Ramp, Math, Mix... conectados a un Principled BSDF, con el relieve en un nodo
Bump y las propiedades de la tabla anterior ya puestas.

![Materiales reconstruidos como nodos en Blender](../images/shaders/blender_nodes.png)

Hay tres caminos:

1. **Exportar directo a `.blend`** (necesita Blender instalado, o `BLENDER_BIN=/ruta/a/blender`):

   ```bash
   sculta eval --scene examples/shaders/props.sculta -o props.blend
   ```

   Los materiales ya vienen como nodos. El archivo incluye el texto `sculta_nodes.py` por si
   quieres volver a generarlos.

2. **Importar el `.glb` en Blender** (File > Import > glTF 2.0) y luego correr el script:

   ```bash
   sculta shader --blender-rebuild sculta_nodes.py
   ```

   En Blender, pestaña **Scripting** > **Open** > `sculta_nodes.py` > **Run Script**. Reemplaza los
   nodos de cada material de Sculta por los procedurales.

3. **Un solo material**, sin modelo:

   ```bash
   sculta shader car_paint --blender car_paint.py --tile 1
   ```

   Al correrlo en Blender crea el material `car_paint` y lo pone en los objetos seleccionados.

Las texturas horneadas se quedan en el material, dentro del marco "Sculta baked textures", por si
las quieres conectar de nuevo. Los nodos de Blender usan las mismas escalas y colores, pero su
ruido no es idéntico píxel a píxel al de Sculta: el patrón es del mismo tipo, no una copia exacta.
La semilla (`seed`) se aplica moviendo el patrón con un nodo Mapping, porque el ruido de Blender
no tiene semilla.

## Desde Claude (MCP)

El servidor MCP `sculta-mcp` tiene la herramienta `shader`, así que Claude (Claude Code o Claude
Desktop) puede crear y probar materiales sin salir de la conversación:

| `action` | Qué hace |
| --- | --- |
| `list`, `reference`, `print` | Lista los presets, la referencia de nodos o el JSON de un preset |
| `preview` | Hornea el grafo y devuelve la esfera de vista previa como imagen |
| `bake` | Escribe los mapas PNG con el prefijo `out` |
| `blender` | Escribe en `out` el script `.py` para Blender (con `graph`: un material; sin `graph`: el que reconstruye un `.glb` importado) |

`graph` acepta un preset, un grafo JSON o una ruta `.json`; también hay `seed`, `size` y `tile`.
Para poner el material en un modelo se usa la herramienta `eval` con `| shader(...)`, y para
exportar, `export` con `.glb` o `.blend`. La configuración del servidor está en
[docs/agent-setup.md](../agent-setup.md).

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
  los números `bump_strength` (fuerza del normal map, `0` lo desactiva) y
  `emission_strength`, y las propiedades de [Tipos de material](#tipos-de-material).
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
