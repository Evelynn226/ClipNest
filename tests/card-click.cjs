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
      children: [], style: {}, dataset: {}, value: '', classList: {toggle() {}},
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
  script.runInNewContext({
    document, window, matchMedia: () => ({}), setInterval() {},
    setTimeout(fn, delay) { timers.set(fn, delay); return fn },
    clearTimeout(fn) { timers.delete(fn) },
  });
  const send = window.receive;
  send({type: 'init', doubleClickMs: 620, prefs: {theme:'dark', frost:58, refraction:58, saturation:44}});
  send({type:'list', token:0, items:[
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

test('each show starts live glass with the current sliders and no material switch', () => {
  const f = fixture();
  for (const theme of ['dark','light']) {
    f.send({type:'init',prefs:{theme, frost:32, refraction:71, saturation:44}});
    f.send({type:'show'});
    assert.deepEqual(f.messages.at(-2), {
      cmd:'material', style:{frost:32,refraction:71,saturation:44}, dark:theme==='dark',
    });
    f.send({type:'glassStatus',status:'running'});
    assert.equal(f.nodes.liveStatus.textContent,'运行中');
    f.send({type:'hidden'});
    f.send({type:'glassStatus',status:'off'});
  }
});
