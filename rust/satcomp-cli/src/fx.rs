//! The plug-ins as chain units. Each one keeps its shared parameter values (`<dsp>::spec::Values`) and drawn curves,
//! builds its engine the way the plug-in's `initialize` does and drives it the way its `process` does: the settings applied
//! every block, the sidechain port fed (silence when no key is given, as a host feeds an unrouted port), SatFilt given the
//! transport (SatFilt, SatGate, SatVerb).

use crate::value;
use satcomp_dsp::paramspec::ParamSpec;
use satcomp_dsp::shapers::Curve;
use std::path::Path;

pub const NAMES: [&str; 8] = [
    "satcomp", "satxcomp", "satlim", "satdiff", "sateq", "satfilt", "satgate", "satverb",
];

/// The host transport a render provides: playing from the start of the file at `tempo`.
#[derive(Clone, Copy)]
pub struct Transport {
    pub tempo: f64,
    pub beats: f64,
}

/// A preset source: a name (factory, then the user folder) or a file.
pub enum PresetRef<'a> {
    Name(&'a str),
    File(&'a Path),
}

pub trait Unit {
    fn id(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn specs(&self) -> &'static [ParamSpec];
    fn get(&self, slot: usize) -> Option<f32>;
    /// store a plain value the way the plug-in holds a written one
    fn set(&mut self, slot: usize, v: f32) -> bool;
    /// apply a preset (its parameter writes and drawn curves); returns the preset's name
    fn load_preset(&mut self, p: PresetRef) -> Result<String, String>;
    /// (name, "factory" | "user") of every preset this plug-in can load by name
    fn presets(&self) -> Vec<(String, &'static str)>;
    /// the id of the switch that turns the external key on, if the plug-in has one (SatEQ's bands choose EXT one by one)
    fn sc_switch(&self) -> Option<&'static str> {
        None
    }
    /// whether the plug-in has a sidechain input at all
    fn has_sidechain(&self) -> bool {
        false
    }
    /// settings that are not parameters (SatEQ's SUM | MID): Some(result) if `key` is one
    fn set_extra(&mut self, _key: &str, _text: &str) -> Option<Result<(), String>> {
        None
    }
    /// the extra settings and their values, for reports
    fn extras(&self) -> Vec<(&'static str, String)> {
        Vec::new()
    }
    /// build the engine at `sr` with the current settings (the plug-in's `initialize`)
    fn start(&mut self, sr: f64);
    /// latency in samples after `start`
    fn latency(&self) -> u32;
    /// one block in place (the plug-in's `process`)
    fn process(&mut self, l: &mut [f32], r: &mut [f32], sc: Option<(&[f32], &[f32])>, t: Transport);
    /// after a block: take the engine's meter peaks (gain reduction in dB, positive) into `m` (highest so far) and reset
    /// them, as the plug-in's shell does after each block
    fn take_meters(&mut self, _m: &mut Meters) {}
    /// the current settings as a preset file of this plug-in (its JSON text and file extension)
    fn capture(&self, name: &str) -> (String, &'static str);
}

/// Meter peaks over a render, by name, in the order first seen.
#[derive(Default, Clone, Debug)]
pub struct Meters(pub Vec<(&'static str, f64)>);

impl Meters {
    pub fn max(&mut self, name: &'static str, v: f64) {
        match self.0.iter_mut().find(|e| e.0 == name) {
            Some(e) => e.1 = e.1.max(v),
            None => self.0.push((name, v)),
        }
    }
}

/// The curve every plug-in starts with: its persisted default points, sanitised.
fn plain() -> Curve {
    Curve::from_points(&[(-1.0, -1.0), (1.0, 1.0)])
}

/// The preset `r` of plug-in `$dsp`: a file, or a name (factory first, then the user folder; an unknown name lists them).
macro_rules! find_preset {
    ($dsp:ident, $id:literal, $self:ident, $r:expr) => {
        {
            use $dsp::preset;
            match $r {
                PresetRef::File(path) if !path.exists() => {
                    return Err(format!(
                        "{}: no preset file {} (a preset by name is preset=NAME)",
                        $id,
                        path.display()
                    ))
                }
                PresetRef::File(path) => preset::load_file(path).ok_or_else(|| {
                    format!("{}: {} is not a {} preset", $id, path.display(), $id)
                })?,
                PresetRef::Name(name) => {
                    let k = value::norm(name);
                    if let Some(p) = preset::factory()
                        .into_iter()
                        .find(|p| value::norm(&p.name) == k)
                    {
                        p
                    } else if let Some((_, path)) = preset::scan_user()
                        .into_iter()
                        .find(|(n, _)| value::norm(n) == k)
                    {
                        preset::load_file(&path).ok_or_else(|| {
                            format!("{}: {} is not a {} preset", $id, path.display(), $id)
                        })?
                    } else {
                        // factory names first; the user folder's are marked (a factory name wins when both exist)
                        let names: Vec<String> = $self
                            .presets()
                            .into_iter()
                            .map(|(n, src)| {
                                if src == "user" {
                                    format!("{n} (user)")
                                } else {
                                    n
                                }
                            })
                            .collect();
                        return Err(format!(
                            "{}: no preset named '{name}' (try: {})",
                            $id,
                            names.join(", ")
                        ));
                    }
                }
            }
        }
    };
}

/// What every unit's impl shares: identity, the parameter values and the preset list.
macro_rules! common_base {
    ($dsp:ident, $id:literal) => {
        fn id(&self) -> &'static str {
            $id
        }
        fn version(&self) -> &'static str {
            $dsp::VERSION
        }
        fn specs(&self) -> &'static [ParamSpec] {
            $dsp::spec::SPECS
        }
        fn get(&self, slot: usize) -> Option<f32> {
            self.v.get(slot)
        }
        fn set(&mut self, slot: usize, v: f32) -> bool {
            self.v.set(slot, v)
        }
        fn presets(&self) -> Vec<(String, &'static str)> {
            let mut v: Vec<(String, &'static str)> = $dsp::preset::factory()
                .into_iter()
                .map(|p| (p.name, "factory"))
                .collect();
            v.extend(
                $dsp::preset::scan_user()
                    .into_iter()
                    .map(|(n, _)| (n, "user")),
            );
            v
        }
    };
}

/// `common_base!` plus presets whose drawings are one value (`Preset::drawn`, `Preset::capture`).
macro_rules! common {
    ($dsp:ident, $id:literal) => {
        common_base!($dsp, $id);
        fn load_preset(&mut self, r: PresetRef) -> Result<String, String> {
            let p = find_preset!($dsp, $id, self, r);
            for (n, v) in p.writes() {
                self.v.set(n, v);
            }
            self.curves = p.drawn();
            Ok(p.name.clone())
        }
        fn capture(&self, name: &str) -> (String, &'static str) {
            let p = $dsp::preset::Preset::capture(name, |n| self.v.get(n).unwrap_or(0.0), &self.curves);
            (p.to_json(), $dsp::preset::EXT)
        }
    };
}

pub struct SatComp {
    v: satcomp_dsp::spec::Values,
    curves: Curve,
    e: Option<satcomp_dsp::Engine>,
}
impl Unit for SatComp {
    common!(satcomp_dsp, "satcomp");
    fn take_meters(&mut self, m: &mut Meters) {
        let e = self.e.as_mut().expect("started");
        m.max("comp_gr_db", e.gr_pk);
        m.max("upward_lift_db", e.gl_pk);
        m.max("limiter_gr_db", e.lim_gr_pk);
        (e.gr_pk, e.gl_pk, e.lim_gr_pk) = (0.0, 0.0, 0.0);
    }
    fn sc_switch(&self) -> Option<&'static str> {
        Some("sc_on")
    }
    fn has_sidechain(&self) -> bool {
        true
    }
    fn start(&mut self, sr: f64) {
        let mut e = satcomp_dsp::Engine::new(sr);
        e.match_trim = 0.0; // a fresh instance: no gain-match measurement yet
        e.set_params(&satcomp_dsp::spec::to_dsp(&self.v, self.curves));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        sc: Option<(&[f32], &[f32])>,
        _t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satcomp_dsp::spec::to_dsp(&self.v, self.curves));
        e.process_sc(l, r, sc);
    }
}

pub struct SatXComp {
    v: satxcomp_dsp::spec::Values,
    curves: [Curve; satxcomp_dsp::NB],
    e: Option<satxcomp_dsp::XEngine>,
}
impl Unit for SatXComp {
    common!(satxcomp_dsp, "satxcomp");
    fn take_meters(&mut self, m: &mut Meters) {
        const GR: [&str; 4] = ["lo_gr_db", "ml_gr_db", "mh_gr_db", "hi_gr_db"];
        const GL: [&str; 4] = ["lo_lift_db", "ml_lift_db", "mh_lift_db", "hi_lift_db"];
        let e = self.e.as_mut().expect("started");
        for b in 0..satxcomp_dsp::NB {
            m.max(GR[b], e.gr_pk[b]);
            m.max(GL[b], e.gl_pk[b]);
        }
        m.max("limiter_gr_db", e.lim_gr_pk);
        (e.gr_pk, e.gl_pk, e.lim_gr_pk) = ([0.0; satxcomp_dsp::NB], [0.0; satxcomp_dsp::NB], 0.0);
    }
    fn sc_switch(&self) -> Option<&'static str> {
        Some("sc_on")
    }
    fn has_sidechain(&self) -> bool {
        true
    }
    fn start(&mut self, sr: f64) {
        let mut e = satxcomp_dsp::XEngine::new(sr);
        e.match_trim = 0.0;
        e.set_params(&satxcomp_dsp::spec::to_dsp(&self.v, self.curves));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        sc: Option<(&[f32], &[f32])>,
        _t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satxcomp_dsp::spec::to_dsp(&self.v, self.curves));
        e.process_sc(l, r, sc);
    }
}

pub struct SatLim {
    v: satlim_dsp::spec::Values,
    curves: Curve,
    e: Option<satlim_dsp::LimEngine>,
}
impl Unit for SatLim {
    common!(satlim_dsp, "satlim");
    fn take_meters(&mut self, m: &mut Meters) {
        let e = self.e.as_mut().expect("started");
        m.max("clipper_gr_db", e.clip_gr_pk);
        m.max("limiter_gr_db", e.gr_pk);
        (e.clip_gr_pk, e.gr_pk) = (0.0, 0.0);
    }
    fn start(&mut self, sr: f64) {
        let mut e = satlim_dsp::LimEngine::new(sr);
        e.set_params(&satlim_dsp::spec::to_dsp(&self.v, self.curves));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        _sc: Option<(&[f32], &[f32])>,
        _t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satlim_dsp::spec::to_dsp(&self.v, self.curves));
        e.process(l, r);
    }
}

pub struct SatDiff {
    v: satdiff_dsp::spec::Values,
    curves: [Curve; 2],
    e: Option<satdiff_dsp::DiffEngine>,
}
impl Unit for SatDiff {
    common!(satdiff_dsp, "satdiff");
    fn take_meters(&mut self, m: &mut Meters) {
        let e = self.e.as_mut().expect("started");
        m.max("limiter_gr_db", e.gr_pk);
        e.gr_pk = 0.0;
    }
    fn start(&mut self, sr: f64) {
        let mut e = satdiff_dsp::DiffEngine::new(sr);
        e.set_params(&satdiff_dsp::spec::to_dsp(&self.v, self.curves));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        _sc: Option<(&[f32], &[f32])>,
        _t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satdiff_dsp::spec::to_dsp(&self.v, self.curves));
        e.process(l, r);
    }
}

pub struct SatEq {
    v: sateq_dsp::spec::Values,
    curves: [Curve; 2 * sateq_dsp::NB],
    mid_side: bool,
    e: Option<sateq_dsp::Engine>,
}
impl Unit for SatEq {
    common!(sateq_dsp, "sateq");
    fn take_meters(&mut self, m: &mut Meters) {
        // the dynamic bands' gain move at the end of each block: the deepest cut and the highest lift over the render
        let e = self.e.as_ref().expect("started");
        let (cut, lift) = e.dyn_db.iter().flatten().fold((0.0f64, 0.0f64), |(c, l), &d| (c.max(-d as f64), l.max(d as f64)));
        m.max("dynamics_cut_db", cut);
        m.max("dynamics_lift_db", lift);
    }
    fn has_sidechain(&self) -> bool {
        true
    }
    fn set_extra(&mut self, key: &str, text: &str) -> Option<Result<(), String>> {
        if key != "mid_side" {
            return None;
        }
        Some(match text.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "mid" => {
                self.mid_side = true;
                Ok(())
            }
            "off" | "false" | "0" | "sum" => {
                self.mid_side = false;
                Ok(())
            }
            _ => Err(format!(
                "sateq: mid_side is on (MID + SIDE) or off (SUM + SIDE), not '{text}'"
            )),
        })
    }
    fn extras(&self) -> Vec<(&'static str, String)> {
        vec![(
            "mid_side",
            if self.mid_side {
                "on".into()
            } else {
                "off".into()
            },
        )]
    }
    fn start(&mut self, sr: f64) {
        let mut e = sateq_dsp::Engine::new(sr);
        e.set_params(&sateq_dsp::spec::to_dsp(
            &self.v,
            &self.curves,
            self.mid_side,
        ));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        sc: Option<(&[f32], &[f32])>,
        _t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&sateq_dsp::spec::to_dsp(
            &self.v,
            &self.curves,
            self.mid_side,
        ));
        e.process_sc(l, r, sc);
    }
}

pub struct SatFilt {
    v: satfilt_dsp::spec::Values,
    /// the waveshapes and the modulator cycles
    curves: satfilt_dsp::Drawn,
    e: Option<satfilt_dsp::Engine>,
}
impl Unit for SatFilt {
    common!(satfilt_dsp, "satfilt");
    /// the modulators' SC EXT key (no switch: a slot picks it as its source)
    fn has_sidechain(&self) -> bool {
        true
    }
    fn start(&mut self, sr: f64) {
        self.e = Some(satfilt_dsp::Engine::new(
            sr,
            satfilt_dsp::spec::to_dsp(&self.v, self.curves),
        ));
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        sc: Option<(&[f32], &[f32])>,
        t: Transport,
    ) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satfilt_dsp::spec::to_dsp(&self.v, self.curves));
        e.set_transport(satfilt_dsp::Transport {
            playing: true,
            tempo: Some(t.tempo),
            beats: Some(t.beats),
        });
        e.process_sc(l, r, sc);
    }
}

pub struct SatGate {
    v: satgate_dsp::spec::Values,
    /// the drawn envelope (ENVELOPE)
    curves: Curve,
    e: Option<satgate_dsp::GateEngine>,
}
impl Unit for SatGate {
    common!(satgate_dsp, "satgate");
    fn take_meters(&mut self, m: &mut Meters) {
        let e = self.e.as_mut().expect("started");
        m.max("gate_reduction_db", (-20.0 * e.g_min.max(1e-9).log10()).min(80.0)); // 80 = REDUCTION -INF
        m.max("comp_gr_db", e.take_comp_gr());
        e.g_min = 1.0;
    }
    /// the key of SOURCE EXT
    fn has_sidechain(&self) -> bool {
        true
    }
    fn start(&mut self, sr: f64) {
        let mut e = satgate_dsp::GateEngine::new(sr);
        e.set_params(&satgate_dsp::spec::to_dsp(&self.v, self.curves));
        self.e = Some(e);
    }
    fn latency(&self) -> u32 {
        self.e.as_ref().map(|e| e.latency()).unwrap_or(0)
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], sc: Option<(&[f32], &[f32])>, t: Transport) {
        let e = self.e.as_mut().expect("started");
        e.set_params(&satgate_dsp::spec::to_dsp(&self.v, self.curves));
        e.set_tempo(t.tempo);
        e.set_transport(true, Some(t.beats));
        e.process(l, r, sc, &[]);
    }
}

pub struct SatVerb {
    v: satverb_dsp::spec::Values,
    /// the sat strips' drawn curves, one per member
    curves: [Curve; satverb_dsp::chain::MEMBERS],
    /// the GATE page's drawn envelope (ENVELOPE)
    env: satverb_dsp::preset::EnvState,
    /// SOLO: bit k = slot k + 1 (saved with a project, not a parameter or a preset)
    solo: u8,
    e: Option<Box<satverb_dsp::chain::Chain>>,
    /// the gate's lowest gain this block (1 = open)
    g_min: f64,
}
impl SatVerb {
    fn params(&self) -> satverb_dsp::chain::ChainParams {
        let mut d = satverb_dsp::spec::to_dsp(&self.v);
        d.set_curves(&self.curves);
        d.env_curve = Curve::from_parts(&self.env.1, &self.env.2);
        d.solo = self.solo & 7;
        d
    }
}
impl Unit for SatVerb {
    common_base!(satverb_dsp, "satverb");
    fn load_preset(&mut self, r: PresetRef) -> Result<String, String> {
        let p = find_preset!(satverb_dsp, "satverb", self, r);
        for (n, v) in p.writes() {
            self.v.set(n, v);
        }
        self.curves = p.strip_curves();
        self.env = p.env_state();
        Ok(p.name.clone())
    }
    fn capture(&self, name: &str) -> (String, &'static str) {
        let p = satverb_dsp::preset::Preset::capture_with(name, |n| self.v.get(n).unwrap_or(0.0), &self.curves)
            .with_env(&self.env);
        (p.to_json(), satverb_dsp::preset::EXT)
    }
    /// SOLO: `solo=1`, `solo=1+3`, `solo=13` or `solo=off`
    fn set_extra(&mut self, key: &str, text: &str) -> Option<Result<(), String>> {
        if key != "solo" {
            return None;
        }
        let t = text.trim().to_ascii_lowercase();
        if matches!(t.as_str(), "off" | "0" | "none" | "") {
            self.solo = 0;
            return Some(Ok(()));
        }
        let mut m = 0u8;
        for c in t.chars() {
            match c {
                '1'..='3' => m |= 1 << (c as u8 - b'1'),
                '+' | ' ' => {}
                _ => {
                    return Some(Err(format!(
                        "satverb: solo takes the slots to solo (1, 2, 3: solo=1+3) or off, not '{text}'"
                    )))
                }
            }
        }
        self.solo = m;
        Some(Ok(()))
    }
    fn extras(&self) -> Vec<(&'static str, String)> {
        let s = if self.solo == 0 {
            "off".to_string()
        } else {
            (0..3).filter(|k| self.solo & (1 << k) != 0).map(|k| (k + 1).to_string()).collect::<Vec<_>>().join("+")
        };
        vec![("solo", s)]
    }
    /// the key of GATE SOURCE EXT
    fn has_sidechain(&self) -> bool {
        true
    }
    fn take_meters(&mut self, m: &mut Meters) {
        let gr = (-20.0 * self.g_min.max(1e-9).log10()).min(90.0); // 90 = REDUCTION's floor
        m.max("gate_reduction_db", gr);
        let e = self.e.as_mut().expect("started");
        m.max("comp_gr_db", e.take_comp_gr());
        self.g_min = 1.0;
    }
    fn start(&mut self, sr: f64) {
        let mut c = Box::new(satverb_dsp::chain::Chain::new(sr));
        c.set(&self.params());
        c.reset();
        self.e = Some(c);
        self.g_min = 1.0;
    }
    fn latency(&self) -> u32 {
        0
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], sc: Option<(&[f32], &[f32])>, t: Transport) {
        let cp = self.params();
        let bypass = self.v.bypass;
        let e = self.e.as_mut().expect("started");
        e.set_tempo(t.tempo);
        e.set(&cp);
        e.set_transport(true, Some(t.beats));
        e.begin_block(l.len());
        for i in 0..l.len() {
            let x = [l[i] as f64, r[i] as f64];
            let key = sc.map(|(a, b)| [a[i] as f64, b[i] as f64]);
            let y = e.tick_key(x, key);
            if cp.gate_on {
                self.g_min = self.g_min.min(e.gate_env());
            }
            let y = if bypass { x } else { y };
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
        }
    }
}

/// A fresh unit of plug-in `name` at its defaults (its INIT).
pub fn make(name: &str) -> Option<Box<dyn Unit>> {
    Some(match name {
        "satcomp" => Box::new(SatComp {
            v: Default::default(),
            curves: plain(),
            e: None,
        }),
        "satxcomp" => Box::new(SatXComp {
            v: Default::default(),
            curves: [plain(); satxcomp_dsp::NB],
            e: None,
        }),
        "satlim" => Box::new(SatLim {
            v: Default::default(),
            curves: plain(),
            e: None,
        }),
        "satdiff" => Box::new(SatDiff {
            v: Default::default(),
            curves: [plain(); 2],
            e: None,
        }),
        "sateq" => Box::new(SatEq {
            v: Default::default(),
            curves: [plain(); 2 * sateq_dsp::NB],
            mid_side: false,
            e: None,
        }),
        "satfilt" => Box::new(SatFilt {
            v: Default::default(),
            curves: satfilt_dsp::Drawn::plain(),
            e: None,
        }),
        "satgate" => Box::new(SatGate {
            v: Default::default(),
            curves: satgate_dsp::params::default_env_curve(),
            e: None,
        }),
        "satverb" => Box::new(SatVerb {
            v: Default::default(),
            curves: [Curve::linear(); satverb_dsp::chain::MEMBERS],
            env: satverb_dsp::preset::default_env(),
            solo: 0,
            e: None,
            g_min: 1.0,
        }),
        _ => return None,
    })
}

/// The parameter `id` of `u`, or an error naming the closest ids.
pub fn find<'a>(u: &'a dyn Unit, id: &str) -> Result<&'a ParamSpec, String> {
    if let Some(s) = satcomp_dsp::paramspec::find(u.specs(), id) {
        return Ok(s);
    }
    let mut near: Vec<(usize, &str)> = u
        .specs()
        .iter()
        .map(|s| (edit_distance(id, s.id), s.id))
        .collect();
    near.sort();
    let hint: Vec<&str> = near
        .iter()
        .take_while(|n| n.0 <= 3)
        .take(3)
        .map(|n| n.1)
        .collect();
    Err(if hint.is_empty() {
        format!(
            "{}: unknown parameter '{id}' (satcomp params {} lists them)",
            u.id(),
            u.id()
        )
    } else {
        format!(
            "{}: unknown parameter '{id}' (did you mean {}?)",
            u.id(),
            hint.iter()
                .map(|h| format!("'{h}'"))
                .collect::<Vec<_>>()
                .join(" or ")
        )
    })
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + (ca != *cb) as usize)
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plug_in_starts_at_its_defaults_and_names_a_typo() {
        for n in NAMES {
            let u = make(n).unwrap();
            assert_eq!(u.id(), n);
            for s in u.specs() {
                assert_eq!(u.get(s.slot), Some(s.default), "{n}: {}", s.id);
            }
        }
        let u = make("satlim").unwrap();
        assert!(find(&*u, "treshold")
            .unwrap_err()
            .contains("did you mean 'threshold'"));
        assert!(find(&*u, "zzzzzzzzzz")
            .unwrap_err()
            .contains("satcomp params satlim"));
        assert!(make("nope").is_none());
    }

    /// --save-preset then -p gives back exactly the same settings: every parameter of every plug-in, set off its default, is
    /// saved and loaded into a fresh unit and must read back bit for bit.
    #[test]
    fn a_saved_preset_loads_back_to_the_same_settings() {
        let dir = std::env::temp_dir().join(format!("satcomp-cli-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in NAMES {
            let mut u = make(n).unwrap();
            for s in u.specs() {
                let v = s.min + (s.max - s.min) * 0.37;
                u.set(s.slot, v);
            }
            let (text, ext) = u.capture("roundtrip");
            let path = dir.join(format!("{n}.{ext}"));
            std::fs::write(&path, &text).unwrap();
            let mut w = make(n).unwrap();
            w.load_preset(PresetRef::File(&path)).unwrap();
            for s in u.specs() {
                let (a, b) = (u.get(s.slot).unwrap(), w.get(s.slot).unwrap());
                // parameters presets never store (performance switches) stay at the fresh unit's default
                let stored = text.contains(&format!("\"{}\"", s.id));
                if stored {
                    assert_eq!(a.to_bits(), b.to_bits(), "{n}: {} saved {a}, loaded {b}", s.id);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_factory_preset_loads_by_name_ignoring_case_and_punctuation() {
        let mut u = make("satlim").unwrap();
        assert_eq!(
            u.load_preset(PresetRef::Name("faulty_gate")).unwrap(),
            "Faulty Gate"
        );
        assert!(u
            .load_preset(PresetRef::Name("no such preset"))
            .unwrap_err()
            .contains("try: INIT"));
    }

    /// SatVerb's drawings (a strip curve per member, the GATE envelope) travel through --save-preset and -p.
    #[test]
    fn satverb_drawings_survive_a_saved_preset() {
        let mut u = SatVerb {
            v: Default::default(),
            curves: [Curve::linear(); satverb_dsp::chain::MEMBERS],
            env: satverb_dsp::preset::default_env(),
            solo: 0,
            e: None,
            g_min: 1.0,
        };
        u.curves[3] = Curve::from_points(&[(-1.0, -1.0), (0.0, 0.4), (1.0, 1.0)]);
        u.env.1 = vec![(0.0, 0.0), (0.3, 1.0), (1.0, 0.0)];
        let (json, ext) = u.capture("drawn");
        assert_eq!(ext, "satverb");
        let path = std::env::temp_dir().join(format!("satcomp-cli-verb-{}.satverb", std::process::id()));
        std::fs::write(&path, json).unwrap();
        let mut w = make("satverb").unwrap();
        w.load_preset(PresetRef::File(&path)).unwrap();
        let _ = std::fs::remove_file(&path);
        // the drawings only: a skewed parameter's value may move by an ulp through the plug-in's normalise / unnormalise
        let drawn = |j: &str| {
            let p = satverb_dsp::preset::Preset::from_json(j).unwrap();
            (p.curves, p.env)
        };
        let (a, b) = (drawn(&w.capture("drawn").0), drawn(&u.capture("drawn").0));
        assert!(!a.0.is_empty() && a.1.is_some());
        assert_eq!(a, b, "curves and envelope read back unchanged");
    }
}
