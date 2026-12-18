// Menú de editor que cambia los materiales de un .glb importado por los shaders de 3D-claude.
// Selecciona el objeto en la escena (o un prefab) y elige:
//   3D-claude > Usar shader de efectos en la selección
//       para las mallas de effect(): sus materiales se llaman "efecto_tajo", "efecto_onda"...
//   3D-claude > Usar shader de disolución en la selección
//       para cualquier personaje u objeto que deba desaparecer con un borde encendido.
// Los materiales nuevos quedan en Assets/3D-claude/Efectos y se pueden ajustar ahí.
using System.IO;
using UnityEditor;
using UnityEngine;

public static class Sculta3DClaudeEfectosEditor
{
    const string Carpeta = "Assets/3D-claude/Efectos";

    [MenuItem("3D-claude/Usar shader de efectos en la selección")]
    static void UsarEfecto()
    {
        Cambiar("3D-claude/Efecto", soloEfectos: true);
    }

    [MenuItem("3D-claude/Usar shader de disolución en la selección")]
    static void UsarDisolucion()
    {
        Cambiar("3D-claude/Disolucion", soloEfectos: false);
    }

    static void Cambiar(string nombreShader, bool soloEfectos)
    {
        var shader = Shader.Find(nombreShader);
        if (shader == null)
        {
            EditorUtility.DisplayDialog("3D-claude", "No encuentro el shader \"" + nombreShader + "\". Copia los .shader de examples/efectos/unity a tu proyecto (URP).", "Aceptar");
            return;
        }
        Directory.CreateDirectory(Carpeta);
        int cambiados = 0;
        foreach (var go in Selection.gameObjects)
        {
            foreach (var r in go.GetComponentsInChildren<Renderer>(true))
            {
                var mats = r.sharedMaterials;
                bool algo = false;
                for (int i = 0; i < mats.Length; i++)
                {
                    var viejo = mats[i];
                    if (viejo == null || viejo.shader == shader) continue;
                    bool esEfecto = viejo.name.StartsWith("efecto_");
                    if (soloEfectos && !esEfecto) continue;
                    mats[i] = Crear(viejo, shader, esEfecto);
                    algo = true;
                    cambiados++;
                }
                if (algo)
                {
                    Undo.RecordObject(r, "Shaders de 3D-claude");
                    r.sharedMaterials = mats;
                }
            }
        }
        AssetDatabase.SaveAssets();
        Debug.Log("3D-claude: " + cambiados + " materiales cambiados a " + nombreShader + " (en " + Carpeta + ").");
    }

    static Material Crear(Material viejo, Shader shader, bool esEfecto)
    {
        string nombre = viejo.name.Replace(" (Instance)", "");
        string ruta = Carpeta + "/" + nombre + "_" + shader.name.Replace("3D-claude/", "") + ".mat";
        var mat = AssetDatabase.LoadAssetAtPath<Material>(ruta);
        if (mat == null)
        {
            mat = new Material(shader);
            AssetDatabase.CreateAsset(mat, ruta);
        }
        mat.shader = shader;
        Color baseColor = ColorDe(viejo, Color.white, "baseColorFactor", "_BaseColor", "_Color");
        Texture tex = TexturaDe(viejo, "baseColorTexture", "_BaseMap", "_MainTex");
        if (esEfecto)
        {
            // El brillo de effect() viene en el color emisivo; si no hay, se usa el color base.
            Color emisivo = ColorDe(viejo, Color.black, "emissiveFactor", "_EmissionColor");
            Color c = emisivo.maxColorComponent > 0.001f ? emisivo : baseColor;
            float maximo = Mathf.Max(c.maxColorComponent, 0.001f);
            mat.SetColor("_BaseColor", new Color(c.r / maximo, c.g / maximo, c.b / maximo, baseColor.a));
            mat.SetFloat("_Intensidad", 2f);
        }
        else
        {
            mat.SetColor("_BaseColor", baseColor);
            if (tex != null) mat.SetTexture("_BaseMap", tex);
        }
        EditorUtility.SetDirty(mat);
        return mat;
    }

    static Color ColorDe(Material m, Color porDefecto, params string[] nombres)
    {
        foreach (var n in nombres)
        {
            if (m.HasProperty(n)) return m.GetColor(n);
        }
        return porDefecto;
    }

    static Texture TexturaDe(Material m, params string[] nombres)
    {
        foreach (var n in nombres)
        {
            if (m.HasProperty(n) && m.GetTexture(n) != null) return m.GetTexture(n);
        }
        return null;
    }
}
