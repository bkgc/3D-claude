//! Game characters: a body made of parts on a bone hierarchy, and ready-made animation clips.
//!
//! [`source`] writes a character as Sculta-Pipe statements: one part per body piece, and one
//! nested group per bone with its pivot on the joint. The bones are ordinary group paths
//! (`hero/hips/spine/arm_r/forearm_r`), so the glTF export has one node per bone and Blender,
//! Unity and Godot animate it like any rigid-part character.
//!
//! [`motion`] gives the keyframes of an action (walk, run, attack...) for those bones. Each
//! action becomes its own clip. The same bone names work on a hand-built character, so
//! [`detect`] recognises any scene that has them.
//!
//! Characters face -Y (glTF +Z, the forward axis of glTF importers), stand on z = 0 and keep
//! their right side on -X.

use crate::animation::{AnimPath, Interp};
use crate::math::Vec3;

/// Body plans with their own bones and actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Humanoid,
    Quadruped,
}

impl Kind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "humanoid" | "human" | "humano" | "humanoide" | "persona" | "person" => Ok(Self::Humanoid),
            "quadruped" | "cuadrupedo" | "cuadrúpedo" | "animal" | "dog" | "perro" | "wolf" | "lobo" => {
                Ok(Self::Quadruped)
            }
            other => Err(format!("unknown character kind '{other}' (humanoid, quadruped)")),
        }
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Self::Humanoid => "humanoid",
            Self::Quadruped => "quadruped",
        }
    }

    /// Bone paths below the character's root group.
    pub fn bones(self) -> &'static [&'static str] {
        match self {
            Self::Humanoid => &[
                "hips",
                "hips/spine",
                "hips/spine/head",
                "hips/spine/arm_l",
                "hips/spine/arm_l/forearm_l",
                "hips/spine/arm_r",
                "hips/spine/arm_r/forearm_r",
                "hips/leg_l",
                "hips/leg_l/shin_l",
                "hips/leg_r",
                "hips/leg_r/shin_r",
            ],
            Self::Quadruped => &[
                "body",
                "body/head",
                "body/tail",
                "body/leg_fl",
                "body/leg_fr",
                "body/leg_bl",
                "body/leg_br",
            ],
        }
    }

    /// The bone whose pivot height sets the scale of an animation.
    fn scale_bone(self) -> (&'static str, f64) {
        match self {
            Self::Humanoid => ("hips", HIP_Z),
            Self::Quadruped => ("body", BODY_Z),
        }
    }

    pub fn actions(self) -> &'static [&'static str] {
        match self {
            Self::Humanoid => &["idle", "walk", "run", "jump", "attack", "hit", "die", "wave"],
            Self::Quadruped => &["idle", "walk", "run", "jump", "attack", "hit", "die"],
        }
    }
}

/// Every action name, for messages and the grammar.
pub const ACTIONS: &[&str] = &["idle", "walk", "run", "jump", "attack", "hit", "die", "wave"];

/// English action name for an action or its Spanish alias.
pub fn action_name(s: &str) -> Option<&'static str> {
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "idle" | "quieto" | "reposo" | "respirar" => "idle",
        "walk" | "caminar" | "andar" => "walk",
        "run" | "correr" => "run",
        "jump" | "saltar" | "salto" => "jump",
        "attack" | "atacar" | "ataque" => "attack",
        "hit" | "golpe" | "golpeado" | "herido" | "dano" | "daño" => "hit",
        "die" | "death" | "morir" | "muerte" => "die",
        "wave" | "saludar" | "saludo" => "wave",
        _ => return None,
    })
}

/// Hip height of the humanoid at its reference height of 1.8 m.
const HIP_Z: f64 = 0.72;
/// Body centre height of the quadruped at its reference height of 0.9 m.
const BODY_Z: f64 = 0.62;
pub const HUMANOID_HEIGHT_M: f64 = 1.8;
pub const QUADRUPED_HEIGHT_M: f64 = 0.9;

/// Display sRGB colour, 0..1.
pub type Rgb = [f32; 3];

fn hex(s: &str) -> Rgb {
    let b = |i: usize| f32::from(u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0)) / 255.0;
    [b(1), b(3), b(5)]
}

/// Head covering of a humanoid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hair {
    Short,
    Long,
    None,
    Helmet,
    Wizard,
}

impl Hair {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "short" | "corto" => Ok(Self::Short),
            "long" | "largo" => Ok(Self::Long),
            "none" | "no" | "calvo" | "bald" | "ninguno" => Ok(Self::None),
            "helmet" | "casco" => Ok(Self::Helmet),
            "wizard" | "mago" | "hat" | "sombrero" => Ok(Self::Wizard),
            other => Err(format!("unknown hair '{other}' (short, long, none, helmet, wizard)")),
        }
    }
}

/// What the humanoid holds in its right hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weapon {
    None,
    Sword,
    Axe,
    Staff,
}

impl Weapon {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "no" | "ninguna" | "ninguno" => Ok(Self::None),
            "sword" | "espada" => Ok(Self::Sword),
            "axe" | "hacha" => Ok(Self::Axe),
            "staff" | "baston" | "bastón" | "vara" => Ok(Self::Staff),
            other => Err(format!("unknown weapon '{other}' (none, sword, axe, staff)")),
        }
    }
}

/// Shape of the body pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Boxes with soft edges.
    Blocky,
    /// Cylinders and spheres.
    Round,
}

impl Style {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "blocky" | "box" | "cubos" | "bloques" => Ok(Self::Blocky),
            "round" | "redondo" | "suave" => Ok(Self::Round),
            other => Err(format!("unknown style '{other}' (blocky, round)")),
        }
    }
}

/// Colour slots a character can set.
pub const COLOR_KEYS: &[&str] =
    &["skin", "hair", "shirt", "pants", "shoes", "eyes", "metal", "wood", "fur", "nose"];

#[derive(Debug, Clone)]
pub struct Options {
    pub kind: Kind,
    /// Total height in model units.
    pub height: f64,
    /// Where the feet stand.
    pub at: Vec3,
    pub style: Style,
    pub hair: Hair,
    pub weapon: Weapon,
    pub shield: bool,
    /// Overrides for [`COLOR_KEYS`].
    pub colors: Vec<(String, Rgb)>,
}

impl Options {
    /// Defaults for a kind, with the height given in model units.
    pub fn new(kind: Kind, meters_per_unit: f64) -> Self {
        let h_m = match kind {
            Kind::Humanoid => HUMANOID_HEIGHT_M,
            Kind::Quadruped => QUADRUPED_HEIGHT_M,
        };
        Self {
            kind,
            height: h_m / meters_per_unit,
            at: Vec3::ZERO,
            style: Style::Blocky,
            hair: Hair::Short,
            weapon: Weapon::None,
            shield: false,
            colors: Vec::new(),
        }
    }

    pub fn color(&self, key: &str) -> Rgb {
        if let Some((_, c)) = self.colors.iter().find(|(k, _)| k == key) {
            return *c;
        }
        hex(match key {
            "skin" => "#e8b48a",
            "hair" => "#5a3a22",
            "shirt" => "#3f7cc4",
            "pants" => "#4a4f63",
            "shoes" => "#3a2a1e",
            "eyes" => "#1d1f24",
            "metal" => "#a9b4bd",
            "wood" => "#8a5a3a",
            "fur" => "#8d8f96",
            "nose" => "#22252b",
            _ => "#cccccc",
        })
    }
}

/// True for a name that can be a part and group name.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Writes parts and bone groups as Sculta-Pipe statements.
struct Builder<'a> {
    name: &'a str,
    opts: &'a Options,
    /// Model units per reference metre.
    k: f64,
    lines: Vec<String>,
    /// (bone, parts) in creation order.
    bones: Vec<(&'static str, Vec<String>)>,
}

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

impl Builder<'_> {
    fn p(&self, x: f64, y: f64, z: f64) -> String {
        let a = self.opts.at;
        format!("({}, {}, {})", num(a.x + x * self.k), num(a.y + y * self.k), num(a.z + z * self.k))
    }

    fn l(&self, v: f64) -> String {
        num(v * self.k)
    }

    fn mat(&self, slot: &str) -> String {
        let c = self.opts.color(slot);
        let (metal, rough) = match slot {
            "metal" => (0.8, 0.35),
            "eyes" | "nose" => (0.0, 0.3),
            _ => (0.0, 0.8),
        };
        format!(
            "mat(\"{}_{slot}\", color=({}, {}, {}), metallic={metal}, roughness={rough})",
            self.name,
            num(f64::from(c[0])),
            num(f64::from(c[1])),
            num(f64::from(c[2]))
        )
    }

    /// A box centred at (x, y, z) with soft edges.
    fn block(&self, w: f64, d: f64, h: f64, x: f64, y: f64, z: f64) -> String {
        let r = 0.16 * w.min(d).min(h);
        format!(
            "box({}, {}, {}, at={}) | bevel(all, {}, segs=2)",
            self.l(w),
            self.l(d),
            self.l(h),
            self.p(x, y, z),
            self.l(r)
        )
    }

    /// A body piece: a block, or a rounded shape in the round style.
    fn limb(&self, w: f64, d: f64, h: f64, x: f64, y: f64, z: f64) -> String {
        match self.opts.style {
            Style::Blocky => self.block(w, d, h, x, y, z),
            Style::Round => {
                let r = 0.5 * w.max(d);
                format!(
                    "cyl({}, {}, segs=14, at={}) | bevel(all, {}, segs=2)",
                    self.l(r),
                    self.l(h),
                    self.p(x, y, z),
                    self.l(0.2 * r.min(0.5 * h))
                )
            }
        }
    }

    fn part(&mut self, bone: &'static str, piece: &str, expr: String, slot: &str) {
        let pname = format!("{}_{piece}", self.name);
        let line = format!("{pname} = {expr} | {}", self.mat(slot));
        self.lines.push(line);
        match self.bones.iter_mut().find(|(b, _)| *b == bone) {
            Some((_, list)) => list.push(pname),
            None => self.bones.push((bone, vec![pname])),
        }
    }

    fn finish(mut self, pivots: &[(&'static str, [f64; 3])]) -> String {
        let mut out = vec![format!(
            "# Personaje '{}' ({}): piezas en huesos con su pivote en cada articulación.",
            self.name,
            self.opts.kind.keyword()
        )];
        out.append(&mut self.lines);
        out.push(format!("group(\"{}\", [], pivot={})", self.name, self.p(0.0, 0.0, 0.0)));
        for (bone, [x, y, z]) in pivots {
            let parts = self
                .bones
                .iter()
                .find(|(b, _)| b == bone)
                .map(|(_, list)| list.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            out.push(format!("group(\"{}/{bone}\", [{parts}], pivot={})", self.name, self.p(*x, *y, *z)));
        }
        let mut text = out.join("\n");
        text.push('\n');
        text
    }
}

/// Sculta-Pipe statements that build the character `name`.
pub fn source(name: &str, opts: &Options) -> Result<String, String> {
    if !valid_name(name) {
        return Err(format!(
            "character name '{name}' must start with a letter and use letters, digits or _"
        ));
    }
    if !(opts.height.is_finite() && opts.height > 0.0) {
        return Err("height must be a positive length".into());
    }
    if let Some((k, _)) = opts.colors.iter().find(|(k, _)| !COLOR_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown colour '{k}' ({})", COLOR_KEYS.join(", ")));
    }
    let reference = match opts.kind {
        Kind::Humanoid => HUMANOID_HEIGHT_M,
        Kind::Quadruped => QUADRUPED_HEIGHT_M,
    };
    let b = Builder { name, opts, k: opts.height / reference, lines: Vec::new(), bones: Vec::new() };
    Ok(match opts.kind {
        Kind::Humanoid => humanoid(b),
        Kind::Quadruped => quadruped(b),
    })
}

fn humanoid(mut b: Builder) -> String {
    let o = b.opts;
    // Body: hips 0.66-0.82, chest 0.80-1.20, head 1.22-1.62 (reference metres).
    b.part("hips", "pelvis", b.limb(0.40, 0.24, 0.16, 0.0, 0.0, 0.74), "pants");
    b.part("hips/spine", "torso", b.limb(0.46, 0.28, 0.40, 0.0, 0.0, 1.0), "shirt");
    let head = match o.style {
        Style::Blocky => b.block(0.40, 0.38, 0.40, 0.0, 0.0, 1.42),
        Style::Round => format!("sphere({}, segs=24, rings=14, at={})", b.l(0.21), b.p(0.0, 0.0, 1.42)),
    };
    b.part("hips/spine/head", "head", head, "skin");
    let eye_y = match o.style {
        Style::Blocky => -0.19,
        Style::Round => -0.185,
    };
    for (side, x) in [("l", 0.08), ("r", -0.08)] {
        let eye = b.block(0.05, 0.03, 0.08, x, eye_y, 1.44);
        b.part("hips/spine/head", &format!("eye_{side}"), eye, "eyes");
    }
    match o.hair {
        Hair::Short => {
            let top = b.block(0.42, 0.40, 0.10, 0.0, 0.0, 1.62);
            b.part("hips/spine/head", "hair", top, "hair");
            let back = b.block(0.42, 0.08, 0.26, 0.0, 0.17, 1.50);
            b.part("hips/spine/head", "hair_back", back, "hair");
        }
        Hair::Long => {
            let top = b.block(0.42, 0.40, 0.10, 0.0, 0.0, 1.62);
            b.part("hips/spine/head", "hair", top, "hair");
            let back = b.block(0.44, 0.10, 0.50, 0.0, 0.18, 1.38);
            b.part("hips/spine/head", "hair_back", back, "hair");
        }
        Hair::None => {}
        Hair::Helmet => {
            let top = b.block(0.46, 0.44, 0.14, 0.0, 0.0, 1.63);
            b.part("hips/spine/head", "helmet", top, "metal");
            let back = b.block(0.46, 0.08, 0.36, 0.0, 0.19, 1.46);
            b.part("hips/spine/head", "helmet_back", back, "metal");
            let crest = b.block(0.05, 0.30, 0.10, 0.0, 0.02, 1.74);
            b.part("hips/spine/head", "helmet_crest", crest, "shirt");
        }
        Hair::Wizard => {
            let brim = format!("cyl({}, {}, segs=28, at={})", b.l(0.34), b.l(0.04), b.p(0.0, 0.0, 1.63));
            b.part("hips/spine/head", "hat_brim", brim, "hair");
            let cone = format!("cone({}, {}, {}, segs=28, z0={}) | move({}, {}, 0)", b.l(0.2), b.l(0.02),
                b.l(0.46), num(o.at.z + 1.64 * b.k), num(o.at.x), num(o.at.y));
            b.part("hips/spine/head", "hat", cone, "hair");
        }
    }
    // Arms: shoulder at z 1.14, elbow at 0.88, hand at 0.58. Left is +X, right is -X.
    for (side, x) in [("l", 0.31), ("r", -0.31)] {
        let arm: &'static str = if side == "l" { "hips/spine/arm_l" } else { "hips/spine/arm_r" };
        let fore: &'static str =
            if side == "l" { "hips/spine/arm_l/forearm_l" } else { "hips/spine/arm_r/forearm_r" };
        b.part(arm, &format!("upper_arm_{side}"), b.limb(0.13, 0.13, 0.30, x, 0.0, 1.02), "shirt");
        b.part(fore, &format!("forearm_{side}"), b.limb(0.12, 0.12, 0.24, x, 0.0, 0.76), "skin");
        b.part(fore, &format!("hand_{side}"), b.block(0.13, 0.13, 0.11, x, 0.0, 0.60), "skin");
    }
    for (side, x) in [("l", 0.11), ("r", -0.11)] {
        let leg: &'static str = if side == "l" { "hips/leg_l" } else { "hips/leg_r" };
        let shin: &'static str = if side == "l" { "hips/leg_l/shin_l" } else { "hips/leg_r/shin_r" };
        b.part(leg, &format!("thigh_{side}"), b.limb(0.16, 0.18, 0.32, x, 0.0, 0.56), "pants");
        b.part(shin, &format!("shin_{side}"), b.limb(0.15, 0.17, 0.30, x, 0.0, 0.25), "pants");
        b.part(shin, &format!("foot_{side}"), b.block(0.16, 0.26, 0.10, x, -0.04, 0.05), "shoes");
    }
    let xr = -0.31;
    match o.weapon {
        Weapon::None => {}
        Weapon::Sword => {
            let f = "hips/spine/arm_r/forearm_r";
            b.part(f, "sword_grip", b.block(0.045, 0.16, 0.045, xr, -0.02, 0.58), "wood");
            b.part(f, "sword_guard", b.block(0.05, 0.05, 0.22, xr, -0.12, 0.58), "metal");
            b.part(f, "sword_blade", b.block(0.03, 0.62, 0.09, xr, -0.46, 0.58), "metal");
        }
        Weapon::Axe => {
            let f = "hips/spine/arm_r/forearm_r";
            b.part(f, "axe_handle", b.block(0.045, 0.70, 0.045, xr, -0.26, 0.58), "wood");
            b.part(f, "axe_head", b.block(0.04, 0.16, 0.26, xr, -0.54, 0.66), "metal");
        }
        Weapon::Staff => {
            let f = "hips/spine/arm_r/forearm_r";
            let pole = format!("cyl({}, {}, segs=12, at={})", b.l(0.025), b.l(1.4), b.p(xr, -0.02, 0.72));
            b.part(f, "staff", pole, "wood");
            let orb = format!("sphere({}, segs=16, rings=10, at={})", b.l(0.08), b.p(xr, -0.02, 1.48));
            b.part(f, "staff_orb", orb, "shirt");
        }
    }
    if o.shield {
        let s = b.block(0.05, 0.36, 0.42, 0.40, -0.02, 0.74);
        b.part("hips/spine/arm_l/forearm_l", "shield", s, "metal");
        let boss = b.block(0.04, 0.14, 0.14, 0.43, -0.02, 0.74);
        b.part("hips/spine/arm_l/forearm_l", "shield_boss", boss, "shirt");
    }
    b.finish(&[
        ("hips", [0.0, 0.0, HIP_Z]),
        ("hips/spine", [0.0, 0.0, 0.82]),
        ("hips/spine/head", [0.0, 0.0, 1.21]),
        ("hips/spine/arm_l", [0.31, 0.0, 1.14]),
        ("hips/spine/arm_l/forearm_l", [0.31, 0.0, 0.88]),
        ("hips/spine/arm_r", [-0.31, 0.0, 1.14]),
        ("hips/spine/arm_r/forearm_r", [-0.31, 0.0, 0.88]),
        ("hips/leg_l", [0.11, 0.0, 0.70]),
        ("hips/leg_l/shin_l", [0.11, 0.0, 0.40]),
        ("hips/leg_r", [-0.11, 0.0, 0.70]),
        ("hips/leg_r/shin_r", [-0.11, 0.0, 0.40]),
    ])
}

fn quadruped(mut b: Builder) -> String {
    // Body centre at z 0.62, head forward on -Y, tail on +Y, legs 0-0.45.
    b.part("body", "torso", b.limb_q(0.36, 0.86, 0.34, 0.0, 0.0, BODY_Z), "fur");
    b.part("body/head", "head", b.block(0.30, 0.30, 0.28, 0.0, -0.56, 0.80), "fur");
    b.part("body/head", "snout", b.block(0.17, 0.18, 0.13, 0.0, -0.78, 0.74), "fur");
    b.part("body/head", "nose", b.block(0.07, 0.04, 0.05, 0.0, -0.875, 0.78), "nose");
    for (side, x) in [("l", 0.08), ("r", -0.08)] {
        b.part("body/head", &format!("eye_{side}"), b.block(0.05, 0.03, 0.05, x, -0.715, 0.86), "eyes");
        b.part("body/head", &format!("ear_{side}"), b.block(0.08, 0.05, 0.12, x * 1.3, -0.52, 0.99), "fur");
    }
    b.part("body/tail", "tail", b.block(0.09, 0.34, 0.09, 0.0, 0.58, 0.72), "fur");
    for (leg, x, y) in [("fl", 0.12, -0.30), ("fr", -0.12, -0.30), ("bl", 0.12, 0.30), ("br", -0.12, 0.30)] {
        let bone: &'static str = match leg {
            "fl" => "body/leg_fl",
            "fr" => "body/leg_fr",
            "bl" => "body/leg_bl",
            _ => "body/leg_br",
        };
        b.part(bone, &format!("leg_{leg}"), b.limb(0.11, 0.12, 0.42, x, y, 0.27), "fur");
        b.part(bone, &format!("paw_{leg}"), b.block(0.13, 0.17, 0.07, x, y - 0.02, 0.035), "fur");
    }
    b.finish(&[
        ("body", [0.0, 0.0, BODY_Z]),
        ("body/head", [0.0, -0.40, 0.74]),
        ("body/tail", [0.0, 0.42, 0.74]),
        ("body/leg_fl", [0.12, -0.30, 0.46]),
        ("body/leg_fr", [-0.12, -0.30, 0.46]),
        ("body/leg_bl", [0.12, 0.30, 0.46]),
        ("body/leg_br", [-0.12, 0.30, 0.46]),
    ])
}

impl Builder<'_> {
    /// The quadruped's trunk: a block, or a cylinder along Y in the round style.
    fn limb_q(&self, w: f64, d: f64, h: f64, x: f64, y: f64, z: f64) -> String {
        match self.opts.style {
            Style::Blocky => self.block(w, d, h, x, y, z),
            Style::Round => format!(
                "cyl({}, {}, axis=y, segs=20, at={}) | bevel(all, {}, segs=2)",
                self.l(0.5 * w.max(h)),
                self.l(d),
                self.p(x, y, z),
                self.l(0.08)
            ),
        }
    }
}

/// Which character a group path roots, found from its bone groups.
pub fn detect(root: &str, group_paths: &[String]) -> Option<Kind> {
    let has = |bone: &str| group_paths.iter().any(|g| *g == format!("{root}/{bone}"));
    [Kind::Humanoid, Kind::Quadruped]
        .into_iter()
        .find(|k| k.bones().iter().all(|b| has(b)))
}

/// One keyframe track of an action, on a bone below the character root.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneTrack {
    /// Bone path below the root, or "" for the root itself.
    pub bone: &'static str,
    pub path: AnimPath,
    pub times: Vec<f64>,
    pub values: Vec<Vec3>,
    pub interp: Interp,
}

/// Height of the scale bone above the root in model units, divided by its reference height:
/// the model units per reference metre that animation moves use.
pub fn motion_scale(kind: Kind, root_z: f64, bone_z: f64) -> f64 {
    let (_, reference) = kind.scale_bone();
    ((bone_z - root_z) / reference).abs().max(1e-9)
}

/// Path of the bone whose pivot gives [`motion_scale`].
pub fn scale_bone(kind: Kind) -> &'static str {
    kind.scale_bone().0
}

/// Default length of an action in seconds.
pub fn default_duration(kind: Kind, action: &str) -> f64 {
    match (kind, action) {
        (_, "idle") => 2.0,
        (Kind::Humanoid, "walk") => 1.0,
        (Kind::Quadruped, "walk") => 0.9,
        (Kind::Humanoid, "run") => 0.6,
        (Kind::Quadruped, "run") => 0.5,
        (_, "jump") => 1.0,
        (Kind::Humanoid, "attack") => 0.8,
        (Kind::Quadruped, "attack") => 0.6,
        (_, "hit") => 0.5,
        (_, "die") => 1.4,
        (_, "wave") => 1.6,
        _ => 1.0,
    }
}

/// Keys of a looping motion: each function maps the cycle phase 0..1 to a value.
/// A value of a looping track as a function of the cycle phase 0..1.
type PhaseFn = Box<dyn Fn(f64) -> Vec3>;

struct Cycle {
    tracks: Vec<(&'static str, AnimPath, PhaseFn)>,
}

const TAU: f64 = std::f64::consts::TAU;

fn wave_at(phase: f64, offset: f64) -> f64 {
    (TAU * (phase + offset)).sin()
}

impl Cycle {
    fn new() -> Self {
        Self { tracks: Vec::new() }
    }
    fn add(&mut self, bone: &'static str, path: AnimPath, f: impl Fn(f64) -> Vec3 + 'static) {
        self.tracks.push((bone, path, Box::new(f)));
    }
    fn rot_x(&mut self, bone: &'static str, f: impl Fn(f64) -> f64 + 'static) {
        self.add(bone, AnimPath::Rot, move |p| Vec3::new(f(p), 0.0, 0.0));
    }
    fn bake(self, duration: f64, amount: f64, k: f64) -> Vec<BoneTrack> {
        const KEYS: usize = 16;
        self.tracks
            .into_iter()
            .map(|(bone, path, f)| {
                let times: Vec<f64> = (0..=KEYS).map(|i| duration * i as f64 / KEYS as f64).collect();
                let values = (0..=KEYS)
                    .map(|i| {
                        let v = f(i as f64 / KEYS as f64);
                        match path {
                            AnimPath::Move => v * amount * k,
                            AnimPath::Rot => v * amount,
                            // Scale factors grow away from 1.
                            AnimPath::Scale => Vec3::new(
                                1.0 + (v.x - 1.0) * amount,
                                1.0 + (v.y - 1.0) * amount,
                                1.0 + (v.z - 1.0) * amount,
                            ),
                        }
                    })
                    .collect();
                BoneTrack { bone, path, times, values, interp: Interp::Linear }
            })
            .collect()
    }
}

/// A one-shot motion: keys at fractions of the duration, eased.
struct Keys {
    tracks: Vec<BoneTrack>,
}

impl Keys {
    fn new() -> Self {
        Self { tracks: Vec::new() }
    }
    fn add(&mut self, bone: &'static str, path: AnimPath, keys: &[(f64, [f64; 3])]) {
        self.tracks.push(BoneTrack {
            bone,
            path,
            times: keys.iter().map(|(t, _)| *t).collect(),
            values: keys.iter().map(|(_, v)| Vec3::new(v[0], v[1], v[2])).collect(),
            interp: Interp::Ease,
        });
    }
    fn rot(&mut self, bone: &'static str, keys: &[(f64, [f64; 3])]) {
        self.add(bone, AnimPath::Rot, keys);
    }
    fn mov(&mut self, bone: &'static str, keys: &[(f64, [f64; 3])]) {
        self.add(bone, AnimPath::Move, keys);
    }
    fn bake(self, duration: f64, amount: f64, k: f64) -> Vec<BoneTrack> {
        self.tracks
            .into_iter()
            .map(|mut t| {
                for time in &mut t.times {
                    *time *= duration;
                }
                for v in &mut t.values {
                    *v = *v * amount;
                    if t.path == AnimPath::Move {
                        *v = *v * k;
                    }
                }
                t
            })
            .collect()
    }
}

/// Keyframes of `action` for a character of `kind`. `k` is model units per reference metre
/// (from [`motion_scale`]), `amount` scales every angle and distance (1 = as designed).
pub fn motion(kind: Kind, action: &str, duration: f64, amount: f64, k: f64) -> Result<Vec<BoneTrack>, String> {
    let name = action_name(action).ok_or_else(|| {
        format!("unknown action '{action}' ({})", kind.actions().join(", "))
    })?;
    if !kind.actions().contains(&name) {
        return Err(format!(
            "a {} has no '{name}' action ({})",
            kind.keyword(),
            kind.actions().join(", ")
        ));
    }
    if !(duration.is_finite() && duration > 0.0) {
        return Err("duration must be a positive number of seconds".into());
    }
    if !(amount.is_finite() && amount > 0.0) {
        return Err("amount must be a positive factor (1 = as designed)".into());
    }
    let raw = |a: &str, d: f64| match kind {
        Kind::Humanoid => humanoid_motion(a, d, amount, k),
        Kind::Quadruped => quadruped_motion(a, d, amount, k),
    };
    let mut tracks = raw(name, duration);
    // Key every channel that any action of this kind moves, at rest where this action leaves
    // it alone, so each clip stands on its own: playing "walk" after "die" in a game engine
    // stands the character back up instead of keeping the last pose.
    let mut channels: Vec<(&'static str, AnimPath)> = Vec::new();
    for a in kind.actions() {
        for t in raw(a, 1.0) {
            if !channels.contains(&(t.bone, t.path)) {
                channels.push((t.bone, t.path));
            }
        }
    }
    for (bone, path) in channels {
        if tracks.iter().any(|t| t.bone == bone && t.path == path) {
            continue;
        }
        let rest = match path {
            AnimPath::Scale => Vec3::new(1.0, 1.0, 1.0),
            _ => Vec3::new(0.0, 0.0, 0.0),
        };
        tracks.push(BoneTrack {
            bone,
            path,
            times: vec![0.0, duration],
            values: vec![rest, rest],
            interp: Interp::Step,
        });
    }
    Ok(tracks)
}

fn humanoid_motion(action: &str, d: f64, amount: f64, k: f64) -> Vec<BoneTrack> {
    // Signs: a leg or arm swings forward (-Y) with a negative X turn; a knee bends with a
    // positive one, an elbow with a negative one; the spine leans forward with a positive one.
    match action {
        "idle" => {
            let mut c = Cycle::new();
            c.add("hips", AnimPath::Move, |p| Vec3::new(0.0, 0.0, -0.008 * (1.0 - (TAU * p).cos())));
            c.rot_x("hips/spine", |p| 1.5 * (1.0 - (TAU * p).cos()));
            c.add("hips/spine/head", AnimPath::Rot, |p| Vec3::new(-1.5 * (1.0 - (TAU * p).cos()), 0.0, 3.0 * wave_at(p, 0.0)));
            c.add("hips/spine/arm_l", AnimPath::Rot, |p| Vec3::new(2.0 * wave_at(p, 0.25), -5.0 - 2.0 * wave_at(p, 0.0), 0.0));
            c.add("hips/spine/arm_r", AnimPath::Rot, |p| Vec3::new(2.0 * wave_at(p, 0.25), 5.0 + 2.0 * wave_at(p, 0.0), 0.0));
            c.rot_x("hips/spine/arm_l/forearm_l", |_| -10.0);
            c.rot_x("hips/spine/arm_r/forearm_r", |_| -10.0);
            c.bake(d, amount, k)
        }
        "walk" | "run" => {
            let run = action == "run";
            let (leg, knee, arm, elbow, bob, lean) =
                if run { (45.0, 85.0, 50.0, -75.0, 0.06, 12.0) } else { (25.0, 40.0, 22.0, -15.0, 0.025, 2.0) };
            let mut c = Cycle::new();
            // Left leg forward at phase 0, right leg forward at phase 0.5.
            c.rot_x("hips/leg_l", move |p| -leg * (TAU * p).cos());
            c.rot_x("hips/leg_r", move |p| leg * (TAU * p).cos());
            // Knees bend while the leg swings forward through the air.
            c.rot_x("hips/leg_l/shin_l", move |p| 5.0 + knee * wave_at(p, 0.5).max(0.0));
            c.rot_x("hips/leg_r/shin_r", move |p| 5.0 + knee * wave_at(p, 0.0).max(0.0));
            c.rot_x("hips/spine/arm_l", move |p| arm * (TAU * p).cos());
            c.rot_x("hips/spine/arm_r", move |p| -arm * (TAU * p).cos());
            c.rot_x("hips/spine/arm_l/forearm_l", move |p| elbow - 8.0 * wave_at(p, 0.25).max(0.0));
            c.rot_x("hips/spine/arm_r/forearm_r", move |p| elbow - 8.0 * wave_at(p, 0.75).max(0.0));
            // Up twice per cycle, highest when one leg passes under the body.
            c.add("hips", AnimPath::Move, move |p| Vec3::new(0.0, 0.0, bob * 0.5 * (1.0 - (2.0 * TAU * p).cos())));
            c.add("hips", AnimPath::Rot, move |p| Vec3::new(0.0, 0.0, 6.0 * (TAU * p).cos()));
            c.add("hips/spine", AnimPath::Rot, move |p| Vec3::new(lean, 0.0, -9.0 * (TAU * p).cos()));
            c.add("hips/spine/head", AnimPath::Rot, move |p| Vec3::new(-0.5 * lean, 0.0, 3.0 * (TAU * p).cos()));
            c.bake(d, amount, k)
        }
        "jump" => {
            let mut m = Keys::new();
            let crouch = |deep: f64| [-35.0 * deep, 0.0, 0.0];
            m.mov("", &[(0.0, [0.0; 3]), (0.2, [0.0; 3]), (0.55, [0.0, 0.0, 0.55]), (0.85, [0.0; 3]), (1.0, [0.0; 3])]);
            m.mov("hips", &[(0.0, [0.0; 3]), (0.2, [0.0, 0.0, -0.13]), (0.32, [0.0; 3]), (0.85, [0.0, 0.0, -0.1]), (1.0, [0.0; 3])]);
            for (leg, shin) in [("hips/leg_l", "hips/leg_l/shin_l"), ("hips/leg_r", "hips/leg_r/shin_r")] {
                m.rot(leg, &[(0.0, [0.0; 3]), (0.2, crouch(1.0)), (0.32, [5.0, 0.0, 0.0]), (0.55, [-30.0, 0.0, 0.0]), (0.85, crouch(0.8)), (1.0, [0.0; 3])]);
                m.rot(shin, &[(0.0, [0.0; 3]), (0.2, [65.0, 0.0, 0.0]), (0.32, [5.0, 0.0, 0.0]), (0.55, [55.0, 0.0, 0.0]), (0.85, [50.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            }
            m.rot("hips/spine", &[(0.0, [0.0; 3]), (0.2, [22.0, 0.0, 0.0]), (0.32, [-5.0, 0.0, 0.0]), (0.85, [15.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            for (arm, side) in [("hips/spine/arm_l", -1.0), ("hips/spine/arm_r", 1.0)] {
                m.rot(arm, &[(0.0, [0.0; 3]), (0.2, [35.0, 0.0, 0.0]), (0.45, [-150.0, 0.0, 10.0 * side]), (0.7, [-120.0, 0.0, 10.0 * side]), (0.85, [-20.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            }
            m.bake(d, amount, k)
        }
        "attack" => {
            let mut m = Keys::new();
            m.rot("hips/spine/arm_r", &[(0.0, [0.0; 3]), (0.3, [-160.0, 0.0, -10.0]), (0.5, [-25.0, 0.0, 5.0]), (0.7, [-30.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_r/forearm_r", &[(0.0, [0.0; 3]), (0.3, [-40.0, 0.0, 0.0]), (0.5, [-5.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_l", &[(0.0, [0.0; 3]), (0.3, [-35.0, 0.0, 0.0]), (0.5, [25.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_l/forearm_l", &[(0.0, [0.0; 3]), (0.3, [-50.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine", &[(0.0, [0.0; 3]), (0.3, [-8.0, 0.0, 18.0]), (0.5, [18.0, 0.0, -14.0]), (0.7, [14.0, 0.0, -10.0]), (1.0, [0.0; 3])]);
            m.rot("hips/leg_r", &[(0.0, [0.0; 3]), (0.3, [-30.0, 0.0, 0.0]), (0.5, [-32.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/leg_r/shin_r", &[(0.0, [0.0; 3]), (0.3, [30.0, 0.0, 0.0]), (0.5, [35.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/leg_l", &[(0.0, [0.0; 3]), (0.5, [15.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.mov("hips", &[(0.0, [0.0; 3]), (0.5, [0.0, -0.06, -0.06]), (1.0, [0.0; 3])]);
            m.bake(d, amount, k)
        }
        "hit" => {
            let mut m = Keys::new();
            m.rot("hips/spine", &[(0.0, [0.0; 3]), (0.25, [-18.0, 0.0, 6.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/head", &[(0.0, [0.0; 3]), (0.25, [-20.0, 0.0, -8.0]), (1.0, [0.0; 3])]);
            m.mov("hips", &[(0.0, [0.0; 3]), (0.25, [0.0, 0.07, -0.02]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_l", &[(0.0, [0.0; 3]), (0.25, [-30.0, -25.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_r", &[(0.0, [0.0; 3]), (0.25, [-30.0, 25.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/leg_l", &[(0.0, [0.0; 3]), (0.25, [-10.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.bake(d, amount, k)
        }
        "die" => {
            // Knees give way, then the body falls on its back and stays there.
            let mut m = Keys::new();
            m.rot("", &[(0.0, [0.0; 3]), (0.25, [0.0; 3]), (0.75, [-90.0, 0.0, 0.0]), (1.0, [-90.0, 0.0, 0.0])]);
            m.mov("", &[(0.0, [0.0; 3]), (0.25, [0.0; 3]), (0.75, [0.0, 0.0, 0.14]), (1.0, [0.0, 0.0, 0.14])]);
            m.mov("hips", &[(0.0, [0.0; 3]), (0.25, [0.0, 0.0, -0.15]), (0.75, [0.0, 0.0, -0.05]), (1.0, [0.0, 0.0, -0.05])]);
            for (leg, shin) in [("hips/leg_l", "hips/leg_l/shin_l"), ("hips/leg_r", "hips/leg_r/shin_r")] {
                m.rot(leg, &[(0.0, [0.0; 3]), (0.25, [-35.0, 0.0, 0.0]), (0.75, [-15.0, 0.0, 0.0]), (1.0, [-15.0, 0.0, 0.0])]);
                m.rot(shin, &[(0.0, [0.0; 3]), (0.25, [70.0, 0.0, 0.0]), (0.75, [25.0, 0.0, 0.0]), (1.0, [25.0, 0.0, 0.0])]);
            }
            m.rot("hips/spine", &[(0.0, [0.0; 3]), (0.25, [25.0, 0.0, 0.0]), (0.75, [-5.0, 0.0, 0.0]), (1.0, [-5.0, 0.0, 0.0])]);
            m.rot("hips/spine/head", &[(0.0, [0.0; 3]), (0.25, [20.0, 0.0, 0.0]), (0.75, [0.0, 0.0, 25.0]), (1.0, [0.0, 0.0, 25.0])]);
            m.rot("hips/spine/arm_l", &[(0.0, [0.0; 3]), (0.25, [-30.0, 0.0, 0.0]), (0.75, [-10.0, -70.0, 0.0]), (1.0, [-10.0, -70.0, 0.0])]);
            m.rot("hips/spine/arm_r", &[(0.0, [0.0; 3]), (0.25, [-30.0, 0.0, 0.0]), (0.75, [-10.0, 70.0, 0.0]), (1.0, [-10.0, 70.0, 0.0])]);
            m.bake(d, amount, k)
        }
        _ => {
            // wave: the right arm goes up to the side and the forearm waves.
            let mut m = Keys::new();
            m.rot("hips/spine/arm_r", &[(0.0, [0.0; 3]), (0.2, [-10.0, 150.0, 0.0]), (0.8, [-10.0, 150.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/arm_r/forearm_r", &[(0.0, [0.0; 3]), (0.2, [0.0, 0.0, 0.0]), (0.35, [0.0, 30.0, 0.0]), (0.5, [0.0, -25.0, 0.0]), (0.65, [0.0, 30.0, 0.0]), (0.8, [0.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine", &[(0.0, [0.0; 3]), (0.2, [0.0, 6.0, 0.0]), (0.8, [0.0, 6.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("hips/spine/head", &[(0.0, [0.0; 3]), (0.2, [-5.0, -8.0, 0.0]), (0.8, [-5.0, -8.0, 0.0]), (1.0, [0.0; 3])]);
            m.bake(d, amount, k)
        }
    }
}

fn quadruped_motion(action: &str, d: f64, amount: f64, k: f64) -> Vec<BoneTrack> {
    match action {
        "idle" => {
            let mut c = Cycle::new();
            c.add("body", AnimPath::Scale, |p| {
                let s = 1.0 + 0.02 * 0.5 * (1.0 - (TAU * p).cos());
                Vec3::new(s, 1.0, s)
            });
            c.add("body/head", AnimPath::Rot, |p| Vec3::new(4.0 * wave_at(p, 0.0), 0.0, 6.0 * wave_at(p, 0.25)));
            c.add("body/tail", AnimPath::Rot, |p| Vec3::new(-15.0, 0.0, 20.0 * (2.0 * TAU * p).sin()));
            c.bake(d, amount, k)
        }
        "walk" | "run" => {
            let run = action == "run";
            let mut c = Cycle::new();
            if run {
                // Gallop: front legs together, back legs together, the body rocks.
                c.rot_x("body/leg_fl", |p| -40.0 * (TAU * p).cos());
                c.rot_x("body/leg_fr", |p| -40.0 * (TAU * (p - 0.08)).cos());
                c.rot_x("body/leg_bl", |p| 40.0 * (TAU * p).cos());
                c.rot_x("body/leg_br", |p| 40.0 * (TAU * (p - 0.08)).cos());
                c.add("body", AnimPath::Rot, |p| Vec3::new(8.0 * (TAU * p).sin(), 0.0, 0.0));
                c.add("body", AnimPath::Move, |p| Vec3::new(0.0, 0.0, 0.05 * 0.5 * (1.0 - (2.0 * TAU * p).cos())));
                c.add("body/head", AnimPath::Rot, |p| Vec3::new(-6.0 * (TAU * p).sin(), 0.0, 0.0));
                c.add("body/tail", AnimPath::Rot, |p| Vec3::new(-25.0 + 12.0 * (TAU * p).sin(), 0.0, 0.0));
            } else {
                // Walk: diagonal legs move together.
                c.rot_x("body/leg_fl", |p| -22.0 * (TAU * p).cos());
                c.rot_x("body/leg_br", |p| -22.0 * (TAU * p).cos());
                c.rot_x("body/leg_fr", |p| 22.0 * (TAU * p).cos());
                c.rot_x("body/leg_bl", |p| 22.0 * (TAU * p).cos());
                c.add("body", AnimPath::Move, |p| Vec3::new(0.0, 0.0, 0.015 * 0.5 * (1.0 - (2.0 * TAU * p).cos())));
                c.add("body/head", AnimPath::Rot, |p| Vec3::new(3.0 * (2.0 * TAU * p).sin(), 0.0, 4.0 * (TAU * p).sin()));
                c.add("body/tail", AnimPath::Rot, |p| Vec3::new(-15.0, 0.0, 15.0 * (TAU * p).sin()));
            }
            c.bake(d, amount, k)
        }
        "jump" => {
            let mut m = Keys::new();
            m.mov("", &[(0.0, [0.0; 3]), (0.25, [0.0; 3]), (0.55, [0.0, -0.3, 0.45]), (0.85, [0.0, -0.6, 0.0]), (1.0, [0.0, -0.6, 0.0])]);
            m.mov("body", &[(0.0, [0.0; 3]), (0.25, [0.0, 0.0, -0.08]), (0.4, [0.0; 3]), (0.85, [0.0, 0.0, -0.06]), (1.0, [0.0; 3])]);
            m.rot("body", &[(0.0, [0.0; 3]), (0.25, [-8.0, 0.0, 0.0]), (0.45, [-15.0, 0.0, 0.0]), (0.7, [12.0, 0.0, 0.0]), (0.9, [0.0; 3]), (1.0, [0.0; 3])]);
            for leg in ["body/leg_fl", "body/leg_fr"] {
                m.rot(leg, &[(0.0, [0.0; 3]), (0.25, [10.0, 0.0, 0.0]), (0.5, [-60.0, 0.0, 0.0]), (0.8, [-25.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            }
            for leg in ["body/leg_bl", "body/leg_br"] {
                m.rot(leg, &[(0.0, [0.0; 3]), (0.25, [-20.0, 0.0, 0.0]), (0.45, [50.0, 0.0, 0.0]), (0.8, [10.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            }
            m.rot("body/tail", &[(0.0, [-15.0, 0.0, 0.0]), (0.5, [20.0, 0.0, 0.0]), (1.0, [-15.0, 0.0, 0.0])]);
            // Lands where it started, so the clip loops in place.
            let mut out = m.bake(d, amount, k);
            if let Some(root) = out.iter_mut().find(|t| t.bone.is_empty() && t.path == AnimPath::Move) {
                for v in &mut root.values {
                    v.y = 0.0;
                }
            }
            out
        }
        "attack" => {
            let mut m = Keys::new();
            m.mov("body", &[(0.0, [0.0; 3]), (0.3, [0.0, 0.08, -0.04]), (0.5, [0.0, -0.12, 0.0]), (1.0, [0.0; 3])]);
            m.rot("body", &[(0.0, [0.0; 3]), (0.3, [6.0, 0.0, 0.0]), (0.5, [-6.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.mov("body/head", &[(0.0, [0.0; 3]), (0.3, [0.0, 0.03, 0.02]), (0.5, [0.0, -0.12, -0.04]), (1.0, [0.0; 3])]);
            m.rot("body/head", &[(0.0, [0.0; 3]), (0.3, [-15.0, 0.0, 0.0]), (0.5, [12.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            for leg in ["body/leg_fl", "body/leg_fr"] {
                m.rot(leg, &[(0.0, [0.0; 3]), (0.3, [15.0, 0.0, 0.0]), (0.5, [-25.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            }
            m.rot("body/tail", &[(0.0, [0.0; 3]), (0.5, [-30.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.bake(d, amount, k)
        }
        "hit" => {
            let mut m = Keys::new();
            m.mov("body", &[(0.0, [0.0; 3]), (0.25, [0.0, 0.08, -0.03]), (1.0, [0.0; 3])]);
            m.rot("body", &[(0.0, [0.0; 3]), (0.25, [0.0, 10.0, 0.0]), (1.0, [0.0; 3])]);
            m.rot("body/head", &[(0.0, [0.0; 3]), (0.25, [-20.0, 0.0, 15.0]), (1.0, [0.0; 3])]);
            m.rot("body/tail", &[(0.0, [0.0; 3]), (0.25, [35.0, 0.0, 0.0]), (1.0, [0.0; 3])]);
            m.bake(d, amount, k)
        }
        _ => {
            // die: falls on its side and stays there.
            let mut m = Keys::new();
            m.rot("", &[(0.0, [0.0; 3]), (0.3, [0.0, 10.0, 0.0]), (0.75, [0.0, 90.0, 0.0]), (1.0, [0.0, 90.0, 0.0])]);
            m.mov("", &[(0.0, [0.0; 3]), (0.3, [0.0; 3]), (0.75, [0.0, 0.0, 0.19]), (1.0, [0.0, 0.0, 0.19])]);
            m.mov("body", &[(0.0, [0.0; 3]), (0.3, [0.0, 0.0, -0.1]), (0.75, [0.0; 3]), (1.0, [0.0; 3])]);
            for leg in ["body/leg_fl", "body/leg_fr", "body/leg_bl", "body/leg_br"] {
                let a = if leg.contains("_b") { 20.0 } else { -20.0 };
                m.rot(leg, &[(0.0, [0.0; 3]), (0.3, [a, 0.0, 0.0]), (0.75, [a * 0.5, 0.0, 0.0]), (1.0, [a * 0.5, 0.0, 0.0])]);
            }
            m.rot("body/head", &[(0.0, [0.0; 3]), (0.3, [15.0, 0.0, 0.0]), (0.75, [-10.0, 0.0, 0.0]), (1.0, [-10.0, 0.0, 0.0])]);
            m.rot("body/tail", &[(0.0, [0.0; 3]), (0.75, [20.0, 0.0, 0.0]), (1.0, [20.0, 0.0, 0.0])]);
            m.bake(d, amount, k)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_gives_valid_tracks() {
        for kind in [Kind::Humanoid, Kind::Quadruped] {
            for action in kind.actions() {
                let tracks = motion(kind, action, default_duration(kind, action), 1.0, 1.0).unwrap();
                assert!(!tracks.is_empty(), "{action}");
                for t in tracks {
                    let bone_ok = t.bone.is_empty() || kind.bones().contains(&t.bone);
                    assert!(bone_ok, "{action}: unknown bone {}", t.bone);
                    let track = crate::animation::AnimTrack {
                        clip: action.to_string(),
                        target: "c".into(),
                        path: t.path,
                        times: t.times,
                        values: t.values,
                        interp: t.interp,
                    };
                    track.validate().unwrap();
                }
            }
        }
    }

    #[test]
    fn every_clip_keys_the_same_channels() {
        for kind in [Kind::Humanoid, Kind::Quadruped] {
            let set = |a: &str| {
                let mut v: Vec<_> = motion(kind, a, 1.0, 1.0, 1.0)
                    .unwrap()
                    .into_iter()
                    .map(|t| (t.bone, format!("{:?}", t.path)))
                    .collect();
                v.sort();
                v
            };
            let first = set(kind.actions()[0]);
            for a in kind.actions() {
                assert_eq!(set(a), first, "{a}");
            }
        }
    }

    #[test]
    fn cycles_end_where_they_start() {
        for (kind, action) in [(Kind::Humanoid, "walk"), (Kind::Humanoid, "run"), (Kind::Quadruped, "walk"), (Kind::Quadruped, "run"), (Kind::Humanoid, "idle")] {
            for t in motion(kind, action, 1.0, 1.0, 1.0).unwrap() {
                let (a, b) = (t.values[0], *t.values.last().unwrap());
                assert!((a - b).len() < 1e-6, "{action} {}: {a:?} vs {b:?}", t.bone);
            }
        }
    }

    #[test]
    fn spanish_names_and_bad_actions() {
        assert_eq!(action_name("Caminar"), Some("walk"));
        assert_eq!(action_name("morir"), Some("die"));
        let err = motion(Kind::Quadruped, "wave", 1.0, 1.0, 1.0).unwrap_err();
        assert!(err.contains("no 'wave'"), "{err}");
        assert!(motion(Kind::Humanoid, "dance", 1.0, 1.0, 1.0).unwrap_err().contains("unknown action"));
    }

    #[test]
    fn source_names_every_bone() {
        for kind in [Kind::Humanoid, Kind::Quadruped] {
            let src = source("pj", &Options::new(kind, 1.0)).unwrap();
            for bone in kind.bones() {
                assert!(src.contains(&format!("group(\"pj/{bone}\"")), "{bone}");
            }
        }
        assert!(source("2x", &Options::new(Kind::Humanoid, 1.0)).is_err());
    }
}
