package chat.gryt.core

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.lang.reflect.InvocationTargetException
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class OldAppTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val name = "old-test-${UUID.randomUUID()}"
    private val alias = "chat.gryt.test.${UUID.randomUUID()}"
    private val prefs = context.getSharedPreferences(name, Context.MODE_PRIVATE)
    private val dir = File(context.cacheDir, name)
    private val secure = OldSecureStore(prefs, alias)
    private val storage get() = DeviceStorage(File(dir, "values"), File(dir, "seed"), "$alias.new", oldApp = secure)
    private val seed = ByteArray(32) { (it * 7 + 1).toByte() }
    private val hex = seed.joinToString("") { "%02x".format(it) }

    // As expo-secure-store's AESEncryptor writes it.
    private fun oldItem(key: String, value: String) {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (!store.containsAlias(alias)) {
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setKeySize(256).setBlockModes("GCM").setEncryptionPaddings("NoPadding").build())
                generateKey()
            }
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, store.getKey(alias, null)) }
        val text = { bytes: ByteArray -> Base64.encodeToString(bytes, Base64.NO_WRAP) }
        val sealed = cipher.doFinal(value.toByteArray())
        val item = JSONObject(mapOf("ct" to text(sealed), "iv" to text(cipher.iv), "tlen" to cipher.parameters.getParameterSpec(GCMParameterSpec::class.java).tLen, "scheme" to "aes", "usesKeystoreSuffix" to true))
        assertTrue(prefs.edit().putString("key_v1-$key", item.toString()).commit())
    }

    private fun database(values: Map<String, String>): File {
        dir.mkdirs()
        val file = File(dir, "RKStorage")
        SQLiteDatabase.openOrCreateDatabase(file, null).use { db ->
            db.execSQL("CREATE TABLE catalystLocalStorage (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            values.forEach { (k, v) -> db.execSQL("INSERT INTO catalystLocalStorage VALUES (?, ?)", arrayOf(k, v)) }
        }
        return file
    }

    private fun DeviceStorage.seed(): ByteArray? = try {
        DeviceStorage::class.java.getDeclaredMethod("seed").apply { isAccessible = true }.invoke(this) as ByteArray?
    } catch (e: InvocationTargetException) {
        throw e.targetException
    }

    @After
    fun clean() {
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.run { deleteEntry(alias); deleteEntry("$alias.new") }
        context.deleteSharedPreferences(name)
        dir.deleteRecursively()
    }

    @Test
    fun theOldAppsKeyBecomesThisAppsOwn() {
        oldItem("gryt.identity.seed", hex)
        assertArrayEquals(seed, storage.seed())
        prefs.edit().clear().commit()
        assertArrayEquals("kept as this app's own", seed, storage.seed())
    }

    @Test
    fun anOldKeyThatCantBeOpenedIsAnErrorNotANewOne() {
        oldItem("gryt.identity.seed", hex)
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(alias)
        assertThrows(IllegalStateException::class.java) { storage.seed() }
        assertFalse(File(dir, "seed").exists())
    }

    @Test
    fun serversAndNameComeOver() {
        oldItem("gryt.identity.seed", hex)
        val servers = """[{"host":"a.example","name":"Kari's","scheme":"https"}]"""
        val old = database(mapOf("servers" to servers, "activeServer" to "a.example", "profile" to """{"nickname":"Kari"}""", "gryt.welcome" to """{"seen":true}""", "gryt:contactPrefs" to """{"global":{"messages":"nobody","calls":"friends"}}""", "gryt:pushChoice" to """{"a.example":"no"}""", "gryt.termsAgreement" to """{"version":"2026-09-03","agreedAt":"2026-10-01T12:00:00.000Z"}"""))
        val taken = OldApp.carryOver(storage, secure, old)!!
        assertEquals(JSONArray("""[{"host":"a.example","name":"Kari's","secure":true}]""").toString(), taken.getJSONArray("servers").toString())
        assertEquals("a.example", taken.getString("active"))
        assertEquals("nobody", taken.getJSONObject("contact_prefs").getString("calls"))
        assertFalse(taken.getJSONObject("push_choices").getBoolean("a.example"))
        assertEquals("2026-09-03", taken.getJSONObject("terms").getString("version"))
        assertEquals("Kari", GrytSession.once(storage, JSONObject(mapOf("type" to "profile")))!!.getString("nickname"))
        assertArrayEquals(seed, storage.seed())
    }

    @Test
    fun aDamagedPageKeepsTheRowsReadBeforeIt() {
        oldItem("gryt.archive.key", hex)
        dir.mkdirs()
        val file = File(dir, "gryt-archive.db")
        SQLiteDatabase.openOrCreateDatabase(file, null).use { db ->
            db.disableWriteAheadLogging()
            db.execSQL("""CREATE TABLE messages (scope TEXT, conversation_id TEXT, message_id TEXT, sent_at INTEGER, iv BLOB, ct BLOB)""")
            db.execSQL("""WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 600) INSERT INTO messages SELECT 'a.example', 'dm_1', 'm' || i, 1, zeroblob(12), zeroblob(1000) FROM n""")
        }
        val bytes = file.readBytes()
        val pageSize = ((bytes[16].toInt() and 0xff) shl 8) or (bytes[17].toInt() and 0xff)
        bytes[bytes.size - pageSize] = 0
        file.writeBytes(bytes)
        val skipped = OldApp.takeMessages(storage, secure, file)
        assertTrue("$skipped rows reached the import", skipped in 501 until 600)
    }

    // As the old app's SqliteMlsStateStore seals a device record: AES-GCM under the archive key, the AAD naming the row.
    private fun deviceRow(db: SQLiteDatabase, scope: String, sealedFor: String) {
        val sign = Base64.encodeToString(ByteArray(32) { 5 }, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
        val record = """{"deviceId":"d1","signKey":{"${'$'}bytes":"$sign"}}"""
        val iv = ByteArray(12) { 9 }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.ENCRYPT_MODE, SecretKeySpec(seed, "AES"), GCMParameterSpec(128, iv))
            updateAAD("""gryt-archive-v1:mls:["$sealedFor","device",""]""".toByteArray())
        }
        db.execSQL("INSERT INTO mls VALUES (?, 'device', '', ?, ?)", arrayOf(scope, iv, cipher.doFinal(record.toByteArray())))
    }

    private fun archive(withMls: Boolean): File {
        dir.mkdirs()
        val file = File(dir, "gryt-archive.db")
        SQLiteDatabase.openOrCreateDatabase(file, null).use { db ->
            db.execSQL("CREATE TABLE messages (scope TEXT, conversation_id TEXT, message_id TEXT, sent_at INTEGER, iv BLOB, ct BLOB)")
            if (withMls) {
                db.execSQL("CREATE TABLE mls (scope TEXT, kind TEXT, id TEXT, iv BLOB, ct BLOB)")
                deviceRow(db, "a.example", "a.example")
                deviceRow(db, "b.example", "a.example")
            }
        }
        return file
    }

    private fun DeviceStorage.value(key: String): ByteArray? =
        DeviceStorage::class.java.getDeclaredMethod("get", ByteArray::class.java).apply { isAccessible = true }.invoke(this, key.toByteArray()) as ByteArray?

    @Test
    fun theOldAppsMlsDeviceKeyComesOverForItsOwnServerOnly() {
        oldItem("gryt.archive.key", hex)
        assertEquals(0, OldApp.takeMessages(storage, secure, archive(withMls = true)))
        assertTrue(storage.value("mls/a_example.predecessor") != null)
        assertNull("a row sealed for another server doesn't open", storage.value("mls/b_example.predecessor"))
    }

    @Test
    fun anOldAppWithoutAnMlsTableStillHandsItsMessagesOver() {
        oldItem("gryt.archive.key", hex)
        assertEquals(0, OldApp.takeMessages(storage, secure, archive(withMls = false)))
        assertNull(storage.value("mls/a_example.predecessor"))
    }

    @Test
    fun noOldAppMakesNothing() {
        assertNull(OldApp.carryOver(storage, secure, File(dir, "RKStorage")))
        assertNull(storage.seed())
    }
}
