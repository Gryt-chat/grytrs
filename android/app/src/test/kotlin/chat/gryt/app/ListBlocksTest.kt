package chat.gryt.app

import org.junit.Assert.assertEquals
import org.junit.Test

class ListBlocksTest {
    private val channels = listOf("a", "b", "c", "d", "e").map { Channel(it, it, "text") }
    private fun row(id: String, parent: String? = null) = SidebarRow("s$id", "channel", if (parent == null) 0 else 1, parent, channelId = id)

    private fun shape(rows: List<SidebarRow>, closed: Set<String> = emptySet()) =
        listBlocks(channels, rows) { it in closed }.map { b -> if (b.row.kind == "channel") b.channels.joinToString("") { it.id } else b.row.kind }

    private val rows = listOf(row("a"), row("b"), SidebarRow("line", "separator"), row("gone"), SidebarRow("f", "folder"), row("c", "f"), row("d", "f"), row("e"))

    @Test
    fun `channels next to each other share a card, and a folder's stand apart`() {
        assertEquals(listOf("ab", "separator", "folder", "cd", "e"), shape(rows))
    }

    @Test
    fun `a closed folder keeps its row and hides its channels`() {
        assertEquals(listOf("ab", "separator", "folder", "e"), shape(rows, setOf("f")))
    }

    @Test
    fun `a server with no list of its own shows every channel`() {
        assertEquals(listOf("abcde"), shape(emptyList()))
    }
}
