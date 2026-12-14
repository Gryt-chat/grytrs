package chat.gryt.app

import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.geometry.Offset
import org.junit.Assert.*
import org.junit.Test

class MediaTest {
    @Test fun fitAndRotationLimitBothAxes() {
        val view = IntSize(400, 400)
        val pan = Offset(600f, -800f)
        assertEquals(Offset(200f, 0f), boundedPan(IntSize(800, 400), view, 2f, pan))
        assertEquals(Offset(0f, -200f), boundedPan(IntSize(400, 800), view, 2f, pan))
        assertEquals(Offset.Zero, boundedPan(view, view, 1f, pan))
    }

    @Test fun onlyGeneratedAvatarUrlsAreFetched() {
        val url = "https://cdn.discordapp.com/avatars/123/a_abc.png?size=64"
        assertTrue(avatarAddress.matches(url))
        assertFalse(avatarAddress.matches(url.replace(".com", ".com.example")))
        assertFalse(avatarAddress.matches(url.replace("123", "..")))
        assertFalse(avatarAddress.matches(url + "&extra=1"))
    }
}
