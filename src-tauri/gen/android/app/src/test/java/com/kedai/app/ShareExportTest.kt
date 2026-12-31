package com.kedai.app

import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ShareExportTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun input(text: String): File = tmp.newFile().apply { writeText(text) }

    @Test fun sameNameCannotOverwriteEarlierShareBeforeTheRecipientOpensIt() {
        val name = "雨后片段.json"
        val files = mutableListOf<File>()
        for (value in listOf("一", "二")) {
            val source = input(value)
            ShareExport.send(tmp.root, name, source) { files.add(it) }
            assertFalse(source.exists())
        }
        assertEquals(listOf(name, name), files.map { it.name })
        assertEquals(listOf("一", "二"), files.map { it.readText() })
        assertNotEquals(files[0].canonicalPath, files[1].canonicalPath)
    }

    @Test fun chooserFailureCleansOnlyItsOwnFiles() {
        val name = "旅程.moriplugin"
        lateinit var first: File
        ShareExport.send(tmp.root, name, input("原件")) { first = it }
        lateinit var other: File
        val source = input("另一份")
        val thrown = runCatching {
            ShareExport.send(tmp.root, name, source) { other = it; error("no chooser") }
        }.exceptionOrNull()
        assertEquals("no chooser", thrown?.message)
        assertFalse(source.exists())
        assertFalse(other.exists())
        assertEquals("原件", first.readText())
    }

    @Test fun expiredShareIsRemovedWithoutTouchingLegacyFilesOrNewShares() {
        lateinit var previous: File
        ShareExport.send(tmp.root, "旧.txt", input("1")) { previous = it }
        val legacy = File(tmp.root, "exports/旧.txt").apply { writeText("legacy") }
        val recent = mutableListOf<File>()
        assertTrue(previous.parentFile!!.setLastModified(System.currentTimeMillis() - 2 * 86_400_000L))
        repeat(2) { ShareExport.send(tmp.root, "旧.txt", input("新")) { recent.add(it) } }
        assertFalse(previous.exists())
        assertTrue(recent.all { it.readText() == "新" })
        assertEquals("legacy", legacy.readText())
    }

    @Test fun cannotSharePartialFileOrUnvalidatedName() {
        val missing = input("无法读取").apply { check(delete()) }
        val nested = input("名称异常")
        var opens = 0
        assertTrue(runCatching { ShareExport.send(tmp.root, "故障.txt", missing) { opens++ } }.isFailure)
        assertTrue(runCatching { ShareExport.send(tmp.root, "../未选择.txt", nested) { opens++ } }.isFailure)
        assertEquals(0, opens)
        assertFalse(File(tmp.root, "未选择.txt").exists())
        assertFalse(File(tmp.root, "exports/故障.txt").exists())
    }
}

