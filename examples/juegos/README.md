# Modelos listos para juegos

Cuatro escenas preparadas para Unity, Godot o Unreal. Cada una corre en pocos segundos y sale
como un solo `.glb`. Guía: [docs/how-to/juegos.md](../../docs/how-to/juegos.md).

```sh
sculta eval --scene examples/juegos/claro_del_bosque.sculta -o claro.glb
sculta eval --scene examples/juegos/mazmorra.sculta -o mazmorra.glb
sculta eval --scene examples/juegos/plataformas.sculta -o plataformas.glb
sculta eval --scene examples/juegos/props_unreal.sculta -o props_unreal.glb
```

| Escena | Motor | Qué muestra |
|---|---|---|
| `claro_del_bosque.sculta` | Unity | UV de lightmap y AO en el suelo, la roca y la caja; roca con normales horneadas desde una versión detallada; LODs; colisiones de caja, convexa y de malla; 60 piedritas repartidas como instancias. |
| `mazmorra.sculta` | Unity | Sala modular con muros de ladrillo, puerta en arco, columnas y suelo de baldosas; AO horneado entre muros, suelo y columnas; antorchas que titilan; barriles con LODs; escombros repartidos; colisiones de caja, convexas y de malla. |
| `plataformas.sculta` | Godot | Islas flotantes, una plataforma que sube y baja, monedas que flotan, pinchos, flores repartidas y una bandera que ondea. Las colisiones usan los sufijos `-colonly` y `-convcolonly`, así que Godot crea los cuerpos al importar. |
| `props_unreal.sculta` | Unreal | Cajón y piedra de pocos polígonos con el detalle de versiones altas horneado como normales; farol con vidrio transparente y llama que late; colisiones `UBX_`, `USP_` y `UCX_`; LODs de la piedra. |

![Sala de mazmorra con muros de ladrillo, columnas, antorchas y barril](../../docs/images/juegos/mazmorra.png)

![Nivel de plataformas con islas, plataforma móvil, monedas y bandera](../../docs/images/juegos/plataformas.png)

![Cajón, piedra y farol con normales horneadas](../../docs/images/juegos/props_unreal.png)

- `unity/Sculta3DClaudeSetup.cs`: script de editor para Unity. Cópialo a una carpeta `Editor`,
  selecciona el modelo importado y usa **Tools > 3D-claude > Preparar LODs y colisiones**: arma
  los `LODGroup`, crea las colisiones y marca la geometría estática para lightmaps.
