//! Turns the graphics programs of the current app (WebGL) into ones that this app can run, without touching their formulas.
//! Settings become one block of numbers, and every texture gets a sampler.
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    F,
    V2,
    V3,
    V4,
    I,
    I2,
    M3,
}
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub at: usize,
    pub kind: Kind,
    pub n: usize,
}
#[derive(Clone, Debug)]
pub struct Tex {
    pub name: String,
    pub cube: bool,
}
pub struct Program {
    pub source: String,
    pub slots: HashMap<String, Slot>,
    pub size: usize,
    /// In the order of their bindings, which start at 2.
    pub textures: Vec<Tex>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
/// Finds `name(` as a whole word, from `from`.
fn call(s: &str, name: &str, from: usize) -> Option<usize> {
    let mut i = from;
    while let Some(k) = s[i..].find(name) {
        let a = i + k;
        let before = s[..a].chars().next_back().is_some_and(is_word);
        if !before && s[a + name.len()..].starts_with('(') {
            return Some(a);
        }
        i = a + name.len();
    }
    None
}
/// Splits what is between the brackets that open at `open`. Returns the parts and where the closing bracket is.
fn args(s: &str, open: usize) -> (Vec<&str>, usize) {
    let (mut depth, mut start, mut out) = (0, open + 1, vec![]);
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    out.push(&s[start..open + i]);
                    return (out, open + i);
                }
            }
            ',' if depth == 1 => {
                out.push(&s[start..open + i]);
                start = open + i + 1;
            }
            _ => {}
        }
    }
    panic!("unbalanced brackets")
}

pub fn translate(src: &str) -> Program {
    let mut body = String::new();
    let mut slots = HashMap::new();
    let mut fields = String::new();
    let mut textures: Vec<Tex> = vec![];
    let mut at = 0usize;
    // Without comments, then statement by statement.
    let mut clean = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(a) = rest.find("/*") {
        clean += &rest[..a];
        rest = &rest[a + rest[a..].find("*/").unwrap() + 2..];
    }
    clean += rest;
    let clean: String = clean.lines().filter(|l| !l.starts_with("#version")).collect::<Vec<_>>().join("\n");
    let mut rest = clean.as_str();
    while let Some(k) = rest.find("uniform ") {
        body += &rest[..k];
        let end = k + rest[k..].find(';').unwrap();
        let decl = rest[k + 8..end].trim();
        rest = &rest[end + 1..];
        let (ty, names) = decl.split_once(' ').unwrap();
        for n in names.split(',') {
            let n = n.trim();
            let (name, count) = match n.split_once('[') {
                Some((a, b)) => (a, b.trim_end_matches(']').parse().unwrap()),
                None => (n, 1),
            };
            if let "sampler2D" | "sampler3D" = ty {
                textures.push(Tex { name: name.into(), cube: ty == "sampler3D" });
                continue;
            }
            let (kind, size, align) = match ty {
                "float" => (Kind::F, 4, 4),
                "vec2" => (Kind::V2, 8, 8),
                "vec3" => (Kind::V3, 12, 16),
                "vec4" => (Kind::V4, 16, 16),
                "int" => (Kind::I, 4, 4),
                "ivec2" => (Kind::I2, 8, 8),
                "mat3" => (Kind::M3, 48, 16),
                x => panic!("a setting of an unknown kind: {x}"),
            };
            at = at.next_multiple_of(align);
            slots.insert(name.to_string(), Slot { at, kind, n: count });
            at += size * count;
            if count > 1 {
                _ = writeln!(fields, " {ty} {name}[{count}];");
            } else {
                _ = writeln!(fields, " {ty} {name};");
            }
        }
    }
    body += rest;
    let body = body
        .replace("precision highp float; precision highp int; precision highp sampler3D; precision highp usampler2D;", "")
        .replace("in vec2 v_uv; out vec4 o;", "")
        .replace("vec4 S(sampler2D t, vec2 q){ return textureLod(t,(u_uv*vec3(q,1.)).xy,u_lod); }", "")
        // The steps between pixels, worked out exactly. Some drivers refuse to measure them inside a loop.
        .replace(
            "vec2 f=max(fwidth(u),1e-6);",
            "mat3 iv=u_inv[i]; vec2 du=(iv[0].xy-u*iv[0].z)/q.z,dv=(iv[1].xy-u*iv[1].z)/q.z; vec2 f=max(abs(du)+abs(dv),vec2(1e-6));",
        )
        .replace("dFdx(u)*", "du*")
        .replace("dFdy(u)*", "dv*")
        .replace("inverse(M)", "inv3(M)");
    let mut b = body;
    for (from, to) in [("S(u_tex,", "u_tex"), ("S(u_tex2,", "u_tex2")] {
        while let Some(k) = b.find(from) {
            let open = k + 1;
            let (a, end) = args(&b, open);
            let new = format!("textureLod({to},(u_uv*vec3({},1.)).xy,u_lod)", a[1]);
            b.replace_range(k..=end, &new);
        }
    }
    // texture(t, p) -> textureLod(sampler2D(t, smp), p, 0.), and the like. Pictures that have smaller copies say which one they want.
    for name in ["texture", "textureLod", "texelFetch", "textureSize"] {
        let mut i = 0;
        while let Some(k) = call(&b, name, i) {
            let open = k + name.len();
            let (a, end) = args(&b, open);
            let t = a[0].trim();
            i = k + 4;
            let Some(tex) = textures.iter().find(|x| x.name == t) else { continue };
            let s = if tex.cube { "sampler3D" } else { "sampler2D" };
            let mut new = format!("{}({s}({t},smp)", if name == "texture" { "textureLod" } else { name });
            for x in &a[1..] {
                new += ",";
                new += x;
            }
            if name == "texture" {
                new += ",0.";
            }
            new += ")";
            b.replace_range(k..=end, &new);
        }
    }
    let used = |n: &str| {
        let mut i = 0;
        while let Some(k) = b[i..].find(n) {
            let (a, z) = (i + k, i + k + n.len());
            if !b[..a].chars().next_back().is_some_and(is_word) && !b[z..].chars().next().is_some_and(is_word) {
                return true;
            }
            i = z;
        }
        false
    };
    textures.retain(|t| used(&t.name));
    let mut s = String::from("#version 450\nlayout(location=0) in vec2 v_uv; layout(location=0) out vec4 o;\n");
    if at > 0 {
        _ = writeln!(s, "layout(set=0,binding=0,std140) uniform Settings {{\n{fields}}};");
    }
    s += "layout(set=0,binding=1) uniform sampler smp;\n";
    for (i, t) in textures.iter().enumerate() {
        _ = writeln!(s, "layout(set=0,binding={}) uniform {} {};", i + 2, if t.cube { "texture3D" } else { "texture2D" }, t.name);
    }
    if b.contains("inv3(") {
        s += "mat3 inv3(mat3 m){ vec3 a=cross(m[1],m[2]),b=cross(m[2],m[0]),c=cross(m[0],m[1]); return transpose(mat3(a,b,c))*(1./dot(m[0],a)); }\n";
    }
    s += &b;
    Program { source: s, slots, size: at.next_multiple_of(16), textures }
}

/// The language that the graphics library reads.
pub fn to_wgsl(source: &str) -> Result<String, String> {
    let mut f = naga::front::glsl::Frontend::default();
    let m = f.parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), source).map_err(|e| e.emit_to_string(source))?;
    let i = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
        .validate(&m)
        .map_err(|e| e.emit_to_string(source))?;
    naga::back::wgsl::write_string(&m, &i, naga::back::wgsl::WriterFlags::empty()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_program_is_understood() {
        let mut bad = 0;
        for (name, src) in crate::looks::programs() {
            let p = translate(&src);
            let mut f = naga::front::glsl::Frontend::default();
            let m = match f.parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), &p.source) {
                Ok(m) => m,
                Err(e) => {
                    bad += 1;
                    println!("{name}: {}", e.emit_to_string(&p.source));
                    continue;
                }
            };
            let v = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default()).validate(&m);
            match v {
                Err(e) => {
                    bad += 1;
                    println!("{name}: {}", e.emit_to_string(&p.source));
                }
                Ok(info) => {
                    // The form that Windows gets.
                    let mut out = String::new();
                    let o = naga::back::hlsl::Options { fake_missing_bindings: true, ..Default::default() };
                    let po = Default::default();
                    if let Err(e) = naga::back::hlsl::Writer::new(&mut out, &o, &po).write(&m, &info, None) {
                        bad += 1;
                        println!("{name} for Windows: {e}");
                    }
                    // To see what Microsoft's compiler makes of them.
                    if let Ok(d) = std::env::var("MPP_HLSL") {
                        std::fs::write(format!("{d}/{name}.hlsl"), &out).unwrap();
                    }
                }
            }
        }
        assert_eq!(bad, 0);
    }
}
