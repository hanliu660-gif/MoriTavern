# Mori Plugin API v1 开发手册

适用于森屿酒馆 0.5.5。可以从「设置 → 扩展管理 → 制作插件」打开纸间微光或旅途札记。首次尝试建议先在「模拟会话」点一次按钮，再看调试记录。预览只会改变本次模拟数据。

## 从一个按钮开始

在工作台新建草稿，把下面两段分别放进 `manifest.json` 和 `main.js`。分别保存文件，检查插件，运行预览，点击「记下一页」。按钮再点一次，页码接着增加。重置预览后回到第一页。

```json
{
  "apiVersion": 1,
  "id": "garden.pages",
  "name": "读到这里",
  "author": "园丁",
  "version": "1.0.0",
  "minHostVersion": "0.5.5",
  "entry": "main.js",
  "types": ["panel"],
  "permissions": ["ui", "storage"],
  "settings": {},
  "assets": []
}
```

```js
const key = 'page';
function draw() {
  const page = mori.storage.get(key);
  const n = typeof page === 'number' ? page : 1;
  mori.ui.panel({
    id: 'reading', title: '读到这里', text: '第 ' + n + ' 页',
    buttons: [{ id: 'next', label: '记下一页' }]
  });
}
mori.events.on('action', event => {
  if (event.id !== 'next') return;
  const old = mori.storage.get(key);
  mori.storage.set(key, (typeof old === 'number' ? old : 1) + 1);
  draw();
});
draw();
```

「导出插件」会生成一个 `.moriplugin` 文件。也可从当前草稿直接点「安装插件」，再返回扩展管理，核对作者、标识、版本和权限后启用。展开「打开面板」再点按钮。停用后重新启用应保留页码。每个资料库和每个插件标识各自计数。

## 文件与清单

包是 ZIP，直接在根目录放清单与入口，不加外层目录。工作台负责生成校验一致的包。压缩包最多 7 MiB，展开共 6 MiB、64 个文件。路径按 UTF-8 最多 120 字节，每段用字母、数字、空格、点、连字符和下划线，避开隐藏文件、设备保留名、首尾空格或点、大小写重名。使用正斜线。

| 文件 | 限制与用途 |
| --- | --- |
| `manifest.json` | 24 KiB，UTF-8，必需。示例所有字段必填，另可加 `description`，最多 1,000 字符 |
| `main.js` | 256 KiB，必需。唯一脚本入口，按同步函数体书写。可直接用全局 `mori` |
| `README.md` | 256 KiB，可选，写明用途、数据和权限 |
| `ui/*.json` 与 `locales/*.json` | 每个 256 KiB，可选。仅一层。当前作为随包资料，运行时不会载入模板、翻译或其他脚本 |
| `assets/` | 单件 2 MiB，支持小写扩展名 png、jpg、jpeg、webp、wav、mp3。`assets` 必须逐个列全，运行时面板和主题仅使用已声明的图片 |

插件 `id` 最多 64 字符，小写字母开头，至少两段，点分隔。每段由小写英文字母、数字和连字符组成，连字符不能在段首或段尾。`name` 与 `author` 各最多 80 字符。`version` 和 `minHostVersion` 各由三段非负整数构成。更新时保持相同标识并提高版本。最低宿主版本不得高于安装端。`types` 是非空的去重列表，选自 `story`、`utility`、`panel`、`theme`。面板需 `ui`，主题需 `theme`。`permissions` 只列所用能力，不能重复。下表给出完整清单。

`settings` 是键到设置定义的映射，最多 32 项。每项都要有 `label`、`type`、`default`。`boolean` 用布尔值，`text` 用字符串，`number` 还要给出 `min` 和 `max`，`select` 还要提供不重复的 `options` 字符串数组。例子 `{"mode":{"type":"select","label":"显示","default":"短","options":["短","长"]}}`。清单须声明 `settings` 权限后才能读取。设置由用户在扩展管理中修改。

## 执行方式

每个事件都会创建独立的 QuickJS 环境，先执行入口，再调用该事件的回调。顶层变量不会跨事件保留。每次都重新声明希望保留的面板、按钮、快捷项、主题和订阅。对同一列表重复声明同一标识会替换之前的定义。使用私有存储保留状态。调用返回新数据副本，直接改动副本不会写回宿主。

入口和处理函数只支持同步返回。禁止导入其他程序、网络访问、浏览器 DOM、系统指令、任意文件、设备控制和数据库访问。凭据仅由宿主管理。运行时限 200 毫秒，虚拟机内存 32 MiB，栈 512 KiB。连续运行失败三次后宿主停用该插件。单次视图每类上限 8 项，面板按钮最多 8 个，提示、弹窗与操作合计最多 8 条，注册处理函数最多 128 个，调试信息最多 32 行。

### 事件、确认与返回

- `start`、`stop`、`action`、`settings`、`result` 订阅无需额外权限。`onStart` 和 `onStop` 只在对应事件触发。停用回调只做本地收尾，关闭应用、异常停用和安全模式不保证发送该回调。
- `message`、`session`、`character`、`theme` 的订阅需 `events`。订阅只通知变化，读取相应内容还要单独的读权限。快速更新可能合并，使用最新快照刷新界面。
- 凡标记「提请」的方法，只能由用户点击已显示的插件控件，触发 `action` 时调用。先判断 `event.id`，每次最多提请一个操作。宿主核对授权、确认内容和当前对象，用户可以取消。不要在入口、加载、自动通知或收到结果时继续发起操作。
- 常规结果通过 `result` 的 `ok` 反馈。模型通过 `modelResult` 返回 `ok` 和成功时的 `text`，需 `model`。选择文件通过 `mediaResult` 返回 `ok` 和成功时的 `media`，需 `media`。取消或失败检查 `ok === false`。会话切换、撤销授权或卸载后旧操作的回执可能被丢弃。`void` 只代表方法没有同步返回值。
- 使用 `mori.events.on('action', e => { if (e.id === 'suggest') mori.chat.setDraft('晚安'); });` 处理标识为 `suggest` 的按钮。这一步只提请替换草稿，授权后也不会发送消息。界面需要 `ui`，草稿需要 `chat.draft`。
- 模型生成只发送用户确认的提示，经宿主当前配置发起一次请求，可能产生费用。生成失败、取消或截断时请由用户决定下一步。工作台的 AI 制作另行确认，只能给出本包内的编辑建议，应用前检查改动。

## 全部成员

下表每个示例是一条独立语句。带「提请」的语句放在上文的点击回调中。示例中的消息 ID、条目标识、资源路径和设置键按实际内容替换。最后一栏按原样接受 SDK 类型检查。`→` 后是同步返回类型。`无` 表示无需额外权限。

| 成员 | 权限 | 参数、行为与返回 | 调用 |
| --- | --- | --- | --- |
| `plugin.id` | 无 | 本插件标识 → string | `mori.plugin.id` |
| `plugin.version` | 无 | 本插件版本 → string | `mori.plugin.version` |
| `plugin.hostVersion` | 无 | 宿主版本 → string | `mori.plugin.hostVersion` |
| `plugin.preview` | 无 | 是否为预览 → boolean | `mori.plugin.preview` |
| `plugin.status` | 无 | 运行状态 → running、stopping 或 preview | `mori.plugin.status` |
| `plugin.onStart` | 无 | 注册启动回调 → void | `mori.plugin.onStart(e => { void e.type; })` |
| `plugin.onStop` | 无 | 注册停用回调 → void | `mori.plugin.onStop(e => { void e.type; })` |
| `plugin.uninstall` | ui | 提请卸载自己，保留数据 → void | `mori.plugin.uninstall()` |
| `ui.panel` | ui | 声明含标题和正文的面板 → void | `mori.ui.panel({id:'notes',title:'摘记',text:'今天下雨'})` |
| `ui.dialog` | ui | 展示一次弹窗，参数同面板 → void | `mori.ui.dialog({id:'hint',title:'提示',text:'已记录'})` |
| `ui.button` | ui | 在扩展操作区放置按钮 → void | `mori.ui.button({id:'more',label:'更多'})` |
| `ui.shortcut` | ui | 在快捷操作区放置按钮 → void | `mori.ui.shortcut({id:'suggest',label:'建议'})` |
| `ui.toast` | ui | 提示，界面至多显示前 300 个代码单元 → void | `mori.ui.toast('已翻页')` |
| `theme.current` | 无 | 读取暗色、主题名、移动布局 → 只读外观对象 | `mori.theme.current()` |
| `theme.apply` | theme | 须声明 theme 类型，提供日夜两套配色 → void | `mori.theme.apply({font:'serif',radius:8,light:{background:'#fafaf2',surface:'#ffffff',text:'#112222',accent:'#116655',button:'#225544',buttonText:'#ffffff'},dark:{background:'#102020',surface:'#152323',text:'#fefefe',accent:'#aaffdd',button:'#aaffdd',buttonText:'#112222'}})` |
| `chat.current` | chat.read | 读取本次会话 → {id,title} 或 null | `mori.chat.current()` |
| `chat.messages` | chat.read | 末尾 1 到 100 条，默认 24，按时间正序 → StoryMessage[] | `mori.chat.messages(12)` |
| `chat.setDraft` | chat.draft | 提请替换或清空草稿 → void | `mori.chat.setDraft('雨停了。')` |
| `chat.edit` | chat.write | 提请以正整数 ID 改写一条可编辑消息正文 → void | `mori.chat.edit(7,'雨停了。')` |
| `character.current` | character.read | 读取当前角色摘要 → StoryCharacter 或 null | `mori.character.current()` |
| `character.update` | character.write | 提请更新 name、description、firstMes 的非空子集 → void | `mori.character.update({description:'住在海边的园丁'})` |
| `worldbook.query` | worldbook.read | 本次可见条目按标题或正文筛选，默认全部 → StoryEntry[] | `mori.worldbook.query('灯塔')` |
| `worldbook.update` | worldbook.write | 提请按原条目标识更新正文 → void | `mori.worldbook.update('e','灯塔在海湾东侧。')` |
| `memory.query` | memory.read | 按正文筛选当前角色的可见记忆，默认全部 → StoryMemory[] | `mori.memory.query('海湾')` |
| `memory.add` | memory.write | 提请新增一条记忆 → void | `mori.memory.add('约好明天回到海湾。')` |
| `memory.update` | memory.write | 提请按记忆标识修改 → void | `mori.memory.update('42','约好周六在海湾见。')` |
| `variables.get` | variables.read | 读取当前会话的顶层剧情变量 → JsonValue 或 undefined | `mori.variables.get('weather')` |
| `variables.set` | variables.write | 提请按角色卡的规则与最新回复一起保存 → void | `mori.variables.set('weather','晴')` |
| `variables.getLocal` | storage | 从独立的变量区读取 → JsonValue 或 undefined | `mori.variables.getLocal('lastPage')` |
| `variables.setLocal` | storage | 写入变量区，不影响剧情 → void | `mori.variables.setLocal('lastPage',4)` |
| `model.generate` | model | 提请生成，第二项为 1 到 4096，默认 512 → void | `mori.model.generate('写一句海边的景物描写',128)` |
| `events.on` | 按事件 | 按名称注册回调 → 取消订阅函数 | `mori.events.on('action', e => { void e.id; })` |
| `storage.get` | storage | 读取本插件单个数据 → JsonValue 或 undefined | `mori.storage.get('bookmark')` |
| `storage.set` | storage | 写入本插件单个数据 → void | `mori.storage.set('bookmark',{page:3})` |
| `storage.remove` | storage | 按键移除，本来没有也可调用 → void | `mori.storage.remove('bookmark')` |
| `storage.keys` | storage | 仅列普通存储键，不含变量区 → string[] | `mori.storage.keys()` |
| `settings.get` | settings | 读取某个已定义的设置 → Scalar 或 undefined | `mori.settings.get('mode')` |
| `settings.all` | settings | 读取当前配置副本 → Record&lt;string, Scalar&gt; | `mori.settings.all()` |
| `media.pick` | media | 提请用户选择一件 image 或 audio → void | `mori.media.pick('image')` |
| `media.asset` | 无 | 校验清单内的图片路径 → 原路径 string | `mori.media.asset('assets/image.png')` |
| `debug.log` | debug | 记录普通调试信息 → void | `mori.debug.log('面板已加载')` |
| `debug.warn` | debug | 记录提醒 → void | `mori.debug.warn('没有可用的摘录')` |
| `debug.error` | debug | 记录错误，不主动抛出异常 → void | `mori.debug.error('设置值无效')` |
| `debug.elapsed` | debug | 本事件桥接开始后的毫秒数 → number | `mori.debug.elapsed()` |

## 值与边界

- `Scalar` 是字符串、有限数字或布尔值。`JsonValue` 还可为 null、数组或普通对象。避免循环引用、稀疏数组、访问器、不安全整数和原型字段。单个值最多 64 KiB。键名须由英文字母开头，后接英文字母、数字、点、下划线或连字符，不用 `constructor` 或 `prototype`。默认最长 64 个字符，私有存储和本地变量键最长 62 个字符，两个区域合计 128 键、64 KiB。两者都属于插件，切换会话不会自动分区。需要按会话存储时，参考「旅途札记」在值内按会话区分，并定期清理。
- `StoryMessage` 含 `id, role, content`。仅提供受限快照，排除生成中和未持久化的消息。单次上下文最多 256 KiB，超长消息可能被截短。仅可提议改写当前最近 100 条中的非系统、非流式消息。`StoryCharacter` 含 `id, name, description, firstMes`。`StoryEntry` 含 `id, title, content`。`StoryMemory` 含 `id, content`。世界书与记忆只给当前角色可见的部分条目。剧情变量按顶层键操作，须遵守角色卡的 MVU 规则。
- 正文通常至多 4,096 个字符。草稿允许空串。面板必须给出 `id, title, text`，可选 `image, buttons`。标题至多 120 字符，按钮包含 `id, label`，标签至多 80 字符。所有文字以纯文本展示。主题配色使用六位十六进制色值，可额外指定 `image` 和 `decoration`。字体可选 system、serif、sans-serif、monospace，圆角为 0 到 32 的整数。不同插件不能同时接管主题。
- 文件选择限本次用户选择的非空图片或音频，最多 1 MiB，回执含 `name, mime, base64`。不能把大文件直接写入容量更小的私有存储。调试文本每行至多 512 字符。请不要记录私人对话或凭据。

## 报错与恢复

桥接方法可能同步抛出 `MoriError`。可以用 `try … catch` 检查 `error.code`，不要吞掉错误后继续尝试写入。宿主层的安装、确认及执行错误会显示给用户，结果事件不提供内部异常详情。

| code | 适用场景与处理 |
| --- | --- |
| `PERMISSION` | 涉及权限的方法缺少声明。先缩减所读数据，确实需要时再调整清单、提高版本并重新授权 |
| `INVALID` | 参数类型、范围、键名、非 JSON 数据或资源路径有误。逐一按类型声明核对 |
| `LIMIT` | 超出项目数、容量、处理函数数或本次操作数。删减并重新预览 |
| `CONTEXT` | 在用户点击事件之外提出操作。将调用移入对应按钮的回调 |
| `ASYNC` | 入口或回调返回 Promise。使用结果事件代替异步等待 |
| `UNSUPPORTED` | 订阅的事件名不存在。核对大小写与 v1 事件列表 |

升级前导出当前插件和所需数据。安装新版本后检查变更并单独授权。可在扩展管理的设置与权限中回退可用的上一版，回退前同样备份数据。遇到异常可以只停用一个插件，也可以进入插件安全模式停止全部插件。退出后逐个启用。卸载默认可保留数据，再安装同标识时须明确选择是否复用。选择永久删除需要二次确认，删除后应用不能恢复。

## SDK 与示例位置

- 在源码中使用 `web/src/extensions/sdk/mori.d.ts` 和相邻上级的 `contract.ts`，保留相对目录。把这两个文件加入编辑器的 TypeScript 项目，即可在使用 `checkJs` 的入口中获得 `mori` 全局补全。入口不要添加运行时 import。
- `examples/mori/paper` 包含日夜配色、本地图片、字体和按钮。`examples/mori/journal` 包含面板、快捷项、消息与会话事件、本地变量和普通存储。
- 在源码根目录运行 `node --test tools/mori-sdk.test.mjs tools/mori-bridge.test.mjs`，对照类型、手册和桥接方法。安装源码依赖后可在 web 目录运行 `vitest run src/extensions src/components/extensions`。服务端执行 `cargo test -p mori-server --lib mori_plugin`，检查实际隔离运行、清单、资源包和生命周期。
