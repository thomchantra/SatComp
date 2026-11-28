//! Values on the command line: parsed in the parameter's own unit (`-1dB`, `2k`, `80ms`, `30%`, `4:1`, choice names, on / off)
//! and formatted back the way the plug-in displays them.

use satcomp_dsp::paramspec::{Kind, ParamSpec};

/// A choice name or typed value reduced to lowercase letters, digits and `.` / `-` / `+` signs of numbers, so `L-SHF`, `l-shf`
/// and `lshf` compare equal (punctuation and spaces never matter in a name).
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `text` as a plain value of `s` (in its unit). Out of range is an error, never clamped, so a typo cannot pass silently.
pub fn parse(s: &ParamSpec, text: &str) -> Result<f32, String> {
    let t = text.trim();
    let v = match s.kind {
        Kind::Bool => match t.to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" => 1.0,
            "off" | "false" | "no" | "0" => 0.0,
            _ => return Err(format!("{}: '{t}' is not a switch value (on / off)", s.id)),
        },
        Kind::Int => {
            let k = norm(t);
            if let Some(i) = s.choices.iter().position(|c| norm(c) == k) {
                s.min + i as f32
            } else {
                match t.parse::<f32>() {
                    Ok(n) if n.fract() == 0.0 => n,
                    _ => return Err(format!("{}: '{t}' is not one of {}", s.id, choices_hint(s))),
                }
            }
        }
        Kind::Float => number_with_unit(s, t)?,
    };
    if !(v >= s.min && v <= s.max) {
        return Err(format!(
            "{}: {t} is outside {} .. {}",
            s.id,
            format(s, s.min),
            format(s, s.max)
        ));
    }
    Ok(v)
}

fn choices_hint(s: &ParamSpec) -> String {
    if s.choices.is_empty() {
        format!("{} .. {}", s.min, s.max)
    } else {
        s.choices.join(", ")
    }
}

/// A number with an optional unit suffix that fits the parameter's unit (`k` / `kHz` for Hz, `s` for ms, `:1` for a ratio).
fn number_with_unit(s: &ParamSpec, t: &str) -> Result<f32, String> {
    let split = t
        .char_indices()
        .find(|&(i, c)| {
            i > 0
                && !(c.is_ascii_digit()
                    || c == '.'
                    || ((c == 'e' || c == 'E')
                        && t[i + 1..]
                            .starts_with(|d: char| d.is_ascii_digit() || d == '-' || d == '+'))
                    || ((c == '-' || c == '+') && matches!(t.as_bytes()[i - 1], b'e' | b'E')))
        })
        .map(|(i, _)| i)
        .unwrap_or(t.len());
    let (num, suffix) = t.split_at(split);
    let n: f32 = num
        .trim()
        .parse()
        .map_err(|_| format!("{}: '{t}' is not a number", s.id))?;
    let suf = suffix.trim().to_ascii_lowercase();
    let unit = s.unit.to_ascii_lowercase();
    let scale = match (unit.as_str(), suf.as_str()) {
        (_, "") => 1.0,
        (u, x) if u == x => 1.0,
        ("hz", "k") | ("hz", "khz") => 1000.0,
        ("ms", "s") => 1000.0,
        ("", ":1") => 1.0,
        _ => {
            let want = if s.unit.is_empty() {
                "no unit".to_string()
            } else {
                s.unit.to_string()
            };
            return Err(format!(
                "{}: '{t}' has the wrong unit (this parameter takes {want})",
                s.id
            ));
        }
    };
    Ok(n * scale)
}

/// The value as the plug-in shows it: a choice name, on / off, or the number at the parameter's resolution with its unit.
pub fn format(s: &ParamSpec, v: f32) -> String {
    match s.kind {
        Kind::Bool => (if v > 0.5 { "on" } else { "off" }).to_string(),
        Kind::Int => {
            let i = (v - s.min).round() as usize;
            s.choices
                .get(i)
                .map(|c| c.to_string())
                .unwrap_or_else(|| format!("{}", v.round() as i64))
        }
        Kind::Float => {
            let dec = if s.step <= 0.0 {
                2
            } else {
                ((-s.step.log10()).ceil().max(0.0)) as usize
            };
            if s.unit.is_empty() {
                format!("{v:.dec$}")
            } else {
                format!("{v:.dec$} {}", s.unit)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use satcomp_dsp::paramspec::Kind;

    const DB: ParamSpec = ParamSpec {
        slot: 1,
        id: "ceiling",
        name: "Ceiling",
        kind: Kind::Float,
        min: -24.0,
        max: 0.0,
        default: -0.3,
        step: 0.1,
        unit: "dB",
        choices: &[],
    };
    const HZ: ParamSpec = ParamSpec {
        slot: 2,
        id: "freq",
        name: "Freq",
        kind: Kind::Float,
        min: 20.0,
        max: 20000.0,
        default: 1000.0,
        step: 1.0,
        unit: "Hz",
        choices: &[],
    };
    const MS: ParamSpec = ParamSpec {
        slot: 3,
        id: "release",
        name: "Release",
        kind: Kind::Float,
        min: 5.0,
        max: 500.0,
        default: 80.0,
        step: 1.0,
        unit: "ms",
        choices: &[],
    };
    const RATIO: ParamSpec = ParamSpec {
        slot: 4,
        id: "ratio",
        name: "Ratio",
        kind: Kind::Float,
        min: 1.0,
        max: 20.0,
        default: 4.0,
        step: 0.1,
        unit: "",
        choices: &[],
    };
    const TYPE: ParamSpec = ParamSpec {
        slot: 5,
        id: "s1_b1_type",
        name: "Type",
        kind: Kind::Int,
        min: 0.0,
        max: 3.0,
        default: 2.0,
        step: 1.0,
        unit: "",
        choices: &["HPF", "LPF", "L-SHF", "H-SHF"],
    };
    const ON: ParamSpec = ParamSpec {
        slot: 6,
        id: "lim_on",
        name: "Limiter",
        kind: Kind::Bool,
        min: 0.0,
        max: 1.0,
        default: 1.0,
        step: 1.0,
        unit: "",
        choices: &[],
    };

    #[test]
    fn numbers_take_their_own_unit_and_its_spellings() {
        assert_eq!(parse(&DB, "-1").unwrap(), -1.0);
        assert_eq!(parse(&DB, "-1dB").unwrap(), -1.0);
        assert_eq!(parse(&DB, "-1.5 db").unwrap(), -1.5);
        assert_eq!(parse(&HZ, "2k").unwrap(), 2000.0);
        assert_eq!(parse(&HZ, "2.5kHz").unwrap(), 2500.0);
        assert_eq!(parse(&HZ, "1e3").unwrap(), 1000.0);
        assert_eq!(parse(&MS, "0.08s").unwrap(), 80.0);
        assert_eq!(parse(&RATIO, "4:1").unwrap(), 4.0);
        assert!(parse(&DB, "2k").unwrap_err().contains("wrong unit"));
        assert!(parse(&MS, "80Hz").unwrap_err().contains("takes ms"));
        assert!(parse(&DB, "abc").unwrap_err().contains("not a number"));
    }

    #[test]
    fn out_of_range_is_an_error_not_a_clamp() {
        assert!(parse(&DB, "+1dB")
            .unwrap_err()
            .contains("outside -24.0 dB .. 0.0 dB"));
        assert!(parse(&HZ, "30k").is_err());
    }

    #[test]
    fn choices_by_name_ignoring_case_and_punctuation_or_by_index() {
        assert_eq!(parse(&TYPE, "l-shf").unwrap(), 2.0);
        assert_eq!(parse(&TYPE, "LSHF").unwrap(), 2.0);
        assert_eq!(parse(&TYPE, "1").unwrap(), 1.0);
        assert!(parse(&TYPE, "bell")
            .unwrap_err()
            .contains("HPF, LPF, L-SHF, H-SHF"));
        assert!(parse(&TYPE, "4").is_err());
        assert_eq!(parse(&ON, "off").unwrap(), 0.0);
        assert!(parse(&ON, "maybe").is_err());
    }

    #[test]
    fn formatting_follows_the_display() {
        assert_eq!(format(&DB, -1.0), "-1.0 dB");
        assert_eq!(format(&HZ, 2000.0), "2000 Hz");
        assert_eq!(format(&RATIO, 4.0), "4.0");
        assert_eq!(format(&TYPE, 3.0), "H-SHF");
        assert_eq!(format(&ON, 0.0), "off");
    }
}
