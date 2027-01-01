// Read the Rust allowlist, then compare the WebView sender in both directions.
// The independent native contract also exercises the real parser and route IDs.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createBridge} from '../bridge.js';
import {dockPage,dockIconSpacings,validDockState} from '../dock.js';
import {dockModel} from '../home-model.js';
import {initialState} from '../state.js';
import {validRadialShortcut} from '../radial.js';
import {validExpandedLayout} from '../expanded-widgets.js';

const readSource = path => readFileSync(new URL(path, import.meta.url), 'utf8');
const rust = readSource('../../../../rust/lens-core/src/pages/commands.rs');
const table = rust.match(/^commands!\s*\{([\s\S]*?)^\}/m)?.[1];
assert.ok(table, 'missing Rust page command table');
const exact = new Set([...table.matchAll(/^\s*"([^"]+)"\s*=>\s*\d+,/gm)].map(m => 'v1|' + m[1]));
const numeric = [...table.matchAll(/^\s*"([^"]+)"\s*=>\s*(\d+)\.\.=(\d+),\s*\d+\.\.=\d+;/gm)]
  .map(([,key,min,max]) => ({prefix: 'v1|' + key + '|', min: Number(min), max: Number(max)}));

// The desktop still decodes retired collectNew keys but organizer_session.cpp refuses
// them. File drops require additional objects and must never go through send().
const outsideSend = new Set(['v1|organizer|collectNew|true', 'v1|organizer|collectNew|false',
  'v1|wallpaper|dropFiles', 'v1|music|dropFiles']);
// These numeric values have dedicated enum IDs outside the original 0..5 intervals.
const compactNone = ['v1|dynamicIsland|compactFace|6', 'v1|dynamicIsland|compactTimeFont|6'];

// rust/lens-core/tests/page_controls.rs checks these bits against the production
// predicates. The Dock mask is checked by home_view --check during the build.
const controls = readSource('./page-controls.txt').replace(/\s/g, '');
const dock = readSource('./dock-shortcuts.txt').replace(/\s/g, '');
assert.match(controls, /^[01]+$/);
assert.equal(controls.length, 4096 + 11033);
assert.match(dock, /^[01]{4096}$/);
const radial = controls.slice(0, 4096), layouts = controls.slice(4096);
const hostAccepts = message => exact.has(message) || numeric.some(({prefix, min, max}) => {
  if (!message.startsWith(prefix)) return false;
  const digits = message.slice(prefix.length);
  if (!/^(0|[1-9]\d{0,6})$/.test(digits)) return false;
  const value = Number(digits);
  if (value < min || value > max) return false;
  if (prefix === 'v1|dock|summonShortcut|') return dock[value] === '1';
  if (prefix === 'v1|radial|shortcut|') return radial[value] === '1';
  if (prefix === 'v1|dynamicIsland|expandedLayout|') return layouts[value] === '1';
  return true;
});

const sent = [];
const bridge = createBridge({postMessage: value => sent.push(value)});
const pageSends = parts => {
  sent.length = 0;
  return bridge.send(...parts) ? sent[0] : null;
};

test('Rust and the independent native command contract agree on all keys and bounds', () => {
  const contract = readSource('../../tests/unit/support/page_command_contract.h');
  const fixed = new Set([...contract.matchAll(/\{L"(v1\|[^"]+)",\s*(?:C::|static_cast<C>)/g)].map(m => m[1]));
  const bounds = [...contract.matchAll(/\{L"(v1\|[^"]+\|)",\s*(\d+),\s*(\d+),/g)]
    .map(([,prefix,min,max]) => ({prefix, min: Number(min), max: Number(max)}));
  assert.equal(exact.size, 301);
  assert.equal(numeric.length, 63);
  assert.deepEqual(exact, fixed);
  assert.deepEqual(new Set(numeric), new Set(bounds));
  for (const message of [...outsideSend, ...compactNone]) assert.ok(exact.has(message), message);
});

test('the page emits every active fixed send command and refuses retired and file commands', () => {
  for (const message of exact) {
    const parts = message.split('|').slice(1).map(part => part === 'true' ? true : part === 'false' ? false : part);
    if (compactNone.includes(message)) parts[2] = 6;
    assert.equal(pageSends(parts), outsideSend.has(message) ? null : message, message);
    assert.equal(sent.length, outsideSend.has(message) ? 0 : 1, message);
  }
});

test('numeric ranges agree at and beyond both ends', () => {
  for (const {prefix, min, max} of numeric) {
    const words = prefix.split('|').slice(1, -1);
    for (const value of [min - 1, min, max, max + 1, max + 2]) {
      const message = prefix + value;
      const input = words.at(-1) === 'style' ? String(value) : value; // select values are strings
      assert.equal(pageSends([...words,input]), hostAccepts(message) ? message : null, message);
    }
  }
});

// The catalog and rename payload use dedicated parsing branches outside the
// fixed and numeric tables. These inputs are also decoded by page_bridge_test.cpp.
test('catalog selection and Unicode rename preserve the native wire forms', () => {
  assert.equal(pageSends(['weather','city','geo-1279433']), 'v1|weather|city|geo-1279433');
  assert.equal(pageSends(['weather','city','geo-01279433']), null);
  const id = '01234567-89ab-cdef-0123-456789abcdef';
  assert.equal(pageSends(['organizer','rename',id,'分|类🎵']), 'v1|organizer|rename|' + id + '|e588867ce7b1bbf09f8eb5');
  assert.equal(pageSends(['organizer','rename',id,' ']), null);
});

test('radial shortcuts agree for every code', () => {
  for (let code = -1; code <= 4096; ++code) {
    assert.equal(validRadialShortcut(code), radial[code] === '1', String(code));
    assert.equal(pageSends(['radial', 'shortcut', code]) !== null, hostAccepts('v1|radial|shortcut|' + code), String(code));
  }
});

test('expanded layouts agree for every code including noncanonical gaps', () => {
  for (let code = -1; code <= 11033; ++code) {
    assert.equal(validExpandedLayout(code), layouts[code] === '1', String(code));
    assert.equal(pageSends(['dynamicIsland','expandedLayout',code]) !== null,
      hostAccepts('v1|dynamicIsland|expandedLayout|' + code), String(code));
  }
});

test('Dock summon shortcuts agree for every code', () => {
  for (let code = -1; code <= 4096; ++code) {
    assert.equal(pageSends(['dock', 'summonShortcut', code]) !== null, hostAccepts(`v1|dock|summonShortcut|${code}`), String(code));
  }
});

test('everything the page sends is accepted by the host', () => {
  const words = new Set(), numbers = new Set([0, 1, -1]);
  for (const message of exact) for (const part of message.split('|').slice(1)) words.add(part);
  for (const {prefix, min, max} of numeric) {
    for (const part of prefix.split('|').slice(1, -1)) words.add(part);
    for (const value of [min - 1, min, min + 1, max - 1, max, max + 1]) numbers.add(value);
  }
  // Names the page knows that the host table may not mention.
  const page = readFileSync(new URL('../bridge.js', import.meta.url), 'utf8');
  const send = page.slice(page.indexOf('send(...parts)'), page.indexOf('subscribe(callback)'));
  for (const m of send.matchAll(/['"]([A-Za-z][\w-]*)['"]/g)) words.add(m[1]);
  for (const m of page.matchAll(/^const (?:styles|themes|materials|cities) = \[([^\]]*)\]/gm))
    for (const w of m[1].matchAll(/"([^"]+)"/g)) words.add(w[1]);
  words.add('solid');
  const kinds = [...words], values = [...words, true, false, ...numbers];
  let accepted = 0;
  for (const kind of kinds) {
    const single = pageSends([kind]);
    if (single !== null) { ++accepted; assert.ok(hostAccepts(single), single); }
    for (const action of kinds) {
      const pair = pageSends([kind, action]);
      if (pair !== null) { ++accepted; assert.ok(hostAccepts(pair), pair); }
      for (const value of values) {
        const triple = pageSends([kind, action, value]);
        if (triple !== null) { ++accepted; assert.ok(hostAccepts(triple), triple); }
      }
    }
  }
  assert.ok(accepted > exact.size, `accepted ${accepted}`);
});

// The settings pages carry a third copy of each range: the slider or number
// field bounds, the state validator and the dock spacing list. Each must
// match the host's range for the command it sends.
test('settings page controls use the host ranges', () => {
  const read = name => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');
  const host = Object.fromEntries(numeric.map(({prefix, min, max}) => [prefix, [min, max]]));
  const found = [];
  const expect = (where, prefix, min, max) => found.push({where, prefix, actual: [Number(min), Number(max)]});
  const organizer = read('organizer.js'), minimize = read('minimize.js'),
    icons = read('desktop-icons.js'), controls = read('component-settings-commands.js');

  // The slider bounds and sync path now use a single Rust-generated model.
  // Check live render output, actual state acceptance and the numeric command.
  const state=initialState();
  const rendered=dockPage(state,'dock')+dockPage(state,'settings');
  const sliders=[...rendered.matchAll(/<input id="(dock-[^"]+)" type="range"[^>]*data-numeric-key="([^"]+)"[^>]*min="(\d+)" max="(\d+)"/g)];
  assert.equal(sliders.length,9);
  const snapshot={version:1,type:'dock-state',...state.dock,materialStatus:'inactive',loadStatus:'loaded',error:'',result:'snapshot',saved:false};
  assert.equal(validDockState(snapshot),true);
  for(const [,id,key,min,max] of sliders){
    assert.equal(dockModel.sliders[key].id,id);
    expect(`dock.js slider ${id}`, `v1|dock|${key}|`, min, max);
    const [lo,hi]=dockModel.protocol.rules[key];
    expect(`dock.js sync ${id}`, `v1|dock|${key}|`, lo, hi);
    for(const value of [lo-1,lo,hi,hi+1]){
      const valid=value>=lo&&value<=hi;
      assert.equal(validDockState({...snapshot,[key]:value}),valid,key);
      assert.equal(pageSends(['dock',key,value])!==null,valid,key);
    }
  }
  for(const [key,range] of Object.entries(dockModel.protocol.rules)){
    const prefix=`v1|dock|${key}|`;
    if(host[prefix]&&Array.isArray(range)&&typeof range[0]==='number')expect(`Dock state ${key}`,prefix,...range);
  }
  expect('dock.js spacing list', 'v1|dock|iconSpacing|', dockIconSpacings[0], dockIconSpacings.at(-1));
  for (const [id,key,label] of [['organizer-icon-scale','iconScale','icon scale'],
    ['organizer-icon-spacing','iconSpacing','icon spacing']]) {
    const range=organizer.match(new RegExp(`ettingsRange\\((?:root,)?'${id}',[^]*?\\?\\?\\d+,(\\d+),(\\d+),`));
    assert.ok(range,`organizer.js declares ${label} range`);
    expect(`organizer.js ${label}`, `v1|organizer|${key}|`, range[1], range[2]);
  }
  for (const m of minimize.matchAll(/'(durationMs|unhideDurationMs)',(\d+),(\d+)\)/g))
    expect(`minimize.js ${m[1]}`, `v1|minimize|${m[1]}|`, m[2], m[3]);
  const duration = controls.match(/const min=key==='durationMs'\?(\d+):(\d+),max=key==='durationMs'\?(\d+):(\d+);/);
  assert.ok(duration,'component number controller declares both duration limits');
  expect('component durationMs', 'v1|minimize|durationMs|', duration[1], duration[3]);
  expect('component unhideDurationMs', 'v1|minimize|unhideDurationMs|', duration[2], duration[4]);
  const delay = icons.match(/id="icons-delay" type="number" min="(\d+)" max="(\d+)"/);
  expect('desktop-icons.js delay', 'v1|icons|delay|', delay[1], delay[2]);
  assert.ok(found.length >= 19, `controls found: ${found.length}`);
  for (const {where, prefix, actual} of found) assert.deepEqual(actual, host[prefix], `${where} (${prefix})`);
});
