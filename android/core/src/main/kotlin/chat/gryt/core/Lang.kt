package chat.gryt.core

import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

data class Language(val code: String, val name: String)

// state is away, getting, failed, here or wanted, which needs translators before anybody can use it.
data class LanguageOffer(val code: String, val name: String, val english: String, val hello: String, val done: Int, val size: String, val state: String, val percent: Int)

fun languageOffers(list: JSONArray) = List(list.length()) {
    list.getJSONObject(it).run { LanguageOffer(getString("code"), getString("name"), getString("english"), getString("hello"), getInt("done"), getString("size"), getString("state"), optInt("percent")) }
}

object Lang {
    @Volatile private var lines: Map<String, List<String>> = emptyMap()
    @Volatile var code = "en"
        private set
    // The phone's own language, or the nearest there is.
    var spoken = "en"
        private set
    // The phone's own language may still arrive.
    var settling = false
        private set
    var offers = emptyList<LanguageOffer>()
        private set
    // The ones that are here.
    var languages = listOf(Language("en", "English"))
        private set

    // "system" or a code, from the next tr on. Whatever is on screen has to be drawn again.
    // Java's own dates and numbers follow the default locale, so that changes too, with the phone's region.
    // dir is theme_store's. True when the texts are other ones than before.
    fun set(choice: String, system: List<Locale>, dir: String, unfinished: Boolean = false): Boolean {
        val ask = JSONObject(mapOf("choice" to choice, "system" to system.map { it.toLanguageTag() }, "unfinished" to unfinished, "dir" to dir))
        val answer = GrytNative.lang(ask.toString().toByteArray())?.let { JSONObject(String(it)) } ?: return false
        val before = lines
        val strings = answer.getJSONObject("lines")
        lines = strings.keys().asSequence().associateWith { key -> strings.getJSONArray(key).let { a -> List(a.length()) { a.getString(it) } } }
        code = answer.getString("code")
        settling = answer.getBoolean("settling")
        spoken = answer.getString("spoken")
        offers = languageOffers(answer.getJSONArray("offers"))
        languages = answer.getJSONArray("languages").let { a -> List(a.length()) { a.getJSONObject(it).run { Language(getString("code"), getString("name")) } } }
        val spoken = Locale.forLanguageTag(code.removeSuffix("-XA"))
        val phone = system.firstOrNull() ?: spoken
        Locale.setDefault(if (phone.language == spoken.language) phone else Locale.Builder().setLocale(spoken).apply { if (spoken.country.isEmpty()) setRegion(phone.country) }.build())
        return lines != before
    }

    // set tells what's left.
    fun remove(code: String, dir: String) {
        GrytNative.lang(JSONObject(mapOf("remove" to code, "dir" to dir)).toString().toByteArray())
    }

    internal fun forms(context: String, english: String): List<String>? = lines[if (context.isEmpty()) english else "$context\u0004$english"]

    internal fun form(n: Int): Int = GrytNative.langForm(n.toLong())
}

// Marks an English text that sits in a constant or a table. Where it's shown it goes through tr.
fun msg(english: String): String = english

fun tr(english: String): String = trc("", english)

fun trc(context: String, english: String): String = Lang.forms(context, english)?.firstOrNull() ?: english

fun trf(english: String, vararg gaps: Pair<String, Any>): String = fill(tr(english), gaps.toMap())

// {count} is the number itself unless you pass your own.
fun trn(n: Int, one: String, other: String, vararg gaps: Pair<String, Any>): String =
    fill(Lang.forms("", one)?.getOrNull(Lang.form(n)) ?: if (n == 1) one else other, mapOf<String, Any>("count" to n) + gaps)

private val GAP = Regex("\\{([a-z0-9_]+)\\}")

// Left to right in one go, so a name with {count} in it stays as it is.
private fun fill(text: String, gaps: Map<String, Any>): String = GAP.replace(text) { m -> (gaps[m.groupValues[1]] ?: m.value).toString() }
