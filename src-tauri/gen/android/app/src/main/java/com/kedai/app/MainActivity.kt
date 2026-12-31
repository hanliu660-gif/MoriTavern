package com.kedai.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.annotation.Keep
import androidx.core.content.ContextCompat
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.splashscreen.SplashScreenViewProvider
import androidx.core.view.OneShotPreDrawListener
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.lang.ref.WeakReference
import java.util.concurrent.ForkJoinPool

/**
 * MoriTavern 主 Activity（真全面屏 Edge-to-Edge + Android 12+ 标准首屏规范）。
 *
 * Android 12+ 允许系统书页尽早交给 Activity，原图标继续播放，应用先接管背景。
 * 阅读页就绪即移除启动窗，不等底纹或图标播完。没有可接管底纹时保留原来的首绘门限。
 */
class MainActivity : TauriActivity() {
  // JS 桥和界面线程各自读取，同一帧的四边与键盘状态必须一致。
  @Volatile private var insetsJson = """{"top":0,"right":0,"bottom":0,"left":0,"imeOpen":false}"""
  @Volatile private var webFirstFrameReady: Boolean = false
  @Volatile private var readerOpening = false
  @Volatile private var webViewRef: WeakReference<WebView>? = null
  private var insetsRevision = 0L
  private var darkTheme = false
  private var darkHeader = false
  private var surfaceColor = Color.TRANSPARENT
  private val launchPrefs by lazy { getSharedPreferences("mori_launch", MODE_PRIVATE) }
  private var launchPaper = R.color.mori_dusk_light
  private var registeredStyle = 0
  private val launchElapsedMs: Long = SystemClock.elapsedRealtime()

  @Volatile private var visiblePaper = ""
  @Volatile private var splashEnded = false
  private var joiningReader = false
  private var resumeSent = false
  private var pendingSplash: SplashScreenViewProvider? = null
  private var preparedPaper: Bitmap? = null
  private var portraitPaperActive = false
  private val releaseOnTimeout = Runnable { finishSplash() }

  private fun startupPaper(theme: LaunchTheme): String? {
    val config = resources.configuration
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
        !ReaderWindow.usePaper(config.screenWidthDp, config.orientation == Configuration.ORIENTATION_PORTRAIT)) return null
    // 与 tools/make-android-paper.mjs 一致，只接受本地主题资源。
    return when (theme.paper) {
      R.color.mori_glass_light -> "glass_light"
      R.color.mori_glass_dark -> "glass_dark"
      R.color.mori_dusk_light -> "dusk_light"
      R.color.mori_dusk_dark -> "dusk_dark"
      R.color.mori_wood_light -> "wood_light"
      R.color.mori_wood_dark -> "wood_dark"
      R.color.mori_sage_light -> "sage_light"
      R.color.mori_sage_dark -> "sage_dark"
      else -> null
    }
  }

  // 只解码本次的主题。位图和系统启动窗谁先到就先保留谁，不等解码，不另开一层动画。
  private fun preparePaper(name: String) {
    val files = applicationContext.assets
    ForkJoinPool.commonPool().execute {
      val texture = try {
        files.open("launch/$name.webp").use { BitmapFactory.decodeStream(it) }
      } catch (_: java.io.IOException) { null } ?: return@execute
      texture.prepareToDraw()
      runOnUiThread {
        if (splashEnded || webFirstFrameReady || readerOpening || isDestroyed || isFinishing) return@runOnUiThread
        preparedPaper = texture
        pendingSplash?.let { showPaper(it,name) }
      }
    }
  }

  private fun showPaper(provider: SplashScreenViewProvider, name: String) {
    val texture = preparedPaper ?: return
    preparedPaper = null
    if (pendingSplash !== provider || splashEnded || webFirstFrameReady || readerOpening || isDestroyed) return
    provider.view.background = BitmapDrawable(resources,texture).apply {
      gravity = Gravity.FILL
      isFilterBitmap = true
    }
    visiblePaper = name
  }

  // JS 的 rAF 只表示布局已准备好，不保证 WebView 合成器已把这一帧提交给屏幕。
  // 先提交静止的网页书，避免合成器繁忙时把翻页开头藏在系统书下。
  private fun joinReader() {
    val provider = pendingSplash ?: return
    if (joiningReader || !webFirstFrameReady) return
    val view = webViewRef?.get()
    if (!readerOpening || view == null || !view.isAttachedToWindow || isDestroyed || isFinishing) {
      finishSplash()
      return
    }
    joiningReader = true
    val decor = window.decorView
    // WebView 进程退出或失焦时也不能遮住页面。原有启动总超时仍有效。
    decor.postDelayed(releaseOnTimeout, 220L)
    try {
      view.postVisualStateCallback(0L, object : WebView.VisualStateCallback() {
        override fun onComplete(requestId: Long) {
          if (pendingSplash !== provider || !view.isAttachedToWindow || isDestroyed) return
          provider.view.background = null
          val committed = Runnable {
            if (pendingSplash !== provider) return@Runnable
            resumeReader()
            // 提交不等于已经显示。保留原生图标到下一次刷新，防止只剩底纹。
            decor.postOnAnimation { if (pendingSplash === provider) finishSplash() }
          }
          if (decor.isHardwareAccelerated && decor.viewTreeObserver.isAlive) {
            decor.viewTreeObserver.registerFrameCommitCallback(committed)
          } else {
            decor.postOnAnimation(committed)
          }
          view.invalidate()
          decor.invalidate()
        }
      })
    } catch (_: RuntimeException) {
      // 窗口被替换时仍由 finishSplash 发出一次续播信号。
      finishSplash()
    }
  }

  override fun dispatchTouchEvent(event: MotionEvent): Boolean {
    if (event.actionMasked == MotionEvent.ACTION_DOWN && readerOpening && pendingSplash != null) {
      // 网页已经测好真实控件，首次按下由同一个事件结束装饰层并命中控件。
      readerOpening = false
      finishSplash()
    }
    return super.dispatchTouchEvent(event)
  }

  private fun finishSplash() {
    val provider = pendingSplash ?: return
    pendingSplash = null
    splashEnded = true
    window.decorView.removeCallbacks(releaseOnTimeout)
    preparedPaper = null
    provider.remove()
    resumeReader()
  }

  private fun resumeReader() {
    if (resumeSent || !readerOpening || !webFirstFrameReady || isDestroyed || isFinishing) return
    val view = webViewRef?.get() ?: return
    if (view.isAttachedToWindow) {
      try {
        resumeSent = true
        view.evaluateJavascript("window.dispatchEvent(new Event('mori:launch'))", null)
      } catch (_: RuntimeException) {
        // 窗口切换时 WebView 可能失效，前端仍有一次性兜底。
      }
    }
  }

  @Deprecated("与系统目录选择器配对的回调")
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    if (requestCode == LegacyLibraryGate.PICK_LIBRARY) {
      LegacyLibraryGate.onPicked(this, if (resultCode == RESULT_OK) data?.data else null)
      return
    }
    if (requestCode == LegacyLibraryGate.ACCESS_FILES) {
      LegacyLibraryGate.checkAfterSettings()
      return
    }
    super.onActivityResult(requestCode, resultCode, data)
  }

  override fun onStop() {
    splashEnded = true
    preparedPaper = null
    readerOpening = false
    finishSplash()
    super.onStop()
  }

  override fun onResume() {
    super.onResume()
    LegacyLibraryGate.onResume()
    refreshWindow()
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    // 分屏和旋转不会重建 Activity，未完成的竖版底纹不可再交给新窗口。
    if (portraitPaperActive && !splashEnded && !ReaderWindow.usePaper(
        newConfig.screenWidthDp, newConfig.orientation == Configuration.ORIENTATION_PORTRAIT)) {
      splashEnded = true
      preparedPaper = null
      visiblePaper = ""
      finishSplash()
    }
    refreshWindow()
  }

  private fun refreshWindow() {
    if (isDestroyed || isFinishing) return
    val content = findViewById<View>(android.R.id.content) ?: return
    applySystemBarSurfaces()
    applySystemBarAppearance(darkTheme)
    val revision = ++insetsRevision
    ViewCompat.requestApplyInsets(content)
    // 先让系统按新窗口布局分发边距。只有尺寸未更新时才需要给已有页面补发。
    OneShotPreDrawListener.add(content) {
      if (revision == insetsRevision) pushInsetsToWebView()
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // 系统已选择启动窗。AndroidX 接管后继续用上次保存的颜色，避免 WebView 初始化时跳色。
    val initial = restoreLaunchTheme()
    launchPaper = initial.paper
    setTheme(initial.style)
    val splashScreen = installSplashScreen()
    val paper = startupPaper(initial)
    if (paper != null) {
      portraitPaperActive = true
      preparePaper(paper)
    } else {
      splashScreen.setKeepOnScreenCondition {
        !splashEnded && !webFirstFrameReady && (SystemClock.elapsedRealtime() - launchElapsedMs) < MAX_NATIVE_SPLASH_MS
      }
    }
    splashScreen.setOnExitAnimationListener { splashViewProvider ->
      pendingSplash = splashViewProvider
      val remaining = MAX_NATIVE_SPLASH_MS - (SystemClock.elapsedRealtime() - launchElapsedMs)
      if (paper == null || splashEnded || remaining <= 0 || isDestroyed) {
        finishSplash()
      } else if (webFirstFrameReady) {
        window.decorView.postDelayed(releaseOnTimeout, remaining)
        joinReader()
      } else {
        window.decorView.postDelayed(releaseOnTimeout, remaining)
        showPaper(splashViewProvider,paper)
      }
    }

    // Rust 初始化可能在父类 onCreate 期间开始。先提供应用 Context。
    KedaiNative.attach(this)
    super.onCreate(savedInstanceState)
    window.setBackgroundDrawable(ColorDrawable(initialPaperColor()))

    LegacyLibraryGate.attach(this)

    // 真 Edge-to-Edge：WebView 完整穿透到状态栏与底部手势条之下
    WindowCompat.setDecorFitsSystemWindows(window, false)
    window.attributes = window.attributes.apply {
      layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
    }
    applySystemBarSurfaces()
    applySystemBarAppearance(isDark = initial.dark)

    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      val layout = ReaderWindow.layout(
        safe.top, safe.right, safe.bottom, safe.left,
        ime.bottom, insets.isVisible(WindowInsetsCompat.Type.ime()), resources.displayMetrics.density,
      )
      view.setPadding(0, 0, 0, layout.bottomPadding)
      insetsJson = layout.json
      pushInsetsToWebView()
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(content)
  }

  // 书页动画只由 onCreate 的系统启动页触发。恢复已有任务时沿用原 WebView。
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

  internal fun libraryPaper(): Int {
    splashEnded = true
    finishSplash()
    return initialPaperColor()
  }

  private fun initialPaperColor(): Int = ContextCompat.getColor(this, launchPaper)

  // 一次快照读取同一批提交的配色和明暗档，缺失时让旧安装从网页偏好迁移。
  private fun savedLaunchChoice(): Pair<LaunchPalette, String>? {
    val saved = try { launchPrefs.all } catch (_: RuntimeException) { return null }
    val palette = LaunchPalette.find(saved["palette"] as? String) ?: return null
    val mode = saved["mode"] as? String ?: return null
    if (palette.resolve(mode, false) == null) return null
    return palette to mode
  }

  private fun restoreLaunchTheme(): LaunchTheme {
    val night = isSystemDarkMode()
    return savedLaunchChoice()?.let { (palette, mode) -> palette.resolve(mode, night) }
      ?: checkNotNull(LaunchPalette.DUSK.resolve("system", night))
  }

  private fun rememberLaunchTheme(palette: LaunchPalette, mode: String) {
    if (isFinishing || isDestroyed) return
    val theme = palette.resolve(mode, isSystemDarkMode()) ?: return
    if (launchPaper != theme.paper) {
      launchPaper = theme.paper
      val color = initialPaperColor()
      window.setBackgroundDrawable(ColorDrawable(color))
      webViewRef?.get()?.setBackgroundColor(color)
    }
    if (theme.style == registeredStyle) return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      try {
        // 系统按稳定的样式名记住下一次开屏。跟随系统的样式有独立的夜间资源。
        splashScreen.setSplashScreenTheme(theme.style)
      } catch (_: RuntimeException) {
        // 个别系统可能拒绝覆盖。保留本地底色，下一次切换时可重试。
        return
      }
    }
    registeredStyle = theme.style
  }

  @Suppress("DEPRECATION")
  private fun applySystemBarSurfaces() {
    // 木屋的浅色纸面配深色木纹顶栏，让木纹透到浅色图标下方。
    window.statusBarColor = if (darkHeader) Color.TRANSPARENT else surfaceColor
    window.navigationBarColor = surfaceColor
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isNavigationBarContrastEnforced = false
      window.isStatusBarContrastEnforced = false
    }
  }

  private fun applySystemBarAppearance(isDark: Boolean) {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    darkTheme = isDark
    val icons = ReaderWindow.icons(surfaceColor, isDark, darkHeader)
    controller.isAppearanceLightStatusBars = icons.darkStatus
    controller.isAppearanceLightNavigationBars = icons.darkNavigation
  }

  private fun pushInsetsToWebView() {
    val wv = webViewRef?.get() ?: return
    val revision = ++insetsRevision
    wv.post {
      // 键盘动画可能在排队时结束，已有新尺寸或新 WebView 时丢弃旧回调。
      if (revision != insetsRevision || webViewRef?.get() !== wv ||
          !wv.isAttachedToWindow || isDestroyed || isFinishing) return@post
      val js = "(function(){var r=document.documentElement,s=$insetsJson;if(!r)return;" +
        "['top','right','bottom','left'].forEach(function(k){r.style.setProperty('--kd-safe-'+k,s[k]+'px')});" +
        "r.classList.toggle('kd-ime-open',s.imeOpen);})();"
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
    fun getInsetsJson(): String = insetsJson

    @JavascriptInterface
    fun setDarkTheme(isDark: Boolean) {
      runOnUiThread { applySystemBarAppearance(isDark) }
    }

    @JavascriptInterface
    fun getLaunchTheme(): String {
      val (palette, mode) = savedLaunchChoice() ?: return ""
      return palette.id + "|" + mode
    }

    @JavascriptInterface
    fun setLaunchTheme(id: String?, mode: String?) {
      val palette = LaunchPalette.find(id) ?: return
      if (mode == null || palette.resolve(mode, false) == null) return
      // 在 WebView 的桥接线程同步落盘，不能等主线程刷新窗口后才保存。
      // 仅用户改档或首次迁移需要写入。启动和系统明暗变化只刷新窗口。
      try {
        if (savedLaunchChoice() != (palette to mode)) {
          launchPrefs.edit().putString("palette", palette.id).putString("mode", mode).commit()
        }
      } catch (_: RuntimeException) {
        // 偏好存储不可用时保留网页自己的选择，不妨碍当前界面换色。
      }
      runOnUiThread { rememberLaunchTheme(palette, mode) }
    }

    /** 把当前配色的实际底色同步给 WebView 与系统栏，避免换主题后底部露出旧色。 */
    @JavascriptInterface
    fun setSurfaceColor(color: String?) {
      if (color.isNullOrBlank()) return
      val parsed = try { Color.parseColor(color) } catch (_: IllegalArgumentException) { return }
      runOnUiThread {
        surfaceColor = parsed
        applySystemBarSurfaces()
        applySystemBarAppearance(darkTheme)
        webViewRef?.get()?.setBackgroundColor(parsed)
      }
    }

    // 浅色纸面也可能使用深色木纹顶栏，导航栏仍由纸面明暗决定。
    @JavascriptInterface
    fun setDarkHeader(enabled: Boolean) {
      runOnUiThread {
        darkHeader = enabled
        applySystemBarSurfaces()
        applySystemBarAppearance(darkTheme)
      }
    }

    @JavascriptInterface
    fun prepareReaderOpening(): String {
      if (splashEnded || webFirstFrameReady || SystemClock.elapsedRealtime() - launchElapsedMs >= MAX_NATIVE_SPLASH_MS) return ""
      readerOpening = true
      return visiblePaper.ifEmpty { "wait" }
    }

    @JavascriptInterface
    fun notifyFirstFrameReady() {
      val first = !webFirstFrameReady
      webFirstFrameReady = true
      runOnUiThread {
        joinReader()
        if (first) requestNotificationPermissionIfNeeded()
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
    private const val MAX_NATIVE_SPLASH_MS = 2600L
  }
}
