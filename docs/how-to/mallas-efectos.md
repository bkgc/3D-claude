# Mallas de efectos y disolución

`effect(...)` (o `efecto(...)`) crea mallas delgadas para efectos de juego: tajos de espada, ondas
en el suelo, rayos, conos, auras, escudos, tornados y portales. Salen en el `.glb` con todo lo que
un shader de efectos necesita:

- **UV**: `u` recorre la forma (a lo largo del tajo, alrededor del anillo o del rayo) y `v` va de
  un borde al otro. Las formas cerradas dan la vuelta de `u = 0` a `u = 1` sin costura visible.
- **Alfa por vértice** (`COLOR_0`): los bordes se desvanecen solos con `fade=`.
- **Material** `efecto_<nombre>`: emisivo, transparente (alpha blend) y de dos caras, así que el
  `.glb` ya se ve como un efecto en cualquier visor, aunque no le pongas un shader.

Además trae dos shaders para Unity (URP) y dos para Godot 4: uno de efectos con ruido animado y uno
de **disolución** que sirve para cualquier modelo (personajes, enemigos, objetos).

![Las 8 mallas de efectos con el shader de efectos](../images/efectos/mallas.gif)

## Uso rápido

```text
tajo  = effect("slash", radius=1.3, width=0.5, arc=200, color="#bfe9ff", strength=3, at=(0, 0, 1.1))
onda  = efecto("onda", radius=1.4, width=0.25, at=(0, -0.9, 0.02))
rayo  = effect("beam", radius=0.3, height=6, color=(1, 0.4, 0.2))

animate("tajo", times=[0, 0.2], rot=[(0, 0, 80), (0, 0, -60)], interp="ease", clip="ataque")
animate("onda", times=[0.1, 0.45], scale=[(0.1, 0.1, 1), (1.3, 1.3, 1)], clip="ataque")
```

```sh
sculta eval --scene examples/efectos/espadazo.sculta -o espadazo.glb
```

El origen de cada efecto (su pivote) queda en el punto de `at=`, así que `animate(...)` y el motor
lo giran y lo agrandan en su sitio. Para inclinarlo usa `rot=` dentro de `effect(...)`, no
`| rot(...)`, que gira alrededor del origen del mundo.

## Formas

| Forma | En español | Qué es | Tamaño por defecto |
|---|---|---|---|
| `slash` | `tajo`, `corte` | Media luna horizontal delante del personaje (hacia -Y), con las puntas afinadas | radio 1, ancho 0.35·r, arco 160° |
| `ring` | `onda`, `anillo` | Anillo plano en el suelo: onda expansiva, aterrizaje, impacto | radio 1, ancho 0.25·r |
| `beam` | `rayo`, `laser`, `pilar` | Tubo abierto hacia +Z: láser, pilar de luz | alto 8·r |
| `cone` | `cono`, `chorro` | Cono que se abre hacia arriba: chorro, llamarada, hechizo en cono | alto 2·r |
| `aura` | `aura` | Tubo que se abre y se desvanece arriba: aura de poder alrededor del personaje | alto 2.2·r |
| `dome` | `escudo`, `cupula` | Media esfera: escudo, explosión | radio 1 |
| `tornado` | `tornado`, `remolino` | Embudo retorcido que se abre hacia arriba | alto 3·r, `twist=1` |
| `portal` | `portal`, `circulo` | Disco vertical mirando a -Y (hacia la cámara): portal, círculo mágico | radio 1, centro a la altura del radio |

## Opciones

| Opción | Por defecto | Qué hace |
|---|---|---|
| `radius=` / `r=` | 1 | Radio de la forma (segundo valor sin nombre: `effect("ring", 2)`) |
| `height=` / `h=` | según la forma | Alto de rayo, cono, aura y tornado |
| `width=` / `w=` | según la forma | Ancho de la banda del tajo y del anillo |
| `arc=` | 160 | Grados que barre el tajo (10 a 360) |
| `twist=` | 1 | Vueltas del tornado (de -8 a 8) |
| `segments=` / `segs=` | según el tamaño | Divisiones a lo largo de la forma (3 a 256) |
| `color=` | celeste | Color del brillo: `(r, g, b)` de 0 a 1 o `"#rrggbb"` |
| `strength=` / `glow=` | 2 | Fuerza del brillo (glTF `emissiveStrength`; con bloom se ve más) |
| `fade=` | 0.25 | Qué parte de cada borde se desvanece (0 a 0.5) |
| `alpha=` | 1 | Transparencia de todo el efecto |
| `at=`, `rot=`, `z0=` | | Lugar, giro y altura, como en las demás formas |

## Cómo está hecha la malla

Cada efecto es una lámina muy delgada pero cerrada (el modo estricto la acepta como sólido). Solo
la cara de adelante se ve: la de atrás y el canto tienen alfa 0, así el material de dos caras no
dibuja el efecto dos veces. Si haces tu propio shader, multiplica por el alfa del vértice.

## En Unity (URP)

1. Copia la carpeta [examples/efectos/unity/](../../examples/efectos/unity/) dentro de `Assets/`.
2. Importa el `.glb` con glTFast (o el importador de glTF que uses).
3. Selecciona el modelo y usa el menú **3D-claude > Usar shader de efectos en la selección**. Crea
   materiales con el shader `3D-claude/Efecto` en `Assets/3D-claude/Efectos` para cada material que
   empieza con `efecto_`, copiando su color.
4. Activa **Bloom** en el Volume de la escena para que el brillo se note.

Lo que puedes ajustar en el material `3D-claude/Efecto`:

| Propiedad | Para qué |
|---|---|
| Color, Intensidad | Color HDR y fuerza del brillo |
| Textura, Desplazamiento | Una textura propia que se mueve en U y V |
| Escala, Velocidad y Fuerza del ruido | El ruido que recorre el efecto (escala U entera para que no haya costura) |
| Disolución, Ancho y Color del borde | Hace desaparecer el efecto con un borde brillante |
| Fresnel | Brilla más en los bordes vistos de lado (bueno para escudos) |
| Mezcla | Aditivo (brilla sobre el fondo) o Transparente (puede oscurecer) |

### Disolución de personajes y objetos

![Personaje disolviéndose junto a un escudo que se disuelve](../images/efectos/disolucion.gif)

El shader `3D-claude/Disolucion` es opaco, con luz, sombras y niebla, y sirve para cualquier modelo
(no solo para los efectos). Hace que el modelo desaparezca por manchas de ruido con un borde que
brilla. Con **Por altura** desaparece de abajo hacia arriba, entre la Altura donde empieza y la
Altura donde termina (en metros del mundo).

1. Selecciona el personaje y usa **3D-claude > Usar shader de disolución en la selección**. Copia
   la textura y el color de cada material.
2. Agrega el componente `Sculta3DClaudeDisolver` y llama `Disolver()` cuando muera el enemigo, o
   `Aparecer()` cuando aparezca. `duracion` es el tiempo en segundos y `destruirAlTerminar` borra
   el objeto al final. `Fijar(0.5)` deja la disolución a la mitad.

## En Godot 4

Copia [examples/efectos/godot/](../../examples/efectos/godot/) a tu proyecto y crea un
`ShaderMaterial` con:

- `efecto.gdshader` para las mallas de efectos (aditivo; cambia `blend_add` por `blend_mix` en la
  primera línea si lo quieres transparente).
- `disolucion.gdshader` para disolver cualquier modelo. Anima el parámetro `disolucion` de 0 a 1
  con un `Tween` o un `AnimationPlayer`.

Para el brillo, activa **Glow** en el `WorldEnvironment`.

## Ejemplos

- [catalogo.sculta](../../examples/efectos/catalogo.sculta): las 8 formas con una animación cada
  una (clip `efectos`).
- [espadazo.sculta](../../examples/efectos/espadazo.sculta): dos tajos, una onda en el suelo y un
  destello (clip `espadazo`).
- [hechizos.sculta](../../examples/efectos/hechizos.sculta): escudo, curación con aura y portal
  (clip `hechizos`).

## Límites

- Los shaders de Unity y Godot y los scripts de C# no se compilaron en Unity ni en Godot al
  escribir esta guía. Las imágenes de arriba salen de un renderizador de prueba que repite las
  mismas cuentas del shader; si algo no compila en tu versión, avísame el error.
- Los shaders de Unity son para URP. En el pipeline integrado (Built-in) o en HDRP hay que
  adaptarlos.
- En el `.blend` el material queda como uno emisivo simple: el ruido y la disolución son de los
  shaders del motor.
