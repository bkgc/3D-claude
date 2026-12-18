// Shader de disolución para URP (Unity 2021.3 o más nuevo): para que un personaje, un enemigo o un
// objeto desaparezca (o aparezca) con un borde encendido. Es opaco, recibe la luz principal y la
// luz ambiente, y su sombra se disuelve con él.
//
// El ruido se calcula en el espacio del objeto, así sirve con cualquier malla aunque no tenga buenas
// UV. Con "Por altura" la disolución sube desde los pies hacia la cabeza.
// Anima _Disolucion de 0 a 1 (con Sculta3DClaudeDisolver.cs o con una animación).
Shader "3D-claude/Disolucion"
{
    Properties
    {
        _BaseMap ("Textura", 2D) = "white" {}
        _BaseColor ("Color", Color) = (1, 1, 1, 1)
        _Disolucion ("Disolución", Range(0, 1)) = 0
        _RuidoEscala ("Escala del ruido", Range(0.1, 40)) = 6
        _BordeAncho ("Ancho del borde", Range(0.001, 0.3)) = 0.06
        [HDR] _BordeColor ("Color del borde", Color) = (6, 2.2, 0.4, 1)
        _PorAltura ("Por altura (0 = solo ruido, 1 = de abajo hacia arriba)", Range(0, 1)) = 0
        _AlturaMin ("Altura donde empieza (mundo)", Float) = 0
        _AlturaMax ("Altura donde termina (mundo)", Float) = 2
    }

    SubShader
    {
        Tags
        {
            "RenderType" = "TransparentCutout"
            "Queue" = "AlphaTest"
            "RenderPipeline" = "UniversalPipeline"
        }

        HLSLINCLUDE
        #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"

        TEXTURE2D(_BaseMap);
        SAMPLER(sampler_BaseMap);

        CBUFFER_START(UnityPerMaterial)
            float4 _BaseMap_ST;
            half4 _BaseColor;
            half _Disolucion;
            float _RuidoEscala;
            half _BordeAncho;
            half4 _BordeColor;
            half _PorAltura;
            float _AlturaMin;
            float _AlturaMax;
        CBUFFER_END

        float Hash3(float3 c)
        {
            return frac(sin(dot(c, float3(127.1, 311.7, 74.7))) * 43758.5453);
        }

        float Ruido3(float3 p)
        {
            float3 i = floor(p);
            float3 f = frac(p);
            float3 u = f * f * (3.0 - 2.0 * f);
            float a = lerp(Hash3(i), Hash3(i + float3(1, 0, 0)), u.x);
            float b = lerp(Hash3(i + float3(0, 1, 0)), Hash3(i + float3(1, 1, 0)), u.x);
            float c = lerp(Hash3(i + float3(0, 0, 1)), Hash3(i + float3(1, 0, 1)), u.x);
            float d = lerp(Hash3(i + float3(0, 1, 1)), Hash3(i + float3(1, 1, 1)), u.x);
            return lerp(lerp(a, b, u.y), lerp(c, d, u.y), u.z);
        }

        float Fbm3(float3 p)
        {
            return (Ruido3(p) * 0.5 + Ruido3(p * 2.03) * 0.25 + Ruido3(p * 4.01) * 0.125) / 0.875;
        }

        // Devuelve cuánto le falta a este punto para desaparecer (< 0: ya desapareció).
        float Corte(float3 positionOS, float3 positionWS)
        {
            float n = Fbm3(positionOS * _RuidoEscala);
            float h = saturate((positionWS.y - _AlturaMin) / max(_AlturaMax - _AlturaMin, 0.0001));
            n = lerp(n, h * 0.75 + n * 0.25, _PorAltura);
            return n - _Disolucion * (1.0 + _BordeAncho);
        }
        ENDHLSL

        Pass
        {
            Name "Disolucion"
            Tags { "LightMode" = "UniversalForward" }
            Cull Back

            HLSLPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma multi_compile _ _MAIN_LIGHT_SHADOWS _MAIN_LIGHT_SHADOWS_CASCADE _MAIN_LIGHT_SHADOWS_SCREEN
            #pragma multi_compile_fragment _ _SHADOWS_SOFT
            #pragma multi_compile_fog
            #pragma multi_compile_instancing

            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Lighting.hlsl"

            struct Attributes
            {
                float4 positionOS : POSITION;
                float3 normalOS : NORMAL;
                float2 uv : TEXCOORD0;
                UNITY_VERTEX_INPUT_INSTANCE_ID
            };

            struct Varyings
            {
                float4 positionCS : SV_POSITION;
                float2 uv : TEXCOORD0;
                float3 positionOS : TEXCOORD1;
                float3 positionWS : TEXCOORD2;
                float3 normalWS : TEXCOORD3;
                float fogCoord : TEXCOORD4;
                UNITY_VERTEX_OUTPUT_STEREO
            };

            Varyings vert(Attributes input)
            {
                Varyings o = (Varyings)0;
                UNITY_SETUP_INSTANCE_ID(input);
                UNITY_INITIALIZE_VERTEX_OUTPUT_STEREO(o);
                VertexPositionInputs pos = GetVertexPositionInputs(input.positionOS.xyz);
                o.positionCS = pos.positionCS;
                o.positionWS = pos.positionWS;
                o.positionOS = input.positionOS.xyz;
                o.normalWS = GetVertexNormalInputs(input.normalOS).normalWS;
                o.uv = TRANSFORM_TEX(input.uv, _BaseMap);
                o.fogCoord = ComputeFogFactor(pos.positionCS.z);
                return o;
            }

            half4 frag(Varyings i) : SV_Target
            {
                float corte = Corte(i.positionOS, i.positionWS);
                clip(corte);
                half borde = (1.0 - saturate(corte / _BordeAncho)) * step(0.001, _Disolucion);

                half4 albedo = SAMPLE_TEXTURE2D(_BaseMap, sampler_BaseMap, i.uv) * _BaseColor;
                float3 n = normalize(i.normalWS);
                Light luz = GetMainLight(TransformWorldToShadowCoord(i.positionWS));
                half3 difusa = luz.color * saturate(dot(n, luz.direction)) * luz.shadowAttenuation * luz.distanceAttenuation;
                half3 ambiente = SampleSH(n);
                half3 color = albedo.rgb * (difusa + ambiente);
                color = lerp(color, _BordeColor.rgb, borde);
                color = MixFog(color, i.fogCoord);
                return half4(color, 1.0);
            }
            ENDHLSL
        }

        Pass
        {
            Name "ShadowCaster"
            Tags { "LightMode" = "ShadowCaster" }
            ZWrite On
            ZTest LEqual
            ColorMask 0
            Cull Back

            HLSLPROGRAM
            #pragma vertex vertSombra
            #pragma fragment fragSombra
            #pragma multi_compile_vertex _ _CASTING_PUNCTUAL_LIGHT_SHADOW
            #pragma multi_compile_instancing

            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Shadows.hlsl"

            float3 _LightDirection;
            float3 _LightPosition;

            struct AttributesSombra
            {
                float4 positionOS : POSITION;
                float3 normalOS : NORMAL;
                UNITY_VERTEX_INPUT_INSTANCE_ID
            };

            struct VaryingsSombra
            {
                float4 positionCS : SV_POSITION;
                float3 positionOS : TEXCOORD0;
                float3 positionWS : TEXCOORD1;
            };

            VaryingsSombra vertSombra(AttributesSombra input)
            {
                VaryingsSombra o = (VaryingsSombra)0;
                UNITY_SETUP_INSTANCE_ID(input);
                float3 positionWS = TransformObjectToWorld(input.positionOS.xyz);
                float3 normalWS = TransformObjectToWorldNormal(input.normalOS);
                #if _CASTING_PUNCTUAL_LIGHT_SHADOW
                    float3 dirLuz = normalize(_LightPosition - positionWS);
                #else
                    float3 dirLuz = _LightDirection;
                #endif
                float4 positionCS = TransformWorldToHClip(ApplyShadowBias(positionWS, normalWS, dirLuz));
                #if UNITY_REVERSED_Z
                    positionCS.z = min(positionCS.z, UNITY_NEAR_CLIP_VALUE);
                #else
                    positionCS.z = max(positionCS.z, UNITY_NEAR_CLIP_VALUE);
                #endif
                o.positionCS = positionCS;
                o.positionOS = input.positionOS.xyz;
                o.positionWS = positionWS;
                return o;
            }

            half4 fragSombra(VaryingsSombra i) : SV_Target
            {
                clip(Corte(i.positionOS, i.positionWS));
                return 0;
            }
            ENDHLSL
        }

        Pass
        {
            Name "DepthOnly"
            Tags { "LightMode" = "DepthOnly" }
            ZWrite On
            ColorMask R
            Cull Back

            HLSLPROGRAM
            #pragma vertex vertProf
            #pragma fragment fragProf
            #pragma multi_compile_instancing

            struct AttributesProf
            {
                float4 positionOS : POSITION;
                UNITY_VERTEX_INPUT_INSTANCE_ID
            };

            struct VaryingsProf
            {
                float4 positionCS : SV_POSITION;
                float3 positionOS : TEXCOORD0;
                float3 positionWS : TEXCOORD1;
            };

            VaryingsProf vertProf(AttributesProf input)
            {
                VaryingsProf o = (VaryingsProf)0;
                UNITY_SETUP_INSTANCE_ID(input);
                VertexPositionInputs pos = GetVertexPositionInputs(input.positionOS.xyz);
                o.positionCS = pos.positionCS;
                o.positionOS = input.positionOS.xyz;
                o.positionWS = pos.positionWS;
                return o;
            }

            half4 fragProf(VaryingsProf i) : SV_Target
            {
                clip(Corte(i.positionOS, i.positionWS));
                return 0;
            }
            ENDHLSL
        }
    }
    FallBack Off
}
