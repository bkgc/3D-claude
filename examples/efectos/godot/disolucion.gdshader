// Shader de disolución para Godot 4: el mismo que "3D-claude/Disolucion" de Unity. Opaco, con luz,
// y desaparece con un borde encendido cuando subes `disolucion` de 0 a 1. El ruido va en el espacio
// del objeto, así sirve aunque la malla no tenga buenas UV. Con `por_altura` sube desde los pies.
shader_type spatial;
render_mode cull_back;

uniform sampler2D textura : source_color, hint_default_white;
uniform vec4 color : source_color = vec4(1.0);
uniform float disolucion : hint_range(0.0, 1.0) = 0.0;
uniform float ruido_escala : hint_range(0.1, 40.0) = 6.0;
uniform float borde_ancho : hint_range(0.001, 0.3) = 0.06;
uniform vec4 borde_color : source_color = vec4(1.0, 0.45, 0.1, 1.0);
uniform float borde_intensidad : hint_range(0.0, 16.0) = 6.0;
uniform float por_altura : hint_range(0.0, 1.0) = 0.0;
uniform float altura_min = 0.0;
uniform float altura_max = 2.0;

varying vec3 pos_objeto;
varying vec3 pos_mundo;

float hash3(vec3 c) {
	return fract(sin(dot(c, vec3(127.1, 311.7, 74.7))) * 43758.5453);
}

float ruido3(vec3 p) {
	vec3 i = floor(p);
	vec3 f = fract(p);
	vec3 u = f * f * (3.0 - 2.0 * f);
	float a = mix(hash3(i), hash3(i + vec3(1, 0, 0)), u.x);
	float b = mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), u.x);
	float c = mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), u.x);
	float d = mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), u.x);
	return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

void vertex() {
	pos_objeto = VERTEX;
	pos_mundo = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	vec3 p = pos_objeto * ruido_escala;
	float n = (ruido3(p) * 0.5 + ruido3(p * 2.03) * 0.25 + ruido3(p * 4.01) * 0.125) / 0.875;
	float h = clamp((pos_mundo.y - altura_min) / max(altura_max - altura_min, 0.0001), 0.0, 1.0);
	n = mix(n, h * 0.75 + n * 0.25, por_altura);
	float corte = n - disolucion * (1.0 + borde_ancho);
	if (corte < 0.0) {
		discard;
	}
	float borde = (1.0 - clamp(corte / borde_ancho, 0.0, 1.0)) * step(0.001, disolucion);
	ALBEDO = texture(textura, UV).rgb * color.rgb * (1.0 - borde);
	EMISSION = borde_color.rgb * borde_intensidad * borde;
}
