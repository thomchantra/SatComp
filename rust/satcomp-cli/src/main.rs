//! satcomp: the family's command-line renderer (docs/CLI.md). Offline, headless, deterministic; written for agents and
//! scripts. Exit codes: 0 done, 1 bad arguments or settings, 2 input / output error, 3 non-finite render.

mod audio;
mod fx;
mod render;
mod value;

use fx::{PresetRef, Unit};
use satcomp_dsp::paramspec::Kind;
use serde_json::json;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

enum Fail {
    Args(String),
    Io(String),
    NonFinite(String),
}

impl Fail {
    fn code(&self) -> u8 {
        match self {
            Fail::Args(_) => 1,
            Fail::Io(_) => 2,
            Fail::NonFinite(_) => 3,
        }
    }
    fn msg(&self) -> &str {
        match self {
            Fail::Args(m) | Fail::Io(m) | Fail::NonFinite(m) => m,
        }
    }
}

const USAGE: &str = "usage:
  satcomp -i IN.(wav|flac|mp3|m4a|aac) -fx PLUGIN[:id=value,...] [id=value ...] [-p PRESET_FILE] [-sc KEY.wav] [-fx ...] -o OUT.wav [options]
  satcomp list [--json]
  satcomp params PLUGIN [--json]
  satcomp presets PLUGIN [--json]
  satcomp --version

options: --block N (512)  --tail SECONDS (0)  --start T  --duration T  --format wav|flac  --bits 16|24|32f  --no-dither  --tempo BPM (120)  --check  -y  -v
plug-ins: satcomp satxcomp satlim satdiff sateq satfilt   (values in real units: -1dB 2k 80ms 30% 4:1 x8 on off)
see docs/CLI.md";

/// One `-fx` of the chain as given: the plug-in, its preset, its settings in order, its key.
struct FxArg {
    name: String,
    preset: Option<(String, bool)>, // (name or path, is a file)
    sets: Vec<(String, String)>,
    key: Option<PathBuf>,
}

struct Opts {
    input: Option<String>,
    output: Option<String>,
    chain: Vec<FxArg>,
    block: usize,
    tail: f64,
    bits: Option<audio::Bits>,
    /// output format: from the extension, or --format (stdout: WAV unless --format flac)
    format: Option<String>,
    dither: bool,
    tempo: f64,
    /// render only from `start` seconds, for `duration` seconds (a time selection)
    start: f64,
    duration: Option<f64>,
    check: bool,
    overwrite: bool,
    verbose: bool,
}

fn parse_args(a: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts {
        input: None,
        output: None,
        chain: Vec::new(),
        block: 512,
        tail: 0.0,
        bits: None,
        format: None,
        dither: true,
        tempo: 120.0,
        start: 0.0,
        duration: None,
        check: false,
        overwrite: false,
        verbose: false,
    };
    let mut i = 0;
    let next = |i: &mut usize, flag: &str| -> Result<String, Fail> {
        *i += 1;
        a.get(*i)
            .cloned()
            .ok_or_else(|| Fail::Args(format!("{flag} needs a value")))
    };
    let num = |s: String, flag: &str| -> Result<f64, Fail> {
        s.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| Fail::Args(format!("{flag}: '{s}' is not a number")))
    };
    while i < a.len() {
        let t = a[i].as_str();
        match t {
            "-i" => o.input = Some(next(&mut i, t)?),
            "-o" => o.output = Some(next(&mut i, t)?),
            "-fx" => {
                let spec = next(&mut i, t)?;
                let (name, inline) = match spec.split_once(':') {
                    Some((n, rest)) => (n.to_string(), rest.to_string()),
                    None => (spec.clone(), String::new()),
                };
                let mut f = FxArg {
                    name: name.to_ascii_lowercase(),
                    preset: None,
                    sets: Vec::new(),
                    key: None,
                };
                for kv in inline.split(',').filter(|s| !s.trim().is_empty()) {
                    push_setting(&mut f, kv)?;
                }
                o.chain.push(f);
            }
            "-p" => {
                let path = next(&mut i, t)?;
                o.chain
                    .last_mut()
                    .ok_or_else(|| Fail::Args("-p must follow the -fx it belongs to".into()))?
                    .preset = Some((path, true));
            }
            "-sc" => {
                let path = next(&mut i, t)?;
                o.chain
                    .last_mut()
                    .ok_or_else(|| Fail::Args("-sc must follow the -fx it belongs to".into()))?
                    .key = Some(PathBuf::from(path));
            }
            "--block" => {
                let v = num(next(&mut i, t)?, t)?;
                if !(16.0..=65536.0).contains(&v) || v.fract() != 0.0 {
                    return Err(Fail::Args(
                        "--block takes a whole number of samples, 16 .. 65536".into(),
                    ));
                }
                o.block = v as usize;
            }
            "--tail" => {
                o.tail = num(next(&mut i, t)?, t)?;
                if !(0.0..=600.0).contains(&o.tail) {
                    return Err(Fail::Args("--tail takes 0 .. 600 seconds".into()));
                }
            }
            "--tempo" => {
                o.tempo = num(next(&mut i, t)?, t)?;
                if !(20.0..=999.0).contains(&o.tempo) {
                    return Err(Fail::Args("--tempo takes 20 .. 999 BPM".into()));
                }
            }
            "--start" => o.start = parse_time(&next(&mut i, t)?, t)?,
            "--duration" => {
                let d = parse_time(&next(&mut i, t)?, t)?;
                if d <= 0.0 {
                    return Err(Fail::Args("--duration must be longer than 0".into()));
                }
                o.duration = Some(d);
            }
            "--bits" => {
                let v = next(&mut i, t)?;
                o.bits =
                    Some(audio::Bits::parse(&v).ok_or_else(|| {
                        Fail::Args(format!("--bits takes 16, 24 or 32f, not '{v}'"))
                    })?);
            }
            "--format" => {
                let v = next(&mut i, t)?.to_ascii_lowercase();
                if v != "wav" && v != "flac" {
                    return Err(Fail::Args(format!("--format takes wav or flac, not '{v}' (convert to other formats with another tool)")));
                }
                o.format = Some(v);
            }
            "--no-dither" => o.dither = false,
            "--check" => o.check = true,
            "-y" => o.overwrite = true,
            "-v" | "--verbose" => o.verbose = true,
            _ if t.contains('=') && !t.starts_with('-') => {
                let f = o.chain.last_mut().ok_or_else(|| {
                    Fail::Args(format!(
                        "'{t}': a setting must follow the -fx it belongs to"
                    ))
                })?;
                push_setting(f, t)?;
            }
            _ => return Err(Fail::Args(format!("unknown argument '{t}'\n{USAGE}"))),
        }
        i += 1;
    }
    Ok(o)
}

/// Seconds from `12.5`, `1:02.5` (m:ss) or `1:02:03.5` (h:mm:ss).
fn parse_time(s: &str, flag: &str) -> Result<f64, Fail> {
    let bad = || Fail::Args(format!("{flag}: '{s}' is not a time (seconds, m:ss or h:mm:ss)"));
    let mut secs = 0.0;
    for part in s.split(':') {
        let v: f64 = part.trim().parse().map_err(|_| bad())?;
        if !v.is_finite() || v < 0.0 {
            return Err(bad());
        }
        secs = secs * 60.0 + v;
    }
    if s.split(':').count() > 3 {
        return Err(bad());
    }
    Ok(secs)
}

fn push_setting(f: &mut FxArg, kv: &str) -> Result<(), Fail> {
    let (k, v) = kv
        .split_once('=')
        .ok_or_else(|| Fail::Args(format!("{}: '{kv}' is not id=value", f.name)))?;
    let (k, v) = (k.trim(), v.trim());
    if k == "preset" {
        f.preset = Some((v.to_string(), false));
    } else {
        f.sets.push((k.to_string(), v.to_string()));
    }
    Ok(())
}

/// Build the chain: each plug-in at its defaults, its preset applied, then its settings in order, its key switch turned on.
fn build_chain(o: &Opts) -> Result<(Vec<Box<dyn Unit>>, Vec<Option<String>>), Fail> {
    if o.chain.is_empty() {
        return Err(Fail::Args(format!("no -fx given\n{USAGE}")));
    }
    let mut units = Vec::new();
    let mut presets = Vec::new();
    for f in &o.chain {
        let mut u = fx::make(&f.name).ok_or_else(|| {
            Fail::Args(format!(
                "unknown plug-in '{}' (one of: {})",
                f.name,
                fx::NAMES.join(", ")
            ))
        })?;
        let mut pname = None;
        if let Some((p, file)) = &f.preset {
            let r = if *file {
                PresetRef::File(Path::new(p))
            } else {
                PresetRef::Name(p)
            };
            pname = Some(u.load_preset(r).map_err(Fail::Args)?);
        }
        for (k, v) in &f.sets {
            if let Some(res) = u.set_extra(k, v) {
                res.map_err(Fail::Args)?;
                continue;
            }
            let s = *fx::find(&*u, k).map_err(Fail::Args)?;
            let x = value::parse(&s, v).map_err(|e| Fail::Args(format!("{}: {e}", f.name)))?;
            u.set(s.slot, x);
        }
        if f.key.is_some() {
            if !u.has_sidechain() {
                return Err(Fail::Args(format!(
                    "{}: has no sidechain input (-sc is for satcomp, satxcomp and sateq)",
                    f.name
                )));
            }
            if let Some(sw) = u.sc_switch() {
                let s = *fx::find(&*u, sw).map_err(Fail::Args)?;
                u.set(s.slot, 1.0);
            }
        }
        units.push(u);
        presets.push(pname);
    }
    Ok((units, presets))
}

/// What differs from the plug-in's defaults, as (id, displayed value).
fn changed(u: &dyn Unit) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = u
        .specs()
        .iter()
        .filter(|s| u.get(s.slot) != Some(s.default))
        .map(|s| (s.id, value::format(s, u.get(s.slot).unwrap())))
        .collect();
    v.extend(u.extras().into_iter().filter(|e| e.1 != "off"));
    v
}

fn read_input(path: &str) -> Result<audio::Audio, Fail> {
    let bytes = if path == "-" {
        let mut b = Vec::new();
        std::io::stdin()
            .read_to_end(&mut b)
            .map_err(|e| Fail::Io(format!("stdin: {e}")))?;
        b
    } else {
        std::fs::read(path).map_err(|e| Fail::Io(format!("{path}: {e}")))?
    };
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    audio::read_any(bytes, &ext).map_err(|e| Fail::Io(format!("{path}: {e}")))
}

/// The key for a unit: stereo (a mono key feeds both sides), at the input's rate.
fn read_key(path: &Path, sr: u32) -> Result<[Vec<f32>; 2], Fail> {
    let a = read_input(&path.to_string_lossy())?;
    if a.sr != sr {
        return Err(Fail::Args(format!(
            "{}: sidechain at {} Hz, the input is at {sr} Hz",
            path.display(),
            a.sr
        )));
    }
    let l = a.ch[0].clone();
    let r = a.ch.get(1).cloned().unwrap_or_else(|| l.clone());
    Ok([l, r])
}

fn run_render(o: Opts) -> Result<(), Fail> {
    let (mut units, presets) = build_chain(&o)?;
    let input = o
        .input
        .as_deref()
        .ok_or_else(|| Fail::Args(format!("no -i given\n{USAGE}")))?;
    if o.check {
        // resolve everything, read nothing but the settings: report and stop
        for (u, p) in units.iter().zip(&presets) {
            println!(
                "{} {}{}",
                u.id(),
                u.version(),
                p.as_ref()
                    .map(|p| format!("  preset: {p}"))
                    .unwrap_or_default()
            );
            for (k, v) in changed(&**u) {
                println!("  {k} = {v}");
            }
        }
        return Ok(());
    }
    let output = o
        .output
        .as_deref()
        .ok_or_else(|| Fail::Args(format!("no -o given\n{USAGE}")))?;
    let ext = Path::new(output).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let format = match (&o.format, output) {
        (Some(f), _) => f.clone(),
        (None, "-") => "wav".to_string(),
        (None, _) if ext == "wav" || ext == "flac" => ext.clone(),
        (None, _) => {
            return Err(Fail::Args(format!(
                "{output}: the output is WAV or FLAC (.wav / .flac, or --format); convert to other formats with another tool"
            )))
        }
    };
    if format == "flac" && o.bits == Some(audio::Bits::F32) {
        return Err(Fail::Args("FLAC holds integer samples: --bits 16 or 24".into()));
    }
    if output != "-" {
        if Path::new(output).exists() && !o.overwrite {
            return Err(Fail::Io(format!("{output} exists (-y overwrites it)")));
        }
    }
    let a = read_input(input)?;
    // a time selection: the input and every key cut to it; the transport starts at its position
    let s0 = (o.start * a.sr as f64).round() as usize;
    if s0 >= a.frames() {
        return Err(Fail::Args(format!(
            "--start {} s is past the end of {input} ({:.2} s)",
            o.start,
            a.frames() as f64 / a.sr as f64
        )));
    }
    let s1 = o
        .duration
        .map(|d| (s0 + (d * a.sr as f64).round() as usize).min(a.frames()))
        .unwrap_or(a.frames());
    let cut = |c: &Vec<f32>| c[s0.min(c.len())..s1.min(c.len())].to_vec();
    let keys = o
        .chain
        .iter()
        .map(|f| f.key.as_deref().map(|k| read_key(k, a.sr).map(|[l, r]| [cut(&l), cut(&r)])).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    let mono = a.ch.len() == 1;
    let (l, r) = (cut(&a.ch[0]), cut(a.ch.get(1).unwrap_or(&a.ch[0])));
    if o.verbose {
        eprintln!(
            "satcomp: {input}: {} Hz, {}, {:.2} s",
            a.sr,
            if mono { "mono" } else { "stereo" },
            a.frames() as f64 / a.sr as f64
        );
        for (u, p) in units.iter().zip(&presets) {
            let set: Vec<String> = changed(&**u)
                .into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            eprintln!(
                "satcomp:   {} {}{} {}",
                u.id(),
                u.version(),
                p.as_ref().map(|p| format!(" [{p}]")).unwrap_or_default(),
                set.join(" ")
            );
        }
    }
    let t0 = std::time::Instant::now();
    let mut job = render::Job {
        units: &mut units,
        keys,
        sr: a.sr,
        block: o.block,
        tail: (o.tail * a.sr as f64).round() as usize,
        tempo: o.tempo,
        pos0: s0,
    };
    let done = render::render(&mut job, [&l, &r]).map_err(Fail::NonFinite)?;
    let ch: Vec<Vec<f32>> = if mono {
        vec![done.out[0]
            .iter()
            .zip(&done.out[1])
            .map(|(x, y)| 0.5 * (x + y))
            .collect()]
    } else {
        done.out.to_vec()
    };
    let mut bits = o.bits.unwrap_or_else(|| audio::Bits::of_source(&a));
    if format == "flac" && bits == audio::Bits::F32 {
        bits = audio::Bits::I24; // a float source written as FLAC without --bits: 24-bit
    }
    let dither = o.dither && bits == audio::Bits::I16;
    let (bytes, clipped) = if format == "flac" {
        audio::write_flac(&ch, a.sr, bits, dither).map_err(Fail::Io)?
    } else {
        audio::write_wav(&ch, a.sr, bits, dither)
    };
    if output == "-" {
        std::io::stdout()
            .write_all(&bytes)
            .map_err(|e| Fail::Io(format!("stdout: {e}")))?;
    } else {
        std::fs::write(output, &bytes).map_err(|e| Fail::Io(format!("{output}: {e}")))?;
    }
    if o.verbose {
        eprintln!(
            "satcomp: wrote {output} ({} {}-bit{}, latency {} trimmed, {} clipped samples) in {:.2} s",
            format.to_uppercase(),
            bits.name(),
            if bits == audio::Bits::I16 && o.dither {
                ", dithered"
            } else {
                ""
            },
            done.latency,
            clipped,
            t0.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

fn spec_json(s: &satcomp_dsp::paramspec::ParamSpec) -> serde_json::Value {
    let kind = match s.kind {
        Kind::Float => "float",
        Kind::Int => "int",
        Kind::Bool => "switch",
    };
    json!({"id": s.id, "name": s.name, "kind": kind, "min": s.min, "max": s.max, "default": s.default, "default_text": value::format(s, s.default), "step": s.step, "unit": s.unit, "choices": s.choices})
}

fn cmd_list(json_out: bool) {
    let all: Vec<_> = fx::NAMES.iter().map(|n| fx::make(n).unwrap()).collect();
    if json_out {
        let v: Vec<_> = all.iter().map(|u| json!({"plugin": u.id(), "version": u.version(), "parameters": u.specs().len(), "sidechain": u.has_sidechain()})).collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for u in &all {
            println!(
                "{:<9} {:<7} {:>3} parameters{}",
                u.id(),
                u.version(),
                u.specs().len(),
                if u.has_sidechain() { ", sidechain" } else { "" }
            );
        }
    }
}

fn plugin_arg(a: &[String]) -> Result<Box<dyn Unit>, Fail> {
    let n = a
        .get(1)
        .ok_or_else(|| Fail::Args(format!("which plug-in? one of: {}", fx::NAMES.join(", "))))?;
    fx::make(&n.to_ascii_lowercase()).ok_or_else(|| {
        Fail::Args(format!(
            "unknown plug-in '{n}' (one of: {})",
            fx::NAMES.join(", ")
        ))
    })
}

fn cmd_params(a: &[String], json_out: bool) -> Result<(), Fail> {
    let u = plugin_arg(a)?;
    if json_out {
        let mut v: Vec<_> = u.specs().iter().map(spec_json).collect();
        for (k, val) in u.extras() {
            v.push(json!({"id": k, "kind": "setting", "default_text": val, "note": "not a parameter: a plug-in preference presets do not store"}));
        }
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"plugin": u.id(), "version": u.version(), "parameters": v})
            )
            .unwrap()
        );
        return Ok(());
    }
    println!("{} {}", u.id(), u.version());
    for s in u.specs() {
        let range = match s.kind {
            Kind::Bool => "on | off".to_string(),
            Kind::Int if !s.choices.is_empty() => s.choices.join(" | "),
            _ => format!("{} .. {}", value::format(s, s.min), value::format(s, s.max)),
        };
        println!(
            "  {:<16} {:<22} default {:<12} {}",
            s.id,
            s.name,
            value::format(s, s.default),
            range
        );
    }
    for (k, val) in u.extras() {
        println!(
            "  {k:<16} {:<22} default {val:<12} on | off   (a preference, not stored in presets)",
            "(setting)"
        );
    }
    Ok(())
}

fn cmd_presets(a: &[String], json_out: bool) -> Result<(), Fail> {
    let u = plugin_arg(a)?;
    let p = u.presets();
    if json_out {
        let v: Vec<_> = p
            .iter()
            .map(|(n, src)| json!({"name": n, "source": src}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({"plugin": u.id(), "presets": v})).unwrap()
        );
    } else {
        for (n, src) in p {
            println!("{n:<28} {src}");
        }
    }
    Ok(())
}

fn run(a: Vec<String>) -> Result<(), Fail> {
    let json_out = a.iter().any(|x| x == "--json");
    let rest: Vec<String> = a.iter().filter(|x| *x != "--json").cloned().collect();
    match rest.first().map(|s| s.as_str()) {
        None | Some("-h") | Some("--help") | Some("help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("--version") | Some("-V") => {
            println!("satcomp {}", env!("CARGO_PKG_VERSION"));
            for n in fx::NAMES {
                println!("  {n} {}", fx::make(n).unwrap().version());
            }
            Ok(())
        }
        Some("list") => {
            cmd_list(json_out);
            Ok(())
        }
        Some("params") => cmd_params(&rest, json_out),
        Some("presets") => cmd_presets(&rest, json_out),
        _ => run_render(parse_args(&rest)?),
    }
}

/// Stack for the work thread: the engines are large structs built in place (several MB for SatEQ in a debug build).
pub const STACK: usize = 64 << 20;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || run(args))
        .expect("work thread")
        .join()
        .unwrap_or_else(|_| Err(Fail::Io("internal error (panic)".into())));
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            eprintln!("satcomp: {}", f.msg());
            ExitCode::from(f.code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_in_seconds_minutes_or_hours() {
        assert_eq!(parse_time("12.5", "--start").ok(), Some(12.5));
        assert_eq!(parse_time("1:02.5", "--start").ok(), Some(62.5));
        assert_eq!(parse_time("1:00:03", "--start").ok(), Some(3603.0));
        for bad in ["", "abc", "-1", "1:2:3:4", "1::2"] {
            assert!(parse_time(bad, "--start").is_err(), "{bad}");
        }
    }

    #[test]
    fn a_setting_before_any_fx_and_an_unknown_flag_are_errors() {
        let a = |v: &[&str]| parse_args(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(matches!(a(&["thresh=1"]), Err(Fail::Args(_))));
        assert!(matches!(a(&["--nope"]), Err(Fail::Args(_))));
        let o = a(&["-i", "x.wav", "-fx", "satlim:ceiling=-1,preset=Baked", "os=x8", "-fx", "sateq", "-o", "y.wav", "--start", "1:00", "--duration", "5"]).ok().unwrap();
        assert_eq!(o.chain.len(), 2);
        assert_eq!(o.chain[0].sets, vec![("ceiling".to_string(), "-1".to_string()), ("os".to_string(), "x8".to_string())]);
        assert_eq!(o.chain[0].preset, Some(("Baked".to_string(), false)));
        assert_eq!((o.start, o.duration), (60.0, Some(5.0)));
    }
}
