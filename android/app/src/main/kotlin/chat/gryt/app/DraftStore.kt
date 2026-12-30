package chat.gryt.app

import android.content.Context
import chat.gryt.core.AccountList
import android.util.AtomicFile
import java.io.File
import java.io.FileNotFoundException
import java.security.MessageDigest
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

internal fun draftKey(server: JoinedServer, user: String, channel: String, thread: String?): String {
    val components = listOf(server.host, server.secure.toString(), user, channel, thread)
    val key = components.joinToString("") { if (it == null) "-" else "${it.length}:$it" }
    return MessageDigest.getInstance("SHA-256").digest(key.toByteArray()).joinToString("") { "%02x".format(it) }
}

class DraftStore(context: Context, server: JoinedServer, user: String, channel: String, thread: String?) {
    private val directory = folder(context, AccountList.inUse(context))
    private val file = File(directory, draftKey(server, user, channel, thread))
    private val cache = context.cacheDir.canonicalFile
    private var pending: java.util.concurrent.ScheduledFuture<*>? = null
    private var blocked = false
    class Saved(val text: String, val files: List<StagedFile>, val incomplete: Boolean)

    fun load(): Saved? {
        val raw = synchronized(lock) {
            latest[file] ?: try {
                String(AtomicFile(file).readFully())
            } catch (_: FileNotFoundException) {
                return null
            } catch (_: java.io.IOException) {
                blocked = true
                return Saved("", emptyList(), true)
            }
        }
        return try {
            val value = JSONObject(raw)
            val files = value.getJSONArray("files")
            val restored = files.objects().mapNotNull { item ->
                val path = File(item.getString("path")).canonicalFile
                if (path.parentFile?.parentFile != cache || !path.isFile) null
                else StagedFile(item.getString("name"), item, null)
            }
            Saved(value.getString("text"), restored, value.optBoolean("sending") || restored.size != files.length())
        } catch (_: Exception) {
            blocked = true
            Saved("", emptyList(), true)
        }
    }

    fun save(text: String, files: List<StagedFile>, sending: Boolean, flush: Boolean) {
        if (blocked) return
        val data = JSONObject().put("text", text).put("files", JSONArray(files.map { it.json })).put("sending", sending).toString()
        val empty = text.isEmpty() && files.isEmpty()
        synchronized(lock) {
            pending?.cancel(false)
            latest[file] = data
            pending = writer.schedule({
                synchronized(lock) {
                    if (latest[file] === data) {
                        val target = AtomicFile(file)
                        try {
                            if (empty) target.delete() else {
                                directory.mkdirs()
                                val out = target.startWrite()
                                try {
                                    out.write(data.toByteArray())
                                    target.finishWrite(out)
                                } catch (failure: java.io.IOException) {
                                    target.failWrite(out)
                                    throw failure
                                }
                            }
                            latest.remove(file)
                        } catch (_: java.io.IOException) {
                            android.util.Log.w("Gryt", "Draft could not be saved")
                        }
                    }
                }
            }, if (flush) 0L else 350L, TimeUnit.MILLISECONDS)
        }
    }

    companion object {
        fun folder(context: Context, account: String) =
            File(context.noBackupFilesDir, if (account == AccountList.FIRST) "channel-drafts" else "gryt-accounts/$account/channel-drafts")

        private val writer = ScheduledThreadPoolExecutor(1).apply { removeOnCancelPolicy = true }
        private val lock = Any()
        private val latest = mutableMapOf<File, String>()
    }
}
