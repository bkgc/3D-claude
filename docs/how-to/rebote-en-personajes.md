# Rebote en personajes: sombreros, pelo, crestas y colas que se mueven solos

`jiggle(...)` (en español `rebote(...)`) le pone un resorte a una parte del personaje. Un
sombrero, una melena, una cresta, unas orejas o una cola se quedan un poco atrás cuando el cuerpo
se mueve, se pasan de largo y vuelven a su sitio. El resorte se simula una vez por cada clip y se
guarda como claves de rotación normales. En Unity, Godot o Unreal llega como animación: el motor
no simula nada mientras juegas, así que sirve igual en PC y en móvil.

![Sombrero, pelo y cresta con rebote en dos clips](../images/rebote/rebote.gif)

## Partes que rebotan

Las partes que ya van sobre un hueso del personaje (las que pone `rig_character` o las que pones
tú con `rig_attach`) reciben un hueso nuevo. Ese hueso cuelga del hueso en el que iban, gira desde
un pivote y lleva las partes consigo.

```text
rig_character("mago", hair="mago")
rig_clips("mago", "../kaykit_personajes/assets/Rig_Medium_General.glb", only=["Idle_A", "Hit_A"])
rebote("mago", "sombrero", parts=["hat", "hat_brim"], stiffness=0.35, damping=0.2)
```

- El primer valor es el personaje y el segundo el nombre del rebote, que también es el nombre del
  hueso nuevo. Si no le pones nombre, se llama como la primera parte más `_jiggle`.
- `parts=` lleva una o varias partes que rebotan juntas. Con `rig_character` puedes escribir el
  nombre corto: `"hat"` encuentra `"mago_hat"`.
- `bone=` cuelga el hueso nuevo de otro hueso. Si no lo das, cuelga del hueso en el que iba la
  primera parte.
- `pivot=` es el punto desde el que gira:
  - `"auto"` (por defecto): el punto de la parte más cercano a la articulación del hueso. Sirve
    para sombreros, crestas y orejas.
  - `"top"` o `"arriba"`: el centro de arriba de la parte. Sirve para pelo que cuelga de la nuca.
  - `"bottom"` o `"abajo"` y `"center"` o `"centro"`.
  - Un punto `(x, y, z)` en unidades del modelo.

## Huesos que ya existen

Si el personaje ya tiene huesos para la cola, una coleta o unas orejas (por ejemplo, uno que
cargaste con `rig("dragon", "dragon.glb")`), `bones=` les pone el resorte encima de sus propias
claves:

```text
rebote("dragon", "cola", bones=["tail1", "tail2", "tail3"], stiffness=0.4)
```

La cadena se simula de la raíz a la punta, así que cada eslabón sigue el balanceo del anterior y
la punta se mueve más que la base.

## Opciones

| Opción | Qué hace |
|---|---|
| `stiffness=0.5` | De 0 a 1. Con 0 es blando y lento (una oscilación por segundo); con 1 es firme y rápido (unas 10). |
| `damping=0.3` | De 0 a 1. Con 0 sigue oscilando mucho rato; con 1 se asienta de inmediato. |
| `amount=1` | De 0 a 3. Escala el balanceo: 0 lo apaga y más de 1 lo exagera, para un estilo de dibujo animado. |
| `max_angle=50` | Giro máximo en grados, para que el pelo no atraviese la cabeza. |
| `clips=["Idle_A", "Hit_A"]` | Simula solo esos clips. Sin esta opción, se simulan todos. |

## Cómo se simula

- Cada clip que termina como empieza (quieto, bailar) se toma como bucle. El resorte se calienta
  durante unas vueltas y el final se funde con el principio, así que el bucle no salta.
- Los clips que no vuelven al punto de partida (golpe, morir) empiezan con el resorte quieto.
- Si después agregas clips con `rig_clips` o `rig_clip`, o mueves partes con `rig_attach`, el
  rebote se vuelve a simular solo. Con `bones=`, se simula desde las claves originales y no encima
  del rebote anterior.
- Si vuelves a crear el personaje con `rig(...)`, los rebotes se conservan y se simulan otra vez
  sobre el esqueleto nuevo.

## En el motor

- **Unity:** importa el .glb (con glTFast o UnityGLTF). El hueso del rebote es un hueso más del
  esqueleto y sus claves están dentro de cada clip, así que tu Animator no cambia.
- **Godot 4:** el .glb trae un `Skeleton3D` y un `AnimationPlayer` con los clips.
- **Unreal:** importa el .glb como Skeletal Mesh con sus animaciones.

Si en el juego quieres un rebote que reaccione a golpes o a la física en tiempo real, este
resultado no lo hace: usa el `SpringBone` de tu motor sobre el mismo hueso. Para móvil, el rebote
horneado cuesta lo mismo que cualquier otra animación.

## Ejemplo

En [examples/rebote/](../../examples/rebote/), `rebote.sculta` arma tres personajes de KayKit: un
mago con sombrero, uno con melena que gira desde arriba y un guardia con cresta en el casco, cada
uno con quieto, golpe y bailar.

```sh
cd examples/rebote
sculta eval --no-strict --scene rebote.sculta -o rebote.glb
```

## Límites

- El resorte no choca con nada: con `max_angle=` evitas que el pelo atraviese la cabeza.
- Una parte rebota entera como una pieza rígida. Para que se doble (una cola larga), usa una
  cadena de huesos con `bones=`.
- No sirve con `character(...)`, que arma el personaje con grupos y sin huesos. Usa
  `rig_character(...)`.
- Revisé las animaciones con un visor propio que aplica la piel del .glb. No lo abrí en Unity,
  Godot ni Unreal.
