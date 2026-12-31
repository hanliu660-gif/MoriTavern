// 每次事件都从当前会话重新计算，重复收到同一条消息也不会多计。
const session = mori.chat.current();
const seen = new Set();
const lines = session ? mori.chat.messages(100).filter(line => {
  if (line.role === 'system' || line.id <= 0 || seen.has(line.id)) return false;
  seen.add(line.id);
  return true;
}) : [];

// 每个会话各存一项，按最近操作保留 12 个会话。没有会话时不创建临时记录。
function records(value) {
  return Array.isArray(value) ? value.filter(row => row && typeof row.session === 'string') : [];
}
function current(rows) {
  return session && rows.find(row => row.session === session.id);
}
function replace(rows, entry) {
  const rest = rows.filter(row => row.session !== session.id);
  return entry ? [...rest, { session: session.id, ...entry }].slice(-12) : rest;
}
let notes = records(mori.variables.getLocal('notes'));
let choices = records(mori.storage.get('counts'));

function page() {
  if (!session) {
    return { id: 'journal', title: '旅途札记', text: '选择或新建一个会话，再来记录这一程。', buttons: [] };
  }
  const repliesOnly = current(choices)?.replies === true;
  const count = repliesOnly ? lines.filter(line => line.role === 'assistant').length : lines.length;
  const note = current(notes);
  const buttons = [{ id: 'count', label: repliesOnly ? '数全部对话' : '只数角色回复' }];
  if (lines.length) buttons.push({ id: 'mark', label: note ? '换成最新一句' : '摘录最新一句' });
  if (note) buttons.push({ id: 'clear', label: '移除摘录' });
  const heading = repliesOnly ? '角色回复' : '对话';
  const brief = note ? '我的摘录\n' + note.text : '这里可以留下一则摘录。只保存在插件中。';
  return { id: 'journal', title: '旅途札记',
    text: '最近可见的' + heading + '共 ' + count + ' 条\n\n' + brief, buttons };
}

function render() {
  mori.ui.panel(page());
  mori.ui.shortcut({ id: 'open', label: '旅途札记' });
}
mori.events.on('session', render);
mori.events.on('message', render);
mori.events.on('action', event => {
  if (event.id === 'open') {
    mori.ui.dialog(page());
    return;
  }
  if (!session) return;
  if (event.id === 'count') {
    choices = replace(choices, { replies: !current(choices)?.replies });
    mori.storage.set('counts', choices);
  } else if (event.id === 'mark' && lines.length) {
    const last = lines[lines.length - 1];
    const text = Array.from(last.content.trim()).slice(0, 120).join('');
    if (!text) {
      mori.ui.toast('最新消息没有可摘录的正文。');
      return;
    }
    notes = replace(notes, { text });
    mori.variables.setLocal('notes', notes);
    mori.ui.toast('已摘录最新一句。');
  } else if (event.id === 'clear') {
    notes = replace(notes, null);
    mori.variables.setLocal('notes', notes);
    mori.ui.toast('已移除本会话的摘录。');
  }
  render();
});
render();
