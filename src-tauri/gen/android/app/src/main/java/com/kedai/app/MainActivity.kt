package com.kedai.app

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.annotation.Keep
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.lang.ref.WeakReference
import java.util.Locale

/**
 * Kedai 主 Activity（真全面屏 Edge-to-Edge 沉浸式适配）。
 *
 * 内容直接铺满物理屏幕（穿透状态栏与底部手势条，对标微信/QQ 观感）：
 *   1) 系统状态栏与导航栏全部设为全透明并关闭系统半透明遮罩；
 *   2) 不再对 android.R.id.content 施加顶部/底部系统栏 padding（根除上下死色条），
 *      仅在软键盘（IME）弹出时将 ime.bottom 作为底部 padding 顶起输入区；
 *   3) 实时把系统测得的精确安全区（按屏幕 density 换算为 CSS px）注入 WebView CSS 变量
 *      `--kd-safe-top` / `--kd-safe-bottom` 及 `kd-ime-open` 类，同时暴露同步 JS 桥
 *      `window.KedaiSystemBars` 供首帧无竞态读取与同步状态栏深浅图标色。
 */
class MainActivity : TauriActivity() {
  @Volatile private var safeTopCss: Float = 0f
  @Volatile private var safeBottomCss: Float = 0f
  @Volatile private var imeOpen: Boolean = false
  @Volatile private var webViewRef: WeakReference<WebView>? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

    // 注入应用上下文,供 KedaiNative(jni_bridge 反射调用)启动服务/发起 Intent
    KedaiNative.attach(this)
    requestNotificationPermissionIfNeeded()

    // 真 Edge-to-Edge：WebView 完整穿透到状态栏与底部手势条之下
    WindowCompat.setDecorFitsSystemWindows(window, false)
    @Suppress("DEPRECATION")
    window.statusBarColor = Color.TRANSPARENT
    @Suppress("DEPRECATION")
    window.navigationBarColor = Color.TRANSPARENT
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isNavigationBarContrastEnforced = false
      window.isStatusBarContrastEnforced = false
    }
    // 默认先按浅底深图标初始化，前端首帧(theme-boot.js / theme.ts)会立即按用户主题精确校正
    applySystemBarAppearance(isDark = false)

    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
      val cutout = insets.getInsets(WindowInsetsCompat.Type.displayCutout())
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      val density = resources.displayMetrics.density.coerceAtLeast(1f)

      val topPx = maxOf(bars.top, cutout.top)
      val bottomBarPx = maxOf(bars.bottom, cutout.bottom)
      val keyboardVisible = insets.isVisible(WindowInsetsCompat.Type.ime()) && ime.bottom > (80 * density).toInt()

      // 仅软键盘弹出时垫高底部，保证系统栏永远无缝融合；收起键盘后立即恢复 0 padding
      view.setPadding(0, 0, 0, if (keyboardVisible) ime.bottom else 0)

      safeTopCss = topPx / density
      safeBottomCss = if (keyboardVisible) 0f else bottomBarPx / density
      imeOpen = keyboardVisible

      pushInsetsToWebView()
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(content)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webViewRef = WeakReference(webView)
    webView.addJavascriptInterface(SystemBarsBridge(), "KedaiSystemBars")
    pushInsetsToWebView()
  }

  private fun applySystemBarAppearance(isDark: Boolean) {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = !isDark
    controller.isAppearanceLightNavigationBars = !isDark
  }

  private fun pushInsetsToWebView() {
    val wv = webViewRef?.get() ?: return
    val top = String.format(Locale.US, "%.2f", safeTopCss)
    val bottom = String.format(Locale.US, "%.2f", safeBottomCss)
    val imeFlag = if (imeOpen) "true" else "false"
    val js = "(function(){var r=document.documentElement;if(!r)return;" +
      "r.style.setProperty('--kd-safe-top','${top}px');" +
      "r.style.setProperty('--kd-safe-bottom','${bottom}px');" +
      "r.classList.toggle('kd-ime-open',$imeFlag);})();"
    wv.post {
      try {
        wv.evaluateJavascript(js, null)
      } catch (_: Throwable) {
        // WebView 销毁或未就绪时静默忽略
      }
    }
  }

  /** 前端首帧同步读取安全区 & 动态切换状态栏/导航栏图标明暗 */
  @Keep
  inner class SystemBarsBridge {
    @JavascriptInterface
    fun getInsetsJson(): String {
      val top = String.format(Locale.US, "%.2f", safeTopCss)
      val bottom = String.format(Locale.US, "%.2f", safeBottomCss)
      return "{\"top\":$top,\"bottom\":$bottom,\"imeOpen\":$imeOpen}"
    }

    @JavascriptInterface
    fun setDarkTheme(isDark: Boolean) {
      runOnUiThread {
        applySystemBarAppearance(isDark)
      }
    }
  }

  /** Android 13+ 申请通知权限(前台服务通知可见所需);拒绝不影响保活功能本身 */
  private fun requestNotificationPermissionIfNeeded() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val granted = ContextCompat.checkSelfPermission(
      this,
      Manifest.permission.POST_NOTIFICATIONS,
    ) == PackageManager.PERMISSION_GRANTED
    if (!granted) {
      requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIFICATIONS)
    }
  }

  companion object {
    private const val REQ_NOTIFICATIONS = 0x4B01
  }
}
