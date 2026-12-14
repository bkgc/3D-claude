# Modificadores de deformación y booleanos al estilo de Blender

`deform(...)` y `boolean(...)` cubren los modificadores de deformación y el booleano de
Blender. Al exportar a `.blend`, las piezas llegan con esos modificadores **vivos**: la malla
base más la pila de modificadores, con los mismos valores, para seguir editándolos en Blender.

![Modelos de ejemplo con modificadores](../images/modifiers/montage.png)

## Uso rápido

```text
jarron = cyl(0.5, 1.6, segs=6) | deform("twist", axis="z", angle=120, subdivs=12)
       | deform("taper", axis="z", factor=-0.35, subdivs=12) | deform("smooth", 0.3, repeat=2)
placa  = box(3, 0.1, 1.6) | deform("bend", axis="x", angle=50)
       | boolean("difference", cyl(0.12, 2, axis=y), at=[(-0.5, 0, 0.6), (0.5, 0, 0.6)])
```

```sh
sculta eval --scene jarron.sculta -o jarron.glb     # malla final
sculta eval --scene jarron.sculta -o jarron.blend   # malla base + modificadores vivos
```

Ejemplos completos en [examples/modifiers/](../../examples/modifiers/).

## Modificadores de deformación

| Sculta | Blender | Valores |
| --- | --- | --- |
| `deform("bend", axis=, angle=)` | Simple Deform, Bend | `angle` en grados |
| `deform("twist", axis=, angle=)` | Simple Deform, Twist | `angle` en grados |
| `deform("taper", axis=, factor=)` | Simple Deform, Taper | `factor` entre -0.95 y 4 para quedar vivo |
| `deform("stretch", axis=, factor=)` | Simple Deform, Stretch | estira a lo largo del eje y adelgaza el centro |
| `deform("cast", shape=sphere\|cylinder, factor=, size=, axis=, at=)` | Cast | `factor=1` es la forma completa; `size` automático usa el radio medio; `at` es el centro (por defecto el centro de la caja) |
| `deform("smooth", factor=, repeat=)` | Smooth | promedia cada vértice con sus vecinos, sin cambiar la topología |
| `deform("displace", "rock", strength=, mid=, tile=, size=, seed=)` | Displace con textura de imagen | la altura sale de un [shader procedural](procedural-shaders.md) (preset, JSON o archivo); mueve cada vértice por su normal `(altura - mid) * strength` |

`subdivs=` corta la malla a lo largo del eje antes de doblar, torcer, afilar o estirar, como
haría falta en Blender para que la deformación sea suave. Con `subdivs=0` Sculta elige los cortes.

`displace` necesita vértices: úsalo sobre mallas densas (`icosphere(r, subdiv=5)`,
`subsurf(...)`). Con menos de 200 caras Sculta avisa.

## Subdivision Surface

```text
a | subsurf(2)                          # Catmull-Clark, dos niveles
a | subsurf(2, crease=true)             # deja marcados los bordes de 55° o más
a | subsurf(2, crease=60, render_levels=3)
```

| Sculta | Blender | Valores |
| --- | --- | --- |
| `subsurf(levels, crease=, render_levels=)` (también `subdiv` y `subdivision`) | Subdivision Surface, Catmull-Clark | `levels` de 0 a 4 (Levels Viewport); `render_levels` de 0 a 6 (Render, por defecto igual a `levels`); `crease=true` usa 55°, o un ángulo en grados |

- Los bordes con `crease` se deciden una vez, sobre la malla de entrada, y quedan marcados en
  todos los niveles, igual que los bordes con Crease 1 en Blender. Así una lata conserva sus
  tapas planas y un cubo con `crease=true` sigue siendo un cubo.
- Los bordes abiertos se suavizan como "Boundary Smooth: All" y las UV se reparten dentro de
  cada cara como "UV Smooth: None", así las texturas de paleta (KayKit) no se corren.
- En el `.blend`, la pieza llega con su modificador Subdivision (Use Limit Surface apagado) y los
  bordes marcados con Crease 1. En las pruebas, la malla que evalúa Blender coincide vértice a
  vértice y UV a UV con la de Sculta.

![Subdivision Surface: cubo, cubo subdividido, lata con bordes marcados, taza y almohada](../images/modifiers/subdivision.png)

Ejemplo: [examples/modifiers/subdivision.sculta](../../examples/modifiers/subdivision.sculta).

## Booleanos

```text
a | boolean("union", b)
a | boolean("difference", b, at=[(x, y, z), ...])
a | boolean("intersect", b)
```

Son equivalentes a `add`, `cut` e `intersect`, con los nombres del modificador de Blender.
También aceptan `op=` y los alias `add`/`join`, `cut`/`subtract` e `intersection`.

## Modificadores vivos en Blender

Al exportar a `.blend`, cada pieza cuya pila se puede reconstruir se abre en Blender con:

- La malla base (antes de los modificadores), con sus materiales y UV.
- Un modificador por cada paso: Simple Deform, Cast, Smooth, Displace, Subdivision o Boolean
  (modo Exact).
  Los centros de deformación son empties con nombre `<pieza> bend origin`, `cast center`, etc.
- Los cortadores de los booleanos como objetos en alambre, hijos de la pieza, en la colección
  `Sculta cutters`. Moverlos cambia el corte.

La malla que Blender evalúa coincide con la de Sculta: en las pruebas, las deformaciones
coinciden vértice a vértice y los booleanos dan el mismo volumen.

`mat`, `shader`, `smooth`, `move`, `rot` y `scale` uniforme conservan la pila. Otras operaciones
(`shell`, `bevel`, `scale` no uniforme, entre otras) la aplican: la
pieza sigue exportándose bien, solo que esos pasos llegan ya aplicados.

### Límites

- Dos deformaciones simples seguidas quedan vivas si usan el mismo eje y los mismos `subdivs`;
  si no, la pila empieza de nuevo desde la malla ya deformada.
- `smooth`, `displace` y `subsurf` después de un booleano o de una subdivisión empiezan una pila
  nueva.
- `stretch` queda vivo solo en escenas en metros (`units("m")`), porque el Stretch de Blender
  no escala igual con las unidades.
- `boolean("intersect", ...)` queda vivo solo con un cortador.
- Las mallas de más de 400 000 vértices se exportan ya aplicadas.
