package com.kedai.app

import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.content.res.ColorStateList
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.core.graphics.ColorUtils
import kotlin.math.roundToInt

/** 在打开数据库之前复用启动页的纸色和系统安全区。无需加载网页或另开窗口。 */
internal class LibraryPage(
    host: MainActivity,
    title: String,
    body: String,
    action: String? = null,
    onAction: (() -> Unit)? = null,
    secondary: String? = null,
    onSecondary: (() -> Unit)? = null,
) : ScrollView(host) {
    private val paper = host.libraryPaper()
    private val night = ColorUtils.calculateLuminance(paper) < 0.38
    private val ink = Color.parseColor(if (night) "#F1F3EF" else "#202A31")
    private val accent = Color.parseColor(if (night) "#AEDCCB" else "#215F53")
    private val back = object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
            onSecondary?.invoke() ?: host.moveTaskToBack(true)
        }
    }
    private fun dp(size: Int) = (size * resources.displayMetrics.density).roundToInt()

    init {
        isFillViewport = true
        isClickable = true
        setBackgroundColor(paper)
        val holder = LinearLayout(host).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(28), dp(44), dp(28), dp(44))
        }
        val sheet = LinearLayout(host).apply { orientation = LinearLayout.VERTICAL }
        fun line(value: String, sp: Int, tint: Int, gap: Int, bold: Boolean = false): TextView {
            val item = TextView(host).apply {
                text = value
                textSize = sp.toFloat()
                setTextColor(tint)
                if (bold) typeface = Typeface.DEFAULT_BOLD
                setLineSpacing(0f, 1.22f)
                maxWidth = dp(416)
            }
            sheet.addView(item, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(gap) })
            return item
        }
        line("森屿酒馆", 14, accent, 0, true).letterSpacing = 0.12f
        line(title, 25, ink, 14, true).isAccessibilityHeading = true
        line(body, 16, ColorUtils.blendARGB(ink, paper, 0.15f), 14)
        fun button(label: String, primary: Boolean, handler: () -> Unit) {
            val color = if (primary) Color.parseColor(if (night) "#132D29" else "#FFFFFF") else ink
            line(label, 16, color, if (primary) 30 else 6, true).apply {
                gravity = Gravity.CENTER
                minHeight = dp(52)
                setPadding(dp(16),dp(10),dp(16),dp(10))
                val fill = GradientDrawable().apply {
                    cornerRadius = dp(14).toFloat()
                    setColor(if (primary) accent else paper)
                }
                background = RippleDrawable(ColorStateList.valueOf(ColorUtils.setAlphaComponent(color, 42)), fill, null)
                accessibilityDelegate = object : View.AccessibilityDelegate() {
                    override fun onInitializeAccessibilityNodeInfo(v: View, info: android.view.accessibility.AccessibilityNodeInfo) {
                        super.onInitializeAccessibilityNodeInfo(v, info)
                        info.className = "android.widget.Button"
                    }
                }
                setOnClickListener { handler() }
            }
        }
        if (action != null && onAction != null) button(action, true, onAction)
        if (secondary != null && onSecondary != null) button(secondary, false, onSecondary)
        holder.addView(sheet, LinearLayout.LayoutParams(-1, -2).apply { gravity = Gravity.CENTER_HORIZONTAL })
        addView(holder, FrameLayout.LayoutParams(-1, -2))
        host.addContentView(this, ViewGroup.LayoutParams(-1, -1))
        host.onBackPressedDispatcher.addCallback(host, back)
        accessibilityPaneTitle = title
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val holder = getChildAt(0)
        val side = maxOf(dp(28), (MeasureSpec.getSize(widthMeasureSpec) - dp(416)) / 2)
        if (holder.paddingLeft != side) holder.setPadding(side, dp(44), side, dp(44))
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    fun close() {
        back.remove()
        (parent as? ViewGroup)?.removeView(this)
    }
}
