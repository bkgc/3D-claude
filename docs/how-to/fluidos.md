# Fluidos: agua, miel, lava y baba horneadas en una animación

`fluid(...)` (en español `fluido(...)`) simula un líquido que cae, choca y se esparce, y lo guarda
como un personaje con huesos y un clip. En Unity, Godot o Unreal llega como una animación normal:
el motor no simula nada mientras juegas, solo reproduce el clip.

Hay dos formas de hornearlo:

- `quality="pc"` (por defecto): una superficie lisa por cada frame. Se ve como líquido de verdad,
  pero pesa más (varios MB por segundo de clip).
- `quality="movil"`: una gotita por partícula, cada una en su hueso. Pesa muy poco y va bien en
  teléfonos.

![Agua en un vaso, una ola contra una roca y miel para móvil](../images/fluidos/fluidos.gif)

## Tres formas de soltar el líquido

```text
vaso = cyl(0.16, 0.32, segs=32) | cut(cyl(0.135, 0.6, segs=32, z0=0.03))
fluido("agua", "chorro", at=(0, 0, 1.3), velocity=(0, 0, -1.2), width=0.12, emit=1.0, duration=3, collide=["vaso"])

roca = box(0.35, 0.9, 0.4, at=(-1.2, 0, 0.2))
fluido("ola", "bloque", at=(-2.3, 0, 0), size=(0.5, 0.7, 0.6), velocity=(1.2, 0, 0), collide=["roca"])

fluido("miel", "bola", liquid="miel", quality="movil", at=(2.2, 0, 1.0), radius=0.2)
```

- `"chorro"` (`"stream"`): sale de una boquilla redonda en `at=`, hacia donde apunta `velocity=`,
  durante `emit=` segundos. `width=` es el ancho de la boquilla.
- `"bloque"` (`"block"`): una caja de líquido parada sobre `at=` que se suelta de golpe, como una
  presa que se rompe. `size=(ancho, fondo, alto)`.
- `"bola"` (`"ball"`, también `"gota"`): una esfera de líquido con centro en `at=` y radio
  `radius=`, que cae y salpica.

`at=` va en unidades de la escena. Los tamaños (`width=`, `size=`, `radius=`, `particle=`) van en
metros y las velocidades en metros por segundo, porque la gravedad es la de verdad.

## Líquidos

| `liquid=` | Cómo fluye |
|---|---|
| `"agua"` (`"water"`) | Suelta y rápida, se esparce en un charco. Azul y transparente. |
| `"miel"` (`"honey"`) | Espesa: se apila y se esparce despacio. Ámbar. |
| `"lava"` | Espesa y opaca, naranja. |
| `"baba"` (`"slime"`) | Medio espesa y pegajosa, verde. |

Puedes cambiar lo que trae cada líquido con `viscosity=` (de 0 a 1, cuánto se frena el líquido
contra sí mismo), `color=` y `opacity=`. Con `opacity=` menor que 1 el material sale
transparente (`alphaMode` BLEND en el glTF).

## Obstáculos y suelo

- `collide=["vaso", "mesa"]` hace que el líquido choque con esas partes de la escena. Escríbelo
  después de crear las partes. Funciona con piezas abiertas, como un vaso o una rampa.
- `floor=0` es la altura del suelo (por defecto 0). Con `floor=false` no hay suelo y el líquido
  cae para siempre.

## Opciones

| Opción | Qué hace |
|---|---|
| `duration=2.5` | Segundos de clip. |
| `fps=30` | Frames por segundo que se guardan. En PC, menos frames pesan menos. |
| `particle=` | Radio de cada partícula en metros. Por defecto 0.03 en PC y 0.05 en móvil (en un chorro, como mucho un sexto del ancho). Más pequeño es más detalle y más lento. |
| `max_particles=` | Tope de partículas: 6000 en PC y 400 en móvil. Si un bloque o una bola no caben, las partículas se agrandan solas; un chorro deja de salir y te avisa. |
| `detail=1` | Solo PC: lo fino de la superficie. 2 da el doble de detalle y unas cuatro veces los triángulos; 0.5 la mitad. |

## Cómo llega al motor

El líquido sale como un personaje con su propio esqueleto y un clip que se llama como el líquido
(`"agua"`, `"ola"`, `"miel"`).

- En PC, cada frame es una malla pegada a su propio hueso. Unas claves de escala en escalón
  (STEP) muestran un frame a la vez, como un flipbook de mallas. No hace falta ningún shader.
- En móvil, cada partícula es un hueso con una gotita de 20 triángulos, y las partículas que
  todavía no han salido esperan escondidas con escala casi cero.

En Unity importa el `.glb` (con glTFast o UnityGLTF), arrastra el objeto a la escena y reproduce
el clip con un `Animator` o un `Animation`. En Godot, el `AnimationPlayer` del `.glb` ya trae el
clip.

## Límites

- El clip se reproduce una vez: una cascada que no termina no cierra bien en bucle. Para eso
  conviene una malla con una textura de agua que se desplaza en el motor.
- El líquido no empuja a los objetos ni a los personajes; solo choca con ellos.
- Las piezas muy grandes (un plano de suelo de varios metros en un solo triángulo) no cuentan como
  obstáculo; usa `floor=` para el suelo.
- La calidad PC puede pesar varios MB. Si el archivo sale grande, baja `fps=`, usa `detail=0.8`,
  sube `particle=` o acorta `duration=`.

Ejemplo completo: [examples/fluidos/fluidos.sculta](../../examples/fluidos/fluidos.sculta).
