import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';
import moriOhos from 'libmori_ohos.so';

const LOG_DOMAIN = 0x4D54;
const LOG_TAG = 'MoriTavern';

export default class EntryAbility extends UIAbility {
  onCreate(_want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onCreate');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onWindowStageCreate');
    this.bootEmbeddedServer();

    try {
      const mainWin: window.Window = windowStage.getMainWindowSync();
      mainWin.setWindowBackgroundColor('#F4EBD8');
      mainWin.setWindowSystemBarProperties({
        statusBarColor: '#F4EBD8',
        navigationBarColor: '#F4EBD8',
        statusBarContentColor: '#2B1E12',
        navigationBarContentColor: '#2B1E12'
      }).catch((barErr: Error) => {
        hilog.warn(LOG_DOMAIN, LOG_TAG, 'Initial system bar styling failed: %{public}s', barErr.message);
      });
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      hilog.warn(LOG_DOMAIN, LOG_TAG, 'getMainWindowSync skipped: %{public}s', message);
    }

    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(
          LOG_DOMAIN,
          LOG_TAG,
          'Failed to load pages/Index: %{public}s',
          JSON.stringify(err)
        );
        return;
      }
      hilog.info(LOG_DOMAIN, LOG_TAG, 'Loaded pages/Index');
    });
  }

  private bootEmbeddedServer(): void {
    try {
      const filesDir: string = this.context.filesDir;
      const cacheDir: string = this.context.cacheDir;
      const port: number = moriOhos.startMoriServer(filesDir, cacheDir);
      const url: string = `http://127.0.0.1:${port}`;
      AppStorage.setOrCreate<string>('moriServerUrl', url);
      AppStorage.setOrCreate<string>('moriServerError', '');
      hilog.info(LOG_DOMAIN, LOG_TAG, 'MoriTavern server listening at %{public}s', url);
    } catch (err) {
      const message: string = err instanceof Error ? err.message : String(err);
      AppStorage.setOrCreate<string>('moriServerUrl', '');
      AppStorage.setOrCreate<string>('moriServerError', message);
      hilog.error(LOG_DOMAIN, LOG_TAG, 'Failed to start embedded server: %{public}s', message);
    }
  }

  onWindowStageDestroy(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onWindowStageDestroy');
  }

  onForeground(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onForeground');
  }

  onBackground(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onBackground');
  }

  onDestroy(): void {
    hilog.info(LOG_DOMAIN, LOG_TAG, 'EntryAbility onDestroy');
  }
}
