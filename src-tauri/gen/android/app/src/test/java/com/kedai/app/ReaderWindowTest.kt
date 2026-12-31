package com.kedai.app

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** 无设备单测。参数均为系统提供的物理像素，仅网页安全区换算为 CSS 像素。 */
class ReaderWindowTest {
    @Test fun portraitPaperOnlyBelongsToCompactPortraitWindows() {
        assertTrue(ReaderWindow.usePaper(390, true))
        assertFalse(ReaderWindow.usePaper(390, false))
        assertFalse(ReaderWindow.usePaper(600, true))
        assertFalse(ReaderWindow.usePaper(0, true))
    }

    @Test fun keyboardPaddingIsNeverCountedTwice() {
        val result = ReaderWindow.layout(48, 32, 36, 64, 520, true, 2f)
        assertEquals(520, result.bottomPadding)
        assertEquals("""{"top":24.00,"right":16.00,"bottom":0.00,"left":32.00,"imeOpen":true}""", result.json)
    }

    @Test fun floatingAndClosingKeyboardsLeaveRoomForNavigation() {
        for ((height, visible) in listOf(0 to true, 36 to true, 520 to false)) {
            val result = ReaderWindow.layout(48, 32, 36, 64, height, visible, 2f)
            assertEquals(0, result.bottomPadding)
            assertEquals("""{"top":24.00,"right":16.00,"bottom":18.00,"left":32.00,"imeOpen":false}""", result.json)
        }
    }

    @Test fun densityBelowOneAndDecimalCommaLocalesAreSupported() {
        val previous = Locale.getDefault()
        try {
            Locale.setDefault(Locale.GERMAN)
            val result = ReaderWindow.layout(24, 0, 12, 10, 0, false, 0.75f)
            assertEquals("""{"top":32.00,"right":0.00,"bottom":16.00,"left":13.33,"imeOpen":false}""", result.json)
            for (invalid in listOf(0f, Float.NaN, Float.POSITIVE_INFINITY)) {
                assertEquals(ReaderWindow.layout(24, 0, 12, 10, 0, false, 1f),
                    ReaderWindow.layout(24, 0, 12, 10, 0, false, invalid))
            }
        } finally {
            Locale.setDefault(previous)
        }
    }

    @Test fun iconContrastFollowsTheActualSurfaceAndDarkWoodHeader() {
        for (surface in listOf(0xfff6f6fc, 0xffe3f1fe, 0xfff7ecd6, 0xffe8eee3)) {
            val bars = ReaderWindow.icons(surface.toInt(), true, false)
            assertTrue(bars.darkStatus)
            assertTrue(bars.darkNavigation)
        }
        for (surface in listOf(0xff131526, 0xff0a192d, 0xff211915, 0xff1b2c28)) {
            val bars = ReaderWindow.icons(surface.toInt(), false, false)
            assertFalse(bars.darkStatus)
            assertFalse(bars.darkNavigation)
        }
        val wood = ReaderWindow.icons(0xfff7ecd6.toInt(), false, true)
        assertFalse(wood.darkStatus)
        assertTrue(wood.darkNavigation)
        assertFalse(ReaderWindow.icons(0, true, false).darkStatus)
        assertTrue(ReaderWindow.icons(0, false, false).darkStatus)
    }

    @Test fun downloadsKeepImportableNamesWhenTheSystemDisambiguates() {
        val original = "日记.moriplugin"
        assertTrue(DownloadReceipt.accepts(original, "日记 (1).moriplugin"))
        assertTrue(DownloadReceipt.accepts(original, "日记 (1).MORIPLUGIN"))
        assertFalse(DownloadReceipt.accepts(original, "日记.moriplugin.bin"))
        assertFalse(DownloadReceipt.accepts("备份.mori", "备份 (1).mori.bin"))
        assertFalse(DownloadReceipt.accepts("备份.mori", "备份.zip"))
        assertFalse(DownloadReceipt.accepts(original, ".moriplugin"))
        assertFalse(DownloadReceipt.accepts(original, null))
        assertFalse(DownloadReceipt.accepts(original, "子目录/日记.moriplugin"))
        assertFalse(DownloadReceipt.accepts(original, "子目录\\日记.moriplugin"))
        assertFalse(DownloadReceipt.accepts(original, "\r日记.moriplugin"))
        // 仍允许系统按常规 MIME 规范化文件名。
        assertTrue(DownloadReceipt.accepts("日记.jpeg", "日记 (1).jpg"))
    }
}
