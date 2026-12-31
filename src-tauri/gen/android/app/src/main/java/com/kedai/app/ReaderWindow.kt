package com.kedai.app

import java.util.Locale
import kotlin.math.pow

/** 把同一帧的窗口信息一次性交给 WebView，避免系统和阅读页重复避让。 */
internal object ReaderWindow {
  data class Layout(val bottomPadding: Int, val json: String)
  data class Icons(val darkStatus: Boolean, val darkNavigation: Boolean)

  fun usePaper(widthDp: Int, portrait: Boolean) = portrait && widthDp in 1..599

  fun layout(
    top: Int, right: Int, bottom: Int, left: Int,
    imeBottom: Int, imeVisible: Boolean, displayDensity: Float,
  ): Layout {
    // 低密度设备的 density 可以小于 1。物理像素仅交给原生 padding。
    val density = displayDensity.takeIf { it.isFinite() && it > 0f } ?: 1f
    val docked = imeVisible && imeBottom > bottom
    val json = String.format(
      Locale.US, """{"top":%.2f,"right":%.2f,"bottom":%.2f,"left":%.2f,"imeOpen":%b}""",
      top / density, right / density, if (docked) 0f else bottom / density, left / density, docked,
    )
    return Layout(if (docked) imeBottom else 0, json)
  }

  fun icons(surface: Int, isDark: Boolean, darkHeader: Boolean): Icons {
    // 网页首帧前的系统栏透明，先用本次启动主题。之后以实际纸面决定图标的黑白对比度。
    val darkIcons = if (surface ushr 24 < 255) !isDark else {
      val brightness = 0.2126 * linear(surface ushr 16) +
        0.7152 * linear(surface ushr 8) + 0.0722 * linear(surface)
      (brightness + 0.05) / 0.05 >= 1.05 / (brightness + 0.05)
    }
    return Icons(darkIcons && !darkHeader, darkIcons)
  }

  private fun linear(channel: Int): Double {
    val value = (channel and 255) / 255.0
    return if (value <= 0.04045) value / 12.92 else ((value + 0.055) / 1.055).pow(2.4)
  }
}
