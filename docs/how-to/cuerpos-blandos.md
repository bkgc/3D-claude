# Cuerpos blandos: gelatina, slime y goma horneados en animaciones

`soft_body(...)` (en español `blando(...)`) convierte una pieza de la escena en un cuerpo blando:
la rellena de partículas unidas entre sí, simula cómo cae, se aplasta, rebota y tiembla, y lo
guarda como un personaje con huesos y un clip por movimiento. En Unity, Godot o Unreal llega como
una animación normal: el motor no simula nada mientras juegas, solo reproduce el clip, así que
funciona igual en PC y en teléfonos.

![Una gelatina que cae en una mesa, un slime con un golpe y un flan para móvil](../images/blandos/blandos.gif)

## Cómo se usa

Primero haz la pieza como siempre y después llama a `blando` con su nombre y los movimientos que
quieres:

```text
mesa = box(0.9, 0.9, 0.5, at=(-1.1, 0, 0.25))
gelatina = box(0.36, 0.36, 0.36, at=(-1.1, 0, 0.68)) | color(0.9, 0.15, 0.25)
blando("gelatina", ["caer", "golpe"], stiffness=0.35, height=0.7, spin=(0, 90, 0), collide=["mesa"])

slime = sphere(0.32, at=(0.3, 0, 0.32)) | color(0.35, 0.85, 0.3)
blando("slime", ["temblar", "golpe"], stiffness=0.25, push=(3, 0, 0))

flan = cyl(0.25, 0.3, segs=32, at=(1.4, 0, 0)) | color(0.95, 0.72, 0.3)
blando("flan", "temblar", quality="movil")
```

La pieza deja de ser una pieza suelta y pasa a ser un personaje con el mismo nombre. El color y
el material de la pieza se mantienen.

## Movimientos

Cada movimiento sale como un clip con su nombre en inglés:

| Movimiento | Clip | Qué hace |
|---|---|---|
| `"caer"` (`"drop"`) | `drop` | Sube la pieza `height=` metros, la suelta, se aplasta al tocar el suelo o un obstáculo, rebota y se queda quieta. Se reproduce una vez. |
| `"golpe"` (`"hit"`) | `hit` | La base queda pegada al suelo y la pieza recibe un empujón; tiembla y vuelve a su forma. Termina igual que empieza, así que sirve para cada golpe que reciba en el juego. |
| `"temblar"` (`"wobble"`) | `wobble` | La base queda pegada y la pieza se balancea y se aplasta sola. Está hecho para repetirse en bucle, como animación de reposo. |

Puedes pedir varios a la vez con una lista: `["caer", "golpe", "temblar"]`.

## Opciones

| Opción | Qué hace |
|---|---|
| `stiffness=0.4` | Dureza, de 0 a 1. Cerca de 0 es gelatina muy blanda; cerca de 1, goma firme. |
| `damping=0.15` | Cuánto se calma el temblor, de 0 a 1. Con 0 sigue temblando mucho rato. |
| `bounce=0.35` | Al caer, cuánto rebota, de 0 a 1. |
| `friction=0.6` | Cuánto se frena al deslizar por el suelo, de 0 a 1. |
| `height=1` | `"caer"`: altura en metros desde la que cae. |
| `velocity=(x, y, z)` | `"caer"`: velocidad inicial en metros por segundo, para lanzarla. |
| `spin=(x, y, z)` | `"caer"`: giro inicial en grados por segundo alrededor de cada eje. |
| `push=(x, y, z)` | `"golpe"`: el empujón en metros por segundo y desde qué lado viene. |
| `amount=1` | `"temblar"`: cuánto se balancea. 1 mueve la parte de arriba un 15 % del tamaño de la pieza. |
| `duration=` | Segundos de cada clip. Por defecto 2.5 para caer, 1.5 para golpe y 1.2 para temblar. |
| `fps=30` | Frames por segundo que se guardan. |
| `floor=0` | Altura del suelo; `floor=false` quita el suelo. |
| `collide=["mesa"]` | Partes de la escena con las que choca al caer. |
| `quality="pc"` | `"pc"` o `"movil"`, ver abajo. |
| `resolution=` | Partículas a lo largo del lado más largo, de 2 a 10. Cambia lo que pone `quality=`. |

## PC y móvil

- `quality="pc"` (por defecto): unas 6 partículas a lo largo del lado más largo (hasta unos 200
  huesos) y 4 pesos por vértice. Las curvas salen más suaves.
- `quality="movil"`: 4 partículas por lado (hasta 64 huesos) y 2 pesos por vértice, que es lo que
  aguantan bien la mayoría de los teléfonos.

Las piezas con pocos triángulos, como una caja, se subdividen solas para que puedan doblarse.

## Cómo llega al motor

Cada partícula es un hueso con claves de posición y rotación en cada frame, y la malla va pegada
a los huesos más cercanos. En Unity importa el `.glb` (con glTFast o UnityGLTF), arrastra el objeto
a la escena y reproduce el clip con un `Animator` o un `Animation`. En Godot, el
`AnimationPlayer` del `.glb` ya trae los clips.

Los clips se llaman igual en todas las piezas (`drop`, `hit`, `wobble`). Si guardas varias piezas
blandas en el mismo `.glb`, los clips con el mismo nombre se juntan en una sola animación y se
mueven a la vez. Para usarlas por separado en el juego, exporta cada una en su propio archivo.

## Límites

- Funciona mejor con piezas cerradas (una caja, una esfera, un cilindro). Si la pieza está abierta,
  se rellena toda su caja.
- Las texturas y los colores por vértice de la pieza no se pasan al cuerpo blando, solo el color
  y el material.
- `"golpe"` y `"temblar"` dejan quieta la capa de partículas de abajo, así que la pieza debe estar
  apoyada en algo.
- Las partes que pones en `collide=` no se mueven; solo sirven de obstáculo.
