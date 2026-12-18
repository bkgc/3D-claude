// Shader de efectos para Godot 4: el mismo que "3D-claude/Efecto" de Unity. Para las mallas de
// effect() y cualquier malla con UV. Dos caras, brillo aditivo, textura y ruido que se desplazan a
// lo largo de U, disolución con borde encendido y el alfa de los vértices que apaga los bordes.
// Para que sea transparente en vez de aditivo, cambia blend_add por blend_mix.
shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_never, blend_add;

uniform vec4 color : source_color = vec4(0.55, 0.85, 1.0, 1.0);
uniform float intensidad : hint_range(0.0, 10.0) = 2.0;
uniform sampler2D textura : source_color, hint_default_white;
uniform vec2 desplazamiento = vec2(0.0, 0.0);
uniform vec2 ruido_escala = vec2(6.0, 2.0);
uniform vec2 ruido_velocidad = vec2(-1.5, 0.0);
uniform float ruido_fuerza : hint_range(0.0, 1.0) = 0.6;
uniform float disolucion : hint_range(0.0, 1.0) = 0.0;
uniform float borde_ancho : hint_range(0.001, 0.3) = 0.08;
uniform vec4 borde_color : source_color = vec4(1.0, 0.6, 0.2, 1.0);
uniform float borde_intensidad : hint_range(0.0, 10.0) = 4.0;
uniform float fresnel : hint_range(0.0, 8.0) = 0.0;
uniform bool usar_alfa_vertices = true;

float hash(vec2 c) {
	return fract(sin(dot(c, vec2(127.1, 311.7))) * 43758.5453);
}

// Ruido de valor que se repite cada `periodo` celdas en U: sin costura al dar la vuelta.
float ruido_valor(vec2 p, float periodo) {
	vec2 i = floor(p);
	vec2 f = fract(p);
	vec2 u = f * f * (3.0 - 2.0 * f);
	vec2 i1 = i + 1.0;
	if (periodo >= 1.0) {
		i.x = mod(i.x, periodo);
		i1.x = mod(i.x + 1.0, periodo);
	}
	float a = hash(i);
	float b = hash(vec2(i1.x, i.y));
	float c = hash(vec2(i.x, i1.y));
	float d = hash(i1);
	return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

float fbm(vec2 p, float periodo) {
	float v = 0.0;
	float amp = 0.5;
	float total = 0.0;
	for (int k = 0; k < 3; k++) {
		v += amp * ruido_valor(p, periodo);
		total += amp;
		p *= 2.0;
		periodo *= 2.0;
		amp *= 0.5;
	}
	return v / total;
}

void fragment() {
	float t = TIME;
	vec4 tex = texture(textura, UV + desplazamiento * t);
	vec2 escala = max(ruido_escala, vec2(0.01));
	float n = fbm(UV * escala + ruido_velocidad * t, round(escala.x));

	float corte = n - disolucion * (1.0 + borde_ancho);
	float visible = clamp(corte / 0.01, 0.0, 1.0);
	float borde = (1.0 - clamp(corte / borde_ancho, 0.0, 1.0)) * visible * step(0.001, disolucion);

	float alfa_vertices = usar_alfa_vertices ? COLOR.a : 1.0;
	float mascara = mix(1.0, clamp(n * 1.6 - 0.2, 0.0, 1.0), ruido_fuerza);
	float f = 1.0;
	if (fresnel > 0.0) {
		f = pow(1.0 - clamp(abs(dot(NORMAL, VIEW)), 0.0, 1.0), fresnel);
	}

	vec3 c = color.rgb * tex.rgb * intensidad;
	c = mix(c, borde_color.rgb * borde_intensidad, borde);
	float a = color.a * tex.a * alfa_vertices * mascara * visible * f;
	a = clamp(max(a, borde * alfa_vertices * visible), 0.0, 1.0);
	ALBEDO = c;
	ALPHA = a;
}
