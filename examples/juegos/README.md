# Modelos listos para juegos

Un claro del bosque preparado para Unity, Godot o Unreal: UV de lightmap y AO horneado en el
suelo, la roca y la caja; una roca de pocos polígonos con el mapa de normales horneado desde una
versión detallada; LODs de la roca; colisiones de caja, convexa y de malla; y 60 piedritas
repartidas sobre el suelo como instancias.
Guía: [docs/how-to/juegos.md](../../docs/how-to/juegos.md).

```sh
sculta eval --scene examples/juegos/claro_del_bosque.sculta -o claro.glb
```

- `claro_del_bosque.sculta`: la escena (tarda alrededor de un segundo).
- `unity/Sculta3DClaudeSetup.cs`: script de editor para Unity. Cópialo a una carpeta `Editor`,
  selecciona el modelo importado y usa **Tools > 3D-claude > Preparar LODs y colisiones**: arma
  los `LODGroup`, crea las colisiones y marca la geometría estática para lightmaps.
