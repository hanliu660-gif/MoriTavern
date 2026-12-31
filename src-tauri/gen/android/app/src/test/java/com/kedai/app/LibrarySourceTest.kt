package com.kedai.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LibrarySourceTest {
    @Test fun restoreOriginalDirectory() {
        with(LibraryTransfer) {
            assertEquals(DEFAULT, source(null, false, false, true, false))
            assertEquals(DEFAULT, source(null, false, false, false, true))
            assertEquals(SAVED, source(null, true, true, true, true))
            assertEquals(PRIVATE, source(null, false, true, true, true))
            assertEquals(PRIVATE, source(null, false, false, false, false))
            assertEquals(PRIVATE, source(PRIVATE, true, true, true, true))
            assertEquals("kept", source("kept", true, true, true, true))
            assertEquals(SAVED, source(SAVED, false, true, true, true))
            assertEquals(DEFAULT, source(DEFAULT, true, true, true, false))
            assertTrue(validRoot("/storage/emulated/0/Download/MoriTavern-Data"))
            assertTrue(validRoot("/storage/card/Kedai-Data"))
            assertFalse(validRoot("/storage/../Kedai-Data"))
            assertFalse(validRoot("MoriTavern-Data"))
            assertFalse(validRoot("/storage/emulated/0/Download"))
        }
    }
}
