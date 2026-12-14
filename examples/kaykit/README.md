# Muebles KayKit: FBX, variantes y modelos nuevos

Ejemplos de importación FBX y de las texturas de paleta (`recolor`, `retexture`, `atlas`).
Guía: [docs/how-to/fbx-y-paletas.md](../../docs/how-to/fbx-y-paletas.md).

Corre los scripts desde esta carpeta:

```sh
cd examples/kaykit
sculta eval --no-strict --scene variantes.sculta -o variantes.glb
sculta eval --no-strict --scene nuevos_modelos.sculta -o nuevos_modelos.blend
sculta eval --no-strict --scene sala_animada.sculta -o sala_animada.glb
```

- `variantes.sculta`: sillas con otros colores, una banca hecha estirando la silla, el sofá con
  otra paleta y una mesa con un material procedural.
- `nuevos_modelos.sculta`: taburete, mesa redonda, librero y cactus hechos con primitivas y
  pintados con la paleta del pack, junto a una silla original.
- `sala_animada.sculta`: ocho muebles del pack con colores nuevos, materiales procedurales
  (mármol, madera, terciopelo, oro), subdivisión y una animación propia cada uno (mecerse, latir,
  bailar, flotar, saltar, rebotar, tambalearse, balancearse).

## Créditos

Los modelos `.fbx` y `furniturebits_texture.png` son de **KayKit Furniture Bits 1.0** de
Kay Lousberg ([kaylousberg.com](https://www.kaylousberg.com)), con licencia Creative Commons Zero
(CC0); ver [KAYKIT_LICENSE.txt](KAYKIT_LICENSE.txt). `paleta_lavanda.png` es esa misma textura con
tres colores cambiados con `recolor`. Los scripts siguen la licencia GPL-3.0-or-later del
repositorio.
