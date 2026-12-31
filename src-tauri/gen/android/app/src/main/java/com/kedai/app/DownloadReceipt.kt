package com.kedai.app

/** 下载目录可自动为重名文件编号，但酒馆的专用格式不能被改成 .bin 等不可选类型。 */
internal object DownloadReceipt {
    fun accepts(requested: String, actual: String?): Boolean {
        if (actual.isNullOrBlank() || actual.any { it == '/' || it == '\\' || it.isISOControl() }) return false
        val extension = requested.substringAfterLast('.', "").lowercase()
        if (extension != "moriplugin" && extension != "mori") return true
        return actual.substringBeforeLast('.').isNotBlank() && actual.endsWith(".$extension", ignoreCase = true)
    }
}
