#!/usr/bin/env sh
# Hojas de sprites de los personajes y objetos de ejemplo, listas para un juego 2D o 2.5D.
# Corre desde la raíz del repositorio:  sh examples/sprites/hacer_sprites.sh [carpeta]
# Cada hoja sale como NOMBRE.png (una fila por dirección, una columna por cuadro) y NOMBRE.json
# (tamaño de cuadro, fps, nombres de las direcciones y el pivote en los pies).
set -e
OUT="${1:-sprites_salida}"
SCULTA="${SCULTA:-sculta}"
mkdir -p "$OUT"

# Caballero caminando en 8 direcciones (S, SW, W, NW, N, NE, E, SE), 8 cuadros de 128 px.
"$SCULTA" sprites --clip walk --dirs 8 --frames 8 --size 128 -o "$OUT/caballero_caminar" examples/characters/caballero.sculta

# El mismo caballero atacando, en 4 direcciones; el ataque no se repite en bucle.
"$SCULTA" sprites --clip attack --dirs 4 --frames 8 --size 128 --no-loop -o "$OUT/caballero_atacar" examples/characters/caballero.sculta

# Lobo corriendo, estilo caricatura con contorno oscuro.
"$SCULTA" sprites --clip run --dirs 8 --frames 8 --size 96 --shading toon --outline '#1b1726' -o "$OUT/lobo_correr" examples/characters/lobo.sculta

# Mago en pixel art: 48 px, bordes duros, 16 colores y contorno.
"$SCULTA" sprites --clip walk --dirs 4 --frames 6 --size 48 --pixel --colors 16 --outline '#1b1726' -o "$OUT/mago_pixel" examples/characters/mago.sculta

# Objetos animados vistos desde un solo lado: el molino girando y el cofre abriéndose.
"$SCULTA" sprites --dirs 1 --frames 12 --size 128 --elevation 20 -o "$OUT/molino" examples/animated/windmill.sculta
"$SCULTA" sprites --dirs 1 --frames 8 --size 96 --no-loop -o "$OUT/cofre" examples/animated/treasure_chest.sculta

# Con --frames 1 sale una sola pose por dirección: sirve para props de un juego isométrico.
"$SCULTA" sprites --dirs 4 --frames 1 --size 128 --elevation 35 -o "$OUT/cofre_4_lados" examples/animated/treasure_chest.sculta

echo "Listo: hojas en $OUT/"
