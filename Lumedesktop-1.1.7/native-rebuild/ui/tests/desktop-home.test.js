import test from 'node:test';
import assert from 'node:assert/strict';
import {card,catalog,search} from '../pages.js';
import {initialState} from '../state.js';
import {modules} from '../catalog.js';
import {setLanguage} from '../localization.js';

test('minimal module descriptors use the registered commands and busy states',()=>{
  for(const {id,title,toggle,action,pending} of modules){
    if(!toggle || id==='bongoCat') continue;
    const minimal = {id,title,toggle};
    const state=initialState();
    for(const status of ['saving','loading','unavailable','idle']){
      const html=card(minimal,{...state,[id+'Status']:status});
      const button=html.match(/<button [^>]*role="switch"[^>]*>/)?.[0];
      assert.ok(button?.includes('data-action="'+action+'"'),id);
      assert.equal(button.includes(' disabled'),pending.includes(status),id+' '+status);
    }
  }
});

test('the desktop grid exposes every visible module once, including Clipboard and the pet',()=>{
  const state=initialState();
  const home=catalog(state,false,'on');
  const ids=[...home.matchAll(/data-module="(\w+)"/g)].map(match=>match[1]);
  assert.deepEqual(ids.slice(0,2),['dock','dynamicIsland']);
  assert.deepEqual(ids.slice(-4),['mifi','link','clipboard','bongoCat']);
  assert.deepEqual(ids.slice().sort(),modules.filter(item=>!item.hidden).map(item=>item.id).sort());
  assert.equal(home.match(/role="switch"/g).length,ids.length-1);
  assert.match(home,/data-home-filter="on" aria-pressed="true"/);
  assert.match(home,/data-action="paste-toggle"/);
  assert.match(home,/data-action="bongoCat-toggle"/);
  assert.doesNotMatch(home,/data-action="widgets-toggle"|data-open="bongoCat"/);
  assert.doesNotMatch(catalog(state,true),/home-preview|data-home-filter/);
  assert.match(search({...state,query:'Ctrl+V'}),/data-open="clipboard"/);
});

test('preview captions, time styles and hidden time follow preferences in both languages',()=>{
  const state=initialState();
  Object.assign(state.dock,{material:'acrylic',edge:'left'});
  Object.assign(state.dynamicIsland,{compactFace:2,compactTimeFont:4});
  const html=catalog(state,false);
  assert.match(html,/亚克力材质[^<]*左侧居中/);
  assert.match(html,/data-style="2\/4"/);
  state.dynamicIsland.compactTimeEnabled=false;
  try {
    setLanguage('en');
    const en=catalog(state,false,'off');
    assert.match(en,/Acrylic[^<]*Left center/);
    assert.match(en,/Plain bar and single-line lyrics/);
    assert.match(en,/class="island-time-pill" data-enabled="false"/);
    assert.match(en,/data-home-filter="off" aria-pressed="true">Disabled/);
  } finally {setLanguage('zh-CN');}
});
