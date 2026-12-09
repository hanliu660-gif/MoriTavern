// compat_tests.rs — C5 社区卡 EJS 兼容回归测试(typeof / try-catch-finally / 正则字面量 / WuWa valueText)
use serde_json::json;

use super::super::AssistantVars;
use super::render_template;

#[test]
fn typeof_all_types_and_undeclared_identifier() {
    let mut vars = AssistantVars::new();
    let tpl = concat!(
        "<% const fn1 = () => 1; const obj = { a: 1 }; const arr = [1]; const re = /ab/g; %>",
        "<%= typeof neverDeclared %>|",
        "<%= typeof undefined %>|",
        "<%= typeof null %>|",
        "<%= typeof true %>|",
        "<%= typeof 42 %>|",
        "<%= typeof 'hi' %>|",
        "<%= typeof obj %>|",
        "<%= typeof arr %>|",
        "<%= typeof re %>|",
        "<%= typeof fn1 %>|",
        "<%= typeof getMessageVar %>"
    );
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(
        out,
        "undefined|undefined|object|boolean|number|string|object|object|object|function|function"
    );
}

#[test]
fn try_catch_and_finally_handle_runtime_errors() {
    let mut vars = AssistantVars::new();
    let tpl = concat!(
        "<% let log = '';",
        "try { log += 'A'; throw 'boom'; log += 'X'; }",
        "catch (e) { log += 'B:' + e.message; }",
        "finally { log += ':C'; }",
        "try { unknownFn(); } catch { log += ':D'; }",
        "try { log += ':E'; } finally { log += ':F'; }",
        "%><%= log %>"
    );
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(out, "A:B:boom:C:D:E:F".replace("A:B", "AB"));
}

#[test]
fn try_catch_does_not_swallow_infinite_loop_budget() {
    let mut vars = AssistantVars::new();
    let tpl = "<% try { while (true) {} } catch (e) { print('caught'); } %>";
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(!out.contains("caught"), "预算耗尽不得被 catch 吞掉");
    assert!(!errs.is_empty(), "应上报预算耗尽错误");
}

#[test]
fn regex_literal_disambiguation_and_str_replace_flags() {
    let mut vars = AssistantVars::new();
    let tpl = concat!(
        "<% const ratio = 10 / 2;",
        "const a = 'a\\nb\\nc'.replace(/\\n/g, '|');",
        "const b = 'Hello hello'.replace(/hello/i, 'Hi');",
        "const c = 'Hello hello'.replace(/hello/gi, 'Hi');",
        "const d = 'x/y/z'.replace(/\\//g, '-');",
        "const e = 'a/b'.replace(/[a/]/g, '_');",
        "%><%= ratio %>|<%= a %>|<%= b %>|<%= c %>|<%= d %>|<%= e %>"
    );
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(out, "5|a|b|c|Hi hello|Hi Hi|x-y-z|__b");
}

#[test]
fn wuwa_value_text_mvu_state_injection_renders_indented_nested_object() {
    let mut vars = AssistantVars::from_value(json!({
        "角色": {
            "守岸人": {
                "好感度": 85,
                "状态": "平静"
            }
        },
        "时间": "14:30",
        "空值": null
    }));
    let tpl = r#"<% const valueText = (key, indent = 0) => {
  const value = getMessageVar(key);
  if (value == null) return value === null ? 'null' : '';
  let text;
  if (typeof value === 'object') {
    try {
      text = (typeof applyVarYamlAnnotate === 'function')
        ? applyVarYamlAnnotate(key).trimEnd()
        : JSON.stringify(value, null, 2).trimEnd();
    } catch (e) {
      text = JSON.stringify(value, null, 2).trimEnd();
    }
  } else {
    text = String(value);
  }
  return indent > 0 ? text.replace(/\n/g, '\n' + ' '.repeat(indent)) : text;
}; %>角色:
  <%= valueText('角色', 2) %>
时间: <%= valueText('时间') %>
空: <%= valueText('空值') %>
缺: <%= valueText('不存在') %>"#;
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(
        errs.is_empty(),
        "WuWa valueText 模板不应报任何错误: {errs:?}"
    );
    assert!(out.contains("时间: 14:30"), "标量应正常渲染: {out}");
    assert!(out.contains("空: null"), "null 应渲染为 'null': {out}");
    assert!(out.contains("缺: "), "undefined 应渲染为空串: {out}");
    // 嵌套对象经 JSON.stringify(value, null, 2) 格式化后再经 /\n/g 每行加 2 空格缩进
    assert!(
        out.contains("\n    \"守岸人\": {\n      \"好感度\": 85"),
        "嵌套对象应带完整缩进:\n{out}"
    );
}

#[test]
fn real_tt_card_ejs_patterns_regex_lodash_spread_destructure_delete_sort() {
    let mut vars = AssistantVars::from_value(json!({
        "世界": { "天数": 7, "隐藏": "secret" },
        "列表": [{ "seq": 3, "n": "C" }, { "seq": 1, "n": "A" }, { "seq": 2, "n": "B" }]
    }));
    let tpl = r#"<%
const day = _.get(variables, '世界.天数', 1);
const miss = getvar('不存在.字段', { defaults: '默认值' });
const reHit = /^NO\.\d+$/.test('NO.42');
const m = '## 兽人（12）〔兽娘/亚人〕'.match(/^#{1,4}\s*([^（(]+?)\s*[（(]\d+[）)]\s*(?:〔([^〕]*)〕)?/);
const tags = m ? m[2].split(/[\/、]/) : [];
const base = [1, 2];
const merged = [...base, 3];
const objA = { x: 1, drop: 9 };
delete objA.drop;
const objB = { ...objA, y: 2 };
let pairs = [];
for (const [k, v] of Object.entries(objB)) {
  pairs.push(k + '=' + v);
}
const items = [{ seq: 3, n: 'C' }, { seq: 1, n: 'A' }, { seq: 2, n: 'B' }];
items.sort(function (a, b) { return a.seq - b.seq; });
const sortedNames = items.map(x => x.n).join('');
const tagPrefix = String.fromCharCode(60) + '%';
const sd = { keep: { ok: 1, _meta: 'x' } };
(function strip(o) {
  if (!o || typeof o !== 'object') return;
  for (const k of Object.keys(o)) {
    if (k === '_meta') delete o[k];
    else strip(o[k]);
  }
})(sd);
const isArr = Array.isArray(merged);
const val = null ?? 'fallback';
const opt = undefined?.a?.b ?? 'none';
%><%= day %>|<%= miss %>|<%= reHit %>|<%= m[1] %>|<%= tags.join(',') %>|<%= merged.length %>|<%= pairs.join(',') %>|<%= sortedNames %>|<%= tagPrefix %>|<%= sd.keep._meta ?? 'gone' %>|<%= isArr %>|<%= val %>|<%= opt %>"#;
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(
        out,
        "7|默认值|true|兽人|兽娘,亚人|3|x=1,y=2|ABC|<%|gone|true|fallback|none"
    );
}

#[test]
fn phase5_array_mutation_push_pop_index_and_real_callback_indices() {
    let mut vars = AssistantVars::new();
    let tpl = r#"<%
const arr = [10, 20];
const lenAfterPush = arr.push(30, 40);
const popped = arr.pop();
arr[1] = 99;
arr[4] = 55;
const obj = { list: ['a', 'b'] };
obj.list.push('c');
const objPop = obj.list.pop();
let feIdx = [];
['x', 'y', 'z'].forEach((v, i) => feIdx.push(v + ':' + i));
const filt = ['a', 'b', 'c', 'd'].filter((v, i) => i % 2 === 1);
const mapped = ['p', 'q'].map((v, i) => i + '=' + v);
const found = [5, 6, 7].find((v, i) => i === 2);
const someOk = [1, 2, 3].some((v, i) => i === 2 && v === 3);
const everyOk = [0, 1, 2].every((v, i) => v === i);
%><%= lenAfterPush %>|<%= popped %>|<%= arr.length %>|<%= arr[1] %>|<%= arr[4] %>|<%= obj.list.join(',') %>|<%= objPop %>|<%= feIdx.join(',') %>|<%= filt.join(',') %>|<%= mapped.join(',') %>|<%= found %>|<%= someOk %>|<%= everyOk %>"#;
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(
        out,
        "4|40|5|99|55|a,b|c|x:0,y:1,z:2|b,d|0=p,1=q|7|true|true"
    );
}

#[test]
fn phase5_inject_prompt_preserves_position_depth_role_and_json_patch_works() {
    use super::super::{RenderCtx, RenderCtxData};
    use super::render_template_with_ctx;
    let mut vars = AssistantVars::new();
    let mut rctx = RenderCtx {
        vars: &mut vars,
        data: RenderCtxData::default(),
    };
    let tpl = r#"<%
injectPrompt('p1', '深度内容', { position: 'in_chat', depth: 2, role: 'user', order: 50 });
injectPrompt({ id: 'p2', content: '前置内容', position: 'before', order: 10 });
injectPrompt('p3', '自动深度', { depth: 4, role: 'assistant' });
const target = { hp: 100, bag: ['sword'], drop: true };
const patched = jsonPatch(target, [
  { op: 'replace', path: '/hp', value: 80 },
  { op: 'add', path: '/bag/-', value: 'shield' },
  { op: 'remove', path: '/drop' }
]);
const list = parseJSON(getPromptsInjected());
%><%= patched.hp %>|<%= target.hp %>|<%= target.bag.join(',') %>|<%= target.drop === undefined %>|<%= list.length %>|<%= list[0].depth %>|<%= list[0].role %>"#;
    let (out, errs) = render_template_with_ctx(tpl, &mut rctx, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(out, "80|80|sword,shield|true|3|2|user");
    assert_eq!(rctx.data.injected.len(), 3);
    assert_eq!(rctx.data.injected[0].position, 1);
    assert_eq!(rctx.data.injected[0].depth, Some(2));
    assert_eq!(rctx.data.injected[0].role.as_deref(), Some("user"));
    assert_eq!(rctx.data.injected[0].order, 50);
    assert_eq!(rctx.data.injected[1].position, 2);
    assert_eq!(rctx.data.injected[1].key, "p2");
    assert_eq!(rctx.data.injected[2].position, 1);
    assert_eq!(rctx.data.injected[2].depth, Some(4));
    assert_eq!(rctx.data.injected[2].role.as_deref(), Some("assistant"));
}

#[test]
fn phase5_fancy_regex_lookahead_and_lookbehind_fallback() {
    let mut vars = AssistantVars::new();
    let tpl = r#"<%
const posLook = /foo(?=bar)/.test('foobar');
const negLook = /foo(?!bar)/.test('foobaz');
const negFail = /foo(?!bar)/.test('foobar');
const behind = /(?<=hp:)\d+/.exec('hp:42')[0];
const replaced = '100px 200em 300px'.replace(/\d+(?=px)/g, 'X');
const reObj = new RegExp('(?<!un)known', 'i');
const reHit = reObj.test('KNOWN') && !reObj.test('unknown');
%><%= posLook %>|<%= negLook %>|<%= negFail %>|<%= behind %>|<%= replaced %>|<%= reHit %>"#;
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(out, "true|true|false|42|Xpx 200em Xpx|true");
}

#[test]
fn phase5_switch_for_in_destructuring_builtins_and_lodash_helpers() {
    let mut vars = AssistantVars::new();
    let tpl = r#"<%
let sw = [];
for (const n of [1, 2, 3, 9]) {
  switch (n) {
    case 1:
      sw.push('one');
      break;
    case 2:
    case 3:
      sw.push('two_or_three');
      break;
    default:
      sw.push('other');
  }
}
const rec = { a: 1, b: 2, c: 3 };
let keys = [];
for (const k in rec) keys.push(k);

const { a, b: renamed, missing = 42 } = rec;
const [first, , third = 99] = [10, 20];

const d = new Date('2026-04-07T00:00:00Z');
const dMs = d.getTime();
const nowOk = Date.now() > 0;

const s = new Set([1, '1', 1, 2]);
s.add(3);
s.delete(2);
const sArr = [...s];

const m = new Map([['k1', 'v1']]);
m.set('k2', 'v2');
let mPairs = [];
for (const [mk, mv] of m) mPairs.push(mk + '=' + mv);

const lo = { x: { y: 1 }, keep: 10, drop: 20 };
_.set(lo, 'x.z', 9);
_.unset(lo, 'drop');
_.merge(lo, { x: { w: 7 } });
_.assign(lo, { extra: 5 });
const picked = _.pick(lo, ['keep', 'extra']);
const omitted = _.omit(picked, 'extra');
const nums = [{ n: 2 }, { n: 5 }, { n: 8 }];
const mapped = _.map(nums, 'n');
const filtered = _.filter(nums, item => item.n >= 5);
const found = _.find(nums, { n: 5 });
const someGt = _.some(nums, x => x.n > 7);
const everyPos = _.every(nums, x => x.n > 0);
const sum = _.sumBy(nums, 'n');
const nilCheck = _.isNil(null) && _.isNil(undefined) && !_.isNil(0);
%><%= sw.join(',') %>|<%= keys.join(',') %>|<%= a %>:<%= renamed %>:<%= missing %>:<%= first %>:<%= third %>|<%= dMs > 0 && nowOk %>|<%= s.size %>:<%= sArr.join(',') %>|<%= m.get('k2') %>:<%= mPairs.join(',') %>|<%= lo.x.z %>:<%= lo.x.w %>:<%= lo.drop === undefined %>:<%= omitted.keep %>:<%= omitted.extra === undefined %>|<%= mapped.join(',') %>:<%= filtered.length %>:<%= found.n %>:<%= someGt %>:<%= everyPos %>:<%= sum %>:<%= nilCheck %>"#;
    let (out, errs) = render_template(tpl, &mut vars, &[]);
    assert!(errs.is_empty(), "意外错误: {errs:?}");
    assert_eq!(
        out,
        "one,two_or_three,two_or_three,other|a,b,c|1:2:42:10:99|true|3:1,1,3|v2:k1=v1,k2=v2|9:7:true:10:true|2,5,8:2:5:true:true:15:true"
    );
}
