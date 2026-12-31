// Fixed fixtures only. Production plugin code always runs in the server's restricted VM.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const factory = readFileSync(new URL('../server-rs/src/mori_plugin/bridge.js', import.meta.url), 'utf8');
const user = { type: 'action', id: 'do' };
const permissions = ['ui', 'events', 'debug', 'settings', 'storage', 'variables.read', 'chat.read',
  'worldbook.read', 'memory.read', 'theme', 'character.read'];
function run(body, caps = permissions, event = { type: 'start' }, plus = {}) {
  const input = {
    event, preview: false, settings: { mode: 'paper' }, storage: {},
    manifest: { id: 'test.one', permissions: caps, types: ['theme', 'panel'], version: '1.0.0', assets: ['assets/image.png'] },
    hostVersion: '0.5.5',
    context: {
      appearance: { dark: true, mobile: false, theme: 'cabin' },
      session: { id: 'here', title: '此刻' }, character: { id: 'friend', name: '林' },
      entries: [{ id: 'e', title: 'Path', content: '石子路' }],
      memories: [{ id: 'r', content: '散步' }], variables: { mood: '平静' },
      messages: Array.from({ length: 101 }, (_, id) => ({ id, role: 'assistant', content: String(id) })),
    },
    ...plus,
  };
  const result = runInNewContext('(' + factory + ')(' + JSON.stringify(input)
    + ',function(mori) {"use strict";\n' + body + '\n})', {}, { timeout: 800 });
  return JSON.parse(JSON.stringify(result));
}
function rejects(code, body, caps, event) {
  assert.throws(() => run(body, caps, event), e => e.code === code, body);
}

test('lifecycle, appearance and panel replacement need no background subscription', () => {
  const r = run('const p=mori.plugin; mori.ui.panel({id:"x",title:"Ready",text:"..." });'
    + 'p.onStart(()=>mori.ui.panel({id:"x",title:p.id,text:[p.status,p.version,p.hostVersion,mori.theme.current().dark].join("/")}));'
    + 'p.onStop(()=>{throw Error()}); mori.ui.shortcut({id:"open",label:"打开"}); mori.ui.button({id:"go",label:"Go"});', ['ui']);
  assert.deepEqual(r.view, { panels: [{ id: 'x', title: 'test.one', text: 'running/1.0.0/0.5.5/true' }],
    shortcuts: [{ id: 'open', label: '打开' }], buttons: [{ id: 'go', label: 'Go' }] });
  assert.deepEqual(r.subscriptions, []);
  assert.equal(run('mori.plugin.onStop(()=>mori.ui.toast(mori.plugin.status))', ['ui'], { type: 'stop' }).actions[0].text, 'stopping');
  assert.equal(run('mori.ui.toast(mori.plugin.status)', ['ui'], user, { preview: true }).actions[0].text, 'preview');
});

test('settings, snapshot reads, event ordering and independent storage', () => {
  const r = run('const m=mori,s=m.storage,c=m.chat,local=m.variables;'
    + 'const a=m.settings.all(); a.mode="xx"; const u=m.character.current(); u.name="xx";'
    + 's.set("a",[m.settings.get("mode"),m.character.current().name,c.current().title,c.messages()[0].id,c.messages(100).length,'
    + 'm.worldbook.query("PATH")[0].content,m.memory.query("散").length,m.memory.query("山").length,local.get("mood")]);'
    + 's.set("b",1); s.remove("b"); local.setLocal("a",2);'
    + 'const arr=s.get("a");arr.reverse();'
    + 'm.events.on("session",()=>{})(); m.events.on("theme",()=>{});'
    + 'm.events.on("message",()=>m.debug.log(s.keys().join()+local.getLocal("a")));'
    + 'm.events.on("message",()=>{m.debug.warn("ok");m.debug.error(String(m.debug.elapsed()>=0))})',
  permissions, { type: 'message' });
  assert.deepEqual(r.storage, { 's.a': ['paper', '林', '此刻', 77, 100, '石子路', 1, 0, '平静'], 'v.a': 2 });
  assert.deepEqual(r.logs, [{ level: 'info', text: 'a2' }, { level: 'warn', text: 'ok' }, { level: 'error', text: 'true' }]);
  assert.deepEqual(r.subscriptions.sort(), ['message', 'theme']);
});

test('declared theme asset and panel dialog are plain values', () => {
  const result = run('const p={background:"#121212",surface:"#121212",text:"#121212",accent:"#121212",'
    + 'button:"#121212",buttonText:"#121212",image:mori.media.asset("assets/image.png")};'
    + 'mori.theme.apply({font:"system",light:p,dark:p});p.text="bad";'
    + 'mori.events.on("action",e=>mori.ui.dialog({id:e.id,title:"Page",text:"<b>text</b>"}))',
  ['theme', 'ui'], user);
  assert.equal(result.view.theme.light.image, 'assets/image.png');
  assert.equal(result.view.theme.dark.text, '#121212');
  assert.equal(result.actions[0].panel.text, '<b>text</b>');
});

for (const [cap, method, expected] of [
  ['chat.draft', 'chat.setDraft("x")', { type: 'chat.draft', text: 'x' }],
  ['chat.write', 'chat.edit(12,"y")', { type: 'chat.edit', id: 12, text: 'y' }],
  ['character.write', 'character.update({name:"雨"})', { type: 'character.update', patch: { name: '雨' } }],
  ['worldbook.write', 'worldbook.update("e","z")', { type: 'worldbook.update', id: 'e', text: 'z' }],
  ['memory.write', 'memory.add("new")', { type: 'memory.add', text: 'new' }],
  ['memory.write', 'memory.update("r","w")', { type: 'memory.update', id: 'r', text: 'w' }],
  ['variables.write', 'variables.set("x",true)', { type: 'variables.set', key: 'x', value: true }],
  ['model', 'model.generate("prompt",55)', { type: 'model.generate', prompt: 'prompt', maxTokens: 55 }],
  ['media', 'media.pick("audio")', { type: 'media.pick', kind: 'audio' }],
  ['ui', 'plugin.uninstall()', { type: 'plugin.uninstall' }],
]) {
  test(expected.type + ' requires its grant and a user action, and yields just one proposal', () => {
    const body = 'mori.' + method + ';';
    rejects('PERMISSION', body, [], user);
    rejects('CONTEXT', body, [cap]);
    rejects('LIMIT', body + body, [cap], user);
    assert.deepEqual(run(body, [cap], user).actions, [expected]);
  });
}

test('read capabilities are independent and unavailable domains stay private', () => {
  for (const method of ['chat.current()', 'chat.messages()', 'character.current()', 'memory.query()', 'worldbook.query()',
    'variables.get("x")', 'variables.getLocal("x")', 'storage.keys()', 'settings.all()', 'theme.apply({})',
    'events.on("character",()=>{})', 'ui.toast("x")', 'debug.elapsed()']) rejects('PERMISSION', 'mori.' + method, []);
  assert.deepEqual(run('mori.storage.set("state",[mori.chat.current(),mori.chat.messages(),mori.character.current(),mori.memory.query()])',
    permissions, user, { context: { appearance: {} } }).storage['s.state'], [null, [], null, []]);
});

test('malformed parameters, prototype keys, deletion, limits and async work are explicit errors', () => {
  for (const cmd of ['storage.set("a",NaN)', 'storage.set("constructor","v")', 'variables.setLocal("__proto__",null)',
    'storage.set("a",{then:()=>{}})', 'chat.messages(101)', 'ui.button({id:"?",label:"bad"})', 'ui.panel({})',
    'media.asset("https://invalid.local")', 'theme.apply({font:"raw"})']) rejects('INVALID', 'mori.' + cmd);
  rejects('INVALID', 'mori.character.update({secret:"v"})', ['character.write'], user);
  rejects('INVALID', 'mori.model.generate("x",0)', ['model'], user);
  rejects('INVALID', 'mori.media.pick("video")', ['media'], user);
  rejects('LIMIT', 'for(let i=0;i<9;i++)mori.ui.toast("hello")');
  rejects('LIMIT', 'for(let i=0;i<33;i++)mori.debug.log("hello")');
  rejects('LIMIT', 'mori.storage.set("big","文".repeat(30000))');
  rejects('ASYNC', 'return Promise.resolve("later")');
  rejects('ASYNC', 'mori.plugin.onStart(async ()=>{})');
  rejects('UNSUPPORTED', 'mori.events.on("missing",()=>{})');
});
test('invalid labels and non-portable storage values fail inside the API call', () => {
  for (const a of ['ui.button({id:"x",label:"bad\\nlabel"})', 'ui.toast("bad\\x00text")',
    'storage.set("a", {constructor:2})', 'storage.set("a", {prototype:1})',
    'storage.set("a", 1e21)', 'storage.set("a",Array(8193).fill(1))']) rejects('INVALID', 'mori.' + a);
  rejects('INVALID', 'mori.theme.apply({})', ['theme'], { type: 'start' });
});
