// Anima la disolución de un objeto que usa los shaders "3D-claude/Disolucion" o "3D-claude/Efecto".
// Ponlo en el objeto (o en el padre de un personaje) y llama a Disolver() al morir, o a Aparecer()
// al invocarlo. Usa un MaterialPropertyBlock, así cada copia se disuelve por su cuenta sin crear
// materiales nuevos.
using System.Collections;
using UnityEngine;

public class Sculta3DClaudeDisolver : MonoBehaviour
{
    [Tooltip("Segundos que tarda en disolverse o en aparecer.")]
    public float duracion = 1.2f;

    [Tooltip("Aparece disolviéndose al revés cuando empieza la escena.")]
    public bool aparecerAlIniciar = false;

    [Tooltip("Destruye el objeto cuando termina de disolverse.")]
    public bool destruirAlTerminar = true;

    static readonly int Disolucion = Shader.PropertyToID("_Disolucion");

    Renderer[] renderers;
    MaterialPropertyBlock bloque;

    void Awake()
    {
        renderers = GetComponentsInChildren<Renderer>();
        bloque = new MaterialPropertyBlock();
    }

    void Start()
    {
        if (aparecerAlIniciar)
        {
            Aparecer();
        }
    }

    /// Desaparece con el borde encendido.
    public void Disolver()
    {
        StopAllCoroutines();
        StartCoroutine(Animar(0f, 1f, destruirAlTerminar));
    }

    /// Aparece desde la nada.
    public void Aparecer()
    {
        StopAllCoroutines();
        Fijar(1f);
        StartCoroutine(Animar(1f, 0f, false));
    }

    /// Pone la disolución en un valor de 0 (entero) a 1 (desaparecido).
    public void Fijar(float valor)
    {
        foreach (var r in renderers)
        {
            if (r == null) continue;
            r.GetPropertyBlock(bloque);
            bloque.SetFloat(Disolucion, valor);
            r.SetPropertyBlock(bloque);
        }
    }

    IEnumerator Animar(float desde, float hasta, bool destruir)
    {
        float t = 0f;
        while (t < duracion)
        {
            t += Time.deltaTime;
            Fijar(Mathf.Lerp(desde, hasta, Mathf.SmoothStep(0f, 1f, t / duracion)));
            yield return null;
        }
        Fijar(hasta);
        if (destruir)
        {
            Destroy(gameObject);
        }
    }
}
