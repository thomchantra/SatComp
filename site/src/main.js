import '@fontsource/fira-code/400.css';
import '@fontsource/fira-sans/400.css';
import './style.css';
import { plugins, manualUrl } from './plugins.js';
import { createPlayer } from './player.js';
import { changelog } from './changelog.js';

const $ = (s) => document.querySelector(s);
const rail = $('.rail');
const player = createPlayer($('.player'));
let current = -1;

const tabs = plugins.map((p, i) => {
  const tab = document.createElement('button');
  tab.type = 'button';
  tab.role = 'tab';
  tab.title = p.name;
  tab.setAttribute('aria-label', p.name);
  tab.innerHTML = `<img src="./assets/icon-${p.id}.svg" alt="" width="48" height="48" />`;
  tab.addEventListener('click', () => show(i));
  rail.append(tab);
  return tab;
});

rail.addEventListener('keydown', (e) => {
  const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
  if (!step) return;
  e.preventDefault();
  show((current + step + plugins.length) % plugins.length);
  tabs[current].focus();
});

function fillText(p) {
  $('.tagline').textContent = p.tagline;
  $('.glance').replaceChildren(...p.features.map((f) => Object.assign(document.createElement('li'), { textContent: f })));
}

// Hold the tagline and the list at the tallest plug-in's height for the current width, so switching tabs moves
// nothing.
function lockHeights() {
  const parts = [$('.tagline'), $('.glance')];
  for (const el of parts) el.style.minHeight = '';
  const tallest = parts.map(() => 0);
  for (const p of plugins) {
    fillText(p);
    parts.forEach((el, n) => (tallest[n] = Math.max(tallest[n], el.getBoundingClientRect().height)));
  }
  parts.forEach((el, n) => (el.style.minHeight = `${tallest[n]}px`));
  fillText(plugins[current]);
}

function show(i) {
  if (i === current) return;
  current = i;
  const p = plugins[i];
  tabs.forEach((t, n) => {
    t.setAttribute('aria-selected', n === i);
    t.tabIndex = n === i ? 0 : -1;
  });
  $('.name h3').textContent = p.name.toUpperCase();
  $('.name .ver').textContent = 'v' + p.version;
  const img = $('.shot img');
  img.src = `./assets/${p.id}.webp`;
  img.alt = `${p.name} plug-in window`;
  fillText(p);
  $('.manual').href = manualUrl(p);
  player.setClips(p.clips);
}

show(0); // SatComp first
lockHeights();
document.fonts.ready.then(lockHeights);
addEventListener('resize', lockHeights);

for (const button of document.querySelectorAll('.copy')) {
  button.addEventListener('click', async () => {
    const code = button.parentElement.querySelector('code');
    try {
      await navigator.clipboard.writeText(code.textContent);
      button.textContent = 'COPIED';
    } catch {
      getSelection().selectAllChildren(code);
      button.textContent = 'SELECTED';
    }
    setTimeout(() => (button.textContent = 'COPY'), 1600);
  });
}

// Hero carousel: crossfades every 7 s, pauses while hovered or focused, and stays put for reduced motion.
{
  const art = $('.hero-art');
  const slides = [...art.querySelectorAll('.slide')];
  const dots = slides.map((_, i) => {
    const d = document.createElement('button');
    d.type = 'button';
    d.setAttribute('aria-label', `Artwork ${i + 1}`);
    d.addEventListener('click', () => { go(i); restart(); });
    art.querySelector('.dots').append(d);
    return d;
  });
  let at = 0, timer = 0;
  function go(i) {
    at = i;
    slides.forEach((s, n) => s.classList.toggle('on', n === i));
    dots.forEach((d, n) => d.setAttribute('aria-current', n === i));
  }
  const stop = () => clearInterval(timer);
  const restart = () => {
    stop();
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) timer = setInterval(() => go((at + 1) % slides.length), 7000);
  };
  art.addEventListener('mouseenter', stop);
  art.addEventListener('mouseleave', restart);
  art.addEventListener('focusin', stop);
  art.addEventListener('focusout', restart);
  go(0);
  restart();
}

// Changelog: native <details name="..."> makes the accordion exclusive (one version open at a time). The newest is open.
const REPO = 'https://github.com/thomchantra/SatComp';
$('.changelog').replaceChildren(...changelog.map((r, i) => {
  const d = document.createElement('details');
  d.name = 'changelog';
  d.open = i === 0;
  const s = document.createElement('summary');
  s.innerHTML = '<span class="v"></span><span class="what"></span><span class="date dim"></span>';
  s.querySelector('.v').textContent = 'v' + r.v;
  s.querySelector('.what').textContent = r.summary;
  s.querySelector('.date').textContent = r.date;
  const ul = document.createElement('ul');
  ul.append(...r.items.map((t) => Object.assign(document.createElement('li'), { textContent: t })));
  const a = Object.assign(document.createElement('a'), { className: 'link', href: `${REPO}/releases/tag/v${r.v}`, textContent: 'FULL RELEASE NOTES →' });
  d.append(s, ul, a);
  return d;
}));
