// Sculta3DClaudeVfx.cs: crea un sistema de partículas listo a partir de una hoja de sprites de
// `sculta vfx` (el .png y su .json con el mismo nombre).
//
// Uso: copia este archivo en una carpeta "Editor" de tu proyecto de Unity, importa el .png y el
// .json juntos, selecciona el .png y elige el menú 3D-claude > Crear efecto desde hoja de sprites.
// Funciona con URP (shader "Universal Render Pipeline/Particles/Unlit") y con el pipeline
// integrado (shaders "Legacy Shaders/Particles/...").

#if UNITY_EDITOR
using System.IO;
using UnityEditor;
using UnityEngine;
using UnityEngine.Rendering;

public static class Sculta3DClaudeVfx
{
    [System.Serializable]
    class Sheet
    {
        public string effect;
        public string sheet;
        public int frames;
        public int columns;
        public int rows;
        public int frame_width;
        public int frame_height;
        public float fps;
        public bool loop;
        public string blend;
    }

    [MenuItem("3D-claude/Crear efecto desde hoja de sprites")]
    static void CreateFromSelection()
    {
        var tex = Selection.activeObject as Texture2D;
        if (tex == null)
        {
            EditorUtility.DisplayDialog("3D-claude", "Selecciona el .png de la hoja de sprites.", "OK");
            return;
        }
        string pngPath = AssetDatabase.GetAssetPath(tex);
        string jsonPath = Path.ChangeExtension(pngPath, ".json");
        if (!File.Exists(jsonPath))
        {
            EditorUtility.DisplayDialog("3D-claude", "No encuentro " + jsonPath + " junto al .png.", "OK");
            return;
        }
        var sheet = JsonUtility.FromJson<Sheet>(File.ReadAllText(jsonPath));
        if (sheet == null || sheet.frames <= 0 || sheet.columns <= 0 || sheet.rows <= 0)
        {
            EditorUtility.DisplayDialog("3D-claude", "El .json no describe una hoja de sprites.", "OK");
            return;
        }

        // Textura: transparencia, sin repetir y sin mipmaps (evita bordes entre cuadros).
        var importer = (TextureImporter)AssetImporter.GetAtPath(pngPath);
        importer.alphaIsTransparency = true;
        importer.mipmapEnabled = false;
        importer.wrapMode = TextureWrapMode.Clamp;
        importer.SaveAndReimport();

        bool additive = sheet.blend == "additive";
        var mat = MakeMaterial(tex, additive);
        string matPath = Path.ChangeExtension(pngPath, ".mat");
        AssetDatabase.CreateAsset(mat, AssetDatabase.GenerateUniqueAssetPath(matPath));

        float fps = sheet.fps > 0 ? sheet.fps : 24f;
        float life = sheet.frames / fps;
        var go = new GameObject(string.IsNullOrEmpty(sheet.effect) ? tex.name : tex.name + "_vfx");
        var ps = go.AddComponent<ParticleSystem>();
        ps.Stop(true, ParticleSystemStopBehavior.StopEmittingAndClear);

        var main = ps.main;
        main.duration = life;
        main.loop = sheet.loop;
        main.startLifetime = life;
        main.startSpeed = 0f;
        main.startSize = 2f;
        main.maxParticles = 1;
        main.simulationSpace = ParticleSystemSimulationSpace.Local;

        var emission = ps.emission;
        emission.rateOverTime = 0f;
        emission.SetBursts(new[] { new ParticleSystem.Burst(0f, 1) });

        var shape = ps.shape;
        shape.enabled = false;

        // Un cuadro tras otro, de izquierda a derecha y de arriba abajo, como los dibuja sculta.
        var sheetAnim = ps.textureSheetAnimation;
        sheetAnim.enabled = true;
        sheetAnim.mode = ParticleSystemAnimationMode.Grid;
        sheetAnim.numTilesX = sheet.columns;
        sheetAnim.numTilesY = sheet.rows;
        sheetAnim.animation = ParticleSystemAnimationType.WholeSheet;
        sheetAnim.cycleCount = 1;
        float total = sheet.columns * sheet.rows;
        sheetAnim.frameOverTime = new ParticleSystem.MinMaxCurve(1f, AnimationCurve.Linear(0f, 0f, 1f, (sheet.frames - 0.001f) / total));

        var renderer = go.GetComponent<ParticleSystemRenderer>();
        renderer.renderMode = ParticleSystemRenderMode.Billboard;
        renderer.sharedMaterial = AssetDatabase.LoadAssetAtPath<Material>(AssetDatabase.GetAssetPath(mat));

        Undo.RegisterCreatedObjectUndo(go, "Crear efecto 3D-claude");
        Selection.activeGameObject = go;
        ps.Play();
    }

    static Material MakeMaterial(Texture2D tex, bool additive)
    {
        var urp = Shader.Find("Universal Render Pipeline/Particles/Unlit");
        Material mat;
        if (urp != null && GraphicsSettings.currentRenderPipeline != null)
        {
            mat = new Material(urp);
            mat.SetFloat("_Surface", 1f);                    // transparente
            mat.SetFloat("_Blend", additive ? 2f : 0f);      // 2 = aditivo, 0 = alfa
            mat.SetFloat("_SrcBlend", (float)BlendMode.SrcAlpha);
            mat.SetFloat("_DstBlend", (float)(additive ? BlendMode.One : BlendMode.OneMinusSrcAlpha));
            if (mat.HasProperty("_SrcBlendAlpha")) mat.SetFloat("_SrcBlendAlpha", (float)BlendMode.One);
            if (mat.HasProperty("_DstBlendAlpha")) mat.SetFloat("_DstBlendAlpha", (float)(additive ? BlendMode.One : BlendMode.OneMinusSrcAlpha));
            mat.SetFloat("_ZWrite", 0f);
            mat.EnableKeyword("_SURFACE_TYPE_TRANSPARENT");
            mat.renderQueue = (int)RenderQueue.Transparent;
            if (mat.HasProperty("_BaseMap")) mat.SetTexture("_BaseMap", tex);
        }
        else
        {
            var legacy = Shader.Find(additive ? "Legacy Shaders/Particles/Additive" : "Legacy Shaders/Particles/Alpha Blended");
            mat = new Material(legacy != null ? legacy : Shader.Find("Sprites/Default"));
        }
        mat.mainTexture = tex;
        mat.name = tex.name;
        return mat;
    }
}
#endif
