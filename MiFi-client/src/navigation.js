// Navigation and inbox decoration stay inside the router's own document.
// Only page identifiers are posted to the native navigation handler.
((css, policy, startup, expectedOrigin) => {
  'use strict';
  // Only the explicitly targeted WebView document receives this layout.
  // Do not persist it in the router, a cookie, localStorage or a URL flag.
  if (window.top !== window || window.__mifiMove ||
      typeof window.chrome?.webview?.postMessage !== 'function' ||
      location.origin !== expectedOrigin || !/^https?:$/.test(location.protocol)) return;
  const labels = new Map(Object.entries(policy.labels));
  const title = el => el?.textContent?.trim() || '';
  const key = el => labels.get(title(el)) || '';
  const heading = () => document.querySelector('#app main > header h2');
  const section = () => policy.sections[key(heading())];
  // Only inspect top-level card titles. Some builds omit the details icons.
  function decorate(cards) {
    if (!cards.length) return;
    for (const card of document.querySelectorAll('#app main > header + div > .space-y-6 > div')) {
      card.toggleAttribute('data-mifi-system-details', cards.includes(title(card.querySelector(':scope > div > h3'))));
    }
  }
  const blocked = () => document.querySelector('#app > div > .fixed[class*="z-[100]"], #app > div > .fixed[class*="z-[110]"], #app main .max-w-2xl option[value="__custom__"]');
  // The Rust module runs synchronously inside this document. Its two imports
  // read UTF-16 units and mark row indices. No DOM text crosses WebView IPC.
  let engine, disposed = false;
  function highlightInbox() {
    const inbox = document.querySelector('#app main > header + div > .space-y-6 > .space-y-4');
    if (disposed || !inbox || !section().inbox) return;
    const rows = Array.from(inbox.querySelectorAll(':scope > .space-y-3 > .group.cursor-pointer'));
    const recent = window.__lumaNewSms;
    const matches = new Set();
    if (engine !== false && Array.isArray(recent) && recent.length) {
      try {
        engine ??= new WebAssembly.Module(Uint8Array.from(policy.inbox));
        const cache = [], keys = [];
        const reader = new WebAssembly.Instance(engine, {env: {
          unit(mark, index, column, offset) {
            let fields;
            if (mark) {
              const item = recent[index];
              fields = keys[index] ??= [item?.sender, item?.time, item?.text];
            } else {
              if (!cache[index]) {
                const row = rows[index];
                const sender = row.querySelector('span.truncate');
                cache[index] = [sender?.textContent, sender?.nextElementSibling?.textContent,
                  row.querySelector('p.line-clamp-2')?.textContent];
              }
              fields = cache[index];
            }
            const text = fields[column];
            return typeof text === 'string' && offset < text.length ? text.charCodeAt(offset) : -1;
          },
          select(index) { matches.add(rows[index]); }
        }});
        const now = new Date();
        reader.exports.highlight(rows.length, recent.length, now.getFullYear(), now.getMonth() + 1,
          now.getDate(), !!blocked(), !!inbox.querySelector(':scope > .justify-center > button:first-child:disabled'));
      } catch {
        // Respect document policy. A blocked module cannot select any row.
        engine ??= false;
        matches.clear();
      }
    }
    for (const row of rows) row.toggleAttribute('data-luma-new-sms', matches.has(row));
  }
  let pending = startup, last = '', attached = false, queued = false;
  const update = () => {
    queued = false;
    if (disposed || !heading()) return;
    const items = Array.from(document.querySelectorAll('#app aside nav > button'), el => [el, key(el)]);
    const buttons = new Map();
    for (const [el, page] of items) {
      if (page && !buttons.has(page)) buttons.set(page, el);
    }
    if (!buttons.has(policy.anchor)) return;
    for (const [el, page] of items) {
      el.toggleAttribute('data-mifi-section', !!page);
      if (el.hidden !== !page) el.hidden = !page;
    }
    const current = section();
    decorate(current.cards);
    highlightInbox();
    if (!attached) {
      attached = true;
      const style = document.createElement('style');
      style.dataset.lumadeskWifi = 'compact';
      style.textContent = css;
      document.head.appendChild(style);
    }
    // Index the Rust transition with the available button and three DOM flags.
    const target = buttons.has(pending) ? pending : '';
    const modal = document.querySelector('body > .fixed.inset-0.z-50');
    const drawer = document.body.classList.contains('body-lock');
    const step = current.steps[target][+!!blocked()][+!!modal][+drawer];
    if (step.consume) pending = '';
    if (step.click) buttons.get(step.click).click();
    if (step.scroll) window.scrollTo(0, 0);
    if (step.report && step.report !== last) {
      last = step.report;
      window.chrome.webview.postMessage(last);
    }
  };
  const queue = () => {
    if (!queued) { queued = true; requestAnimationFrame(update); }
  };
  const app = document.querySelector('#app');
  if (!app) return;
  window.__mifiMove = page => {
    if (!policy.pages.includes(page)) return false;
    pending = page;
    queue();
    return true;
  };
  const observer = new MutationObserver(queue);
  observer.observe(app, {childList:true, subtree:true, characterData:true});
  observer.observe(document.body, {childList:true});
  window.addEventListener('luma-newsms', highlightInbox, true);
  window.addEventListener('pagehide', () => {
    disposed = true;
    observer.disconnect();
    window.removeEventListener('luma-newsms', highlightInbox, true);
  }, {once:true});
  update();
})
