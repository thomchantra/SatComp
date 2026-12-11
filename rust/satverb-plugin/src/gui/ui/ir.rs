//! A reverb member's display: its impulse response rendered on a worker thread (a fresh chain at a low rate with that
//! reverb alone in slot 1, all wet, freeze and gate off; one view per column), drawn as its decay envelope in dB against time, with the RT60 read from it.
//! The live wet level rides on the right edge; a LOOP freeze shows its position along the bottom, a TAIL freeze its hold.

use super::{Gui, VU_RANGES};
use satcomp_ui::kit::Widgets;
use satverb_dsp::chain::{reverb_member, Chain, ChainParams, FRZ_TAIL, NONE, RVB_N};
use satverb_dsp::params::RVB_ALGOS;
use satverb_dsp::reverb::ReverbParams;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Render rate (the shape of the decay is what matters; 24 kHz halves the cost).
const SR: f64 = 24000.0;
/// Envelope bins, seconds each.
const BIN_S: f64 = 0.005;
/// Longest render.
const MAX_S: f64 = 10.0;
/// dB shown under the peak.
const FLOOR_DB: f32 = -72.0;

#[derive(Clone)]
pub struct Ir {
    /// peak level per bin, dB against the IR's peak (0 at the loudest bin)
    pub env: Vec<f32>,
    /// RT60 (s) from the energy decay (T30 doubled); NaN when it never decays that far
    pub rt60: f32,
}

pub struct IrView {
    /// the settings wanted and last rendered, as text
    want: String,
    last: String,
    t_change: f64,
    busy: Arc<AtomicBool>,
    out: Arc<parking_lot::Mutex<Option<Ir>>>,
    pub cur: Option<Ir>,
}

impl IrView {
    pub fn new() -> Self {
        Self { want: String::new(), last: String::new(), t_change: 0.0, busy: Arc::new(AtomicBool::new(false)), out: Arc::new(parking_lot::Mutex::new(None)), cur: None }
    }

    pub fn rebase(&mut self, now: f64) {
        self.t_change = now;
    }

    /// The preview's settings: reverb member `algo` alone (on, all wet), at the chain's OS, no freeze, no gate (what the
    /// tail is, not how it is played).
    fn key(d: &ChainParams, algo: u8) -> ChainParams {
        let a = (algo as usize).min(RVB_N - 1);
        let mut k = ChainParams { slots: [reverb_member(a as u8), NONE, NONE], os: d.os, mix: 1.0, ..ChainParams::default() };
        k.reverbs[a] = ReverbParams { on: true, mix: 1.0, ..d.reverbs[a] };
        k
    }

    /// Per frame: note a change, start a render once the settings rest for a moment, pick up a finished one.
    pub fn update(&mut self, d: &ChainParams, algo: u8, tempo: f64, now: f64) {
        let k = Self::key(d, algo);
        let ks = format!("{:?}|{}", k.reverbs[(algo as usize).min(RVB_N - 1)], k.os);
        if self.want != ks {
            self.want = ks;
            self.t_change = now;
        }
        if let Some(ir) = self.out.lock().take() {
            self.cur = Some(ir);
        }
        let stale = self.last != self.want;
        if stale && !self.busy.load(Ordering::Acquire) && now - self.t_change > 0.06 {
            let p = k;
            self.last = self.want.clone();
            if cfg!(test) {
                // tests run it in place: the frames stay deterministic
                self.cur = Some(render(&p, tempo));
                return;
            }
            self.busy.store(true, Ordering::Release);
            let (busy, out) = (self.busy.clone(), self.out.clone());
            let spawned = std::thread::Builder::new().name("satverb-ir".into()).stack_size(1 << 20).spawn(move || {
                let ir = render(&p, tempo);
                *out.lock() = Some(ir);
                busy.store(false, Ordering::Release);
            });
            if spawned.is_err() {
                self.busy.store(false, Ordering::Release);
            }
        }
    }

    pub fn rendering(&self) -> bool {
        self.busy.load(Ordering::Relaxed) || self.last != self.want
    }
}

/// The impulse response's envelope: an impulse into a fresh chain, the peak per bin, stopped once it has stayed 80 dB under
/// its peak for half a second (or at `MAX_S`).
pub fn render(p: &ChainParams, tempo: f64) -> Ir {
    let mut e = Chain::new(SR);
    e.set_tempo(tempo);
    e.set(p);
    e.reset();
    let per = (BIN_S * SR) as usize;
    let mut env = Vec::new();
    let mut energy = Vec::new();
    let (mut peak, mut quiet) = (0.0f64, 0usize);
    let mut i = 0usize;
    'outer: while (i as f64) < MAX_S * SR {
        e.begin_block(per);
        let (mut pk, mut en) = (0.0f64, 0.0f64);
        for _ in 0..per {
            let x = if i == 0 { 0.5 } else { 0.0 };
            let y = e.tick([x, x]);
            pk = pk.max(y[0].abs().max(y[1].abs()));
            en += y[0] * y[0] + y[1] * y[1];
            i += 1;
        }
        peak = peak.max(pk);
        env.push(pk);
        energy.push(en);
        if peak > 0.0 && pk < peak * 1e-4 && env.len() * per > (0.3 * SR) as usize {
            quiet += 1;
            if quiet as f64 * BIN_S > 0.5 {
                break 'outer;
            }
        } else {
            quiet = 0;
        }
        if !pk.is_finite() {
            break;
        }
    }
    let pk = peak.max(1e-12);
    let env = env.iter().map(|v| (20.0 * (v / pk).max(1e-9).log10()) as f32).collect();
    Ir { env, rt60: rt60(&energy) }
}

fn rt60(energy: &[f64]) -> f32 {
    let mut edc = vec![0.0; energy.len()];
    let mut acc = 0.0;
    for k in (0..energy.len()).rev() {
        acc += energy[k];
        edc[k] = acc;
    }
    let total = edc.first().copied().unwrap_or(0.0).max(1e-30);
    let db = |k: usize| 10.0 * (edc[k] / total).max(1e-30).log10();
    let t5 = (0..edc.len()).find(|&k| db(k) < -5.0);
    let t35 = (0..edc.len()).find(|&k| db(k) < -35.0);
    match (t5, t35) {
        (Some(a), Some(b)) => (2.0 * (b - a) as f64 * BIN_S) as f32,
        _ => f32::NAN,
    }
}

fn secs(t: f32) -> String {
    if t >= 10.0 {
        format!("{:.0}s", t)
    } else if t >= 1.0 {
        format!("{:.1}s", t)
    } else {
        format!("{:.0}ms", t * 1000.0)
    }
}

impl Gui<'_> {
    /// The IR preview of reverb member `algo` in column `k` (see the module doc).
    pub(super) fn draw_ir(&mut self, k: usize, algo: u8, x: f32, y: f32, w: f32, h: f32) {
        let d = self.env.dsp;
        let tempo = self.env.shared.tempo.load(Ordering::Relaxed) as f64;
        let now = self.now;
        self.s.ir[k].update(&d, algo, tempo, now);
        self.setc(false);
        self.cv.boxr(x, y, w, h);
        self.grid10(x + 1.0, y + 1.0, w - 2.0, h - 2.0);
        let (px, py, pw, ph) = (x + 1.0, y + 14.0, w - 2.0, h - 26.0);
        let ir = self.s.ir[k].cur.clone();
        let mut dur = 1.0f32;
        if let Some(ir) = &ir {
            // the window: to where the envelope falls under the floor for good, rounded up
            let lastk = ir.env.iter().rposition(|&v| v > FLOOR_DB + 6.0).unwrap_or(0);
            let t = ((lastk + 1) as f64 * BIN_S) as f32 * 1.1;
            dur = [0.25f32, 0.5, 1.0, 2.0, 3.0, 5.0, 8.0, 10.0].into_iter().find(|&s| s >= t).unwrap_or(10.0);
            let solid = self.env.params.fft_solid.load(Ordering::Relaxed);
            let k0 = self.dk;
            if self.s.ir[k].rendering() {
                self.set_dk(k0 * 0.6);
            }
            self.setc(false);
            let cols = pw as usize;
            let mut lyv = 0.0f32;
            for c in 0..cols {
                // the loudest bin under the column
                let t0 = c as f32 / cols as f32 * dur;
                let t1 = (c + 1) as f32 / cols as f32 * dur;
                let (k0b, k1b) = ((t0 as f64 / BIN_S) as usize, ((t1 as f64 / BIN_S) as usize).max((t0 as f64 / BIN_S) as usize + 1));
                let v = ir.env.get(k0b..k1b.min(ir.env.len())).map(|s| s.iter().cloned().fold(FLOOR_DB, f32::max)).unwrap_or(FLOOR_DB);
                let hh = (((v - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0) * ph).floor();
                let cx = px + c as f32;
                if solid {
                    if hh > 0.0 {
                        self.cv.plot(cx, py + ph - hh, 1.0, hh);
                    }
                } else if c > 0 {
                    self.cv.line(cx - 1.0, py + ph - lyv, cx, py + ph - hh);
                }
                lyv = hh;
            }
            self.set_dk(k0);
        }
        // the live wet level on the right edge (dBFS on the meter's range)
        let wet = self.mval(3);
        let (rng, _) = VU_RANGES[self.vu_ri];
        let t = ((8.6858896 * wet.max(1e-7).ln() + rng) / rng).clamp(0.0, 1.0);
        if t > 0.0 {
            self.setc(true);
            let hh = (t * ph).floor();
            self.cv.fill(x + w - 4.0, py + ph - hh, 2.0, hh);
        }
        // labels
        self.setc(false);
        self.cv.set_font(1);
        self.cv.text(x + 3.0, y + 3.0, RVB_ALGOS[(algo as usize).min(RVB_ALGOS.len() - 1)]);
        let rt = ir.as_ref().map(|i| i.rt60).unwrap_or(f32::NAN);
        let rs = if rt.is_finite() { format!("RT {}", secs(rt)) } else if ir.is_some() { "RT INF".to_string() } else { "RT ...".to_string() };
        self.cv.textr_n(x, y + 3.0, w - 8.0, &rs);
        self.cv.text_n(x + 3.0, y + h - 11.0, "0");
        self.cv.textr_n(x, y + h - 11.0, w - 8.0, &secs(dur));
        // freeze state
        let frz = self.mval(5);
        if frz > 0.01 {
            self.setc(true);
            if d.frz_mode == FRZ_TAIL {
                self.cv.textc(x, y + h - 11.0, w, "TAIL FROZEN");
            } else {
                let lp = self.mval(4);
                self.cv.textc(x, y + h - 11.0, w, "LOOP");
                if lp >= 0.0 {
                    self.cv.fill(px, y + h - 3.0, (pw * lp.clamp(0.0, 1.0)).floor().max(1.0), 2.0);
                }
            }
            self.setc(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hall_decays_and_reads_an_rt60_and_a_held_tank_runs_to_the_limit() {
        use satverb_dsp::reverb::{HALL, TANK};
        use satverb_dsp::strip::{StripParams, LOOP};
        let mut hall = ChainParams::default();
        hall.reverbs[HALL as usize] = ReverbParams { feedback: 0.7, size: 0.6, ..hall.reverbs[HALL as usize] };
        let ir = render(&IrView::key(&hall, HALL), 120.0);
        assert!(ir.rt60.is_finite() && ir.rt60 > 0.3 && ir.rt60 < 10.0, "{}", ir.rt60);
        assert!((ir.env.len() as f64) * BIN_S < MAX_S - 0.5, "stopped early once silent");
        let sat = StripParams { on: true, stage: LOOP, ..StripParams::default() };
        let mut tank = ChainParams::default();
        tank.reverbs[TANK as usize] = ReverbParams { feedback: 1.2, sat, ..tank.reverbs[TANK as usize] };
        let ir = render(&IrView::key(&tank, TANK), 120.0);
        assert!(((ir.env.len() as f64) * BIN_S - MAX_S).abs() < 0.1);
    }
}
