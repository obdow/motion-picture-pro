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
    // Only plug-ins have these.
    Button,
    Text,
    Lines,
    File,
    Folder,
    Note,
    Curves,
    /// Never shown.
    None,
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
    /// Stays folded away, because few people need it.
    #[serde(default)]
    pub more: bool,
    /// A color that can be taken from the picture.
    #[serde(default)]
    pub pick: bool,
    /// The heading it stands under. The settings of one group follow each other.
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub hint: String,
}
fn one() -> f64 {
    1.0
}
/// Long texts are written as lists of lines.
fn lines<'a, D: serde::Deserializer<'a>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum T {
        One(String),
        Many(Vec<String>),
    }
    Ok(match T::deserialize(d)? {
        T::One(s) => s,
        T::Many(l) => l.join("\n"),
    })
}
#[derive(Deserialize)]
pub struct Pass {
    #[serde(deserialize_with = "lines")]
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
    #[serde(default)]
    pub first: bool,
    /// One sentence for the panel and the guide.
    #[serde(default)]
    pub about: String,
    /// Functions that its passes share. Effects that have them also get the ones in `fxLib`.
    #[serde(default, deserialize_with = "lines")]
    pub fns: String,
    #[serde(default)]
    pub presets: Vec<Preset>,
    /// What can be dragged in the picture.
    #[serde(default)]
    pub grips: Vec<GripDef>,
    /// Takes a lot of the graphics chip.
    #[serde(default)]
    pub heavy: bool,
    /// Shows other moments of the clip.
    #[serde(default)]
    pub past: Option<Past>,
    /// How far it reaches beyond the picture: settings that are added up, each with a factor.
    #[serde(default)]
    pub reach: Vec<(String, f64)>,
    /// It comes from another maker and runs in a process of its own.
    #[serde(default)]
    pub plug: Option<PlugDef>,
    #[serde(skip)]
    pub lib: bool,
}
#[derive(Deserialize, Clone, Debug)]
pub struct PlugDef {
    pub version: String,
    /// It makes a picture of its own instead of changing one.
    pub makes: bool,
}
/// The names of video plug-ins begin with this.
pub const PLUG: &str = "ofx:";
/// The name that a project remembers, for the case that the plug-in is missing one day.
pub const NAME: &str = "_name";
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Past {
    Echo,
    Hold,
    /// A plug-in says which ones.
    Plug,
}
#[derive(Deserialize, Clone)]
pub struct Preset {
    pub name: String,
    pub set: indexmap::IndexMap<String, Def>,
}
/// A handle in the picture and the settings that it changes.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum GripDef {
    /// A place in percent of the picture, counted from `base`.
    Point {
        x: String,
        y: String,
        #[serde(default)]
        base: [f64; 2],
    },
    /// Turns around a center, and gets longer: an angle, a length, or both.
    Arm {
        /// The settings with the center. Without them it is the middle.
        #[serde(default)]
        from: Option<[String; 2]>,
        #[serde(default)]
        angle: Option<String>,
        #[serde(default)]
        len: Option<String>,
        /// Points for each step of the length. A picture is 1080 points high.
        #[serde(default = "one")]
        k: f64,
        /// Shows the length as a circle.
        #[serde(default)]
        ring: bool,
    },
}
/// Settings that every effect has. They only exist in a project when they were changed.
pub const MIX: &str = "_mix";
pub const BLEND: &str = "_blend";
pub static MIX_DEF: LazyLock<PDef> = LazyLock::new(|| {
    serde_json::from_str(r#"{ "k": "_mix", "label": "Mix", "type": "num", "min": 0, "max": 100, "def": 100, "unit": "%" }"#).unwrap()
});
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
/// Effects that only this version has.
#[derive(Deserialize)]
struct Newer {
    #[serde(rename = "fxLib", deserialize_with = "lines")]
    lib: String,
    effects: Vec<EffectDef>,
}
pub static LOOKS: LazyLock<Looks> = LazyLock::new(|| {
    let mut l: Looks = serde_json::from_str(include_str!("../assets/looks.json")).expect("assets/looks.json is damaged");
    let more: More = serde_json::from_str(include_str!("../assets/titles.json")).expect("assets/titles.json is damaged");
    let mut new: Newer = serde_json::from_str(include_str!("../assets/effects.json")).expect("assets/effects.json is damaged");
    new.effects.iter_mut().for_each(|e| e.lib = true);
    l.effects.extend(new.effects);
    // The groups keep their order, with the newer effects behind the older ones.
    let order: Vec<String> = l.effects.iter().map(|e| e.cat.clone()).collect();
    l.effects.sort_by_key(|e| order.iter().position(|c| *c == e.cat));
    l.shaders.insert("FX_LIB".into(), new.lib);
    l.looks.titles.extend(more.titles);
    l.looks.captions.extend(more.captions);
    l
});
static EFFECT: LazyLock<HashMap<&str, &EffectDef>> = LazyLock::new(|| LOOKS.effects.iter().map(|e| (e.kind.as_str(), e)).collect());
static TRANS: LazyLock<HashMap<&str, &TransDef>> = LazyLock::new(|| LOOKS.transitions.iter().map(|e| (e.kind.as_str(), e)).collect());
pub fn effect(kind: &str) -> Option<&'static EffectDef> {
    if kind.starts_with(PLUG) { crate::plugs::film(kind) } else { EFFECT.get(kind).copied() }
}
/// An effect with its usual settings.
pub fn new_effect(kind: &str) -> crate::model::Effect {
    use crate::model::Effect;
    let mut params: indexmap::IndexMap<_, _> =
        effect(kind).map_or(Default::default(), |d| d.params.iter().map(|p| (p.k.clone(), p.usual())).collect());
    if let Some(d) = effect(kind).filter(|d| d.plug.is_some()) {
        params.insert(NAME.into(), crate::model::Value::Text(d.name.clone()));
    }
    Effect { mask: None, mask_invert: false, id: crate::model::uid(), kind: kind.into(), enabled: true, params }
}
/// Sets how an effect is laid over the picture from before it.
pub fn set_blend(e: &mut crate::model::Effect, b: crate::model::Blend) {
    if b == Default::default() {
        e.params.shift_remove(BLEND);
    } else {
        e.params.insert(BLEND.into(), crate::model::Value::Text(b.name().into()));
    }
}
/// Writes several numbers at a frame, with a keyframe where the setting has some.
pub fn put_all(e: &mut crate::model::Effect, f: f64, l: &[(String, f64)]) {
    use crate::model::Value;
    let d = effect(&e.kind);
    for (k, v) in l {
        let usual = d.and_then(|d| d.param(k)).map_or(Value::P(0.0.into()), |p| p.usual());
        if let Value::P(p) = e.params.entry(k.clone()).or_insert(usual) {
            p.put(f, *v);
        }
    }
}
impl Def {
    pub fn value(&self) -> crate::model::Value {
        use crate::model::Value;
        match self {
            Def::Bool(b) => Value::Bool(*b),
            Def::Num(n) => Value::P((*n).into()),
            Def::Text(t) => Value::Text(t.clone()),
        }
    }
}
impl PDef {
    pub fn usual(&self) -> crate::model::Value {
        self.def.value()
    }
}
impl EffectDef {
    pub fn param(&self, k: &str) -> Option<&PDef> {
        if k == MIX { Some(&MIX_DEF) } else { self.params.iter().find(|p| p.k == k) }
    }
    /// The value of a setting at a frame.
    pub fn num(&self, e: &crate::model::Effect, k: &str, f: f64) -> f64 {
        self.param(k).map_or(0.0, |q| crate::compose::number(e.params.get(k), &q.def, f))
    }
}
/// The other moments of a clip that an effect shows, in frames since the start of the clip.
pub fn moments(e: &crate::model::Effect, f: f64, fps: f64, dur: f64) -> Vec<f64> {
    let Some((d, past)) = effect(&e.kind).and_then(|d| Some((d, d.past?))) else { return vec![] };
    let q = |k: &str| d.num(e, k, f);
    let near = |v: f64| (v + 1e-6).floor();
    match past {
        Past::Echo => {
            let gap = q("gap").max(0.1);
            let l = (1..=q("n").round().clamp(1.0, 24.0) as i64).map(|i| (f - i as f64 * gap).round());
            // Only what the clip has shown before. At its start there is nothing to repeat yet.
            l.filter(|t| *t >= 0.0).collect()
        }
        Past::Hold => {
            let step = (fps / q("rate").max(0.1)).max(1.0);
            let k = near(f / step);
            let t = match q("how") as i32 {
                // The same few pictures again and again, then on to the next ones.
                1 => {
                    let turns = q("turns").round().max(1.0);
                    let start = near(f / (step * turns)) * step * turns;
                    start + (f - start).rem_euclid(step)
                }
                // Jumps back and forth by chance.
                2 => {
                    let h = (k * 12.9898 + q("seed") * 78.233).sin() * 43758.5453;
                    k * step + (h - h.floor() - 0.5) * 2.0 * q("far") / 1000.0 * fps + (f - k * step)
                }
                _ => k * step,
            };
            vec![t.round().min(dur - 1.0).max(0.0)]
        }
        Past::Plug => crate::films::moments(e, f, fps, dur),
    }
}
pub fn audio_fx(kind: &str) -> Option<&'static AudioDef> {
    LOOKS.audio_fx.iter().find(|a| a.kind == kind)
}
pub fn new_audio_fx(kind: &str) -> crate::model::AudioFx {
    let num = |d: &Def| if let Def::Num(n) = d { *n } else { 0.0 };
    let params = audio_fx(kind).map_or(Default::default(), |d| d.params.iter().map(|p| (p.k.clone(), num(&p.def).into())).collect());
    crate::model::AudioFx { id: crate::model::uid(), kind: kind.into(), enabled: true, params, plug: None }
}
impl Voice {
    pub fn chain(&self) -> Vec<crate::model::AudioFx> {
        self.fx
            .iter()
            .map(|v| {
                let mut f = new_audio_fx(&v.kind);
                v.params.iter().for_each(|(k, x)| _ = f.params.insert(k.clone(), (*x).into()));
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
    let lib = if d.lib { format!("\n{}\n{}", shader("FX_LIB"), d.fns) } else { String::new() };
    format!("{}{}{lib}\nvoid main(){{{}}}", shader("FX_HEAD"), settings(&d.params, d.kind == "vignette"), d.passes[i].frag)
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
    let mut names: Vec<_> = LOOKS
        .shaders
        .keys()
        .filter(|k| !matches!(k.as_str(), "HEAD" | "HDRLIB" | "FX_HEAD" | "FX_LIB" | "TR_HEAD" | "YUV" | "PACK"))
        .collect();
    names.sort();
    for n in names {
        v.push((n.clone(), shader(n).into()));
    }
    let clamp = "o=vec4(clamp(c.rgb+b*(1.-c.a),0.,1.),1.); }";
    let own = [
        // How much of an effect is seen.
        (
            "FX_MIX",
            "uniform sampler2D u_a,u_b; uniform float u_k; void main(){ o=mix(texture(u_a,v_uv),texture(u_b,v_uv),u_k); }".to_string(),
        ),
        // Color nodes side by side: adds what one of them changed.
        (
            "M_ADD",
            "uniform sampler2D u_a,u_b,u_c; uniform float u_k; void main(){ vec4 a=texture(u_a,v_uv); o=vec4(a.rgb+(texture(u_b,v_uv).rgb-texture(u_c,v_uv).rgb)*u_k,a.a); }".to_string(),
        ),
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
