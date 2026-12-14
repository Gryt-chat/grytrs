package chat.gryt.app

import org.junit.Assert.*
import org.junit.Test

class ChannelDraftTest {
    @Test fun diskKeysSeparateAccountsServersAndThreads() {
        val server = JoinedServer("one", "One", true)
        val key = draftKey(server, "user", "a", null)
        assertEquals(key, draftKey(server.copy(name = "Renamed"), "user", "a", null))
        assertNotEquals(key, draftKey(server, "other", "a", null))
        assertNotEquals(key, draftKey(server.copy(host = "two"), "user", "a", null))
        assertNotEquals(key, draftKey(server, "user", "a", "t"))
        assertNotEquals(draftKey(server, "user", "a/b", "t"), draftKey(server, "user", "a", "b/t"))
    }

    @Test fun concurrentResultsAreConsumedOnceAndLeaveNewEditsAlone() {
        val channel = ChannelDraft().apply { text = "a" }
        val thread = ChannelDraft().apply { text = "b" }
        val first = channel.begin(null)
        val second = thread.begin("reply")
        channel.text = "later"
        channel.text = "a"
        assertFalse(channel.finish(second, null, null))
        assertTrue(channel.uploading)
        assertTrue(thread.finish(second, null, "reply"))
        assertEquals("", thread.text)
        assertFalse(channel.finish(first, null, null))
        assertEquals("a", channel.text)
        assertFalse(thread.finish(second, "late", null))
        assertNull(thread.problem)
    }

    @Test fun errorsAndInterruptionsKeepTheDraft() {
        val draft = ChannelDraft().apply { text = "draft" }
        assertFalse(draft.finish(draft.begin(null), "failed", null))
        assertEquals("failed", draft.problem)
        draft.begin(null)
        draft.interrupt()
        assertFalse(draft.uploading)
        assertEquals("draft", draft.text)
    }
}
