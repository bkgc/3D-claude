# Personajes KayKit con esqueleto

Ejemplos de personajes con esqueleto y piel: cargar el maniquí de KayKit, sumarle los clips del
pack, crear clips nuevos, hacer variantes y armar personajes propios sobre el mismo esqueleto.
Guía: [docs/how-to/personajes-con-esqueleto.md](../../docs/how-to/personajes-con-esqueleto.md).

Corre los scripts desde esta carpeta:

```sh
cd examples/kaykit_personajes
sculta eval --no-strict --scene maniqui.sculta -o maniqui.glb
sculta eval --no-strict --scene maniqui.sculta -o maniqui.blend
sculta eval --no-strict --scene nuevos_personajes.sculta -o nuevos_personajes.glb
```

- `maniqui.sculta`: el maniquí con los clips del pack (quieto, caminar, correr, saltar, golpe,
  morir...), los siete clips nuevos (bailar, aplaudir, reverencia, asentir, negar, victoria,
  señalar), uno hecho hueso por hueso (`mirar_alrededor`) y otros sacados del pack (más rápido, en
  espejo, al revés, caminar aplaudiendo). Tres variantes: roja, cabezona y azul, y dorada de metal.
- `nuevos_personajes.sculta`: caballero, mago, pícaro y aldeana armados con `rig_character`
  sobre el esqueleto Rig_Medium, con clips del pack y clips propios (`conjurar`,
  `caminar_saludando`, `correr_sigiloso`).

## Créditos

Los archivos de `assets/` (`Mannequin_Medium.glb`, `Rig_Medium_General.glb`,
`Rig_Medium_MovementBasic.glb`) son de **KayKit Character Animations 1.1** de Kay Lousberg
([kaylousberg.com](https://www.kaylousberg.com)), con licencia Creative Commons Zero (CC0); ver
[assets/KAYKIT_CHARACTER_ANIMATIONS_LICENSE.txt](assets/KAYKIT_CHARACTER_ANIMATIONS_LICENSE.txt).
Los scripts siguen la licencia GPL-3.0-or-later del repositorio.
