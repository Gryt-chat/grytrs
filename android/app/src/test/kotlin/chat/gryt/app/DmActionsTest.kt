package chat.gryt.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DmActionsTest {
    private fun by(id: String) = ChatMessage("m", "c", id, id, "Hi")

    @Test fun theMenuStaysOnTheScreen() {
        assertEquals(226f to 1f, holdSpot(300f, 40f, 74f, 250f, 12f, 8f, 760f))
        assertEquals(760f - 74 - 40 - 12 - 250 to 1f, holdSpot(700f, 40f, 74f, 250f, 12f, 8f, 760f))
        val (top, scale) = holdSpot(-200f, 1200f, 74f, 250f, 12f, 8f, 760f)
        assertTrue(top in 7.9f..8.1f && scale < 1f)
    }

    @Test fun aReplySaysWhoItAnswers() {
        assertEquals("You replied", replyLabel(by("me"), by("Otter"), "me", false))
        assertEquals("Replied to you", replyLabel(by("Otter"), by("me"), "me", false))
        assertEquals("You replied to yourself", replyLabel(by("me"), by("me"), "me", false))
        assertEquals("Otter replied to Swift", replyLabel(by("Otter"), by("Swift"), "me", true))
        assertEquals("Replied to a message", replyLabel(by("Otter"), null, "me", false))
    }
}
