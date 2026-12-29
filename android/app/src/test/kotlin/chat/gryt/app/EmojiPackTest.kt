package chat.gryt.app

import java.io.File
import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EmojiPackTest {
    @Test fun knowsTonedJoinedKeycapAndFlagEmoji() {
        val pack = EmojiPack(ByteBuffer.wrap(File("../../crates/gryt-desktop/assets/emoji/fluent-color.pack").readBytes()))
        assertTrue(pack.size > 3000)
        for (emoji in listOf("😊", "👋🏽", "🧑‍💻", "❤️", "1️⃣", "🇳🇴", "🏴")) assertTrue(emoji, pack.has(emoji))
        for (plain in listOf("1", "a", "é", "#")) assertFalse(plain, pack.has(plain))
        assertEquals("ftyp", pack.picture("🔥")!!.copyOfRange(4, 8).decodeToString())
    }

    @Test fun findsAServersOwnEmoji() {
        assertEquals(listOf(3..8, 9..14), serverSpans("hi :spin::spin: 12:30:45 :nope:", setOf("spin")))
        assertEquals(listOf(5..10), serverSpans(":nope:spin:", setOf("spin")))
    }
}
