import { webview } from '@kit.ArkWeb';
import { picker } from '@kit.CoreFileKit';
import { common } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

const LOG_DOMAIN = 0x4D54;
const LOG_TAG = 'MoriTavernWeb';
const SPLASH_BG = '#F4EBD8';
const INK_PRIMARY = '#3A2F26';
const INK_SECONDARY = '#6E5E4F';
const ACCENT_GREEN = '#5C7A58';

@Entry
@Component
struct Index {
  @StorageLink('moriServerUrl') serverUrl: string = '';
  @StorageLink('moriServerError') serverError: string = '';
  @State isPageLoaded: boolean = false;
  @State loadError: string = '';

  private controller: webview.WebviewController = new webview.WebviewController();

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
          .onPageBegin(() => {
            this.loadError = '';
          })
          .onPageEnd(() => {
            this.isPageLoaded = true;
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
              const context = getContext(this) as common.UIAbilityContext;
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
