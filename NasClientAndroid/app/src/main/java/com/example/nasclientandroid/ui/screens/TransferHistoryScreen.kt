package com.example.nasclientandroid.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.SyncAlt
import androidx.compose.material.icons.outlined.Upload
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.example.nasclientandroid.data.TransferDirection
import com.example.nasclientandroid.data.ActiveTransfer
import com.example.nasclientandroid.data.TransferRecord
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

@Composable
fun TransferHistoryScreen(
    records: List<TransferRecord>,
    activeTransfers: List<ActiveTransfer>,
    onClear: () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("传输记录", style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.weight(1f))
            if (records.isNotEmpty()) {
                IconButton(onClick = onClear) {
                    Icon(Icons.Outlined.DeleteSweep, contentDescription = "清除记录")
                }
            }
        }
        HorizontalDivider()
        if (records.isEmpty() && activeTransfers.isEmpty()) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(
                        Icons.Outlined.SyncAlt,
                        null,
                        Modifier.size(54.dp),
                        tint = MaterialTheme.colorScheme.primary,
                    )
                    Spacer(Modifier.height(10.dp))
                    Text("暂无传输", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "完成的上传和下载会显示在这里。",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        } else {
            LazyColumn {
                items(activeTransfers, key = ActiveTransfer::id) { transfer ->
                    ActiveTransferRow(transfer)
                    HorizontalDivider()
                }
                items(records, key = TransferRecord::id) { record ->
                    ListItem(
                        headlineContent = { Text(record.fileName, maxLines = 1) },
                        supportingContent = {
                            Text(
                                "${record.remotePath}\n${formatTransferTime(record)} · " +
                                    formatTransferBytes(record.byteCount),
                                maxLines = 2,
                            )
                        },
                        leadingContent = {
                            Icon(
                                if (record.direction == TransferDirection.Upload) {
                                    Icons.Outlined.Upload
                                } else {
                                    Icons.Outlined.Download
                                },
                                null,
                                tint = if (record.succeeded) {
                                    MaterialTheme.colorScheme.secondary
                                } else {
                                    MaterialTheme.colorScheme.error
                                },
                            )
                        },
                        trailingContent = {
                            Icon(
                                if (record.succeeded) Icons.Outlined.CloudDone
                                else Icons.Outlined.CloudOff,
                                contentDescription = if (record.succeeded) "成功" else "失败",
                            )
                        },
                    )
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun ActiveTransferRow(transfer: ActiveTransfer) {
    ListItem(
        headlineContent = { Text(transfer.fileName, maxLines = 1) },
        supportingContent = {
            Column {
                transfer.fraction?.let { progress ->
                    LinearProgressIndicator(
                        progress = { progress },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(4.dp))
                }
                val progressText = transfer.fraction
                    ?.let { "${(it * 100).toInt()}% · " }.orEmpty()
                Text(
                    "$progressText${formatTransferBytes(transfer.bytesTransferred)} · " +
                        "${formatTransferBytes(transfer.currentBytesPerSecond)}/s（平均 " +
                        "${formatTransferBytes(transfer.averageBytesPerSecond)}/s）",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                )
            }
        },
        leadingContent = {
            Icon(
                if (transfer.direction == TransferDirection.Upload) Icons.Outlined.Upload
                else Icons.Outlined.Download,
                null,
                tint = MaterialTheme.colorScheme.primary,
            )
        },
    )
}

private fun formatTransferTime(record: TransferRecord): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT)
        .withLocale(Locale.getDefault())
        .withZone(ZoneId.systemDefault())
        .format(record.completedAt)

private fun formatTransferBytes(value: Long): String {
    if (value < 1_000) return "$value B"
    val units = arrayOf("KB", "MB", "GB", "TB")
    var size = value.toDouble()
    var unit = -1
    while (size >= 1_000 && unit < units.lastIndex) {
        size /= 1_000
        unit++
    }
    return String.format(Locale.getDefault(), "%.1f %s", size, units[unit])
}
