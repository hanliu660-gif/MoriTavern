package com.kedai.app

import java.io.File
import java.io.InputStream
import java.util.UUID

/** 对来源只提供列举和读取。系统文件选择器不授予写入或长期访问权限。 */
internal interface LibrarySource {
    fun children(id: String): List<LibraryDocument>
    fun open(id: String): InputStream
}

internal data class LibraryDocument(
    val id: String,
    val name: String,
    val directory: Boolean,
    val bytes: Long?,
)

internal object LibraryTransfer {
    const val PRIVATE = "private"
    const val SAVED = "shared-saved"
    const val DEFAULT = "shared-default"

    // 0.5.4 自动使用 Download/MoriTavern-Data 时可以没有位置记录。
    // 只解析已记住的根或旧版默认根，不搜索、猜测其他酒馆的目录。
    fun source(
        selected: String?,
        hasPointer: Boolean,
        hasPrivateDb: Boolean,
        upgraded: Boolean,
        defaultVisible: Boolean,
    ): String = when {
        selected != null -> selected
        hasPointer -> SAVED
        hasPrivateDb -> PRIVATE
        upgraded || defaultVisible -> DEFAULT
        else -> PRIVATE
    }

    fun shared(id: String) = id == DEFAULT || id == SAVED

    fun validRoot(path: String): Boolean =
        File(path).isAbsolute && ".." !in path.split('/') &&
            File(path).name in setOf("MoriTavern-Data", "Kedai-Data")

    private val skip = setOf(
        "mori-extensions-v1", "agent_flows.json", "task_executors.json", "tool_permissions.json",
        "web-patches", "plugins", "task-records", "task_scratch", "kedai.db-shm", "logs",
        ".migrated-to.json", ".migrated-to", ".migration-v1",
    )

    /** 每次只写新建的独占目录。通过服务端的数据库与角色文件核对后，才允许切换。 */
    fun copy(source: LibrarySource, rootId: String, appData: File): String {
        val libraries = File(appData.canonicalFile, "libraries")
        check((libraries.mkdir() || libraries.isDirectory) && libraries.canonicalFile == libraries)
        val id = UUID.randomUUID().toString()
        val stage = File(libraries, id)
        check(stage.mkdir())
        try {
            val seen = mutableSetOf<String>()
            fun list(parent: String): Map<String, LibraryDocument> {
                check(seen.add(parent)) { "目录循环" }
                val items = mutableMapOf<String, LibraryDocument>()
                for (child in source.children(parent)) {
                    val name = child.name
                    check(name.isNotBlank() && name != "." && name != ".." &&
                        '/' !in name && '\\' !in name && '\u0000' !in name)
                    check(items.put(name, child) == null) { "目录内有重名文件" }
                }
                return items
            }

            fun copyDir(id: String, target: File, depth: Int, dataRoot: Boolean = false) {
                check(depth <= 64 && (target.mkdir() || target.isDirectory))
                for ((name, doc) in list(id)) {
                    if (dataRoot && (name.lowercase() in skip || name.startsWith(".mori-"))) continue
                    val dest = File(target, name)
                    if (doc.directory) {
                        copyDir(doc.id, dest, depth + 1)
                    } else {
                        check(dest.createNewFile()) { "新库中存在同名文件" }
                        val count = source.open(doc.id).use { input ->
                            dest.outputStream().use { output -> input.copyTo(output) }
                        }
                        check(doc.bytes == null || doc.bytes == count) { "资料读取不完整" }
                    }
                }
            }

            val old = list(rootId)
            val data = File(stage, "data")
            val src = old["data"]?.takeIf { it.directory } ?: error("请选择含 data 的旧版资料根目录")
            copyDir(src.id, data, 0, dataRoot = true)
            check(File(data, "kedai.db").let { it.isFile && it.length() > 0 }) { "未找到旧版资料库" }
            old["outputs"]?.let { outputs ->
                check(outputs.directory)
                list(outputs.id)["images"]?.let {
                    check(it.directory)
                    copyDir(it.id, File(data, "images"), 0)
                }
            }
            old["imports"]?.let {
                check(it.directory)
                copyDir(it.id, File(data, "imports"), 0)
            }
            return id
        } catch (e: Exception) {
            stage.deleteRecursively()
            throw e
        }
    }
}
