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
    pub looks: Library,
}
/// What the Library panel offers.
#[derive(Deserialize)]
pub struct Library {
    pub titles: Vec<TitleLook>,
    pub grades: Vec<serde_json::Value>,
    pub captions: Vec<serde_json::Value>,
    pub fonts: Vec<String>,
}
#[derive(Deserialize)]
pub struct TitleLook {
    pub name: String,
    pub cat: String,
    pub text: crate::model::TextProps,
}
/// Titles and caption styles that only this version has.
#[derive(Deserialize)]
struct More {
    titles: Vec<TitleLook>,
    captions: Vec<serde_json::Value>,
}
pub static LOOKS: LazyLock<Looks> = LazyLock::new(|| {
    let mut l: Looks = serde_json::from_str(include_str!("../assets/looks.json")).expect("assets/looks.json is damaged");
    let more: More = serde_json::from_str(include_str!("../assets/titles.json")).expect("assets/titles.json is damaged");
    l.looks.titles.extend(more.titles);
    l.looks.captions.extend(more.captions);
    l
});
static EFFECT: LazyLock<HashMap<&str, &EffectDef>> = LazyLock::new(|| LOOKS.effects.iter().map(|e| (e.kind.as_str(), e)).collect());
static TRANS: LazyLock<HashMap<&str, &TransDef>> = LazyLock::new(|| LOOKS.transitions.iter().map(|e| (e.kind.as_str(), e)).collect());
pub fn effect(kind: &str) -> Option<&'static EffectDef> {
    EFFECT.get(kind).copied()
}
/// An effect with its usual settings.
pub fn new_effect(kind: &str) -> crate::model::Effect {
    use crate::model::Effect;
    let params = effect(kind).map_or(Default::default(), |d| d.params.iter().map(|p| (p.k.clone(), p.usual())).collect());
    Effect { mask: None, mask_invert: false, id: crate::model::uid(), kind: kind.into(), enabled: true, params }
}
impl PDef {
    pub fn usual(&self) -> crate::model::Value {
        use crate::model::Value;
        match &self.def {
            Def::Bool(b) => Value::Bool(*b),
            Def::Num(n) => Value::P((*n).into()),
            Def::Text(t) => Value::Text(t.clone()),
        }
    }
}
pub fn audio_fx(kind: &str) -> Option<&'static AudioDef> {
    LOOKS.audio_fx.iter().find(|a| a.kind == kind)
}
pub fn new_audio_fx(kind: &str) -> crate::model::AudioFx {
    let num = |d: &Def| if let Def::Num(n) = d { *n } else { 0.0 };
    let params = audio_fx(kind).map_or(Default::default(), |d| d.params.iter().map(|p| (p.k.clone(), num(&p.def))).collect());
    crate::model::AudioFx { id: crate::model::uid(), kind: kind.into(), enabled: true, params }
}
impl Voice {
    pub fn chain(&self) -> Vec<crate::model::AudioFx> {
        self.fx
            .iter()
            .map(|v| {
                let mut f = new_audio_fx(&v.kind);
                v.params.iter().for_each(|(k, x)| _ = f.params.insert(k.clone(), *x));
                f
            })
            .collect()
    }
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
    let clamp = "o=vec4(clamp(c.rgb+b*(1.-c.a),0.,1.),1.); }";
    let own = [
        (
            "dim",
            "uniform sampler2D u_tex; uniform float u_d; void main(){ vec4 c=texture(u_tex,v_uv); o=vec4(c.rgb*(1.-u_d),c.a); }"
                .to_string(),
        ),
        // A finished picture on its background. HDR is fitted to a normal screen when u_map is 1.
        (
            "flat",
            format!(
                "{}uniform sampler2D u_tex; uniform vec3 u_bg; uniform int u_map,u_check; void main(){{ vec4 c=texture(u_tex,v_uv); if(u_map==1&&c.a>0.) c.rgb=hlg2sdr(c.rgb/c.a)*c.a; vec3 b=u_bg; if(u_check==1){{ vec2 g=floor(gl_FragCoord.xy/10.); b=vec3(mod(g.x+g.y,2.)<1.?.32:.24); }} {clamp}",
                shader("HDRLIB")
            ),
        ),
    ];
    for (n, s) in own {
        v.push((n.into(), format!("{}{s}", shader("HEAD"))));
    }
    v
}
