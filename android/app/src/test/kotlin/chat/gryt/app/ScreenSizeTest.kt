package chat.gryt.app

import org.junit.Assert.assertEquals
import org.junit.Test

class ScreenSizeTest {
    @Test fun boundsPortraitAndLandscape() {
        assertEquals(720 to 1280, screenSize(1080, 1920))
        assertEquals(1280 to 720, screenSize(1920, 1080))
    }

    @Test fun avoidsUpscalingAndFitsSquareScreens() {
        assertEquals(640 to 480, screenSize(640, 480))
        assertEquals(720 to 720, screenSize(1920, 1920))
    }
}
