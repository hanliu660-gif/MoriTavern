import { webview } from '@kit.ArkWeb';
import { picker } from '@kit.CoreFileKit';
import { common } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import { BusinessError } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

const LOG_DOMAIN = 0x4D54;
const LOG_TAG = 'MoriTavernWeb';
const SPLASH_BG = '#F4EBD8';
const INK_PRIMARY = '#3A2F26';
const INK_SECONDARY = '#6E5E4F';
const ACCENT_GREEN = '#5C7A58';

const THEME_SYNC_SCRIPT: string = `
(function () {
  if (window.__moriOhosThemeWired) {
    if (typeof window.__moriOhosPushBar === 'function') window.__moriOhosPushBar();
    return;
  }
  window.__moriOhosThemeWired = true;
  function normalizeHex(raw) {
    var s = String(raw || '').trim();
    if (/^#[0-9a-f]{6}$/i.test(s)) return s.toUpperCase();
    if (/^#[0-9a-f]{3}$/i.test(s)) {
      return ('#' + s[1] + s[1] + s[2] + s[2] + s[3] + s[3]).toUpperCase();
    }
    var m = s.match(/rgba?\\(\\s*(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)(?:\\s*,\\s*([\\d.]+))?/i);
    if (!m) return null;
    if (m[4] !== undefined && parseFloat(m[4]) === 0) return null;
    var r = Math.min(255, parseInt(m[1], 10));
    var g = Math.min(255, parseInt(m[2], 10));
    var b = Math.min(255, parseInt(m[3], 10));
    return '#' + [r, g, b].map(function (v) { return v.toString(16).padStart(2, '0'); }).join('').toUpperCase();
  }
  function pushBar() {
    try {
      if (!window.__moriOhosBar || typeof window.__moriOhosBar.syncSystemBar !== 'function') return;
      var root = document.documentElement;
      var isDark = root.getAttribute('data-theme') === 'dark';
      var cs = getComputedStyle(root);
      var hex = normalizeHex(cs.getPropertyValue('--sv-surface'))
        || normalizeHex(cs.getPropertyValue('--sv-surface-elevated'))
        || (isDark ? '#1C1611' : '#F4EBD8');
      window.__moriOhosBar.syncSystemBar(hex, isDark);
    } catch (_) {}
  }
  window.__moriOhosPushBar = pushBar;
  var obs = new MutationObserver(function () { setTimeout(pushBar, 30); });
  obs.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme', 'data-palette', 'style'] });
  if (document.body) {
    obs.observe(document.body, { attributes: true, attributeFilter: ['class', 'data-theme', 'data-palette', 'style'] });
  }
  pushBar();
  setTimeout(pushBar, 300);
})();
`;

class MoriSystemBarBridge {
  private hostContext: common.UIAbilityContext | null = null;
  private lastKey: string = '';

  bindContext(ctx: common.UIAbilityContext | null): void {
    this.hostContext = ctx;
  }

  syncSystemBar(bgColor: string, isDark: boolean): void {
    if (!this.hostContext || !/^#[0-9A-Fa-f]{6}$/.test(bgColor)) {
      return;
    }
    const key: string = `${bgColor}:${isDark ? '1' : '0'}`;
    if (key === this.lastKey) {
      return;
    }
    this.lastKey = key;
    const fgColor: string = isDark ? '#F1E6D2' : '#2B1E12';
    window.getLastWindow(this.hostContext).then((win: window.Window) => {
      try {
        win.setWindowBackgroundColor(bgColor);
      } catch (_) {}
      win.setWindowSystemBarProperties({
        statusBarColor: bgColor,
        navigationBarColor: bgColor,
        statusBarContentColor: fgColor,
        navigationBarContentColor: fgColor
      }).catch((err: BusinessError) => {
        hilog.warn(LOG_DOMAIN, LOG_TAG, 'setWindowSystemBarProperties failed: %{public}s', err.message);
      });
    }).catch((err: BusinessError) => {
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'getLastWindow failed: %{public}s', err.message);
    });
  }
}

@Entry
@Component
struct Index {
  @StorageLink('moriServerUrl') serverUrl: string = '';
  @StorageLink('moriServerError') serverError: string = '';
  @State isPageLoaded: boolean = false;
  @State loadError: string = '';

  private controller: webview.WebviewController = new webview.WebviewController();
  private barBridge: MoriSystemBarBridge = new MoriSystemBarBridge();

  private resolveHostContext(): common.UIAbilityContext | null {
    try {
      const ctx = this.getUIContext().getHostContext();
      if (ctx) {
        return ctx as common.UIAbilityContext;
      }
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'resolveHostContext failed: %{public}s', message);
    }
    return null;
  }

  aboutToAppear(): void {
    this.barBridge.bindContext(this.resolveHostContext());
  }

  onBackPress(): boolean {
    try {
      if (this.serverUrl.length > 0 && this.controller.accessBackward()) {
        this.controller.backward();
        return true;
      }
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'onBackPress check failed: %{public}s', message);
    }
    return false;
  }

  private getActiveError(): string {
    if (this.serverError.length > 0) {
      return this.serverError;
    }
    return this.loadError;
  }

  private retryLoad(): void {
    if (this.serverUrl.length === 0) {
      return;
    }
    this.loadError = '';
    this.isPageLoaded = false;
    try {
      this.controller.loadUrl(this.serverUrl);
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      this.loadError = `重新加载页面失败：${message}`;
      hilog.error(LOG_DOMAIN, LOG_TAG, 'retryLoad failed: %{public}s', message);
    }
  }

  private injectThemeSync(): void {
    this.barBridge.bindContext(this.resolveHostContext());
    try {
      this.controller.runJavaScript(THEME_SYNC_SCRIPT).catch((err: BusinessError) => {
        hilog.warn(LOG_DOMAIN, LOG_TAG, 'injectThemeSync error: %{public}s', err.message);
      });
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'injectThemeSync exception: %{public}s', message);
    }
  }

  build() {
    Stack({ alignContent: Alignment.Center }) {
      if (this.serverUrl.length > 0 && this.serverError.length === 0) {
        Web({ src: this.serverUrl, controller: this.controller })
          .width('100%')
          .height('100%')
          .backgroundColor(SPLASH_BG)
          .javaScriptAccess(true)
          .domStorageAccess(true)
          .fileAccess(true)
          .databaseAccess(true)
          .mixedMode(MixedMode.All)
          .javaScriptProxy({
            object: this.barBridge,
            name: '__moriOhosBar',
            methodList: ['syncSystemBar'],
            controller: this.controller
          })
          .onPageBegin(() => {
            this.loadError = '';
          })
          .onPageEnd(() => {
            this.isPageLoaded = true;
            this.injectThemeSync();
          })
          .onErrorReceive((event) => {
            if (!event || !event.request.isMainFrame()) {
              return;
            }
            const code: number = event.error.getErrorCode();
            const info: string = event.error.getErrorInfo();
            this.loadError = `页面加载失败 (${code}): ${info}`;
            hilog.error(LOG_DOMAIN, LOG_TAG, 'ArkWeb main frame error: %{public}s', this.loadError);
          })
          .onShowFileSelector((event) => {
            if (!event) {
              return false;
            }
            try {
              const context = this.resolveHostContext();
              if (!context) {
                event.result.handleFileList([]);
                return true;
              }
              const options = new picker.DocumentSelectOptions();
              const isMultiple: boolean =
                event.fileSelector.getMode() === FileSelectorMode.FileOpenMultipleMode;
              options.maxSelectNumber = isMultiple ? 20 : 1;
              // Leave fileSuffixFilters unset so custom extensions such as .charx, .png,
              // .json, and .zip remain freely selectable from the system file picker.
              const documentPicker = new picker.DocumentViewPicker(context);
              documentPicker.select(options)
                .then((uris: Array<string>) => {
                  if (uris && uris.length > 0) {
                    event.result.handleFileList(uris);
                  } else {
                    event.result.handleFileList([]);
                  }
                })
                .catch((err: BusinessError) => {
                  hilog.error(
                    LOG_DOMAIN,
                    LOG_TAG,
                    'DocumentViewPicker failed: code=%{public}d, message=%{public}s',
                    err.code,
                    err.message
                  );
                  event.result.handleFileList([]);
                });
              return true;
            } catch (err) {
              const message: string = err instanceof Error ? err.message : String(err);
              hilog.error(LOG_DOMAIN, LOG_TAG, 'onShowFileSelector exception: %{public}s', message);
              event.result.handleFileList([]);
              return true;
            }
          })
      }

      if (this.getActiveError().length > 0) {
        Column({ space: 14 }) {
          Text('MoriTavern')
            .fontSize(26)
            .fontWeight(FontWeight.Bold)
            .fontColor(INK_PRIMARY)

          Text('本地服务未能正常启动')
            .fontSize(16)
            .fontWeight(FontWeight.Medium)
            .fontColor(INK_PRIMARY)

          Text(this.getActiveError())
            .fontSize(13)
            .fontColor(INK_SECONDARY)
            .textAlign(TextAlign.Center)
            .maxLines(8)
            .padding({ left: 24, right: 24 })

          if (this.serverUrl.length > 0 && this.serverError.length === 0) {
            Button('重试加载')
              .type(ButtonType.Capsule)
              .backgroundColor(ACCENT_GREEN)
              .fontColor('#FFFFFF')
              .margin({ top: 8 })
              .onClick(() => {
                this.retryLoad();
              })
          }
        }
        .width('100%')
        .height('100%')
        .justifyContent(FlexAlign.Center)
        .alignItems(HorizontalAlign.Center)
        .backgroundColor(SPLASH_BG)
      } else if (!this.isPageLoaded) {
        Column({ space: 12 }) {
          Image($r('app.media.icon'))
            .width(72)
            .height(72)
            .borderRadius(16)

          Text('MoriTavern')
            .fontSize(24)
            .fontWeight(FontWeight.Bold)
            .fontColor(INK_PRIMARY)

          Text('森屿酒馆 · 正在唤醒本地服务…')
            .fontSize(13)
            .fontColor(INK_SECONDARY)

          LoadingProgress()
            .width(36)
            .height(36)
            .color(ACCENT_GREEN)
            .margin({ top: 8 })
        }
        .width('100%')
        .height('100%')
        .justifyContent(FlexAlign.Center)
        .alignItems(HorizontalAlign.Center)
        .backgroundColor(SPLASH_BG)
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor(SPLASH_BG)
  }
}
