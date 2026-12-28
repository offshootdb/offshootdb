{
  const pages = [...document.querySelectorAll('.page')], links = [...document.querySelectorAll('nav a')], pick = document.getElementById('pick');
  const show = () => {
    const hash = location.hash.slice(1), target = hash && document.getElementById(hash);
    const page = target ? target.closest('.page') : null, id = page ? page.id : 'progress';
    for (const p of pages) p.hidden = p.id !== id;
    for (const a of links) a.dataset.page === id ? a.setAttribute('aria-current', 'page') : a.removeAttribute('aria-current');
    pick.value = id;
    if (page && target !== page) target.scrollIntoView({ block: 'start' }); else window.scrollTo(0, 0);
  };
  addEventListener('hashchange', show);
  pick.addEventListener('change', () => { location.hash = pick.value; });
  document.addEventListener('click', e => {
    const a = e.target.closest('a[href^="#"]');
    if (a && a.getAttribute('href') === location.hash) { e.preventDefault(); show(); }
    const b = e.target.closest('button[data-copy]');
    if (!b) return;
    const code = b.closest('.prompt').querySelector('code');
    const say = t => { b.textContent = t; setTimeout(() => { b.textContent = 'Copy prompt'; }, 1800); };
    const select = () => { const r = document.createRange(); r.selectNodeContents(code); const s = getSelection(); s.removeAllRanges(); s.addRange(r); say('Selected, press copy'); };
    try { navigator.clipboard.writeText(code.textContent).then(() => say('Copied'), select); } catch { select(); }
  });
  show();
}
