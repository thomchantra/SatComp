// Dry/wet demo player. Both files run as two looping sources started on the same clock tick, so they stay
// sample-aligned, and MIX is a linear crossfade between them, like a plug-in's mix knob.

const MIX_DEFAULT = 0.5;
const VOL_DEFAULT = 1;

export function createPlayer(root) {
  root.innerHTML = `
    <div class="row">
      <button type="button" class="cell play" aria-label="Play"></button>
      <span class="cell label">DEMO</span>
      <span class="clips"></span>
    </div>
    <label class="cell bar seek"><i></i><span class="elapsed">0.00</span><span class="remain">-0.00</span>
      <input type="range" min="0" max="1" step="0.001" value="0" aria-label="Position" /></label>
    <div class="row">
      <button type="button" class="cell side dry">DRY</button>
      <button type="button" class="cell side wet">WET</button>
      <label class="cell bar mix" title="Double-click to reset"><i></i><span>MIX</span><span class="value"></span>
        <input type="range" min="0" max="1" step="0.01" aria-label="Dry / wet mix" /></label>
      <label class="cell bar vol" title="Double-click to reset"><i></i><span>VOL</span><span class="value"></span>
        <input type="range" min="0" max="1" step="0.01" aria-label="Volume" /></label>
    </div>`;

  const $ = (s) => root.querySelector(s);
  const playBtn = $('.play');
  const clipBox = $('.clips');
  const seek = $('.seek input');

  let ctx, gains, sources = [], buffers = null;
  let clips = [], index = 0, offset = 0, startedAt = 0, playing = false, loadId = 0, raf = 0;
  const cache = new Map();
  const level = { mix: MIX_DEFAULT, vol: VOL_DEFAULT };

  function paint(name) {
    const el = $('.' + name);
    el.style.setProperty('--fill', level[name]);
    el.querySelector('.value').textContent = Math.round(level[name] * 100) + '%';
    el.querySelector('input').value = level[name];
    if (name === 'mix') {
      $('.dry').classList.toggle('active', level.mix === 0);
      $('.wet').classList.toggle('active', level.mix === 1);
    }
  }

  function applyGains() {
    if (!ctx) return;
    const t = ctx.currentTime;
    gains.dry.gain.setTargetAtTime(1 - level.mix, t, 0.01);
    gains.wet.gain.setTargetAtTime(level.mix, t, 0.01);
    gains.out.gain.setTargetAtTime(level.vol, t, 0.01);
  }

  for (const [name, fallback] of [['mix', MIX_DEFAULT], ['vol', VOL_DEFAULT]]) {
    const input = $(`.${name} input`);
    input.addEventListener('input', () => { level[name] = +input.value; paint(name); applyGains(); });
    input.addEventListener('dblclick', () => { level[name] = fallback; paint(name); applyGains(); });
    paint(name);
  }

  for (const [name, value] of [['dry', 0], ['wet', 1]]) {
    $('.' + name).addEventListener('click', () => { level.mix = value; paint('mix'); applyGains(); });
  }

  function audio() {
    if (ctx) return ctx;
    ctx = new AudioContext();
    gains = { dry: ctx.createGain(), wet: ctx.createGain(), out: ctx.createGain() };
    gains.dry.gain.value = 1 - level.mix;
    gains.wet.gain.value = level.mix;
    gains.out.gain.value = level.vol;
    gains.dry.connect(gains.out);
    gains.wet.connect(gains.out);
    gains.out.connect(ctx.destination);
    return ctx;
  }

  const duration = () => (buffers ? Math.min(buffers.dry.duration, buffers.wet.duration) : 0);
  const position = () => {
    const d = duration();
    return d ? (playing ? offset + Math.max(0, ctx.currentTime - startedAt) : offset) % d : 0;
  };

  function showPosition() {
    const d = duration(), p = position();
    $('.elapsed').textContent = p.toFixed(2);
    $('.remain').textContent = '-' + (d - p).toFixed(2);
    $('.seek').style.setProperty('--fill', d ? p / d : 0);
    seek.value = d ? p / d : 0;
  }

  function tick() {
    showPosition();
    if (playing) raf = requestAnimationFrame(tick);
  }

  function stopSources() {
    for (const s of sources) s.stop();
    sources = [];
    cancelAnimationFrame(raf);
  }

  function startSources() {
    const when = ctx.currentTime + 0.02;
    sources = ['dry', 'wet'].map((k) => {
      const s = ctx.createBufferSource();
      s.buffer = buffers[k];
      s.loop = true;
      s.loopEnd = duration();
      s.connect(gains[k]);
      s.start(when, offset);
      return s;
    });
    startedAt = when;
    raf = requestAnimationFrame(tick);
  }

  function setPlaying(on) {
    playing = on;
    playBtn.classList.toggle('on', on);
    playBtn.setAttribute('aria-label', on ? 'Pause' : 'Play');
  }

  function pause() {
    if (!playing) return;
    offset = position();
    setPlaying(false);
    stopSources();
    showPosition();
  }

  async function decode(url) {
    if (!cache.has(url)) {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`${url}: ${res.status}`);
      cache.set(url, await ctx.decodeAudioData(await res.arrayBuffer()));
    }
    return cache.get(url);
  }

  async function load() {
    if (buffers) return true;
    const id = ++loadId;
    const clip = clips[index];
    try {
      const pair = clip
        ? { dry: await decode(clip.dry), wet: await decode(clip.wet) }
        : testTone(ctx);
      if (id !== loadId) return false; // another plug-in or clip was picked meanwhile
      buffers = pair;
      return true;
    } catch (err) {
      console.error(err);
      $('.label').textContent = 'NO AUDIO';
      return false;
    }
  }

  playBtn.addEventListener('click', async () => {
    if (playing) return pause();
    await audio().resume();
    if (!(await load()) || playing) return;
    setPlaying(true);
    startSources();
  });

  seek.addEventListener('input', () => {
    if (!buffers) return;
    offset = Math.min(+seek.value * duration(), duration() - 0.001);
    if (playing) { stopSources(); startSources(); }
    showPosition();
  });

  function select(i) {
    const resume = playing;
    pause();
    index = i;
    offset = 0;
    buffers = null;
    loadId++;
    [...clipBox.children].forEach((b, n) => b.classList.toggle('active', n === i));
    showPosition();
    if (resume) playBtn.click();
  }

  return {
    /** Swap in another plug-in's clips. Stops playback. */
    setClips(list) {
      pause();
      clips = list;
      $('.label').textContent = list.length ? 'DEMO' : 'TEST TONE';
      clipBox.replaceChildren(...list.map((_, i) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'cell clip';
        b.textContent = String(i + 1).padStart(2, '0');
        b.addEventListener('click', () => select(i));
        return b;
      }));
      select(0);
    },
  };
}

// Stand-in until the real bounces exist: a two-second drum loop, and the same loop driven into tanh.
function testTone(ctx) {
  const rate = ctx.sampleRate, len = rate * 2;
  const dry = ctx.createBuffer(1, len, rate), wet = ctx.createBuffer(1, len, rate);
  const d = dry.getChannelData(0), w = wet.getChannelData(0);
  let seed = 1;
  const noise = () => ((seed = (seed * 16807) % 2147483647) / 1073741823.5) - 1;
  for (let i = 0; i < len; i++) {
    const t = i / rate, beat = t % 0.5, eighth = t % 0.25;
    const kick = Math.sin(2 * Math.PI * (45 * beat - 3 * Math.exp(-beat * 30))) * Math.exp(-beat * 9);
    const snare = t % 1 >= 0.5 ? noise() * Math.exp(-beat * 22) * 0.5 : 0;
    const hat = noise() * Math.exp(-eighth * 90) * 0.12;
    d[i] = 0.55 * kick + 0.6 * snare + hat;
    w[i] = 0.5 * Math.tanh(5 * d[i]);
  }
  return { dry, wet };
}
