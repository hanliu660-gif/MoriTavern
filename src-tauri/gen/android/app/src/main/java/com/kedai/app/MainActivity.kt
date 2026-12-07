package com.kedai.app

import android.Manifest
import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.annotation.Keep
import androidx.core.content.ContextCompat
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.lang.ref.WeakReference
import java.util.Locale

/**
 * MoriTavern 主 Activity（真全面屏 Edge-to-Edge + Android 12+ 标准首屏规范）。
 *
 * 首屏丝滑衔接链路：
 *   1) onCreate 最早调用 installSplashScreen()，以「森屿木屋」羊皮纸/深胡桃底色稳住画面；
 *   2) setKeepOnScreenCondition 保持系统开屏，直到 WebView 绘制出匹配主题的 HTML 首帧并回调
 *      `KedaiSystemBars.notifyFirstFrameReady()`（带 2.6s 兜底超时防死等）；
 *   3) WebView 创建即预设同色背景（根除 about:blank 白闪），并在系统开屏 180ms 平滑淡出时无缝过渡。
 */
class MainActivity : TauriActivity() {
  @Volatile private var safeTopCss: Float = 0f
  @Volatile private var safeBottomCss: Float = 0f
  @Volatile private var imeOpen: Boolean = false
  @Volatile private var webFirstFrameReady: Boolean = false
  @Volatile private var webViewRef: WeakReference<WebView>? = null
  private val launchElapsedMs: Long = SystemClock.elapsedRealtime()

  override fun onCreate(savedInstanceState: Bundle?) {
    // Android 12+ 标准开屏必须在 super.onCreate 之前安装
    val splashScreen = installSplashScreen()
    splashScreen.setKeepOnScreenCondition {
      !webFirstFrameReady && (SystemClock.elapsedRealtime() - launchElapsedMs) < MAX_NATIVE_SPLASH_MS
    }
    splashScreen.setOnExitAnimationListener { splashViewProvider ->
      val splashView = splashViewProvider.view
      splashView.animate()
        .alpha(0f)
        .setDuration(180L)
        .setListener(object : AnimatorListenerAdapter() {
          override fun onAnimationEnd(animation: Animator) {
            splashViewProvider.remove()
          }

          override fun onAnimationCancel(animation: Animator) {
            splashViewProvider.remove()
          }
        })
        .start()
    }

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
    // 跟随系统明暗初始化系统栏图标色，前端首帧(theme-boot.js / theme.ts)会再按应用内偏好精确同步
    applySystemBarAppearance(isDark = isSystemDarkMode())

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
    // 预设与当前主题一致的 WebView 底色，根除 about:blank 阶段纯白闪屏
    webView.setBackgroundColor(initialPaperColor())
    webView.addJavascriptInterface(SystemBarsBridge(), "KedaiSystemBars")
    pushInsetsToWebView()
  }

  private fun isSystemDarkMode(): Boolean {
    val mask = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
    return mask == Configuration.UI_MODE_NIGHT_YES
  }

  private fun initialPaperColor(): Int {
    val resId = if (isSystemDarkMode()) R.color.kedai_paper_dark else R.color.kedai_paper
    return ContextCompat.getColor(this, resId)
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

  /** 前端首帧同步读取安全区、动态切换状态栏明暗 & 释放原生开屏 */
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
        val resId = if (isDark) R.color.kedai_paper_dark else R.color.kedai_paper
        webViewRef?.get()?.setBackgroundColor(ContextCompat.getColor(this@MainActivity, resId))
      }
    }

    @JavascriptInterface
    fun notifyFirstFrameReady() {
      webFirstFrameReady = true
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
    private const val MAX_NATIVE_SPLASH_MS = 2600L
  }
}
