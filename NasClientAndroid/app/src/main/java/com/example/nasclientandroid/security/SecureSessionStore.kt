package com.example.nasclientandroid.security

import android.annotation.SuppressLint
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.example.nasclientandroid.data.SessionCredential
import org.json.JSONObject
import java.nio.charset.StandardCharsets
import java.security.KeyStore
import java.security.MessageDigest
import java.time.Instant
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@SuppressLint("ApplySharedPref", "UseKtx")
/**
 * 使用 Android Keystore 中不可导出的 AES-256-GCM 密钥保存每台服务器的会话。
 *
 * SharedPreferences 只包含随机 IV 与密文；解密或格式校验失败时删除损坏记录，避免
 * 应用永久陷入无法恢复的启动循环。
 */
class SecureSessionStore(context: Context) {
    private val preferences = context.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
    private val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }

    @Synchronized
    fun save(serverAddress: String, credential: SessionCredential) {
        val plaintext = JSONObject()
            .put("accessToken", credential.accessToken)
            .put("refreshToken", credential.refreshToken)
            .put("expiresAt", credential.expiresAt.toString())
            .put("email", credential.email)
            .toString()
            .toByteArray(StandardCharsets.UTF_8)
        try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
            val ciphertext = cipher.doFinal(plaintext)
            val encoded = buildString {
                append(Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                append('.')
                append(Base64.encodeToString(ciphertext, Base64.NO_WRAP))
            }
            check(preferences.edit().putString(accountKey(serverAddress), encoded).commit()) {
                "无法安全保存登录状态。"
            }
        } finally {
            plaintext.fill(0)
        }
    }

    @Synchronized
    fun load(serverAddress: String): SessionCredential? {
        val key = accountKey(serverAddress)
        val encoded = preferences.getString(key, null) ?: return null
        return runCatching {
            val parts = encoded.split('.', limit = 2)
            require(parts.size == 2)
            val iv = Base64.decode(parts[0], Base64.NO_WRAP)
            val ciphertext = Base64.decode(parts[1], Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
            val plaintext = cipher.doFinal(ciphertext)
            try {
                val json = JSONObject(String(plaintext, StandardCharsets.UTF_8))
                SessionCredential(
                    accessToken = json.getString("accessToken"),
                    refreshToken = json.getString("refreshToken"),
                    expiresAt = Instant.parse(json.getString("expiresAt")),
                    email = json.getString("email"),
                )
            } finally {
                plaintext.fill(0)
            }
        }.getOrElse {
            preferences.edit().remove(key).commit()
            null
        }
    }

    @Synchronized
    fun delete(serverAddress: String) {
        check(preferences.edit().remove(accountKey(serverAddress)).commit()) {
            "无法清除本地登录状态。"
        }
    }

    private fun getOrCreateKey(): SecretKey {
        (keyStore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val specification = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setRandomizedEncryptionRequired(true)
            .setUserAuthenticationRequired(false)
            .build()
        generator.init(specification)
        return generator.generateKey()
    }

    private fun accountKey(serverAddress: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(serverAddress.toByteArray(StandardCharsets.UTF_8))
        return Base64.encodeToString(digest, Base64.NO_WRAP or Base64.URL_SAFE)
    }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val KEY_ALIAS = "com.example.nasclientandroid.session-key.v1"
        const val PREFERENCES_NAME = "secure_sessions_v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val GCM_TAG_BITS = 128
    }
}
