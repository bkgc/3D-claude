//! Binary FBX (7.x) reader.
//!
//! An FBX file is turned into an in-memory glTF binary (`.glb`) and then read by the same
//! importer as `.glb` files, so `load`, `load_scene` and `load_solid` treat both formats alike.
//! What is kept: mesh geometry with each model's full transform chain (translation, rotation
//! with its order, pivots, offsets, pre- and post-rotation, scaling and the geometric transform),
//! the model hierarchy and names, the first UV set, material colours, opacity and emission, and
//! the diffuse texture (embedded in the file or found next to it). Axes and units come from the
//! file's `GlobalSettings` and end up as glTF's metres with Y up. Animation, skinning, normals
//! and cameras are not kept and are reported instead.

use std::collections::HashMap;

/// Most bytes any one compressed array may expand to, and the total for one file.
const MAX_ARRAY_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 256 * 1024 * 1024;
const MAX_NODES: usize = 2_000_000;

#[derive(Clone, Debug)]
enum Prop {
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Floats(Vec<f64>),
    Ints(Vec<i64>),
}

impl Prop {
    fn as_i64(&self) -> Option<i64> {
        match self {
            Prop::Int(v) => Some(*v),
            Prop::Float(v) => Some(*v as i64),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Prop::Int(v) => Some(*v as f64),
            Prop::Float(v) => Some(*v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Prop::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct Node {
    name: String,
    props: Vec<Prop>,
    children: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    fn floats(&self, name: &str) -> Option<&[f64]> {
        match self.child(name)?.props.first()? {
            Prop::Floats(v) => Some(v),
            _ => None,
        }
    }

    fn ints(&self, name: &str) -> Option<&[i64]> {
        match self.child(name)?.props.first()? {
            Prop::Ints(v) => Some(v),
            _ => None,
        }
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.child(name)?.props.first()?.as_str()
    }

    /// The `Properties70` (or older `Properties60`) entries by name, values after the 4 headers.
    fn properties(&self) -> HashMap<&str, &[Prop]> {
        let mut out = HashMap::new();
        for block in ["Properties70", "Properties60"] {
            if let Some(p) = self.child(block) {
                for entry in p.children.iter().filter(|e| e.name == "P" || e.name == "Property") {
                    if let Some(name) = entry.props.first().and_then(Prop::as_str) {
                        let skip = if entry.name == "P" { 4 } else { 3 };
                        out.insert(name, entry.props.get(skip..).unwrap_or(&[]));
                    }
                }
            }
        }
        out
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    wide: bool,
    nodes: usize,
    inflated: usize,
}

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or("FBX file is truncated")?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let b = self.bytes(8)?;
        Ok(u64::from_le_bytes(b.try_into().expect("8 bytes")))
    }

    fn offset(&mut self) -> Result<u64, String> {
        if self.wide { self.u64() } else { self.u32().map(u64::from) }
    }

    fn node(&mut self, depth: usize) -> Result<Option<Node>, String> {
        if depth > 64 {
            return Err("FBX nodes are nested more than 64 deep".into());
        }
        let end = self.offset()?;
        let nprops = self.offset()?;
        let _list_len = self.offset()?;
        let name_len = usize::from(self.u8()?);
        if end == 0 {
            return Ok(None);
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err("FBX file has too many nodes".into());
        }
        let end = usize::try_from(end).map_err(|_| "FBX node offset overflow")?;
        if end > self.data.len() || end < self.pos {
            return Err("FBX node offset is out of bounds".into());
        }
        let name = String::from_utf8_lossy(self.bytes(name_len)?).into_owned();
        let mut props = Vec::new();
        for _ in 0..nprops {
            if self.pos >= end {
                return Err("FBX property list runs past its node".into());
            }
            props.push(self.prop()?);
        }
        let mut children = Vec::new();
        while self.pos < end {
            match self.node(depth + 1)? {
                Some(child) => children.push(child),
                None => break,
            }
        }
        self.pos = end;
        Ok(Some(Node { name, props, children }))
    }

    fn prop(&mut self) -> Result<Prop, String> {
        let kind = self.u8()?;
        Ok(match kind {
            b'Y' => {
                let b = self.bytes(2)?;
                Prop::Int(i64::from(i16::from_le_bytes([b[0], b[1]])))
            }
            b'C' => Prop::Int(i64::from(self.u8()?)),
            b'I' => Prop::Int(i64::from(self.u32()? as i32)),
            b'L' => Prop::Int(self.u64()? as i64),
            b'F' => Prop::Float(f64::from(f32::from_bits(self.u32()?))),
            b'D' => Prop::Float(f64::from_bits(self.u64()?)),
            b'S' | b'R' => {
                let n = self.u32()? as usize;
                let b = self.bytes(n)?.to_vec();
                if kind == b'S' {
                    Prop::Str(String::from_utf8_lossy(&b).into_owned())
                } else {
                    Prop::Bytes(b)
                }
            }
            b'f' | b'd' | b'l' | b'i' | b'b' => {
                let count = self.u32()? as usize;
                let encoding = self.u32()?;
                let stored = self.u32()? as usize;
                let elem = match kind {
                    b'd' | b'l' => 8,
                    b'f' | b'i' => 4,
                    _ => 1,
                };
                let raw_len = count.checked_mul(elem).filter(|&n| n <= MAX_ARRAY_BYTES)
                    .ok_or("FBX array is too large")?;
                if encoding == 1 {
                    self.inflated += raw_len;
                    if self.inflated > MAX_TOTAL_BYTES {
                        return Err("FBX arrays expand past the import budget".into());
                    }
                }
                let body = self.bytes(stored)?;
                let raw = match encoding {
                    0 => body.to_vec(),
                    1 => {
                        crate::inflate::zlib_decompress(body, raw_len)?
                    }
                    e => return Err(format!("FBX array encoding {e} is not supported")),
                };
                if raw.len() < raw_len {
                    return Err("FBX array is shorter than its count".into());
                }
                let chunks = raw[..raw_len].chunks_exact(elem);
                match kind {
                    b'f' => Prop::Floats(chunks.map(|c| f64::from(f32::from_le_bytes(c.try_into().expect("4")))).collect()),
                    b'd' => Prop::Floats(chunks.map(|c| f64::from_le_bytes(c.try_into().expect("8"))).collect()),
                    b'l' => Prop::Ints(chunks.map(|c| i64::from_le_bytes(c.try_into().expect("8"))).collect()),
                    b'i' => Prop::Ints(chunks.map(|c| i64::from(i32::from_le_bytes(c.try_into().expect("4")))).collect()),
                    _ => Prop::Ints(chunks.map(|c| i64::from(c[0])).collect()),
                }
            }
            other => return Err(format!("FBX property type '{}' is not known", other as char)),
        })
    }
}

/// True when `bytes` starts like a binary FBX file.
pub fn is_binary_fbx(bytes: &[u8]) -> bool {
    bytes.starts_with(b"Kaydara FBX Binary  \0")
}

fn parse(bytes: &[u8]) -> Result<Vec<Node>, String> {
    if !is_binary_fbx(bytes) {
        if bytes.starts_with(b"; FBX") || bytes.windows(9).take(4096).any(|w| w == b"FBXHeader") {
            return Err("ASCII FBX is not supported; export the model as binary FBX (or .glb) and load that".into());
        }
        return Err("not a binary FBX file".into());
    }
    if bytes.len() < 27 {
        return Err("FBX file is truncated".into());
    }
    let version = u32::from_le_bytes([bytes[23], bytes[24], bytes[25], bytes[26]]);
    if version < 7000 {
        return Err(format!("FBX version {version} is too old; re-export as FBX 7.x (2011 or newer)"));
    }
    let mut r = Reader { data: bytes, pos: 27, wide: version >= 7500, nodes: 0, inflated: 0 };
    let mut top = Vec::new();
    while r.pos + 13 <= bytes.len() {
        match r.node(0)? {
            Some(n) => top.push(n),
            None => break,
        }
    }
    Ok(top)
}

type M4 = [[f64; 4]; 4];

fn ident() -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    m
}

fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            m[r][c] = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    m
}

fn translate(t: [f64; 3]) -> M4 {
    let mut m = ident();
    for i in 0..3 {
        m[i][3] = t[i];
    }
    m
}

fn scale(s: [f64; 3]) -> M4 {
    let mut m = ident();
    for i in 0..3 {
        m[i][i] = s[i];
    }
    m
}

fn axis_rot(axis: usize, deg: f64) -> M4 {
    let (s, c) = deg.to_radians().sin_cos();
    let mut m = ident();
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    m[a][a] = c;
    m[a][b] = -s;
    m[b][a] = s;
    m[b][b] = c;
    m
}

/// Euler rotation in degrees; `order` is FBX's `RotationOrder` (0 = XYZ: X applied first).
fn euler(r: [f64; 3], order: i64) -> M4 {
    let seq: [usize; 3] = match order {
        1 => [0, 2, 1],
        2 => [1, 2, 0],
        3 => [1, 0, 2],
        4 => [2, 0, 1],
        5 => [2, 1, 0],
        _ => [0, 1, 2],
    };
    seq.iter().fold(ident(), |acc, &axis| mul(&axis_rot(axis, r[axis]), &acc))
}

fn transpose3(m: &M4) -> M4 {
    let mut t = ident();
    for r in 0..3 {
        for c in 0..3 {
            t[r][c] = m[c][r];
        }
    }
    t
}

fn det3(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

fn vec3(props: &HashMap<&str, &[Prop]>, key: &str, default: f64) -> [f64; 3] {
    props.get(key).map_or([default; 3], |v| [0, 1, 2].map(|i| v.get(i).and_then(Prop::as_f64).unwrap_or(default)))
}

/// The model's local transform: `T * Roff * Rp * Rpre * R * Rpost⁻¹ * Rp⁻¹ * Soff * Sp * S * Sp⁻¹`.
fn local_matrix(props: &HashMap<&str, &[Prop]>) -> M4 {
    let neg = |v: [f64; 3]| v.map(|x| -x);
    let order = props.get("RotationOrder").and_then(|v| v.first()).and_then(Prop::as_i64).unwrap_or(0);
    let rp = vec3(props, "RotationPivot", 0.0);
    let sp = vec3(props, "ScalingPivot", 0.0);
    let chain = [
        translate(vec3(props, "Lcl Translation", 0.0)),
        translate(vec3(props, "RotationOffset", 0.0)),
        translate(rp),
        euler(vec3(props, "PreRotation", 0.0), 0),
        euler(vec3(props, "Lcl Rotation", 0.0), order),
        transpose3(&euler(vec3(props, "PostRotation", 0.0), 0)),
        translate(neg(rp)),
        translate(vec3(props, "ScalingOffset", 0.0)),
        translate(sp),
        scale(vec3(props, "Lcl Scaling", 1.0)),
        translate(neg(sp)),
    ];
    chain.iter().fold(ident(), |acc, m| mul(&acc, m))
}

fn geometric_matrix(props: &HashMap<&str, &[Prop]>) -> M4 {
    let t = translate(vec3(props, "GeometricTranslation", 0.0));
    let r = euler(vec3(props, "GeometricRotation", 0.0), 0);
    let s = scale(vec3(props, "GeometricScaling", 1.0));
    mul(&mul(&t, &r), &s)
}

/// Object name without its `\0\x01Class` suffix.
fn object_name(props: &[Prop]) -> String {
    let raw = props.get(1).and_then(Prop::as_str).unwrap_or("");
    raw.split("\u{0}\u{1}").next().unwrap_or("").trim().to_string()
}

/// One FBX layer element (UVs or materials): where its values live and how they are indexed.
struct Layer<'a> {
    mapping: &'a str,
    indexed: bool,
    index: &'a [i64],
}

impl<'a> Layer<'a> {
    fn of(node: &'a Node, index_name: &str) -> Self {
        let reference = node.text("ReferenceInformationType").unwrap_or("Direct");
        Self {
            mapping: node.text("MappingInformationType").unwrap_or("ByPolygonVertex"),
            indexed: reference != "Direct",
            index: node.ints(index_name).unwrap_or(&[]),
        }
    }

    /// Which value a polygon corner uses.
    fn value_index(&self, corner: usize, control_point: usize, polygon: usize) -> Option<usize> {
        let slot = match self.mapping {
            "ByPolygonVertex" => corner,
            "ByVertice" | "ByVertex" | "ByControlPoint" => control_point,
            "ByPolygon" => polygon,
            "AllSame" => 0,
            _ => return None,
        };
        if self.indexed {
            usize::try_from(*self.index.get(slot)?).ok()
        } else {
            Some(slot)
        }
    }
}

/// A triangulated mesh: one entry per triangle corner.
struct Tris {
    positions: Vec<[f32; 3]>,
    uvs: Option<Vec<[f32; 2]>>,
    material: Vec<usize>,
}

fn triangulate(geom: &Node, geo_m: &M4) -> Result<Tris, String> {
    let verts = geom.floats("Vertices").ok_or("FBX geometry has no Vertices")?;
    let index = geom.ints("PolygonVertexIndex").ok_or("FBX geometry has no PolygonVertexIndex")?;
    if index.len() > 3 * crate::import::MAX_IMPORT_FACES {
        return Err("FBX geometry exceeds the face budget".into());
    }
    let points: Vec<[f64; 3]> = verts.chunks_exact(3).map(|c| apply(geo_m, [c[0], c[1], c[2]])).collect();
    let uv_node = geom.children_named("LayerElementUV").min_by_key(|n| n.props.first().and_then(Prop::as_i64).unwrap_or(0));
    let uv_layer = uv_node.map(|n| (Layer::of(n, "UVIndex"), n.floats("UV").unwrap_or(&[])));
    let mat_node = geom.child("LayerElementMaterial");
    let mat_layer = mat_node.map(|n| (Layer::of(n, "Materials"), n.ints("Materials").unwrap_or(&[])));
    let flip = det3(geo_m) < 0.0;
    let mut out = Tris { positions: Vec::new(), uvs: uv_layer.as_ref().map(|_| Vec::new()), material: Vec::new() };
    let mut start = 0usize;
    let mut polygon = 0usize;
    for (i, &raw) in index.iter().enumerate() {
        if raw >= 0 {
            continue;
        }
        let corners: Vec<(usize, usize)> = (start..=i)
            .map(|c| {
                let v = index[c];
                let cp = if v < 0 { !v } else { v } as usize;
                (c, cp)
            })
            .collect();
        start = i + 1;
        let poly = polygon;
        polygon += 1;
        if corners.len() < 3 || corners.iter().any(|&(_, cp)| cp >= points.len()) {
            continue;
        }
        // Material: the layer is a direct list of slots, one per polygon (or one for all).
        let slot = mat_layer.as_ref().map_or(0, |(layer, values)| {
            let k = match layer.mapping {
                "AllSame" => 0,
                _ => poly,
            };
            values.get(k).copied().unwrap_or(0).max(0) as usize
        });
        for k in 1..corners.len() - 1 {
            let mut tri = [corners[0], corners[k], corners[k + 1]];
            if flip {
                tri.swap(1, 2);
            }
            for (corner, cp) in tri {
                let p = points[cp];
                out.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
                if let (Some(uvs), Some((layer, values))) = (out.uvs.as_mut(), uv_layer.as_ref()) {
                    let uv = layer
                        .value_index(corner, cp, poly)
                        .and_then(|j| Some([*values.get(2 * j)?, *values.get(2 * j + 1)?]))
                        .unwrap_or([0.0, 0.0]);
                    uvs.push([uv[0] as f32, uv[1] as f32]);
                }
                out.material.push(slot);
            }
        }
    }
    Ok(out)
}

/// What the converter could not keep, for the importer's warning.
pub type FbxNotes = Vec<String>;

struct Texture {
    names: Vec<String>,
    content: Option<Vec<u8>>,
}

struct Material {
    name: String,
    color: [f64; 3],
    opacity: f64,
    emissive: [f64; 3],
    roughness: f64,
    texture: Option<i64>,
}

fn material_of(node: &Node) -> Material {
    let props = node.properties();
    let num = |k: &str| props.get(k).and_then(|v| v.first()).and_then(Prop::as_f64);
    let diffuse = if props.contains_key("DiffuseColor") { vec3(&props, "DiffuseColor", 0.8) } else { vec3(&props, "Diffuse", 0.8) };
    let factor = num("DiffuseFactor").unwrap_or(1.0);
    let emissive = vec3(&props, "EmissiveColor", 0.0);
    let ef = num("EmissiveFactor").unwrap_or(1.0);
    let opacity = num("Opacity").unwrap_or_else(|| 1.0 - num("TransparencyFactor").unwrap_or(0.0));
    // Blender's FBX importer maps Phong shininess to roughness the same way.
    let shininess = num("Shininess").or_else(|| num("ShininessExponent")).unwrap_or(20.0).max(0.0);
    Material {
        name: object_name(&node.props),
        color: diffuse.map(|c| (c * factor).clamp(0.0, 1.0)),
        opacity: opacity.clamp(0.0, 1.0),
        emissive: emissive.map(|c| (c * ef).clamp(0.0, 1.0)),
        roughness: (1.0 - shininess.sqrt() / 10.0).clamp(0.0, 1.0),
        texture: None,
    }
}

fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// Convert binary FBX bytes into glTF binary bytes. `find_image` receives the file names a
/// texture gives (as written, often absolute paths from another machine) and returns the
/// image bytes when it can find them.
pub fn fbx_to_glb(
    bytes: &[u8],
    find_image: &dyn Fn(&[String]) -> Option<Vec<u8>>,
) -> Result<(Vec<u8>, FbxNotes), String> {
    let top = parse(bytes)?;
    let find = |name: &str| top.iter().find(|n| n.name == name);
    let mut notes: FbxNotes = Vec::new();

    // Axes and units.
    let settings = find("GlobalSettings").map(Node::properties).unwrap_or_default();
    let int = |k: &str, d: i64| settings.get(k).and_then(|v| v.first()).and_then(Prop::as_i64).unwrap_or(d);
    let unit_cm = settings.get("UnitScaleFactor").and_then(|v| v.first()).and_then(Prop::as_f64).filter(|v| *v > 0.0).unwrap_or(1.0);
    let (up, up_sign) = (int("UpAxis", 1).clamp(0, 2) as usize, int("UpAxisSign", 1).signum() as f64);
    let (coord, coord_sign) = (int("CoordAxis", 0).clamp(0, 2) as usize, int("CoordAxisSign", 1).signum() as f64);
    let mut root = ident();
    if up != coord {
        let mut x = [0.0; 3];
        x[coord] = if coord_sign == 0.0 { 1.0 } else { coord_sign };
        let mut y = [0.0; 3];
        y[up] = if up_sign == 0.0 { 1.0 } else { up_sign };
        let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        for (r, row) in [x, y, z].iter().enumerate() {
            root[r][..3].copy_from_slice(row);
        }
    }
    let unit = unit_cm / 100.0;
    root = mul(&scale([unit; 3]), &root);

    // Objects by id.
    let objects = find("Objects").ok_or("FBX file has no Objects")?;
    let mut geometries: HashMap<i64, &Node> = HashMap::new();
    let mut models: HashMap<i64, &Node> = HashMap::new();
    let mut materials: HashMap<i64, Material> = HashMap::new();
    let mut textures: HashMap<i64, Texture> = HashMap::new();
    let mut videos: HashMap<i64, Texture> = HashMap::new();
    let mut model_order: Vec<i64> = Vec::new();
    let mut skinned = false;
    for obj in &objects.children {
        let Some(id) = obj.props.first().and_then(Prop::as_i64) else { continue };
        let names_of = |n: &Node| -> Vec<String> {
            ["RelativeFilename", "FileName", "Filename"]
                .iter()
                .filter_map(|k| n.text(k).map(str::to_string))
                .filter(|s| !s.is_empty())
                .collect()
        };
        match obj.name.as_str() {
            "Geometry" if obj.props.get(2).and_then(Prop::as_str) == Some("Mesh") => {
                geometries.insert(id, obj);
            }
            "Model" => {
                models.insert(id, obj);
                model_order.push(id);
            }
            "Material" => {
                materials.insert(id, material_of(obj));
            }
            "Texture" => {
                textures.insert(id, Texture { names: names_of(obj), content: None });
            }
            "Video" => {
                let content = obj.child("Content").and_then(|c| match c.props.first() {
                    Some(Prop::Bytes(b)) if !b.is_empty() => Some(b.clone()),
                    _ => None,
                });
                videos.insert(id, Texture { names: names_of(obj), content });
            }
            "Deformer" => skinned = true,
            _ => {}
        }
    }
    if skinned {
        notes.push("skinning and blend shapes".into());
    }
    if find("Takes").is_some_and(|t| t.child("Take").is_some())
        || objects.children.iter().any(|o| o.name == "AnimationCurve")
    {
        notes.push("animation".into());
    }

    // Connections: child -> parent (and the property for OP links).
    let mut parent_of: HashMap<i64, i64> = HashMap::new();
    let mut geom_of: HashMap<i64, i64> = HashMap::new();
    let mut mats_of: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut tex_links: Vec<(i64, i64)> = Vec::new();
    let mut video_of: HashMap<i64, i64> = HashMap::new();
    if let Some(conns) = find("Connections") {
        for c in conns.children_named("C") {
            let (Some(child), Some(parent)) = (c.props.get(1).and_then(Prop::as_i64), c.props.get(2).and_then(Prop::as_i64)) else {
                continue;
            };
            let prop = c.props.get(3).and_then(Prop::as_str).unwrap_or("");
            if models.contains_key(&child) && (parent == 0 || models.contains_key(&parent)) {
                parent_of.insert(child, parent);
            } else if geometries.contains_key(&child) && models.contains_key(&parent) {
                geom_of.entry(parent).or_insert(child);
            } else if materials.contains_key(&child) && models.contains_key(&parent) {
                mats_of.entry(parent).or_default().push(child);
            } else if textures.contains_key(&child) && materials.contains_key(&parent) {
                if prop.is_empty() || prop == "DiffuseColor" || prop == "Maya|baseColor" || prop == "3dsMax|Parameters|base_color_map" {
                    tex_links.push((child, parent));
                }
            } else if videos.contains_key(&child) && textures.contains_key(&parent) {
                video_of.insert(parent, child);
            }
        }
    }
    for (tex, mat) in tex_links {
        if let Some(m) = materials.get_mut(&mat) {
            m.texture.get_or_insert(tex);
        }
    }

    // glTF output.
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<serde_json::Value> = Vec::new();
    let mut accessors: Vec<serde_json::Value> = Vec::new();
    let mut push_view = |bin: &mut Vec<u8>, data: &[u8]| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        buffer_views.push(serde_json::json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
        bin.extend_from_slice(data);
        buffer_views.len() - 1
    };

    // Images and textures, one per FBX texture used by a material.
    let mut images: Vec<serde_json::Value> = Vec::new();
    let mut gl_textures: Vec<serde_json::Value> = Vec::new();
    let mut tex_index: HashMap<i64, Option<usize>> = HashMap::new();
    let mut gl_materials: Vec<serde_json::Value> = Vec::new();
    let mut mat_index: HashMap<i64, usize> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    let mut ids: Vec<i64> = materials.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let mat = &materials[&id];
        let tex = mat.texture.and_then(|t| {
            *tex_index.entry(t).or_insert_with(|| {
                let texture = textures.get(&t)?;
                let video = video_of.get(&t).and_then(|v| videos.get(v));
                let mut names = texture.names.clone();
                if let Some(v) = video {
                    names.extend(v.names.iter().cloned());
                }
                let data = video.and_then(|v| v.content.clone()).or_else(|| find_image(&names));
                let Some(data) = data else {
                    let shown = names.first().map(|n| n.rsplit(['/', '\\']).next().unwrap_or(n).to_string()).unwrap_or_default();
                    missing.push(shown);
                    return None;
                };
                let Some(mime) = image_mime(&data) else {
                    missing.push(format!("{} (only PNG and JPEG are read)", names.first().cloned().unwrap_or_default()));
                    return None;
                };
                let view = push_view(&mut bin, &data);
                // Name the image after its file, as glTF exporters do.
                let stem = names
                    .iter()
                    .map(|n| n.rsplit(['/', '\\']).next().unwrap_or(n))
                    .find_map(|n| n.rsplit_once('.').map(|(stem, _)| stem.to_string()))
                    .filter(|s| !s.is_empty());
                let mut image = serde_json::json!({"bufferView": view, "mimeType": mime});
                if let Some(stem) = stem {
                    image["name"] = serde_json::json!(stem);
                }
                images.push(image);
                gl_textures.push(serde_json::json!({"source": images.len() - 1}));
                Some(gl_textures.len() - 1)
            })
        });
        let linear = |c: f64| c; // FBX colours are stored linear, like glTF factors.
        let mut pbr = serde_json::json!({
            "baseColorFactor": [linear(mat.color[0]), linear(mat.color[1]), linear(mat.color[2]), mat.opacity],
            "metallicFactor": 0.0,
            "roughnessFactor": mat.roughness,
        });
        if let Some(t) = tex {
            pbr["baseColorTexture"] = serde_json::json!({"index": t});
        }
        let mut m = serde_json::json!({"name": mat.name, "pbrMetallicRoughness": pbr});
        if mat.emissive.iter().any(|&c| c > 0.0) {
            m["emissiveFactor"] = serde_json::json!(mat.emissive);
        }
        if mat.opacity < 1.0 {
            m["alphaMode"] = serde_json::json!("BLEND");
        }
        gl_materials.push(m);
        mat_index.insert(id, gl_materials.len() - 1);
    }
    missing.sort();
    missing.dedup();
    for name in missing {
        notes.push(format!("texture '{name}' (not embedded and not found next to the file)"));
    }

    // Meshes and nodes.
    let mut meshes: Vec<serde_json::Value> = Vec::new();
    let mut nodes: Vec<serde_json::Value> = vec![serde_json::json!({})];
    let mut node_of: HashMap<i64, usize> = HashMap::new();
    for &id in &model_order {
        let model = models[&id];
        let props = model.properties();
        let local = local_matrix(&props);
        let mut node = serde_json::json!({
            "name": object_name(&model.props),
            "matrix": (0..16).map(|i| local[i % 4][i / 4]).collect::<Vec<_>>(),
        });
        if let Some(geom) = geom_of.get(&id).and_then(|g| geometries.get(g)) {
            let tris = triangulate(geom, &geometric_matrix(&props))?;
            let slots = mats_of.get(&id).cloned().unwrap_or_default();
            let mut by_mat: HashMap<usize, Vec<usize>> = HashMap::new();
            for t in (0..tris.positions.len()).step_by(3) {
                by_mat.entry(tris.material[t]).or_default().push(t);
            }
            let mut keys: Vec<usize> = by_mat.keys().copied().collect();
            keys.sort_unstable();
            let mut prims = Vec::new();
            for key in keys {
                let starts = &by_mat[&key];
                let mut pos = Vec::with_capacity(starts.len() * 36);
                let mut uv = Vec::new();
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for &t in starts {
                    for c in t..t + 3 {
                        let p = tris.positions[c];
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                            pos.extend_from_slice(&p[k].to_le_bytes());
                        }
                        if let Some(uvs) = &tris.uvs {
                            uv.extend_from_slice(&uvs[c][0].to_le_bytes());
                            uv.extend_from_slice(&(1.0 - uvs[c][1]).to_le_bytes());
                        }
                    }
                }
                let count = starts.len() * 3;
                let pv = push_view(&mut bin, &pos);
                accessors.push(serde_json::json!({"bufferView": pv, "componentType": 5126, "count": count, "type": "VEC3", "min": lo, "max": hi}));
                let mut attrs = serde_json::json!({"POSITION": accessors.len() - 1});
                if !uv.is_empty() {
                    let uvv = push_view(&mut bin, &uv);
                    accessors.push(serde_json::json!({"bufferView": uvv, "componentType": 5126, "count": count, "type": "VEC2"}));
                    attrs["TEXCOORD_0"] = serde_json::json!(accessors.len() - 1);
                }
                let mut prim = serde_json::json!({"attributes": attrs, "mode": 4});
                if let Some(m) = slots.get(key).and_then(|m| mat_index.get(m)) {
                    prim["material"] = serde_json::json!(m);
                }
                prims.push(prim);
            }
            if !prims.is_empty() {
                meshes.push(serde_json::json!({"name": object_name(&geom.props), "primitives": prims}));
                node["mesh"] = serde_json::json!(meshes.len() - 1);
            }
        }
        nodes.push(node);
        node_of.insert(id, nodes.len() - 1);
    }
    if meshes.is_empty() {
        return Err("FBX file contains no polygon meshes".into());
    }
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for &id in &model_order {
        let parent = parent_of.get(&id).and_then(|p| node_of.get(p)).copied().unwrap_or(0);
        children.entry(parent).or_default().push(node_of[&id]);
    }
    for (parent, kids) in children {
        nodes[parent]["children"] = serde_json::json!(kids);
    }
    nodes[0]["matrix"] = serde_json::json!((0..16).map(|i| root[i % 4][i / 4]).collect::<Vec<_>>());

    let mut gltf = serde_json::json!({
        "asset": {"version": "2.0", "generator": "sculta fbx import", "extras": {"sculta_yup": true}},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
        "meshes": meshes,
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{"byteLength": bin.len()}],
    });
    if !gl_materials.is_empty() {
        gltf["materials"] = serde_json::json!(gl_materials);
    }
    if !images.is_empty() {
        gltf["images"] = serde_json::json!(images);
        gltf["textures"] = serde_json::json!(gl_textures);
    }
    Ok((write_glb(&gltf, bin), notes))
}

fn write_glb(gltf: &serde_json::Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut json = serde_json::to_vec(gltf).expect("glTF JSON");
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn euler_order_xyz_applies_x_first() {
        // Rotating +Y by 90° about X gives +Z; then 90° about Z leaves +Z.
        let m = euler([90.0, 0.0, 90.0], 0);
        let p = apply(&m, [0.0, 1.0, 0.0]);
        assert!((p[2] - 1.0).abs() < 1e-9, "{p:?}");
        // ZYX order: Z first sends +Y to -X, then X leaves -X alone.
        let m = euler([90.0, 0.0, 90.0], 5);
        let p = apply(&m, [0.0, 1.0, 0.0]);
        assert!((p[0] + 1.0).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn rejects_text_and_junk() {
        assert!(fbx_to_glb(b"; FBX 7.4.0 project file\nFBXHeaderExtension:  {", &|_| None).unwrap_err().contains("ASCII"));
        assert!(fbx_to_glb(b"hello", &|_| None).is_err());
    }
}
