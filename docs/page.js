const still = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (value) => Math.min(1, Math.max(0, value));
const all = (selector, inside = document) => [...inside.querySelectorAll(selector)];

// A pitch line as points, so that it can be bent and sung.
const pointsOf = (path) =>
  Array.from({ length: 25 }, (_, i) => path.getPointAtLength((path.getTotalLength() * i) / 24)).map(({ x, y }) => [x, y]);
const words = all('.name > div').map((cell) => {
  const pitch = cell.querySelector('.pitch');
  return { cell, pitch, levels: cell.querySelector('.levels'), text: cell.querySelector('span'), points: pointsOf(pitch) };
});

/* The five lines are strings: crossing one with the pointer plucks it, and the pitch lines on it swing along. */
const heights = [6, 18, 30, 42, 54];
const wide = words.length * 100;
const strings = heights.map(() => null);
let swinging = false;

function swing(string, x, now) {
  if (!string) return 0;
  const time = (now - string.start) / 1000;
  const shape = Math.sin((Math.PI / 2) * (x < string.x ? x / string.x : (wide - x) / (wide - string.x)));
  return string.size * shape * Math.exp(-3.2 * time) * Math.cos(34 * time);
}

// How far the drawing moves at a height that may lie between two strings.
function swingAt(x, y, now) {
  const place = Math.min(3.999, Math.max(0, (y - 6) / 12));
  const above = Math.floor(place);
  const part = place - above;
  return swing(strings[above], x, now) * (1 - part) + swing(strings[above + 1], x, now) * part;
}

const line = (points) => 'M' + points.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(2)}`).join('L');

function draw(now) {
  strings.forEach((string, i) => {
    if (string && now - string.start > 1800) strings[i] = null;
  });
  words.forEach(({ pitch, levels, points }, i) => {
    const left = i * 100;
    levels.setAttribute('d', heights.map((y, string) =>
      line(Array.from({ length: 21 }, (_, n) => [n * 5, y + swing(strings[string], left + n * 5, now)]))).join(''));
    pitch.setAttribute('d', line(points.map(([x, y]) => [x, y + swingAt(left + x, y, now)])));
  });
  swinging = strings.some(Boolean);
  if (swinging) requestAnimationFrame(draw);
}

function pluck(i, x, size) {
  strings[i] = { x: Math.min(wide - 20, Math.max(20, x)), size, start: performance.now() };
  if (!swinging) {
    swinging = true;
    requestAnimationFrame(draw);
  }
}

const header = document.querySelector('.top');
let before = null;
header.addEventListener('pointermove', (event) => {
  if (still.matches) return;
  const first = words[0].levels.ownerSVGElement.getBoundingClientRect();
  const scale = 100 / first.width;
  const x = (event.clientX - first.left) * scale;
  const y = (event.clientY - first.top) * scale;
  if (before !== null && x > 0 && x < wide) {
    heights.forEach((height, i) => {
      if ((before - height) * (y - height) < 0) pluck(i, x, Math.sign(y - before) * Math.min(9, 3 + Math.abs(y - before) * 0.5));
    });
  }
  before = y;
  // The nearer the pointer, the higher the character rises to it.
  if (event.pointerType === 'mouse') {
    words.forEach(({ text }, i) => {
      const far = clamp(Math.abs(x - (i * 100 + 50)) / 230);
      const near = 1 - far;
      text.style.translate = `0 ${(-0.07 * near).toFixed(3)}em`;
      text.style.scale = (1 + 0.08 * near).toFixed(3);
    });
  }
});
header.addEventListener('pointerleave', () => {
  before = null;
  words.forEach(({ text }) => (text.style.translate = text.style.scale = ''));
});

/* Sound, only ever after a click. Speaks with a Cantonese voice of the device; without one, it hums the pitch. */
const speech = window.speechSynthesis;
const voice = () =>
  speech?.getVoices().find(({ lang, localService }) => localService && /^(zh|yue)[-_](Hant[-_])?HK/i.test(lang));
voice(); // Some browsers only load their voices once asked.
let audio = null;
let humming = [];

function hum(tones) {
  audio ??= new AudioContext();
  audio.resume();
  humming.forEach((sound) => sound.stop());
  humming = tones.map((points, i) => {
    const start = audio.currentTime + 0.05 + i * 0.42;
    const sound = new OscillatorNode(audio, { type: 'sawtooth' });
    const loudness = new GainNode(audio, { gain: 0 });
    // From the lowest line to the highest is a little less than an octave.
    sound.frequency.setValueCurveAtTime(points.map(([, y]) => 130 * 2 ** (((54 - y) / 48) * 0.85)), start, 0.36);
    loudness.gain.setValueAtTime(0, start);
    loudness.gain.linearRampToValueAtTime(0.35, start + 0.05);
    loudness.gain.setValueAtTime(0.35, start + 0.26);
    loudness.gain.linearRampToValueAtTime(0, start + 0.38);
    for (const [frequency, Q] of [[650, 5], [1100, 7]]) {
      sound.connect(new BiquadFilterNode(audio, { type: 'bandpass', frequency, Q })).connect(loudness);
    }
    loudness.connect(audio.destination);
    sound.start(start);
    sound.stop(start + 0.4);
    return sound;
  });
}

function say(text, tones) {
  const speaker = voice();
  if (!speaker) return hum(tones);
  speech.cancel();
  const spoken = new SpeechSynthesisUtterance(text);
  spoken.voice = speaker;
  spoken.lang = speaker.lang;
  spoken.rate = 0.75;
  speech.speak(spoken);
}

function redraw(pitch, delay = 0) {
  if (still.matches) return;
  pitch.animate([{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], { duration: 420, delay, easing: 'ease-out', fill: 'backwards' });
}

words.forEach(({ cell, pitch, text, points }) =>
  cell.addEventListener('click', () => {
    say(text.textContent, [points]);
    redraw(pitch);
  }));
const nine = document.getElementById('hear-nine');
nine.hidden = false;
nine.addEventListener('click', () => {
  const sung = tones.filter(({ pitch }) => pitch.closest('.nine'));
  say(sung.map(({ text }) => text.textContent).join(''), sung.map(({ pitch }) => pointsOf(pitch)));
  sung.forEach(({ pitch }, i) => redraw(pitch, i * 340));
});
const hear = document.getElementById('hear');
hear.hidden = document.getElementById('hint').hidden = false;
hear.addEventListener('click', () => {
  say('有聲有字', words.map(({ points }) => points));
  words.forEach(({ pitch }, i) => redraw(pitch, i * 340));
});
const tones = all('.tones li').map((item) => ({ pitch: item.querySelector('.pitch'), text: item.querySelector('b') }));
tones.forEach(({ pitch, text }) => {
  const points = pointsOf(pitch);
  pitch.closest('button').addEventListener('click', () => {
    say(text.textContent, [points]);
    redraw(pitch);
  });
});

/* Scrolling is speaking: what is said and written appears as it comes up the screen, and goes back with it. */
function letters(element) {
  const found = [];
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  const texts = [];
  while (walker.nextNode()) texts.push(walker.currentNode);
  for (const text of texts) {
    if (!text.data.trim()) continue;
    const spans = [...(element.matches('.srt') ? text.data : text.data.trim())].map((letter) => {
      const span = document.createElement('span');
      span.textContent = letter;
      return span;
    });
    // Screen readers get the text in one piece.
    const seen = document.createElement('span');
    seen.setAttribute('aria-hidden', 'true');
    seen.append(...spans);
    const heard = document.createElement('span');
    heard.className = 'heard';
    heard.textContent = text.data;
    text.replaceWith(seen, heard);
    found.push(...spans);
  }
  return found;
}

const scenes = [];
const scene = (element, show) => scenes.push({ element, show, shown: -1 });
const reveal = (spans, part, hide) => spans.forEach((span, i) => hide(span, i >= Math.round(spans.length * part)));
const fade = (span, hidden) => (span.style.opacity = hidden ? 0 : '');
const drop = (span, hidden) => (span.style.display = hidden ? 'none' : '');

if (!still.matches) {
  all('.tones ol').forEach((list) => {
    const own = tones.filter(({ pitch }) => list.contains(pitch));
    scene(list, (part) =>
      own.forEach(({ pitch, text }, i) => {
        const drawn = clamp(part * (own.length + 1) * 0.5 - i * 0.5);
        pitch.style.strokeDashoffset = 1 - drawn;
        pitch.style.opacity = drawn ? '' : 0;
        text.style.translate = `0 ${(0.2 * (1 - drawn)).toFixed(3)}em`;
        text.style.opacity = drawn;
      }));
  });

  const [said, translated] = all('.screen p');
  const spoken = letters(said);
  scene(said.parentElement, (part) => {
    reveal(spoken, clamp(part / 0.75), fade);
    translated.style.opacity = clamp((part - 0.75) / 0.25);
  });

  const written = document.querySelector('.typed dd:last-child');
  const typed = letters(written);
  scene(written.closest('.demo'), (part) => reveal(typed, clamp((part - 0.3) / 0.7), drop));

  const file = document.querySelector('.srt');
  const subtitles = letters(file);
  scene(file, (part) => reveal(subtitles, part, fade));

  all('.translate dl div:not(.said) dd').forEach((row) =>
    scene(row.parentElement, (part) => (row.style.clipPath = part < 1 ? `inset(0 ${100 - part * 100}% 0 0)` : '')));
}

function show(everything) {
  const height = innerHeight;
  // Measure everything first; changing and measuring in turns makes scrolling stutter.
  const parts = scenes.map(({ element }) => {
    const { top, height: own } = element.getBoundingClientRect();
    return everything ? 1 : clamp((height * 0.95 - top - own * 0.3) / (height * 0.4));
  });
  scenes.forEach((scene, i) => {
    if (scene.shown !== parts[i]) scene.show((scene.shown = parts[i]));
  });
}

let waiting = false;
const update = () => {
  if (waiting) return;
  waiting = true;
  requestAnimationFrame(() => {
    waiting = false;
    show(false);
  });
};
addEventListener('scroll', update, { passive: true });
addEventListener('resize', update);
addEventListener('beforeprint', () => show(true));
addEventListener('afterprint', update);
show(false);
