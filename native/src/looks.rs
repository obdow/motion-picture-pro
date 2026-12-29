//! Effects, transitions, titles and color looks, as written down in assets/looks.json. The interface builds its controls from these tables.
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum PKind {
    #[default]
    Num,
    Color,
    Bool,
    Select,
}
#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(untagged)]
pub enum Def {
    Bool(bool),
    Num(f64),
    Text(String),
}
#[derive(Deserialize, Clone, Debug)]
pub struct PDef {
    pub k: String,
    pub label: String,
    #[serde(default, rename = "type")]
    pub kind: PKind,
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
    pub def: Def,
    #[serde(default = "one")]
    pub step: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub opts: Vec<String>,
    #[serde(default)]
    pub log: bool,
}
fn one() -> f64 {
    1.0
}
#[derive(Deserialize)]
pub struct Pass {
    pub frag: String,
    pub dir: [f32; 2],
    /// Works on a smaller picture when the radius is large.
    pub down: u8,
}
#[derive(Deserialize)]
pub struct EffectDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub cat: String,
    pub params: Vec<PDef>,
    pub passes: Vec<Pass>,
    pub time: bool,
    /// Runs before the color correction, like keying.
    pub first: bool,
}
#[derive(Deserialize)]
pub struct TransDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub cat: String,
    pub frag: String,
    #[serde(default)]
    pub params: Vec<PDef>,
}
#[derive(Deserialize)]
pub struct Named {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
}
#[derive(Deserialize)]
pub struct AudioDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub hint: String,
    pub params: Vec<PDef>,
}
#[derive(Deserialize)]
pub struct Voice {
    pub name: String,
    pub fx: Vec<VoiceFx>,
}
#[derive(Deserialize)]
pub struct VoiceFx {
    #[serde(rename = "type")]
    pub kind: String,
    pub params: HashMap<String, f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Looks {
    shaders: HashMap<String, String>,
    pub effects: Vec<EffectDef>,
    pub transitions: Vec<TransDef>,
    pub audio_transitions: Vec<Named>,
    pub audio_fx: Vec<AudioDef>,
    pub voices: Vec<Voice>,
}
pub static LOOKS: LazyLock<Looks> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/looks.json")).expect("assets/looks.json is damaged"));
static EFFECT: LazyLock<HashMap<&str, &EffectDef>> = LazyLock::new(|| LOOKS.effects.iter().map(|e| (e.kind.as_str(), e)).collect());
static TRANS: LazyLock<HashMap<&str, &TransDef>> = LazyLock::new(|| LOOKS.transitions.iter().map(|e| (e.kind.as_str(), e)).collect());
pub fn effect(kind: &str) -> Option<&'static EffectDef> {
    EFFECT.get(kind).copied()
}
/// An unknown transition is shown as a dissolve, like in the current app.
pub fn transition(kind: &str) -> &'static TransDef {
    TRANS.get(kind).copied().unwrap_or_else(|| TRANS["dissolve"])
}
pub fn shader(name: &str) -> &'static str {
    &LOOKS.shaders[name]
}
fn settings(params: &[PDef], vignette: bool) -> String {
    params
        .iter()
        .map(|q| {
            let ty = if q.kind == PKind::Color { "vec3" } else { "float" };
            format!("uniform {ty} {};", setting(&q.k, vignette))
        })
        .collect()
}
/// The vignette has a setting that is named like one that every effect has.
pub fn setting(k: &str, vignette: bool) -> String {
    if vignette && k == "size" { "u_sizeP".into() } else { format!("u_{k}") }
}
pub fn effect_program(d: &EffectDef, i: usize) -> String {
    format!("{}{}\nvoid main(){{{}}}", shader("FX_HEAD"), settings(&d.params, d.kind == "vignette"), d.passes[i].frag)
}
pub fn transition_program(d: &TransDef) -> String {
    format!("{}{}\nvoid main(){{{}}}", shader("TR_HEAD"), settings(&d.params, false), d.frag)
}
/// Every graphics program, by name.
pub fn programs() -> Vec<(String, String)> {
    let mut v = vec![];
    for d in &LOOKS.effects {
        for i in 0..d.passes.len() {
            v.push((format!("fx-{}-{i}", d.kind), effect_program(d, i)));
        }
    }
    for d in &LOOKS.transitions {
        v.push((format!("tr-{}", d.kind), transition_program(d)));
    }
    let mut names: Vec<_> =
        LOOKS.shaders.keys().filter(|k| !matches!(k.as_str(), "HEAD" | "HDRLIB" | "FX_HEAD" | "TR_HEAD" | "YUV" | "PACK")).collect();
    names.sort();
    for n in names {
        v.push((n.clone(), shader(n).into()));
    }
    v
}
