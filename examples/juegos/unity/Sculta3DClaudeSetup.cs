// Prepara en Unity los modelos exportados por 3D-claude (Sculta) para juegos.
//
// Copia este archivo a una carpeta "Editor" de tu proyecto (por ejemplo Assets/Editor/).
// Luego arrastra el .glb (con glTFast) o el .blend/.fbx a la escena, selecciónalo y usa el menú
// Tools > 3D-claude > Preparar LODs y colisiones.
//
// Qué hace:
// - Un objeto con hijos nombre_LOD0, nombre_LOD1, ... recibe un LODGroup con esos niveles.
// - Un objeto nombre_collider_box|sphere|convex|mesh recibe el Collider de ese tipo y deja de
//   dibujarse (su MeshRenderer se apaga).
// - Los objetos cuyo mesh trae UV de lightmap (TEXCOORD_1, uv2) se marcan como estáticos para
//   la iluminación global, así Unity los usa al hornear lightmaps sin generar otras UV.
#if UNITY_EDITOR
using System.Collections.Generic;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEngine;
using UnityEngine.Rendering;

public static class Sculta3DClaudeSetup
{
    static readonly Regex LodName = new Regex(@"^(.+)_LOD(\d+)$");
    static readonly Regex ColliderName = new Regex(@"^(.+)_collider_(box|sphere|convex|mesh)$");

    [MenuItem("Tools/3D-claude/Preparar LODs y colisiones")]
    static void Run()
    {
        GameObject[] roots = Selection.gameObjects;
        if (roots.Length == 0)
        {
            EditorUtility.DisplayDialog("3D-claude", "Selecciona en la escena el modelo importado.", "OK");
            return;
        }
        int lods = 0, colliders = 0, statics = 0;
        foreach (GameObject root in roots)
        {
            foreach (Transform t in root.GetComponentsInChildren<Transform>(true))
            {
                if (SetupLods(t)) lods++;
                if (SetupCollider(t)) colliders++;
                if (MarkLightmapStatic(t)) statics++;
            }
        }
        Debug.Log($"3D-claude: {lods} LODGroup, {colliders} colisiones y {statics} objetos estáticos para lightmaps.");
    }

    [MenuItem("Tools/3D-claude/Preparar LODs y colisiones", true)]
    static bool RunValidate() => Selection.gameObjects.Length > 0;

    static bool SetupLods(Transform parent)
    {
        var levels = new SortedDictionary<int, List<Renderer>>();
        foreach (Transform child in parent)
        {
            Match m = LodName.Match(child.name);
            if (!m.Success) continue;
            int level = int.Parse(m.Groups[2].Value);
            if (!levels.TryGetValue(level, out List<Renderer> list))
            {
                list = new List<Renderer>();
                levels[level] = list;
            }
            list.AddRange(child.GetComponentsInChildren<Renderer>(true));
        }
        if (levels.Count < 2) return false;

        LODGroup group = parent.GetComponent<LODGroup>();
        if (group == null) group = Undo.AddComponent<LODGroup>(parent.gameObject);
        else Undo.RecordObject(group, "3D-claude LODs");

        var lods = new LOD[levels.Count];
        int i = 0;
        float previous = 1f;
        foreach (KeyValuePair<int, List<Renderer>> kv in levels)
        {
            // LOD0 hasta el 60 % de la pantalla, cada nivel la mitad, y el último se oculta al 2 %.
            float height = i == levels.Count - 1 ? 0.02f : 0.6f * Mathf.Pow(0.5f, i);
            height = Mathf.Min(height, previous * 0.9f);
            lods[i] = new LOD(height, kv.Value.ToArray());
            previous = height;
            i++;
        }
        group.SetLODs(lods);
        group.RecalculateBounds();
        return true;
    }

    static bool SetupCollider(Transform t)
    {
        Match m = ColliderName.Match(t.name);
        if (!m.Success) return false;
        MeshFilter filter = t.GetComponent<MeshFilter>();
        if (filter == null || filter.sharedMesh == null) return false;
        Mesh mesh = filter.sharedMesh;
        GameObject go = t.gameObject;
        switch (m.Groups[2].Value)
        {
            case "box":
            {
                BoxCollider box = GetOrAdd<BoxCollider>(go);
                box.center = mesh.bounds.center;
                box.size = mesh.bounds.size;
                break;
            }
            case "sphere":
            {
                SphereCollider sphere = GetOrAdd<SphereCollider>(go);
                Vector3 e = mesh.bounds.extents;
                sphere.center = mesh.bounds.center;
                sphere.radius = Mathf.Max(e.x, Mathf.Max(e.y, e.z));
                break;
            }
            case "convex":
            {
                MeshCollider hull = GetOrAdd<MeshCollider>(go);
                hull.sharedMesh = mesh;
                hull.convex = true;
                break;
            }
            default:
            {
                MeshCollider level = GetOrAdd<MeshCollider>(go);
                level.sharedMesh = mesh;
                level.convex = false;
                break;
            }
        }
        MeshRenderer renderer = t.GetComponent<MeshRenderer>();
        if (renderer != null)
        {
            Undo.RecordObject(renderer, "3D-claude collider");
            renderer.enabled = false;
        }
        return true;
    }

    static bool MarkLightmapStatic(Transform t)
    {
        MeshFilter filter = t.GetComponent<MeshFilter>();
        if (filter == null || filter.sharedMesh == null) return false;
        if (ColliderName.IsMatch(t.name)) return false;
        if (!filter.sharedMesh.HasVertexAttribute(VertexAttribute.TexCoord1)) return false;
        StaticEditorFlags flags = GameObjectUtility.GetStaticEditorFlags(t.gameObject);
        if ((flags & StaticEditorFlags.ContributeGI) != 0) return false;
        Undo.RecordObject(t.gameObject, "3D-claude static");
        GameObjectUtility.SetStaticEditorFlags(t.gameObject, flags | StaticEditorFlags.ContributeGI);
        return true;
    }

    static T GetOrAdd<T>(GameObject go) where T : Component
    {
        T c = go.GetComponent<T>();
        if (c != null)
        {
            Undo.RecordObject(c, "3D-claude collider");
            return c;
        }
        return Undo.AddComponent<T>(go);
    }
}
#endif
