package chat.gryt.app

import org.junit.Assert.assertEquals
import org.junit.Test

class FoldTest {
    @Test fun verticalAndFlatHingesKeepBothPanesClear() {
        assertEquals(PaneSpace(0, 975, 410, 25), paneSpace(975, 410, 435, true, 320))
        assertEquals(PaneSpace(0, 800, 400, 0), paneSpace(800, 400, 400, true, 320))
    }

    @Test fun compactTabletopAndRotatedLayoutsUseAvailableSpace() {
        assertEquals(PaneSpace(0, 480), paneSpace(800, 480, 500, true, 320))
        assertEquals(PaneSpace(420, 900), paneSpace(900, 400, 420, false, 320))
        assertEquals(PaneSpace(0, 390), paneSpace(390, 400, 420, true, 320))
    }
}
