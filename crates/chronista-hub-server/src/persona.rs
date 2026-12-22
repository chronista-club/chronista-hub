//! `CreoPersona` v1 の純粋な検証（DB・ネットワークに触れない）。
//!
//! 共通契約 v1 の正本は creo `mem_1CiExojnWA9R9RJ65vCAfL`。値域は `@chronista-club/creo-character` の
//! `validatePersona` と揃え、そのうえで Hub は保存の正本として **fail-closed** に倒す:
//! 未知のキー・NaN/Infinity（JSON に載らない）・制御文字・16 KiB 超は全部拒否する。
//! 通ったものは決まった形（既知キーだけ、`name` は trim 済み、`typeId` 省略は `creo-cloud`）に
//! 正規化して返し、DB にはその JSON 文字列を保存する。spec 06 / design 08。

use serde_json::{Map, Value, json};

/// JSON 全体（受け取った形のまま直列化したバイト数）の上限。
pub const MAX_PERSONA_BYTES: usize = 16 * 1024;
pub const SCHEMA_VERSION: u64 = 1;
pub const DEFAULT_TYPE_ID: &str = "creo-cloud";
pub const MAX_NAME_CHARS: usize = 64;
pub const MOUTH_STYLES: [&str; 4] = ["smile", "cat", "line", "dot"];

/// 検証で見つかった問題（全部を列挙する）。`Display` は Unison の `{ error }` にそのまま載る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaError {
    pub errors: Vec<String>,
}

impl std::fmt::Display for PersonaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid persona: {}", self.errors.join("; "))
    }
}

impl std::error::Error for PersonaError {}

type Rule = fn(f64) -> bool;

fn non_neg(v: f64) -> bool {
    (0.0..=1000.0).contains(&v)
}
fn pos(v: f64) -> bool {
    v > 0.0 && v <= 10000.0
}
fn unit(v: f64) -> bool {
    (0.0..=1.0).contains(&v)
}
fn pos_unit(v: f64) -> bool {
    v > 0.0 && v <= 1.0
}
fn size5(v: f64) -> bool {
    v > 0.0 && v <= 5.0
}
fn scale50(v: f64) -> bool {
    v > 0.0 && v <= 50.0
}

/// creo-character `MOTION_FIELD_RULES` と同じ表。
const MOTION_RULES: &[(&str, &[(&str, Rule)])] = &[
    (
        "breath",
        &[
            ("daySpeed", non_neg),
            ("nightSpeed", non_neg),
            ("amp", non_neg),
        ],
    ),
    (
        "sway",
        &[
            ("daySpeed", non_neg),
            ("nightSpeed", non_neg),
            ("ampZ", non_neg),
            ("ampX", non_neg),
        ],
    ),
    (
        "tail",
        &[
            ("speed", non_neg),
            ("amp", non_neg),
            ("tipAmp", non_neg),
            ("tipShift", non_neg),
        ],
    ),
    (
        "blink",
        &[
            ("intervalMin", pos),
            ("intervalMax", pos),
            ("durationMs", pos),
        ],
    ),
    (
        "gaze",
        &[
            ("ampX", non_neg),
            ("speedX", non_neg),
            ("ampY", non_neg),
            ("speedY", non_neg),
        ],
    ),
    (
        "cheek",
        &[
            ("brightness", non_neg),
            ("amp", non_neg),
            ("speed", non_neg),
        ],
    ),
    ("noise", &[("day", non_neg), ("night", non_neg)]),
    (
        "intro",
        &[
            ("riseDuration", pos),
            ("faceRevealDuration", pos),
            ("fadeFraction", pos_unit),
            ("opacity", unit),
            ("transmittance", unit),
            ("transmittanceBoost", unit),
        ],
    ),
    ("night", &[("after", unit), ("before", unit)]),
];

pub fn is_valid_type_id(s: &str) -> bool {
    let b = s.as_bytes();
    let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    !b.is_empty() && b.len() <= 32 && ok(&b[0]) && b[1..].iter().all(|c| ok(c) || *c == b'-')
}

pub fn is_valid_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// 1 個の object を、許可キーの表と照らしながら読む小道具。
struct Obj<'m, 'e> {
    path: String,
    map: &'m Map<String, Value>,
    errors: &'e mut Vec<String>,
}

impl<'m, 'e> Obj<'m, 'e> {
    fn open(
        path: &str,
        v: Option<&'m Value>,
        allowed: &[&str],
        errors: &'e mut Vec<String>,
    ) -> Option<Self> {
        let Some(map) = v.and_then(Value::as_object) else {
            errors.push(format!("{path} must be an object"));
            return None;
        };
        for k in map.keys() {
            if !allowed.contains(&k.as_str()) {
                errors.push(format!("{path}.{k} is unknown"));
            }
        }
        Some(Self {
            path: path.to_string(),
            map,
            errors,
        })
    }

    fn hex(&mut self, key: &str) -> Value {
        match self.map.get(key).and_then(Value::as_str) {
            Some(s) if is_valid_hex_color(s) => json!(s),
            _ => {
                self.errors
                    .push(format!("{}.{key} must be #RRGGBB", self.path));
                Value::Null
            }
        }
    }

    fn num(&mut self, key: &str, rule: Rule, range: &str) -> Value {
        match self.map.get(key).and_then(Value::as_f64) {
            Some(v) if v.is_finite() && rule(v) => self.map[key].clone(),
            _ => {
                self.errors.push(format!(
                    "{}.{key} must be a finite number in {range}",
                    self.path
                ));
                Value::Null
            }
        }
    }
}

/// 名前に置けない文字。trim **より前**に全体を見る。
/// - Cc（タブ・改行・NEL を含む）、BOM（U+FEFF）、行・段落区切り（U+2028/2029）:
///   Rust の `str::trim` と JS の `String.prototype.trim` で扱いが割れる文字をここで落とし、両側の判定を揃える
/// - bidi の上書き・埋め込み・分離（U+202A..=202E、U+2066..=2069）: 公開される名前の見た目を偽装できる
///
/// ZWJ（U+200D）は絵文字の合字に要るので通す。
pub fn is_forbidden_name_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{feff}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// ゼロ幅・不可視の書式文字と、空白に見える U+2800 BRAILLE PATTERN BLANK（mako 裁定 2026-12-22）。名前に混ざるのは構わない（ZWJ 合字・異体字セレクタ付き絵文字）が、
/// これと空白だけでできた名前は「見えない名前」として拒否する。正本は `tests/fixtures/invisible-name-chars.json`
/// （Web の `persona/model.ts` の `INVISIBLE_OR_SPACE` とも、テストで全コードポイントを突き合わせる）。
pub fn is_invisible_name_char(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2060}'..='\u{2064}'
            | '\u{206a}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{ffa0}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

fn check_name(v: Option<&Value>, path: &str, errors: &mut Vec<String>) -> Option<String> {
    let Some(s) = v.and_then(Value::as_str) else {
        errors.push(format!("{path} must be a string"));
        return None;
    };
    if s.chars().any(is_forbidden_name_char) {
        errors.push(format!(
            "{path} must not contain control, BOM, line separator or bidi characters"
        ));
        return None;
    }
    let t = s.trim();
    if t.is_empty() {
        errors.push(format!("{path} must not be blank"));
        None
    } else if t
        .chars()
        .all(|c| c.is_whitespace() || is_invisible_name_char(c))
    {
        errors.push(format!("{path} must contain a visible character"));
        None
    } else if t.chars().count() > MAX_NAME_CHARS {
        errors.push(format!(
            "{path} must be {MAX_NAME_CHARS} characters or fewer"
        ));
        None
    } else {
        Some(t.to_string())
    }
}

fn check_style(v: Option<&Value>, errors: &mut Vec<String>) -> Value {
    const KEYS: &[&str] = &["name", "cloud", "eye", "mouth", "cheek", "accent", "scale"];
    let Some(mut s) = Obj::open("style", v, KEYS, errors) else {
        return Value::Null;
    };
    let mut out = Map::new();
    // CUStyle.name は省略可（creo-character は型の名前で補う）。あれば persona.name と同じ規則。
    if let Some(name) = s.map.get("name")
        && let Some(n) = check_name(Some(name), "style.name", s.errors)
    {
        out.insert("name".into(), json!(n));
    }
    out.insert("scale".into(), s.num("scale", scale50, "(0, 50]"));
    if let Some(accent) = s.map.get("accent") {
        match accent.as_str() {
            Some(a) if is_valid_hex_color(a) => {
                out.insert("accent".into(), json!(a));
            }
            _ => s.errors.push("style.accent must be #RRGGBB".into()),
        }
    }
    let (map, errors) = (s.map, s.errors);

    let mut sub = |key: &str, allowed: &[&str], f: &mut dyn FnMut(&mut Obj<'_, '_>) -> Value| {
        let path = format!("style.{key}");
        let value = match Obj::open(&path, map.get(key), allowed, errors) {
            Some(mut o) => f(&mut o),
            None => Value::Null,
        };
        out.insert(key.to_string(), value);
    };
    sub(
        "cloud",
        &["body", "face", "back"],
        &mut |o| json!({ "body": o.hex("body"), "face": o.hex("face"), "back": o.hex("back") }),
    );
    sub(
        "eye",
        &["iris", "pupil", "size", "pupilSize", "highlightOpacity"],
        &mut |o| {
            json!({
                "iris": o.hex("iris"),
                "pupil": o.hex("pupil"),
                "size": o.num("size", size5, "(0, 5]"),
                "pupilSize": o.num("pupilSize", size5, "(0, 5]"),
                "highlightOpacity": o.num("highlightOpacity", unit, "[0, 1]"),
            })
        },
    );
    sub("mouth", &["style", "color", "size"], &mut |o| {
        let style = match o.map.get("style").and_then(Value::as_str) {
            Some(m) if MOUTH_STYLES.contains(&m) => json!(m),
            _ => {
                o.errors
                    .push("style.mouth.style must be smile | cat | line | dot".into());
                Value::Null
            }
        };
        json!({ "style": style, "color": o.hex("color"), "size": o.num("size", size5, "(0, 5]") })
    });
    sub(
        "cheek",
        &["color", "opacity"],
        &mut |o| json!({ "color": o.hex("color"), "opacity": o.num("opacity", unit, "[0, 1]") }),
    );
    Value::Object(out)
}

fn check_motion(v: &Value, errors: &mut Vec<String>) -> Value {
    let groups: Vec<&str> = MOTION_RULES.iter().map(|(g, _)| *g).collect();
    let Some(m) = Obj::open("motion", Some(v), &groups, errors) else {
        return Value::Null;
    };
    let (map, errors) = (m.map, m.errors);
    let mut out = Map::new();
    for (group, rules) in MOTION_RULES {
        let Some(raw) = map.get(*group) else { continue };
        let path = format!("motion.{group}");
        let fields: Vec<&str> = rules.iter().map(|(f, _)| *f).collect();
        let Some(mut o) = Obj::open(&path, Some(raw), &fields, errors) else {
            continue;
        };
        let mut clean = Map::new();
        for (field, rule) in *rules {
            if o.map.contains_key(*field) {
                clean.insert((*field).to_string(), o.num(field, *rule, "its valid range"));
            }
        }
        out.insert((*group).to_string(), Value::Object(clean));
    }
    Value::Object(out)
}

/// 受け取った `CreoPersona` v1 を検証し、正規化した値を返す（fail-closed）。
pub fn validate_persona(raw: &Value) -> Result<Value, PersonaError> {
    let fail = |e: String| PersonaError { errors: vec![e] };
    // 大きさは中身を読む前に測る（巨大入力を深く歩かない）。
    let bytes = serde_json::to_vec(raw).map_err(|e| fail(format!("not serializable: {e}")))?;
    if bytes.len() > MAX_PERSONA_BYTES {
        return Err(fail(format!(
            "persona exceeds {MAX_PERSONA_BYTES} bytes ({} bytes)",
            bytes.len()
        )));
    }
    let mut errors = Vec::new();
    const KEYS: &[&str] = &[
        "schemaVersion",
        "typeId",
        "name",
        "style",
        "temperament",
        "motion",
        "seed",
    ];
    let Some(top) = Obj::open("persona", Some(raw), KEYS, &mut errors) else {
        return Err(PersonaError { errors });
    };
    let map = top.map;

    if map.get("schemaVersion").and_then(Value::as_u64) != Some(SCHEMA_VERSION) {
        errors.push("schemaVersion must be 1".into());
    }
    let type_id = match map.get("typeId") {
        None => Some(DEFAULT_TYPE_ID.to_string()),
        Some(Value::String(t)) if is_valid_type_id(t) => Some(t.clone()),
        Some(_) => {
            errors.push("typeId must match ^[a-z0-9][a-z0-9-]{0,31}$".into());
            None
        }
    };
    let name = check_name(map.get("name"), "name", &mut errors);
    let style = check_style(map.get("style"), &mut errors);
    let temperament = match Obj::open(
        "temperament",
        map.get("temperament"),
        &["kimochi", "tension", "natsuki"],
        &mut errors,
    ) {
        Some(mut t) => json!({
            "kimochi": t.num("kimochi", unit, "[0, 1]"),
            "tension": t.num("tension", unit, "[0, 1]"),
            "natsuki": t.num("natsuki", unit, "[0, 1]"),
        }),
        None => Value::Null,
    };
    let seed = match map.get("seed").and_then(Value::as_u64) {
        Some(n) if u32::try_from(n).is_ok() => json!(n),
        _ => {
            errors.push(format!("seed must be an integer in 0..={}", u32::MAX));
            Value::Null
        }
    };
    let motion = map.get("motion").map(|m| check_motion(m, &mut errors));

    if !errors.is_empty() {
        return Err(PersonaError { errors });
    }
    let mut out = json!({
        "schemaVersion": SCHEMA_VERSION,
        "typeId": type_id,
        "name": name,
        "style": style,
        "temperament": temperament,
        "seed": seed,
    });
    if let Some(m) = motion {
        out["motion"] = m;
    }
    Ok(out)
}

/// DB に残っている JSON 文字列を読み戻す。壊れていたら（手で書き換えられた等）出さない。
pub fn parse_stored(raw: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(raw).ok()?;
    validate_persona(&v).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "schemaVersion": 1,
            "typeId": "creo-cloud",
            "name": "Creo",
            "style": {
                "name": "Creo",
                "cloud": { "body": "#f06292", "face": "#ffd1dc", "back": "#8469a9" },
                "eye": { "iris": "#a07828", "pupil": "#2a1a08", "size": 0.16, "pupilSize": 0.05, "highlightOpacity": 0.95 },
                "mouth": { "style": "smile", "color": "#2d2235", "size": 0.32 },
                "cheek": { "color": "#ff99bb", "opacity": 0.5 },
                "scale": 4.8
            },
            "temperament": { "kimochi": 0.5, "tension": 0.5, "natsuki": 0.5 },
            "motion": {},
            "seed": 1
        })
    }

    fn errs(v: &Value) -> Vec<String> {
        validate_persona(v).expect_err("must be rejected").errors
    }

    fn with(path: &[&str], value: Value) -> Value {
        let mut v = sample();
        let mut cur = &mut v;
        for p in &path[..path.len() - 1] {
            cur = &mut cur[*p];
        }
        cur[path[path.len() - 1]] = value;
        v
    }

    fn without(path: &[&str]) -> Value {
        let mut v = sample();
        let mut cur = &mut v;
        for p in &path[..path.len() - 1] {
            cur = &mut cur[*p];
        }
        cur.as_object_mut().unwrap().remove(path[path.len() - 1]);
        v
    }

    #[test]
    fn contract_sample_round_trips_unchanged() {
        assert_eq!(validate_persona(&sample()).unwrap(), sample());
    }

    #[test]
    fn normalized_output_is_a_fixed_point() {
        let once = validate_persona(&with(&["name"], json!("  Mochi  "))).unwrap();
        assert_eq!(once["name"], "Mochi");
        assert_eq!(validate_persona(&once).unwrap(), once);
    }

    #[test]
    fn type_id_defaults_to_creo_cloud_and_follows_the_pattern() {
        assert_eq!(
            validate_persona(&without(&["typeId"])).unwrap()["typeId"],
            "creo-cloud"
        );
        let max = "a".repeat(32);
        assert!(validate_persona(&with(&["typeId"], json!(max))).is_ok());
        for bad in [
            json!("a".repeat(33)),
            json!("-cat"),
            json!("Cat"),
            json!(""),
            json!("creo_cat"),
            json!(null),
            json!(1),
        ] {
            assert!(
                errs(&with(&["typeId"], bad.clone()))[0].starts_with("typeId"),
                "{bad}"
            );
        }
    }

    #[test]
    fn schema_version_is_required_and_must_be_one() {
        assert_eq!(
            errs(&without(&["schemaVersion"])),
            ["schemaVersion must be 1"]
        );
        for bad in [json!(2), json!("1"), json!(1.5), json!(0)] {
            assert_eq!(
                errs(&with(&["schemaVersion"], bad)),
                ["schemaVersion must be 1"]
            );
        }
    }

    #[test]
    fn name_is_trimmed_counted_in_chars_and_rejects_blank_or_control() {
        let exact = "あ".repeat(MAX_NAME_CHARS);
        assert!(validate_persona(&with(&["name"], json!(exact))).is_ok());
        let long = "あ".repeat(MAX_NAME_CHARS + 1);
        assert!(errs(&with(&["name"], json!(long)))[0].contains("64 characters"));
        assert!(errs(&with(&["name"], json!("   ")))[0].contains("blank"));
        assert!(errs(&with(&["name"], json!("a\u{0}b")))[0].contains("control"));
        assert!(errs(&with(&["name"], json!(5)))[0].contains("string"));
        assert!(errs(&without(&["name"]))[0].contains("string"));
    }

    #[test]
    fn invisible_or_bidi_characters_are_rejected_before_trim() {
        // Rust と JS で trim の定義が違う文字（BOM・NEL）は、trim より前に拒否して両側を揃える。
        for bad in [
            "\u{feff}",
            "\u{feff}Creo",
            "abc\u{85}",
            "a\tb",
            "\u{202e}evil",
            "x\u{2066}y",
            "x\u{2028}y",
        ] {
            assert!(
                errs(&with(&["name"], json!(bad)))[0].contains("must not contain"),
                "{bad:?}"
            );
        }
        // 合字の ZWJ（絵文字の家族など）は通す。
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert!(validate_persona(&with(&["name"], json!(family))).is_ok());
        assert!(errs(&with(&["style", "name"], json!("\u{feff}")))[0].contains("style.name"));
    }

    #[test]
    fn names_made_only_of_invisible_format_characters_are_rejected() {
        // mako 裁定（2026-12-22）: ゼロ幅・不可視書式文字だけの名前は禁止。空白と混ぜても同じ。
        for bad in [
            "\u{200b}",
            "\u{200c}\u{200d}",
            "\u{200e}\u{200f}",
            "\u{2060}",
            "\u{2061}\u{2062}\u{2063}\u{2064}",
            "\u{00ad}",
            "\u{034f}",
            "\u{061c}",
            "\u{180e}",
            "\u{3164}",
            "\u{fe0f}",
            "\u{fff9}\u{fffb}",
            "\u{2800}",
            "\u{13430}",
            "\u{1bca0}\u{1bca3}",
            "\u{1d173}\u{1d17a}",
            " \u{200b} \u{3000}\u{2060} ",
        ] {
            for path in [&["name"][..], &["style", "name"][..]] {
                let e = errs(&with(path, json!(bad)));
                assert!(
                    e.len() == 1 && e[0].contains("visible character"),
                    "{path:?} {bad:?} -> {e:?}"
                );
            }
        }
        // 可視の文字が 1 つでもあれば通す（ZWJ 合字・異体字セレクタ付き絵文字・ゼロ幅を挟んだ名前）。
        for ok in [
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{2764}\u{fe0f}",
            "Cre\u{200b}o",
            "\u{00ad}a",
        ] {
            assert!(
                validate_persona(&with(&["name"], json!(ok))).is_ok(),
                "{ok:?}"
            );
            assert!(
                validate_persona(&with(&["style", "name"], json!(ok))).is_ok(),
                "style {ok:?}"
            );
        }
    }

    #[test]
    fn invisible_set_matches_the_shared_fixture_at_every_code_point() {
        // 正本は tests/fixtures/invisible-name-chars.json。hub-web の persona.test.ts も同じ fixture と全走査で突き合わせる。
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/invisible-name-chars.json"))
                .unwrap();
        let ranges: Vec<(u32, u32)> = fixture["ranges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let hex = |i: usize| u32::from_str_radix(r[i].as_str().unwrap(), 16).unwrap();
                (hex(0), hex(1))
            })
            .collect();
        let mismatches: Vec<String> = (0..=0x10_ffff_u32)
            .filter_map(char::from_u32)
            .filter(|&c| {
                let expected = ranges.iter().any(|&(a, b)| (a..=b).contains(&(c as u32)));
                is_invisible_name_char(c) != expected
            })
            .take(10)
            .map(|c| format!("U+{:04X}", c as u32))
            .collect();
        assert!(mismatches.is_empty(), "{mismatches:?}");
    }

    #[test]
    fn decimals_round_trip_exactly_through_text() {
        // float_roundtrip: JS の Number を JSON で受けて、同じ 64bit 値のまま返す（保存して読み直しても揺れない）。
        for text in [
            "0.09640140678138559",
            "2.3827742663284912e-7",
            "0.30000000000000004",
            "0.1",
        ] {
            let raw = format!(r#"{{"v": {text}}}"#);
            let v: Value = serde_json::from_str(&raw).unwrap();
            let expected: f64 = text.parse().unwrap();
            assert_eq!(
                v["v"].as_f64().unwrap().to_bits(),
                expected.to_bits(),
                "{text}"
            );
            let again: Value = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
            assert_eq!(again, v, "{text}");
        }
    }

    #[test]
    fn temperament_axes_are_closed_unit_interval() {
        for ok in [0.0, 1.0, 0.25] {
            assert!(validate_persona(&with(&["temperament", "kimochi"], json!(ok))).is_ok());
        }
        for bad in [json!(-0.0001), json!(1.0001), json!("0.5"), json!(null)] {
            assert_eq!(
                errs(&with(&["temperament", "tension"], bad)),
                ["temperament.tension must be a finite number in [0, 1]"]
            );
        }
        assert!(errs(&without(&["temperament", "natsuki"]))[0].contains("natsuki"));
        assert!(errs(&with(&["temperament", "mood"], json!(0.5)))[0].contains("unknown"));
    }

    #[test]
    fn seed_is_u32_integer() {
        assert!(validate_persona(&with(&["seed"], json!(0))).is_ok());
        assert!(validate_persona(&with(&["seed"], json!(u32::MAX))).is_ok());
        for bad in [
            json!(u64::from(u32::MAX) + 1),
            json!(-1),
            json!(1.5),
            json!("1"),
        ] {
            assert!(
                errs(&with(&["seed"], bad.clone()))[0].starts_with("seed"),
                "{bad}"
            );
        }
    }

    #[test]
    fn style_colors_must_be_six_digit_hex() {
        assert!(validate_persona(&with(&["style", "cloud", "body"], json!("#ABCDEF"))).is_ok());
        for bad in ["#fff", "f06292", "#f06292ff", "#g06292", "red"] {
            assert_eq!(
                errs(&with(&["style", "cloud", "body"], json!(bad))),
                ["style.cloud.body must be #RRGGBB"]
            );
        }
        assert!(validate_persona(&with(&["style", "accent"], json!("#123456"))).is_ok());
        assert_eq!(
            errs(&with(&["style", "accent"], json!("url(x)"))),
            ["style.accent must be #RRGGBB"]
        );
    }

    #[test]
    fn style_numbers_follow_creo_character_ranges() {
        assert!(validate_persona(&with(&["style", "scale"], json!(50))).is_ok());
        assert!(errs(&with(&["style", "scale"], json!(50.01)))[0].contains("style.scale"));
        assert!(errs(&with(&["style", "scale"], json!(0)))[0].contains("style.scale"));
        assert!(validate_persona(&with(&["style", "eye", "size"], json!(5))).is_ok());
        assert!(errs(&with(&["style", "eye", "size"], json!(0)))[0].contains("eye.size"));
        assert!(
            errs(&with(&["style", "eye", "highlightOpacity"], json!(1.1)))[0]
                .contains("highlightOpacity")
        );
        assert!(errs(&with(&["style", "cheek", "opacity"], json!(-0.1)))[0].contains("cheek"));
        assert!(errs(&with(&["style", "mouth", "size"], json!(6)))[0].contains("mouth.size"));
    }

    #[test]
    fn mouth_style_is_one_of_four() {
        for ok in MOUTH_STYLES {
            assert!(validate_persona(&with(&["style", "mouth", "style"], json!(ok))).is_ok());
        }
        assert_eq!(
            errs(&with(&["style", "mouth", "style"], json!("grin"))),
            ["style.mouth.style must be smile | cat | line | dot"]
        );
    }

    #[test]
    fn style_name_is_optional_but_checked_when_present() {
        let v = validate_persona(&without(&["style", "name"])).unwrap();
        assert!(v["style"].get("name").is_none());
        assert!(errs(&with(&["style", "name"], json!("")))[0].contains("style.name"));
    }

    #[test]
    fn unknown_keys_are_rejected_at_every_level() {
        assert_eq!(
            errs(&with(&["__proto__"], json!({}))),
            ["persona.__proto__ is unknown"]
        );
        assert_eq!(
            errs(&with(&["style", "shader"], json!("x"))),
            ["style.shader is unknown"]
        );
        assert_eq!(
            errs(&with(&["style", "eye", "glow"], json!(1))),
            ["style.eye.glow is unknown"]
        );
        assert_eq!(
            errs(&with(&["motion"], json!({ "dance": {} }))),
            ["motion.dance is unknown"]
        );
        assert_eq!(
            errs(&with(&["motion"], json!({ "blink": { "wink": 1 } }))),
            ["motion.blink.wink is unknown"]
        );
    }

    #[test]
    fn motion_is_optional_and_range_checked() {
        let v = validate_persona(&without(&["motion"])).unwrap();
        assert!(v.get("motion").is_none());
        let ok =
            json!({ "blink": { "intervalMin": 1, "durationMs": 120 }, "night": { "after": 1 } });
        assert_eq!(
            validate_persona(&with(&["motion"], ok.clone())).unwrap()["motion"],
            ok
        );
        assert!(
            errs(&with(&["motion"], json!({ "blink": { "intervalMin": 0 } })))[0]
                .contains("motion.blink.intervalMin")
        );
        assert!(
            errs(&with(
                &["motion"],
                json!({ "intro": { "fadeFraction": 0 } })
            ))[0]
                .contains("fadeFraction")
        );
        assert!(errs(&with(&["motion"], json!([])))[0].contains("motion must be an object"));
        assert!(errs(&with(&["motion"], json!({ "sway": 1 })))[0].contains("motion.sway must be"));
    }

    #[test]
    fn non_object_inputs_are_rejected() {
        for bad in [json!(null), json!([]), json!("x"), json!(1)] {
            assert_eq!(errs(&bad), ["persona must be an object"]);
        }
        assert!(errs(&with(&["style"], json!(null)))[0].contains("style must be an object"));
    }

    #[test]
    fn size_limit_is_16_kib_of_the_received_json() {
        // name は 64 文字までなので、未知キーで大きさだけ稼ぐ（大きさの判定が先に効く）。
        let base = serde_json::to_vec(&sample()).unwrap().len();
        let pad = |n: usize| with(&["pad"], json!("x".repeat(n)));
        let overhead = serde_json::to_vec(&pad(0)).unwrap().len() - base;
        let at_limit = pad(MAX_PERSONA_BYTES - base - overhead);
        assert_eq!(
            serde_json::to_vec(&at_limit).unwrap().len(),
            MAX_PERSONA_BYTES
        );
        assert_eq!(errs(&at_limit), ["persona.pad is unknown"]);
        let over = pad(MAX_PERSONA_BYTES - base - overhead + 1);
        assert!(errs(&over)[0].starts_with("persona exceeds 16384 bytes"));
    }

    #[test]
    fn all_problems_are_listed_together() {
        let mut v = with(&["seed"], json!(-1));
        v["temperament"]["kimochi"] = json!(2);
        assert_eq!(errs(&v).len(), 2);
    }

    #[test]
    fn stored_json_is_revalidated_on_read() {
        let s = serde_json::to_string(&sample()).unwrap();
        assert_eq!(parse_stored(&s), Some(sample()));
        assert_eq!(parse_stored("{not json"), None);
        assert_eq!(parse_stored(r#"{"schemaVersion":2}"#), None);
    }

    #[test]
    fn nan_and_infinity_cannot_arrive_through_json() {
        for raw in ["NaN", "Infinity", "-Infinity", "1e400"] {
            let text = format!(r#"{{"seed": {raw}}}"#);
            assert!(serde_json::from_str::<Value>(&text).is_err(), "{raw}");
        }
    }
}
