import type { ImageGenConfig } from './imageGen';

/** 每次返回独立的完整配置，保存和改动草稿的测试互不影响。 */
export function imageGenFixture(): ImageGenConfig {
  return {
    version: 1, enabled: true, active_profile_id: 'demo',
    profiles: [{
      id: 'demo', name: '示例引擎', provider: 'openai_compat', model: 'example',
      base_url: '', api_key: '', has_api_key: false,
      width: 512, height: 768, steps: 24, cfg_scale: 5, sampler: '', scheduler: '',
      openai_fallback_chat: false, openai_use_edits_with_refs: false, timeout_secs: 90,
      gemini_image_size: '', nai_version: '', nai_smea: false, nai_smea_dyn: false,
      nai_quality_toggle: false, nai_uc_preset: 0, nai_cfg_rescale: 0,
      sd_enable_hr: false, sd_hr_scale: 1, sd_hr_upscaler: '', sd_denoising_strength: 0.5,
      comfy_workflow_id: '', extra: {},
    }],
    director: {
      enabled: false, auto_after_reply: false, connection_id: '', model_override: '',
      use_tool_call_wrap: false, target_dialect: 'auto', max_images_per_turn: 1,
      system_prompt_override: '',
    },
    display: {
      default_aspect: '2:3', confirm_anlas_spend: true, layout: 'inline', output_format: 'png',
      jpeg_quality: 95, max_concurrency: 1, privacy_blur_default: false, show_caption: true,
    },
    routing: { enabled: false, sfw_profile_id: '', nsfw_profile_id: '', nsfw_keywords: '' },
    tag_rules: {
      parse_images_tag: true, parse_illust_tag: false, parse_starlight_tag: false,
      custom_regex: '', strip_from_context: true, auto_generate_inline_tags: false,
    },
    character_dna: [], style_presets: [], active_style_id: null,
    nai_references: [], nai_vibes: [], active_vibe_group_id: null, comfy_workflows: [],
  };
}
