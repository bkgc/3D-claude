# Modelos FBX y texturas de paleta

3D-claude lee archivos FBX binarios (los que exportan Blender, Unity, Maya y la mayoría de los
packs de juegos) y trae tres operaciones para trabajar con la textura de paleta que usan packs
como [KayKit](https://kaylousberg.com): cambiar un color (`recolor`), cambiar la textura completa
(`retexture`) y pintar modelos nuevos con la misma paleta (`atlas`).

![Variantes de muebles KayKit](../images/fbx/variantes.png)

## Leer un FBX

```text
silla = load("chair_A.fbx")
```

```sh
sculta eval --no-strict --scene sillas.sculta -o sillas.glb
sculta inspect chair_A.fbx
```

- **Ejes y unidades:** se leen de la configuración del archivo (`UpAxis`, `UnitScaleFactor`), así
  que un FBX de Blender y uno exportado para Unity llegan del mismo tamaño y de pie.
- **Transformaciones:** posición, rotación, escala, pivotes y offsets de cada objeto quedan
  aplicados a la malla.
- **Materiales y UVs:** cada material del FBX se conserva con su color, su opacidad y su textura
  de color, sobre la capa de UVs del modelo.
- **Texturas:** si la imagen va incrustada en el FBX se usa esa. Si no, se busca por nombre de
  archivo junto al FBX, en una carpeta `textures/` o `texture/` al lado, o en `../textures/` y
  `../texture/` (como en los packs KayKit, que traen `fbx/` y `texture/` por separado). La
  ruta absoluta guardada en el archivo (por ejemplo `C:\Users\...`) no hace falta. Solo se leen
  PNG y JPEG.
- **Lo que no se lee:** FBX en texto (ASCII), esqueletos, pesos de huesos, blend shapes y
  animaciones. `load()` avisa qué dejó fuera; para esos casos, exporta el modelo a `.glb` desde
  Blender.

Los modelos de juego suelen ser superficies abiertas, no sólidos cerrados. Por eso hace falta
`--no-strict` en la línea de comandos (o `strict: false` en la herramienta `eval` del servidor
MCP). Si necesitas un sólido cerrado para imprimir o para un booleano exacto, usa
`| solidify(t)`.

## Cambiar un color: `recolor`

```text
silla_roja  = load("chair_A.fbx") | recolor(from="#62a0d0", to="#c8443c")
silla_verde = load("chair_A.fbx") | recolor(from="#62a0d0", to="#52aa48")
                                  | recolor(from="#9b5a45", to="#daae7d")
```

`recolor` busca en la textura la franja que contiene `from` y la cambia completa a `to`,
conservando su degradado (más claro arriba, más oscuro abajo). Las demás franjas no cambian,
aunque tengan un tono parecido. También cambia los materiales sin textura de ese color.

- `from` y `to` aceptan `"#rrggbb"` o `(r, g, b)` entre 0 y 1.
- `tol=30` es cuántos grados de tono puede alejarse un color de `from` para contar como el mismo.
- Cada pieza recibe su propia copia de la imagen, así que las otras piezas que usan la paleta
  original no cambian.

## Cambiar la textura completa: `retexture`

```text
sofa = load("couch.fbx") | retexture("paleta_lavanda.png")
```

Cambia la imagen de todos los materiales con textura de la pieza por otra (PNG o JPEG) y conserva
las UVs. Sirve para las paletas alternativas que traen muchos packs, o una que hagas tú con el
mismo acomodo. En una pieza sin textura, la imagen se aplica sobre sus UVs; si no tiene, agrégalas
antes con `| unwrap()`.

## Modelos nuevos con la misma estética: `atlas`

![Modelos nuevos con la paleta KayKit](../images/fbx/nuevos_modelos.png)

```text
paleta = "furniturebits_texture.png"
_asiento = cyl(0.34, 0.12, segs=24, z0=0.66) | bevel(all, 0.035, segs=3) | atlas(paleta, color="#62a0d0")
_patas = union([box(0.09, 0.09, 0.7, z0=0) | move(0.18 * x, 0.18 * y, 0)
                for (x, y) in [(1, 1), (-1, 1), (1, -1), (-1, -1)]])
       | atlas(paleta, color="#9b5a45")
taburete = _asiento | add(_patas)
```

`atlas(paleta, color=...)` busca en la imagen la franja de ese color y le da a la pieza UVs dentro
de ella. Así un modelo hecho con primitivas usa la misma textura que los modelos del pack y se ve
del mismo estilo en Unity, Godot o Blender.

- `gradient=true` (por defecto) recorre el degradado de la franja de abajo hacia arriba de la
  pieza, como en los modelos KayKit. `gradient=false` usa un solo color. Un número entre 0 y 1
  usa esa fracción del degradado.
- Pinta cada parte antes de unirla: `add`, `cut` e `intersect` conservan las UVs de cada parte
  (y las interpolan en las caras que cortan).
- Los bordes redondeados (`bevel`) y las formas simples dan el aspecto de los packs low poly.

## Variantes animadas

Los modelos cargados con `load()` se animan igual que cualquier pieza: `pivot()` pone el punto de
giro (por ejemplo en la base, para que un mueble se meza apoyado en el suelo) y `animate()` crea
un clip con nombre, con un preset (`spin`, `bob`, `swing`, `pulse`) o con keyframes. Se pueden
combinar con `recolor`, con un `shader(...)` en lugar de la paleta y con `subsurf(...)` para
redondear el modelo sin perder la textura.

```text
mecedora = load("chair_C.fbx") | recolor(from="#619ecf", to="#8e5bb5") | pivot("base")
animate("mecedora", clip="mecer", times=[0, 1, 2], rot=[(7, 0, 0), (-7, 0, 0), (7, 0, 0)], interp="ease")

almohada = load("pillow_A.fbx") | shader("velvet", size=256) | subsurf(2) | pivot("base")
animate("almohada", clip="rebotar", times=[0, 0.5, 1], move=[(0, 0, 0), (0, 0, 0.45), (0, 0, 0)])
```

Cada clip llega como animación al `.glb` (Unity, Godot) y como acción al `.blend`. La escena
completa, con ocho muebles, está en
[examples/kaykit/sala_animada.sculta](../../examples/kaykit/sala_animada.sculta).

![Sala animada con muebles de KayKit](../images/fbx/sala_animada.gif)

## Colores de la paleta KayKit Furniture Bits

Colores del centro de cada franja de `furniturebits_texture.png`, para usar en `from=` y `color=`:

| Franja | Color |
| --- | --- |
| Madera oscura | `#9b5a45` |
| Madera clara | `#b17052` |
| Madera natural | `#daae7d` |
| Metal gris | `#818c91` |
| Blanco | `#d4dbde` |
| Crema | `#dcd2c5` |
| Negro | `#13191b` |
| Amarillo anaranjado | `#f9aa4e` |
| Azul | `#62a0d0` |
| Naranja óxido | `#c36532` |
| Verde | `#52aa48` |

Para otra paleta, abre la imagen en cualquier editor y toma el color del centro de la franja.

## Exportar

```sh
sculta eval --no-strict --scene variantes.sculta -o variantes.glb     # Unity, Godot, la web
sculta eval --no-strict --scene variantes.sculta -o variantes.blend   # para seguir en Blender
```

En el `.glb` las piezas que comparten imagen la comparten también en el archivo. En el `.blend`
cada material llega con su textura empaquetada.

Ejemplos completos en [examples/kaykit/](../../examples/kaykit/), con modelos de KayKit Furniture
Bits (CC0, Kay Lousberg).
