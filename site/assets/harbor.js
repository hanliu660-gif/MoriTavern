(() => {
  'use strict';
  // 试读只用这几页文字。刷新即回到起点。
  const pages = {
    shore: {
      title: '一 · 逆着潮水的船',
      text: [
        '末班渡轮开走了。林舟正要收起缆绳，一只会发光的纸船逆着潮水，慢慢抵住了你的鞋尖。',
        '船舷上有两行歪歪扭扭的字。「给十年后的我。今晚，请替我做一个决定。」',
        '那是你小时候的笔迹。林舟递过来一把旧钥匙。「还记得我们把回信藏在哪儿了吗？」'
      ],
      choices: [['去灯塔，找那只生锈的信箱', 'tower'], ['把船翻过来，看看背面', 'boat']]
    },
    tower: {
      title: '二 · 第九十一级台阶',
      text: [
        '信箱还挂在塔顶。锁一拧就开了，里面有两张旧船票，和一张用蜡笔画的海图。海图上的岛都有名字，只有最远的那一座空着。',
        '「我们那会儿吵了一整个夏天。」林舟把半截蓝蜡笔放到你手里，「你坚持要亲眼见过才能给它起名。」'
      ],
      choices: [['约林舟明早一起出海', 'sail'], ['在那座岛上画一盏灯', 'light']]
    },
    boat: {
      title: '二 · 纸上的海峡',
      text: [
        '你小心地展开纸船，折痕里藏着一张海图。你和林舟的家隔着一道细细的蓝线。背面只写了一句，「长大以后，我们还住得这么近吗？」',
        '林舟凑过来，手指隔着海峡，轻轻敲了敲你画的小门。'
      ],
      choices: [['敲两下，照小时候的暗号回答', 'knock'], ['添一座桥，把信寄回去', 'bridge']]
    },
    sail: {
      title: '尾声 · 无名岛',
      text: ['天刚亮，林舟就拎着两份热早餐来敲门。', '后来，那座岛一直没有名字。每到夏天，你们就以「再去确认一次」为由，理直气壮地给自己放一天假。']
    },
    light: {
      title: '尾声 · 两盏灯',
      text: ['蓝蜡笔落下最后一划，窗外的雾散了。很远很远的地方，亮起一颗小小的金星。', '林舟关掉塔灯，数了三秒，再打开。海的那一头，也有人这样回答。']
    },
    knock: {
      title: '尾声 · 隔壁',
      text: ['两声轻响。小时候的意思是「我在家，进来吧」。', '「那就说好了。」林舟笑着把钥匙放进你的手心，「我把隔壁的小屋租下来了。明天一起去挑窗帘吧。」']
    },
    bridge: {
      title: '尾声 · 涨潮',
      text: ['你把信折回原样，放进水里。浪花舔过纸桥，桥面上忽然多了两串湿漉漉的小脚印。', '十年前的某个夏夜，两个孩子正沿着一座崭新的桥，跑去买最后一支双棒冰棍。']
    }
  };
  const story = document.getElementById('story');
  const trigger = document.querySelector('[data-open-story]');
  const back = document.getElementById('go-back');
  const trail = ['shore'];
  const el = (tag, text) => {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
  };
  function render() {
    const page = pages[trail[trail.length - 1]];
    const heading = story.querySelector('h2');
    heading.textContent = page.title;
    story.querySelector('#prose').replaceChildren(...page.text.map(line => el('p', line)));
    const choices = story.querySelector('#choices');
    choices.replaceChildren();
    for (const [text, target] of page.choices || [['重新读一遍', 'shore']]) {
      const button = el('button', text);
      button.type = 'button';
      button.addEventListener('click', () => {
        if (target === 'shore') trail.length = 1;
        else trail.push(target);
        render();
      });
      choices.append(button);
    }
    if (!page.choices) {
      const guide = el('a', '用自己的角色卡开一篇新故事');
      guide.href = './docs/quickstart.html';
      choices.append(guide);
    }
    back.disabled = trail.length < 2;
    heading.focus({ preventScroll: true });
    story.scrollTop = 0;
  }
  trigger.hidden = typeof story.showModal !== 'function';
  trigger.addEventListener('click', () => {
    story.showModal();
    render();
  });
  back.addEventListener('click', () => {
    if (trail.length > 1) trail.pop();
    render();
  });
  document.querySelectorAll('dialog').forEach(dialog => {
    dialog.querySelector('[data-dismiss]').addEventListener('click', () => dialog.close());
    dialog.addEventListener('click', event => {
      if (event.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      if (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom) dialog.close();
    });
  });

  const devices = document.querySelector('.devices');
  const computer = document.getElementById('reader-view');
  const phone = document.getElementById('phone-view');
  const tabs = document.querySelectorAll('[data-scene]');
  const caption = document.getElementById('scene-name');
  let lastRequest = 0;
  const preload = async path => {
    const img = new Image();
    img.src = path;
    await img.decode();
    return img.src;
  };
  tabs.forEach(button => button.addEventListener('click', async () => {
    const id = button.dataset.scene;
    const name = button.textContent;
    const request = ++lastRequest;
    const mark = selected => tabs.forEach(other => other.setAttribute('aria-pressed', String(other === selected)));
    mark(button);
    devices.setAttribute('aria-busy', 'true');
    caption.textContent = name + ' · 加载中…';
    try {
      const [wide, narrow] = await Promise.all(['desktop', 'phone'].map(size => preload('./assets/' + id + '-' + size + '.webp')));
      if (request !== lastRequest) return;
      devices.closest('figure').dataset.current = id;
      computer.alt = name + '主题的电脑端阅读器';
      phone.alt = name + '主题的手机端阅读器';
      computer.src = wide;
      phone.src = narrow;
      caption.textContent = name + ' · 电脑与手机';
    } catch {
      if (request !== lastRequest) return;
      mark(document.querySelector('[data-scene="' + devices.closest('figure').dataset.current + '"]'));
      caption.textContent = '画面未加载，请重试';
    } finally {
      if (request === lastRequest) devices.removeAttribute('aria-busy');
    }
  }));

  const zoom = document.getElementById('zoom');
  for (const view of devices.querySelectorAll('button')) {
    view.addEventListener('click', () => {
      const screenshot = view.querySelector('img');
      if (!zoom.showModal) return location.assign(screenshot.src);
      const large = zoom.querySelector('img');
      large.alt = screenshot.alt;
      large.src = screenshot.src;
      zoom.showModal();
    });
  }
})();
