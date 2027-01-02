package chat.gryt.core

import android.content.Context
import android.content.SharedPreferences
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteDatabaseCorruptException
import android.database.sqlite.SQLiteException
import android.os.Build
import android.util.Base64
import android.util.Log
import java.io.File
import java.security.KeyStore
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject

// expo-secure-store's values: AES-GCM in its preferences, under a Keystore key of its own.
class OldSecureStore(private val prefs: SharedPreferences, private val alias: String = "AES/GCM/NoPadding:key_v1:keystoreUnauthenticated") {
    constructor(context: Context) : this(context.getSharedPreferences("SecureStore", Context.MODE_PRIVATE))

    fun forget() = check(prefs.edit().remove("key_v1-gryt.identity.seed").remove("key_v1-gryt.identity.importedKeys").remove("key_v1-gryt.archive.key").remove("key_v1-gryt.account.refresh").remove("key_v1-gryt.account.access").remove("key_v1-gryt.account.id").commit()) { "the old app's key is still there" }

    fun holds(key: String) = prefs.contains("key_v1-$key")

    // Null when it isn't there or can never be opened again; a Keystore that only failed this time throws.
    fun read(key: String): String? {
        val item = JSONObject(prefs.getString("key_v1-$key", null) ?: return null)
        val secret = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.getKey(alias, null) as SecretKey? ?: return null
        val bytes = { name: String -> Base64.decode(item.getString(name), Base64.DEFAULT) }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(item.getInt("tlen"), bytes("iv")))
        return try {
            String(cipher.doFinal(bytes("ct")))
        } catch (_: AEADBadTagException) {
            null
        }
    }
}

// What the React Native app left on this phone, for the first run after the update from it. It stays where it was.
object OldApp {
    // Only these: the same store holds pages of old messages.
    private val wanted = listOf("servers", "activeServer", "serverPins", "identity.linkedScopes", "guestHistory", "account.servers", "auth-server", "peerDmKeyPins", "profile", "gryt:friends", "gryt:notificationPrefs", "gryt:push", "gryt:installId", "gryt:pushToTalk", "gryt.welcome", "gryt.onboardingTour", "gryt.termsAgreement", "lastChannels", "gryt:contactPrefs", "gryt:dmTextInNotifications", "appearance", "gryt:pinnedConversations", "gryt:trustedPictureHosts", "gryt:pushChoice")

    fun forget(context: Context) {
        context.deleteDatabase("RKStorage")
        SQLiteDatabase.deleteDatabase(archive(context))
        check(!archive(context).exists()) { "the old app's messages are still there" }
    }

    private fun archive(context: Context) = File(context.filesDir, "SQLite/gryt-archive.db")

    // Its decrypted private messages, after carryOver brought the servers' keys and before anything connects. Returns how many rows its key didn't open.
    fun takeMessages(context: Context, storage: DeviceStorage): Int = takeMessages(storage, OldSecureStore(context), archive(context))

    internal fun takeMessages(storage: DeviceStorage, secure: OldSecureStore, database: File): Int {
        if (!database.exists()) return 0
        val key = secure.read("gryt.archive.key") ?: return 0
        // trap: Android's own handler deletes a database it finds damaged.
        val kept = SQLiteDatabase.openDatabase(database.path, null, SQLiteDatabase.OPEN_READONLY) { }.use { db ->
            GrytSession.each(storage, pages(db, key) + listOfNotNull(devices(db, key), groups(db, key)) + JSONObject(mapOf("type" to "old_messages", "done" to true)))
        }
        checkNotNull(kept) { "no answer about the old app's messages" }
        check(kept.optBoolean("ok")) { kept.optString("message") }
        return kept.getInt("skipped")
    }

    // Its MLS device per server, whose key signs again a GroupInfo it wrote in the form OpenMLS refuses.
    private fun devices(db: SQLiteDatabase, key: String): JSONObject? {
        val rows = JSONArray()
        try {
            db.rawQuery("SELECT scope, hex(iv), hex(ct) FROM mls WHERE kind = 'device' AND id = ''", null).use { c ->
                while (c.moveToNext()) rows.put(JSONArray((0..2).map { c.getString(it) }))
            }
        } catch (e: SQLiteException) {
            Log.w("gryt", "the old app's MLS devices couldn't be read", e)
        }
        return if (rows.length() == 0) null else JSONObject(mapOf("type" to "old_messages", "key" to key, "devices" to rows))
    }

    // Its MLS group states, which still open the messages that reached the server after it was last open.
    private fun groups(db: SQLiteDatabase, key: String): JSONObject? {
        val rows = JSONArray()
        try {
            db.rawQuery("SELECT scope, id, hex(iv), hex(ct) FROM mls WHERE kind = 'group'", null).use { c ->
                while (c.moveToNext()) rows.put(JSONArray((0..3).map { c.getString(it) }))
            }
        } catch (e: SQLiteException) {
            Log.w("gryt", "the old app's MLS groups couldn't be read", e)
        }
        return if (rows.length() == 0) null else JSONObject(mapOf("type" to "old_messages", "key" to key, "groups" to rows))
    }

    private fun pages(db: SQLiteDatabase, key: String) = sequence {
        var last = Long.MIN_VALUE
        var size = 500
        while (true) {
            val rows = JSONArray()
            // trap: a cursor fills its whole window before the first row, so a damaged page throws away its batch.
            // From there it goes one row at a time, and stops at the damage.
            val damaged = try {
                db.rawQuery("SELECT rowid, scope, conversation_id, message_id, sent_at, hex(iv), hex(ct) FROM messages WHERE rowid > $last ORDER BY rowid LIMIT $size", null).use { page ->
                    while (page.moveToNext()) {
                        last = page.getLong(0)
                        rows.put(JSONArray((1..6).map { page.getString(it) }))
                    }
                }
                false
            } catch (e: SQLiteDatabaseCorruptException) {
                if (size == 1) Log.w("gryt", "the old app's messages stop at a damaged page", e)
                true
            }
            if (rows.length() > 0) yield(JSONObject(mapOf("type" to "old_messages", "key" to key, "rows" to rows)))
            if (damaged && size > 1) {
                size = 1
                continue
            }
            if (damaged || rows.length() == 0) return@sequence
        }
    }

    // Null when the old app was never here. Throws when it was and couldn't be read, so the next start tries again.
    fun carryOver(context: Context, storage: DeviceStorage): JSONObject? = carryOver(storage, OldSecureStore(context), context.getDatabasePath("RKStorage"))

    internal fun carryOver(storage: DeviceStorage, secure: OldSecureStore, database: File): JSONObject? {
        val keys = secure.read("gryt.identity.importedKeys")
        val values = if (database.exists()) values(database) else if (keys == null) return null else emptyMap()
        val command = JSONObject(mapOf("type" to "old_app", "values" to JSONObject(values), "imported_keys" to keys, "refresh_token" to secure.read("gryt.account.refresh"), "device" to Build.MODEL, "platform" to "android"))
        val taken = checkNotNull(GrytSession.once(storage, command)) { "no answer about the old app's data" }
        check(taken.optBoolean("ok")) { taken.optString("message") }
        return taken
    }

    private fun values(database: File): Map<String, String> = SQLiteDatabase.openDatabase(database.path, null, SQLiteDatabase.OPEN_READONLY).use { db ->
        val marks = wanted.joinToString(",") { "?" }
        db.rawQuery("SELECT key, value FROM catalystLocalStorage WHERE key IN ($marks)", wanted.toTypedArray()).use { rows ->
            buildMap { while (rows.moveToNext()) put(rows.getString(0), rows.getString(1)) }
        }
    }
}
