# Telas y cuerdas: banderas, capas y puentes que se mueven

`cloth(...)` (en español `tela(...)`) simula una tela o una cuerda una sola vez, con gravedad,
viento y choques con el cuerpo del personaje, y guarda el movimiento en huesos. Cada partícula de
la simulación es un hueso y la malla tiene piel sobre esos huesos. En Unity, Godot o Unreal llega
como un modelo con piel y clips normales: el motor no simula nada mientras juegas, así que sirve
igual en PC y en móvil.

![Bandera, estandarte y cuerda con viento](../images/telas/bandera.gif)

![Capa sobre un personaje en tres clips](../images/telas/capa.gif)

## Los cuatro tipos

| Tipo | En español | Qué hace | Por defecto |
|---|---|---|---|
| `flag` | `bandera` | Rectángulo sujeto por el borde izquierdo (el lado del mástil) | 1,5 × 1 m, 10 × 7 partículas, viento de 7 m/s hacia +X |
| `banner` | `estandarte`, `pendon`, `cortina` | Rectángulo colgado del borde de arriba | 0,8 × 1,6 m, 7 × 9 partículas, brisa de 2 m/s |
| `cape` | `capa`, `manto` | Tela que cuelga de los hombros, más ancha abajo | Se ajusta a los hombros del personaje, 7 × 9 partículas |
| `rope` | `cuerda`, `soga`, `cola` | Cadena que cuelga de un punto, o sujeta de los dos extremos con `end=` | 1,5 m suelta y 0,6 m sobre un personaje, 16 partículas, brisa de 1,5 m/s |

## Tela suelta: banderas, estandartes y cuerdas

Sin `on=`, la tela es un personaje propio con un hueso raíz y un clip en bucle que se llama `wind`.

```text
mastil = cylinder(0.05, 4, at=(0, 0, 2))
cloth("bandera", "bandera", at=(0.05, 0, 3.95), width=1.5, height=1.0,
      stripes=[(0.85, 0.1, 0.12), (0.95, 0.8, 0.1), (0.1, 0.5, 0.22)], wind=(7, 0, 0))

poste_a = cylinder(0.08, 2, at=(-4, 3, 1))
poste_b = cylinder(0.08, 2, at=(0, 3, 1))
cloth("puente", "cuerda", at=(-4, 3, 1.95), end=(4, 0, 0), radius=0.04, rows=20, wind=(0, 3, 0))
```

- `at=` es el punto donde se sujeta: la esquina de arriba de la bandera, el centro del borde de
  arriba del estandarte o la punta de la cuerda.
- `turn=` gira la tela en grados alrededor del eje Z. El viento no gira con ella, porque es del
  mundo.
- `duration=2` es el largo del bucle en segundos. El viento y sus ráfagas se repiten justo en ese
  tiempo, y el final del clip se funde con el principio, así que el bucle no salta.
- `end=(dx, dy, dz)`, solo en cuerdas, es el otro extremo, medido desde `at=`. La cuerda mide un
  8 % más que la distancia y cuelga en curva; con `length=` la haces más larga.

## Capa sobre un personaje

Con `on="heroe"` la tela va sobre un personaje con esqueleto, hecho con `rig(...)` o
`rig_character(...)` (ver [personajes con esqueleto](personajes-con-esqueleto.md)). Se simula una
vez por cada clip del personaje: el borde de arriba sigue al pecho y la tela choca con el cuerpo.

```text
rig_character("heroe", hair="casco", weapon="espada")
rig_clips("heroe", "../kaykit_personajes/assets/Rig_Medium_General.glb", only=["Idle_A", "Throw"])
cloth("capa", "capa", on="heroe", color=(0.6, 0.08, 0.12))
```

- La capa cuelga del hueso `chest` (o `spine` si no lo hay). Con `bone=` la cuelgas de otro hueso,
  y para una cuerda o una cola sobre un personaje `bone=` es obligatorio:
  `cloth("cola", "cola", on="zorro", bone="hips", offset=(0, 0.2, 0))`.
- `offset=(x, y, z)` mueve el punto de sujeción en unidades del modelo, sobre los ejes del
  personaje (X a su izquierda, Y a su espalda, Z arriba).
- El ancho de arriba sale de la distancia entre los hombros y la capa se pone justo detrás de la
  espalda. `width=` es el ancho de abajo y `height=` el largo.
- El cuerpo con el que choca son cápsulas, una por hueso, ajustadas a las piezas de
  `rig_character` o a la malla del personaje. Con `collide=false` no choca con nada, ni con el
  suelo.
- Los clips cuyo nombre lleva walk, run, caminar, correr, andar o sprint reciben viento de frente
  (1,6 m/s al caminar y 4 m/s al correr), porque en el juego el personaje avanza aunque el clip
  corra en el sitio. Con `run_wind=false` no lo reciben.
- `clips=["Idle_A", "Walking_A"]` simula solo esos clips; en los demás la capa queda quieta en su
  pose de reposo.
- Si después agregas clips con `rig_clips` o `rig_clip`, o cambias el cuerpo con `rig_attach`,
  `rig_shape` o `rig_paint`, la capa se vuelve a simular sola en todos los clips.
- Los clips que no vuelven al punto de partida (morir, por ejemplo) se simulan desde la pose
  quieta y no se funden en bucle.

## Opciones

| Opción | Qué hace |
|---|---|
| `width=`, `height=` (o `length=`) | Tamaño en unidades del modelo. En una cuerda, `height=` es el largo. |
| `radius=0.03` | Grosor de la cuerda. |
| `cols=`, `rows=` | Partículas a lo ancho y a lo largo (2 a 32 y 2 a 48; cuerdas, 3 a 64 en `rows=`). Como máximo 400, porque cada una es un hueso. |
| `detail=3` | Cuántas veces más fina es la malla que la rejilla de partículas (1 a 6). |
| `color=(r, g, b)` | Color, o tinte si hay textura. |
| `stripes=[...]` | Franjas horizontales de arriba abajo, de 1 a 16 colores. Se guardan como una textura pequeña. |
| `texture="escudo.png"` | Imagen PNG o JPEG sobre la tela (U a lo ancho, V de arriba abajo). |
| `wind=(x, y, z)` | Viento en metros por segundo, sobre los ejes del mundo. |
| `gust=0.5` | Cuánto cambia el viento en ráfagas y ondas (0 a 1). |
| `stiffness=0.2` | Cuánto se resiste a doblarse (0 seda, 1 lona dura). |
| `damping=0.15` | Roce del aire que calma el movimiento (0 a 1). |
| `duration=2`, `clip="wind"` | Largo y nombre del clip de una tela suelta. |

Todas las telas tienen las dos caras: la malla va duplicada con las normales al revés, así que no
hace falta un material de dos caras.

## En el motor

- **Unity:** importa el .glb (con glTFast o UnityGLTF). Cada tela es un
  `SkinnedMeshRenderer` y cada clip es una animación; pon el clip `wind` en bucle en un `Animator` o
  en `Animation`. La capa usa los mismos clips del personaje, así que no cambia nada en tu
  Animator.
- **Godot 4:** el .glb trae un `Skeleton3D` y un `AnimationPlayer` con los clips. Marca `wind` como
  bucle en el panel de importación.
- **Unreal:** importa el .glb como Skeletal Mesh con sus animaciones.

Para móvil, baja `cols=`, `rows=` y `detail=`: una bandera de 6 × 4 partículas con `detail=2`
tiene 24 huesos y unos 150 vértices.

## Ejemplos

En [examples/telas/](../../examples/telas/):

- `bandera.sculta`: bandera en un mástil, estandarte en una viga y puente de cuerda.
- `capa.sculta`: capa sobre un personaje de KayKit con quieto, lanzar, recoger y un correr con
  claves.

```sh
cd examples/telas
sculta eval --no-strict --scene bandera.sculta -o bandera.glb
sculta eval --no-strict --scene capa.sculta -o capa.glb
```

## Límites

- La tela no choca consigo misma: una capa muy larga puede cruzarse en giros bruscos.
- Las cápsulas del cuerpo son una aproximación. Una armadura o un arma grande pueden atravesar la
  tela en algunos cuadros; súbelos con `offset=` o quita esos clips con `clips=`.
- No sirve con `character(...)`, que arma el personaje con grupos y sin huesos. Usa
  `rig_character(...)`.
- Las simulaciones son fijas: el viento del juego no las mueve. Si quieres otra fuerza de viento,
  hornea otra tela con otro `wind=` y cambia de clip.
- Revisé las animaciones con un visor propio que aplica la piel del .glb. No lo abrí en Unity,
  Godot ni Unreal.
