// Exercise the actual embedded Rust module without running WebView or WiFi.
'use strict';
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {Script} = require('node:vm');
const manifest = require('node:path').resolve(__dirname, '../../rust/Cargo.toml');
const source = execFileSync('cargo', ['run', '--quiet', '--offline', '--locked',
  '--target', 'x86_64-pc-windows-msvc', '--manifest-path', manifest, '-p', 'lens-mifi',
  '--example', 'navigation'], {encoding:'utf8'});
const script = new Script(source + '("sms", location.origin)');
class Today extends Date {constructor(){super(2025, 7, 14, 12, 15);}}

function check(wasm) {
  const rows = [], events = {}, frames = [], posted = [];
  const heading = {textContent:'SMS Management'};
  let first = true, blocked = false, changed;
  const row = (time, body) => ({
    marked:false,
    querySelector(query) {
      if (query === 'span.truncate') return {textContent:'Sample', nextElementSibling:{textContent:time}};
      if (query === 'p.line-clamp-2') return {textContent:body};
      assert.fail(query);
    },
    toggleAttribute(name, on) {assert.equal(name, 'data-luma-new-sms'); this.marked = on;}
  });
  const inbox = {querySelectorAll:()=>rows, querySelector:()=>first ? {} : null};
  const buttons = ['System', 'SMS'].map(textContent=>({textContent, toggleAttribute(){}}));
  const window = {
    chrome:{webview:{postMessage:page=>posted.push(page)}},
    scrollTo(){},
    addEventListener(name, callback){events[name] = callback;},
    removeEventListener(name){delete events[name];}
  };
  window.top = window;
  const document = {
    body:{classList:{contains:()=>false}}, head:{appendChild(){}}, createElement:()=>({dataset:{}}),
    querySelector(q) {
      if (q==='#app') return {};
      if (q.includes('h2')) return heading;
      if (q.includes('__custom__')) return blocked ? {} : null;
      return q.includes('.space-y-4') ? inbox : null;
    },
    querySelectorAll(q) {return q.includes('button') ? buttons : [];}
  };
  script.runInNewContext({
    window, document, Date:Today, location:{origin:'https://example.invalid',protocol:'https:'},
    requestAnimationFrame:f=>frames.push(f),
    MutationObserver:class {constructor(f){changed=f;} observe(){} disconnect(){}}
  }, {contextCodeGeneration:{wasm}});
  const emit = () => events['luma-newsms']();
  const now = '2025/08/14 09:13';
  window.__lumaNewSms = [{sender:'Sample', time:'09:13', text:'short ＜test＞'}];
  rows.push(row(now, ' short\t<test> '));
  emit(); assert.equal(rows[0].marked, wasm);
  rows.push(row(now, 'short <test>'));
  emit(); assert.ok(rows.every(r=>!r.marked));
  rows.pop(); first=false; emit(); assert.ok(!rows[0].marked);
  first=true; blocked=true; changed(); frames.shift()(); assert.ok(!rows[0].marked);
  blocked=false;
  changed(); rows[0]=row('2024/08/14 09:13','short <test>'); frames.shift()();
  assert.ok(!rows[0].marked);
  rows[0]=row(now,'A'.repeat(118)+'😀more');
  window.__lumaNewSms[0].text='A'.repeat(118)+'…';
  emit(); assert.equal(rows[0].marked, wasm);
  window.__lumaNewSms=[]; emit(); assert.ok(!rows[0].marked);
  changed(); heading.textContent='System'; frames.shift()();
  changed(); events.pagehide(); heading.textContent='SMS'; frames.shift()();
  assert.equal(events['luma-newsms'],undefined);
  assert.deepEqual(posted,['sms','locked','sms','monitor']);
}
check(true);
check(false);
console.log('PASS in-document Rust highlights, restricted WebAssembly, duplicate rows, queued page changes and disposal.');
