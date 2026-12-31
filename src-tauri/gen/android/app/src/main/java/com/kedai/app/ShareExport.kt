package com.kedai.app

import java.io.File
import java.util.UUID

/** FileProvider 授权的是路径。接收方可能等到下次分享后才读取上一次的内容。 */
internal object ShareExport {
    private const val DAY = 24 * 60 * 60 * 1000L
    private val owned = Regex("share-[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}")

    private fun expire(root: File) {
        val cutoff = System.currentTimeMillis() - DAY
        root.listFiles()?.forEach { dir ->
            if (owned.matches(dir.name) && dir.isDirectory && dir.lastModified() in 1L until cutoff &&
                dir.canonicalFile == dir.absoluteFile
            ) {
                dir.listFiles()?.forEach { if (it.isFile) it.delete() }
                dir.delete()
            }
        }
    }

    fun send(cache: File, safeName: String, srcFile: File, choose: (File) -> Unit) {
        try {
            require(safeName.isNotBlank() && safeName != "." && safeName != ".." &&
                '/' !in safeName && '\\' !in safeName
            ) { "分享文件名无效" }
            require(srcFile.isFile) { "找不到待分享文件" }
            val root = File(cache.canonicalFile, "exports")
            check((root.mkdirs() || root.isDirectory) && root.canonicalFile == root) { "无法打开分享缓存" }
            runCatching { expire(root) }
            val dir = File(root, "share-" + UUID.randomUUID())
            check(dir.mkdir()) { "无法创建分享目录" }
            val target = File(dir, safeName)
            var started = false
            try {
                // 两者都在同一应用私有缓存，移动文件可避免重复占用大附件空间。
                val expected = srcFile.length()
                check(srcFile.renameTo(target) && target.isFile && target.length() == expected) {
                    "分享文件未完整保存"
                }
                choose(target)
                started = true
            } finally {
                if (!started) {
                    target.delete()
                    dir.delete()
                }
            }
        } finally {
            srcFile.delete()
        }
    }
}

