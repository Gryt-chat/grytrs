package chat.gryt.app

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class MessagePlacesTest {
    private fun at(minute: Long, sender: String) = ChatMessage("$minute", "c", sender, sender, "hi", createdAt = Instant.parse("2026-01-10T12:00:00Z").plusSeconds(minute * 60).toString())

    @Test
    fun aRunJoinsUntilSomebodyElseTalksOrAPauseComes() {
        val p = messagePlaces(listOf(at(0, "a"), at(1, "a"), at(2, "b"), at(3, "a"), at(20, "a"), at(100, "a")))
        assertEquals(listOf(true, false, true, true, true, true), p.map { it.first })
        assertEquals(listOf(false, true, true, true, true, true), p.map { it.last })
        assertNotNull(p[0].time)
        assertNull(p[4].time)
        assertNotNull(p[5].time)
    }
}
