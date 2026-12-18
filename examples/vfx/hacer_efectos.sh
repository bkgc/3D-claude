#!/bin/sh
# Las ocho hojas de sprites de la guía de efectos, más dos variantes de color.
# Cada efecto deja un .png (la hoja) y un .json (cuadros, columnas, fps, bucle y mezcla).
set -e
SCULTA=${SCULTA:-target/release/sculta}
OUT=${1:-efectos}
for fx in explosion humo fuego impacto magia polvo corte rayo; do
  "$SCULTA" vfx "$fx" --frames 16 --size 128 -o "$OUT/$fx"
done
"$SCULTA" vfx fuego --color "#3fa9ff" -o "$OUT/fuego_azul"      # fuego mágico azul
"$SCULTA" vfx magia --color "#3ddc84" --seed 4 -o "$OUT/magia_verde"
