//! sculta-lang: Parsers and transactional evaluators for Sculta's modeling languages.
//!
//! - `pipeline` (`Sculta-Pipe`, default): Declarative pipe notation
//!   (`name = prim(...) | op(...)`) with named keyword arguments and semantic selectors.
//! - `compact` (`Sculta-DSL`): Positional line-oriented notation
//!   (`new f box 4 2 .4` / `sub f cyl .5 1 @ ...`).

mod bare_expr;
pub mod compact;
mod pipe_expr;
pub mod pipeline;

use sculta_core::{Observation, Scene, SceneError};
use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

/// Typed error returned by `eval_script_typed`, eliminating string-sniffing at CLI/server boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LangError {
    InvariantViolation {
        context: String,
        part: String,
        reason: String,
    },
    Message(String),
}

impl LangError {
    pub fn from_scene(context: impl Into<String>, err: SceneError) -> Self {
        let context = context.into();
        match err {
            SceneError::InvariantViolation { part, reason } => Self::InvariantViolation {
                context,
                part,
                reason,
            },
            other => Self::Message(format!("{context}: {other}")),
        }
    }

    pub fn is_invariant_violation(&self) -> bool {
        matches!(self, Self::InvariantViolation { .. })
    }
}

impl fmt::Display for LangError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvariantViolation {
                context,
                part,
                reason,
            } => write!(
                f,
                "{context}: invariant violation on '{part}': {reason} (auto-rolled back)"
            ),
            Self::Message(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for LangError {}

impl From<String> for LangError {
    fn from(s: String) -> Self {
        Self::Message(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Pipe,
    Compact,
}

impl Dialect {
    pub fn parse_name(s: &str) -> Result<Self, String> {
        match s.to_lowercase().as_str() {
            "pipe" | "sculta-pipe" | "a" | "default" => Ok(Self::Pipe),
            "compact" | "dsl" | "sculta-dsl" | "b" => Ok(Self::Compact),
            _ => Err(format!("unknown dialect '{s}' (use 'pipe' or 'compact')")),
        }
    }
}

/// Evaluate a script in the chosen dialect against a Scene, returning a compact Observation.
/// On any error, the Scene is automatically rolled back to its pre-eval state (transactional!).
pub fn eval_script(scene: &mut Scene, dialect: Dialect, src: &str) -> Result<Observation, String> {
    eval_script_typed(scene, dialect, src).map_err(|e| e.to_string())
}

/// Typed variant of [`eval_script`] returning [`LangError`] so callers can distinguish
/// strict invariant violations without substring sniffing.
pub fn eval_script_typed(
    scene: &mut Scene,
    dialect: Dialect,
    src: &str,
) -> Result<Observation, LangError> {
    eval_script_with_unit_typed(scene, dialect, src, None)
}

/// Apply an optional starting unit inside the same undo/rollback boundary as the script.
pub fn eval_script_with_unit(
    scene: &mut Scene,
    dialect: Dialect,
    src: &str,
    unit: Option<sculta_core::Unit>,
) -> Result<Observation, String> {
    eval_script_with_unit_typed(scene, dialect, src, unit).map_err(|e| e.to_string())
}

/// Typed variant of [`eval_script_with_unit`] using `Scene::with_transaction`.
pub fn eval_script_with_unit_typed(
    scene: &mut Scene,
    dialect: Dialect,
    src: &str,
    unit: Option<sculta_core::Unit>,
) -> Result<Observation, LangError> {
    // Ignore a single UTF-8 BOM at the start of either dialect.
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    #[cfg(not(target_arch = "wasm32"))]
    let t0 = Instant::now();
    let prev = scene.invariants_map();
    scene.with_transaction(|sc| {
        if let Some(unit) = unit {
            sc.unit = unit;
        }
        sc.require_unperturbed_session()
            .map_err(|e| LangError::from_scene("eval", e))?;
        sc.take_notes();
        sc.take_warnings();
        let (_, events) = sculta_core::boolean::with_tool_nudge_report(|| match dialect {
            Dialect::Pipe => pipeline::eval_pipe_inner(sc, src),
            Dialect::Compact => compact::eval_compact_inner(sc, src).map_err(|e| {
                if is_invariant_violation_err(&e) {
                    LangError::InvariantViolation {
                        context: String::new(),
                        part: String::new(),
                        reason: e,
                    }
                } else {
                    LangError::Message(e)
                }
            }),
        })?;
        sc.accept_boolean_nudges("eval: nested Boolean", "scene", &events)
            .map_err(|e| LangError::from_scene("eval", e))?;
        Ok::<(), LangError>(())
    })?;
    #[cfg(not(target_arch = "wasm32"))]
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    #[cfg(target_arch = "wasm32")]
    let ms = 0.0;
    let obs = scene.observe(ms, Some(&prev));
    scene.take_notes();
    scene.take_warnings();
    Ok(obs)
}

/// Returns true when an `eval_script` error string originated from a strict manifold/invariant
/// violation (`SceneError::InvariantViolation`), so CLIs can exit with the documented code `3`.
pub fn is_invariant_violation_err(err: &str) -> bool {
    err.contains("invariant violation on '")
}

/// Formal GBNF grammar for zero-syntax-error constrained decoding (llama.cpp / XGrammar / vLLM).
pub const SPEC_PIPE_GBNF: &str = include_str!("../../../grammar/sculta_pipe.gbnf");

/// Concise reference for Sculta-Pipe (~485 o200k tokens).
/// Keeps core MCP tool schemas strictly under 800 tokens; advanced topics load on demand via `spec_topic`.
pub const SPEC_PIPE: &str = r#"Sculta-Pipe (Z-up, watertight, default m; scalars persist):
# starts a comment. // is floor division.
name = expr | op (multi-line |; _tmp local; del("name"); def f(a=1)=expr; [e for i in range(n)], [e for i in xs], [e for (x,z) in pairs] (a mesh list pipes as its union; [..]+[..]; add/cut/union([..])); len(list or string), sum(numbers); math +-*/ // % sqrt sin cos tan asin acos atan atan2 abs pi; + joins strings and numbers ("tile_"+i); last exports; pass --scene (CLI) or scene=true (MCP) to export/render ALL parts).
Prims (at=(x,y,z)|[...], z0=Z, rot=(rx,ry,rz)):
box(sx,sy,sz) cyl(r,h,segs=32,axis=z) [6:k*60deg] cone(r0,r1,h,segs=32) sphere(r,segs=32,rings=) icosphere(r,subdiv=1) torus(R,r,segs=32,rings=) pipe(ro,ri,h)
revolve([(r,z),...],segs=32) extrude2d([(x,y),...],z0,z1,holes=) loft([(z,[(x,y),...]),...],t=0) sheet([[(x,y,z),...],...],t=0.02,closed=false) gear(z,m=,h=,bore=)
arc_tube(center=,rx=,rz=,start=-90,end=90,r=) tube([(x,y,z),...],r=) thread(r0,r1,pitch,turns) text3d("T",height=,depth=)
Ops (| or op(m,...); add/cut take at=):
add(b,at=) cut(b,at=) intersect(b) boolean("union"|"difference"|"intersect",b,at=) mirror(x|y|z) array(n,step) radial(n,r=,axis=z) shell(t,open_top=true) subsurf(levels=1,crease=false|deg,render_levels=)
bevel(edges,w,segs=1) [vertical|top_rim|bottom_rim|outer_rim|sharp|seam|between(a,b)|all] extrude(faces,d) inset(faces,amt,depth=0) [top|bottom|sides|all]
move(x,y,z) rot(rx,ry,rz) scale(sx,sy,sz) align(x|y|z,min|center|max,val) on(base) align_z0(z)
mat(name,color=(r,g,b[,a]),metallic=0,roughness=0.5,alpha=1,emissive=(r,g,b),transmission=0,double_sided=false) color(r,g,b[,a]) smooth(angle=35) flat() group(path) inst(p,at=,rot=,group=) units("mm") [m|cm|mm|um|in|ft] clearance(a,b) section(part,z) features(part)
Topics (inspect): deform(solidify,deform) curves(bezier,nurbs,sweep) uv(unwrap,tangents,decimate,vcolor,shader) remesh(remesh,bisect,load) scene(group,inst,decal_anchor,animate,character) game(lightmap_uv,bake_ao,bake_normal,lods,collider,scatter) physics(fracture,simulate)"#;

/// Compact 1-line usage signature for progressive-topic ops, attached inline on errors to save an `inspect(topic=...)` turn.
pub fn op_usage_hint(name: &str) -> Option<&'static str> {
    match name {
        "solidify" => Some("solidify(t, offset=-1.0, open_top=false)"),
        "deform" => Some("deform(\"bend\"|\"twist\"|\"taper\"|\"stretch\", axis=x|y|z, angle=45, factor=0.5, subdivs=0) | deform(\"cast\", shape=sphere|cylinder, factor=0.5, size=, axis=z, at=) | deform(\"smooth\", factor=0.5, repeat=1) | deform(\"displace\", \"rock\", strength=0.05m, mid=0.5, tile=1m, size=256, seed=) | deform(\"curve\", path=[(x,y,z),...], axis=x|y|z) | deform(\"lattice\", corners=[8 pts])"),
        "boolean" => Some("boolean(\"union\"|\"difference\"|\"intersect\", other, at=[(x,y,z),...])"),
        "bezier" => Some("bezier([(x,y,z),...], segs=24)"),
        "nurbs" | "bspline" => Some("nurbs([(x,y,z),...], degree=3, segs=32, weights=)"),
        "sweep" => Some("sweep(profile2d, path3d, scale_end=1.0, twist=0.0, closed=false)"),
        "unwrap" | "uv" => Some("unwrap(angle=45, margin=0.01)"),
        "tangents" => Some("tangents(mode=\"mikk\"|\"radial\", origin=(x,y,z), axis=z)"),
        "decal_anchor" | "anchor" => Some("decal_anchor(name, size=(w,h[,d]), at=(x,y,z), normal=(0,0,1), up=(0,1,0), mode=)"),
        "shader" => Some("shader(\"rock\"|\"graph.json\"|\"{...json...}\", size=512, tile=1m, faces=, name=, seed=, bump=)"),
        "recolor" => Some("recolor(from=\"#rrggbb\"|(r,g,b), to=\"#rrggbb\"|(r,g,b), tol=30)"),
        "retexture" => Some("retexture(\"image.png\"|\"image.jpg\")"),
        "atlas" => Some("atlas(\"palette.png\", color=\"#rrggbb\"|(r,g,b), gradient=true|false|0..1)"),
        "vcolor" | "bake_color" => Some("vcolor(color=(r,g,b), low=, high=, axis=z, sun=(x,y,z), shadow=, ambient=0.35, steps=0, ao=0, faces=, multiply=false)"),
        "decimate" | "lod" => Some("decimate(ratio=0.5, faces=)"),
        "remesh" => Some("remesh(voxel_size=0.0)"),
        "bisect" => Some("bisect(normal=(0,0,1), offset=0.0, clear_inner=false)"),
        "load_scene" => Some("load_scene(\"path.glb\", yup=, frames=)"),
        "load_solid" => Some("load_solid(\"path.glb\", yup=)"),
        "load" | "import" => Some("load(\"path.glb|fbx|obj|stl\", yup=)"),
        "group" => Some("group(\"parent/child\") or group(\"parent/child\", [\"a\", \"b\"])"),
        "animate" => Some("animate(\"part|group/path\", times=[0,1,...], move=[(x,y,z),...], rot=[(rx,ry,rz),...], scale=[s|(sx,sy,sz),...], interp=\"linear\"|\"step\"|\"ease\", clip=) or animate(\"target\", preset=\"spin\"|\"bob\"|\"swing\"|\"pulse\", axis=z, duration=, amount=) or, on a character, animate(\"hero\", presets=\"all\"|[\"idle\",\"walk\",\"run\",\"jump\",\"attack\",\"hit\",\"die\",\"wave\"], duration=, amount=)"),
        "character" => Some("character(\"hero\", kind=\"humanoid\"|\"quadruped\", height=1.8, at=(x,y,z), style=\"blocky\"|\"round\", hair=\"short\"|\"long\"|\"none\"|\"helmet\"|\"wizard\", hair_color=(r,g,b), weapon=\"none\"|\"sword\"|\"axe\"|\"staff\", shield=true, skin=, shirt=, pants=, shoes=, eyes=, metal=, wood=, fur=, nose=) then animate(\"hero\", presets=\"all\")"),
        "rig" => Some("rig(\"hero\", \"character.glb\", at=(x,y,z), turn=deg, size=1 | height=, clips=[\"anims.glb\"]) (no file: empty KayKit Rig_Medium skeleton)"),
        "rig_character" => Some("rig_character(\"hero\", at=, turn=, size=|height=, style=\"blocky\"|\"round\", hair=, hair_color=, weapon=\"none\"|\"sword\"|\"axe\"|\"staff\", shield=true, skin=, shirt=, pants=, shoes=, eyes=, metal=, wood=, fur=, nose=)"),
        "rig_clips" => Some("rig_clips(\"hero\", \"anims.glb\", only=[\"Idle_A\", \"Walking_A\"])"),
        "rig_clip" => Some("rig_clip(\"hero\", presets=\"all\"|[\"dance\",\"clap\",\"bow\",\"nod\",\"shake_head\",\"victory\",\"point\"]) | rig_clip(\"hero\", \"new\", from=\"Walking_A\", speed=1.5, mirror=true, reverse=true, upper=\"clap\") | rig_clip(\"hero\", \"new\", bone=\"head\", times=[0,0.5,1], rot=[(rx,ry,rz),...], move=[(x,y,z),...], base=\"stand\"|\"rest\"|\"<clip>\", interp=\"ease\"|\"linear\")"),
        "rig_attach" => Some("rig_attach(\"hero\", [\"part\", ...], bone=\"hand.r\", frame=\"bone\"|\"rig\")"),
        "rig_paint" => Some("rig_paint(\"hero\", mesh=\"all\", color=(r,g,b), texture=true|false, metallic=, roughness=, hide=false)"),
        "rig_shape" => Some("rig_shape(\"hero\", \"head\", 1.5)"),
        "rig_info" => Some("rig_info(\"hero\")"),
        "cloth" | "tela" => Some("cloth(\"cape\", \"flag\"|\"banner\"|\"cape\"|\"rope\", on=\"hero\", bone=, at=, turn=, width=, height=, radius=, cols=, rows=, detail=3, color=, stripes=[...], texture=\"img.png\", wind=(x,y,z), gust=0.5, stiffness=0.2, damping=0.15, duration=2, clip=\"wind\", offset=, end=, collide=true, run_wind=true, clips=[...])"),
        "jiggle" | "rebote" => Some("jiggle(\"hero\", \"sombrero\", parts=[\"hat\"], bone=, pivot=\"auto\"|\"top\"|(x,y,z), bones=[...], stiffness=0.5, damping=0.3, amount=1, max_angle=50, clips=[...])"),
        "fluid" | "fluido" => Some("fluid(\"agua\", \"stream\"|\"block\"|\"ball\", liquid=\"water\"|\"honey\"|\"lava\"|\"slime\", quality=\"pc\"|\"movil\", at=(x,y,z), velocity=(x,y,z), width=0.12, size=(x,y,z), radius=0.25, emit=1, duration=2.5, particle=, viscosity=, color=, opacity=, floor=0|false, fps=30, detail=1, max_particles=, collide=[\"part\"])"),
        "soft_body" | "blando" => Some("blando(\"gel\", \"caer\"|\"golpe\"|\"temblar\"|[...], quality=\"pc\"|\"movil\", stiffness=0.4, damping=0.15, bounce=0.35, friction=0.6, height=1, velocity=(x,y,z), spin=(x,y,z), push=(x,y,z), amount=1, duration=, fps=30, floor=0|false, resolution=, collide=[\"part\"])"),
        "inst" | "instance" => Some("inst(proto, at=[(x,y,z),...], rot=[(rx,ry,rz),...], scale=, group=, name=)"),
        "lightmap_uv" => Some("lightmap_uv(angle=66, margin=0.02)"),
        "bake_ao" => Some("bake_ao(size=512, samples=64, distance=, with=[\"part\", mesh, ...], uv=0|1)"),
        "bake_normal" | "bake_normals" => Some("bake_normal(high_mesh_or_\"part\", size=1024, cage=)"),
        "lods" => Some("lods(\"part\", [0.5, 0.25])"),
        "collider" => Some("collider(\"part\", \"box\"|\"sphere\"|\"convex\"|\"mesh\", naming=\"unity\"|\"godot\"|\"unreal\", max_verts=64, ratio=0.25, name=)"),
        "fracture" => Some("fracture(\"part\", pieces=12, seed=1, impact=(x,y,z), inside=(r,g,b), name=)"),
        "simulate" => Some("simulate(\"part\"|\"group\"|[...], mode=\"drop\"|\"crumble\"|\"explode\", center=, force=4, duration=3, fps=30, delay=0, bounce=0.25, friction=0.6, gravity=9.81, ground=, colliders=[...], shrink=0, spin=0.5, seed=1, clip=)"),
        "scatter" => Some("scatter(_mesh, on=\"part\", count=50, seed=1, faces=, min_dist=0, align=0..1, spin=true, scale=(min,max), max_slope=deg, sink=0, name=, group=)"),
        _ => None,
    }
}

/// Progressive on-demand domain specs (loaded only when requested).
pub fn spec_topic(topic: &str) -> Result<&'static str, String> {
    match topic.trim().to_lowercase().as_str() {
        "deform" => Ok(
            "Sculta-Pipe // Deform & Solidify:\n\
             - `solidify(t, offset=-1.0, open_top=false)` — true vertex-normal offset shell (safe on concave/curved shapes)\n\
             - `deform(\"bend\"|\"twist\"|\"taper\", axis=x|y|z, angle=45, factor=0.5, subdivs=0)` — auto-subdivides & deforms\n\
             - `deform(\"curve\", path=[(x,y,z),...], axis=x|y|z)` — parallel-transport curve warp (accepts `bezier()`/`nurbs()`)\n\
             - `deform(\"lattice\", corners=[8 Vec3 points in (x,y,z) bit order: 000,100,010,110,001,101,011,111])` — trilinear 3D FFD cage\n\
             - Blender modifiers, same math as Blender: `deform(\"stretch\", axis=z, factor=0.5)` (Simple Deform Stretch), `deform(\"cast\", shape=\"sphere\"|\"cylinder\", factor=0.5, size=auto, axis=z, at=bbox center)`, `deform(\"smooth\", factor=0.5, repeat=1)`, `deform(\"displace\", \"rock\"|\"graph.json\"|\"{json}\", strength=0.05m, mid=0.5, tile=1m, size=256, seed=)` (moves vertices along normals by a shader's height; give it a dense mesh: subsurf/icosphere)\n\
             - `boolean(\"union\"|\"difference\"|\"intersect\", other, at=)` — Blender Boolean names for add/cut/intersect; `other` may be a list\n\
             - `--scene` `.blend` export keeps the last bend/twist/taper/stretch/cast/smooth/displace/boolean steps as live, editable Blender modifiers (origin empties, wireframe cutters in \"Sculta cutters\"); later moves, turns, uniform scales and material/shader/UV ops keep them, other ops apply them"
        ),
        "curves" => Ok(
            "Sculta-Pipe // Curves & Sketch Holes:\n\
             - `bezier([(x,y,z),...], segs=24)` -> returns 3D path list for `tube()`, `sweep()`, `deform(\"curve\")`\n\
             - `nurbs([(x,y,z),...], degree=3, segs=32, weights=)` -> clamped Cox-de Boor NURBS 3D path\n\
             - `extrude2d(outer, z0, z1, holes=[[(x,y),...], ...])` -> watertight extrusion with inner holes (no booleans)\n\
             - `sweep(profile2d, path3d, scale_end=1.0, twist=0.0, closed=false)` -> tapered/twisted 3D rail sweep"
        ),
        "uv" | "normals" => Ok(
            "Sculta-Pipe // Smooth Normals, Tangents & LSCM UVs:\n\
             - `smooth(angle=35, weighted=true)` / `flat()` — auto-smooth & area/angle-weighted normals in GLB\n\
             - Bare `smooth(50)` or bare `flat()` (no part) changes the default for every part that never calls `smooth()`/`flat()`\n\
             - `unwrap(angle=45, margin=0.01)` — pure-Rust LSCM conformal UV unwrap + MaxRects atlas pack into [0,1]^2 (auto-emits MikkTSpace glTF `TANGENT`)\n\
             - `tangents(mode=\"mikk\"|\"radial\", origin=, axis=)` — emit glTF `TANGENT` (`VEC4`); `\"radial\"` infers revolution axis for spun-metal anisotropy\n\
             - `vcolor(color=, low=, high=, axis=z, sun=, shadow=, ambient=0.35, steps=0, ao=0, faces=, multiply=false)` — bake per-corner vertex colors (gradients, directional/toon ramps, base/underside AO) exported as glTF 2.0 `COLOR_0`\n\
             - `decimate(ratio=0.5, faces=)` — Link-Condition QEM LOD reduction keeping WT=ok NM=0\n\
             - `shader(\"rock\"|\"graph.json\"|\"{json}\", size=512, tile=1m, faces=, name=, seed=, bump=)` — bake a procedural node-graph shader (presets: rock wood marble bricks rusty_metal lava stone_tiles grass checker; `sculta shader --reference` lists nodes) to albedo/normal/metallic-roughness/emission PNGs embedded in the GLB material; faces without UVs get box-projected UVs, one repeat per `tile`. Apply it after modeling ops\n\
             - `recolor(from=\"#rrggbb\", to=\"#rrggbb\", tol=30)` — change one colour of a part's textures (a whole palette swatch, keeping its gradient) and plain material colours; the part gets its own image\n\
             - `retexture(\"image.png\")` — swap a part's base-colour image (PNG/JPEG), keeping its UVs (e.g. another palette of a game asset pack)\n\
             - `atlas(\"palette.png\", color=\"#rrggbb\", gradient=true|false|0..1)` — give a part UVs into the swatch of that colour of a palette image, so new geometry matches imported models (KayKit-style packs); booleans keep the UVs"
        ),
        "remesh" => Ok(
            "Sculta-Pipe // Remesh, Bisect & Import:\n\
             - `remesh(voxel_size=0.0)` — Surface Nets voxel remesh (0 = auto diag/28; heals dirty/multi-shell meshes to watertight)\n\
             - `bisect(normal=(0,0,1), offset=0.0, clear_inner=false)` — plane cut with a planar cap unless an existing opening survives\n\
             - `load(\"path.glb|fbx|obj|stl\")` — import external 3D asset (or uploaded key in sculta-server)\n\
             - `features(part)` — compile & cache compact CAD facts (planes, bores/bosses, symmetry, wall thickness)"
        ),
        "scene" => Ok(
            "Sculta-Pipe // Multi-Object Scene Graph, Hierarchy & Instancing:\n\
             - `part = expr | group(\"pavilion/drum\")` or `group(\"pavilion/drum\", [\"a\", \"b\"])` — build nested glTF parents. Both forms accept pivot=\"origin\" (default), \"base\", \"center\" or (x,y,z) in world units. Bounds include all descendants.\n\
             - `inst(proto, at=[(x,y,z),...], rot=[(rx,ry,rz),...], scale=..., group=\"pavilion/grille\", name=\"bar\")` — spawn lightweight instances sharing 1 `Arc<PolyMesh>` prototype (O(1) RAM, 1-line observe summary, shared glTF mesh).\n\
             - `part | decal_anchor(\"label\", size=(w,h[,d]), at=(x,y,z), normal=(0,0,1), up=(0,1,0), mode=\"foil_sticker\")` — attach an OBB decal projection frame (auto-transforms with part & exports in glTF `extras` / `asset.extras.sculta_decals`).\n\
             - For three instances, use `scale=[(sx,sy,sz)]` for a shared scale or `scale=[(s,s,s), ...]` for individual sizes. A flat triple of unequal numbers is ambiguous.\n\
             - Automatic O(V) GLB deduplication also collapses identical/translated/rotated/scaled parts into 1 shared glTF mesh automatically.\n\
             - Engine-ready GLB nodes: bare `pivot(\"base\"|\"center\"|\"origin\")` sets every part's origin (geometry is stored relative to it; world placement unchanged); per part `| pivot(\"base\")` or a hinge point `| pivot((x,y,z))` (set last). A scene that uses part pivots keeps one mesh per part (no deduplication).\n\
             - Pass `scene: true` to MCP `export` (or `--scene` in `sculta eval` / `sculta render` / `sculta draw`) to export ALL named parts & instances together (`.glb`/`.blend` hierarchy, `.obj` `o <name>` groups, multi-`<object>` `.3mf`, multi-solid `.step`, combined `.stl`, and full-scene `.png`/`.svg` previews). Without `--scene`, only the last-modified part exports.\n\
             - `animate(\"windmill/rotor\", preset=\"spin\", axis=y, duration=4)` or `animate(\"chest/lid\", times=[0,1,2], rot=[(0,0,0),(-100,0,0),(0,0,0)], interp=\"ease\", clip=\"open\")` — keyframe a part, instance set or group: move= adds offsets, rot= turns by Euler XYZ degrees about the node origin (set a pivot: `| pivot((x,y,z))` or group(..., pivot=)), scale= multiplies. Presets spin/bob/swing/pulse take axis=, duration= (s) and amount= (turns, distance, degrees, growth). Tracks with the same clip= form one glTF animation (one Blender action); `--scene` .glb/.blend exports carry them. `animate(\"t\", clear=true)` removes a target's tracks.\n\
             - `character(\"hero\", weapon=\"sword\", shield=true)` builds a game character facing -Y: parts plus a bone hierarchy of groups with joint pivots (humanoid: hero/hips, hips/spine, spine/head, spine/arm_l|arm_r/forearm_l|forearm_r, hips/leg_l|leg_r/shin_l|shin_r; quadruped kind=\"quadruped\": body, body/head, body/tail, body/leg_fl|fr|bl|br). Options: height= (default 1.8 m / 0.9 m), at=, style=\"blocky\"|\"round\", hair=\"short\"|\"long\"|\"none\"|\"helmet\"|\"wizard\", hair_color=, weapon=\"none\"|\"sword\"|\"axe\"|\"staff\", shield=, colours skin= shirt= pants= shoes= eyes= metal= wood= fur= nose=. Then `animate(\"hero\", presets=\"all\")` (or preset=\"walk\", presets=[\"idle\",\"run\"]) adds in-place game actions idle, walk, run, jump, attack, hit, die, wave (no wave on a quadruped), one clip each named after the action (Spanish names like caminar work too); clip= renames a single action, duration= and amount= retime and scale it. Every clip keys the same bones so clips switch cleanly in Unity, Godot and Blender. Any group tree with the same bone names (e.g. built by hand) takes the same actions.\n\
             - Skinned characters (KayKit style): `rig(\"hero\", \"Mannequin_Medium.glb\")` loads a .glb with a skin as a skeleton character (no file: the empty KayKit Rig_Medium skeleton, 23 bones root/hips/spine/chest/head/upperarm.l/lowerarm.l/wrist.l/hand.l/handslot.l/upperleg.l/lowerleg.l/foot.l/toes.l and .r); `rig_clips(\"hero\", \"Rig_Medium_General.glb\", only=[...])` adds animations from a .glb on the same skeleton; `rig_clip(\"hero\", presets=\"all\")` adds dance, clap, bow, nod, shake_head, victory, point; `rig_clip(\"hero\", \"fast_run\", from=\"Running_A\", speed=1.5|mirror=true|reverse=true|upper=\"clap\")` derives a clip; `rig_clip(\"hero\", \"look\", bone=\"head\", times=[0,0.6,1.2], rot=[(0,0,0),(0,0,40),(0,0,0)], base=\"stand\"|\"rest\"|\"Idle_A\")` keys bones (degrees XYZ about the character's axes: X its left, Y its back, Z up; repeat per bone); `rig_paint(\"hero\", color=, texture=false, metallic=, roughness=)`, `rig_shape(\"hero\", \"head\", 1.5)`; `rig_character(\"knight\", hair=\"helmet\", weapon=\"sword\", shield=true)` builds a new character from primitives on that skeleton; `rig_attach(\"hero\", [\"hat\"], bone=\"head\", frame=\"bone\"|\"rig\")` binds parts to a bone; `rig_info(\"hero\")`. Export with --scene to .glb (skin, one animation per clip) or .blend (one armature per character, one action per clip).\n\
             - Prefix temporary/helper meshes with `_` (e.g. `_bar = ...`) so they stay local and do not appear in `scene.parts` or `scene: true` exports; remove an existing named part or instance set with `del(\"name\")`."
        ),
        "game" | "games" | "gamedev" | "juegos" => Ok(
            "Sculta-Pipe // Game-ready assets (Unity, Godot, Unreal):\n\
             - `part | lightmap_uv(angle=66, margin=0.02)` — second, non-overlapping UV set exported as glTF `TEXCOORD_1` (Unity `uv2`, the lightmap UVs). A mesh without texture UVs also gets a copy as `TEXCOORD_0`. Topology ops after it drop it, so add it last\n\
             - `part | bake_ao(size=512, samples=64, distance=, with=[\"floor\", _rock], uv=)` — ray-traced ambient occlusion of the part (occluded by itself and by `with=` parts or meshes) into the material's glTF `occlusionTexture`. Default UV set: the texture UVs when they are a clean `unwrap()`, otherwise the lightmap UVs (made on the spot)\n\
             - `low | bake_normal(_high, size=1024, cage=)` — bake a detailed mesh's (or part's) surface onto the low-poly part as a tangent-space normal map (glTF/OpenGL, +Y up), in the same tangents the GLB carries; unwraps first if the part has no UVs. Keep the high mesh as a `_temporary` so it is not exported. Set `mat()`/`shader()` before the bakes: they replace the material and its baked maps\n\
             - `lods(\"rock\", [0.5, 0.25])` — after the part is finished: it becomes rock_LOD0 plus decimated rock_LOD1, rock_LOD2 inside group \"rock\" (the names Unity and Unreal use for LOD groups); UVs and lightmap UVs carry over so baked maps still fit\n\
             - `collider(\"crate\", \"box\"|\"sphere\"|\"convex\"|\"mesh\", naming=\"unity\"|\"godot\"|\"unreal\", max_verts=64, ratio=0.25)` — adds a simple collision part named crate_collider_box (unity), crate-colonly / -convcolonly (Godot import suffixes) or UBX_/USP_/UCX_crate (Unreal). convex = hull capped at max_verts (Unity convex limit 255); mesh = decimated copy for static level geometry\n\
             - `scatter(_pebble, on=\"ground\", faces=\"top\", count=60, seed=4, min_dist=0.5, align=0..1, spin=true, scale=(0.6,1.6), max_slope=25, sink=0.02, name=, group=)` — GPU-instanced copies spread over a part's surface, area-weighted and repeatable per seed\n\
             - `effect(\"slash\"|\"ring\"|\"beam\"|\"cone\"|\"aura\"|\"dome\"|\"tornado\"|\"portal\", radius=1, height=, width=, arc=160, twist=1, segments=, color=(r,g,b), strength=2, fade=0.25, alpha=1, at=, rot=, z0=)` (Spanish `efecto(\"tajo\"|\"onda\"|\"rayo\"|\"cono\"|\"aura\"|\"escudo\"|\"tornado\"|\"portal\")`) — thin VFX mesh: UV u runs along the shape (wraps 0..1 on closed shapes), v across it, vertex alpha fades the edges (`fade=`) and is 0 on the back sheet; material efecto_<name> is emissive, alpha-blended and double-sided. Its pivot is its `at=` point, so animate(...) spins and grows it in place. `examples/efectos/unity` has URP shaders (scrolling noise, dissolve) and a dissolve component\n\
             - `cloth(\"capa\", \"cape\"|\"flag\"|\"banner\"|\"rope\", on=\"hero\", bone=, width=, height=, color=, stripes=[...], texture=, wind=(x,y,z) m/s, gust=0.5, stiffness=0.2, damping=0.15, collide=true, run_wind=true, clips=[...])` (Spanish `tela(\"capa\"|\"bandera\"|\"estandarte\"|\"cuerda\")`) — cloth and ropes simulated once and baked into bones: each particle is a bone, the mesh is skinned to them. With on= it rides a rig()/rig_character() character, is simulated on each of its clips (walk/run clips get head wind) and collides with its body; it re-simulates when clips or parts change. Without on= it is its own character with a looping clip (`at=`, `turn=`, `duration=2`, `clip=\"wind\"`; rope `end=(dx,dy,dz)` holds both ends)\n\
             - `jiggle(\"hero\", \"sombrero\", parts=[\"hat\"], pivot=\"auto\"|\"top\"|\"bottom\"|\"center\"|(x,y,z), stiffness=0.5, damping=0.3, amount=1, max_angle=50, clips=[...])` or `jiggle(\"dragon\", \"cola\", bones=[\"tail1\", \"tail2\"])` (Spanish `rebote`) — spring bones for hats, hair, crests, ears and tails: they lag behind the bone they hang from, overshoot and settle. parts= gives the parts (\"hat\" finds rig_character's \"hero_hat\") a new bone at the pivot, a child of the bone they ride (or bone=); bones= springs existing bones on top of their keys, root to tip. Simulated once per clip and baked into rotation keys (loops close), again whenever clips or parts change; stiffness 0 floppy to 1 tight, damping 0 keeps swinging to 1 settles at once\n\
             - `fluid(\"agua\", \"stream\"|\"block\"|\"ball\", liquid=\"water\"|\"honey\"|\"lava\"|\"slime\", quality=\"pc\"|\"movil\", at=, velocity=(m/s), width=, size=, radius=, emit=, duration=2.5, collide=[\"vaso\"], floor=0|false)` (Spanish `fluido`, kinds chorro/bloque/bola, liquids agua/miel/lava/baba) — a liquid simulated with position-based fluids (gravity, floor, scene parts as obstacles; sizes and speeds in metres) and baked into its own skinned rig with one clip. quality=\"pc\" bakes a smooth surface mesh per frame (each frame on its own bone, Step scale keys show one at a time; up to 6000 particles); quality=\"movil\" bakes one small blob per particle bone (up to 400). One-shot: the clip plays the pour once\n\
             - `soft_body(\"gel\", [\"drop\", \"hit\", \"wobble\"], quality=\"pc\"|\"movil\", stiffness=0..1, damping=0..1, bounce=0..1, height=, velocity=, spin=, push=, amount=, collide=[\"mesa\"])` (Spanish `blando`, motions caer/golpe/temblar) — turns a finished part into a jelly: its inside is filled with particles held together by shape matching, simulated (drop falls from height= metres and bounces once; hit and wobble keep the base stuck and loop) and baked into a rig with the same name, one bone per particle and one clip per motion. pc = about 6 particles along the longest side and 4 weights per vertex; movil = 4 and 2 weights. Material colours carry over; textures and vertex colours don't\n\
             - `examples/juegos/unity/Sculta3DClaudeSetup.cs` (Unity editor menu) turns the _LODn groups into LODGroup components and the _collider_* parts into hidden colliders"
        ),
        "physics" | "fisicas" | "física" | "fisica" | "destruction" => Ok(
            "Sculta-Pipe // Physics baked into animation clips (plays back in any engine, no physics cost at run time):\n\
             - `fracture(\"vase\", pieces=12, seed=1, impact=(x,y,z), inside=(r,g,b))` — splits a closed part into Voronoi pieces vase_00, vase_01, ... in group \"vase\" (Blender Cell Fracture). impact= crowds smaller pieces near a point; inside= colours the new cut faces. Returns the list of piece names\n\
             - `simulate(\"vase\", mode=\"explode\", center=(x,y,z), force=4, duration=3, fps=30, clip=\"break\")` — rigid-body physics on parts, a group (all its parts) or a list, baked as move/rot keys every frame into one clip. mode= drop (fall), crumble (small random nudge) or explode (push from center= at force= m/s). Collides with the floor (ground= height, default the lowest point) and with the boxes of colliders=[\"table\"]; bounce= 0..1, friction=, gravity= m/s², delay= seconds still before moving, spin= random turns/s, shrink= seconds to scale each piece away at the end (debris that disappears), seed=. Each body's pivot moves to its centre of mass. Bodies collide with each other as spheres, so pieces pile up roughly, not exactly"
        ),
        other => Err(format!("unknown spec topic '{other}' (valid: deform, curves, uv, remesh, scene, game, physics)")),
    }
}

/// Concise reference and EBNF for Sculta-DSL (compact positional notation).
pub const SPEC_COMPACT: &str = r#"Sculta-DSL (Z-up, default meters, watertight 3D line DSL; last modified part exports):
# starts a comment.
EBNF:
  stmt := 'new' ID prim | ('add'|'sub'|'int') ID (ID|prim) ['@' x y z (',' x y z)*] | mod | tx
  prim := 'box' sx sy sz [opts] | 'cyl' r h [segs] [ax] [opts] | 'cone' r0 r1 h [segs] [ax] [opts]
        | 'sph' r [opts] | 'ico' r [subdiv] [opts] | 'tor' R r [opts] | 'rev' segs r0,z0 r1,z1 ...
        | 'arc' cx cy cz rx rz a0 a1 r [segs] | 'tube' r x0,y0,z0 ... | 'ext2' z0 z1 x0,y0 ...
  opts := ('@' x y z | 'z0' z | 'ax' x|y|z | 'rot' rx ry rz)*
  mod  := 'bev' ID vertical|top_rim|bottom_rim|outer_rim|sharp|all w [segs]
        | 'shl' ID t [open|closed] | 'ext' ID top|bottom|sides d | 'ins' ID top|bottom a [d]
        | 'subdiv' ID n | 'mov'|'rot'|'scl' ID a b c | 'z0' ID z | 'mir' ID x|y|z
  tx   := 'ckpt' ID | 'rb' ID | 'undo' | 'units' m|cm|mm|um|in|ft
Notes: centered unless `@ x y z` or `z0 z`. `cyl` 6 segs vertices at k*60deg. Open `rev` profiles close to r=0. Repeat the first r,z pair for a ring. `arc` is XZ ellipse (deg)."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unknown_kwargs_and_clamp_warnings() {
        let mut s = Scene::new();
        s.strict_manifold = true;
        // Unknown kwarg rejected
        let err = eval_script(&mut s, Dialect::Pipe, "p = box(1, 1, 1, foo=3)").unwrap_err();
        assert!(err.contains("unknown keyword argument 'foo'"), "err={err}");

        // Typo triggers "did you mean" suggestion
        let err2 = eval_script(&mut s, Dialect::Pipe, "p = box(1, 1, 1, widht=2)").unwrap_err();
        assert!(err2.contains("did you mean 'width'"), "err2={err2}");

        let err3 = eval_script(
            &mut s,
            Dialect::Pipe,
            "p = box(1, 1, 1) | bevel(vertical, 0.1, wdth=0.2)",
        )
        .unwrap_err();
        assert!(err3.contains("did you mean 'width'"), "err3={err3}");

        // Equal counts connect directly, so there is no resampling clamp.
        let obs = eval_script(
            &mut s,
            Dialect::Pipe,
            "p = loft([(0, [(-1,-1),(1,-1),(1,1),(-1,1)]), (2, [(-0.5,-0.5),(0.5,-0.5),(0.5,0.5),(-0.5,0.5)])], segs=200)",
        )
        .unwrap();
        assert!(obs.ok);
        assert!(obs.warnings.is_empty(), "{:?}", obs.warnings);

        // Mixed counts require resampling and must warn about the clamp.
        let obs = eval_script(
            &mut s,
            Dialect::Pipe,
            "p = loft([(0, [(-1,-1),(1,-1),(1,1),(-1,1)]), (2, [(-0.5,-0.5),(0.5,-0.5),(0,0.5)])], segs=200)",
        )
        .unwrap();
        assert!(obs.ok);
        assert!(
            obs.warnings
                .iter()
                .any(|w| w.contains("loft: segs=200 clamped to 128")),
            "expected clamp warning, got {:?}",
            obs.warnings
        );
        assert!(obs.text.contains("WARN:"));
    }

    #[test]
    fn test_units_statement_sets_scene_unit_and_exports() {
        for (dialect, script) in [
            (Dialect::Pipe, "units(\"mm\")\ncase = box(100, 50, 20)"),
            (Dialect::Pipe, "case = box(100, 50, 20)\nunits(unit=\"MM\")"),
            (Dialect::Compact, "units mm\nnew case box 100 50 20"),
        ] {
            let mut s = Scene::new();
            s.strict_manifold = true;
            let obs = eval_script(&mut s, dialect, script).unwrap();
            assert_eq!(s.unit, sculta_core::Unit::Millimeter, "script: {script}");
            assert!(obs.text.contains("unit=mm"), "obs={}", obs.text);
            let mesh = s.merged_mesh(None).unwrap();
            let step = String::from_utf8(s.export_mesh_bytes(&mesh, "step").unwrap()).unwrap();
            assert!(step.contains("SI_UNIT(.MILLI.,.METRE.)"));
            let zip = s.export_mesh_bytes(&mesh, "3mf").unwrap();
            assert!(String::from_utf8_lossy(&zip).contains("<model unit=\"millimeter\""));
        }
    }

    #[test]
    fn test_units_default_and_errors_roll_back() {
        let mut s = Scene::new();
        let obs = eval_script(&mut s, Dialect::Pipe, "p = box(1, 1, 1)").unwrap();
        assert_eq!(s.unit, sculta_core::Unit::Meter);
        assert!(
            !obs.text.contains("unit="),
            "default metre scenes omit the unit= suffix"
        );

        let err = eval_script(&mut s, Dialect::Pipe, "units(\"parsec\")").unwrap_err();
        assert!(err.contains("unknown unit 'parsec'"), "err={err}");
        assert!(eval_script(&mut s, Dialect::Pipe, "units()").is_err());
        assert!(eval_script(&mut s, Dialect::Compact, "units").is_err());

        // A later failure in the same script undoes the unit change too.
        assert!(eval_script(
            &mut s,
            Dialect::Pipe,
            "units(\"in\")\nq = box(1, 1, nope=2)"
        )
        .is_err());
        assert_eq!(s.unit, sculta_core::Unit::Meter);
    }

    #[test]
    fn test_multi_segment_general_and_seam_bevel() {
        let mut s = Scene::new();
        s.strict_manifold = true;
        let obs1 = eval_script(
            &mut s,
            Dialect::Pipe,
            "a = box(2, 2, 2) | bevel(all, 0.3, segs=1)",
        )
        .unwrap();
        assert!(obs1.ok);
        let f1 = s.get_part("a").unwrap().faces.len();

        let obs4 = eval_script(
            &mut s,
            Dialect::Pipe,
            "b = box(2, 2, 2) | bevel(all, 0.3, segs=4)\n\
             d = box(3, 3, 2) | bevel(between(top, sides), 0.2, segs=3)",
        )
        .unwrap();
        assert!(obs4.ok, "{}", obs4.text);
        assert!(
            obs4.warnings.is_empty(),
            "unexpected warnings: {:?}",
            obs4.warnings
        );
        assert!(s.get_part("b").unwrap().faces.len() > f1 * 4);

        let obs_seam = eval_script(
            &mut s,
            Dialect::Pipe,
            "c = box(4, 4, 1) | cut(cyl(0.8, 3)) | bevel(seam, 0.12, segs=3)",
        )
        .unwrap();
        assert!(obs_seam.ok, "{}", obs_seam.text);
        assert!(
            !obs_seam
                .warnings
                .iter()
                .any(|w| w.contains("fell back to 1-segment")),
            "seam bevel should emit multi-segment fillet, got {:?}",
            obs_seam.warnings
        );

        // segs > 8 still emits clamp warning cleanly
        let obs_clamp = eval_script(
            &mut s,
            Dialect::Pipe,
            "e = box(2, 2, 2) | bevel(all, 0.3, segs=12)",
        )
        .unwrap();
        assert!(
            obs_clamp
                .warnings
                .iter()
                .any(|w| w.contains("clamped to 8")),
            "expected segs clamp warning, got {:?}",
            obs_clamp.warnings
        );
    }

    #[test]
    fn test_deform_curve_positional_axis() {
        let mut s = Scene::new();
        s.strict_manifold = true;
        let obs = eval_script(
            &mut s,
            Dialect::Pipe,
            "p = box(2, 0.4, 0.4) | deform(\"curve\", [(0,0,0), (1,0.3,0), (2,0,0)], \"x\")",
        )
        .unwrap();
        assert!(obs.ok, "{}", obs.text);
        let p = s.get_part("p").unwrap();
        let bb = p.aabb();
        assert!(
            bb.max.y > 0.35,
            "expected X-axis curve warp to displace in Y, got bbox={bb:?}"
        );
    }

    #[test]
    fn test_features_query_in_pipe() {
        let mut s = Scene::new();
        s.strict_manifold = true;
        let obs = eval_script(
            &mut s,
            Dialect::Pipe,
            "units(\"mm\")\n\
             plate = box(40, 20, 4) | cut(cyl(5, 10))\n\
             n = features(plate)\n",
        )
        .unwrap();
        assert!(obs.ok, "{}", obs.text);
        assert!(obs.text.contains("features(plate):"), "{}", obs.text);
        assert!(obs.text.contains("planes(6):"), "{}", obs.text);
        assert!(obs.text.contains("cylinders(1):"), "{}", obs.text);
        assert!(obs.text.contains("bore axis=+z r=5.000"), "{}", obs.text);
        assert!(obs.text.contains("unit=mm"), "{}", obs.text);
        assert_eq!(s.get_scalar("n"), Some(7.0));
    }

    #[test]
    fn test_topic_usage_hints_on_error_and_spec_discovery() {
        for op in [
            "solidify", "deform", "bezier", "nurbs", "sweep", "unwrap", "decimate", "remesh",
            "bisect", "load",
        ] {
            assert!(
                SPEC_PIPE.contains(op),
                "SPEC_PIPE should advertise topic op '{op}'"
            );
        }
        let mut s = Scene::new();
        s.strict_manifold = true;

        let e_solidify =
            eval_script(&mut s, Dialect::Pipe, "a = box(1,1,1) | solidify()").unwrap_err();
        assert!(
            e_solidify.contains("(usage: solidify(t, offset=-1.0, open_top=false))"),
            "{e_solidify}"
        );

        let e_deform = eval_script(&mut s, Dialect::Pipe, "a = box(1,1,1) | deform()").unwrap_err();
        assert!(e_deform.contains("(usage: deform("), "{e_deform}");

        let e_sweep = eval_script(&mut s, Dialect::Pipe, "a = sweep()").unwrap_err();
        assert!(
            e_sweep.contains("(usage: sweep(profile2d, path3d"),
            "{e_sweep}"
        );

        let e_bisect =
            eval_script(&mut s, Dialect::Pipe, "a = box(1,1,1) | bisect(normal=123)").unwrap_err();
        assert!(
            e_bisect.contains("(usage: bisect(normal=(0,0,1), offset=0.0, clear_inner=false))"),
            "{e_bisect}"
        );

        let e_load = eval_script(&mut s, Dialect::Pipe, "a = load()").unwrap_err();
        assert!(
            e_load.contains("(usage: load(\"path.glb|fbx|obj|stl\", yup=))"),
            "{e_load}"
        );
    }
}
