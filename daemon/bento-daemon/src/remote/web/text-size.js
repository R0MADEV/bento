// Text size per section of the page. A phone has no Cmd + / −, so each
// section (`data-text-section="<key>"`) gets an A− / A / A+ control in its
// header (`.ts-ctl[data-for="<key>"]`). Only that section's content is
// scaled (shared.css zooms its children), its box stays the size it was;
// the size is remembered per section. What draws its own text, the
// terminal, hears it as `bento:text-scale`.

const TEXT_SCALE_MIN = 0.8;
const TEXT_SCALE_MAX = 2;
const TEXT_SCALE_STEP = 0.1;
const TEXT_SCALE_KEY = 'bento.textScale.';

// One step `up` or `down` from `scale`, or back to 100 % on `reset`.
function nextTextScale(scale, step) {
  if (step === 'reset') return 1;
  const delta = step === 'up' ? TEXT_SCALE_STEP : -TEXT_SCALE_STEP;
  const next = Math.round((scale + delta) * 10) / 10;
  return Math.min(TEXT_SCALE_MAX, Math.max(TEXT_SCALE_MIN, next));
}

function textScaleOf(key) {
  const saved = Number.parseFloat(localStorage.getItem(TEXT_SCALE_KEY + key) || '');
  if (!Number.isFinite(saved)) return 1;
  return Math.min(TEXT_SCALE_MAX, Math.max(TEXT_SCALE_MIN, saved));
}

// Paints `scale` on every section named `key` and tells whoever draws by itself.
function applyTextScale(key, scale) {
  document.querySelectorAll('[data-text-section="' + key + '"]').forEach(section => {
    section.style.setProperty('--section-font-scale', String(scale));
  });
  window.dispatchEvent(new CustomEvent('bento:text-scale', { detail: { key, scale } }));
}

function setTextScale(key, step) {
  const scale = nextTextScale(textScaleOf(key), step);
  localStorage.setItem(TEXT_SCALE_KEY + key, String(scale));
  applyTextScale(key, scale);
}

const TEXT_SIZE_BUTTONS = [['down', 'A−', 'Letra más pequeña'], ['reset', 'A', 'Tamaño normal'], ['up', 'A+', 'Letra más grande']];

// Fills every control with its buttons and opens each section at its size.
function mountTextSizes() {
  document.querySelectorAll('.ts-ctl[data-for]').forEach(control => {
    if (control.childElementCount > 0) return;
    const key = control.dataset.for;
    for (const [step, label, title] of TEXT_SIZE_BUTTONS) {
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.step = step;
      button.textContent = label;
      button.title = title;
      button.onclick = event => { event.stopPropagation(); setTextScale(key, step); };
      control.appendChild(button);
    }
  });
  const keys = new Set();
  document.querySelectorAll('[data-text-section]').forEach(section => keys.add(section.dataset.textSection));
  keys.forEach(key => {
    const scale = textScaleOf(key);
    if (scale !== 1) applyTextScale(key, scale);
  });
}

document.addEventListener('DOMContentLoaded', mountTextSizes);
