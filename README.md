> **3D-claude** — este repositorio es un fork de [Sculta](https://github.com/wrong-nebula/sculta) (copyright de sus autores, licencia GPL-3.0-or-later) que conserva todo su historial. Encima de Sculta, 3D-claude añade shaders procedurales para generar texturas al estilo de los nodos de Blender, animación por keyframes, modificadores de deformación y booleanos como los de Blender, y lectura de modelos FBX con variantes de color y textura, todo exportable a `.blend` para seguir trabajándolo. Ejemplos abajo, en [3D-claude: ejemplos](#3d-claude-ejemplos). Todo el repositorio, incluido lo que se agregue, se distribuye bajo la misma licencia GPL-3.0-or-later (ver [LICENSE](LICENSE)).
>
> *This repository is a fork of [Sculta](https://github.com/wrong-nebula/sculta) by its original authors, kept with its full history and distributed under GPL-3.0-or-later. 3D-claude adds procedural shaders, keyframe animation, Blender-style modifiers and FBX import with palette-texture variants on top, all exportable to `.blend`.*

## 3D-claude: ejemplos

Lo que 3D-claude agrega a Sculta, con ejemplos que puedes copiar y correr. Cada script se
exporta a `.glb` (Unity, Godot, la web) o a `.blend` para seguir trabajándolo en Blender.
La galería [examples/README.md](examples/README.md) reúne todas las escenas con su imagen y su
comando.

### Compilar

```bash
git clone https://github.com/bkgc/3D-claude.git
cd 3D-claude
cargo build --release -p sculta-cli
# el binario queda en target/release/sculta
```

La exportación a `.blend` usa tu Blender local: si no está en el `PATH`, indícalo con
`BLENDER_BIN=/ruta/a/blender`.

### Shaders procedurales

Texturas PBR tileables a partir de un grafo de nodos en JSON, como el editor de nodos de Blender.
Hay 24 presets (madera, roca, ladrillos, metal oxidado, vidrio, terciopelo, lava...).

![Presets de shaders](docs/images/shaders/presets.png)

```bash
sculta shader --list                                        # ver los presets
sculta shader rock --size 1024 --out tex/rock --preview rock.png
sculta shader --print marble > mi_marmol.json               # copiar un preset para editarlo
```

`--out tex/rock` escribe los mapas de color, normal, metal y rugosidad, y altura, más un mapa
metálico listo para Unity.

Para poner el material directamente en un modelo:

```text
caja   = box(1, 1, 1) | bevel(all, 0.03) | shader("wood", size=512)
barril = cyl(0.4, 1.1) | move(1.6, 0, 0) | shader("rusty_metal", size=512, tile=0.8)
roca   = sphere(0.5) | move(-1.6, 0, 0) | shader("rock", size=512)
```

```bash
sculta eval --scene props.sculta -o props.glb     # modelos con texturas
sculta eval --scene props.sculta -o props.blend   # materiales como nodos editables en Blender
```

![Modelos con shaders](docs/images/shaders/props_glb.png)

Guía: [docs/how-to/procedural-shaders.md](docs/how-to/procedural-shaders.md).
Ejemplos: [examples/shaders/](examples/shaders/).

### Animación

`animate(...)` agrega keyframes a una pieza o a un grupo. Se exportan como animación glTF y como
acciones de Blender con el rango de cuadros ya puesto.

```text
base = cyl(0.6, 0.2, segs=32) | shader("stone_tiles", size=256)
gema = icosphere(0.3, subdiv=1) | move(0, 0, 0.7) | pivot("center") | shader("lava", size=256)
animate("gema", preset="bob", amount=0.15, duration=2)
animate("gema", preset="spin", duration=4)
```

```bash
sculta eval --scene gema.sculta -o gema.glb
```

Presets: `spin`, `bob`, `swing` y `pulse`, o keyframes propios con `times=[...]`, `move=[...]`,
`rot=[...]` y `scale=[...]`.

![Modelos animados](docs/images/animated/montage.gif)

Guía: [docs/how-to/animation.md](docs/how-to/animation.md).
Ejemplos: [examples/animated/](examples/animated/) (molino, cofre, auto de juguete, santuario).

### Personajes animados para videojuegos

`character(...)` crea un personaje con esqueleto: un humanoide de 11 huesos o un cuadrúpedo de 7,
con arma, escudo, pelo o casco y colores. `animate(..., presets="all")` le pone las animaciones de
juego, cada una en su propio clip: quieto (`idle`), caminar (`walk`), correr (`run`), saltar
(`jump`), atacar (`attack`), recibir golpe (`hit`), morir (`die`) y saludar (`wave`).

```text
character("caballero", weapon="espada", shield=true, hair="casco", shirt=(0.55, 0.58, 0.62))
animate("caballero", presets="all")
character("lobo", kind="cuadrupedo", at=(2, 0, 0), fur=(0.45, 0.45, 0.5))
animate("lobo", presets=["caminar", "correr", "atacar", "morir"])
```

```bash
sculta eval --scene caballero.sculta -o caballero.glb   # Unity y Godot
sculta eval --scene caballero.sculta -o caballero.blend # Blender, una acción por animación
```

![Personajes de ejemplo](docs/images/characters/personajes.png)

![Caballero: caminar, correr, atacar, saltar, saludar y morir](docs/images/characters/caballero.gif)
![Lobo: caminar, correr, saltar, atacar y morir](docs/images/characters/lobo.gif)

Las animaciones son en el lugar (el personaje no avanza): el juego mueve al personaje y elige el
clip. Todas las animaciones tocan los mismos huesos, así que al pasar de `die` a `idle` el
personaje vuelve a pararse.

Guía: [docs/how-to/personajes.md](docs/how-to/personajes.md).
Ejemplos: [examples/characters/](examples/characters/) (caballero, mago, aldeano y lobo).

### Modificadores y booleanos al estilo de Blender

`deform(...)` dobla, tuerce, afila, estira, aplica cast, suaviza y desplaza con la altura de un
shader. `subsurf(...)` subdivide como el Subdivision Surface de Blender. `boolean(...)` une, resta
o intersecta. Al exportar a `.blend`, las piezas llegan con los modificadores vivos, para seguir
ajustándolos en Blender.

```text
jarron = cyl(0.5, 1.6, segs=6)
       | deform("twist", axis="z", angle=120, subdivs=12)
       | deform("taper", axis="z", factor=-0.35, subdivs=12)
       | deform("smooth", 0.3, repeat=2)
       | shader("ceramic", size=256)
placa  = box(3, 0.1, 1.6) | move(0, 1.5, 0.8) | deform("bend", axis="x", angle=50)
       | boolean("difference", cyl(0.12, 2, axis=y), at=[(-0.5, 1.5, 1.2), (0.5, 1.5, 1.2)])
roca   = icosphere(0.6, subdiv=5) | move(2, 0, 0.6) | deform("displace", "rock", strength=0.1)
```

```bash
sculta eval --scene jarron.sculta -o jarron.blend
```

En Blender, `jarron` llega con dos Simple Deform y un Smooth, `placa` con un Simple Deform y un
Boolean (los cortadores quedan en la colección `Sculta cutters`) y `roca` con un Displace.

![Modelos con modificadores](docs/images/modifiers/montage.png)

#### Subdivision Surface

`subsurf(niveles)` redondea con Catmull-Clark. `crease=` deja marcados los bordes con ese ángulo
o más, como Crease 1 en Blender, y `render_levels=` fija los niveles al renderizar. Las UV se
conservan, así que también sirve con texturas de paleta.

```text
cubo_suave = box(1, 1, 1, z0=0) | subsurf(2) | smooth(60)
lata       = cyl(0.5, 1, segs=8, z0=0) | subsurf(2, crease=60) | smooth(60)
taza       = cyl(0.45, 0.8, segs=12, z0=0) | shell(0.06) | subsurf(2, crease=60, render_levels=3)
almohada   = box(1.1, 0.8, 0.35, z0=0) | deform("cast", "sphere", 0.3) | subsurf(2)
```

En Blender cada pieza llega con su modificador Subdivision y los bordes marcados; la malla que
Blender evalúa coincide vértice a vértice con la de Sculta.

![Cubo, cubo subdividido, lata con bordes marcados, taza y almohada](docs/images/modifiers/subdivision.png)

Ejemplo: [examples/modifiers/subdivision.sculta](examples/modifiers/subdivision.sculta).

Guía: [docs/how-to/modifiers.md](docs/how-to/modifiers.md).
Ejemplos: [examples/modifiers/](examples/modifiers/).

### Modelos FBX y texturas de paleta

`load()` lee FBX binarios (Blender, Unity, Maya, packs de juegos) con sus materiales, UVs y
texturas. Para packs que pintan todo con una sola textura de paleta, como KayKit, `recolor` cambia
un color, `retexture` cambia la paleta completa y `atlas` pinta modelos nuevos con esa misma
paleta, para que combinen con los originales.

```bash
cd examples/kaykit
sculta eval --no-strict --scene variantes.sculta -o variantes.glb        # o .blend para seguir en Blender
sculta eval --no-strict --scene nuevos_modelos.sculta -o nuevos_modelos.glb
sculta eval --no-strict --scene sala_animada.sculta -o sala_animada.glb  # con animaciones
```

Los modelos de juego vienen abiertos (no son sólidos cerrados), por eso se usa `--no-strict`.

#### Variantes de un modelo FBX

Todas salen de [examples/kaykit/variantes.sculta](examples/kaykit/variantes.sculta).

| | Modelo | Cambio | Código |
|---|---|---|---|
| <img src="docs/images/fbx/galeria/silla.png" width="140"> | Silla original | Tal como viene del FBX, con su textura | `load("chair_A.fbx")` |
| <img src="docs/images/fbx/galeria/silla_roja.png" width="140"> | Silla roja | El cojín azul pasa a rojo; la madera no cambia | `load("chair_A.fbx") \| recolor(from="#62a0d0", to="#c8443c")` |
| <img src="docs/images/fbx/galeria/silla_verde.png" width="140"> | Silla verde | Dos cambios seguidos: cojín verde y madera clara | `load("chair_A.fbx") \| recolor(from="#62a0d0", to="#52aa48") \| recolor(from="#9b5a45", to="#daae7d")` |
| <img src="docs/images/fbx/galeria/banca.png" width="140"> | Banca | La silla estirada a lo ancho, con cojín amarillo | `load("chair_A.fbx") \| scale(2.2, 1, 1) \| recolor(from="#62a0d0", to="#f9aa4e")` |
| <img src="docs/images/fbx/galeria/sofa.png" width="140"> | Sofá lavanda | Cambia la paleta completa por otra con el mismo acomodo | `load("couch.fbx") \| retexture("paleta_lavanda.png") \| scale(0.7)` |
| <img src="docs/images/fbx/galeria/mesa.png" width="140"> | Mesa de madera | Un material procedural de 3D-claude en lugar de la paleta | `load("table_medium.fbx") \| scale(0.5, 0.5, 0.7) \| shader("wood", size=256)` |

#### Modelos nuevos con la misma estética

Hechos con formas simples y bordes suaves, y pintados con `atlas` usando la paleta de KayKit.
Código completo en [examples/kaykit/nuevos_modelos.sculta](examples/kaykit/nuevos_modelos.sculta).

| | Modelo | Cómo está hecho |
|---|---|---|
| <img src="docs/images/fbx/galeria/taburete.png" width="140"> | Taburete | Asiento cilíndrico azul con bisel y cuatro patas de madera, unidos con `add` |
| <img src="docs/images/fbx/galeria/mesa_redonda.png" width="140"> | Mesa redonda | Cubierta de madera clara sobre un pie central y una base redonda |
| <img src="docs/images/fbx/galeria/librero.png" width="140"> | Librero | Lados y repisas de madera, con libros azules, amarillos y verdes de la paleta |
| <img src="docs/images/fbx/galeria/cactus.png" width="140"> | Cactus | Maceta cónica naranja con un tallo y un brazo verdes |

```text
paleta   = "furniturebits_texture.png"
_asiento = cyl(0.34, 0.12, segs=24, z0=0.66) | bevel(all, 0.035, segs=3) | atlas(paleta, color="#62a0d0")
_patas   = union([box(0.09, 0.09, 0.7, z0=0) | bevel(vertical, 0.025, segs=2) | move(0.18 * x, 0.18 * y, 0)
                  for (x, y) in [(1, 1), (-1, 1), (1, -1), (-1, -1)]]) | atlas(paleta, color="#9b5a45")
taburete = _asiento | add(_patas)
```

Los nombres que empiezan con `_` son piezas auxiliares y no se exportan solas. Al unir piezas con
`add`, cada una conserva su textura.

![Modelos nuevos junto a una silla original de KayKit](docs/images/fbx/nuevos_modelos.png)

#### Variantes animadas

Muebles del pack con colores nuevos, materiales procedurales, subdivisión y una animación propia
cada uno, todo en [examples/kaykit/sala_animada.sculta](examples/kaykit/sala_animada.sculta).
Cada clip llega al `.glb` como animación y al `.blend` como acción.

![Sala animada con muebles de KayKit](docs/images/fbx/sala_animada.gif)

| | Mueble | Cambio | Animación (clip) |
|---|---|---|---|
| <img src="docs/images/fbx/animadas/mecedora.png" width="120"> | Mecedora (`chair_C`) | Cojín morado con `recolor` | Se mece apoyada en el suelo (`mecer`) |
| <img src="docs/images/fbx/animadas/lampara.png" width="120"> | Lámpara de mesa | Base dorada y pantalla amarilla | Late como si se encendiera (`brillar`) |
| <img src="docs/images/fbx/animadas/cactus.png" width="120"> | Cactus | Maceta azul y `subsurf(1, crease=40)` | Baila de lado a lado (`bailar`) |
| <img src="docs/images/fbx/animadas/libro.png" width="120"> | Libro | Tapas rojas, sobre una mesa de mármol | Flota y gira, como un objeto mágico (`flotar`) |
| <img src="docs/images/fbx/animadas/cofre.png" width="120"> | Cofre mímico | Madera procedural con `shader("wood")` | Salta y se aplasta al caer (`saltar`) |
| <img src="docs/images/fbx/animadas/almohada.png" width="120"> | Almohada | Terciopelo con `shader("velvet")` y `subsurf(2)` | Rebota (`rebotar`) |
| <img src="docs/images/fbx/animadas/cuadro.png" width="120"> | Cuadro | Marco de oro con `shader("gold")` | Se tambalea (`tambalear`) |
| <img src="docs/images/fbx/animadas/lampara_pie.png" width="120"> | Lámpara de pie | Pantalla verde | Se balancea con la brisa (`brisa`) |

```text
cofre = load("cabinet_small.fbx") | shader("wood", size=256) | pivot("base")
animate("cofre", clip="saltar", times=[0, 0.2, 0.5, 0.8, 1], interp="ease",
        move=[(0, 0, 0), (0, 0, 0), (0, 0, 0.45), (0, 0, 0), (0, 0, 0)],
        scale=[(1, 1, 1), (1.12, 1.12, 0.82), (0.94, 0.94, 1.1), (1.1, 1.1, 0.86), (1, 1, 1)])
```

Guía: [docs/how-to/fbx-y-paletas.md](docs/how-to/fbx-y-paletas.md).
Ejemplos: [examples/kaykit/](examples/kaykit/) (modelos de KayKit Furniture Bits, CC0, Kay Lousberg).

### Personajes con esqueleto (KayKit Character Animations)

3D-claude carga personajes con esqueleto y piel, como el maniquí de **KayKit Character
Animations 1.1**, les suma las animaciones del pack, crea animaciones nuevas y arma personajes
propios sobre el mismo esqueleto. Al `.glb` llegan con piel y un clip por animación; al `.blend`,
como armadura con una acción por clip.

```text
rig("maniqui", "assets/Mannequin_Medium.glb")
rig_clips("maniqui", "assets/Rig_Medium_General.glb")        # quieto, golpe, morir, lanzar...
rig_clips("maniqui", "assets/Rig_Medium_MovementBasic.glb")  # caminar, correr, saltar
rig_clip("maniqui", presets="all")                           # bailar, aplaudir, reverencia...
rig_clip("maniqui", "caminar_aplaudiendo", from="Walking_A", upper="clap")
rig_paint("maniqui", color=(0.8, 0.18, 0.15))                # otro color
rig_shape("maniqui", "head", 1.5)                            # cabeza más grande
```

![Variantes del maniquí: bailar, victoria, negar, aplaudir, caminar y reverencia](docs/images/kaykit_personajes/maniquies.gif)

| Instrucción | Para qué |
|---|---|
| `rig("nombre", "archivo.glb")` | Carga un personaje con esqueleto (sin archivo, el esqueleto Rig_Medium vacío) |
| `rig_clips("nombre", "clips.glb", only=[...])` | Suma animaciones de otro archivo con el mismo esqueleto |
| `rig_clip("nombre", presets="all")` | Siete clips nuevos: bailar, aplaudir, reverencia, asentir, negar, victoria y señalar |
| `rig_clip("nombre", "nuevo", from="Running_A", speed=1.5)` | Un clip a partir de otro: más rápido, en espejo (`mirror=true`), al revés (`reverse=true`) o con los brazos de otro clip (`upper="clap"`) |
| `rig_clip("nombre", "nuevo", bone="head", times=[...], rot=[...])` | Un clip hecho a mano, hueso por hueso |
| `rig_paint`, `rig_shape` | Otros colores y materiales, partes del cuerpo más grandes o más chicas |
| `rig_character("nombre", hair=, weapon=, shield=, colores...)` | Un personaje nuevo hecho con primitivas sobre el mismo esqueleto |
| `rig_attach("nombre", ["pieza"], bone="hand.r")` | Pega una pieza propia a un hueso (sombrero, arma, mochila) |

Los personajes nuevos usan los clips del pack sin cambios:

```text
rig_character("caballero", hair="casco", weapon="espada", shield=true, shirt=(0.55, 0.58, 0.62))
rig_character("mago", at=(2, 0, 0), style="redondo", hair="mago", weapon="baston")
rig_clips("caballero", "assets/Rig_Medium_MovementBasic.glb")
rig_clip("caballero", presets=["victory"])
rig_clip("caballero", "caminar_saludando", from="Walking_A", upper="victory")
rig_clip("mago", "conjurar", bone="upperarm.r", times=[0, 0.4, 0.8, 1.2],
         rot=[(0, 0, 0), (-130, 0, 0), (-130, 0, 0), (0, 0, 0)])
```

![Caballero, mago, pícaro y aldeana con clips del pack y clips nuevos](docs/images/kaykit_personajes/personajes_nuevos.gif)

Guía: [docs/how-to/personajes-con-esqueleto.md](docs/how-to/personajes-con-esqueleto.md).
Ejemplos: [examples/kaykit_personajes/](examples/kaykit_personajes/) (KayKit Character
Animations 1.1, CC0, Kay Lousberg).

### Herramientas para videojuegos

Lo que se hace en Blender antes de exportar a un motor, en una línea cada cosa: UV de lightmap,
AO y normales horneados, LODs, colisiones con los nombres de Unity, Godot o Unreal, y objetos
repartidos sobre una superficie.

```text
roca = roca | unwrap() | bake_normal(_roca_alta, size=512)     # detalle de la malla densa
suelo = suelo | lightmap_uv() | bake_ao(with=["roca", "caja"]) # UV 2 y oclusión ambiental
collider("roca", "convex", max_verts=32)                         # roca_collider_convex
lods("roca", [0.5, 0.2])                                         # roca_LOD0, _LOD1, _LOD2
scatter(_piedrita, on="suelo", faces="top", count=60, min_dist=0.5)
```

![Claro del bosque con roca horneada, caja y piedritas repartidas](docs/images/juegos/claro_del_bosque.png)

![LODs de la roca y su colisión convexa](docs/images/juegos/lods_y_colisiones.png)

| Instrucción | Para qué |
|---|---|
| `lightmap_uv()` | Segundo juego de UV sin solapes (`uv2` en Unity) |
| `bake_ao(with=[...])` | Oclusión ambiental horneada en el material |
| `bake_normal(_alta)` | Mapa de normales de una malla densa sobre una de pocos polígonos |
| `lods("parte", [0.5, 0.25])` | Niveles de detalle con los nombres que usan Unity y Unreal |
| `collider("parte", "box"\|"sphere"\|"convex"\|"mesh", naming=)` | Colisiones con los nombres de Unity, Godot o Unreal |
| `scatter(malla, on="parte", count=, seed=)` | Copias repartidas sobre una superficie, como instancias |

En Unity, el script [examples/juegos/unity/Sculta3DClaudeSetup.cs](examples/juegos/unity/Sculta3DClaudeSetup.cs)
arma los `LODGroup` y las colisiones del `.glb` con un clic.

Guía: [docs/how-to/juegos.md](docs/how-to/juegos.md).
Ejemplos: [examples/juegos/](examples/juegos/) (claro del bosque para Unity, mazmorra, nivel de
plataformas para Godot y props para Unreal).

### Destrucción con físicas

`fracture()` parte una pieza en trozos y `simulate()` calcula cómo caen, rebotan y chocan, y lo
guarda como un clip de animación del `.glb`. El juego solo reproduce el clip, sin calcular
físicas, así que sirve igual en móvil y en PC.

```text
fracture("torre", pieces=24, seed=7, impact=(0.7, 0, 1.6), inside=(0.82, 0.74, 0.62))
simulate("torre", mode="explode", center=(1.1, 0, 1.5), force=6, clip="romper", shrink=0.5)
simulate(["caja_1", "barril"], mode="drop", colliders=["mesa"], clip="caer")
```

![Torre que explota en trozos](docs/images/fisicas/torre.gif)

![Cajas que caen sobre una mesa](docs/images/fisicas/cajas.gif)

Guía: [docs/how-to/fisicas.md](docs/how-to/fisicas.md).
Ejemplos: [examples/fisicas/](examples/fisicas/) (torre destruible y cajas que caen).

### Efectos en hojas de sprites

`sculta vfx` dibuja explosiones, humo, fuego, impactos, magia, polvo, cortes y rayos como hojas
de sprites con transparencia, listas para las partículas de Unity, Godot o Unreal. Cada hoja
trae un `.json` con columnas, filas, fps, bucle y modo de mezcla.

```bash
sculta vfx explosion --frames 16 --size 128 -o fx/explosion
sculta vfx fuego --color "#3fa9ff" -o fx/fuego_azul        # fuego mágico azul
sculta vfx --list
```

![Explosión, fuego, magia, rayo, humo, impacto, polvo y corte](docs/images/vfx/efectos.gif)

En Unity, el script [examples/vfx/unity/Sculta3DClaudeVfx.cs](examples/vfx/unity/Sculta3DClaudeVfx.cs)
crea el material y el sistema de partículas desde la hoja con un clic.

Guía: [docs/how-to/efectos-vfx.md](docs/how-to/efectos-vfx.md).

### Modelos 3D a sprites

`sculta sprites` dibuja un personaje u objeto 3D con su animación desde 1 a 16 direcciones, en
una sola hoja para juegos 2D o isométricos. La cámara es la misma en todos los cuadros, así que el
sprite no cambia de tamaño y los pies caen en el mismo píxel. Sirve con escenas `.sculta` y con
cualquier `.glb` con esqueleto.

```bash
sculta sprites --clip walk --dirs 8 --frames 8 --size 128 -o sprites/caballero examples/characters/caballero.sculta
sculta sprites --pixel --size 48 --colors 16 --outline "#1b1726" -o sprites/mago examples/characters/mago.sculta
sculta sprites --list-clips personaje.glb
```

![Caballero caminando en 8 direcciones](docs/images/sprites/caballero_8_direcciones.gif)

![El mismo cuadro en estilo suave, toon y pixel art](docs/images/sprites/estilos.png)

El `.json` de cada hoja trae columnas, filas, fps, el nombre de cada dirección y el pivote. En
Unity, [examples/sprites/unity/Sculta3DClaudeSprites.cs](examples/sprites/unity/Sculta3DClaudeSprites.cs)
corta la hoja y crea un clip por dirección con su Animator.

Guía: [docs/how-to/sprites-3d.md](docs/how-to/sprites-3d.md).

### Mallas de efectos y disolución

Tajos de espada, ondas, rayos, auras, escudos, tornados y portales como mallas delgadas con UV para
mover texturas, bordes que se desvanecen y un material que brilla. Con shaders de efectos y de
disolución para Unity (URP) y Godot 4.

```text
tajo = effect("slash", radius=1.3, arc=200, color="#bfe9ff", strength=3, at=(0, 0, 1.1))
onda = efecto("onda", radius=1.4, at=(0, -0.9, 0.02))
animate("onda", times=[0.1, 0.45], scale=[(0.1, 0.1, 1), (1.3, 1.3, 1)], clip="ataque")
```

![Las 8 mallas de efectos](docs/images/efectos/mallas.gif)

![Personaje que se disuelve](docs/images/efectos/disolucion.gif)

Guía: [docs/how-to/mallas-efectos.md](docs/how-to/mallas-efectos.md).
Ejemplos: [examples/efectos/](examples/efectos/) (catálogo, espadazo y hechizos).

### Telas y cuerdas: banderas, capas y puentes

Banderas, estandartes, capas y cuerdas que se mueven con el viento y con el personaje. La tela se
simula una vez y queda guardada en huesos, así que el motor solo reproduce una animación, también
en móvil. Una capa se simula en cada clip del personaje y choca con su cuerpo.

```text
cloth("bandera", "bandera", at=(0.05, 0, 3.95), stripes=[(0.85, 0.1, 0.12), (0.95, 0.8, 0.1), (0.1, 0.5, 0.22)])
cloth("capa", "capa", on="heroe", color=(0.6, 0.08, 0.12))
```

![Bandera, estandarte y cuerda](docs/images/telas/bandera.gif)

![Capa sobre un personaje](docs/images/telas/capa.gif)

Guía: [docs/how-to/telas-y-cuerdas.md](docs/how-to/telas-y-cuerdas.md).
Ejemplos: [examples/telas/](examples/telas/) (bandera, estandarte, puente de cuerda y capa).

### Rebote en personajes: sombreros, pelo y colas

Sombreros, melenas, crestas, orejas y colas que se quedan atrás cuando el personaje se mueve, se
pasan y vuelven a su sitio. El resorte se simula una vez por clip y queda guardado en claves de
rotación, así que el motor solo reproduce una animación, también en móvil.

```text
rebote("mago", "sombrero", parts=["hat", "hat_brim"], stiffness=0.35, damping=0.2)
rebote("dragon", "cola", bones=["tail1", "tail2", "tail3"])
```

![Sombrero, pelo y cresta con rebote](docs/images/rebote/rebote.gif)

Guía: [docs/how-to/rebote-en-personajes.md](docs/how-to/rebote-en-personajes.md).
Ejemplo: [examples/rebote/](examples/rebote/) (mago con sombrero, melena y guardia con cresta).

### Fluidos: agua, miel, lava y baba

Líquidos que caen, chocan con las piezas de la escena y se esparcen. La simulación se hace una vez
y se guarda como un clip: en PC sale una superficie lisa por frame y en móvil una gotita por
hueso, mucho más ligera.

```text
fluido("agua", "chorro", at=(0, 0, 1.3), velocity=(0, 0, -1.2), emit=1.0, collide=["vaso"])
fluido("miel", "bola", liquid="miel", quality="movil", at=(2, 0, 1), radius=0.2)
```

![Agua en un vaso, una ola contra una roca y miel para móvil](docs/images/fluidos/fluidos.gif)

Guía: [docs/how-to/fluidos.md](docs/how-to/fluidos.md).
Ejemplo: [examples/fluidos/](examples/fluidos/) (agua en un vaso, ola contra una roca y miel para móvil).

### Cuerpos blandos: gelatina, slime y goma

Cualquier pieza se puede volver blanda: se rellena de partículas, se simula cómo cae, se aplasta,
rebota o tiembla, y se guarda como un personaje con huesos y un clip por movimiento. Sirve en PC y
en móvil, porque el motor solo reproduce la animación.

```text
gelatina = box(0.36, 0.36, 0.36, at=(0, 0, 0.68)) | color(0.9, 0.15, 0.25)
blando("gelatina", ["caer", "golpe", "temblar"], stiffness=0.35, height=0.7)
```

![Una gelatina que cae en una mesa, un slime con un golpe y un flan para móvil](docs/images/blandos/blandos.gif)

Guía: [docs/how-to/cuerpos-blandos.md](docs/how-to/cuerpos-blandos.md).
Ejemplo: [examples/blandos/](examples/blandos/) (gelatina que cae en una mesa, slime y flan para móvil).

Todos los ejemplos, con imágenes y comandos: [examples/README.md](examples/README.md).

### Desde Claude

Con el servidor MCP de Sculta conectado, Claude puede modelar, texturizar y exportar con solo
pedírselo, por ejemplo: "haz un cofre de madera con bisagras de metal oxidado que se abra, y
expórtalo a .blend". La herramienta `shader` lista, previsualiza y hornea materiales. Cómo
conectarlo: [docs/how-to/connect-ai-agents.md](docs/how-to/connect-ai-agents.md).

---

# Sculta

**A ~1.7 MB native / ~0.8 MB WASM pure-Rust headless 3D polyhedral modeling engine built for AI agents — CLI, WASM, and MCP server.**

<p align="center">
  <img src="assets/readme_hero.png" alt="Sculta — Pure-Rust Rewrite of Headless Blender for AI Agents" width="100%" />
</p>

Sculta replaces headless Blender's 3D mesh modeling, boolean, and studio-preview workflow for AI agents with a single pure-Rust binary—trading the 953 MB desktop stack and brittle `bpy` scripting for a compact declarative pipe language (`Sculta-Pipe`), semantic edge/face selectors, strict-by-default manifold CSG booleans, transactional snapshots, and a built-in zero-GPU studio renderer.

| Metric | Stock Headless Blender 5.3 (`bpy`) | **Sculta** | Improvement |
|---|---:|---:|---:|
| **Cold-Start Eval + GLB Export** | 1,306.8 ms | **15.3 ms** 8-model suite (`3.9 ms` batch flange) | **~77×–89× faster** |
| **Completion Tokens (12-model avg)** | 294,661 total | **84,551 total** | **3.49× fewer** (up to **15.5×**) |
| **Pass Rate (12 models / 9 labs)** | 79.1% (`bpy`) | **95.5% – 100%** | **+16.4 pp** |
| **Binary / Install Footprint** | 953 MB | **~1.7–1.8 MB** native (**~0.8–0.99 MB** WASM) | **~530× smaller** |
| **Peak Memory RSS** | 223 MB | **~6–14 MB** (`6.1 MB` macOS / `13.5 MB` Linux) | **~16×–36× less RAM** |
| **MCP Tool Schema Budget** | — | **900 `o200k` tokens** (4 tools, Native = WASM) | Fused 1-turn `eval+out[]` |

---

## Features

- **Declarative `Sculta-Pipe` Language:** Chain primitives and ops cleanly (`box | bevel | shell | cut`) with semantic selectors (`vertical`, `top_rim`, `bottom_rim`, `outer_rim`, `top`, `sides`)—zero fragile integer vertex indices.
- **Fast, Watertight Pure-Rust Kernel:** Double-precision polyhedral mesh kernel (watertight manifold polygons/triangles), BVH-localized booleans with automatic batch chunking & fallback for multi-hole patterns, Link-Condition coplanar mesh simplification, ring-preserving bevels, shell/solidify, crease-aware Catmull-Clark subsurf, `pipe`, `loft` (`segs` 8..128), helical `thread`, `sweep`, `text3d`, and `pattern_linear`/`pattern_radial`.
- **Spatial Constraints, Feature Queries & Deterministic Craftsmanship Lint:** Relational placement (`| on(base)`, `| align(axis, min|center|max, val)`), BVH-accelerated 3D `clearance(a, b)`, 2D `section(part, z)` loop/area queries, deterministic `features(part)` geometric fact extraction (planes, bores/bosses, symmetry, `min`/`p01`/`med` wall thickness — cached lazily per part and available via `sculta inspect <mesh>` or MCP `inspect(part=...)`), Euler genus (`g`) diagnostics, and `sculta lint` / `--critique` / MCP `inspect({ lint: true })` (zero-ML-weight craftsmanship checks + pairwise assembly contact graph: `INTERSECTING`, `CONTACT`, `NEAR_GAP`, `DISJOINT`; emits 0 extra tokens on clean builds).
- **Zero-GPU Rendering & Blueprints:** Built-in 4-view (`quad`) or single-view (`front|back|right|left|top|iso`) studio PNG renderer with branchless SSAO-lite + depth silhouettes + L1-streaming pure-Rust Deflate compression (`~20–75 KB` PNG in ~2.8 ms), plus dimensioned 1200×900 vector SVG technical blueprints (`sculta draw`).
- **Geometry Import, Decimation & Export:** Pure-Rust `.glb` (glTF 2.0 Y-up geometry, node transforms, and PBR factors — see [what survives a `.glb` round trip](docs/reference/language-and-formats.md#what-survives-a-glb-import--export-round-trip)), `.obj`, and `.stl` importers (`load("item.glb")`), topology-preserving QEM mesh decimation (`| decimate(0.5)`), native `.glb` (PBR factors + generated LSCM UVs via `unwrap()`), analytic B-Rep ISO 10303-21 `.step` AP214 (lifts `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SPHERICAL_SURFACE`, and `TOROIDAL_SURFACE` with exact `LINE`/`CIRCLE`/`ELLIPSE`/C¹ `B_SPLINE_CURVE` edges, verified against OpenCASCADE 8.0, with automatic watertight planar-facet fallback for deformed/imported meshes), `.3mf`, `.stl`, `.obj`, `.svg`, `.png`, and export-only `.blend` (via optional local Blender bridge; see the [format matrix](docs/reference/language-and-formats.md#export-and-import-formats)). Declare your model unit with `units("mm")` (or `sculta eval --unit mm`; default metres) and `.3mf`/`.step` carry it, `.glb` is scaled to metres.
- **Optional Headless Server (`sculta-server`):** Separate opt-in HTTP/1.1 worker crate (`cargo build --release -p sculta-server`, compact static binary, `< 5 MB` scratch `Dockerfile`) with zero impact on the core `sculta` CLI, `sculta-mcp`, or `sculta` npm/WASM bundle.

---

## Quickstart

### Option 1 — Zero-Install via npm (Cross-Platform WASM)

```bash
npx -y sculta-3d eval --strict --out flange.glb --render flange.png --draw flange.svg <<'EOF'
flange = box(4, 2, 0.4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | cut(cyl(0.5, 1))
  | cut(cyl(0.25, 1), at=[(-1.4,-0.5,0), (-1.4,0.5,0), (1.4,-0.5,0), (1.4,0.5,0)])
section(flange, 0.0)
EOF
```

### Option 2 — Build Native Rust Binary (~1.7–1.8 MB)

```bash
git clone https://github.com/wrong-nebula/sculta.git
cd sculta
cargo build --release
./target/release/sculta eval --strict --out flange.glb --render flange.png --draw flange.svg <<'EOF'
flange = box(4, 2, 0.4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | cut(cyl(0.5, 1))
  | cut(cyl(0.25, 1), at=[(-1.4,-0.5,0), (-1.4,0.5,0), (1.4,-0.5,0), (1.4,0.5,0)])
section(flange, 0.0)
EOF
```

<p align="center">
  <img src="assets/readme_quad_views.png" alt="Built-In Pure-Rust 4-View Studio Renders" width="100%" />
</p>

---

## For AI Agents

Sculta is designed for drop-in agent use via **MCP**, **CLI**, **Agent Skills**, or **GBNF constrained decoding**:

- **Let your coding agent set Sculta up:** paste into Claude Code, Codex, Cursor, or Antigravity:
  ```text
  Run `curl -fsSL https://raw.githubusercontent.com/wrong-nebula/sculta/main/docs/agent-setup.md`, read all of it, and set up Sculta for me.
  ```
- **Agent setup runbook:** [`docs/agent-setup.md`](docs/agent-setup.md)
- **LLM Agent Skill:** [`SKILL.md`](SKILL.md)
- **Machine-readable index:** [`llms.txt`](llms.txt)
- **Full agent integration guide:** [`AGENTS.md`](AGENTS.md)
- **Export an assembly:** [Keep two named parts in one GLB with the CLI or MCP](AGENTS.md#export-two-named-parts-in-one-glb).
- **Constrained-decoding grammar:** [`grammar/sculta_pipe.gbnf`](grammar/sculta_pipe.gbnf) (`sculta spec --gbnf`)

### Cross-engine goal planner

Use a single Sculta producer for a CAD export, or pass its mesh directly to a renderer. Conditioning and animation are available when a goal calls for them. The goal planner works backward from the requested outputs, selects producers and reuses shared prerequisites. Rigid assembly is one available recipe. [Goal planner guide](https://github.com/wrong-nebula/sculta/blob/main/examples/goal-planner/README.md)

Available engines include Sculta for geometry and CAD export, [Hullyeah](https://github.com/wrong-nebula/hullyeah) for mesh conditioning and collision hulls, [BoneDry](https://github.com/wrong-nebula/bonedry) for rigging and animation, [Jolteon](https://github.com/wrong-nebula/jolteon) for lighting and rendering, and [RootCause](https://github.com/wrong-nebula/sculta/blob/main/examples/goal-planner/README.md#rootcause-environments) for optional world generation.

### MCP Server Setup (`sculta-mcp` / `npx -p sculta-3d sculta-mcp`)

Add Sculta's MCP server (4 tools: `eval`, `inspect`, `tx`, `export` — **900 `o200k` tokens** total, with fused `eval(out=[])`, batched `export(paths=[])`, named `view`, `inspect(part/lint)`, delta-first `observe()`, staleness `sync:`, and opt-in `--log` JSONL session journaling across native & WASM) to any MCP client:

```json
{
  "mcpServers": {
    "sculta": {
      "command": "npx",
      "args": ["-y", "-p", "sculta-3d", "sculta-mcp"]
    }
  }
}
```

Or invoke directly from any shell-capable agent:
```bash
sculta spec                                                # ~485-token language reference
sculta eval --strict --critique --out out.glb script.sculta # transactional eval + 0-tok clean critique
sculta inspect part.stl                                    # invariants + compiled CAD facts (planes, bores, wall thickness)
sculta lint --json script.sculta                            # Layer A geometric lint + contact graph
sculta render --out preview.png script.sculta               # 4-view studio PNG (~2.8 ms, zero GPU)
sculta draw --out blueprint.svg script.sculta               # dimensioned vector engineering blueprint
```

When a Boolean result depends on shifting the tool, strict evaluation rolls back
with `SCULTA_BOOLEAN_APPROXIMATE`. The CLI defaults to strict mode, exits with
code 3 and writes no output for that operation.

Use `--no-strict` or a session with `strict: false` to inspect the result. The
warning reports the largest measured movement of a tool vertex in model units.
Output error can be larger. Check `boolean_approximate` in eval or lint JSON,
or `asset.extras.boolean_approximate` in a GLB. The flag covers the entire
scene, including exports of unaffected parts. To resume strict evaluation and
export, undo the shifted operation, restore a clean checkpoint or reset the scene.

HTTP binary responses and the JavaScript one-shot helpers `exportMesh`,
`renderPng` and `drawSvg` reject known approximations even in permissive mode.
Request HTTP `format=json` to read the warning. In JavaScript, review the
observation from `session.eval(code, { strict: false })` before calling
`session.exportBytes(...)` or `session.exportSceneBytes(...)`.

---

## npm Package (`sculta-3d`)

[![npm version](https://img.shields.io/npm/v/sculta-3d?color=7ae08c&label=npm%20sculta-3d)](https://www.npmjs.com/package/sculta-3d)

Install or run Sculta's zero-dependency WebAssembly engine directly from npm ([**npmjs.com/package/sculta-3d**](https://www.npmjs.com/package/sculta-3d)) on macOS, Linux, Windows, or in JavaScript/TypeScript:

```bash
npm install sculta-3d          # JS/TS ESM + WASM library + CLI + MCP server
npx -y sculta-3d eval --strict --out part.glb script.sculta
npx -y -p sculta-3d sculta-mcp  # stdio MCP server
```

```js
import { evalPipe, exportMesh, renderPng } from "sculta-3d";

const obs = await evalPipe(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, { strict: true });
const glb = await exportMesh(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, "glb");
const png = await renderPng(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, 512);
```

To place a preview over another image, use
`session.exportViewPngBytes({ view: "top", transparent: true, labels: false })`.
`transparent` writes an RGBA PNG. Setting `labels` to `false` centres the model
and removes view names and quad dividers. Both options work independently
on a single part or the full scene (`scene: true`).

---

## Where Sculta Runs (Edge, Cloud, Agent VMs & Air-Gapped Sandboxes)

Because `wasm/sculta.wasm` is a **~0.8 MB zero-import WebAssembly module** (zero WASI, zero top-level `node:*` imports) and the static Linux builds are **~1.3 MB LTO `musl` binaries** (no GPU, ~6–14 MB RAM), Sculta runs almost anywhere:

| Environment | Providers / Runtimes | How to Run |
|---|---|---|
| **Edge & Browsers** | Cloudflare Workers, Vercel Edge, Netlify Edge, Deno Deploy, Supabase Edge Functions, Fastly Compute, Chrome/Safari/Firefox | Zero-boilerplate on Cloudflare Workers (`workerd` auto-imports `sculta.wasm`); `sculta-3d/edge` + `sculta-3d/sculta.wasm` (or `fetch()`) everywhere else |
| **Serverless & Containers** | AWS Lambda (`x86_64` & Graviton `aarch64`), ECS/Fargate, App Runner, Cloudflare Containers, Google Cloud Run, Fly.io, Azure, Railway, Render | `npm install sculta-3d` on Node runtimes, static `musl` binary, or the `< 5 MB` `FROM scratch` [`Dockerfile`](Dockerfile) (`sculta-server`) |
| **Agent VMs & Notebooks** | `boat.dev`, Modal, E2B, Daytona, Google Colab, Kaggle, Codespaces, Gitpod | `npx -y sculta-3d`, `cargo build --release`, or static Linux binary |
| **No-Network Sandboxes** | ChatGPT VM (Code Interpreter / Custom GPTs), air-gapped AWS Lambda & containers | Upload `sculta-sandbox-linux-x86_64.zip` from GitHub Releases (static `sculta` + zero-dep [`sandbox/sculta.py`](sandbox/sculta.py) + `SKILL.md`) |

### Cloudflare Workers / Edge / Browsers

`sculta` has zero top-level `node:*` imports. On Cloudflare Workers, the `workerd` export condition automatically selects [`lib/workerd.mjs`](lib/workerd.mjs) (which statically imports `../wasm/sculta.wasm` for Wrangler's built-in `CompiledWasm` rule and auto-recovers the cached WASM instance if an isolate ever traps):

```js
// Cloudflare Worker (zero boilerplate, no nodejs_compat required)
import { exportMesh } from "sculta-3d";

export default {
  async fetch(req) {
    const glb = await exportMesh(await req.text(), "glb", { strict: true });
    return new Response(glb, { headers: { "content-type": "model/gltf-binary" } });
  },
};
```

```js
// Vercel Edge / Netlify Edge / Fastly (import ends in .wasm to match bundler rules)
import scultaWasm from "sculta-3d/sculta.wasm";
import { exportMesh } from "sculta-3d";
const glb = await exportMesh("a = box(1, 1, 1)", "glb", { wasm: scultaWasm });

// Browser / Web Worker
import { loadSculta } from "sculta-3d/edge";
const engine = await loadSculta(fetch("/sculta.wasm"));
```

### No-Network Sandboxes (ChatGPT VM & AWS Lambda Python)

GitHub Releases include static `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` binaries (`sculta` CLI and `sculta-server`) plus a single-file offline kit (`sculta-sandbox-linux-x86_64.zip` containing `sculta`, [`sandbox/sculta.py`](sandbox/sculta.py), and `SKILL.md`). `sandbox/sculta.py` automatically copies the binary to `/tmp/sculta` with `chmod +x` when mounted on a `noexec` volume (such as `/mnt/data` in ChatGPT's VM):

```python
import sys, zipfile
zipfile.ZipFile("/mnt/data/sculta-sandbox-linux-x86_64.zip").extractall("/tmp/sculta_kit")
sys.path.insert(0, "/tmp/sculta_kit")
import sculta

print(sculta.eval_pipe(
    "flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))",
    out="/mnt/data/flange.glb",
    render="/mnt/data/flange.png",
))
```

---

## Documentation

Start from the [**Documentation Hub (`docs/README.md`)**](docs/README.md) or jump straight to a guide:

| Goal | Guide |
|---|---|
| Build your first watertight 3D part step by step | [Tutorial: Build your first watertight 3D part](docs/tutorials/first-part.md) |
| Connect Claude Code, Cursor, Codex, ChatGPT VM, or local LLMs | [How to connect AI agents (MCP, CLI, GBNF & Sandboxes)](docs/how-to/connect-ai-agents.md) |
| Embed `sculta` in Node.js, Cloudflare Workers, Edge, or browsers | [How to embed sculta in JS, Edge, and Browsers](docs/how-to/embed-wasm-js.md) |
| Deploy `sculta-server`, Docker, AWS Lambda, or offline sandboxes | [How to deploy Sculta (HTTP, Docker, Cloud & Sandboxes)](docs/how-to/deploy-http-server.md) |
| Author in `mm`/`in` or heal & decimate existing meshes | [How to work with units and process existing meshes](docs/how-to/units-and-mesh-processing.md) |
| CLI flags, exit codes, and native vs WASM parity | [Reference: CLI (`sculta` and `sculta`)](docs/reference/cli.md) |
| `Sculta-Pipe`, `Sculta-DSL`, units, and format matrix | [Reference: Language, units, and formats](docs/reference/language-and-formats.md) |
| MCP schemas, JS/TS/Edge API, and HTTP endpoints & limits | [Reference: MCP, JS/TS/Edge, and HTTP APIs](docs/reference/apis.md) |
| Design rationale, 6-crate workspace, and transactional kernel | [Why Sculta exists](docs/explanation/why-sculta.md) · [Architecture](docs/explanation/architecture.md) |

---

## Benchmarks

All models were evaluated head-to-head on stock headless **Blender 5.3.0 (`bpy`)** vs **Sculta (`Sculta-Pipe`)** across 6 cross-category exact-dimension tasks (`flange_plate`, `pipe_tee`, `beveled_enclosure`, `hex_nut`, `subdiv_mug`, `pedestal_bowl`), verified independently with `trimesh` + `scipy` (Chamfer distance, Hausdorff-99, Generalized Winding Number Volumetric IoU, watertight/0-non-manifold checks, and 16-layer planar sliceability).

<p align="center">
  <img src="assets/readme_benchmarks.png" alt="12-Model Benchmark Results: Sculta vs Stock Blender 5.3" width="100%" />
</p>

### 1. Cross-Lab Results — 12 Models Across 9 Labs (`low` reasoning)

| Model | `bpy` Pass (P@1 / P@3) | **Sculta Pass (P@1 / P@3)** | `bpy` Tokens (API / Comp) | **Sculta Tokens (API / Comp)** | `bpy` Mean IoU | **Sculta Mean IoU** | Comp Token Reduction |
|---|---:|---:|---:|---:|---:|---:|---:|
| `anthropic/claude-opus-5.5` | 4/6 · 6/6 | **6/6 · 6/6** | 15,139 / 9,333 | **6,140 / 731** | 0.973 | **0.980** | **12.77×** |
| `anthropic/claude-haiku-5.5` | 4/6 · 5/6 | **3/6 · 6/6**\* | 36,296 / 25,815 | **18,159 / 8,474** | 0.807 | **0.978** | **3.05×** |
| `google/gemini-4-neon` | 4/6 · 6/6 | **5/6 · 6/6** | 28,447 / 20,867 | **12,938 / 7,388** | 0.970 | **0.974** | **2.82×** |
| `google/gemini-4-hydrogen` | 3/6 · 5/6 | **5/6 · 6/6** | 27,794 / 18,297 | **10,157 / 5,020** | 0.818 | **0.989** | **3.64×** |
| `openai/gpt-6.2-astra` | 4/6 · 6/6 | **4/6 · 6/6** | 9,914 / 5,787 | **6,798 / 950** | 0.970 | **0.978** | **6.09×** |
| `openai/gpt-6.2-sol` | 4/6 · 6/6 | **4/6 · 6/6** | 10,333 / 6,239 | **7,126 / 1,243** | 0.968 | **0.972** | **5.02×** |
| `qwen/qwen4-max` | 2/6 · 4/6 | **4/6 · 6/6** | 43,265 / 36,827 | **19,161 / 12,133** | 0.651 | **0.965** | **3.04×** |
| `z-ai/glm-5.4` | 5/6 · 6/6 | **3/6 · 6/6** | 9,380 / 6,151 | **11,632 / 2,696** | 0.960 | **0.985** | **2.28×** |
| `x-ai/grok-4.7` | 5/6 · 6/6 | **4/6 · 6/6** | 88,001 / 76,397 | **30,024 / 14,558** | 0.966 | **0.972** | **5.25×** |
| `deepseek/deepseek-v4.1-flash` | 1/6 · 1/6 | **3/6 · 4/6** | 61,812 / 56,599 | **37,825 / 29,120** | 0.167 | **0.661** | **1.94×** |
| `tencent/hy4-flash` (`none`) | 1/6 · 1/6 | **3/6 · 5/6** | 52,799 / 22,079 | **10,497 / 1,574** | 0.159 | **0.924** | **14.03×** |
| `mistralai/mistral-large-4-0`† | 0/1 · 1/1 | **1/1 · 1/1** | 12,666 / 10,270 | **1,331 / 664** | 1.000 | **1.000** | **15.47×** |
| **Aggregate (67 paired trials)** | **55.2% · 79.1%** | **67.2% · 95.5%** | **395,846 / 294,661** | **171,788 / 84,551** | **0.768** | **0.944** | **3.49×** |

*\*On subsequent v0.2+ ring-preserving bevel fixes, `claude-haiku-5.5` improved to **6/6 (100%) Pass@1** (10,920 API tokens) and all 4 re-tested models hit **24/24 (100%) Pass@2** (`0.980` Mean IoU).*  
*†Completed 1 paired task (`flange_plate`: 1-shot Sculta vs 3-turn `bpy`) before upstream provider returned HTTP 400.*

### 2. Reasoning-Effort Scaling (`claude-haiku-5.5`, `gpt-6.2-sol`, `gemini-4-hydrogen`, `qwen4-max`)

| Reasoning Level | Paired Tasks | `bpy` Pass@3 | **Sculta Pass@3** | `bpy` API / Cost | **Sculta API / Cost** | `bpy` IoU | **Sculta IoU** | Cost Reduction |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| **`none`** | 12 | 83.3% | **91.7%** | 53,812 / \$0.100 | **22,453 / \$0.012** | 0.792 | **0.925** | **8.57×** |
| **`low`** | 24 | 83.3% | **100.0%** | 117,688 / \$0.402 | **54,603 / \$0.132** | 0.811 | **0.976** | **3.05×** |
| **`medium`** | 24 | 83.3% | **100.0%** | 178,275 / \$0.693 | **56,488 / \$0.202** | 0.834 | **0.975** | **3.44×** |
| **`high`** | 24 | 83.3% | **95.8%** | 269,423 / \$1.285 | **80,107 / \$0.326** | 0.864 | **0.941** | **3.95×** |

### 3. Full 12-Task Suite Summary (4 Model Families, 144 Trials)

| Metric | Stock Blender 5.3 (`bpy`) | **Sculta (`Sculta-Pipe`)** | Gain |
|---|---:|---:|---:|
| **Pass@1 / Pass@3** | 68.8% / 85.4% | **81.2% / 97.9%** | **+12.5 pp** |
| **Median Code Tokens (`o200k`)** | 644 | **115** | **5.60× shorter** |
| **Mean Volumetric IoU** | 0.8421 | **0.9814** | **+0.1393** |
| **All 12 Canonical Meshes (build + `.glb`)** | ~15,600 ms | **61.2 ms total (`5.1 ms/mesh`)** | **12/12 `WT=ok NM=0`** |
| **Fuzz & Determinism** | — | **11,000 ops in `2.46 s` (`0.22 ms/op`)** | **0 panics · 0 NaNs · byte-identical `.glb`** |

### 4. Agent Workflow & 100-Scene Diverse Stress Matrix (Native + WASM + `trimesh`)

Verified across **100 diverse 3D models & assemblies** spanning `um`/`mm`/`cm`/`in`/`m`/`ft` scales, 1–30 parts, 7 export formats, and 7 render views ([`bench/stress_matrix_100.py`](bench/stress_matrix_100.py)):

| Metric | Baseline (`main`) | **Optimized** | Gain |
|---|---:|---:|---:|
| **Pass & Cross-ISA Parity (Native = WASM = `trimesh`)** | — | **100 / 100 PASS** | `0` failures, `WT=ok NM=0` |
| **Median MCP Tool Turns (100 scenes)** | 6.0 | **1.0** | **5.0× fewer** (fused `eval(out=[])`) |
| **Total MCP Response Tokens (100 scenes)** | 172,711 | **82,510** | **-52.2%** |
| **Large Scenes (`>=10` parts, median tokens)** | 5,531 | **1,922** | **-64.9%** |
| **Incremental Edit (delta-first `observe()`, median)** | 609 tok | **166 tok** | **-77.8%** |
| **Single-Part `inspect(part=...)` (median)** | 637 tok | **110 tok** | **-82.4%** |
| **8-Model CSG Kernel Suite (`perf_bench`, 5-run median)** | 24.11 ms | **15.25 ms** | **1.58× faster** (`subdiv_mug` **2.45×**) |
| **512×512 4-View Studio Render (`render_512px`)** | 4.67 ms | **2.81 ms** | **1.66× faster** (`-39.8%`) |
| **Layer A `sculta lint` (28-model Track D suite)** | — | **0% FPR · 100% Recall** | **0 extra tokens** on clean `--critique` |

Full logs and methodology: [`docs/EXTENDED_BENCHMARK_REPORT.md`](docs/EXTENDED_BENCHMARK_REPORT.md) · [`docs/VERIFICATION_REPORT.md`](docs/VERIFICATION_REPORT.md) · [`bench/results/stress_matrix_100.json`](bench/results/stress_matrix_100.json).

---

## Contributing & Roadmap

Contributions are welcome! Start here:

- **Contributor Guide:** [`CONTRIBUTING.md`](CONTRIBUTING.md) — build/test commands, crate layout, non-negotiable binary/token/manifold budgets, and design-review process.
- **Public Roadmap:** [`ROADMAP.md`](ROADMAP.md) — what works today, planned core improvements, opt-in zero-bloat addons, and companion-app boundaries.
- **Blueprints & RFCs:** [`contribute/`](contribute/README.md) — detailed specs for [`sculta-print`](contribute/sculta-print.md) (3D printing DFM & multi-color `.3mf`), [`sculta-ue`](contribute/sculta-ue.md) (UE5 / OpenUSD), [`craftsmanship`](contribute/craftsmanship.md), and [`retopo`](contribute/retopo.md).

---

## License

GNU General Public License v3.0 or later (`GPL-3.0-or-later`) — see [`LICENSE`](LICENSE).
