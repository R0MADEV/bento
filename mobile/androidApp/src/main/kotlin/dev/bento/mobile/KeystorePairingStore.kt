package dev.bento.mobile

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.domain.PairingStore
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val KEYSTORE = "AndroidKeyStore"
private const val KEY_ALIAS = "bento-pairing"
private const val ENTRY = "pairing"
private const val CIPHER = "AES/GCM/NoPadding"
private const val IV_BYTES = 12
private const val TAG_BITS = 128

/** The pairing kept encrypted with a key that never leaves the Android Keystore. */
class KeystorePairingStore(context: Context) : PairingStore {
    private val preferences = context.getSharedPreferences("bento-pairing", Context.MODE_PRIVATE)

    override fun load(): Pairing? {
        val kept = preferences.getString(ENTRY, null) ?: return null
        // A pairing that cannot be read (a key lost with a reinstall) is as good as none.
        return runCatching { Pairing.decode(decrypt(kept)) }.getOrNull()
    }

    override fun save(pairing: Pairing) {
        preferences.edit().putString(ENTRY, encrypt(pairing.encode())).apply()
    }

    override fun clear() {
        preferences.edit().remove(ENTRY).apply()
    }

    private fun encrypt(text: String): String {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val sealed = cipher.iv + cipher.doFinal(text.encodeToByteArray())
        return Base64.encodeToString(sealed, Base64.NO_WRAP)
    }

    private fun decrypt(kept: String): String {
        val sealed = Base64.decode(kept, Base64.NO_WRAP)
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
        return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES).decodeToString()
    }

    private fun key(): SecretKey {
        val keystore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keystore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val spec = KeyGenParameterSpec.Builder(KEY_ALIAS, purposes)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
    }
}
