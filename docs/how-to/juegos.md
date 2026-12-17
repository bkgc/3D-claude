# Modelos listos para juegos (Unity, Godot, Unreal)

Seis herramientas preparan lo que se modela en 3D-claude para un motor de juegos, con los mismos
pasos que se harían en Blender antes de exportar: UV de lightmap, horneado de oclusión ambiental
(AO) y de normales, niveles de detalle (LOD), colisiones y objetos repartidos sobre una
superficie. Todo sale en el `.glb` con los nombres y canales que los motores ya entienden.

![Claro del bosque: suelo, roca con normales horneadas, caja y piedritas repartidas](../images/juegos/claro_del_bosque.png)

## Uso rápido

```text
roca = icosphere(1, 2) | scale(1.3, 1, 0.8) | unwrap() | bake_normal(_roca_alta, size=512)
suelo = suelo | lightmap_uv() | bake_ao(size=512, with=["roca", "caja"])
collider("roca", "convex", max_verts=32)
lods("roca", [0.5, 0.2])
scatter(_piedrita, on="suelo", faces="top", count=60, seed=4, min_dist=0.5)
```

```bash
sculta eval --scene examples/juegos/claro_del_bosque.sculta -o claro.glb
```

El ejemplo completo está en [examples/juegos/claro_del_bosque.sculta](../../examples/juegos/claro_del_bosque.sculta).

## Más ejemplos

| Escena | Motor | Qué muestra |
|---|---|---|
| [mazmorra.sculta](../../examples/juegos/mazmorra.sculta) | Unity | Sala modular con AO horneado entre muros, suelo y columnas; puerta en arco con colisión de malla; antorchas animadas; barriles con LODs; escombros repartidos. |
| [plataformas.sculta](../../examples/juegos/plataformas.sculta) | Godot | Islas, plataforma móvil, monedas como instancias animadas, pinchos y bandera; colisiones con los sufijos de Godot. |
| [props_unreal.sculta](../../examples/juegos/props_unreal.sculta) | Unreal | Cajón y piedra con normales horneadas desde versiones altas, farol con vidrio; colisiones `UBX_`, `USP_`, `UCX_`. |

![Sala de mazmorra](../images/juegos/mazmorra.png)

![Nivel de plataformas para Godot](../images/juegos/plataformas.png)

![Cajón, piedra y farol con normales horneadas](../images/juegos/props_unreal.png)

## Instrucciones

| Instrucción | Qué hace |
|---|---|
| `parte \| lightmap_uv(angle=66, margin=0.02)` | Crea un segundo juego de UV sin solapes (glTF `TEXCOORD_1`, `uv2` en Unity) para lightmaps y para el AO. Si la malla no tenía UV de textura, también se copian como `TEXCOORD_0`, porque Unity, Godot y Blender solo leen el segundo juego si existe el primero. |
| `parte \| bake_ao(size=512, samples=64, distance=, with=[...], uv=)` | Hornea la oclusión ambiental con rayos: la parte se tapa a sí misma y con las partes o mallas de `with=`. Va al `occlusionTexture` del material. Sin `uv=`, usa las UV de textura si vienen de un `unwrap()` limpio y si no las de lightmap (las crea si faltan). |
| `baja \| bake_normal(_alta, size=1024, cage=)` | Hornea el detalle de una malla densa sobre la parte de pocos polígonos como mapa de normales en espacio tangente (convención glTF/OpenGL, verde hacia arriba), con las mismas tangentes que lleva el `.glb`. Si la parte no tiene UV, la desenvuelve primero. `cage=` es hasta dónde buscan los rayos (por defecto 5 % del tamaño). |
| `lods("roca", [0.5, 0.25])` | Al final, cuando la parte está terminada: la vuelve `roca_LOD0` y suma `roca_LOD1`, `roca_LOD2`... simplificadas, dentro del grupo `roca`. Las UV y las UV de lightmap pasan a cada nivel, así que los mapas horneados siguen calzando. |
| `collider("caja", "box"\|"sphere"\|"convex"\|"mesh", naming=, max_verts=64, ratio=0.25)` | Suma una colisión simple. `convex` es la envolvente convexa con a lo sumo `max_verts` vértices (Unity acepta hasta 255); `mesh` es una copia simplificada para el escenario estático. |
| `scatter(_piedrita, on="suelo", faces="top", count=60, seed=4, min_dist=0.5, align=, spin=true, scale=(0.6, 1.6), max_slope=25, sink=0.02)` | Reparte copias de una malla sobre la superficie de una parte, según el área y siempre igual con la misma `seed`. Salen como instancias (una sola malla en el `.glb`). `align=1` las inclina con la superficie, `max_slope=` evita pendientes, `sink=` las hunde un poco. |

## Nombres que entiende cada motor

| Motor | LOD | Colisión |
|---|---|---|
| Unity (`naming="unity"`, por defecto) | `roca_LOD0`, `roca_LOD1`... (Unity arma el `LODGroup` solo con FBX; con `.glb`, el script de abajo) | `caja_collider_box`, `_sphere`, `_convex`, `_mesh` (los lee el script de abajo) |
| Godot (`naming="godot"`) | `roca_LOD0`... | `caja-colonly`, `roca-convcolonly`: Godot crea el cuerpo estático al importar |
| Unreal (`naming="unreal"`) | `roca_LOD0`... | `UBX_caja`, `USP_bola`, `UCX_roca`: Unreal los toma como colisión al importar |

![LODs de la roca con su mapa de normales y la colisión convexa](../images/juegos/lods_y_colisiones.png)

## Mapas horneados

El AO de las piezas estáticas usa las UV de lightmap; el de la roca usa sus UV de textura, porque
vienen de un `unwrap()` sin solapes. Las normales de la roca salen de `_roca_alta`, una versión
de 20 000 caras que no se exporta porque su nombre empieza con `_`.

![AO del suelo, normales y AO de la roca, AO de la caja](../images/juegos/mapas_horneados.png)

Comparado con el horneado de normales de Blender (Cycles) sobre las mismas mallas, la diferencia
mediana por píxel es de 0,3°: los mapas siguen la misma convención y se ven igual en Blender,
Unity y Godot.

## En Unity

1. Instala glTFast (`com.unity.cloud.gltfast`) o UnityGLTF para importar `.glb`.
2. Copia [examples/juegos/unity/Sculta3DClaudeSetup.cs](../../examples/juegos/unity/Sculta3DClaudeSetup.cs) a una carpeta `Editor` del proyecto.
3. Arrastra el modelo a la escena, selecciónalo y usa **Tools > 3D-claude > Preparar LODs y colisiones**.

El script crea el `LODGroup` de cada grupo con hijos `_LOD0`, `_LOD1`..., convierte las partes
`_collider_*` en `BoxCollider`, `SphereCollider` o `MeshCollider` (convexo o no) y oculta su
malla, y marca como estáticas para la iluminación global las mallas que traen UV de lightmap.
Se puede deshacer con Ctrl+Z.

## En Godot

Importa el `.glb` con `naming="godot"` en las colisiones: Godot crea los cuerpos estáticos solo.
Los LOD de Godot son automáticos; si se prefieren los de 3D-claude, deja visible `_LOD0` y usa
los demás con *Visibility Range*.

## Límites

- Pon `lightmap_uv()` y los horneados al final de cada parte: una operación que cambia la malla
  después (bevel, subsurf, booleanas) los descarta.
- Pon `mat()` o `shader()` antes de `bake_ao` y `bake_normal`: cambian el material entero y
  con él los mapas ya horneados.
- Un mapa de normales solo guarda pendientes. Para que se vean tablas o marcos en la versión
  baja, bisela los bordes de la versión alta (en `props_unreal.sculta` el marco del cajón lleva
  `bevel`).
- El AO se hornea sobre la malla completa (`_LOD0`). Los LOD más bajos lo reciben por sus UV, con
  algo menos de precisión.
- `lods` no acepta partes animadas ni con esqueleto.
- El script de Unity no se probó dentro de Unity en este cambio; usa solo la API de editor
  estándar (`LODGroup`, `MeshCollider`, `GameObjectUtility.SetStaticEditorFlags`).
