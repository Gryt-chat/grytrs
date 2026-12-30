package chat.gryt.core

import android.content.Context
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.BlockstoreClient
import com.google.android.gms.auth.blockstore.DeleteBytesRequest
import com.google.android.gms.auth.blockstore.RetrieveBytesRequest
import com.google.android.gms.auth.blockstore.StoreBytesData
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import java.io.File
import java.io.FileNotFoundException
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.Callable
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.concurrent.thread

class DeviceStorage(
    private val directory: File,
    private val seedFile: File,
    private val keyAlias: String,
    private val held: ByteArray? = null,
    private val deviceOnly: File = directory,
    private val blockstore: BlockstoreClient? = null,
    private val blockstoreKey: String = BLOCKSTORE_KEY,
    private val oldApp: OldSecureStore? = null,
) {
    // Each account has files, a Keystore key and a Block Store entry of its own. Only the first one is the old app's person.
    constructor(context: Context, account: String = AccountList.inUse(context)) : this(
        if (account == AccountList.FIRST) File(context.filesDir, "gryt") else File(AccountList.folder(context), account),
        File(context.noBackupFilesDir, if (account == AccountList.FIRST) "gryt-seed" else "gryt-accounts/$account-seed"),
        own("chat.gryt.seed", account),
        deviceOnly = File(context.noBackupFilesDir, if (account == AccountList.FIRST) "gryt" else "gryt-accounts/$account"),
        blockstoreKey = own(BLOCKSTORE_KEY, account),
        blockstore = if (GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(context) in NO_PLAY_SERVICES) null else Blockstore.getClient(context),
        oldApp = if (account == AccountList.FIRST) OldSecureStore(context) else null,
    )

    init {
        if (deviceOnly != directory) synchronized(LOCK) { keepOutOfBackup(directory, deviceOnly) }
    }

    constructor(directory: File, seed: ByteArray) : this(directory, File(directory, "unused-seed"), "", seed.copyOf())

    private fun home(key: ByteArray) = if (String(key) in BACKED_UP) directory else deviceOnly

    private fun file(key: ByteArray) = AtomicFile(File(home(key), fileName(key)))

    private fun legacy(key: ByteArray) = legacyFile(home(key), key)?.let(::AtomicFile)

    // A file still under the key's old name moves to the hashed one the first time it's read.
    @Suppress("unused")
    private fun get(key: ByteArray): ByteArray? = synchronized(LOCK) {
        val file = file(key)
        file.readOrNull() ?: legacy(key)?.let { old -> old.readOrNull()?.also { write(file, it); old.delete() } }
    }

    @Suppress("unused")
    private fun put(key: ByteArray, value: ByteArray): Unit = synchronized(LOCK) {
        home(key).mkdirs()
        write(file(key), value)
        legacy(key)?.delete()
    }

    @Suppress("unused")
    private fun delete(key: ByteArray): Unit = synchronized(LOCK) {
        file(key).delete()
        legacy(key)?.delete()
    }

    // The Keystore is slow to ask, and every notice asks.
    private var opened: ByteArray? = null

    // Only "nothing kept" here and in Block Store returns null: anything else would make a new seed over the backup.
    @Suppress("unused")
    private fun seed(): ByteArray? = synchronized(LOCK) {
        (held ?: opened)?.let { return@synchronized it.copyOf() }
        val sealed = AtomicFile(seedFile).readOrNull()
        val here = sealed?.let(::unseal)
        if (here != null) {
            opened = here.copyOf()
            copyUpOnce(here)
            return@synchronized here
        }
        // The old app's own copy comes before the backup: where the two differ, it used its own.
        if (sealed == null) oldApp?.read(OLD_SEED)?.let { old ->
            val seed = checkNotNull(fromHex(old)) { "the old app's seed is damaged" }
            seal(seed)
            opened = seed.copyOf()
            copyUpOnce(seed)
            return@synchronized seed
        }
        val hex = readSynced()
        if (hex == null) {
            check(sealed == null && oldApp?.holds(OLD_SEED) != true) { "the saved seed can't be opened and Block Store has none" }
            return@synchronized null
        }
        val seed = checkNotNull(fromHex(hex)) { "the seed in Block Store is damaged" }
        seal(seed)
        opened = seed.copyOf()
        seed
    }

    // With a seed already here this is a restore from words, the one time the backup is overwritten.
    @Suppress("unused")
    private fun putSeed(seed: ByteArray): Unit = synchronized(LOCK) {
        check(held == null) { "this storage holds the app's own seed" }
        val restoring = opened != null || AtomicFile(seedFile).readOrNull()?.let(::unseal) != null
        if (restoring) synchronized(BACKUP) { storeSynced(seed) }
        opened = null
        seal(seed)
        if (!restoring) copyUpOnce(seed)
    }

    // The key goes first: should the rest fail, the next start tries again and nothing left behind can be opened.
    fun erase(): Unit = synchronized(LOCK) {
        opened = null
        AtomicFile(seedFile).delete()
        keyStore().deleteEntry(keyAlias)
        oldApp?.forget()
        blockstore?.let { client -> synchronized(BACKUP) { await { client.deleteBytes(DeleteBytesRequest.Builder().setKeys(listOf(blockstoreKey)).build()) } } }
        synchronized(COPIED) { COPIED.remove(seedFile.path) }
        listOf(directory, deviceOnly).forEach { check(it.deleteRecursively()) { "some of its files are still there" } }
    }

    // How the account looks in the list while another one is in use.
    var face: ByteArray?
        get() = runCatching { get("face".toByteArray()) }.getOrNull()
        set(value) { value?.let { runCatching { put("face".toByteArray(), it) } } }

    fun copyThemes(from: DeviceStorage) {
        from.get(THEMES)?.let { put(THEMES, it) }
    }

    // Null when it can never be opened again; a Keystore that only failed this time throws.
    private fun unseal(sealed: ByteArray): ByteArray? {
        val key = keyStore().getKey(keyAlias, null) as SecretKey? ?: return null
        val cipher = Cipher.getInstance(AES_GCM)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed, 0, IV_BYTES))
        return try {
            cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        } catch (_: AEADBadTagException) {
            null
        }
    }

    private fun seal(seed: ByteArray) {
        val cipher = Cipher.getInstance(AES_GCM)
        cipher.init(Cipher.ENCRYPT_MODE, keyStore().getKey(keyAlias, null) as SecretKey? ?: newKey())
        check(cipher.iv.size == IV_BYTES)
        seedFile.parentFile!!.mkdirs()
        write(AtomicFile(seedFile), cipher.iv + cipher.doFinal(seed))
    }

    // Fills a missing or damaged backup, and leaves a good one or one that can't be read now alone.
    private fun copyUpOnce(seed: ByteArray) {
        if (blockstore == null || !synchronized(COPIED) { COPIED.add(seedFile.path) }) return
        thread(isDaemon = true, name = "gryt-seed-copy") {
            runCatching { synchronized(BACKUP) { if (seedFile.exists() && readSynced()?.let(::fromHex) == null) storeSynced(seed) } }
        }
    }

    private fun readSynced(): String? {
        val client = blockstore ?: return null
        val request = RetrieveBytesRequest.Builder().setKeys(listOf(blockstoreKey)).build()
        val attempts = if (onMain()) 1 else 3
        repeat(attempts - 1) { attempt ->
            runCatching { await { client.retrieveBytes(request) } }.onSuccess { return it.blockstoreDataMap[blockstoreKey]?.bytes?.let(::String) }
            Thread.sleep(1_000L * (attempt + 1))
        }
        return await { client.retrieveBytes(request) }.blockstoreDataMap[blockstoreKey]?.bytes?.let(::String)
    }

    private fun storeSynced(seed: ByteArray) {
        val client = blockstore ?: return
        val encrypted = await { client.isEndToEndEncryptionAvailable }
        val data = StoreBytesData.Builder().setKey(blockstoreKey).setBytes(toHex(seed).toByteArray()).setShouldBackupToCloud(encrypted).build()
        await { client.storeBytes(data) }
    }

    // Tasks.await refuses the main thread, so another one waits; the short limit keeps the app from freezing.
    private fun <T> await(task: () -> Task<T>): T {
        val seconds = if (onMain()) 3L else 10L
        val waiting = FutureTask(Callable { Tasks.await(task(), seconds, TimeUnit.SECONDS) })
        thread(isDaemon = true, name = "gryt-seed-wait") { waiting.run() }
        return waiting.get(seconds + 1, TimeUnit.SECONDS)
    }

    private fun onMain() = Looper.myLooper() == Looper.getMainLooper()

    private fun newKey(): SecretKey = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
        init(
            KeyGenParameterSpec.Builder(keyAlias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build(),
        )
        generateKey()
    }

    private fun AtomicFile.readOrNull(): ByteArray? = try {
        readFully()
    } catch (_: FileNotFoundException) {
        null
    }

    private fun write(file: AtomicFile, bytes: ByteArray) {
        val out = file.startWrite()
        try {
            out.write(bytes)
            file.finishWrite(out)
        } catch (e: Throwable) {
            file.failWrite(out)
            throw e
        }
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val AES_GCM = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val OLD_SEED = "gryt.identity.seed"
        const val BLOCKSTORE_KEY = "chat.gryt.identity.seed"
        val NO_PLAY_SERVICES = setOf(ConnectionResult.SERVICE_MISSING, ConnectionResult.SERVICE_INVALID, ConnectionResult.SERVICE_DISABLED)
        val THEMES = "theme.custom.themes".toByteArray()
        val LOCK = Any()
        val BACKUP = Any()
        val COPIED = mutableSetOf<String>()

        fun own(name: String, account: String) = if (account == AccountList.FIRST) name else "$name.$account"

        fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    }
}

// The file name is a hash of the key, so no key can name a path outside the directory.
internal fun fileName(key: ByteArray): String = toHex(MessageDigest.getInstance("SHA-256").digest(key))

private fun toHex(bytes: ByteArray) = bytes.joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

private fun fromHex(text: String): ByteArray? =
    if (text.length != 64 || text.any { Character.digit(it, 16) < 0 }) null
    else ByteArray(32) { text.substring(it * 2, it * 2 + 2).toInt(16).toByte() }

// The rest belongs to this phone: a copy of the DM state, the sign-in or the push id on a second phone breaks both.
private val BACKED_UP = setOf("server-pins", "peer-pins", "profile", "notificationPrefs", "imported-identities", "gryt_friends")

// Moves files kept before the two were apart, so they leave the backup without being read first.
internal fun keepOutOfBackup(directory: File, deviceOnly: File) {
    val stay = BACKED_UP + BACKED_UP.map { fileName(it.toByteArray()) }
    directory.walkBottomUp().filter { it.isFile }.toList().forEach { old ->
        val name = old.relativeTo(directory).path
        if (name.removeSuffix(".bak").removeSuffix(".new") in stay) return@forEach
        val new = File(deviceOnly, name)
        new.parentFile!!.mkdirs()
        if (new.exists()) old.delete() else old.renameTo(new)
    }
}

private val HASHED = Regex("[0-9a-f]{64}(\\.bak|\\.new)?")

// The file a key was kept in before it was hashed: a regular file inside directory that isn't another key's hashed file.
internal fun legacyFile(directory: File, key: ByteArray): File? {
    val root = directory.canonicalFile
    return File(root, String(key)).canonicalFile.takeIf {
        it.path.startsWith(root.path + File.separator) && it.isFile && !(it.parentFile == root && HASHED.matches(it.name))
    }
}
