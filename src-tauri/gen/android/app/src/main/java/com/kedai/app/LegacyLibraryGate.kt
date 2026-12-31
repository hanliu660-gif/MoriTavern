package com.kedai.app

import android.os.Environment
import android.provider.Settings
import android.system.Os
import android.system.OsConstants
import org.json.JSONObject
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.widget.Toast
import java.io.File
import java.io.InputStream
import java.lang.ref.WeakReference
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue

/** 只使用应用自己的位置记录或 0.5.4 默认目录。复制旧库是另一个由设置显式发起的操作。 */
internal object LegacyLibraryGate {
    const val PICK_LIBRARY = 0x4d4c
    const val ACCESS_FILES = 0x4d4d
    private const val ACTIVE = "active"
    private const val REQUESTED = "requested"
    private const val RETRY = "retry"
    private val main = Handler(Looper.getMainLooper())
    private val replies = LinkedBlockingQueue<String>(1)
    private var host = WeakReference<MainActivity>(null)
    private var page = WeakReference<LibraryPage>(null)
    private var waiting: ((MainActivity) -> Unit)? = null
    private var awaitingSettings = false
    @Volatile private var candidate: String? = null

    private fun prefs(context: Context) = context.getSharedPreferences("mori-library-v1", Context.MODE_PRIVATE)

    fun attach(activity: MainActivity) {
        host = WeakReference(activity)
        waiting?.invoke(activity)
    }

    private fun present(action: (MainActivity) -> Unit) {
        main.post {
            waiting = action
            host.get()?.takeUnless { it.isFinishing || it.isDestroyed }?.let(action)
        }
    }

    private fun display(create: () -> LibraryPage) {
        page.get()?.close()
        page = WeakReference(create())
    }

    private fun close() {
        waiting = null
        page.get()?.close()
        page.clear()
    }

    private fun choose(id: String) {
        close()
        replies.offer(id)
    }

    private fun savedDirectory(pointer: File): File? = runCatching {
        require(pointer.isFile && pointer.length() in 1..65536L)
        val record = JSONObject(pointer.readText())
        require(record.getInt("version") == 1)
        File(record.getString("root").also { require(LibraryTransfer.validRoot(it)) })
    }.getOrNull()

    // 对真实数据库试开读写句柄。不加 O_CREAT，不写探针，也不扫描下载目录。
    private fun usable(folder: File): Boolean = runCatching {
        val db = File(folder, "kedai.db")
        if (!db.isFile || db.length() == 0L || !folder.canWrite()) return false
        Os.close(Os.open(db.path, OsConstants.O_RDWR or OsConstants.O_NOFOLLOW, 0))
        true
    }.getOrDefault(false)

    /** Rust 在后台线程等候，系统授权返回后重新核对实际文件。 */
    @Suppress("DEPRECATION")
    fun awaitLibrary(context: Context, appData: String): String {
        check(Looper.myLooper() != Looper.getMainLooper())
        val root = context.dataDir.canonicalFile
        require(File(appData).canonicalFile == root)
        val prefs = prefs(context)
        val selected = prefs.getString(ACTIVE, null)
        val pointer = File(root, "data-location.json")
        val default = File("/storage/emulated/0/Download/MoriTavern-Data")
        val primaryDb = File(root, "data/kedai.db")
        val install = context.packageManager.getPackageInfo(context.packageName, 0)
        val active = LibraryTransfer.source(
            selected, pointer.exists(), primaryDb.isFile && primaryDb.length() > 0,
            install.firstInstallTime != install.lastUpdateTime,
            selected == null && File(default, "data/kedai.db").isFile,
        )
        val rejected = candidate
        if (rejected != null) {
            if (rejected != active) File(root, "libraries/$rejected").deleteRecursively()
            candidate = null
        }
        var importing = rejected != null || prefs.getBoolean(REQUESTED, false)
        while (true) {
            if (importing) {
                importPage(if (rejected != null) "旧库校验未通过。请重新选择，或继续用原库。" else null)
            } else if (LibraryTransfer.shared(active)) {
                val directory = if (active == LibraryTransfer.SAVED) savedDirectory(pointer) else default
                if (directory != null && usable(File(directory, "data"))) return active
                val permission = directory != null && !Environment.isExternalStorageManager()
                val uncertain = selected == null && active == LibraryTransfer.DEFAULT &&
                    !pointer.exists() && !primaryDb.exists() && !permission && !default.exists() &&
                    Environment.getExternalStorageState() == Environment.MEDIA_MOUNTED
                accessPage(directory, permission, uncertain)
            } else {
                val folder = if (active == LibraryTransfer.PRIVATE) File(root, "data") else {
                    require(UUID.fromString(active).toString() == active)
                    File(root, "libraries/$active/data")
                }
                if (usable(folder) || (selected == null && !primaryDb.exists() &&
                    (!folder.exists() || folder.list()?.isEmpty() == true))) return active
                accessPage(null, false, false)
            }
            when (val answer = replies.take()) {
                RETRY -> importing = false
                else -> return answer
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun accessPage(directory: File?, permission: Boolean, canStartFresh: Boolean) {
        present { activity ->
            val destination = directory?.path?.replaceFirst("/storage/emulated/0/", "内部存储/").orEmpty()
            val title = if (permission) "继续使用原资料" else "原资料库暂时不可用"
            val note = when {
                permission -> "森屿需要读写原目录中的聊天、角色和图片。打开系统的「所有文件访问权限」后，返回这里即可继续。资料留在原处。"
                directory == null -> "无法读取上次使用的资料库或位置记录。请检查原资料后重试，森屿没有切换资料库。"
                else -> "请检查原目录是否可读写，以及 data 里的 kedai.db 是否还在。森屿没有新建或切换资料库。"
            }
            display {
                LibraryPage(activity, title, listOf(destination, note).filter { it.isNotBlank() }.joinToString("\n\n"),
                    if (permission) "前往系统授权" else "重新检查",
                    {
                        if (!permission) choose(RETRY)
                        else if (!awaitingSettings) {
                            awaitingSettings = true
                            runCatching {
                                val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                                    Uri.fromParts("package", activity.packageName, null))
                                activity.startActivityForResult(intent, ACCESS_FILES)
                            }.onFailure {
                                awaitingSettings = false
                                Toast.makeText(activity, "请在系统设置中为森屿开启所有文件访问权限。", Toast.LENGTH_LONG).show()
                            }
                        }
                    },
                    if (canStartFresh) "新建应用内资料库" else "暂时退出",
                    {
                        if (canStartFresh) confirmFresh() else activity.moveTaskToBack(true)
                    })
            }
        }
    }

    private fun confirmFresh() {
        present { activity ->
            display {
                LibraryPage(activity, "新建应用内资料库？", "将从空白资料开始。原目录不会更改，之后可以在设置中手动导入。",
                    "确认新建", { choose(LibraryTransfer.PRIVATE) }, "返回", { choose(RETRY) })
            }
        }
    }

    fun onResume() {
        if (awaitingSettings && Environment.isExternalStorageManager()) checkAfterSettings()
    }

    fun checkAfterSettings() {
        if (!awaitingSettings) return
        awaitingSettings = false
        choose(RETRY)
    }

    @Suppress("DEPRECATION")
    private fun importPage(error: String?) {
        present { activity ->
            display {
                LibraryPage(activity, "导入旧资料", error ?: "请选择包含 data 文件夹的 MoriTavern-Data 或 Kedai-Data。森屿会复制到独立的应用内资料库，校验通过后切换到副本。原库保留，角色脚本需重新授权。",
                    "选择要复制的目录", {
                        runCatching {
                            activity.startActivityForResult(
                                Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                                PICK_LIBRARY,
                            )
                        }.onFailure { importPage("无法打开系统文件选择器。请重试或继续用原库。") }
                    }, "继续用原库", {
                        if (prefs(activity).edit().remove(REQUESTED).commit()) choose(RETRY)
                        else Toast.makeText(activity, "无法取消预约，请检查剩余空间。", Toast.LENGTH_LONG).show()
                    })
            }
        }
    }

    fun onPicked(activity: MainActivity, uri: Uri?) {
        if (waiting == null || uri == null || uri.scheme != "content" || !DocumentsContract.isTreeUri(uri)) return
        val context = activity.applicationContext
        present { current -> display { LibraryPage(current, "正在复制和校验", "请保持应用开启。原目录不会更改，校验通过后再切换资料库。") } }
        Thread({
            try {
                val tree = DocumentsContract.getTreeDocumentId(uri)
                val id = LibraryTransfer.copy(SafLibrarySource(context, uri), tree, context.dataDir)
                candidate = id
                replies.put("verify:$id")
            } catch (_: Exception) {
                importPage("读取失败。请检查所选目录、文件完整性和剩余空间。")
            }
        }, "mori-import").start()
    }

    /** 仅在资料校验、服务启动及窗口显示均成功后提交选择。 */
    fun activate(context: Context, id: String): String {
        val prefs = prefs(context)
        check(id == LibraryTransfer.PRIVATE || LibraryTransfer.shared(id) ||
            id == candidate || id == prefs.getString(ACTIVE, null))
        if (id != prefs.getString(ACTIVE, null) || prefs.getBoolean(REQUESTED, false)) {
            check(prefs.edit().putString(ACTIVE, id).remove(REQUESTED).commit())
        }
        candidate = null
        main.post { close() }
        return ""
    }

    fun request() {
        main.post {
            if (waiting != null || page.get() != null) return@post
            present { activity -> display {
                LibraryPage(activity, "下次启动时导入？", "请先保存编辑并备份。下次启动可选择要复制的资料目录，现有资料库会保留。",
                    "下次启动时选择", {
                        val ok = prefs(activity).edit().putBoolean(REQUESTED, true).commit()
                        close()
                        Toast.makeText(activity, if (ok) "已设置，请在保存后重新启动森屿。" else "无法保存，请检查剩余空间。", Toast.LENGTH_LONG).show()
                    }, "取消", { close() })
            } }
        }
    }
}

private class SafLibrarySource(context: Context, private val tree: Uri) : LibrarySource {
    private val resolver = context.contentResolver

    override fun children(id: String): List<LibraryDocument> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
        val fields = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE, Document.COLUMN_FLAGS)
        return resolver.query(uri, fields, null, null, null)?.use { cursor ->
            check(!cursor.extras.getBoolean(DocumentsContract.EXTRA_LOADING))
            check(!cursor.extras.containsKey(DocumentsContract.EXTRA_ERROR))
            buildList {
                while (cursor.moveToNext()) {
                    check(cursor.getInt(4) and Document.FLAG_PARTIAL == 0)
                    add(LibraryDocument(cursor.getString(0), cursor.getString(1),
                        cursor.getString(2) == Document.MIME_TYPE_DIR,
                        if (cursor.isNull(3)) null else cursor.getLong(3).takeIf { it >= 0L }))
                }
            }
        } ?: error("无法读取资料目录")
    }

    override fun open(id: String): InputStream =
        resolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, id))
            ?: error("无法打开资料文件")
}
