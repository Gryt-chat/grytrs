package chat.gryt.core

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.KeyStore
import java.util.UUID
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assume.assumeTrue
import org.junit.Test

class GrytSessionTest {
    @Test
    fun aPingComesBackAsAPongAndJunkAsAnError(): Unit = runBlocking {
        GrytSession().use { s ->
            s.send(JSONObject(mapOf("type" to "ping", "id" to 1)))
            s.send(JSONObject(mapOf("type" to "fly")))
            val pong = withTimeout(5_000) { s.events.first() }
            assertEquals("pong", pong.getString("type"))
            assertEquals(1, pong.getInt("id"))
            assertEquals("error", withTimeout(5_000) { s.events.first() }.getString("type"))
        }
    }

    @Test
    fun joinsAndReadsItsOwnMessageBack(): Unit = runBlocking {
        val host = InstrumentationRegistry.getArguments().getString("grytHost")
        assumeTrue("pass -e grytHost <host:port> to join a server", host != null)
        GrytSession().use { s ->
            s.send(JSONObject(mapOf("type" to "connect", "host" to host, "nickname" to "kotlin", "secret" to SECRET)))
            val channels = withTimeout(20_000) { s.events.first { it.getString("type") == "channels" } }.getJSONArray("channels")
            val text = (0 until channels.length()).map(channels::getJSONObject).first { it.getString("kind") == "text" }.getString("id")
            s.send(JSONObject(mapOf("type" to "join", "conversation_id" to text)))
            withTimeout(10_000) { s.events.first { it.getString("type") == "history" } }
            val said = "kotlin 🦉 ${System.currentTimeMillis()}"
            s.send(JSONObject(mapOf("type" to "send", "conversation_id" to text, "text" to said)))
            withTimeout(10_000) { s.events.first { it.getString("type") == "message" && it.getString("text") == said } }
        }
    }

    @Test
    fun aSessionWithStorageKeepsItsIdentityAcrossARestart(): Unit = runBlocking {
        val host = InstrumentationRegistry.getArguments().getString("grytHost")
        assumeTrue("pass -e grytHost <host:port> to join a server", host != null)
        val dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, UUID.randomUUID().toString())
        val alias = "chat.gryt.test.${UUID.randomUUID()}"
        val seedFile = File(dir, "seed")
        suspend fun me(storage: DeviceStorage?): String = GrytSession(storage = storage).use { s ->
            s.send(JSONObject(mapOf("type" to "connect", "host" to host, "nickname" to "kotlin")))
            val event = withTimeout(20_000) { s.events.first { it.getString("type") in setOf("ready", "error", "refused", "identity_refused") } }
            assertEquals(event.toString(), "ready", event.getString("type"))
            event.getString("me")
        }
        try {
            val first = me(DeviceStorage(File(dir, "values"), seedFile, alias))
            assertEquals(12 + 32 + 16, seedFile.length().toInt())
            val again = me(DeviceStorage(File(dir, "values"), seedFile, alias))
            val stranger = me(null)
            assertEquals(first, again)
            assertNotEquals(first, stranger)
        } finally {
            dir.deleteRecursively()
            KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        }
    }

    @Test
    fun aHeldSeedIsTheIdentityAndIsNeverReplaced(): Unit = runBlocking {
        val host = InstrumentationRegistry.getArguments().getString("grytHost")
        assumeTrue("pass -e grytHost <host:port> to join a server", host != null)
        val dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, UUID.randomUUID().toString())
        val seed = ByteArray(32) { (it * 7 + 1).toByte() }
        suspend fun ready(storage: DeviceStorage): JSONObject = GrytSession(storage = storage).use { s ->
            s.send(JSONObject(mapOf("type" to "connect", "host" to host, "nickname" to "kotlin")))
            withTimeout(20_000) { s.events.first { it.getString("type") in setOf("ready", "error", "refused", "identity_refused") } }
        }
        try {
            val first = ready(DeviceStorage(File(dir, "a"), seed))
            val again = ready(DeviceStorage(File(dir, "b"), seed))
            assertEquals(first.toString(), "ready", first.getString("type"))
            assertEquals(first.getString("me"), again.getString("me"))
            assertEquals(false, File(dir, "a/unused-seed").exists())
        } finally {
            dir.deleteRecursively()
        }
    }

    private companion object {
        const val SECRET = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc"
    }
}
