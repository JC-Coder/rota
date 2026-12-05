(() => {
  const H = 36e5, D = 24 * H, NOW = Date.now();
  const $ = s => document.querySelector(s);
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;

  const accounts = [
    { id: 'work', name: 'Work', color: 'teal', email: 'sam@northwind.dev', plan: 'Team', session: { p: 64, r: NOW + 2.2 * H }, week: { p: 37, r: NOW + 4.1 * D } },
    { id: 'personal', name: 'Personal', color: 'violet', email: 'sam.lee@gmail.com', plan: 'Pro', session: { p: 0, r: NOW + 3.4 * H }, week: { p: 12, r: NOW + 6.9 * D } },
    { id: 'side', name: 'Side projects', color: 'amber', email: 'sam.builds@gmail.com', plan: 'Max 20x', session: { p: 93, r: NOW + 0.6 * H }, week: { p: 71, r: NOW + 1.5 * D } }
  ];

  let live = 'work';
  const cur = () => accounts.find(a => a.id === live);
  const others = () => accounts.filter(a => a.id !== live);
  const peak = a => Math.max(a.session.p, a.week.p);

  function resetText(t) {
    const mins = Math.round((t - Date.now()) / 6e4);
    if (mins < 60) return `resets in ${mins}m`;
    const h = Math.floor(mins / 60);
    if (h < 24) return `resets in ${h}h ${mins % 60}m`;
    const d = new Date(t);
    return `resets ${d.toLocaleDateString(undefined, { weekday: 'short' })} ${d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })}`;
  }

  function cells(p, n = 20, cls = '', label = '') {
    const on = Math.round(p / (100 / n));
    let h = '';
    for (let i = 0; i < n; i++) h += `<i class="${i < on ? 'on' : ''}"></i>`;
    return `<span class="cells ${cls}"${label ? ` role="meter" aria-label="${label}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${p}"` : ' aria-hidden="true"'}>${h}</span>`;
  }

  const meter = (label, l) => `<div><div class="mtop"><span class="l">${label}</span><span class="p${l.p >= 90 ? ' hot' : ''}">${l.p}%</span></div>${cells(l.p, 20, '', label)}<span class="reset">${resetText(l.r)}</span></div>`;
  const av = (a, s) => `<span class="av" data-c="${a.color}" style="width:${s}px;height:${s}px;font-size:${Math.round(s * .42)}px" aria-hidden="true">${a.name[0]}</span>`;

  function tip() {
    const a = cur(), b = others().slice().sort((x, y) => peak(x) - peak(y))[0];
    if (peak(a) >= 85 && peak(b) < 60) return `${a.name} is at ${peak(a)}%. ${b.name} has more room.`;
    if (peak(b) < peak(a)) return `${b.name} has the most headroom (${peak(b)}% used).`;
    return '';
  }

  function renderPanel() {
    const a = cur(), t = tip();
    $('#panel').innerHTML = `
      <div class="rp-live" data-c="${a.color}">
        <div class="rp-head">
          ${av(a, 32)}
          <div style="min-width:0;flex:1">
            <div style="display:flex;align-items:center;gap:8px"><strong style="font-size:14px">${a.name}</strong><span class="inuse">Active</span></div>
            <div style="font-size:12px;color:var(--muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${a.email} · ${a.plan}</div>
          </div>
        </div>
        <div class="meters">${meter('5-hour session', a.session)}${meter('Weekly', a.week)}</div>
      </div>
      ${t ? `<p class="rp-tip">${t}</p>` : ''}
      <ul class="rp-bench">${others().map((o, i) => `
        <li data-c="${o.color}">${av(o, 22)}<span class="nm">${o.name}</span>
          <span class="minis">${cells(o.session.p, 10, 'sm')}${cells(o.week.p, 10, 'sm')}</span>
          <button class="sw" data-switch="${o.id}" aria-label="Switch to ${o.name} (${i + 1})">Switch</button>
        </li>`).join('')}
      </ul>`;
  }

  function renderSlot() {
    const a = cur(), el = $('#slot');
    el.dataset.c = a.color;
    el.innerHTML = `${av(a, 32)}<span class="who"><b>${a.name}</b><span>${a.email}</span></span><span class="inuse">Active login</span>`;
  }

  function renderUsage() {
    $('#usage').innerHTML = accounts.map(a => `
      <div class="usage-row" data-c="${a.color}">
        <div style="display:flex;align-items:center;gap:9px">${av(a, 24)}<b style="font-size:14px">${a.name}</b>${a.id === live ? '<span class="inuse">Active</span>' : ''}</div>
        <div class="usage-grid">${meter('5-hour session', a.session)}${meter('Weekly', a.week)}</div>
      </div>`).join('');
  }

  function renderKeys() {
    $('#keypad').innerHTML = others().map((o, i) => `
      <button type="button" class="key-btn" data-c="${o.color}" data-switch="${o.id}">
        <kbd>${i + 1}</kbd><i class="key-dot"></i><span>Switch to ${o.name}</span>
      </button>`).join('');
  }

  function typeEmail(text) {
    const el = $('#t-email');
    $('#twin').dataset.c = cur().color;
    clearInterval(typeEmail.t);
    if (reduce) { el.textContent = text; return; }
    let n = 0;
    el.textContent = '';
    typeEmail.t = setInterval(() => {
      el.textContent = text.slice(0, ++n);
      if (n >= text.length) clearInterval(typeEmail.t);
    }, 20);
  }

  function switchTo(id) {
    if (id === live) return;
    live = id;
    renderPanel();
    renderSlot();
    renderUsage();
    renderKeys();
    typeEmail(cur().email);
    $('#announce').textContent = `Switched to ${cur().name}.`;
  }

  document.addEventListener('click', e => {
    const b = e.target.closest('[data-switch]');
    if (b) switchTo(b.dataset.switch);
  });

  // Allow pressing 1 or 2 anywhere on the page when not typing in an input.
  document.addEventListener('keydown', e => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (/INPUT|TEXTAREA|SELECT/.test(document.activeElement?.tagName || '')) return;
    const n = Number(e.key);
    if (n >= 1 && n <= 9 && others()[n - 1]) {
      e.preventDefault();
      switchTo(others()[n - 1].id);
    }
  });

  $('#twin').dataset.c = cur().color;
  renderPanel();
  renderSlot();
  renderUsage();
  renderKeys();
})();
