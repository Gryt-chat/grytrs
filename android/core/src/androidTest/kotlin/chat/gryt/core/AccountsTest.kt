package chat.gryt.core

import androidx.test.platform.app.InstrumentationRegistry
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.RetrieveBytesRequest
import com.google.android.gms.tasks.Tasks
import java.io.File
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

// The app's own names for everything, in the test app's storage.
class AccountsTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val other = "00112233445566aa"
    private val one = ByteArray(32) { (it * 7 + 1).toByte() }
    private val two = ByteArray(32) { 0x2b }
    private val first get() = DeviceStorage(context, AccountList.FIRST)
    private val second get() = DeviceStorage(context, other)

    private fun DeviceStorage.call(name: String, vararg args: Any): Any? =
        DeviceStorage::class.java.declaredMethods.first { it.name == name && it.parameterCount == args.size }.apply { isAccessible = true }.invoke(this, *args)

    private fun DeviceStorage.seed() = call("seed") as ByteArray?
    private fun DeviceStorage.read(key: String) = call("get", key.toByteArray()) as ByteArray?
    private fun DeviceStorage.write(key: String, value: String) = call("put", key.toByteArray(), value.toByteArray())

    private fun synced(account: String): String? {
        val key = if (account == AccountList.FIRST) "chat.gryt.identity.seed" else "chat.gryt.identity.seed.$account"
        val held = Blockstore.getClient(context).retrieveBytes(RetrieveBytesRequest.Builder().setKeys(listOf(key)).build())
        return Tasks.await(held, 10, TimeUnit.SECONDS).blockstoreDataMap[key]?.bytes?.toString(Charsets.UTF_8)
    }

    private fun hex(seed: ByteArray) = seed.joinToString("") { "%02x".format(it) }

    private fun eventually(read: () -> String?): String? {
        repeat(50) { read()?.let { return it }; Thread.sleep(100) }
        return read()
    }

    @Before
    fun clean() {
        assumeTrue("Block Store needs Play Services", runCatching { synced(other) }.isSuccess)
        first.erase()
        second.erase()
    }

    @After
    fun cleanUp() {
        first.erase()
        second.erase()
        AccountList.folder(context).deleteRecursively()
    }

    @Test
    fun eachAccountHasAKeyAndFilesOfItsOwn() {
        first.call("putSeed", one)
        assertNull("a new account starts without the first one's key", second.seed())
        second.call("putSeed", two)
        assertArrayEquals(one, first.seed())
        assertArrayEquals(two, second.seed())
        assertEquals(hex(one), eventually { synced(AccountList.FIRST) })
        assertEquals(hex(two), eventually { synced(other) })
        for (key in listOf("profile", "account", "mls/a.state")) {
            first.write(key, "one")
            assertNull(key, second.read(key))
            second.write(key, "two")
            assertEquals("one", first.read(key)?.let { String(it) })
        }
    }

    @Test
    fun removingOneLeavesTheOther() {
        for ((mine, its, seed, id) in listOf(Four({ first }, { second }, one, other), Four({ second }, { first }, two, AccountList.FIRST))) {
            mine().call("putSeed", seed)
            its().call("putSeed", ByteArray(32) { 9 })
            assertNotNull(eventually { synced(id) })
            for (storage in listOf(mine(), its())) listOf("profile", "mls/a.state").forEach { storage.write(it, "x") }
            its().erase()
            assertNull(synced(id))
            assertNull(its().seed())
            assertNull(its().read("mls/a.state"))
            assertArrayEquals(seed, mine().seed())
            assertNotNull(mine().read("profile"))
            assertNotNull(mine().read("mls/a.state"))
            mine().erase()
        }
    }

    private data class Four(val mine: () -> DeviceStorage, val its: () -> DeviceStorage, val seed: ByteArray, val id: String)

    @Test
    fun theListIsReadFromItsFolder() {
        val folder = File(context.cacheDir, "accounts-test").apply { deleteRecursively() }
        assertEquals(listOf(AccountList.FIRST), AccountList.ask(folder, "list").accounts.map { it.id })
        AccountList.ask(folder, "note", "name" to "Wren", "mail" to "w@example.com")
        val both = AccountList.ask(folder, "add", "id" to other)
        assertEquals(listOf("w@example.com", "Only on this phone"), both.accounts.map { it.line })
        assertNull(both.then)
        assertTrue(runCatching { AccountList.ask(folder, "use", "id" to "ffffffffffffffff") }.isFailure)
        assertEquals(listOf(other), AccountList.ask(folder, "remove", "id" to other).removing)
        assertEquals("This is your only account here.", runCatching { AccountList.ask(folder, "remove", "id" to "") }.exceptionOrNull()?.message)
        assertFalse(AccountList.newId() == AccountList.newId())
        folder.deleteRecursively()
    }
}
