# Personajes con esqueleto (estilo KayKit)

3D-claude carga personajes con esqueleto y piel, como los de **KayKit Character Animations**,
les suma animaciones de otros archivos, crea animaciones nuevas y arma personajes propios sobre el
mismo esqueleto. Todo se exporta a `.glb` (Unity, Godot) y a `.blend` (Blender), con una armadura
por personaje y un clip por animación.

A diferencia de `character(...)` (piezas rígidas en grupos, ver [personajes](personajes.md)),
aquí el personaje es un esqueleto de verdad: el `.glb` lleva huesos, piel y pesos, y en Blender
llega como armadura con acciones.

## Uso rápido

```text
rig("maniqui", "Mannequin_Medium.glb")                 # personaje con esqueleto y piel
rig_clips("maniqui", "Rig_Medium_General.glb")         # clips de otro archivo con el mismo esqueleto
rig_clips("maniqui", "Rig_Medium_MovementBasic.glb", only=["Walking_A", "Running_A"])
rig_clip("maniqui", presets="all")                     # 7 clips nuevos
rig_paint("maniqui", color=(0.8, 0.2, 0.15))           # otro color
```

```bash
sculta eval --no-strict --scene maniqui.sculta -o maniqui.glb
sculta eval --no-strict --scene maniqui.sculta -o maniqui.blend
```

## Instrucciones

| Instrucción | Qué hace |
|---|---|
| `rig("nombre", "archivo.glb", at=, turn=, size= o height=, clips=[...])` | Carga un personaje con esqueleto de un `.glb`. Sin archivo crea el esqueleto Rig_Medium de KayKit (23 huesos) vacío. `turn=` gira en grados sobre Z; `size=` escala (1 = tamaño original); `height=` fija la altura en unidades del modelo. |
| `rig_clips("nombre", "archivo.glb", only=[...])` | Suma las animaciones de otro `.glb` con el mismo esqueleto. `only=` elige algunas; sin él, todas. Los huesos que falten en el personaje (como `handslot.r`) se agregan. |
| `rig_clip("nombre", presets="all")` | Clips preparados: `dance`/`bailar`, `clap`/`aplaudir`, `bow`/`reverencia`, `nod`/`asentir`, `shake_head`/`negar`, `victory`/`victoria`, `point`/`senalar`. También `presets=["dance", "bow"]` o `preset="dance", clip="mi_baile"`. |
| `rig_clip("nombre", "clip", from="Walking_A", speed=, mirror=, reverse=, upper=)` | Un clip nuevo a partir de otro: más rápido o lento (`speed=1.5`), en espejo (`mirror=true`, cambia izquierda y derecha), al revés (`reverse=true`) o con la parte de arriba de otro clip (`upper="clap"`: camina con las piernas de `Walking_A` y aplaude con los brazos). |
| `rig_clip("nombre", "clip", bone="head", times=[...], rot=[...], move=[...], base=, interp=)` | Un clip hecho a mano, hueso por hueso. `rot=` son grados XYZ sobre los ejes del personaje (X a su izquierda, Y a su espalda, Z arriba), sumados a la pose base; `move=` desplaza en unidades del modelo. `base=` es la pose de partida: `"stand"` (de pie, brazos abajo; por defecto), `"rest"` (pose en T) o el nombre de un clip (`"Idle_A"`), que sigue corriendo debajo. Repite la instrucción con el mismo clip para sumar más huesos. `interp="linear"` quita la suavidad. |
| `rig_paint("nombre", mesh="all", color=, texture=, metallic=, roughness=)` | Cambia el material de una malla o de todas. Con textura, `color=` la tiñe; `texture=false` la quita. `hide=true` quita la malla. |
| `rig_shape("nombre", "head", 1.5)` | Agranda o achica la parte del cuerpo que mueve un hueso (cabeza, manos, pies...). |
| `rig_character("nombre", style=, hair=, weapon=, shield=, colores...)` | Arma un personaje nuevo con primitivas, con las mismas opciones de estilo, pelo, arma, escudo y colores que `character(...)`, y pega cada pieza a su hueso del esqueleto KayKit. Acepta todos los clips del pack. |
| `rig_attach("nombre", ["pieza", ...], bone="hand.r", frame="bone"\|"rig")` | Pega piezas propias a un hueso: un sombrero, una espada, una mochila. Con `frame="bone"` (por defecto) la pieza se dibuja en el espacio del hueso: el origen está en la articulación y Z va a lo largo del hueso. Con `frame="rig"` se dibuja donde va sobre el personaje en pose T, mirando a -Y. |
| `rig_info("nombre")` | Lista huesos, mallas, piezas pegadas y clips con su duración. |

Huesos de Rig_Medium: `root`, `hips`, `spine`, `chest`, `head`, `upperarm.l/r`, `lowerarm.l/r`,
`wrist.l/r`, `hand.l/r`, `handslot.l/r` (donde va el arma), `upperleg.l/r`, `lowerleg.l/r`,
`foot.l/r`, `toes.l/r`.

## Ejemplo: un personaje nuevo con los clips del pack

```text
rig_character("caballero", hair="casco", weapon="espada", shield=true, shirt=(0.55, 0.58, 0.62))
rig_clips("caballero", "Rig_Medium_General.glb")
rig_clips("caballero", "Rig_Medium_MovementBasic.glb")
rig_clip("caballero", presets=["victory", "bow"])
rig_clip("caballero", "caminar_saludando", from="Walking_A", upper="victory")

# Un sombrero dibujado sobre la cabeza del personaje en pose T, que sigue al hueso de la cabeza.
sombrero = cone(0.3, 0, 0.45) | color(0.6, 0.2, 0.2) | move(0, 0, 2.1)
rig_attach("caballero", ["sombrero"], bone="head", frame="rig")
```

## En el motor del juego

- **Unity:** importa el `.glb` con glTFast o UniGLTF, o el `.blend`. El personaje llega con
  `SkinnedMeshRenderer` y un clip por animación. Al ser un esqueleto con piel, también sirve el
  modo Humanoid si mapeas los huesos.
- **Godot:** el `.glb` llega con `Skeleton3D` y un `AnimationPlayer` con un clip por animación.
  Marca como bucle los clips de quieto, caminar y correr al importar.
- **Blender:** el `.blend` trae una armadura por personaje. Cada clip es una acción con su pista
  NLA silenciada y la acción activa es la de quieto (`Idle_A` si existe). Cambia la acción en el
  editor de acciones para ver otra o seguir editándola.

## Límites

- Lee `.glb`. Un `.fbx` con piel no se carga como esqueleto; ábrelo en Blender y expórtalo a
  `.glb`.
- Si el archivo trae la malla atada en una pose distinta de la de reposo, la conversión es
  aproximada. Los archivos de KayKit vienen en la misma pose y la conversión es exacta.
- La vista previa PNG de Sculta (`--render`) muestra los personajes quietos en pose T.

Ejemplos: [examples/kaykit_personajes/](../../examples/kaykit_personajes/).
