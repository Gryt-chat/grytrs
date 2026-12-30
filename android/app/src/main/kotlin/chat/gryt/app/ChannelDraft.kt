package chat.gryt.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.gryt.core.tr
import java.util.UUID

class ChannelDraft(private val disk: DraftStore? = null) {
    private var revision = 0L
    private var content by mutableStateOf("")
    var text: String
        get() = content
        set(value) {
            if (value != content) {
                revision++
                content = value
                save()
            }
        }
    private var files by mutableStateOf(emptyList<StagedFile>())
    var staged: List<StagedFile>
        get() = files
        set(value) {
            if (files != value) {
                files = value
                save()
            }
        }
    var problem by mutableStateOf<String?>(null)
    private class Attempt(val id: String, val revision: Long, val files: List<StagedFile>, val reply: String?)
    private var pending by mutableStateOf<Attempt?>(null)
    val uploading get() = pending != null

    init {
        disk?.load()?.let { saved ->
            content = saved.text
            files = saved.files
            if (saved.incomplete) problem = tr("Check the previous send and reattach any missing files.")
        }
    }

    private fun save(flush: Boolean = false) {
        disk?.save(content, files, uploading, flush)
    }

    fun flush() = save(true)

    fun begin(reply: String?): String {
        check(!uploading)
        val id = UUID.randomUUID().toString()
        pending = Attempt(id, revision, staged, reply)
        problem = null
        flush()
        return id
    }

    fun finish(id: String, error: String?, reply: String?): Boolean {
        val sent = pending?.takeIf { it.id == id } ?: return false
        pending = null
        problem = error
        if (error != null) {
            flush()
            return false
        }
        val unchanged = revision == sent.revision && staged == sent.files && sent.reply == reply
        staged = staged - sent.files.toSet()
        if (unchanged) text = ""
        flush()
        return unchanged
    }

    fun interrupt() {
        pending?.let { finish(it.id, tr("Sending was interrupted. Check the conversation before retrying."), null) }
    }
}
