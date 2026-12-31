// 资源按清单中的包内路径引用，纸纹可平铺，枝叶用于页角。
const paper = mori.media.asset('assets/grain.png');
const sprig = mori.media.asset('assets/sprig.png');

mori.theme.apply({
  font: 'serif',
  radius: 12,
  light: {
    background: '#E9EFDF', surface: '#FAFBF2', text: '#203837',
    accent: '#316752', button: '#27594F', buttonText: '#FCFFF5',
    image: paper, decoration: sprig
  },
  dark: {
    background: '#102426', surface: '#193334', text: '#E1EADC',
    accent: '#A6D9B7', button: '#AFDFBC', buttonText: '#112B22',
    image: paper, decoration: sprig
  }
});
