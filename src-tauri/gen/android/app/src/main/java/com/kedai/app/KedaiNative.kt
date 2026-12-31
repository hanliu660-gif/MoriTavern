package com.kedai.app

import android.app.Activity
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.provider.MediaStore
import android.provider.Settings
import android.widget.Toast
import androidx.annotation.Keep
import androidx.core.content.FileProvider
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import java.io.File
import java.lang.ref.WeakReference

/**
 * Kedai 原生能力桥接(供 Rust 侧经 JNI 调用)。
 *
 * 与 [KeystoreBridge] 同一模式:Rust 只做字符串进出,Kotlin 侧封装 Android API。
 * 能力:
 *   - openExternal(url):用系统浏览器打开外链。WebView 里 `target=_blank` 在
 *     Android 上没有新窗口处理,会被当作当前页导航,把 SPA 界面顶掉且返回键无处可退;
 *     改为交给系统浏览器,行为与桌面一致。
 *   - shareFileFromPath(payload):把导出内容写入缓存目录后经 FileProvider 弹系统分享选单。
 *     Android 的文件保存是 SAF(content:// URI)语义,插件 fs 的路径写入不适用;
 *     「写缓存 + 分享」是移动端导出 JSON 的标准做法。
 *   - startKeepAlive() / stopKeepAlive():启停前台服务,避免生成回复在切后台/锁屏后
 *     被系统冻结或回收。
 *   - showStartupError(message):启动失败时展示原生对话框(Android 不能走
 *     std::process::exit,退出时 WebView 静态析构会触发 FORTIFY abort)。
 *   - restartApp():数据位置切换后的原生重启(安排 launcher Intent 后由 Rust `_exit`)。
 *
 * 入参约定(与 server-rs/src/services/native_bridge_android.rs 对齐):
 *   - openExternal:入参即 URL;
 *   - shareFileFromPath:入参为 "文件名\u{1f}暂存路径"(US 单元分隔符);
 *   - saveFileToDownloads:入参为名称和暂存路径,返回实际落盘位置的描述;
 *   - showStartupError:入参为错误正文;
 *   - keepalive_* 与 restartApp:入参为空串。
 * 全部返回 "" 表成功(除 saveFileToDownloads 返回位置描述);异常抛出由 Rust 侧转为错误。
 *
 * ⚠️ 混淆约束:本类被 native 按名调用(FindClass / CallStaticMethod),
 * release 的 R8 若重命名会导致运行时失败。双保险:`@Keep` 注解 +
 * app/proguard-rules.pro 里 `-keep class com.kedai.app.KedaiNative { *; }`。
 */
@Keep
object KedaiNative {
    private const val SEP = '\u001f'

    /** 应用上下文(在 MainActivity.onCreate 中注入) */
    @Volatile
    private var appContext: Context? = null

    /**
     * 当前前台 Activity 的弱引用:展示启动失败对话框必须用 Activity 作 Context,
     * applicationContext 会抛 BadTokenException。弱引用避免静态单例泄漏 Activity。
     */
    @Volatile
    private var activityRef: WeakReference<Activity>? = null

    /**
     * Rust 启动失败可能早于 MainActivity.attach(上下文尚未注入):先存下错误,
     * 等 attach 后补弹,避免「后端起不来 + 无任何提示」的空白窗口。
     */
    @Volatile
    private var pendingStartupError: String? = null

    /** 由 MainActivity 在启动时注入应用上下文(未注入时抛异常,由 Rust 侧转成可见错误) */
    fun attach(context: Context) {
        appContext = context.applicationContext
        if (context is Activity) {
            activityRef = WeakReference(context)
        }
        pendingStartupError?.let { message ->
            pendingStartupError = null
            showStartupError(message)
        }
    }

    private fun requireContext(): Context =
        appContext ?: throw IllegalStateException("KedaiNative 未初始化:MainActivity 未注入 Context")

    /** 可用于弹窗的 Activity;已 finish/destroy 时返回 null。 */
    private fun activityOrNull(): Activity? {
        val activity = activityRef?.get() ?: return null
        return if (activity.isFinishing || activity.isDestroyed) null else activity
    }

    /** 仅供启动期后台线程等待用户选择，不能在 UI 线程调用。 */
    @JvmStatic
    @Keep
    fun awaitLibrary(appData: String): String =
        LegacyLibraryGate.awaitLibrary(requireContext(), appData)

    @JvmStatic
    @Keep
    fun activateLibrary(id: String): String =
        LegacyLibraryGate.activate(requireContext(), id)

    @JvmStatic
    @Keep
    fun requestLegacyLibraryImport(): String {
        LegacyLibraryGate.request()
        return ""
    }

    /** 用系统浏览器打开外链 */
    @JvmStatic
    @Keep
    fun openExternal(url: String): String {
        val trimmed = url.trim()
        val uri = Uri.parse(trimmed)
        require((uri.scheme == "http" || uri.scheme == "https") && !uri.host.isNullOrBlank()) {
            "仅允许打开有效的网页链接"
        }
        val intent = Intent(Intent.ACTION_VIEW, uri).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        requireContext().startActivity(intent)
        return ""
    }

    /** 仅接受应用私有缓存下由后端创建的导出与备份临时文件。 */
    private fun requireAppTempFile(context: Context, srcPath: String): File {
        val src = File(srcPath).canonicalFile
        val cache = context.cacheDir.canonicalFile
        val parent = src.parentFile
        val isExport = parent == File(cache, "exports_tmp")
        val isBackup = parent?.parentFile == cache && parent.name.startsWith(".mori-rollback-") &&
            src.extension == "mori"
        if ((!isExport && !isBackup) || !src.isFile) {
            throw IllegalArgumentException("拒绝导出非应用暂存目录的文件")
        }
        return src
    }

    /** 清洗导出文件名（去掉路径分隔符与 Windows/Android 非法字符） */
    private fun sanitizeExportName(rawName: String): String {
        val cleaned = rawName
            .replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001f]"), "_")
            .trim()
            .trim('.')
        if (cleaned.isEmpty()) throw IllegalArgumentException("导出文件名不能为空")
        return cleaned
    }

    /**
     * 把任意二进制/文本暂存文件写入设备公共「下载/MoriTavern」目录（零 JNI 体积上限），
     * 返回实际落盘位置的可读描述（如 "下载/MoriTavern/矢车菊.png"）。
     * 入参：`目标文件名\u001f暂存文件绝对路径`。完成后自动清理暂存文件。
     */
    @JvmStatic
    @Keep
    fun saveFileToDownloads(payload: String): String {
        val idx = payload.indexOf(SEP)
        if (idx < 0) throw IllegalArgumentException("导出参数格式错误")
        val name = sanitizeExportName(payload.substring(0, idx))
        val srcPath = payload.substring(idx + 1).trim()
        val context = requireContext()
        val srcFile = requireAppTempFile(context, srcPath)
        val mime = guessMimeType(name)

        try {
            val relDir = Environment.DIRECTORY_DOWNLOADS + File.separator + "MoriTavern"
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                put(MediaStore.MediaColumns.MIME_TYPE, mime)
                put(MediaStore.MediaColumns.RELATIVE_PATH, relDir)
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val resolver = context.contentResolver
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: error("系统下载目录不可写")
            try {
                val expected = srcFile.length()
                val copied = resolver.openOutputStream(uri)?.use { out ->
                    srcFile.inputStream().use { inp -> inp.copyTo(out) }
                } ?: error("无法打开下载目录写入流")
                check(copied == expected) { "导出文件写入不完整" }
                values.clear()
                values.put(MediaStore.MediaColumns.IS_PENDING, 0)
                check(resolver.update(uri, values, null, null) == 1) { "系统未确认导出文件已发布" }
                val columns = arrayOf(
                    MediaStore.MediaColumns.DISPLAY_NAME,
                    MediaStore.MediaColumns.SIZE,
                    MediaStore.MediaColumns.IS_PENDING,
                    MediaStore.MediaColumns.RELATIVE_PATH,
                )
                val actualName = resolver.query(uri, columns, null, null, null)?.use { c ->
                    check(c.count == 1 && c.moveToFirst()) { "无法核对导出文件" }
                    check(!c.isNull(1) && c.getLong(1) == expected && !c.isNull(2) && c.getInt(2) == 0) {
                        "系统未确认完整导出"
                    }
                    check(c.getString(3)?.trimEnd('/') == relDir) { "下载目录回执不一致" }
                    c.getString(0)?.takeIf { DownloadReceipt.accepts(name, it) }
                } ?: error("系统更改了导出文件的格式或未返回有效文件名，请检查下载目录后重试")
                return "下载/MoriTavern/$actualName"
            } catch (e: Exception) {
                runCatching { resolver.delete(uri, null, null) }
                throw e
            }
        } finally {
            runCatching { srcFile.delete() }
        }
    }

    /**
     * 把任意二进制/文本暂存文件交给系统分享选单（支持 PNG/JSON/HTML/MD 等全部格式）。
     * 入参：`目标文件名\u001f暂存文件绝对路径`。
     */
    @JvmStatic
    @Keep
    fun shareFileFromPath(payload: String): String {
        val idx = payload.indexOf(SEP)
        if (idx < 0) throw IllegalArgumentException("分享参数格式错误")
        val safeName = sanitizeExportName(payload.substring(0, idx))
        val srcPath = payload.substring(idx + 1).trim()
        val context = requireContext()
        val srcFile = requireAppTempFile(context, srcPath)

        ShareExport.send(context.cacheDir, safeName, srcFile) { target ->
            val uri: Uri = FileProvider.getUriForFile(
                context,
                context.packageName + ".fileprovider",
                target,
            )
            val intent = Intent(Intent.ACTION_SEND).apply {
                type = guessMimeType(safeName)
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_SUBJECT, safeName)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val chooser = Intent.createChooser(intent, "导出到").apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(chooser)
        }
        return "已调起系统分享：$safeName"
    }

    /** 启动前台服务(生成回复保活);重复调用幂等 */
    @JvmStatic
    @Keep
    fun startKeepAlive(): String {
        KeepAliveService.start(requireContext())
        return ""
    }

    /** 停止前台服务保活;重复调用幂等 */
    @JvmStatic
    @Keep
    fun stopKeepAlive(): String {
        KeepAliveService.stop(requireContext())
        return ""
    }

    /**
     * 启动失败时展示原生对话框。
     *
     * Rust 侧在 Android 上不能调用 AppHandle::exit:它会走 std::process::exit,
     * 退出时 hwui/WebView 的静态析构会锁一个已销毁的互斥量(Android 14/15 FORTIFY abort)。
     * 这里只负责展示;用户点「退出」时用 Process.killProcess(SIGKILL,不跑静态析构)。
     */
    @JvmStatic
    @Keep
    fun showStartupError(message: String): String {
        val activity = activityOrNull()
        if (activity == null) {
            // 极端情况(Activity 已销毁):至少用 Toast 给出原因;不抛异常,避免
            // Rust 侧在错误路径上再触发一次退出崩溃。
            val context = appContext
            if (context != null) {
                Handler(Looper.getMainLooper()).post {
                    Toast.makeText(context, "MoriTavern 启动失败:$message", Toast.LENGTH_LONG).show()
                }
            }
            return ""
        }
        Handler(Looper.getMainLooper()).post {
            try {
                MaterialAlertDialogBuilder(activity)
                    .setTitle("MoriTavern 启动失败")
                    .setMessage(message)
                    .setCancelable(false)
                    .setPositiveButton("退出") { _, _ ->
                        // 不能用 System.exit:它同样跑 atexit/静态析构,会触发同一 FORTIFY abort。
                        Process.killProcess(Process.myPid())
                    }
                    .show()
            } catch (_: Throwable) {
                Toast.makeText(activity, "MoriTavern 启动失败:$message", Toast.LENGTH_LONG).show()
            }
        }
        return ""
    }

    /**
     * 原生重启:安排 launcher Intent,600ms 后由系统拉起新进程。
     *
     * 调用方(Rust)紧接着会 `_exit(0)`;不能走 Tauri 的 process::restart,原因同
     * [showStartupError]。用 AlarmManager 而不是直接 startActivity,是为了让旧进程
     * 先干净退出,避免同一进程内 Activity 复用导致数据根仍是旧值。
     */
    @JvmStatic
    @Keep
    fun restartApp(): String {
        val context = requireContext()
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)
            ?: throw IllegalStateException("找不到 MoriTavern 的启动入口")
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val pending = PendingIntent.getActivity(
            context,
            0,
            launch,
            PendingIntent.FLAG_CANCEL_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val alarm = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        alarm.set(AlarmManager.RTC, System.currentTimeMillis() + 600L, pending)
        return ""
    }

    /** 后台生成完成时推送原生系统通知（点通知直达主窗口；Android 13+ 未授通知权限时静默跳过） */
    @JvmStatic
    @Keep
    fun notifyReply(payload: String): String {
        val context = requireContext()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                android.Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) return ""
        }
        val idx = payload.indexOf(SEP)
        val title = (if (idx >= 0) payload.substring(0, idx) else payload).trim().ifEmpty { "MoriTavern 回复完成" }
        val body = (if (idx >= 0) payload.substring(idx + 1) else "").trim().ifEmpty { "点击返回查看最新回复" }
        val manager = context.getSystemService(NotificationManager::class.java) ?: return ""
        val channelId = "moritavern.reply"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && manager.getNotificationChannel(channelId) == null) {
            val ch = NotificationChannel(channelId, "回复提醒", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "MoriTavern 后台生成完成时弹出通知提醒"
            }
            manager.createNotificationChannel(ch)
        }
        val launchIntent = context.packageManager.getLaunchIntentForPackage(context.packageName)?.apply {
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        }
        val piFlags = PendingIntent.FLAG_UPDATE_CURRENT or
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) PendingIntent.FLAG_IMMUTABLE else 0
        val pendingIntent = launchIntent?.let { PendingIntent.getActivity(context, 0x4D54, it, piFlags) }
        val notification = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .apply { if (pendingIntent != null) setContentIntent(pendingIntent) }
            .build()
        manager.notify(0x4D54, notification)
        return ""
    }

    /** 返回应用私有缓存目录绝对路径（供应用内更新下载 APK，已由 file_paths.xml cache-path 覆盖） */
    @JvmStatic
    @Keep
    fun getCacheDirPath(): String {
        val dir = File(requireContext().cacheDir, "updates").apply { mkdirs() }
        return dir.absolutePath
    }

    /**
     * 拉起系统原生 APK 覆盖安装界面（仅允许安装本应用 cacheDir/updates 下已通过 SHA-256 校验的 APK）。
     * 返回值：
     *   - "need_permission": Android 8+ 尚未授予「安装未知应用」权限，已打开对应设置页引导开启；
     *   - "started": 已成功拉起系统安装确认弹窗。
     */
    @JvmStatic
    @Keep
    fun installApk(apkPath: String): String {
        val context = requireContext()
        val updatesRoot = File(context.cacheDir, "updates").canonicalFile
        val apkFile = File(apkPath).canonicalFile
        if (!apkFile.path.startsWith(updatesRoot.path + File.separator) || !apkFile.isFile) {
            throw IllegalArgumentException("拒绝安装非更新缓存目录的 APK 路径")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !context.packageManager.canRequestPackageInstalls()) {
            val permIntent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:" + context.packageName),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(permIntent)
            return "need_permission"
        }
        val uri: Uri = FileProvider.getUriForFile(
            context,
            context.packageName + ".fileprovider",
            apkFile,
        )
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
        return "started"
    }

    /** 按扩展名猜 MIME;涵盖文本/聊天/角色卡/插画/压缩包导出格式 */
    private fun guessMimeType(name: String): String = when (name.substringAfterLast('.', "").lowercase()) {
        "txt", "log", "csv" -> "text/plain"
        "md" -> "text/markdown"
        "patch", "diff" -> "text/x-patch"
        "json" -> "application/json"
        "jsonl", "ndjson" -> "application/x-ndjson"
        "html", "htm" -> "text/html"
        "xml" -> "text/xml"
        "png" -> "image/png"
        "jpg", "jpeg" -> "image/jpeg"
        "webp" -> "image/webp"
        "gif" -> "image/gif"
        "svg" -> "image/svg+xml"
        "zip" -> "application/zip"
        "pdf" -> "application/pdf"
        else -> "application/octet-stream"
    }
}
