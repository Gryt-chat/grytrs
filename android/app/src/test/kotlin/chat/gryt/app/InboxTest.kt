package chat.gryt.app

import androidx.compose.ui.text.SpanStyle
import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Test

class InboxTest {
    private val now = Instant.parse("2026-12-27T12:00:00Z")

    @Test
    fun timesAreShort() {
        val times = listOf("2026-12-27T11:59:30Z", "2026-12-27T11:15:00Z", "2026-12-26T23:00:00Z", "2026-12-25T12:00:00Z", "2026-12-01T12:00:00Z", null)
        assertEquals(listOf("now", "45m", "13h", "2d", "3w", ""), times.map { shortAgo(it, now) })
    }

    @Test
    fun pinsComeFirstAndAHiddenChatComesBackWhenSomebodyWrites() {
        val chats = listOf("a" to "3", "b" to "2", "c" to "1")
        val rows = { pins: List<String>, hidden: Map<String, String> -> dmRows(chats, pins, hidden, { it.first }, { it.second }).map { it.first } }
        assertEquals(listOf("c", "a", "b"), rows(listOf("c", "gone"), emptyMap()))
        assertEquals(listOf("a", "c"), rows(emptyList(), mapOf("b" to "2")))
        assertEquals(listOf("a", "b", "c"), rows(emptyList(), mapOf("b" to "1")))
    }

    @Test
    fun aFoundWordIsTheOnlyMarkedPart() {
        val line = marked("You: ", "a \u0002Co\u0003ffee", SpanStyle())
        assertEquals("You: a Coffee", line.text)
        assertEquals("Co", line.spanStyles.single().let { line.text.substring(it.start, it.end) })
        assertEquals("plain", marked("", "plain", SpanStyle()).text)
    }
}
