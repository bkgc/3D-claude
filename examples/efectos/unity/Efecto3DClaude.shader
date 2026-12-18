// Shader de efectos para URP (Unity 2021.3 o más nuevo): para las mallas de effect() de 3D-claude
// y para cualquier malla con UV. Dibuja las dos caras, brilla (aditivo o transparente), desplaza
// la textura y un ruido a lo largo de U, se disuelve con un borde encendido y respeta el alfa de
// los vértices que apaga los bordes de cada forma.
//
// Las mallas de 3D-claude tienen U a lo largo del efecto (a lo largo del tajo, alrededor de la onda
// o del rayo) y V a lo ancho, las dos de 0 a 1. Usa una escala de ruido en U entera (6, 8...) para
// que no se vea la costura en las formas que dan la vuelta.
Shader "3D-claude/Efecto"
{
    Properties
    {
        [HDR] _BaseColor ("Color", Color) = (0.55, 0.85, 1, 1)
        _Intensidad ("Intensidad", Range(0, 10)) = 2
        _BaseMap ("Textura (opcional)", 2D) = "white" {}
        _Desplazamiento ("Desplazamiento de la textura por segundo (U, V)", Vector) = (0, 0, 0, 0)
        _RuidoEscala ("Escala del ruido (U, V)", Vector) = (6, 2, 0, 0)
        _RuidoVelocidad ("Velocidad del ruido por segundo (U, V)", Vector) = (-1.5, 0, 0, 0)
        _RuidoFuerza ("Fuerza del ruido", Range(0, 1)) = 0.6
        _Disolucion ("Disolución", Range(0, 1)) = 0
        _BordeAncho ("Ancho del borde", Range(0.001, 0.3)) = 0.08
        [HDR] _BordeColor ("Color del borde", Color) = (4, 2, 0.6, 1)
        _Fresnel ("Fresnel (0 = apagado)", Range(0, 8)) = 0
        [Toggle] _UsarAlfaVertices ("Usar el alfa de los vértices", Float) = 1
        [Enum(Aditivo, 1, Transparente, 10)] _DstBlend ("Mezcla", Float) = 1
    }

    SubShader
    {
        Tags
        {
            "RenderType" = "Transparent"
            "Queue" = "Transparent"
            "RenderPipeline" = "UniversalPipeline"
            "IgnoreProjector" = "True"
        }

        Pass
        {
            Name "Efecto"
            Tags { "LightMode" = "UniversalForward" }

            Blend SrcAlpha [_DstBlend]
            ZWrite Off
            Cull Off

            HLSLPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma multi_compile_instancing

            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"

            TEXTURE2D(_BaseMap);
            SAMPLER(sampler_BaseMap);

            CBUFFER_START(UnityPerMaterial)
                float4 _BaseMap_ST;
                half4 _BaseColor;
                half _Intensidad;
                float4 _Desplazamiento;
                float4 _RuidoEscala;
                float4 _RuidoVelocidad;
                half _RuidoFuerza;
                half _Disolucion;
                half _BordeAncho;
                half4 _BordeColor;
                half _Fresnel;
                half _UsarAlfaVertices;
                half _DstBlend;
            CBUFFER_END

            struct Attributes
            {
                float4 positionOS : POSITION;
                float3 normalOS : NORMAL;
                float2 uv : TEXCOORD0;
                half4 color : COLOR;
                UNITY_VERTEX_INPUT_INSTANCE_ID
            };

            struct Varyings
            {
                float4 positionCS : SV_POSITION;
                float2 uv : TEXCOORD0;
                float3 normalWS : TEXCOORD1;
                float3 viewDirWS : TEXCOORD2;
                half4 color : COLOR;
                UNITY_VERTEX_OUTPUT_STEREO
            };

            // Ruido de valor que se repite cada `periodo` celdas, así no hay costura al dar la vuelta.
            float Hash(float2 c)
            {
                return frac(sin(dot(c, float2(127.1, 311.7))) * 43758.5453);
            }

            float RuidoValor(float2 p, float2 periodo)
            {
                float2 i = floor(p);
                float2 f = frac(p);
                float2 u = f * f * (3.0 - 2.0 * f);
                float2 i1 = i + 1.0;
                if (periodo.x >= 1.0) { i.x = fmod(fmod(i.x, periodo.x) + periodo.x, periodo.x); i1.x = fmod(i.x + 1.0, periodo.x); }
                if (periodo.y >= 1.0) { i.y = fmod(fmod(i.y, periodo.y) + periodo.y, periodo.y); i1.y = fmod(i.y + 1.0, periodo.y); }
                float a = Hash(float2(i.x, i.y));
                float b = Hash(float2(i1.x, i.y));
                float c = Hash(float2(i.x, i1.y));
                float d = Hash(float2(i1.x, i1.y));
                return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
            }

            // Tres octavas; cada una dobla el periodo para seguir sin costura.
            float Fbm(float2 p, float2 periodo)
            {
                float v = 0.0;
                float amp = 0.5;
                float total = 0.0;
                for (int k = 0; k < 3; k++)
                {
                    v += amp * RuidoValor(p, periodo);
                    total += amp;
                    p *= 2.0;
                    periodo *= 2.0;
                    amp *= 0.5;
                }
                return v / total;
            }

            Varyings vert(Attributes input)
            {
                Varyings o = (Varyings)0;
                UNITY_SETUP_INSTANCE_ID(input);
                UNITY_INITIALIZE_VERTEX_OUTPUT_STEREO(o);
                VertexPositionInputs pos = GetVertexPositionInputs(input.positionOS.xyz);
                VertexNormalInputs nrm = GetVertexNormalInputs(input.normalOS);
                o.positionCS = pos.positionCS;
                o.uv = input.uv;
                o.normalWS = nrm.normalWS;
                o.viewDirWS = GetWorldSpaceViewDir(pos.positionWS);
                o.color = input.color;
                return o;
            }

            half4 frag(Varyings i) : SV_Target
            {
                float t = _Time.y;
                float2 uvTex = TRANSFORM_TEX(i.uv, _BaseMap) + _Desplazamiento.xy * t;
                half4 tex = SAMPLE_TEXTURE2D(_BaseMap, sampler_BaseMap, uvTex);

                // El ruido corre en UV escaladas; su periodo en U es la escala, así cierra la vuelta.
                float2 escala = max(_RuidoEscala.xy, float2(0.01, 0.01));
                float2 p = i.uv * escala + _RuidoVelocidad.xy * t;
                float n = Fbm(p, float2(round(escala.x), 0.0));

                // Disolución: desaparece donde el ruido queda por debajo del umbral, con un borde encendido.
                float corte = n - _Disolucion * (1.0 + _BordeAncho);
                half visible = saturate(corte / 0.01);
                half borde = (1.0 - saturate(corte / _BordeAncho)) * visible * step(0.001, _Disolucion);

                half alfaVertices = lerp(1.0, i.color.a, _UsarAlfaVertices);
                half mascara = lerp(1.0, saturate(n * 1.6 - 0.2), _RuidoFuerza);

                half fresnel = 1.0;
                if (_Fresnel > 0.0)
                {
                    half nv = abs(dot(normalize(i.normalWS), normalize(i.viewDirWS)));
                    fresnel = pow(1.0 - saturate(nv), _Fresnel);
                }

                half3 color = _BaseColor.rgb * tex.rgb * _Intensidad;
                color = lerp(color, _BordeColor.rgb, borde);
                half alfa = _BaseColor.a * tex.a * alfaVertices * mascara * visible * fresnel;
                alfa = saturate(max(alfa, borde * alfaVertices * visible));
                return half4(color, alfa);
            }
            ENDHLSL
        }
    }
    FallBack Off
}
