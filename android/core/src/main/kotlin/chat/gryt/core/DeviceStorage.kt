package chat.gryt.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.io.FileNotFoundException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class DeviceStorage(private val directory: File, private val seedFile: File, private val keyAlias: String, private val held: ByteArray? = null) {
    constructor(context: Context) : this(File(context.filesDir, "gryt"), File(context.noBackupFilesDir, "gryt-seed"), "chat.gryt.seed")

    constructor(directory: File, seed: ByteArray) : this(directory, File(directory, "unused-seed"), "", seed.copyOf())

    private fun file(key: ByteArray) = AtomicFile(File(directory, String(key)))

    @Suppress("unused")
    private fun get(key: ByteArray): ByteArray? = synchronized(LOCK) { file(key).readOrNull() }

    @Suppress("unused")
    private fun put(key: ByteArray, value: ByteArray): Unit = synchronized(LOCK) {
        val file = file(key)
        file.baseFile.parentFile!!.mkdirs()
        write(file, value)
    }

    @Suppress("unused")
    private fun delete(key: ByteArray): Unit = synchronized(LOCK) { file(key).delete() }

    @Suppress("unused")
    private fun seed(): ByteArray? = synchronized(LOCK) {
        if (held != null) return@synchronized held.copyOf()
        val sealed = AtomicFile(seedFile).readOrNull() ?: return@synchronized null
        val key = keyStore().getKey(keyAlias, null) as SecretKey? ?: error("the seed's key is gone from the Keystore")
        val cipher = Cipher.getInstance(AES_GCM)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed, 0, IV_BYTES))
        cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
    }

    @Suppress("unused")
    private fun putSeed(seed: ByteArray): Unit = synchronized(LOCK) {
        check(held == null) { "this storage holds the app's own seed" }
        val file = AtomicFile(seedFile)
        check(file.readOrNull() == null) { "a seed is already saved" }
        val cipher = Cipher.getInstance(AES_GCM)
        cipher.init(Cipher.ENCRYPT_MODE, keyStore().getKey(keyAlias, null) as SecretKey? ?: newKey())
        check(cipher.iv.size == IV_BYTES)
        seedFile.parentFile!!.mkdirs()
        write(file, cipher.iv + cipher.doFinal(seed))
    }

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
        val LOCK = Any()

        fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    }
}
