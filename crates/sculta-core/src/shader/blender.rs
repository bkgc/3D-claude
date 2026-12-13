//! Blender hand-off: a Python script that rebuilds Sculta shader graphs as editable Blender
//! shader nodes (Noise, Voronoi, Wave, Color Ramp, Math, Mix ... into a Principled BSDF).
//!
//! * [`rebuild_script`] rebuilds every material of an imported Sculta `.glb` (they carry their
//!   graph in the glTF material `extras.sculta_shader`, which Blender keeps as a custom property).
//! * [`material_script`] embeds one graph; running it creates that material in Blender.
//!
//! Blender's noise functions are not Sculta's, so the rebuilt nodes give the same kind of
//! pattern with the same settings, not a pixel-identical copy of the baked textures (those stay
//! in the material, in a frame, for reference).

use super::Shader;

const TEMPLATE: &str = include_str!("blender_nodes.py");

fn py_str(s: &str) -> String {
    // A JSON string literal is also a valid Python string literal.
    serde_json::Value::from(s).to_string()
}

fn fill(graph: Option<&str>, tile: f32) -> String {
    let defaults = super::nodes::defaults_json().to_string();
    let graph = match graph {
        Some(g) => format!("json.loads({})", py_str(g)),
        None => "None".to_string(),
    };
    let tile = if tile.is_finite() && tile > 0.0 {
        tile
    } else {
        1.0
    };
    TEMPLATE
        .replace("__SCULTA_NODE_DEFAULTS__", &py_str(&defaults))
        .replace(
            "__SCULTA_BUMP_SCALE__",
            &format!("{:?}", f64::from(super::BUMP_SCALE)),
        )
        .replace("__SCULTA_TILE__", &format!("{:?}", f64::from(tile)))
        .replace("__SCULTA_GRAPH__", &graph)
}

/// The script that rebuilds, as editable nodes, every material of an imported Sculta `.glb`.
pub fn rebuild_script() -> String {
    fill(None, 1.0)
}

/// The script that creates the material of one shader graph (`json`) in Blender and puts it on
/// the selected meshes. `tile` is the metres per texture repeat (sets the bump distance).
pub fn material_script(json: &str, tile: f32) -> Result<String, String> {
    Shader::parse(json)?;
    Ok(fill(Some(json), tile))
}
