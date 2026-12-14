package chat.gryt.core

import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class EventInboxTest {
    @Test fun snapshotsStayOnTheirSideOfOrderedEvents() = runBlocking {
        val inbox = EventInbox(5, -1)
        repeat(100000) { inbox.offer(it, "voice") }
        inbox.offer(1)
        inbox.offer(2, "voice")
        inbox.offer(3, "sidebar")
        inbox.offer(4, "voice")
        inbox.offer(5)
        inbox.close()
        assertEquals(listOf(99999, 1, 3, 4, 5), inbox.events.toList())
    }

    @Test fun overloadDrainsAcceptedResultsBeforeOneRecoverySignal() = runBlocking {
        val inbox = EventInbox(2, -1)
        inbox.offer(7)
        assertEquals(7, inbox.events.first())
        repeat(100000) { inbox.offer(it) }
        assertEquals(listOf(0, 1, -1), inbox.events.toList())
    }
}
