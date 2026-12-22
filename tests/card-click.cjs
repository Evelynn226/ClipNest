// Run with node --test tests/card-click.cjs. No WebView or system clipboard access.
const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const script = new vm.Script(fs.readFileSync(require.resolve('../ui/app.js'), 'utf8'));

function fixture() {
  const nodes = {}, messages = [], timers = new Map(), events = {};
  function element() {
    return {
      children: [], style: {setProperty(k,v){this[k]=v}}, dataset: {}, value: '', classList: {toggle(k,value) { this[k]=value }},
      append(child) { this.children.push(child) },
      replaceChildren(...children) { this.children = children },
      querySelector: element, setAttribute() {}, close() {}, focus() {}, select() {},
      click() { this.onclick({detail: 0}) },
    };
  }
  const document = {
    documentElement: element(), getElementById: id => nodes[id] ??= element(),
    createElement: element, createElementNS: element, querySelectorAll: () => [],
    querySelector: q => q === 'dialog[open]' ? null : element(),
    addEventListener(name, fn) { events[name] = fn },
  };
  const window = {
    addEventListener: document.addEventListener,
    ipc: {postMessage: value => messages.push(JSON.parse(value))},
  };
  for(const [name,options] of Object.entries({material:['hyperglass','acrylic'],theme:['system','light','dark']})){
    const group=document.getElementById(name);
    for(const value of options){const b=element();b.dataset.value=value;group.append(b)}
  }
  script.runInNewContext({
    document, window, matchMedia: () => ({}), setInterval() {},
    setTimeout(fn, delay) { timers.set(fn, delay); return fn },
    clearTimeout(fn) { timers.delete(fn) },
  });
  const send = window.receive;
  send({type: 'init', doubleClickMs: 620, prefs: {theme:'dark',hotkey:'Ctrl+Alt+V',mode:'count',limit:200,material:'hyperglass',frost:58,refraction:58,saturation:44,acrylic_hue:160,acrylic_transparency:54,acrylic_saturation:14}});
  send({type:'list', token:0, counts:{all:2}, items:[
    {id:1, label:'Hello', h:5}, {id:2, name:'lake.png', w:64, h:64},
  ]});
  messages.length = 0;
  return {
    messages, send, nodes, events, document,
    click(index, detail) {
      const card = nodes.items.children[index];
      events.pointerdown({button:0, target:{closest: selector => selector === '.card' ?
        {dataset: {id:String(card.dataset.id)}} : null}});
      card.onclick({detail});
    },
    copied(request=1) { send({type:'copied', request, seq:72}) },
    expire() {
      for (const [fn, delay] of [...timers]) if (delay === 620) {timers.delete(fn);fn()}
    },
  };
}

test('single click copies immediately and waits for the configured interval to hide', () => {
  const f = fixture();
  f.click(0,1); f.copied();
  assert.deepEqual(f.messages, [{cmd:'copy',id:1,request:1}]);
  f.expire();
  assert.equal(f.messages[1].cmd, 'hide');
});
for (const slow of [false,true]) {
  test('double click copies once and pastes once, slow copy = ' + slow, () => {
    const f = fixture(), index = slow ? 1 : 0;
    f.click(index,1);
    if (!slow) f.copied();
    f.click(index,2);
    if (slow) { assert.equal(f.messages.length,1); f.copied() }
    f.expire(); f.copied();
    assert.deepEqual(f.messages, [
      {cmd:'copy',id:index+1,request:1}, {cmd:'paste',request:1,seq:72},
    ]);
  });
}
test('different items and out-of-order replies never combine into a paste', () => {
  const f = fixture();
  f.click(0,1); f.click(1,2); f.copied(2); f.copied(1); f.expire();
  assert.deepEqual(f.messages.map(m=>m.cmd), ['copy','copy','hide']);
});
test('losing focus or hiding cancels pending image paste', () => {
  for (const cancel of [f=>f.events.blur(), f=>f.send({type:'hidden'})]) {
    const f = fixture();
    f.click(1,1); f.click(1,2); cancel(f); f.copied(); f.expire();
    assert.equal(f.messages.length,1);
  }
});
test('Enter and action buttons bypass card double click', () => {
  const f = fixture();
  f.document.onkeydown({key:'Enter',target:{closest:()=>null},preventDefault(){}});
  const actions = f.nodes.items.children[0].children.at(-1).children.at(-1);
  for (const button of actions.children.slice(1)) {
    let stopped = false;
    button.onclick({detail:2,stopPropagation(){stopped=true}});
    assert.ok(stopped);
  }
  assert.deepEqual(f.messages.map(m=>m.cmd), ['copy','star','preview','copy']);
  assert.ok(f.messages.every(m=>m.request===undefined));
});
test('pinned single click keeps panel open', () => {
  const f = fixture();
  f.send({type:'top',value:true}); f.click(0,1); f.expire(); f.copied();
  assert.deepEqual(f.messages.map(m=>m.cmd), ['copy']);
});

test('native show starts before WebView and hiding shields the previous frame', () => {
  const f=fixture();
  for(let i=0;i<3;i++){
    f.send({type:'show',status:'starting'});
    assert.equal(f.document.documentElement.classList.live,false);
    f.send({type:'glassStatus',status:'running'});
    assert.equal(f.document.documentElement.classList.live,true);
    f.send({type:'hidden'});
    assert.equal(f.document.documentElement.classList.live,false);
  }
  assert.ok(f.messages.every(x=>x.cmd==='list'));
});
test('acrylic previews adjust tint without restarting the native backdrop; cancel restores glass',()=>{
  const f=fixture(), n=f.nodes, root=f.document.documentElement;
  f.send({type:'show',settings:true,status:'running'});
  n.material.children[1].click();
  assert.equal(f.messages.at(-1).style.material,'acrylic');
  f.send({type:'glassStatus',status:'acrylic'});
  assert.ok(!root.classList.live && root.classList.acrylic);
  assert.ok(n.hyperSliders.hidden && !n.acrylicSliders.hidden);
  const count=f.messages.length;
  for(const [id,v] of [['acrylic_transparency',80],['acrylic_hue',210],['acrylic_saturation',64]]){
    n[id].value=String(v);n[id].oninput();
  }
  assert.equal(f.messages.length,count);
  assert.equal(n.acrylic_hueValue.value,'210°');
  assert.equal(root.style['--sat'],'64%');
  assert.ok(Math.abs(Number(root.style['--tint-alpha'])-.2)<.001);
  n.cancel.click();
  assert.equal(f.messages.at(-2).style.material,'hyperglass');
  f.send({type:'glassStatus',status:'running'});
  assert.ok(!root.classList.acrylic && root.classList.live);
});
test('each material keeps its sliders through switches, reset and save',()=>{
  const f=fixture(), n=f.nodes;
  f.send({type:'show',settings:true,status:'running'});
  n.frost.value=33;n.frost.oninput();
  n.material.children[1].click();
  n.acrylic_saturation.value=90;n.acrylic_saturation.oninput();
  n.material.children[0].click();
  assert.equal(n.frost.value,33);
  n.material.children[1].click();
  assert.equal(n.acrylic_saturation.value,90);
  n.resetGlass.click();
  assert.equal(n.acrylic_saturation.value,14);
  n.acrylic_hue.value=42;n.acrylic_hue.oninput();
  n.limit.reportValidity=n.text_mb.reportValidity=()=>true;
  n.save.click();
  const m=f.messages.at(-1);
  assert.equal(m.cmd,'save');
  assert.deepEqual([m.prefs.material,m.prefs.frost,m.prefs.acrylic_hue],['acrylic',33,42]);
  f.send({type:'saved',prefs:m.prefs});
  f.send({type:'hidden'});f.send({type:'show',status:'acrylic'});
  assert.ok(f.document.documentElement.classList.acrylic);
  assert.equal(f.document.documentElement.style['--hue'],'42');
});


