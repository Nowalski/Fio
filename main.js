// Progressive enhancements only: the page is complete without this file.
window.fioReady = true;
const root = document.documentElement;
const still = matchMedia('(prefers-reduced-motion: reduce)');

// Grow the speed chart when it scrolls into view.
const items = [...document.querySelectorAll('.reveal')];
if ('IntersectionObserver' in window && !still.matches) {
  const seen = new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      entry.target.classList.add('in');
      seen.unobserve(entry.target);
    }
  }, { rootMargin: '0px 0px -8% 0px', threshold: 0.12 });
  items.forEach(item => seen.observe(item));
} else {
  items.forEach(item => item.classList.add('in'));
}

// Frame Lab style wipe between the two demo grades.
const wipe = document.querySelector('[data-wipe]');
if (wipe) {
  const label = wipe.querySelector('.wipe-range');
  const range = label.querySelector('input');
  label.hidden = false;
  const set = value => {
    const pos = Math.min(100, Math.max(0, value));
    wipe.style.setProperty('--pos', pos + '%');
    range.value = String(Math.round(pos));
  };
  const fromPointer = event => {
    const box = wipe.getBoundingClientRect();
    set(((event.clientX - box.left) / box.width) * 100);
  };
  let dragging = false;
  wipe.addEventListener('pointerdown', event => {
    dragging = true;
    wipe.setPointerCapture(event.pointerId);
    // A finger may only be scrolling past; its tap arrives as a click.
    if (event.pointerType !== 'touch') fromPointer(event);
  });
  wipe.addEventListener('click', fromPointer);
  wipe.addEventListener('pointermove', event => {
    if (dragging || event.pointerType === 'mouse') fromPointer(event);
  });
  const stop = () => { dragging = false; };
  wipe.addEventListener('pointerup', stop);
  wipe.addEventListener('pointercancel', stop);
  range.addEventListener('input', () => set(Number(range.value)));
}

// Crop: switch between the measured before and after captures.
const compare = document.querySelector('[data-compare]');
if (compare) {
  const toggle = compare.querySelector('.toggle');
  const buttons = [...toggle.querySelectorAll('button')];
  toggle.hidden = false;
  buttons.forEach(button => button.addEventListener('click', () => {
    compare.dataset.show = button.dataset.crop;
    buttons.forEach(other => other.setAttribute('aria-pressed', String(other === button)));
  }));
}
