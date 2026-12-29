package chat.gryt.app

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkCardsTest {
    @Test
    fun aMessageThatIsOnlyACardHasNoBlocks() {
        val text = "https://gryt.chat/invite?host=a.example&code=x"
        assertTrue(ChatMessage("1", "c", "s", "Finch", text, blocks = emptyList()).cardOnly)
        assertFalse(ChatMessage("1", "c", "s", "Finch", text).cardOnly)
    }

    @Test
    fun theTwitchPageIsWiderThanTheCard() {
        assertTrue(playerPage("https://a.example/?a=1&b=2", 640).contains("content=\"width=640\""))
        assertTrue(playerPage("https://a.example/").contains("width=device-width"))
    }
}
