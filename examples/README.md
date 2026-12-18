# Galería de ejemplos

Todo lo que hace 3D-claude, en escenas listas para correr. Cada `.sculta` sale como `.glb` (Unity,
Godot, Unreal, la web) o como `.blend` con materiales y modificadores editables en Blender.
Compila primero con `cargo build --release -p sculta-cli` y usa `target/release/sculta`.

## Juegos: LODs, colisiones, horneados y objetos repartidos

[examples/juegos/](juegos/) · Guía: [juegos.md](../docs/how-to/juegos.md)

![Claro del bosque](../docs/images/juegos/claro_del_bosque.png)

| Escena | Qué muestra |
|---|---|
| `claro_del_bosque.sculta` | AO y UV de lightmap, normales horneadas, LODs, colisiones de Unity, piedritas repartidas. |
| `mazmorra.sculta` | Sala modular con AO entre muros y columnas, antorchas animadas, barriles con LODs. |
| `plataformas.sculta` | Nivel para Godot: plataforma móvil, monedas animadas, colisiones `-colonly`. |
| `props_unreal.sculta` | Cajón, piedra y farol para Unreal con normales horneadas y colisiones `UBX_`/`USP_`/`UCX_`. |

```sh
sculta eval --scene examples/juegos/mazmorra.sculta -o mazmorra.glb
```

![Mazmorra](../docs/images/juegos/mazmorra.png)

## Mallas de efectos y disolución

[examples/efectos/](efectos/) · Guía: [mallas-efectos.md](../docs/how-to/mallas-efectos.md)

![Las 8 mallas de efectos](../docs/images/efectos/mallas.gif)

| Escena | Qué muestra |
|---|---|
| `catalogo.sculta` | Las 8 formas (tajo, onda, rayo, cono, aura, escudo, tornado, portal), cada una animada. |
| `espadazo.sculta` | Ataque de espada: dos tajos, una onda en el suelo y un destello. |
| `hechizos.sculta` | Escudo, curación con aura y portal con su borde. |

```sh
sculta eval --scene examples/efectos/espadazo.sculta -o espadazo.glb
```

`unity/` tiene los shaders `3D-claude/Efecto` y `3D-claude/Disolucion` (URP), el componente
`Sculta3DClaudeDisolver` y un menú que les pone los shaders a los modelos; `godot/` tiene los dos
shaders para Godot 4.

![Disolución](../docs/images/efectos/disolucion.gif)

## Materiales y shaders procedurales

[examples/shaders/](shaders/) · 24 presets (madera, mármol, ladrillos, oro, lava, vidrio...) que se
hornean a texturas PBR en el `.glb` o llegan como nodos editables al `.blend`.

![Objetos con shaders horneados](../docs/images/shaders/props_glb.png)

```sh
sculta eval --scene examples/shaders/props.sculta -o props.glb
```

## Animación

[examples/animated/](animated/) · Molino, cofre que se abre, auto de juguete y santuario con
`animate()`: presets (girar, flotar, balancear, latir) o claves propias.

![Animaciones](../docs/images/animated/montage.gif)

```sh
sculta eval --scene examples/animated/treasure_chest.sculta -o cofre.glb
```

## Personajes con esqueleto

[examples/characters/](characters/) · Caballero, mago, aldeano y lobo con esqueleto, pesos y clips
(caminar, correr, atacar) armados con `character()`.

![Personajes](../docs/images/characters/personajes.png)

```sh
sculta eval --scene examples/characters/caballero.sculta -o caballero.glb
```

[examples/kaykit_personajes/](kaykit_personajes/) · El maniquí de KayKit (FBX) con sus clips, clips
nuevos hechos hueso por hueso y personajes propios sobre el mismo esqueleto.

![Maniquíes de KayKit](../docs/images/kaykit_personajes/maniquies.gif)

```sh
cd examples/kaykit_personajes
sculta eval --no-strict --scene maniqui.sculta -o maniqui.glb
```

## Modelos FBX y paletas de color

[examples/kaykit/](kaykit/) · Muebles de KayKit cargados desde FBX: variantes de color con otra
paleta, modelos nuevos armados con sus piezas y una sala animada.

![Variantes de color](../docs/images/fbx/variantes.png)

```sh
cd examples/kaykit
sculta eval --no-strict --scene variantes.sculta -o variantes.glb
```

Los modelos de KayKit vienen abiertos (no son sólidos cerrados), por eso se usa `--no-strict`.

## Modificadores al estilo de Blender

[examples/modifiers/](modifiers/) · Doblar, torcer, afilar, desplazar, booleanas y subdivisión. Al
exportar a `.blend` quedan como modificadores vivos.

![Modificadores](../docs/images/modifiers/montage.png)

```sh
sculta eval --scene examples/modifiers/twisted_vase.sculta -o jarron.blend
```

## Varias herramientas juntas

- [examples/goal-planner/](goal-planner/README.md): planificador por objetivos que combina Sculta
  con otros motores por MCP (en inglés).
- [examples/rigid-stack/](rigid-stack/README.md): receta de ensamble rígido con una bisagra (en
  inglés).

Las escenas `.blend` necesitan Blender instalado; las `.glb` no necesitan nada más.
