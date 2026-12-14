# Personajes animados para videojuegos

`character(...)` crea un personaje listo para un juego: las piezas del cuerpo y un esqueleto de
huesos con jerarquía. `animate(...)` le pone las animaciones de juego, cada una en su propio clip,
y la exportación de escena (`--scene`) las escribe en `.glb` (Unity, Godot, la web) y en `.blend`
(una acción de Blender por animación).

![Personajes de ejemplo](../images/characters/personajes.png)

![Caballero animado](../images/characters/caballero.gif)
![Lobo animado](../images/characters/lobo.gif)

## Uso rápido

```text
character("heroe", weapon="espada", shield=true)
animate("heroe", presets="all")
```

```sh
sculta eval --scene heroe.sculta -o heroe.glb     # Unity y Godot
sculta eval --scene heroe.sculta -o heroe.blend   # Blender
```

El personaje mira hacia -Y en Sculta, que es +Z (adelante) en glTF, Unity y Godot. Mide 1.8 m
(el cuadrúpedo, 0.9 m) y tiene los pies en el suelo.

## Opciones de `character`

| Opción | Valores | Por defecto |
| --- | --- | --- |
| `kind` | `"humanoid"` (`humano`), `"quadruped"` (`cuadrupedo`, `lobo`, `perro`) | `humanoid` |
| `height` | Altura en unidades del modelo | 1.8 m humanoide, 0.9 m cuadrúpedo |
| `at` | Dónde se para, `(x, y, z)` | `(0, 0, 0)` |
| `style` | `"blocky"` (`bloques`) o `"round"` (`redondo`) | `blocky` |
| `hair` | `"short"`, `"long"`, `"none"`, `"helmet"` (`casco`), `"wizard"` (`mago`) | `short` |
| `hair_color` | Color del pelo, casco o sombrero | según `hair` |
| `weapon` | `"none"`, `"sword"` (`espada`), `"axe"` (`hacha`), `"staff"` (`baston`) | `none` |
| `shield` | `true` o `false` | `false` |
| Colores | `skin`, `shirt`, `pants`, `shoes`, `eyes`, `metal`, `wood`, `fur`, `nose` como `(r, g, b)` | colores base |

`hair`, `weapon` y `shield` son solo para humanoides. Cada color crea su propio material
(`heroe_skin`, `heroe_shirt`, ...), así que después se puede cambiar con `shader(...)` o en
Blender.

## Huesos

Cada hueso es un grupo con su pivote en la articulación. Las piezas cuelgan del hueso que las
mueve, por eso al girar el hombro se mueve todo el brazo.

| Humanoide | Cuadrúpedo |
| --- | --- |
| `heroe/hips` (cadera) | `lobo/body` |
| `heroe/hips/spine` (torso) | `lobo/body/head` |
| `heroe/hips/spine/head` | `lobo/body/tail` |
| `heroe/hips/spine/arm_l`, `arm_r` (hombros) | `lobo/body/leg_fl`, `leg_fr` (patas delanteras) |
| `.../arm_l/forearm_l`, `arm_r/forearm_r` (codos) | `lobo/body/leg_bl`, `leg_br` (patas traseras) |
| `heroe/hips/leg_l`, `leg_r` (caderas) | |
| `.../leg_l/shin_l`, `leg_r/shin_r` (rodillas) | |

`_l` es el lado izquierdo del personaje. El arma va en `forearm_r` y el escudo en `forearm_l`.

## Animaciones

| Acción | En español | Duración | Tipo |
| --- | --- | --- | --- |
| `idle` | `quieto` | 2 s | bucle |
| `walk` | `caminar` | 1 s (0.9 s cuadrúpedo) | bucle |
| `run` | `correr` | 0.6 s (0.5 s cuadrúpedo) | bucle |
| `jump` | `saltar` | 1 s | una vez |
| `attack` | `atacar` | 0.8 s (0.6 s cuadrúpedo) | una vez |
| `hit` | `golpeado`, `herido` | 0.5 s | una vez |
| `die` | `morir` | 1.4 s | una vez, termina en el suelo |
| `wave` | `saludar` | 1.6 s | una vez (solo humanoide) |

```text
animate("heroe", presets="all")                       # todas
animate("heroe", presets=["quieto", "caminar"])       # algunas
animate("heroe", preset="atacar", clip="Slash", duration=0.5, amount=1.3)
```

- Cada acción va en su propio clip, con el nombre en inglés (`walk`, `run`, ...).
- `clip=` cambia el nombre de una sola acción; `duration=` la acelera o la frena; `amount=` la
  exagera (más de 1) o la suaviza (menos de 1).
- Las animaciones son en el lugar: el personaje no avanza. El juego lo mueve y elige el clip.
- Todas las acciones tocan los mismos huesos, así que al pasar de `die` a `idle` el personaje se
  vuelve a parar sin restos de la animación anterior.
- Siguen funcionando los keyframes propios sobre un hueso:
  `animate("lobo/body/head", clip="bark", times=[0, 0.15, 0.3], rot=[(0,0,0), (-20,0,0), (0,0,0)])`.

## Personajes propios

Las acciones funcionan con cualquier modelo que tenga los mismos nombres de huesos. Arma el
personaje con tus piezas, ponlas en grupos con esas rutas y pivotes en las articulaciones, y usa
`animate("robot", presets="all")`. Los movimientos se ajustan a la altura de la cadera.

## En el motor del juego

Los huesos son nodos con piezas rígidas (como los personajes de bloques de muchos juegos), no un
esqueleto con piel deformable.

- **Unity:** importa el `.glb` con un importador glTF (glTFast o UniGLTF) o el `.blend`. Cada
  clip aparece como una animación; úsalas con un Animator en modo Generic. El modo Humanoid de
  Unity necesita un esqueleto con piel, así que no aplica.
- **Godot:** el `.glb` llega con un AnimationPlayer que trae un clip por acción. Marca
  `idle`, `walk` y `run` como bucle en la importación.
- **Blender:** el `.blend` trae una acción por animación y cada hueso tiene sus pistas NLA. Elige
  la acción activa en el editor de acciones para verla o seguir editándola.

Ejemplos: [examples/characters/](../../examples/characters/).

Personajes con esqueleto y piel (como los de KayKit Character Animations), con clips del pack y
nuevos: [personajes con esqueleto](personajes-con-esqueleto.md).
