use super::RuntimeSettings;
use crate::config::AppConfig;
use serde::{Deserialize, Serialize};

/// 角色扮演提示词的存储格式。
/// RuntimeSettings 扁平字段的权威类型。serde transparent = 序列化为裸字符串,
/// settings.json 与 /api/settings JSON 线格式逐字节不变。
/// 语义:空串 = 使用内置默认角色扮演模板。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(transparent)]
pub struct RoleplayPromptConfig(pub String);

/// 默认工具循环轮次上限
pub(super) fn default_max_tool_rounds() -> u32 {
    32
}

/// 默认工具循环历史保留轮数(R3b;TPROF-2 起 16 轮):最近 16 轮完整,更早轮摘要化。
pub(super) fn default_tool_history_keep_rounds() -> u32 {
    16
}

/// 默认工具历史预算（128K）：用于较早的工具轮次摘要。
/// 0 只解除额外历史预算，仍需遵守模型输入窗口上限。
pub(super) fn default_tool_history_budget_tokens() -> u32 {
    131_072
}

/// 默认单次生成 token 预算(HB-1 成本护栏):0 = 关闭(默认)。
/// 与上面的工具历史预算是**两回事**——那是上下文裁剪预算,这是成本上限:
/// 工具循环累计 prompt+completion 达到该值即按 session_budget_action 处置。
/// 默认关闭的理由:中断正常长会话是主要风险,故先让用户显式开启。
pub(super) fn default_session_token_budget() -> u32 {
    0
}

/// 默认预算超限动作:warn = 只提示一次后继续(零行为变更)。
pub(super) fn default_session_budget_action() -> String {
    "warn".to_string()
}

/// 默认语义熔断窗口(HB-2):同一工具近 16 次调用内累计达到下限即判空转
pub(super) fn default_loop_guard_semantic_window() -> u32 {
    16
}

/// 默认语义熔断同工具调用次数下限(HB-2;保守:宁可放过不可误杀)
pub(super) fn default_loop_guard_semantic_min_calls() -> u32 {
    12
}

/// 默认语义熔断输出指纹去重上限(HB-2):≤2 视为「输出实质无变化」
pub(super) fn default_loop_guard_semantic_max_distinct() -> u32 {
    2
}

/// 默认尾部注入角色(user;旧配置缺省保持 user 行为)
pub(super) fn default_user_role() -> String {
    "user".to_string()
}

/// 默认上下文压缩模式(off = 不压缩,保持既有行为)
pub(super) fn default_compaction_mode() -> String {
    "off".to_string()
}

/// 默认上下文压缩触发阈值(0.8 = 历史 token 达上下文窗口 80% 时自动压缩)
pub(super) fn default_compaction_threshold() -> f32 {
    0.8
}

/// 默认压缩后保留的最近消息条数(缓存感知管线;沿用原 KEEP_RECENT_MESSAGES 常量值)
pub(super) fn default_compaction_keep_recent() -> u32 {
    4
}

/// 默认 snip 零成本裁剪消息长度阈值(8KB)
pub(super) fn default_compaction_snip_bytes() -> u32 {
    8192
}

/// 默认记忆槽注入条数上限(落地项 2)
pub(super) fn default_memory_inject_limit() -> u32 {
    8
}

/// 默认记忆槽字符预算(升级工作流 B2)
pub(super) fn default_memory_inject_char_budget() -> u32 {
    2000
}

/// 默认每角色记忆容量上限(升级工作流 B3)
pub(super) fn default_memory_max_entries() -> u32 {
    200
}

/// 默认关闭「剧情推演词条同步·角色档」(RPFLOW-2):避免 deep/agent 归档步在用户不知情时
/// 自动改写角色卡内嵌 `character_book`（导致单次会话名字/剧情永久污染后续所有新会话）。
/// 需要动态演进世界书的用户可在设置页手动开启。
pub(super) fn default_worldbook_sync_character_enabled() -> bool {
    false
}

/// 默认开启回退快照(批次 6.1)
pub(super) fn default_undo_enabled() -> bool {
    true
}
pub(super) fn default_emit_reasoning() -> bool {
    true
}

// 角色扮演 / 文学包提示词常量已迁入 prompts_literary.rs（POV-1 文件大小治理）：
// 以 pub use 保持 `settings_service::params::...` 既有路径不变。
pub use super::prompts_literary::{
    default_literary_roleplay_agent_prompt, default_roleplay_agent_prompt,
    is_builtin_or_legacy_roleplay_prompt, is_valid_literary_recommend_preset,
    is_valid_literary_style_preset, literary_recommend_values, literary_style_text, LITERARY_NOTE,
    LITERARY_RP_ENHANCEMENT, LITERARY_TAIL,
};
#[cfg(test)]
pub use super::prompts_literary::{
    LEGACY_LITERARY_RP_ENHANCEMENT_V1, LEGACY_ROLEPLAY_AGENT_PROMPT_V1,
    LEGACY_ROLEPLAY_AGENT_PROMPT_V2, LEGACY_ROLEPLAY_AGENT_PROMPT_V3,
};

/// 角色扮演模式缺省反思提示词(deep / agent 模式的反思步骤用;空 = 走机械规则)。
///
/// 与 Win 端调好的版本一致,使全新安装(含 Android 首装)开箱即有 LLM 质量判定,
/// 而非仅靠机械规则(非空/非截断/无提问即通过)。用户可在「Agent 设置 › 反思提示词」
/// 覆盖;显式清空即回到机械规则。
///
/// 代价提示:非空时反思步骤会额外调用一次 LLM(判定失败可重试,存在有界次数上限)。
/// 文本内不使用 `{{char}}` 等占位符(反思提示词不由宏系统展开),角色信息只以中性词指代。
///
/// RPFLOW-1(2026-10-08)改版口径:旧版把「只判定不重写」写进默认文本,与「强制批判+
/// 用工具定点修改」的新流程冲突(且模型常见变体如 `**PASS**` 会解析失败 → 回退机械规则
/// → 反思形同虚设)。新版:先逐项批判、发现问题**优先用工具定点修改**、最后单独一行判定。
pub fn default_reflect_prompt() -> String {
    r#"你是 MoriTavern 的正文质量审查员。你会收到 [用户输入] 与 [模型草稿] 两部分,请先逐项批判,再给出判定。

按以下标准逐项检查:
1. 需求符合度:草稿是否服从用户提出的字数(如1200字)、风格、视角、情节走向要求;用户提问是否被正面回答,未回答即不合格。
2. 人设与世界观:是否与角色设定、世界书内容一致,有无明显冲突或臆造事实。
3. 输出纪律:是否遵守本轮【人称锚定】与本轮写作要求;有无旁白标题、「以上是回复」「作为AI」等元文本;有无除 <UpdateVariable> 外的自定义 XML/HTML 标签;是否包含反思或推理过程本身。
4. 完整性:草稿是否被截断(结尾半句、段落不完整);若上下文存在「当前状态」且状态发生变化,是否已输出格式正确的 <UpdateVariable> 块(<UpdateVariable><JSONPatch>[JSON 数组]</JSONPatch></UpdateVariable>);状态无变化时是否画蛇添足输出空块。
5. 语言质量:有无明显语病、错别字、前后矛盾。

修改要求:
- 发现任何问题时,优先用工具做最小必要的定点修改(revise_passage 改段落、censor_text 做同义词替换),不要整段重写,也不要直接删词;没有可用工具时才只报告问题。
- 不要把修改过程或审查意见写进正文。

判定输出(严格遵守):
- 全部达标:单独一行输出 PASS 或「通过」。
- 任一不达标:单独一行输出 FAIL 或「不通过」,并用一句话指出主要问题(如:字数不足 / 未答疑问 / 视角漂移 / 结尾截断 / 状态未更新 / 非法标签 / 人设冲突),供修订参考。
- 判定词只能单独成行(PASS / 通过 / FAIL / 不通过),否则视为无效判定。"#
        .into()
}

/// 旧版内置反思提示词(v2,RPFLOW-1 默认文本;POV-1 之前的出厂值)。
///
/// POV-1 把规则 3 从「按提示词要求的视角(未指定时默认角色视角)」改为「遵守本轮
/// 【人称锚定】与本轮写作要求」——旧文本会让反思模型把第三人称正文改回第一人称,
/// 且看不到主 system 的锚定。仅用于**升级迁移**:存量 settings.json 里逐字等于 v2
/// (或其文学版)的文本,在 load / 设置写入期被重物化为新版默认。
/// 用户自定义文本逐字优先,不经过本迁移。**文本不得修改**——它是迁移判据本身。
pub const LEGACY_REFLECT_PROMPT_V2: &str = r#"你是 Kedai 的正文质量审查员。你会收到 [用户输入] 与 [模型草稿] 两部分,请先逐项批判,再给出判定。

按以下标准逐项检查:
1. 需求符合度:草稿是否服从用户提出的字数(如1200字)、风格、视角、情节走向要求;用户提问是否被正面回答,未回答即不合格。
2. 人设与世界观:是否与角色设定、世界书内容一致,有无明显冲突或臆造事实。
3. 输出纪律:是否遵循提示词要求的视角(用户指定视角时按要求叙述,未指定时默认角色视角);有无旁白标题、「以上是回复」「作为AI」等元文本;有无除 <UpdateVariable> 外的自定义 XML/HTML 标签;是否包含反思或推理过程本身。
4. 完整性:草稿是否被截断(结尾半句、段落不完整);若上下文存在「当前状态」且状态发生变化,是否已输出格式正确的 <UpdateVariable> 块(<UpdateVariable><JSONPatch>[JSON 数组]</JSONPatch></UpdateVariable>);状态无变化时是否画蛇添足输出空块。
5. 语言质量:有无明显语病、错别字、前后矛盾。

修改要求:
- 发现任何问题时,优先用工具做最小必要的定点修改(revise_passage 改段落、censor_text 做同义词替换),不要整段重写,也不要直接删词;没有可用工具时才只报告问题。
- 不要把修改过程或审查意见写进正文。

判定输出(严格遵守):
- 全部达标:单独一行输出 PASS 或「通过」。
- 任一不达标:单独一行输出 FAIL 或「不通过」,并用一句话指出主要问题(如:字数不足 / 未答疑问 / 视角漂移 / 结尾截断 / 状态未更新 / 非法标签 / 人设冲突),供修订参考。
- 判定词只能单独成行(PASS / 通过 / FAIL / 不通过),否则视为无效判定。"#;

/// 旧版内置反思提示词(v1,RPFLOW-1 之前的默认文本,2026-10-08 前的出厂值)。
///
/// 仅用于**升级迁移**:存量 settings.json 里逐字等于旧默认(或其文学版)的文本,
/// 在 load / 设置写入期被重物化为新版默认(见 `rehydrate_default_reflect_prompt`);
/// 用户自定义文本逐字优先,不经过本迁移。文本不得修改——它是迁移判据本身。
pub const LEGACY_REFLECT_PROMPT_V1: &str = r#"你是 Kedai 的草稿质量检查员。你会收到 [用户输入] 与 [模型草稿] 两部分,请只判定草稿是否合格,不要修改或重写草稿。

按以下标准逐项检查:
1. 需求符合度:草稿是否服从用户提出的字数(如1200字)、风格、视角、情节走向要求;用户提问是否被正面回答,未回答即不合格。
2. 人设与世界观:是否与角色设定、世界书内容一致,有无明显冲突或臆造事实。
3. 输出纪律:是否遵循提示词要求的视角(用户指定视角时按要求叙述,未指定时默认角色视角);有无旁白标题、「以上是回复」「作为AI」等元文本;有无除 <UpdateVariable> 外的自定义 XML/HTML 标签;是否包含反思或推理过程本身。
4. 完整性:草稿是否被截断(结尾半句、段落不完整);若上下文存在「当前状态」且状态发生变化,是否已输出格式正确的 <UpdateVariable> 块(<UpdateVariable><JSONPatch>[JSON 数组]</JSONPatch></UpdateVariable>);状态无变化时是否画蛇添足输出空块。
5. 语言质量:有无明显语病、错别字、前后矛盾。

判定输出(严格遵守):
- 不要让正文出现草稿。
- 全部达标:第一行输出 PASS 或「通过」。
- 任一不达标:第一行输出 FAIL 或「不通过」,第二行起用一句话指出主要问题(如:字数不足 / 未答疑问 / 视角漂移 / 结尾截断 / 状态未更新 / 非法标签 / 人设冲突),供修订参考。
- 第一行只能是 PASS / 通过 / FAIL / 不通过 之一,否则视为无效判定。"#;

/// 文学能力包的「反思追加检查项」段(LIT-4,2026-10-06)。
///
/// **单一出处**:只被 [`default_literary_reflect_prompt`] 引用,不内嵌进现行反射提示词。
/// 以**追加块**形态拼在现行文本之后(与 LIT-2 的缺省词增强同款),故现行文本逐字节成为前缀
/// ——「开关关逐字等同」由前缀保证。**判定协议不得改动**:判定标记(PASS / 通过 / FAIL /
/// 不通过)与「不整段重写」是解析契约,故本段末尾重申协议——追加检查项不得稀释「输出协议
/// 在末尾」的模型注意力位置。
///
/// **2026-10-09 修复批次**:收尾句曾逐字照抄 v1 默认词的「只判定不重写」,而 RPFLOW-1
/// 已把现行默认词改成「优先用工具做最小必要的定点修改」——文学包用户每轮反思都吃到
/// 两组互斥纪律,且旧句恰在 system 末尾(注意力最强位)。收尾句现与现行版同口径
/// (工具优先 + 判定词单独成行)。**再改本段时**:先把当前文本冻结成新的 legacy 常量
/// (见 [`LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1`] 的做法)再接迁移判据,
/// 否则存量安装匹配不上、永远停在旧文本上。
/// 文本必须同轮恒定(无时间戳/随机序),保前缀缓存假设;不写 `{{...}}` 宏。
pub const LITERARY_REFLECT_ENHANCEMENT: &str = "\
【文学维度追加检查】
在上述五组标准之外,以下四项同样计入判定(问题标签:文风漂移 / 复读 / 代答 / 时间线矛盾):
6. 文风漂移:词汇、句式、人称与叙述距离是否与上文不一致(含突然的书面化 / 口语化、人称跳换、时态漂移)。
7. 复读:开头、结尾、比喻与场景调度是否与上一轮或上文雷同;有无复述已写过的情节。
8. 代答:是否替用户角色说话、代其做决定或推进其主观行动。
9. 时间线矛盾:是否与前文已发生的事件、时间顺序或已确立的事实冲突。
判定协议不变:发现问题同样优先用工具做最小必要的定点修改(不整段重写、不直接删词);
判定词单独成行输出 PASS / 通过 / FAIL / 不通过,不达标时用一句话指出主要问题(可用上述新增标签)。";

/// 旧版文学反思增强段(v1,2026-10-09 修复批次之前的文本)。
///
/// 仅用于**升级迁移判据**:存量 settings.json 里由「旧版默认词 + 本段」拼成的文学版反思
/// 提示词,靠本常量逐字识别后重物化为新版(见 [`RuntimeSettings::rehydrate_default_reflect_prompt`])。
/// 与 [`LEGACY_REFLECT_PROMPT_V1`] 同款纪律:**文本不得修改**——它是迁移判据本身;
/// 若直接引用现行 [`LITERARY_REFLECT_ENHANCEMENT`],本段一改,存量文学版就再也匹配不上,
/// 升级后永远停留在自相矛盾的旧文本上。
pub const LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1: &str = "\
【文学维度追加检查】
在上述五组标准之外,以下四项同样计入判定(问题标签:文风漂移 / 复读 / 代答 / 时间线矛盾):
6. 文风漂移:词汇、句式、人称与叙述距离是否与上文不一致(含突然的书面化 / 口语化、人称跳换、时态漂移)。
7. 复读:开头、结尾、比喻与场景调度是否与上一轮或上文雷同;有无复述已写过的情节。
8. 代答:是否替用户角色说话、代其做决定或推进其主观行动。
9. 时间线矛盾:是否与前文已发生的事件、时间顺序或已确立的事实冲突。
判定协议不变:第一行只能是 PASS / 通过 / FAIL / 不通过 之一,第二行起用一句话指出主要问题(可用新增标签),只判定不重写。";

/// 角色扮演反思提示词的文学版(LIT-4):现行反思提示词 + [`LITERARY_REFLECT_ENHANCEMENT`]。
/// 只在**缺省值**路径生效——用户保存过自定义文本时逐字优先(调用方判断,见
/// [`RuntimeSettings::reflect_default_prompt`])。
pub fn default_literary_reflect_prompt() -> String {
    format!(
        "{}\n\n{}",
        default_reflect_prompt(),
        LITERARY_REFLECT_ENHANCEMENT
    )
}

impl RuntimeSettings {
    /// 仅用于本次生成和预览，绝不持久化。保留用户自己的模板及独立变量设置。
    pub fn into_tavern_request(mut self) -> Self {
        // 旧的出厂模板仅在本次使用时解析。自定义正文、留白和存盘文本原封不动。
        self.literary_bundle_enabled = false;
        if self.agent_system_prompt.0.trim().is_empty() {
            self.agent_system_prompt = RoleplayPromptConfig(default_roleplay_agent_prompt());
        } else {
            self.rehydrate_default_roleplay_prompt();
        }
        self.rehydrate_default_reflect_prompt();
        self.preset_tail_prompt.clear();
        self.reflect_advice_prompt.clear();
        self
    }

    /// 供历史出厂文本识别使用。正在运行的酒馆只选择普通模板。
    pub fn roleplay_default_prompt(&self) -> String {
        if self.literary_bundle_enabled {
            default_literary_roleplay_agent_prompt()
        } else {
            default_roleplay_agent_prompt()
        }
    }

    /// 旧版反思文本识别。空字符串仍表示关闭。
    pub fn reflect_default_prompt(&self) -> String {
        if self.literary_bundle_enabled {
            default_literary_reflect_prompt()
        } else {
            default_reflect_prompt()
        }
    }

    /// 仅在临时请求中解析已知的出厂默认值，其他文本逐字保留。
    pub fn rehydrate_default_reflect_prompt(&mut self) {
        // RPFLOW-1 + 2026-10-09 修复批次 + POV-1:凡「逐字等于任一历史内置默认」者视为未自定义,
        // 升级后重物化为当前默认——否则存量安装会因文本变了却逐字不等而永远停留在
        // 旧文本上(v1 的「只判定不重写」,旧文学段末尾的同一句,以及 v2 的「未指定时默认角色视角」)。
        // 判据文本一律用**冻结**常量(见各 legacy 常量的「不得修改」注释):
        //   ① v1 默认词(开关关)
        //   ② v1 默认词 + v1 文学增强段(文学包用户的出厂文本)
        //   ③ v2 默认词(RPFLOW-1 出厂文本;开关关)
        //   ④ v2 默认词 + v1 文学增强段(修复批次之前的文学包出厂文本)
        //   ⑤ v2 默认词 + 现行文学增强段(POV-1 之前的文学包出厂文本)
        // 现行两版(开关关 / 开)由上方两个函数现算,不冻结。
        let legacy_literary_v1 = format!(
            "{}\n\n{}",
            LEGACY_REFLECT_PROMPT_V1, LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1
        );
        let legacy_v2_literary_v1 = format!(
            "{}\n\n{}",
            LEGACY_REFLECT_PROMPT_V2, LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1
        );
        let legacy_v2_literary_current = format!(
            "{}\n\n{}",
            LEGACY_REFLECT_PROMPT_V2, LITERARY_REFLECT_ENHANCEMENT
        );
        if self.reflect_prompt == default_reflect_prompt()
            || self.reflect_prompt == default_literary_reflect_prompt()
            || self.reflect_prompt == LEGACY_REFLECT_PROMPT_V1
            || self.reflect_prompt == legacy_literary_v1
            || self.reflect_prompt == LEGACY_REFLECT_PROMPT_V2
            || self.reflect_prompt == legacy_v2_literary_v1
            || self.reflect_prompt == legacy_v2_literary_current
        {
            self.reflect_prompt = self.reflect_default_prompt();
        }
    }

    /// 历史出厂模板含重复的世界书标题。只在请求副本中解析该模板。
    pub fn rehydrate_default_roleplay_prompt(&mut self) {
        if is_builtin_or_legacy_roleplay_prompt(&self.agent_system_prompt.0) {
            self.agent_system_prompt = RoleplayPromptConfig(self.roleplay_default_prompt());
        }
    }

    /// 引擎内置兜底模板(用户**清空**提示词框时的分段兜底)的文学增强段(LIT-2):
    /// 开关开 → Some(段文本),否则 None。由装配层(`messages/context.rs`)取本值经参数
    /// 传给 build 层——build 层保持无设置依赖(测试可直接注入字面文本)。
    pub fn literary_rp_enhancement(&self) -> Option<&'static str> {
        self.literary_bundle_enabled
            .then_some(LITERARY_RP_ENHANCEMENT)
    }

    /// 位置 4(系统尾)文学增强段(LIT-3):开关开 → Some(段文本),否则 None。
    /// 计入 `protected_tail`(不可被裁)、不经 untrusted 包裹(强制语气)。
    pub fn literary_system_tail(&self) -> Option<&'static str> {
        self.literary_bundle_enabled.then_some(LITERARY_TAIL)
    }

    /// 位置 0(最新消息尾)Author's Note 段(LIT-3):开关开 → Some(段文本),否则 None。
    /// 不计 `protected_tail`;拼装侧按 `untrusted_boundary("literary_note", …)` 包裹使用。
    pub fn literary_user_note(&self) -> Option<&'static str> {
        self.literary_bundle_enabled.then_some(LITERARY_NOTE)
    }

    /// 位置 0(最新消息尾)**文风素材段**(LIT-6):开关开且预设键命中清单 → Some(段文本),
    /// 否则 None——**缺省空串与未知键都不注入**(未知键在 API 层 400、load 层归一化为空,
    /// 故运行期不会有第三种状态)。与 AN 段同处位置 0,拼装顺序钉死
    /// 「激发 → 反思建议 → 文风 → AN → 预设尾部」(见 `agents/engine/messages/build.rs`)。
    pub fn literary_style_note(&self) -> Option<&'static str> {
        if !self.literary_bundle_enabled {
            return None;
        }
        literary_style_text(&self.literary_style_preset)
    }

    /// 从环境配置构建默认设置
    pub fn from_config(cfg: &AppConfig) -> Self {
        let mut s = RuntimeSettings {
            openai_base_url: cfg.openai_base_url.clone(),
            openai_api_key: cfg.openai_api_key.clone(),
            model: cfg.openai_model.clone(),
            connections: Vec::new(),
            active_connection_id: None,
            default_temperature: cfg.default_temperature,
            default_top_p: cfg.default_top_p,
            default_max_tokens: cfg.default_max_tokens,
            max_context_tokens: cfg.default_max_context_tokens,
            // 缺省词经唯一判据入口物化(此处开关必为 false = 现行版;文学版由 load 回填
            // 路径按用户已保存的开关值生效——出口唯一,杜绝第三份副本)
            agent_system_prompt: RoleplayPromptConfig(String::new()),
            mvu_vars_position: "user_tail".to_string(),
            mvu_temperature: None,
            mvu_model: None,
            // 反思提示词占位(空串):函数尾经唯一判据入口物化——LIT-4 起该判据随文学包开关
            // 分化,故不在结构体字面量里直调文本函数(避免绕过判据入口生成第三份副本)
            reflect_prompt: String::new(),
            preset_tail_prompt: String::new(),
            preset_tail_role: "user".to_string(),
            reflect_advice_prompt: String::new(),
            reflect_advice_role: "user".to_string(),
            max_tool_rounds: default_max_tool_rounds(),
            tool_history_keep_rounds: default_tool_history_keep_rounds(),
            tool_history_budget_tokens: default_tool_history_budget_tokens(),
            session_token_budget: default_session_token_budget(),
            session_budget_action: default_session_budget_action(),
            loop_guard_semantic_window: default_loop_guard_semantic_window(),
            loop_guard_semantic_min_calls: default_loop_guard_semantic_min_calls(),
            loop_guard_semantic_max_distinct: default_loop_guard_semantic_max_distinct(),
            render_html: true,
            compaction_mode: default_compaction_mode(),
            compaction_threshold: default_compaction_threshold(),
            compaction_keep_recent: default_compaction_keep_recent(),
            compaction_snip_bytes: default_compaction_snip_bytes(),
            llm_request_log: false,
            memory_distill_enabled: false,
            memory_inject_limit: default_memory_inject_limit(),
            worldbook_sync_character_enabled: default_worldbook_sync_character_enabled(),
            worldbook_sync_global_enabled: false,
            memory_inject_char_budget: default_memory_inject_char_budget(),
            memory_max_entries: default_memory_max_entries(),
            embedding_enabled: false,
            embedding_base_url: String::new(),
            embedding_api_key: String::new(),
            embedding_model: String::new(),
            embedding_dim: 0,
            undo_enabled: default_undo_enabled(),
            emit_reasoning: default_emit_reasoning(),
            literary_bundle_enabled: false,
            literary_style_preset: String::new(),
            literary_recommend_preset: String::new(),
            literary_recommend_snapshot: None,
        };
        // 多套连接:新装(无 settings.json)也要有一条默认连接——本批次之后 connections 是真源,
        // 不播种则设置页与 API 会拿到空列表。内容与扁平字段一致,故与播种前行为等价;
        // 这里不调 normalize_connections:避免把 .env 里未规范化的地址在启动时就改写。
        s.seed_connections_from_flat();
        // 角色扮演缺省词物化(经唯一判据入口;from_config 场景开关恒 false → 现行版)
        s.agent_system_prompt = RoleplayPromptConfig(s.roleplay_default_prompt());
        // 反思提示词缺省物化(同一口径;LIT-4 起判据入口随开关分化,此处恒为现行版)
        s.reflect_prompt = s.reflect_default_prompt();
        s
    }
}
