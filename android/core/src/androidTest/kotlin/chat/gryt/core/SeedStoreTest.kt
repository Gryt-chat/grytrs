package chat.gryt.core

import androidx.test.platform.app.InstrumentationRegistry
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.BlockstoreClient
import com.google.android.gms.auth.blockstore.DeleteBytesRequest
import com.google.android.gms.auth.blockstore.RetrieveBytesRequest
import com.google.android.gms.auth.blockstore.StoreBytesData
import com.google.android.gms.tasks.Tasks
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Proxy
import java.security.KeyStore
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

class SeedStoreTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val client = Blockstore.getClient(context)
    private val key = "chat.gryt.test.${UUID.randomUUID()}"
    private val alias = "chat.gryt.test.${UUID.randomUUID()}"
    private val dir = File(context.cacheDir, UUID.randomUUID().toString())
    private val seedFile = File(dir, "seed")

    private val down = Proxy.newProxyInstance(BlockstoreClient::class.java.classLoader, arrayOf(BlockstoreClient::class.java)) { _, _, _ ->
        Tasks.forException<Any>(Exception("Block Store is down"))
    } as BlockstoreClient

    private fun storage(blockstore: Boolean) = storage(if (blockstore) client else null)

    private fun storage(blockstore: BlockstoreClient?) = DeviceStorage(File(dir, "values"), seedFile, alias, blockstore = blockstore, blockstoreKey = key)

    private fun DeviceStorage.seed(): ByteArray? = call("seed") as ByteArray?

    private fun DeviceStorage.putSeed(seed: ByteArray) {
        call("putSeed", seed)
    }

    private fun DeviceStorage.call(name: String, vararg args: Any): Any? = try {
        DeviceStorage::class.java.declaredMethods.first { it.name == name }.apply { isAccessible = true }.invoke(this, *args)
    } catch (e: InvocationTargetException) {
        throw e.targetException
    }

    private fun hex(seed: ByteArray) = seed.joinToString("") { "%02x".format(it) }

    private fun synced(): String? = Tasks.await(client.retrieveBytes(RetrieveBytesRequest.Builder().setKeys(listOf(key)).build()), 10, TimeUnit.SECONDS)
        .blockstoreDataMap[key]?.bytes?.toString(Charsets.UTF_8)

    private fun eventually(read: () -> String?): String? {
        repeat(50) { read()?.let { return it }; Thread.sleep(100) }
        return read()
    }

    private fun putSynced(text: String) {
        Tasks.await(client.storeBytes(StoreBytesData.Builder().setKey(key).setBytes(text.toByteArray()).build()), 10, TimeUnit.SECONDS)
    }

    @Before
    fun blockStoreWorksHere() {
        assumeTrue("Block Store needs Play Services", runCatching { synced() }.isSuccess)
    }

    @After
    fun cleanUp() {
        dir.deleteRecursively()
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        runCatching { Tasks.await(client.deleteBytes(DeleteBytesRequest.Builder().setKeys(listOf(key)).build()), 10, TimeUnit.SECONDS) }
    }

    @Test
    fun aNewSeedIsSealedHereAndKeptAsHexInBlockStore() {
        val seed = ByteArray(32) { (it * 7 + 1).toByte() }
        assertEquals(null, storage(true).seed())
        storage(true).putSeed(seed)
        assertEquals(12 + 32 + 16, seedFile.length().toInt())
        assertEquals(hex(seed), eventually { synced() })
        assertArrayEquals(seed, storage(true).seed())
    }

    @Test
    fun aDeviceOnlySeedIsCopiedToBlockStoreOnRead() {
        val seed = ByteArray(32) { (255 - it).toByte() }
        storage(false).putSeed(seed)
        assertEquals(null, synced())
        assertArrayEquals(seed, storage(true).seed())
        assertEquals(hex(seed), eventually { synced() })
    }

    @Test
    fun aRestoredPhoneTakesTheBlockStoreSeedAndSealsIt() {
        val seed = ByteArray(32) { 9 }
        putSynced(hex(seed))
        assertArrayEquals(seed, storage(true).seed())
        assertTrue(seedFile.exists())
        assertArrayEquals(seed, storage(false).seed())
    }

    @Test
    fun theDeviceSeedWinsOverADifferentBlockStoreOne() {
        val local = ByteArray(32) { 1 }
        putSynced(hex(ByteArray(32) { 2 }))
        storage(false).putSeed(local)
        assertArrayEquals(local, storage(true).seed())
        assertEquals(hex(ByteArray(32) { 2 }), synced())
    }

    @Test
    fun junkInBlockStoreIsAnErrorNotANewSeed() {
        for (junk in listOf("not hex", hex(ByteArray(31) { 3 }))) {
            putSynced(junk)
            assertTrue(runCatching { storage(true).seed() }.isFailure)
            assertTrue(!seedFile.exists())
        }
    }

    @Test
    fun aBlockStoreThatFailsIsAnErrorAndNothingIsWritten() {
        assertTrue(runCatching { storage(down).seed() }.isFailure)
        assertTrue(!seedFile.exists())
    }

    @Test
    fun aBlockStoreThatFailsDoesntStopASealedSeed() {
        val seed = ByteArray(32) { 5 }
        storage(false).putSeed(seed)
        assertArrayEquals(seed, storage(down).seed())
    }

    @Test
    fun aNewSeedNeverOverwritesOneInBlockStore() {
        putSynced(hex(ByteArray(32) { 2 }))
        storage(true).putSeed(ByteArray(32) { 1 })
        Thread.sleep(1_000)
        assertEquals(hex(ByteArray(32) { 2 }), synced())
    }

    @Test
    fun aNewSeedReplacesADamagedBackupAndASealedOneThatCantBeOpened() {
        val seed = ByteArray(32) { 4 }
        dir.mkdirs()
        seedFile.writeBytes(ByteArray(60) { 7 })
        putSynced("not hex")
        storage(true).putSeed(seed)
        assertArrayEquals(seed, storage(false).seed())
        assertEquals(hex(seed), eventually { synced().takeIf { it != "not hex" } })
    }

    @Test
    fun aNewSeedWorksWhileTheBackupIsDown() {
        val seed = ByteArray(32) { 4 }
        storage(down).putSeed(seed)
        assertArrayEquals(seed, storage(false).seed())
    }

    @Test
    fun aSessionSaysTheBackupIsUnreachable() {
        GrytSession(storage = storage(down)).use { s ->
            s.send(JSONObject(mapOf("type" to "connect", "host" to "127.0.0.1:1")))
            assertEquals("backup_unreachable", runBlocking { withTimeout(5_000) { s.events.first() } }.getString("type"))
            assertTrue(!seedFile.exists())
        }
    }

    @Test
    fun restoringFromWordsReplacesBoth() {
        storage(false).putSeed(ByteArray(32) { 1 })
        putSynced(hex(ByteArray(32) { 1 }))
        val typed = ByteArray(32) { 8 }
        storage(true).putSeed(typed)
        assertArrayEquals(typed, storage(false).seed())
        assertEquals(hex(typed), synced())
    }

    @Test
    fun aRestoreThatCantReachTheBackupChangesNothing() {
        val seed = ByteArray(32) { 1 }
        storage(false).putSeed(seed)
        assertTrue(runCatching { storage(down).putSeed(ByteArray(32) { 8 }) }.isFailure)
        assertArrayEquals(seed, storage(false).seed())
    }

    @Test
    fun theFirstReadWorksOnTheMainThread() {
        val seed = ByteArray(32) { 6 }
        putSynced(hex(seed))
        var got: ByteArray? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync { got = storage(true).seed() }
        assertArrayEquals(seed, got)
    }

    @Test
    fun aSealedSeedThatCantBeOpenedFallsBackToBlockStoreAndIsSealedAgain() {
        val seed = ByteArray(32) { (it + 40).toByte() }
        storage(false).putSeed(ByteArray(32) { 1 })
        seedFile.writeBytes(ByteArray(60) { 7 })
        putSynced(hex(seed))
        assertArrayEquals(seed, storage(true).seed())
        assertArrayEquals(seed, storage(false).seed())
    }

    @Test
    fun aSealedSeedThatCantBeOpenedWithNothingInBlockStoreIsAnError() {
        storage(false).putSeed(ByteArray(32) { 1 })
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        assertTrue(runCatching { storage(true).seed() }.isFailure)
    }
}
