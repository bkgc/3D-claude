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

## Destrucción con físicas

[examples/fisicas/](fisicas/) · Guía: [fisicas.md](../docs/how-to/fisicas.md)

![Torre que explota](../docs/images/fisicas/torre.gif)

| Escena | Qué muestra |
|---|---|
| `torre_destruible.sculta` | Torre de ladrillo partida en 24 trozos que explotan desde el golpe y desaparecen al final (clip `romper`). |
| `cajas_caen.sculta` | Cajas, un barril y una caja frágil ya partida que caen sobre una mesa (clip `caer`). |

```sh
sculta eval --scene examples/fisicas/torre_destruible.sculta -o torre.glb
```

## Efectos en hojas de sprites

[examples/vfx/](vfx/) · Guía: [efectos-vfx.md](../docs/how-to/efectos-vfx.md)

![Efectos animados](../docs/images/vfx/efectos.gif)

| Archivo | Qué es |
|---|---|
| `hacer_efectos.sh` | Las ocho hojas de la guía y dos variantes de color con `sculta vfx`. |
| `unity/Sculta3DClaudeVfx.cs` | Menú de Unity que arma material y Particle System desde la hoja y su `.json`. |

```sh
sculta vfx magia --color "#3ddc84" -o fx/magia_verde
```

## Modelos 3D a sprites

[examples/sprites/](sprites/) · Guía: [sprites-3d.md](../docs/how-to/sprites-3d.md)

![Hoja del lobo corriendo](../docs/images/sprites/hoja_lobo.png)

| Archivo | Qué es |
|---|---|
| `hacer_sprites.sh` | Caballero, lobo y mago en 8 o 4 direcciones (suave, toon y pixel art), molino y cofre. |
| `unity/Sculta3DClaudeSprites.cs` | Menú de Unity que corta la hoja y crea un clip y un Animator por dirección. |

```sh
sculta sprites --clip run --shading toon --outline "#1b1726" --size 96 -o sprites/lobo examples/characters/lobo.sculta
```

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

## Telas y cuerdas

[examples/telas/](telas/) · Guía: [telas-y-cuerdas.md](../docs/how-to/telas-y-cuerdas.md)

![Capa sobre un personaje](../docs/images/telas/capa.gif)

| Escena | Qué muestra |
|---|---|
| `bandera.sculta` | Bandera en un mástil, estandarte en una viga y puente de cuerda, con viento en bucle. |
| `capa.sculta` | Capa sobre un personaje de KayKit, simulada en quieto, lanzar, recoger y correr. |

```sh
cd examples/telas
sculta eval --no-strict --scene capa.sculta -o capa.glb
```

## Rebote en personajes

[examples/rebote/](rebote/) · Guía: [rebote-en-personajes.md](../docs/how-to/rebote-en-personajes.md)

![Sombrero, pelo y cresta con rebote](../docs/images/rebote/rebote.gif)

| Escena | Qué muestra |
|---|---|
| `rebote.sculta` | Mago con sombrero, melena que gira desde arriba y guardia con cresta, en quieto, golpe y bailar. |

```sh
cd examples/rebote
sculta eval --no-strict --scene rebote.sculta -o rebote.glb
```

## Fluidos

[examples/fluidos/](fluidos/) · Guía: [fluidos.md](../docs/how-to/fluidos.md)

![Agua en un vaso, una ola contra una roca y miel para móvil](../docs/images/fluidos/fluidos.gif)

| Escena | Qué muestra |
|---|---|
| `fluidos.sculta` | Un chorro de agua que llena un vaso y una ola que choca con una roca (calidad PC), y una bola de miel que cae en un plato (calidad móvil). |

```sh
cd examples/fluidos
sculta eval --no-strict --scene fluidos.sculta -o fluidos.glb
```

## Cuerpos blandos

[examples/blandos/](blandos/) · Guía: [cuerpos-blandos.md](../docs/how-to/cuerpos-blandos.md)

![Una gelatina que cae en una mesa, un slime con un golpe y un flan para móvil](../docs/images/blandos/blandos.gif)

| Escena | Qué muestra |
|---|---|
| `blandos.sculta` | Una gelatina que cae girando sobre una mesa y rebota, un slime que tiembla en bucle y recibe un golpe (calidad PC), y un flan que tiembla (calidad móvil). |

```sh
cd examples/blandos
sculta eval --no-strict --scene blandos.sculta -o blandos.glb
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
