package chat.gryt.app

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SlidePageTest {
    @Test fun leavesPastTheMiddleOrOnItsWayThere() {
        assertTrue(leaves(510f, 0f, 1000f))
        assertFalse(leaves(490f, 0f, 1000f))
        assertTrue(leaves(200f, 1600f, 1000f))
        assertFalse(leaves(600f, -800f, 1000f))
    }
}
