import '@fontsource/fira-code/400.css';
import '@fontsource/fira-sans/400.css';
import './style.css';
import { plugins, manualUrl } from './plugins.js';
import { createPlayer } from './player.js';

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
  $('.tagline').textContent = p.tagline;
  $('.glance').replaceChildren(...p.features.map((f) => Object.assign(document.createElement('li'), { textContent: f })));
  $('.manual').href = manualUrl(p);
  player.setClips(p.clips);
}

show(1); // SatXComp, as in the mock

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
