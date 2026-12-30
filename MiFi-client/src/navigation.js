// Navigation and inbox decoration stay inside the router's own document.
// Only page identifiers are posted to the native navigation handler.
((css, startup, expectedOrigin) => {
  'use strict';
  // Only the explicitly targeted WebView document receives this layout.
  // Do not persist it in the router, a cookie, localStorage or a URL flag.
  if (window.top !== window || window.__mifiMove ||
      typeof window.chrome?.webview?.postMessage !== 'function' ||
      location.origin !== expectedOrigin || !/^https?:$/.test(location.protocol)) return;
  const names = {
    monitor: ['系统监控','System','System Monitor'],
    advanced: ['高级网络','Advanced','Advanced Network','Advanced Networking'],
    sms: ['短信管理','SMS','SMS Management'],
    traffic: ['流量统计','Traffic','Traffic Statistics']
  };
  const title = el => el?.textContent?.trim() || '';
  const key = el => Object.keys(names).find(k => names[k].includes(title(el)));
  const items = () => Array.from(document.querySelectorAll('#app aside nav > button'));
  const filterMenu = () => {
    for (const el of items()) {
      const page = key(el);
      el.toggleAttribute('data-mifi-section', !!page);
      if (el.hidden !== !page) el.hidden = !page;
    }
  };
  const heading = () => document.querySelector('#app main > header h2');
  // Some builds omit the system details icons. Only inspect top-level monitor card titles.
  const filterSystemDetails = () => {
    if (key(heading()) !== 'monitor') return;
    for (const card of document.querySelectorAll('#app main > header + div > .space-y-6 > div')) {
      const label = title(card.querySelector(':scope > div > h3'));
      card.toggleAttribute('data-mifi-system-details', label === '系统详情' || label === 'System Details');
    }
  };
  const blocked = () => document.querySelector('#app > div > .fixed[class*="z-[100]"], #app > div > .fixed[class*="z-[110]"], #app main .max-w-2xl option[value="__custom__"]');
  // Match the bounded strings produced by snapshot.js, including its ellipsis.
  function preview(node, limit) {
    const value = title(node).replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\s]+/gu, ' ')
      .replace(/</g, '＜').replace(/>/g, '＞').trim();
    return value.length <= limit ? value : value.slice(0, limit - 1).replace(/[\ud800-\udbff]$/, '') + '…';
  }
  // SmsManager displays local YYYY/MM/DD HH:mm in both languages. Reject dates that
  // would be ambiguous after dropping the year from the desktop preview.
  function inboxTime(node, today) {
    const match = /^(\d{4})\/(\d{2})\/(\d{2})\s+(\d{2}:\d{2})$/.exec(title(node));
    if (!match) return '';
    const [, year, month, day, clock] = match;
    const date = new Date(+year, +month - 1, +day);
    const earliest = new Date(today.getFullYear() - 1, today.getMonth(), today.getDate());
    if (date <= earliest || date > today || date.getMonth() + 1 !== +month || date.getDate() !== +day) return '';
    return date.toDateString() === today.toDateString() ? clock : month + '/' + day + ' ' + clock;
  }
  function highlightInbox() {
    const inbox = document.querySelector('#app main > header + div > .space-y-6 > .space-y-4');
    if (!inbox || key(heading()) !== 'sms') return;
    const rows = Array.from(inbox.querySelectorAll(':scope > .space-y-3 > .group.cursor-pointer'));
    const recent = window.__lumaNewSms;
    const matches = new Set();
    // A new arrival belongs to page one. Never infer it just from row order or read status.
    if (Array.isArray(recent) && recent.length && !blocked() &&
        inbox.querySelector(':scope > .justify-center > button:first-child:disabled')) {
      const today = new Date();
      const entries = rows.map(row => {
        const sender = row.querySelector('span.truncate');
        return { row, sender: preview(sender, 48), time: inboxTime(sender?.nextElementSibling, today),
          text: preview(row.querySelector('p.line-clamp-2'), 120) };
      });
      for (const item of recent) {
        if (!item?.sender || !item.time || !item.text) continue;
        const found = entries.filter(entry => entry.sender === item.sender &&
          entry.time === item.time && entry.text === item.text);
        if (found.length === 1) matches.add(found[0].row);
      }
    }
    for (const row of rows) row.toggleAttribute('data-luma-new-sms', matches.has(row));
  }
  let pending = startup, last = '', attached = false, queued = false;
  function post(v) {
    if (last === v) return;
    last = v;
    window.chrome.webview.postMessage(v);
  }
  function move(page) {
    if (blocked() || document.querySelector('body > .fixed.inset-0.z-50')) return false;
    const button = items().find(el => key(el) === page);
    if (!button) return false;
    if (key(heading()) !== page || document.body.classList.contains('body-lock')) button.click();
    window.scrollTo(0, 0);
    return true;
  }
  const update = () => {
    queued = false;
    if (!heading() || !items().some(el => key(el) === 'monitor')) return;
    filterMenu();
    filterSystemDetails();
    highlightInbox();
    if (!attached) {
      attached = true;
      const style = document.createElement('style');
      style.dataset.lumadeskWifi = 'compact';
      style.textContent = css;
      document.head.appendChild(style);
    }
    if (blocked()) { post('locked'); return; }
    if (pending && !document.querySelector('body > .fixed.inset-0.z-50')) {
      const page = pending;
      pending = '';
      const switching = page !== key(heading());
      if (move(page) && switching) return;
    }
    const current = key(heading());
    if (!current) {
      move('monitor');
      return;
    }
    post(current);
  };
  const queue = () => {
    if (!queued) { queued = true; requestAnimationFrame(update); }
  };
  const app = document.querySelector('#app');
  if (!app) return;
  window.__mifiMove = page => {
    if (!Object.prototype.hasOwnProperty.call(names, page)) return false;
    pending = page;
    queue();
    return true;
  };
  const observer = new MutationObserver(queue);
  observer.observe(app, {childList:true, subtree:true, characterData:true});
  observer.observe(document.body, {childList:true});
  window.addEventListener('luma-newsms', highlightInbox, true);
  window.addEventListener('pagehide', () => {
    observer.disconnect();
    window.removeEventListener('luma-newsms', highlightInbox, true);
  }, {once:true});
  update();
})
