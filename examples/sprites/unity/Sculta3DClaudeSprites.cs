// Importa en Unity una hoja de sprites hecha con `sculta sprites` (la imagen .png y su .json).
//
// Uso: copia este archivo a una carpeta "Editor" dentro de Assets, pon la hoja (.png y .json)
// en Assets y elige el .json en el menú 3D-claude > Importar hoja de sprites.
//
// Hace cuatro cosas:
//   1. Corta la hoja en sprites (una fila por dirección, una columna por cuadro) con el pivote
//      en los pies, como dice el .json. Si la hoja es pixel art, usa filtro Point y sin compresión.
//   2. Crea un clip de animación por dirección (caballero_walk_S.anim, ..._SW.anim, ...).
//   3. Crea un Animator Controller con un estado por dirección.
//   4. Pone en la escena un objeto con SpriteRenderer y Animator listo para probar.
//
// Escrito para Unity 2021.3 o más nuevo. Usa TextureImporter.spritesheet, que Unity marca como
// obsoleto en versiones nuevas pero sigue funcionando.

#if UNITY_EDITOR
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;

public static class Sculta3DClaudeSprites
{
    [System.Serializable]
    class Direction
    {
        public int row;
        public string name;
        public float angle;
    }

    [System.Serializable]
    class Sheet
    {
        public string image;
        public int frame_width;
        public int frame_height;
        public int columns;
        public int rows;
        public float fps;
        public bool loop;
        public string clip;
        public Direction[] directions;
        public float[] pivot_normalized;
        public bool pixel_art;
    }

    [MenuItem("3D-claude/Importar hoja de sprites")]
    static void Import()
    {
        string full = EditorUtility.OpenFilePanel("Hoja de sprites de 3D-claude (.json)", Application.dataPath, "json");
        if (string.IsNullOrEmpty(full)) return;
        string dataPath = Application.dataPath.Replace('\\', '/');
        full = full.Replace('\\', '/');
        if (!full.StartsWith(dataPath))
        {
            EditorUtility.DisplayDialog("3D-claude", "El .json y su .png tienen que estar dentro de la carpeta Assets.", "OK");
            return;
        }
        string jsonPath = "Assets" + full.Substring(dataPath.Length);
        ImportSheet(jsonPath);
    }

    public static GameObject ImportSheet(string jsonPath)
    {
        var sheet = JsonUtility.FromJson<Sheet>(File.ReadAllText(jsonPath));
        string dir = Path.GetDirectoryName(jsonPath).Replace('\\', '/');
        string pngPath = dir + "/" + sheet.image;
        string baseName = Path.GetFileNameWithoutExtension(sheet.image);
        if (!(AssetDatabase.LoadAssetAtPath<Texture2D>(pngPath)))
        {
            AssetDatabase.ImportAsset(pngPath);
        }
        var importer = AssetImporter.GetAtPath(pngPath) as TextureImporter;
        if (importer == null)
        {
            EditorUtility.DisplayDialog("3D-claude", "No encuentro la imagen " + pngPath, "OK");
            return null;
        }

        Vector2 pivot = sheet.pivot_normalized != null && sheet.pivot_normalized.Length == 2
            ? new Vector2(sheet.pivot_normalized[0], sheet.pivot_normalized[1])
            : new Vector2(0.5f, 0f);
        string DirName(int row) => sheet.directions != null && row < sheet.directions.Length ? sheet.directions[row].name : "dir" + row;

        var metas = new List<SpriteMetaData>();
        for (int r = 0; r < sheet.rows; r++)
        {
            for (int c = 0; c < sheet.columns; c++)
            {
                metas.Add(new SpriteMetaData
                {
                    name = $"{baseName}_{DirName(r)}_{c}",
                    // Unity cuenta las filas desde abajo; la hoja, desde arriba.
                    rect = new Rect(c * sheet.frame_width, (sheet.rows - 1 - r) * sheet.frame_height, sheet.frame_width, sheet.frame_height),
                    alignment = (int)SpriteAlignment.Custom,
                    pivot = pivot,
                });
            }
        }

        importer.textureType = TextureImporterType.Sprite;
        importer.spriteImportMode = SpriteImportMode.Multiple;
        importer.spritePixelsPerUnit = sheet.frame_height;
        importer.mipmapEnabled = false;
        importer.alphaIsTransparency = true;
        if (sheet.pixel_art)
        {
            importer.filterMode = FilterMode.Point;
            importer.textureCompression = TextureImporterCompression.Uncompressed;
        }
#pragma warning disable 0618
        importer.spritesheet = metas.ToArray();
#pragma warning restore 0618
        importer.SaveAndReimport();

        var sprites = AssetDatabase.LoadAllAssetsAtPath(pngPath).OfType<Sprite>().ToDictionary(s => s.name);
        string clipName = string.IsNullOrEmpty(sheet.clip) ? "quieto" : sheet.clip;
        float fps = sheet.fps > 0 ? sheet.fps : 12f;
        var binding = EditorCurveBinding.PPtrCurve("", typeof(SpriteRenderer), "m_Sprite");

        string controllerPath = $"{dir}/{baseName}.controller";
        var controller = AnimatorController.CreateAnimatorControllerAtPath(controllerPath);
        var machine = controller.layers[0].stateMachine;
        Sprite firstSprite = null;

        for (int r = 0; r < sheet.rows; r++)
        {
            var keys = new List<ObjectReferenceKeyframe>();
            for (int c = 0; c < sheet.columns; c++)
            {
                if (!sprites.TryGetValue($"{baseName}_{DirName(r)}_{c}", out var sprite)) continue;
                if (firstSprite == null) firstSprite = sprite;
                keys.Add(new ObjectReferenceKeyframe { time = c / fps, value = sprite });
            }
            if (keys.Count == 0) continue;
            // Repite el último cuadro al final para que dure lo mismo que los demás.
            keys.Add(new ObjectReferenceKeyframe { time = keys.Count / fps, value = keys[keys.Count - 1].value });

            var anim = new AnimationClip { frameRate = fps, name = $"{baseName}_{clipName}_{DirName(r)}" };
            AnimationUtility.SetObjectReferenceCurve(anim, binding, keys.ToArray());
            var settings = AnimationUtility.GetAnimationClipSettings(anim);
            settings.loopTime = sheet.loop;
            AnimationUtility.SetAnimationClipSettings(anim, settings);
            AssetDatabase.CreateAsset(anim, $"{dir}/{anim.name}.anim");

            var state = machine.AddState(DirName(r));
            state.motion = anim;
            if (r == 0) machine.defaultState = state;
        }
        AssetDatabase.SaveAssets();

        var go = new GameObject(baseName);
        var renderer = go.AddComponent<SpriteRenderer>();
        renderer.sprite = firstSprite;
        go.AddComponent<Animator>().runtimeAnimatorController = controller;
        Undo.RegisterCreatedObjectUndo(go, "Importar hoja de sprites");
        Selection.activeGameObject = go;
        Debug.Log($"3D-claude: {sheet.rows} direcciones x {sheet.columns} cuadros importados desde {pngPath}");
        return go;
    }
}
#endif
