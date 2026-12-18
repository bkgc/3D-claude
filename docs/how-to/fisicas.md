# Destrucción con físicas (romper y simular)

Dos instrucciones hacen objetos que se rompen y caen de forma realista: `fracture()` parte una
pieza en trozos (como Cell Fracture en Blender) y `simulate()` calcula la caída de cada trozo con
gravedad, rebotes y choques, y la guarda como un clip de animación. En Unity, Godot o Unreal solo
se reproduce ese clip: el juego no calcula físicas, así que funciona igual en móvil.

![Torre de ladrillo que explota en trozos](../images/fisicas/torre.gif)

## Uso rápido

```text
torre = box(1.4, 1.4, 2.6, z0=0) | shader("bricks")
fracture("torre", pieces=24, seed=7, impact=(0.7, 0, 1.6), inside=(0.82, 0.74, 0.62))
simulate("torre", mode="explode", center=(1.1, 0, 1.5), force=6, duration=3,
         clip="romper", ground=0, shrink=0.5)
```

```bash
sculta eval --scene examples/fisicas/torre_destruible.sculta -o torre.glb
```

El `.glb` trae la torre ya partida en `torre_00`, `torre_01`... dentro del grupo `torre`, y un
clip `romper` que mueve todos los trozos a la vez. En el primer cuadro del clip la torre se ve
entera.

![Cajas, un barril y una caja frágil que caen sobre una mesa](../images/fisicas/cajas.gif)

## Instrucciones

| Instrucción | Qué hace |
|---|---|
| `fracture("parte", pieces=12, seed=1, impact=(x,y,z), inside=(r,g,b))` | Parte una pieza cerrada en trozos de Voronoi `parte_00`, `parte_01`... dentro del grupo `parte`. `impact=` junta trozos más pequeños cerca de un punto (donde pega el golpe). `inside=` es el color de las caras nuevas del corte. Devuelve la lista de nombres. Hasta 200 trozos. |
| `simulate("parte", mode="drop", duration=3, fps=30, clip="caer")` | Calcula la física de una pieza, de un grupo (todas sus piezas) o de una lista, y la hornea en un clip con claves de posición y giro en cada cuadro. |

Opciones de `simulate()`:

| Opción | Qué hace |
|---|---|
| `mode=` | `drop` (caen), `crumble` (se derrumban con un empujón pequeño y al azar) o `explode` (salen disparadas desde `center=` con `force=` en m/s). También acepta `caer`, `derrumbar` y `explotar`. |
| `ground=` | Altura del suelo. Si falta, es el punto más bajo de las piezas. |
| `colliders=["mesa"]` | Piezas fijas contra las que chocan, tomadas como cajas (su caja envolvente). |
| `bounce=` y `friction=` | Rebote de 0 a 1 (0,25 por defecto) y roce (0,6 por defecto). |
| `gravity=` | En m/s² (9,81 por defecto). |
| `delay=` | Segundos quietas antes de empezar, para que el clip arranque con el objeto entero. |
| `spin=` | Vueltas por segundo al azar al empezar (0,5 por defecto). |
| `shrink=` | Segundos al final en que cada trozo se encoge hasta desaparecer, como los escombros de un juego. |
| `seed=` | La misma semilla da siempre el mismo resultado. |

Cada pieza simulada queda con su pivote en su centro de masa, para que el giro se vea natural.

## En el motor

- **Unity:** importa el `.glb` con glTFast o UnityGLTF. El clip llega en el componente de
  animación del objeto; se reproduce al recibir el golpe (`animation.Play("romper")`).
- **Godot:** el clip queda en el `AnimationPlayer` de la escena importada.
- **Unreal:** se importa como animación del objeto; para trozos sueltos conviene importar la
  escena completa.

Para un objeto que debe verse entero hasta el golpe, usa `delay=` o deja el clip detenido en el
cuadro 0 hasta que el juego lo dispare.

## Límites

- Las piezas chocan entre sí como esferas, así que los montones quedan un poco encimados.
- Los `colliders=` son cajas: el hueco bajo una mesa cuenta como lleno.
- Las caras nuevas del corte no llevan UV; toman el color de `inside=`.
- Es una animación horneada: no reacciona a lo que pase en el juego. Para que reaccione, usa
  los trozos con los cuerpos rígidos del motor.
