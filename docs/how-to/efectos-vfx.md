# Efectos en hojas de sprites (VFX)

`sculta vfx` dibuja efectos para partículas (explosión, humo, fuego, impacto, magia, polvo, corte
y rayo) cuadro por cuadro en una sola imagen con transparencia: una hoja de sprites. Unity, Godot
y Unreal la reproducen como animación de partícula, sin cálculo extra en el juego, así que sirve
igual en móvil y en PC.

![Los ocho efectos animados](../images/vfx/efectos.gif)

## Uso rápido

```bash
sculta vfx explosion --frames 16 --size 128 -o fx/explosion
```

Deja dos archivos:

- `fx/explosion.png`: la hoja, con los cuadros de izquierda a derecha y de arriba abajo,
  empezando arriba a la izquierda.
- `fx/explosion.json`: cuántos cuadros hay, columnas, filas, tamaño de cada cuadro, fps, si es
  un bucle y cómo mezclarlo (aditivo o alfa).

![Hoja de la explosión, 16 cuadros en 4 x 4](../images/vfx/hoja_explosion.png)

`sculta vfx --list` muestra todos los efectos. Las ocho hojas de esta guía salen con
[examples/vfx/hacer_efectos.sh](../../examples/vfx/hacer_efectos.sh).

## Efectos

| Efecto | Nombre en español | Tipo | Mezcla |
|---|---|---|---|
| `explosion` | `explosion` | Bola de fuego con destello, chispas y humo que se disipa | Una vez, aditiva |
| `smoke` | `humo` | Bocanadas de humo que suben y se abren | Bucle, alfa |
| `fire` | `fuego` | Llamas que suben con brasas | Bucle, aditiva |
| `hit` | `impacto` | Destello de golpe, onda y chispas cortas | Una vez, aditiva |
| `magic` | `magia` | Dos anillos, brillo y estrellitas | Una vez, aditiva |
| `dust` | `polvo` | Nube de polvo que se levanta del suelo | Una vez, alfa |
| `slash` | `corte` | Arco de espada con estela | Una vez, aditiva |
| `lightning` | `rayo` | Rayo con ramas que parpadea | Bucle, aditiva |

Los bucles pasan del último cuadro al primero sin salto.

## Opciones

| Opción | Qué hace |
|---|---|
| `--frames N` | Cuadros, de 4 a 64 (16 por defecto). La cuadrícula sale lo más cuadrada posible. |
| `--size PX` | Ancho y alto de cada cuadro, de 32 a 512 (128 por defecto). |
| `--seed N` | Otra variante del mismo efecto; la misma semilla da siempre la misma hoja. |
| `--color #RRGGBB` | Cambia el tono y deja las luces y sombras: fuego azul, magia verde, rayo rojo. También acepta `r,g,b` de 0 a 1. |
| `--fps N` | Velocidad que se anota en el `.json` (24 por defecto). |
| `--out`, `-o` | Prefijo de los archivos (por defecto, el nombre del efecto). |
| `--json` | Escribe el `.json` en pantalla. |

![Fuego azul y magia verde con --color](../images/vfx/variantes_color.png)

Desde Claude, con el servidor MCP conectado, la herramienta `vfx` hace lo mismo
(`action: "make"`, `effect`, `frames`, `size`, `color`, `out`) y devuelve la hoja como imagen.

## En el motor

**Unity:** copia [Sculta3DClaudeVfx.cs](../../examples/vfx/unity/Sculta3DClaudeVfx.cs) en una
carpeta `Editor`, importa el `.png` y el `.json` juntos, selecciona el `.png` y usa el menú
**3D-claude > Crear efecto desde hoja de sprites**. Crea el material (URP o pipeline integrado,
aditivo o alfa según el `.json`) y un Particle System con Texture Sheet Animation ya configurado.
A mano: Texture Sheet Animation en modo Grid, con `Tiles` = columnas y filas del `.json`.

**Godot:** en el `StandardMaterial3D` de las partículas, `Billboard Mode` = Particle Billboard,
`Particles Anim H Frames` = columnas y `V Frames` = filas; en el `ParticleProcessMaterial`,
`Animation > Speed` en 1 y la vida de la partícula igual a cuadros / fps.

**Unreal (Niagara):** en el renderizador de sprites, `Sub UV > Sub Image Size` = columnas y filas,
y el módulo `Sub UV Animation`.

## Límites

- Los efectos son 2D: se ven bien de frente, como cualquier partícula con billboard.
- Las hojas grandes pesan: 64 cuadros de 512 px son una imagen de 4096 x 4096. Para móvil,
  16 cuadros de 128 px suelen bastar.
