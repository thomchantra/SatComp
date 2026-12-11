//! satcomp: the family's command-line renderer (docs/CLI.md). Offline, headless, deterministic; written for agents and
//! scripts. Exit codes: 0 done, 1 bad arguments or settings, 2 input / output error, 3 non-finite render, 4 `diff --max` exceeded.

mod analysis;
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
    /// `diff --max`: the residual is above the limit
    Diff(String),
}

impl Fail {
    fn code(&self) -> u8 {
        match self {
            Fail::Args(_) => 1,
            Fail::Io(_) => 2,
            Fail::NonFinite(_) => 3,
            Fail::Diff(_) => 4,
        }
    }
    fn msg(&self) -> &str {
        match self {
            Fail::Args(m) | Fail::Io(m) | Fail::NonFinite(m) | Fail::Diff(m) => m,
        }
    }
}

/// The run / check summary's format: raised whenever a field is renamed, removed or changes meaning (adding one does not).
const SCHEMA: u32 = 1;

/// `--tail auto` without a cap: seconds.
const DEFAULT_TAIL_CAP: f64 = 60.0;

const USAGE: &str = "usage:
  satcomp -i IN.(wav|flac|mp3|m4a|aac) -fx PLUGIN[:id=value,...] [id=value ...] [-p PRESET_FILE] [-sc KEY.wav] [-fx ...] -o OUT.wav [options]
  satcomp list [--json]
  satcomp params PLUGIN [--json]
  satcomp presets PLUGIN [--json]
  satcomp diff A B [--max DB] [--json]
  satcomp --version

options: --block N (512)  --tail SECONDS|auto[:MAX] (0)  --fade-out MS  --start T  --duration T  --format wav|flac  --bits 16|24|32f  --no-dither  --tempo BPM (120)  --check  --json  --log FILE  --save-preset DIR  -y  -v
plug-ins: satcomp satxcomp satlim satdiff sateq satfilt satgate satverb   (values in real units: -1dB 2k 80ms 30% 4:1 x8 on off)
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
    /// seconds past the input; with `tail_auto` the cap
    tail: f64,
    tail_auto: bool,
    /// fade the output's last milliseconds to silence
    fade_ms: f64,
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
    /// the run summary as JSON on stdout
    json: bool,
    /// append the summary as one JSON line to this file
    log: Option<String>,
    /// write each unit's resolved settings as a preset file into this folder
    save_preset: Option<String>,
}

fn parse_args(a: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts {
        input: None,
        output: None,
        chain: Vec::new(),
        block: 512,
        tail: 0.0,
        tail_auto: false,
        fade_ms: 0.0,
        bits: None,
        format: None,
        dither: true,
        tempo: 120.0,
        start: 0.0,
        duration: None,
        check: false,
        overwrite: false,
        verbose: false,
        json: false,
        log: None,
        save_preset: None,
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
                let v = next(&mut i, t)?;
                let lv = v.to_ascii_lowercase();
                if let Some(rest) = lv.strip_prefix("auto") {
                    o.tail_auto = true;
                    o.tail = match rest.strip_prefix(':') {
                        Some(m) => num(m.to_string(), t)?,
                        None if rest.is_empty() => DEFAULT_TAIL_CAP,
                        None => return Err(Fail::Args(format!("--tail takes seconds, auto or auto:MAX, not '{v}'"))),
                    };
                    if !(1.0..=600.0).contains(&o.tail) {
                        return Err(Fail::Args("--tail auto:MAX takes 1 .. 600 seconds".into()));
                    }
                } else {
                    o.tail_auto = false;
                    o.tail = num(v, t)?;
                    if !(0.0..=600.0).contains(&o.tail) {
                        return Err(Fail::Args("--tail takes 0 .. 600 seconds, auto or auto:MAX".into()));
                    }
                }
            }
            "--fade-out" => {
                o.fade_ms = num(next(&mut i, t)?, t)?;
                if !(0.0..=60000.0).contains(&o.fade_ms) {
                    return Err(Fail::Args("--fade-out takes 0 .. 60000 ms".into()));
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
            "--log" => o.log = Some(next(&mut i, t)?),
            "--save-preset" => o.save_preset = Some(next(&mut i, t)?),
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
                    "{}: has no sidechain input (-sc is for satcomp, satxcomp, sateq, satfilt, satgate and satverb)",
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
        // compared as displayed: a skewed parameter loaded from a preset can sit an ulp off its default
        .map(|s| (s, value::format(s, u.get(s.slot).unwrap())))
        .filter(|(s, shown)| *shown != value::format(s, s.default))
        .map(|(s, shown)| (s.id, shown))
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
    let saved = match &o.save_preset {
        Some(dir) => save_presets(dir, &units, o.overwrite)?,
        None => Vec::new(),
    };
    if o.check {
        // resolve everything, read nothing but the settings: report and stop (no input needed)
        if o.json {
            let chain: Vec<_> = units.iter().zip(&presets).zip(&o.chain).map(|((u, p), f)| unit_json(&**u, p, f, None, None)).collect();
            println!("{}", serde_json::to_string_pretty(&json!({"satcomp": env!("CARGO_PKG_VERSION"), "schema": SCHEMA, "chain": chain, "saved_presets": saved})).unwrap());
            return Ok(());
        }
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
        for path in &saved {
            println!("saved {path}");
        }
        return Ok(());
    }
    let input = o.input.as_deref().ok_or_else(|| Fail::Args(format!("no -i given\n{USAGE}")))?;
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
    if output == "-" && o.json {
        return Err(Fail::Args("--json prints to stdout, which -o - already uses for the audio: write a file, or use --log".into()));
    }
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
        tail: {
            let t = (o.tail * a.sr as f64).round() as usize;
            if o.tail_auto {
                render::Tail::Auto(t)
            } else {
                render::Tail::Fixed(t)
            }
        },
        tempo: o.tempo,
        pos0: s0,
    };
    let mut done = render::render(&mut job, [&l, &r]).map_err(Fail::NonFinite)?;
    let tail_s = done.tail as f64 / a.sr as f64;
    if o.tail_auto && !done.decayed {
        eprintln!(
            "satcomp: warning: the tail had not decayed below {} dBFS at the {} s cap{}",
            render::QUIET_DB,
            o.tail,
            if o.fade_ms > 0.0 { " (faded out)" } else { "; --fade-out MS ends it cleanly, auto:MAX raises the cap" }
        );
    }
    if o.fade_ms > 0.0 {
        render::fade_out(&mut done.out, (o.fade_ms * 0.001 * a.sr as f64).round() as usize);
    }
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
    let secs = t0.elapsed().as_secs_f64();
    if o.json || o.log.is_some() {
        let src: Vec<&[f32]> = if mono { vec![&l[..]] } else { vec![&l[..], &r[..]] };
        let dst: Vec<&[f32]> = ch.iter().map(|c| &c[..]).collect();
        let chain: Vec<_> = units
            .iter()
            .zip(&presets)
            .zip(&o.chain)
            .zip(&done.meters)
            .map(|(((u, p), f), m)| unit_json(&**u, p, f, Some(u.latency()), Some(m)))
            .collect();
        let mut sum = json!({
            "satcomp": env!("CARGO_PKG_VERSION"),
            "schema": SCHEMA,
            "input": json!({"path": input, "sr": a.sr, "channels": src.len(), "seconds": l.len() as f64 / a.sr as f64, "start": o.start}).as_object().unwrap().clone().into_iter().chain(levels(&src, a.sr)).collect::<serde_json::Map<_, _>>(),
            "output": json!({"path": output, "format": format, "bits": bits.name(), "dither": dither, "seconds": ch[0].len() as f64 / a.sr as f64, "clipped_samples": clipped}).as_object().unwrap().clone().into_iter().chain(levels(&dst, a.sr)).collect::<serde_json::Map<_, _>>(),
            "chain": chain,
            "latency_trimmed": done.latency,
            "block": o.block,
            "tail_seconds": (tail_s * 1000.0).round() / 1000.0,
            "tail_mode": if o.tail_auto { "auto" } else { "fixed" },
            "tail_decayed": if o.tail_auto { json!(done.decayed) } else { json!(null) },
            "fade_out_ms": o.fade_ms,
            "tempo": o.tempo,
            "render_seconds": (secs * 1000.0).round() / 1000.0,
        });
        if !saved.is_empty() {
            sum["saved_presets"] = json!(saved);
        }
        if o.json {
            println!("{}", serde_json::to_string_pretty(&sum).unwrap());
        }
        if let Some(log) = &o.log {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| Fail::Io(format!("{log}: {e}")))?;
            writeln!(f, "{}", serde_json::to_string(&sum).unwrap()).map_err(|e| Fail::Io(format!("{log}: {e}")))?;
        }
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
            secs
        );
    }
    Ok(())
}

/// Levels of a signal for the summary: sample peak, true peak, RMS and integrated loudness (null where not measurable).
fn levels(ch: &[&[f32]], sr: u32) -> Vec<(String, serde_json::Value)> {
    // rounded to 0.01 dB; `+ 0.0` turns a rounded -0.0 into 0.0
    let r = |v: f64| if v.is_finite() { json!((v * 100.0).round() / 100.0 + 0.0) } else { serde_json::Value::Null };
    vec![
        ("peak_dbfs".into(), r(analysis::peak_dbfs(ch))),
        ("true_peak_dbtp".into(), r(analysis::true_peak_dbtp(ch, sr))),
        ("rms_dbfs".into(), r(analysis::rms_dbfs(ch))),
        ("lufs_i".into(), analysis::lufs_integrated(ch, sr).map(r).unwrap_or(serde_json::Value::Null)),
    ]
}

/// One chain unit for the summary: the plug-in, its preset, what differs from its defaults (as displayed), its key, latency
/// and meters.
fn unit_json(u: &dyn Unit, preset: &Option<String>, f: &FxArg, latency: Option<u32>, meters: Option<&fx::Meters>) -> serde_json::Value {
    let set: serde_json::Map<String, serde_json::Value> = changed(u).into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let mut v = json!({"plugin": u.id(), "version": u.version(), "preset": preset, "set": set});
    if let Some(k) = &f.key {
        v["sidechain"] = json!(k.to_string_lossy());
    }
    if let Some(l) = latency {
        v["latency"] = json!(l);
    }
    if let Some(m) = meters {
        for (name, val) in &m.0 {
            v[*name] = json!((val * 100.0).round() / 100.0);
        }
    }
    v
}

/// Write each unit's settings as a preset file (`DIR/01-satcomp.satcomp`, ...) that the plug-in loads; returns the paths.
fn save_presets(dir: &str, units: &[Box<dyn Unit>], overwrite: bool) -> Result<Vec<String>, Fail> {
    std::fs::create_dir_all(dir).map_err(|e| Fail::Io(format!("{dir}: {e}")))?;
    let mut out = Vec::new();
    for (i, u) in units.iter().enumerate() {
        let stem = format!("{:02}-{}", i + 1, u.id());
        let (text, ext) = u.capture(&stem);
        let path = Path::new(dir).join(format!("{stem}.{ext}"));
        if path.exists() && !overwrite {
            return Err(Fail::Io(format!("{} exists (-y overwrites it)", path.display())));
        }
        std::fs::write(&path, text).map_err(|e| Fail::Io(format!("{}: {e}", path.display())))?;
        out.push(path.to_string_lossy().into_owned());
    }
    Ok(out)
}

/// `satcomp diff A B [--max DB]`: the null test. Same rate and channel count required; the common length is compared.
fn cmd_diff(a: &[String], json_out: bool) -> Result<(), Fail> {
    let (pa, pb) = match (a.get(1), a.get(2)) {
        (Some(x), Some(y)) => (x.clone(), y.clone()),
        _ => return Err(Fail::Args("usage: satcomp diff A B [--max DB] [--json]".into())),
    };
    let max: Option<f64> = match a.iter().position(|x| x == "--max") {
        Some(i) => Some(a.get(i + 1).and_then(|v| v.parse().ok()).ok_or_else(|| Fail::Args("--max takes a level in dBFS, e.g. --max -120".into()))?),
        None => None,
    };
    let (x, y) = (read_input(&pa)?, read_input(&pb)?);
    if x.sr != y.sr {
        return Err(Fail::Args(format!("{pa} is at {} Hz, {pb} at {} Hz", x.sr, y.sr)));
    }
    if x.ch.len() != y.ch.len() {
        return Err(Fail::Args(format!("{pa} has {} channels, {pb} {}", x.ch.len(), y.ch.len())));
    }
    let n = x.frames().min(y.frames());
    let (mut peak, mut sum, mut worst) = (0.0f64, 0.0f64, (0usize, 0usize));
    let mut identical = x.frames() == y.frames();
    for c in 0..x.ch.len() {
        for i in 0..n {
            let d = x.ch[c][i] as f64 - y.ch[c][i] as f64;
            identical &= x.ch[c][i].to_bits() == y.ch[c][i].to_bits();
            sum += d * d;
            if d.abs() > peak {
                peak = d.abs();
                worst = (i, c);
            }
        }
    }
    let r = |v: f64| if v > 0.0 { json!((20.0 * v.log10() * 100.0).round() / 100.0) } else { serde_json::Value::Null };
    let rms = if n > 0 { (sum / (n * x.ch.len()) as f64).sqrt() } else { 0.0 };
    let over = max.map(|m| peak > 0.0 && 20.0 * peak.log10() > m).unwrap_or(false);
    if json_out {
        let v = json!({"a": pa, "b": pb, "identical": identical, "frames": [x.frames(), y.frames()], "compared": n, "sr": x.sr,
            "residual_peak_dbfs": r(peak), "residual_rms_dbfs": r(rms),
            "worst": if peak > 0.0 { json!({"frame": worst.0, "seconds": worst.0 as f64 / x.sr as f64, "channel": worst.1}) } else { serde_json::Value::Null },
            "max_dbfs": max, "over_max": over});
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else if identical {
        println!("identical ({} frames)", n);
    } else {
        let len = if x.frames() != y.frames() { format!(", lengths {} / {} frames (compared {n})", x.frames(), y.frames()) } else { String::new() };
        if peak > 0.0 {
            println!("residual peak {:.2} dBFS, RMS {:.2} dBFS, worst at {:.4} s (frame {}, channel {}){len}", 20.0 * peak.log10(), 20.0 * rms.log10(), worst.0 as f64 / x.sr as f64, worst.0, worst.1);
        } else {
            println!("the common {n} frames are identical{len}");
        }
    }
    if over {
        return Err(Fail::Diff(format!("residual peak {:.2} dBFS is above --max {}", 20.0 * peak.log10(), max.unwrap())));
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
            println!("satcomp {} (experimental)", env!("CARGO_PKG_VERSION"));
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
        Some("diff") => cmd_diff(&rest, json_out),
        _ => {
            let mut o = parse_args(&rest)?;
            o.json = json_out;
            run_render(o)
        }
    }
}

/// Stack for the work thread: the engines are large structs built in place (several MB for SatEQ in a debug build).
pub const STACK: usize = 64 << 20;

/// Rust ignores SIGPIPE, so `satcomp params satverb | head` panicked on the closed pipe: take the default back (exit
/// quietly when the reader goes away, like any Unix tool).
#[cfg(unix)]
fn default_sigpipe() {
    extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }
    const SIGPIPE: i32 = 13;
    const SIG_DFL: usize = 0;
    unsafe {
        signal(SIGPIPE, SIG_DFL);
    }
}

fn main() -> ExitCode {
    #[cfg(unix)]
    default_sigpipe();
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
