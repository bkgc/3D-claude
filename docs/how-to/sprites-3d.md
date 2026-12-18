# Modelos 3D a hojas de sprites

`sculta sprites` toma un modelo 3D con sus animaciones y lo dibuja desde varias direcciones,
cuadro por cuadro, en una sola imagen: una hoja de sprites para juegos 2D, isométricos o 2.5D.
Sirve con cualquier escena de Sculta (personajes de `character()`, objetos con `animate()`,
esqueletos de `rig()`) y con cualquier `.glb`, por ejemplo un personaje con esqueleto bajado de
otra herramienta.

![Caballero caminando en 8 direcciones](../images/sprites/caballero_8_direcciones.gif)

## Uso rápido

```bash
sculta sprites --clip walk --dirs 8 --frames 8 --size 128 -o sprites/caballero examples/characters/caballero.sculta
```

Deja dos archivos:

- `sprites/caballero.png`: la hoja, con **una fila por dirección** y **una columna por cuadro**.
- `sprites/caballero.json`: tamaño de cada cuadro, columnas, filas, fps, si es un bucle, el nombre
  de cada fila (S, SW, W, ...) y el **pivote**: el píxel donde quedan los pies.

![Hoja del lobo corriendo: 8 direcciones x 8 cuadros](../images/sprites/hoja_lobo.png)

Todos los cuadros usan la misma cámara, con la misma escala y el mismo centro, así que el
personaje no salta ni cambia de tamaño mientras se anima, y los pies caen en el mismo píxel en
cada dirección.

`sculta sprites --list-clips modelo.glb` muestra las animaciones que trae el archivo. Las hojas de
esta guía salen con [examples/sprites/hacer_sprites.sh](../../examples/sprites/hacer_sprites.sh).

## Direcciones

Las filas van en el orden de la brújula, según hacia dónde mira el modelo en la pantalla:

| `--dirs` | Filas |
|---|---|
| 1 | S (de frente) |
| 2 | S, N |
| 4 | S, W, N, E |
| 8 | S, SW, W, NW, N, NE, E, SE |
| 16 | S, SSW, SW, WSW, W, ... |

S es el modelo de frente a la cámara; W, mirando a la izquierda de la pantalla. Si el frente de
tu modelo no apunta hacia la cámara en la fila S, gíralo con `--turn 90` (o 180, -90).

## Estilos

![El mismo cuadro en estilo suave, toon y pixel art](../images/sprites/estilos.png)

| Opción | Qué hace |
|---|---|
| `--shading soft` | Luz suave con relleno y un borde de luz: parece un render 3D pequeño (por defecto). |
| `--shading toon` | Tres bandas de luz planas, como un dibujo animado. |
| `--shading flat` | Sin luz: solo los colores del material. |
| `--outline #RRGGBB` | Contorno de un píxel alrededor de la silueta. |
| `--pixel` | Pixel art: sin suavizado, bordes duros y texturas sin filtrar. Usa tamaños chicos (32 a 64). |
| `--colors N` | Reduce toda la hoja a N colores (2 a 256), la misma paleta en todos los cuadros. |

La luz sale de arriba a la izquierda y gira con la cámara, así que todas las direcciones quedan
iluminadas igual.

## Todas las opciones

| Opción | Qué hace |
|---|---|
| `--clip NOMBRE` | Animación a dibujar (por defecto, la primera del archivo). |
| `--dirs N` | Direcciones, de 1 a 16 (8 por defecto). |
| `--frames N` | Cuadros por dirección, de 1 a 64 (8 por defecto). Un modelo sin animación da 1. |
| `--fps N` | Velocidad que se anota en el `.json`. Sin `--frames`, también decide cuántos cuadros salen. Sin ninguna de las dos, la hoja dura lo mismo que la animación. |
| `--no-loop` | Para animaciones que no se repiten (ataque, muerte, cofre que se abre): el último cuadro es el final de la animación. |
| `--size PX` | Ancho y alto de cada cuadro, de 16 a 1024 (128 por defecto). |
| `--elevation GRADOS` | Altura de la cámara: 0 es de lado (plataformas), 30 es la vista de muchos RPG (por defecto), 60 o más es casi desde arriba. |
| `--turn GRADOS` | Gira el modelo antes de dibujarlo. |
| `--out`, `-o PREFIJO` | Nombre de los archivos (por defecto, el del modelo más `_sprites`). |
| `--json` | Escribe el `.json` en pantalla. |

Un archivo `.sculta` se corre igual que con `sculta eval --scene`: las rutas a otros archivos
(`rig("x", "assets/personaje.glb")`) se buscan desde la carpeta donde corres el comando.

Desde Claude, con el servidor MCP conectado, la herramienta `sprites` dibuja la escena de la
sesión (`action: "clips"` lista las animaciones, `action: "make"` hace la hoja con las mismas
opciones y la devuelve como imagen).

## En el motor

### Unity

[examples/sprites/unity/Sculta3DClaudeSprites.cs](../../examples/sprites/unity/Sculta3DClaudeSprites.cs)
es un script de editor. Cópialo a una carpeta `Editor`, pon el `.png` y el `.json` en `Assets` y
elige el `.json` en **3D-claude > Importar hoja de sprites**. El script:

1. Corta la hoja en sprites con el pivote en los pies (filtro Point y sin compresión si es pixel art).
2. Crea un clip de animación por dirección (`caballero_walk_S.anim`, `caballero_walk_SW.anim`, ...).
3. Crea un Animator Controller con un estado por dirección.
4. Pone en la escena un objeto con SpriteRenderer y Animator para probarlo.

Para elegir la dirección en el juego, convierte el ángulo del movimiento en el índice de fila:

```csharp
// dirs = número de direcciones de la hoja; mov = dirección del movimiento en pantalla.
float grados = Mathf.Atan2(-mov.x, -mov.y) * Mathf.Rad2Deg;   // 0 = hacia abajo (S)
int fila = Mathf.RoundToInt(Mathf.Repeat(grados, 360f) / (360f / dirs)) % dirs;
animator.Play(sheetDirections[fila]);
```

### Godot

En un `AnimatedSprite2D`, crea un `SpriteFrames` y usa **Add frames from sprite sheet** con
`columns` horizontales y `rows` verticales del `.json`; toma solo la fila de cada dirección. El
pivote del `.json` (`pivot`) es el `offset` que deja los pies en el origen del nodo.

### Otros motores

Cualquier motor que corte hojas por cuadrícula sirve: cada cuadro mide `frame_width` x
`frame_height` y la fila `row` de `directions` es la dirección `name`.

## Límites

- La sombra en el suelo no se dibuja: ponla en el juego, así sirve en cualquier piso.
- Las texturas JPEG no se leen; esas partes usan su color base (las texturas de Sculta son PNG).
- Los materiales transparentes se dibujan opacos o se recortan (no hay vidrio semitransparente).
- Las animaciones de forma (morph targets) no se aplican; las de piezas y huesos sí.
- La hoja más grande es de 16384 píxeles por lado.
