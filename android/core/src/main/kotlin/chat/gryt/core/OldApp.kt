package chat.gryt.core

import android.content.Context
import android.content.SharedPreferences
import android.database.sqlite.SQLiteDatabase
import android.os.Build
import android.util.Base64
import java.io.File
import java.security.KeyStore
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

// expo-secure-store's values: AES-GCM in its preferences, under a Keystore key of its own.
class OldSecureStore(private val prefs: SharedPreferences, private val alias: String = "AES/GCM/NoPadding:key_v1:keystoreUnauthenticated") {
    constructor(context: Context) : this(context.getSharedPreferences("SecureStore", Context.MODE_PRIVATE))

    fun forget() = check(prefs.edit().remove("key_v1-gryt.identity.seed").remove("key_v1-gryt.identity.importedKeys").remove("key_v1-gryt.account.refresh").remove("key_v1-gryt.account.access").remove("key_v1-gryt.account.id").commit()) { "the old app's key is still there" }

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
    private val wanted = listOf("servers", "activeServer", "serverPins", "identity.linkedScopes", "guestHistory", "account.servers", "auth-server", "peerDmKeyPins", "profile", "gryt:friends", "gryt:notificationPrefs", "gryt:push", "gryt:installId", "gryt:pushToTalk", "gryt.welcome", "gryt.onboardingTour", "lastChannels")

    fun forget(context: Context) {
        context.deleteDatabase("RKStorage")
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
