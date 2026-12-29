package chat.gryt.core

import android.content.Context
import java.io.File
import org.json.JSONObject

data class AccountEntry(val id: String, val name: String, val line: String, val signedIn: Boolean, val signedOut: Boolean, val inUse: Boolean, val beforeRemoving: String)

// The accounts on this phone. What happens to the list is decided in Rust, as on the desktop.
data class AccountList(val active: String, val accounts: List<AccountEntry>, val removing: List<String>, val then: String?) {
    companion object {
        // The one that was here before there were several, with everything where it always was.
        const val FIRST = ""
        private var chosen: String? = null

        fun folder(context: Context) = File(context.filesDir, "gryt-accounts")

        // The same for as long as the app runs, since switching starts it again.
        @Synchronized
        fun inUse(context: Context): String = chosen ?: (runCatching { ask(folder(context), "list").active }.getOrNull() ?: FIRST).also { chosen = it }

        fun newId(): String = answer(JSONObject(mapOf("do" to "new_id"))).getString("id")

        fun ask(folder: File, what: String, vararg with: Pair<String, Any?>): AccountList {
            val said = answer(JSONObject(mapOf("do" to what, "dir" to folder.path, *with)))
            check(!said.has("error")) { said.getString("error") }
            val entries = said.getJSONArray("accounts")
            val removing = said.getJSONArray("removing")
            return AccountList(
                said.getString("active"),
                List(entries.length()) { i ->
                    entries.getJSONObject(i).run { AccountEntry(getString("id"), getString("name"), getString("line"), getBoolean("signed_in"), getBoolean("signed_out"), getBoolean("in_use"), getString("before_removing")) }
                },
                List(removing.length()) { removing.getString(it) },
                said.opt("then") as? String,
            )
        }

        private fun answer(request: JSONObject) = JSONObject(String(checkNotNull(GrytNative.accounts(request.toString().toByteArray())) { "no answer about the accounts" }))
    }
}
