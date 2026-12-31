package com.kedai.app

/** 原生窗口和 WebView 需要在网页加载前得到同一底色。仅接受内置配色和三种明暗偏好。 */
internal data class LaunchTheme(val style: Int, val paper: Int, val dark: Boolean)

internal enum class LaunchPalette(
  val id: String,
  private val light: Int,
  private val dark: Int,
  private val system: Int,
  private val lightPaper: Int,
  private val darkPaper: Int,
) {
  DUSK("dusk", R.style.MoriLaunchDuskLight, R.style.MoriLaunchDuskDark, R.style.MoriLaunchDuskSystem,
    R.color.mori_dusk_light, R.color.mori_dusk_dark),
  GLASS("lagoon", R.style.MoriLaunchGlassLight, R.style.MoriLaunchGlassDark, R.style.MoriLaunchGlassSystem,
    R.color.mori_glass_light, R.color.mori_glass_dark),
  WOOD("lodge", R.style.MoriLaunchWoodLight, R.style.MoriLaunchWoodDark, R.style.MoriLaunchWoodSystem,
    R.color.mori_wood_light, R.color.mori_wood_dark),
  SAGE("celadon-matte", R.style.MoriLaunchSageLight, R.style.MoriLaunchSageDark, R.style.MoriLaunchSageSystem,
    R.color.mori_sage_light, R.color.mori_sage_dark);

  fun resolve(mode: String?, systemDark: Boolean): LaunchTheme? {
    val style = when (mode) {
      "light" -> light
      "dark" -> dark
      "system" -> system
      else -> return null
    }
    val night = mode == "dark" || (mode == "system" && systemDark)
    return LaunchTheme(style, if (night) darkPaper else lightPaper, night)
  }

  companion object {
    fun find(id: String?) = entries.firstOrNull { it.id == id }
  }
}
