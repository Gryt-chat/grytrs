package chat.gryt.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.UUID

class ChannelDraft {
    private var revision = 0L
    private var content by mutableStateOf("")
    var text: String
        get() = content
        set(value) {
            if (value != content) revision++
            content = value
        }
    var staged by mutableStateOf(emptyList<StagedFile>())
    var problem by mutableStateOf<String?>(null)
    private class Attempt(val id: String, val revision: Long, val files: List<StagedFile>, val reply: String?)
    private var pending by mutableStateOf<Attempt?>(null)
    val uploading get() = pending != null

    fun begin(reply: String?): String {
        check(!uploading)
        val id = UUID.randomUUID().toString()
        pending = Attempt(id, revision, staged, reply)
        problem = null
        return id
    }

    fun finish(id: String, error: String?, reply: String?): Boolean {
        val sent = pending?.takeIf { it.id == id } ?: return false
        pending = null
        problem = error
        if (error != null) return false
        val unchanged = revision == sent.revision && staged == sent.files && sent.reply == reply
        staged = staged - sent.files.toSet()
        if (unchanged) text = ""
        return unchanged
    }

    fun interrupt() {
        pending?.let { finish(it.id, "Sending was interrupted. Check the conversation before retrying.", null) }
    }
}
