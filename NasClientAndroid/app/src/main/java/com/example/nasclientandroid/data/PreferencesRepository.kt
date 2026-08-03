package com.example.nasclientandroid.data

import android.content.Context
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.map
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.time.Instant
import java.util.UUID

private val Context.settingsDataStore by preferencesDataStore(name = "settings")

data class AppPreferences(
    val serverAddress: String = ServerAddress.DEFAULT,
    val theme: ThemePreference = ThemePreference.Dark,
    val transfers: List<TransferRecord> = emptyList(),
)

class PreferencesRepository(private val context: Context) {
    val preferences: Flow<AppPreferences> = context.settingsDataStore.data
        .catch { error ->
            if (error is IOException) emit(androidx.datastore.preferences.core.emptyPreferences())
            else throw error
        }
        .map { values ->
            AppPreferences(
                serverAddress = values[SERVER_ADDRESS] ?: ServerAddress.DEFAULT,
                theme = values[THEME]
                    ?.let { runCatching { ThemePreference.valueOf(it) }.getOrNull() }
                    ?: ThemePreference.Dark,
                transfers = decodeTransfers(values[TRANSFERS]),
            )
        }

    suspend fun setServerAddress(value: String) {
        context.settingsDataStore.edit { it[SERVER_ADDRESS] = value }
    }

    suspend fun setTheme(value: ThemePreference) {
        context.settingsDataStore.edit { it[THEME] = value.name }
    }

    suspend fun addTransfer(record: TransferRecord) {
        context.settingsDataStore.edit { values ->
            val records = buildList {
                add(record)
                addAll(decodeTransfers(values[TRANSFERS]).take(MAX_TRANSFER_RECORDS - 1))
            }
            values[TRANSFERS] = encodeTransfers(records)
        }
    }

    suspend fun clearTransfers() {
        context.settingsDataStore.edit { it.remove(TRANSFERS) }
    }

    private fun encodeTransfers(records: List<TransferRecord>): String {
        val array = JSONArray()
        records.take(MAX_TRANSFER_RECORDS).forEach { record ->
            array.put(
                JSONObject()
                    .put("id", record.id.toString())
                    .put("fileName", record.fileName)
                    .put("remotePath", record.remotePath)
                    .put("byteCount", record.byteCount)
                    .put("completedAt", record.completedAt.toString())
                    .put("direction", record.direction.name)
                    .put("succeeded", record.succeeded),
            )
        }
        return array.toString()
    }

    private fun decodeTransfers(rawValue: String?): List<TransferRecord> {
        if (rawValue.isNullOrBlank()) return emptyList()
        return runCatching {
            val array = JSONArray(rawValue)
            buildList {
                for (index in 0 until minOf(array.length(), MAX_TRANSFER_RECORDS)) {
                    val value = array.getJSONObject(index)
                    add(
                        TransferRecord(
                            id = UUID.fromString(value.getString("id")),
                            fileName = value.getString("fileName"),
                            remotePath = value.getString("remotePath"),
                            byteCount = value.getLong("byteCount"),
                            completedAt = Instant.parse(value.getString("completedAt")),
                            direction = TransferDirection.valueOf(value.getString("direction")),
                            succeeded = value.getBoolean("succeeded"),
                        ),
                    )
                }
            }
        }.getOrDefault(emptyList())
    }

    private companion object {
        const val MAX_TRANSFER_RECORDS = 500
        val SERVER_ADDRESS = stringPreferencesKey("server_address")
        val THEME = stringPreferencesKey("theme")
        val TRANSFERS = stringPreferencesKey("transfer_records")
    }
}
