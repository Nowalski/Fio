const controls = document.querySelector('[data-gallery-controls]');
const image = document.querySelector('#gallery-image');
const caption = document.querySelector('#gallery-caption');
const views = {
  split: ['split.webp', 'Fio Frame Lab showing the warm and cool versions of the same mountain-lake scene side by side.', 'SIDE BY SIDE · A/B REVIEW'],
  wipe: ['wipe.webp', 'The actual Fio player with a vertical wipe between two versions of the same picture.', 'VERTICAL WIPE · A/B REVIEW'],
  preview: ['preview.webp', 'A preview frame floats over the seekbar in the actual Fio Windows player.', 'SOURCE THUMBNAIL · LOCAL SDR'],
};

if (controls && image && caption) {
  const buttons = [...controls.querySelectorAll('button')];
  controls.hidden = false;
  let revision = 0;

  async function show(button) {
    const view = views[button.dataset.view];
    if (!view) return;
    const change = ++revision;
    const url = new URL('./assets/' + view[0], document.baseURI).href;
    const next = new Image();
    next.src = url;
    try {
      await next.decode();
    } catch {
      if (change === revision) caption.textContent = 'THIS VIEW COULD NOT LOAD. TRY AGAIN.';
      return;
    }
    if (change !== revision) return;
    buttons.forEach(item => item.setAttribute('aria-pressed', String(item === button)));
    image.src = url;
    image.alt = view[1];
    caption.textContent = view[2];
    image.classList.remove('swap');
    requestAnimationFrame(() => image.classList.add('swap'));
  }

  buttons.forEach((button, i) => {
    button.addEventListener('click', () => show(button));
    button.addEventListener('keydown', event => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      event.preventDefault();
      const next = buttons[(i + (event.key === 'ArrowLeft' ? -1 : 1) + buttons.length) % buttons.length];
      next.focus();
      show(next);
    });
  });
}
