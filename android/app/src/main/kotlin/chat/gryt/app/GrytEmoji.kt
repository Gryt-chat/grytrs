package chat.gryt.app

import android.content.Context
import android.graphics.BitmapFactory
import android.icu.lang.UCharacter
import android.icu.lang.UProperty
import android.icu.text.BreakIterator
import android.os.Build
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.em
import chat.gryt.core.msg
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

val EMOJI_CREDIT = msg("Emoji from Microsoft Fluent Emoji (MIT). Flags from Twemoji, © Twitter, Inc and other contributors, CC-BY 4.0.")

// crates/gryt-desktop/src/emoji_pack.rs: a table of emoji without U+FE0F, then an AVIF for each.
class EmojiPack(private val data: ByteBuffer) {
    private val entries = HashMap<String, IntArray>()
    private val blobs: Int
    val size get() = entries.size

    init {
        data.order(ByteOrder.LITTLE_ENDIAN)
        require(ByteArray(4).also { data.position(0); data.get(it) }.decodeToString() == "GEMJ" && data.get(4).toInt() == 1) { "emoji pack" }
        var at = 12
        repeat(data.getInt(8)) {
            val key = ByteArray(data.get(at).toInt() and 0xff)
            data.position(at + 1)
            data.get(key)
            at += 1 + key.size
            entries[key.decodeToString()] = intArrayOf(data.getInt(at), data.getInt(at + 4))
            at += 8
        }
        blobs = at
    }

    // A bare digit is in the table's keycaps only together with its frame.
    fun has(emoji: String) = !(emoji.length == 1 && emoji[0].code < 128) && key(emoji) in entries

    fun picture(emoji: String): ByteArray? {
        val (at, length) = entries[key(emoji)] ?: return null
        val copy = data.duplicate()
        copy.position(blobs + at)
        return ByteArray(length).also(copy::get)
    }

    companion object { fun key(emoji: String) = emoji.replace("\uFE0F", "") }
}

// Gryt's own emoji, from the picture file the desktop app ships. One it lacks falls back to the system's.
object GrytEmoji {
    // The pictures are AVIF, which Android reads from version 12.
    val supported = Build.VERSION.SDK_INT >= 31
    var on by mutableStateOf(false)
    private var pack: EmojiPack? = null
    // The whole set is over 200 MB unpacked.
    private val drawn = object : LruCache<String, ImageBitmap>(24 shl 20) { override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4 }

    fun load(context: Context, style: String?) {
        if (!supported) return
        if (pack == null) pack = runCatching {
            context.assets.openFd("fluent-color.pack").use { f -> f.createInputStream().channel.map(java.nio.channels.FileChannel.MapMode.READ_ONLY, f.startOffset, f.length) }
        }.map(::EmojiPack).getOrNull()
        on = pack != null && style != "system"
    }

    fun has(emoji: String) = pack?.has(emoji) == true
    fun ready(emoji: String) = drawn[EmojiPack.key(emoji)]

    fun image(emoji: String): ImageBitmap? = ready(emoji) ?: pack?.picture(emoji)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap()?.also { drawn.put(EmojiPack.key(emoji), it) }

    // In a text, a lone ©, ™ or ↔ is a letter unless U+FE0F says it's an emoji.
    private fun isPicture(c: String) = c.codePointCount(0, c.length) > 1 || UCharacter.hasBinaryProperty(c.codePointAt(0), UProperty.EMOJI_PRESENTATION)

    // Where the emoji this set can draw are in a text.
    fun spans(text: String): List<IntRange> {
        if (text.none { it.code >= 0x203C }) return emptyList()
        val letters = BreakIterator.getCharacterInstance().apply { setText(text) }
        val found = mutableListOf<IntRange>()
        var from = letters.first()
        var to = letters.next()
        while (to != BreakIterator.DONE) {
            text.substring(from, to).let { if (isPicture(it) && has(it)) found += from until to }
            from = to
            to = letters.next()
        }
        return found
    }

    val inline = { emoji: String ->
        InlineTextContent(Placeholder(1.2.em, 1.2.em, PlaceholderVerticalAlign.TextCenter)) {
            var picture by remember(emoji) { mutableStateOf(ready(emoji)) }
            // Decoded off the main thread, so a page of them doesn't stop the scroll.
            LaunchedEffect(emoji) { if (picture == null) picture = withContext(Dispatchers.Default) { image(emoji) } }
            picture?.let { Image(it, null, Modifier.fillMaxSize()) }
        }
    }
}

// The open server's own emoji: which :names: it has, and their pictures.
class ServerEmoji(val urls: Map<String, String>, val picture: (String) -> ImageBitmap?)

val LocalServerEmoji = compositionLocalOf { ServerEmoji(emptyMap()) { null } }
@Composable
fun WithServerEmoji(shell: Shell, content: @Composable () -> Unit) =
    WithServerEmoji(shell, shell.openDm?.takeIf { shell.tab == Tab.Messages }?.let { shell.connections[it.host] } ?: shell.connection, content)

// A list with chats from several servers says for each row whose emoji its names mean.
@Composable
fun WithServerEmoji(shell: Shell, on: ServerConnection?, content: @Composable () -> Unit) {
    val urls = on?.customEmojis.orEmpty()
    CompositionLocalProvider(LocalServerEmoji provides remember(urls) { ServerEmoji(urls, shell::movingImage) }, content = content)
}

private val SHORTCODE = Regex(":([A-Za-z0-9_+-]+):")

fun serverSpans(text: String, names: Set<String>): List<IntRange> {
    if (names.isEmpty() || ':' !in text) return emptyList()
    val found = mutableListOf<IntRange>()
    var from = 0
    while (true) {
        val m = SHORTCODE.find(text, from) ?: return found
        if (m.groupValues[1] in names) { found += m.range; from = m.range.last + 1 } else from = m.range.last
    }
}

// The words with each emoji swapped for a place its picture goes, or null when there's nothing to swap. Code stays as it's written.
fun drawnEmoji(text: AnnotatedString, own: Boolean, server: ServerEmoji): Pair<AnnotatedString, Map<String, InlineTextContent>>? {
    val code = text.spanStyles.filter { it.item.fontFamily == FontFamily.Monospace }
    val spans = ((if (own) GrytEmoji.spans(text.text) else emptyList()) + serverSpans(text.text, server.urls.keys))
        .filter { span -> code.none { it.start <= span.first && span.last < it.end } }.sortedBy { it.first }.ifEmpty { return null }
    val used = spans.map { text.text.substring(it) }.distinct()
    val words = buildAnnotatedString {
        var from = 0
        for (span in spans) {
            append(text.subSequence(from, span.first))
            appendInlineContent(text.text.substring(span), text.text.substring(span))
            from = span.last + 1
        }
        append(text.subSequence(from, text.length))
    }
    return words to used.associateWith { src ->
        server.urls[src.trim(':')]?.let { url ->
            InlineTextContent(Placeholder(1.2.em, 1.2.em, PlaceholderVerticalAlign.TextCenter)) { server.picture(url)?.let { Image(it, null, Modifier.fillMaxSize()) } }
        } ?: GrytEmoji.inline(src)
    }
}
