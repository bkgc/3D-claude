# Animación por keyframes y exportación a Blender

`animate(...)` agrega keyframes a una pieza, a un conjunto de instancias o a un grupo.
Las exportaciones de escena (`--scene`) los escriben como animaciones glTF, y la exportación
a `.blend` los convierte en acciones de Blender con el rango de cuadros ya puesto, para seguir
trabajando la animación ahí.

![Modelos animados de ejemplo](../images/animated/montage.gif)

Para personajes de videojuego con esqueleto y animaciones como caminar, correr o atacar, mira
[personajes](personajes.md).

## Uso rápido

```text
aspa = box(2, 0.1, 0.05, at=(0, 0, 1)) | pivot((0, 0, 1))
animate("aspa", preset="spin", duration=2)
```

```sh
sculta eval --scene molino.sculta -o molino.glb     # glTF con animación
sculta eval --scene molino.sculta -o molino.blend   # escena de Blender con la acción lista
```

El objetivo va siempre entre comillas: el nombre de la pieza o la ruta del grupo
(`"windmill/rotor"`).

## Presets

| Preset | Qué hace | Valores por defecto |
| --- | --- | --- |
| `spin` (`girar`) | Vuelta completa alrededor de `axis` | `axis=z`, `duration=4`, `amount=1` vuelta (negativo gira al revés) |
| `bob` (`flotar`) | Sube y baja | `axis=z`, `duration=2`, `amount=0.1 m` |
| `swing` (`balancear`) | Se balancea de un lado a otro | `axis=x`, `duration=2`, `amount=30` grados |
| `pulse` (`latir`) | Crece y vuelve a su tamaño | `duration=1`, `amount=0.15` (15 %) |

```text
animate("gema", preset="bob", amount=0.2, duration=3)
animate("gema", preset="spin", duration=3)
```

## Keyframes propios

```text
animate("cofre/tapa", times=[0, 1, 2.5, 3.5, 4],
        rot=[(0,0,0), (-105,0,0), (-105,0,0), (0,0,0), (0,0,0)], interp="ease")
```

- `times`: segundos, en orden creciente, empezando en 0 o después.
- `move=[(x, y, z), ...]`: desplazamiento desde la posición de reposo, en unidades del modelo.
- `rot=[(rx, ry, rz), ...]`: rotación en grados (Euler XYZ) alrededor del pivote.
- `scale=[s, ...]` o `scale=[(sx, sy, sz), ...]`: factor sobre el tamaño de reposo.
- `interp`: `"linear"` (por defecto), `"step"` (salta de un valor al otro) o `"ease"`
  (entra y sale suave).
- Un mismo `animate` puede traer `move`, `rot` y `scale` a la vez, con los mismos `times`.

Repetir `animate` con el mismo objetivo y la misma propiedad reemplaza esa pista.
`animate("tapa", clear=true)` borra todas las pistas del objetivo, y `del("tapa")` también.
`checkpoint`, `rollback` y `undo` incluyen las animaciones.

## Pivotes

Rotar y escalar usan el origen del nodo. Sin pivote, ese origen es el origen del mundo, y la
pieza giraría alrededor de (0, 0, 0); Sculta avisa con una nota cuando pasa. Dale un pivote:

```text
rueda = cyl(0.3, 0.2, axis=x, at=(1, 2, 0.3)) | pivot("center")
group("auto/rueda", ["rueda", "tapacubo"], pivot=(1, 2, 0.3))
```

Los grupos animan a todos sus miembros juntos, y los grupos anidados suman sus movimientos
(la antena del auto se balancea encima de la carrocería que rebota).

## Clips y repetición

`clip="nombre"` separa animaciones: cada clip es una animación glTF y una acción de Blender
(por defecto todo va al clip `Animation`). Dentro de un clip, la duración es la de la pista más
larga. Una pista más corta se repite hasta completar el clip cuando cabe un número entero de
veces (un `bob` de 1 s en un clip de 3 s rebota tres veces); si no cabe exacto, se queda en su
última pose.

## En Blender

El importador glTF de Blender carga cada clip como una acción. El primer clip queda activo y los
demás van como pistas NLA, que puedes activar o mezclar en el editor NLA. La exportación
`.blend` deja la escena en el cuadro 0 con el rango de cuadros igual a la duración del clip a
24 fps, así que basta con darle Play. Los materiales procedurales llegan como nodos editables
(ver [Shaders procedurales](procedural-shaders.md)).

Las rotaciones de más de 90 grados entre dos keyframes se dividen en tramos más cortos para que
Blender y los motores no tomen el camino corto: una vuelta completa gira de verdad.

## Ejemplos

En [`examples/animated/`](../../examples/animated/) hay cuatro escenas con texturas procedurales:

| Archivo | Qué se anima |
| --- | --- |
| `windmill.sculta` | Las aspas del molino giran |
| `treasure_chest.sculta` | La tapa del cofre se abre y la gema flota girando |
| `crystal_shrine.sculta` | El cristal flota y los dos anillos giran en sentidos opuestos |
| `toy_car.sculta` | Ruedas, carrocería que rebota, antena y la pista que avanza |

```sh
sculta eval --scene examples/animated/windmill.sculta -o windmill.blend
```

La exportación `.blend` necesita Blender instalado (o `BLENDER_BIN` apuntando a él).
