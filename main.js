// Progressive enhancements only: the page is complete without this file.
window.fioReady = true;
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
  const center = document.querySelector('[data-center]');
  const amber = wipe.querySelector('.wipe-a');
  const lunar = wipe.querySelector('.wipe-b');
  label.hidden = false;
  center.hidden = false;
  document.querySelector('[data-instructions]').hidden = false;
  const set = value => {
    const pos = Math.round(Math.min(100, Math.max(0, value)));
    wipe.style.setProperty('--pos', pos + '%');
    range.value = String(pos);
    range.setAttribute('aria-valuetext', pos + '% Amber, ' + (100 - pos) + '% Lunar');
    // Never show a grade name over the opposite picture.
    const width = wipe.clientWidth;
    amber.hidden = width * pos / 100 < 108;
    lunar.hidden = width * (100 - pos) / 100 < 108;
  };
  const fromPointer = event => {
    const box = wipe.getBoundingClientRect();
    set(((event.clientX - box.left) / box.width) * 100);
  };
  let pointer = null;
  let touchStart = null;
  wipe.addEventListener('pointerdown', event => {
    if (!event.isPrimary || event.button !== 0 || pointer !== null) return;
    pointer = event.pointerId;
    wipe.setPointerCapture(event.pointerId);
    // A finger may be starting a vertical scroll.
    touchStart = event.pointerType === 'touch' ? {x:event.clientX, y:event.clientY} : null;
    if (!touchStart) fromPointer(event);
  });
  wipe.addEventListener('pointermove', event => {
    if (event.pointerId !== pointer) return;
    if (touchStart) {
      const dx = Math.abs(event.clientX - touchStart.x);
      const dy = Math.abs(event.clientY - touchStart.y);
      if (dx < 8 || dx < dy) return;
      touchStart = null;
    }
    fromPointer(event);
  });
  wipe.addEventListener('pointerup', event => {
    if (event.pointerId !== pointer) return;
    if (!touchStart || Math.abs(event.clientY - touchStart.y) < 8) fromPointer(event);
    pointer = null;
  });
  const stop = event => {
    if (event.pointerId === pointer) pointer = null;
  };
  wipe.addEventListener('lostpointercapture', stop);
  wipe.addEventListener('pointercancel', stop);
  range.addEventListener('input', () => set(Number(range.value)));
  center.addEventListener('click', () => set(50));
  window.addEventListener('resize', () => set(Number(range.value)));
  set(Number(range.value));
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
