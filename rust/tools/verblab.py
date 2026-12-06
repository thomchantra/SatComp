#!/usr/bin/env python3
"""verblab: measure reverb / pad renders against references (SatVerb spec 19.11).

Needs numpy (Homebrew's python3 has it). Reads 16/24/32-bit PCM or 32-bit float WAV, stereo or mono.

    python3 rust/tools/verblab.py --seg 0 --hold 9.2 wavtest/satverblab/CHORD_*.wav
    python3 rust/tools/verblab.py --seg 0 --hold 2.1 --stab wavtest/satverblab/STAB_*.wav

--seg = where the note starts (s), --hold = how long the dry note is held (s). Per file it prints:
  bloom   level re the peak at fixed times after the onset, the peak time, the level at note-off
  decay   time from note-off to -20 / -40 / -60 dB re the peak, and the slope 0.5..5 s after note-off (dB/s)
  stereo  L/R correlation and side / mid (dB), held and tail
  tone    spectral centroid held and tail, energy share per octave (C1..C9) over time windows
  low     spectral flatness 20..190 Hz in the tail (1 = noise bed, ~0 = tonal)
  wobble  envelope deviation from a smooth fit (dB): movement in the tail
"""
import argparse
import struct
import sys
import wave

import numpy as np

NOTE = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']
HOP = 0.02


def load(path):
    try:
        w = wave.open(path, 'rb')
        n, ch, sw, sr = w.getnframes(), w.getnchannels(), w.getsampwidth(), w.getframerate()
        raw = w.readframes(n)
        w.close()
        if sw == 2:
            x = np.frombuffer(raw, '<i2') / 32768.0
        elif sw == 3:
            b = np.frombuffer(raw, np.uint8).reshape(-1, 3)
            v = (b[:, 0].astype(np.int32) | (b[:, 1].astype(np.int32) << 8) | (b[:, 2].astype(np.int32) << 16))
            x = np.where(v >= 1 << 23, v - (1 << 24), v) / float(1 << 23)
        else:
            x = np.frombuffer(raw, '<i4') / 2.0 ** 31
    except wave.Error:  # float WAV: walk the chunks by hand
        data = open(path, 'rb').read()
        i, fmt, body = 12, None, None
        while i + 8 <= len(data):
            cid, size = data[i:i + 4], struct.unpack('<I', data[i + 4:i + 8])[0]
            if cid == b'fmt ':
                fmt = struct.unpack('<HHIIHH', data[i + 8:i + 24])
            elif cid == b'data':
                body = data[i + 8:i + 8 + size]
            i += 8 + size + (size & 1)
        ch, sr, bits = fmt[1], fmt[2], fmt[5]
        x = np.frombuffer(body, '<f4' if bits == 32 else '<f8').astype(np.float64)
    x = x.reshape(-1, ch)
    if ch == 1:
        x = np.repeat(x, 2, 1)
    return x[:, :2], sr


def env_db(x, sr):
    m = x.mean(1)
    h = int(sr * HOP)
    k = len(m) // h
    return 20 * np.log10(np.sqrt((m[:k * h].reshape(k, h) ** 2).mean(1)) + 1e-12)


def power(m, sr, a, b, n=1 << 15):
    s = m[int(a * sr):int(b * sr)]
    if len(s) < n:
        n = 1 << max(10, int(np.log2(max(len(s), 1024))))
    if len(s) < n:
        return None, None
    w = np.hanning(n)
    acc = sum(np.abs(np.fft.rfft(s[i:i + n] * w)) ** 2 for i in range(0, len(s) - n + 1, n // 2))
    return np.fft.rfftfreq(n, 1 / sr), acc


def octaves(f, p):
    out = np.array([p[(f >= 32.703 * 2 ** o) & (f < 32.703 * 2 ** (o + 1))].sum() for o in range(9)])
    return np.round(10 * np.log10(out / out.sum() + 1e-12), 0)


def stereo(x, sr, a, b):
    s = x[int(a * sr):int(b * sr)]
    if len(s) < 100:
        return float('nan'), float('nan')
    l, r = s[:, 0], s[:, 1]
    c = (l * r).sum() / np.sqrt((l * l).sum() * (r * r).sum() + 1e-30)
    sm = ((l - r) ** 2).sum() / (((l + r) ** 2).sum() + 1e-30)
    return c, 10 * np.log10(sm + 1e-20)


def wobble(e, a, b):
    s = e[int(a / HOP):int(b / HOP)]
    if len(s) < 20:
        return float('nan')
    t = np.arange(len(s))
    return float(np.std(s - np.polyval(np.polyfit(t, s, 2), t)))


def centroid(f, p):
    return float((f * p).sum() / p.sum()) if f is not None and p.sum() > 0 else float('nan')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--seg', type=float, default=0.0)
    ap.add_argument('--hold', type=float, required=True)
    ap.add_argument('--stab', action='store_true', help='short notes: bloom times suited to stabs')
    ap.add_argument('files', nargs='+')
    a = ap.parse_args()
    times = [0.1, 0.25, 0.5, 1, 2, 3, 5, 8, 12, 20] if a.stab else [0.25, 0.5, 1, 2, 3, 5, 7, 9]
    for path in a.files:
        x, sr = load(path)
        m = x.mean(1)
        e = env_db(x, sr)
        i0 = int(a.seg / HOP)
        seg = e[i0:i0 + int(60 / HOP)]
        pk = seg.max()
        at = lambda t: seg[min(int(t / HOP), len(seg) - 1)] - pk
        after = seg[int(a.hold / HOP):]

        def below(d):
            z = np.flatnonzero(after < pk - d)
            return z[0] * HOP if len(z) else float('nan')

        win = after[int(0.5 / HOP):int(5 / HOP)]
        slope = np.polyfit(np.arange(len(win)) * HOP, win, 1)[0] if len(win) > 10 else float('nan')
        h0, h1 = a.seg + min(1.0, a.hold * 0.4), a.seg + a.hold
        t0, t1 = a.seg + a.hold + 0.5, a.seg + a.hold + 4.5
        fh, ph = power(m, sr, h0, h1)
        ft, pt = power(m, sr, t0, t1)
        ch, sh = stereo(x, sr, a.seg + 0.5, h1)
        ct, st = stereo(x, sr, t0, t1)
        print('==', path.split('/')[-1])
        print('  bloom  peak %.1f dBFS at %.2f s; re peak at %s s: %s; at note-off %.1f dB' % (
            pk, seg.argmax() * HOP, ','.join('%g' % t for t in times), [round(float(at(t)), 1) for t in times],
            at(a.hold)))
        print('  decay  -20 / -40 / -60 dB at +%.1f / +%.1f / +%.1f s after note-off; slope %.1f dB/s' % (
            below(20), below(40), below(60), slope))
        print('  stereo held corr %.2f S/M %.1f dB | tail corr %.2f S/M %.1f dB' % (ch, sh, ct, st))
        print('  tone   centroid held %.0f Hz, tail %.0f Hz; wobble held %.2f dB, tail %.2f dB' % (
            centroid(fh, ph), centroid(ft, pt), wobble(e, a.seg + 1, h1), wobble(e, t0, t1)))
        for w0, w1 in [(0, 3), (3, 6), (6, a.hold), (a.hold, a.hold + 4), (a.hold + 4, a.hold + 8),
                       (a.hold + 8, a.hold + 16), (a.hold + 16, a.hold + 30)]:
            if w1 <= w0:
                continue
            f, p = power(m, sr, a.seg + w0, a.seg + w1)
            if f is not None and p.sum() > 1e-12:
                print('  oct    %5.1f-%5.1f s  C1..C9 %s' % (w0, w1, octaves(f, p)))
        if ft is not None:
            sel = (ft > 20) & (ft < 190)
            if pt[sel].sum() > 0:
                fl = np.exp(np.mean(np.log(pt[sel] + 1e-30))) / np.mean(pt[sel])
                print('  low    flatness 20-190 Hz in the tail %.2f' % fl)


if __name__ == '__main__':
    sys.exit(main())
