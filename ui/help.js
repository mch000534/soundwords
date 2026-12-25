// A question mark shows and hides the longer explanation of what it stands next to.
document.addEventListener('click', (event) => {
  const button = event.target.closest('.help');
  if (!button) return;
  const more = document.getElementById(button.getAttribute('aria-controls'));
  more.hidden = !more.hidden;
  button.setAttribute('aria-expanded', !more.hidden);
});
