// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import ReaderText from './ReaderText.vue';
import { stripProtocolBlocks } from '../../utils/messageText';
import { interrupted, messageImages, swipePosition, swipeTotal, truncated } from '../../composables/messageMetadata';
import { canRegenerate, speakerFor } from './reading';

describe('体验版阅读页', () => {
  it('开场没有上一条用户消息，不提供会删后文的重新生成', () => {
    const history = [{id: 1, role:'assistant'}, {id: 2, role:'user'}, {id: 3, role:'assistant'}];
    expect(canRegenerate(history, 1)).toBe(false);
    expect(canRegenerate(history, 2)).toBe(false);
    expect(canRegenerate(history, 3)).toBe(true);
    expect(canRegenerate(history, 9)).toBe(false);
  });
  it('按群成员署名，单人消息沿用主角色', () => {
    expect(speakerFor({speaker_name:'同伴', speaker_avatar:'a b.png'}, '主角', '')).toMatchObject({name:'同伴',avatarUrl:'/api/avatars/a%20b.png'});
    expect(speakerFor({}, '主角', '/a')).toMatchObject({name:'主角',avatarUrl:'/a'});
  });
  it('普通叙述、空行和对白保留原版结构', () => {
    const w = mount(ReaderText, { props: {text:'叙述\n\n「对白」', mine:false} });
    expect(w.findAll('.prose > div')).toHaveLength(3);
    expect(w.get('.prose .line').text()).toBe('「对白」');
    expect(w.find('br').exists()).toBe(true);
  });
  it('支持常见排版，原始标签和资源保持隔离', () => {
    const w = mount(ReaderText,{props:{text:'**重点**\n\n- 一\n- 二\n\n<script>123</script>\n![外图](https://example.invalid/p.png)', mine:false}});
    expect(w.get('strong').text()).toBe('重点');
    expect(w.findAll('li')).toHaveLength(2);
    expect(w.find('script,img,iframe').exists()).toBe(false);
  });
});

it('导入角色改变列表顺序后，示例会话仍显示其原始章节插画', async () => {
  const { sceneFor } = await import('./reading');
  const places = { first: '港', second: '站', third: '海' };
  expect(sceneFor(places,'first',1)).toBe('home');
  expect(sceneFor(places,'second',2)).toBe('station');
  expect(sceneFor(places,'third',3)).toBe('voyage');
  expect(sceneFor(places,'new',4)).toBe('station');
});

it('阅读中仅提示当前待处理的工具授权，已完成、已拒绝的调用不再提示', async () => {
  const { waitingForAuthorization } = await import('./reading');
  const pending = { status:'authorization_required', runId:'run', callId:'call' };
  expect(waitingForAuthorization([pending])).toBe(true);
  expect(waitingForAuthorization([pending], null)).toBe(false);
  expect(waitingForAuthorization([{ ...pending, answered: true }], 'a')).toBe(false);
  expect(waitingForAuthorization([{ ...pending, sessionId: 'b' }], 'a')).toBe(false);
  expect(waitingForAuthorization([{ ...pending, sessionId: 'a' }], 'a')).toBe(true);
  expect(waitingForAuthorization([])).toBe(false);
  expect(waitingForAuthorization([{ ...pending, status:'done' }])).toBe(false);
  expect(waitingForAuthorization([{ ...pending, status:'denied' }])).toBe(false);
  expect(waitingForAuthorization([{status:'authorization_required'}])).toBe(false);
});

it('普通阅读单独读取配图、版本和消息状态，仍隐藏变量协议正文', () => {
  const extra = {
    interrupted:true, truncated:true, swipe_id:1, swipes:['甲','乙'],
    image_refs:[null,{id:''},{id:'a',name:'蓝鸟'}],
  };
  expect(interrupted({extra})).toBe(true);
  expect(truncated({extra})).toBe(true);
  expect(swipePosition({extra})).toBe(2);
  expect(swipeTotal({extra})).toBe(2);
  expect(messageImages({id:1, extra, role:'assistant', content:''})).toEqual([{id:'a',name:'蓝鸟'}]);
  const source = '<status_current_variable>海边</status_current_variable><UpdateVariable>内部</UpdateVariable>';
  expect(stripProtocolBlocks(source).trim()).toBe('海边');
  const reader = mount(ReaderText, {props:{text:source, mine:false}});
  expect(reader.text()).toBe('海边');
  reader.unmount();
});
