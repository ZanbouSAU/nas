package com.example.nasclientandroid.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.example.nasclientandroid.data.BinaryChunk
import com.example.nasclientandroid.data.RemoteFileEntry
import com.example.nasclientandroid.ui.AppViewModel
import kotlinx.coroutines.launch

/**
 * 固定 4 KiB 的分页十六进制编辑器。分页避免任意大文件进入应用内存；服务端保存时会
 * 校验原分页 SHA-256，并且只允许等长覆盖，防止并发编辑和意外改变文件长度。
 */
@Composable
fun HexEditorDialog(
    model: AppViewModel,
    entry: RemoteFileEntry,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val configuration = LocalConfiguration.current
    val density = LocalDensity.current
    val textMeasurer = rememberTextMeasurer()
    val hexTextStyle = MaterialTheme.typography.bodyMedium.copy(
        fontFamily = FontFamily.Monospace,
        letterSpacing = 0.sp,
        lineHeight = 20.sp,
    )
    val asciiTextStyle = MaterialTheme.typography.bodySmall.copy(
        fontFamily = FontFamily.Monospace,
        letterSpacing = 0.sp,
        lineHeight = 18.sp,
    )
    val editorWidth = minOf(configuration.screenWidthDp.dp * 0.96f, 1_100.dp) - 80.dp
    val bytesPerRow = remember(editorWidth, density.fontScale, hexTextStyle) {
        calculateBytesPerRow(
            availableWidthPx = with(density) { editorWidth.roundToPx() },
            measureWidth = { probe -> textMeasurer.measure(probe, hexTextStyle).size.width },
        )
    }
    val addressWidth = remember(density.fontScale, asciiTextStyle) {
        with(density) {
            textMeasurer.measure("000000000", asciiTextStyle).size.width.toDp() + 12.dp
        }
    }
    var offset by remember(entry.path) { mutableLongStateOf(0L) }
    var chunk by remember(entry.path) { mutableStateOf<BinaryChunk?>(null) }
    var hexText by remember(entry.path) { mutableStateOf("") }
    var originalHex by remember(entry.path) { mutableStateOf("") }
    var loading by remember(entry.path) { mutableStateOf(true) }
    var saving by remember(entry.path) { mutableStateOf(false) }
    var message by remember(entry.path) { mutableStateOf<String?>(null) }
    var formattedBytesPerRow by remember(entry.path) { mutableIntStateOf(bytesPerRow) }

    LaunchedEffect(entry.path, offset) {
        loading = true
        message = null
        val loaded = model.loadBinaryChunk(entry.path, offset)
        chunk = loaded
        if (loaded != null) {
            val formatted = loaded.bytes.toEditableHex(bytesPerRow)
            hexText = formatted
            originalHex = formatted
            formattedBytesPerRow = bytesPerRow
        }
        loading = false
    }

    val parsed = hexText.parseHexOrNull()
    val current = chunk
    val hasChanges = hexText != originalHex
    val rowBytes = if (hasChanges) formattedBytesPerRow else bytesPerRow
    val canSave = current != null &&
        parsed != null &&
        parsed.size == current.bytes.size &&
        parsed.isNotEmpty() &&
        hasChanges &&
        !saving

    LaunchedEffect(bytesPerRow, hasChanges) {
        val loaded = chunk
        if (!hasChanges && !loading && loaded != null && formattedBytesPerRow != bytesPerRow) {
            val formatted = loaded.bytes.toEditableHex(bytesPerRow)
            hexText = formatted
            originalHex = formatted
            formattedBytesPerRow = bytesPerRow
        }
    }

    Dialog(
        onDismissRequest = { if (!saving && hexText == originalHex) onDismiss() },
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth(0.96f)
                .fillMaxHeight(0.9f)
                .widthIn(max = 1_100.dp),
            shape = MaterialTheme.shapes.extraLarge,
            tonalElevation = 8.dp,
        ) {
            Column(Modifier.padding(20.dp)) {
                Text(entry.name, style = MaterialTheme.typography.titleMedium)
                Text(
                    "分页偏移 0x${offset.toString(16).uppercase()} · " +
                        "文件 ${current?.fileSize ?: entry.size} 字节",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
                Spacer(Modifier.height(10.dp))

                if (loading) {
                    CircularProgressIndicator()
                    Spacer(Modifier.weight(1f))
                } else if (current == null) {
                    Text("无法读取该分页。", color = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.weight(1f))
                } else if (current.bytes.isEmpty()) {
                    Text("这是一个空文件，没有可编辑字节。")
                    Spacer(Modifier.weight(1f))
                } else {
                    OutlinedTextField(
                        value = hexText,
                        onValueChange = { value ->
                            hexText = value
                                .filter { it.isWhitespace() || it.isHexDigit() }
                                .take(MAX_HEX_INPUT_CHARS)
                            message = null
                        },
                        modifier = Modifier.fillMaxWidth().weight(1f),
                        label = { Text("十六进制字节（仅允许等长覆盖）") },
                        supportingText = {
                            Text(
                                if (parsed == null) "存在不完整的十六进制字节"
                                else "${parsed.size}/${current.bytes.size} 字节",
                            )
                        },
                        isError = parsed == null || parsed.size != current.bytes.size,
                        textStyle = hexTextStyle,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text("ASCII 预览", style = MaterialTheme.typography.labelMedium)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(112.dp)
                            .verticalScroll(rememberScrollState()),
                    ) {
                        (parsed ?: current.bytes).toAsciiRows(offset, rowBytes).forEach { row ->
                            Row {
                                Text(
                                    row.address,
                                    modifier = Modifier.width(addressWidth),
                                    style = asciiTextStyle,
                                    maxLines = 1,
                                )
                                Text(row.text, style = asciiTextStyle, maxLines = 1)
                            }
                        }
                    }
                }

                message?.let {
                    Text(it, color = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.height(6.dp))
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    OutlinedButton(
                        onClick = { offset = (offset - BINARY_PAGE_BYTES).coerceAtLeast(0L) },
                        enabled = !loading && !saving && offset > 0 && hexText == originalHex,
                    ) { Text("上一页") }
                    Spacer(Modifier.width(8.dp))
                    OutlinedButton(
                        onClick = { offset += BINARY_PAGE_BYTES },
                        enabled = !loading && !saving && current != null &&
                            offset + current.bytes.size < current.fileSize &&
                            hexText == originalHex,
                    ) { Text("下一页") }
                    Spacer(Modifier.weight(1f))
                    TextButton(
                        onClick = { hexText = originalHex },
                        enabled = !saving && hexText != originalHex,
                    ) { Text("还原") }
                    TextButton(
                        onClick = onDismiss,
                        enabled = !saving && hexText == originalHex,
                    ) { Text("关闭") }
                    Spacer(Modifier.width(8.dp))
                    Button(
                        onClick = {
                            val page = current ?: return@Button
                            val bytes = parsed ?: return@Button
                            saving = true
                            scope.launch {
                                val saved = model.saveBinaryChunk(page, bytes)
                                if (saved != null) {
                                    chunk = saved
                                    val formatted = saved.bytes.toEditableHex(rowBytes)
                                    hexText = formatted
                                    originalHex = formatted
                                    formattedBytesPerRow = rowBytes
                                } else {
                                    message = "保存失败；若文件已在其他设备修改，请重新打开分页。"
                                }
                                saving = false
                            }
                        },
                        enabled = canSave,
                    ) { Text(if (saving) "保存中…" else "保存") }
                }
            }
        }
    }
}

internal fun ByteArray.toEditableHex(bytesPerRow: Int): String =
    asList().chunked(bytesPerRow).joinToString("\n") { row ->
        row.joinToString(" ") { byte -> "%02X".format(byte.toInt() and 0xff) }
    }

private fun String.parseHexOrNull(): ByteArray? {
    val compact = filterNot(Char::isWhitespace)
    if (compact.length % 2 != 0 || compact.any { !it.isHexDigit() }) return null
    return ByteArray(compact.length / 2) { index ->
        compact.substring(index * 2, index * 2 + 2).toInt(16).toByte()
    }
}

private fun ByteArray.toAsciiRows(startOffset: Long, bytesPerRow: Int): List<AsciiRow> =
    asList().chunked(bytesPerRow).mapIndexed { index, row ->
        val address = startOffset + index * bytesPerRow
        val ascii = row.joinToString("") { byte ->
            val value = byte.toInt() and 0xff
            if (value in 0x20..0x7e) value.toChar().toString() else "."
        }
        AsciiRow("%09X".format(address), ascii)
    }

internal fun calculateBytesPerRow(
    availableWidthPx: Int,
    measureWidth: (String) -> Int,
): Int {
    if (availableWidthPx <= 0) return MIN_BYTES_PER_ROW
    return (MIN_BYTES_PER_ROW..MAX_BYTES_PER_ROW).lastOrNull { count ->
        val probe = List(count) { "FF" }.joinToString(" ")
        measureWidth(probe) <= availableWidthPx
    } ?: MIN_BYTES_PER_ROW
}

private data class AsciiRow(val address: String, val text: String)

private fun Char.isHexDigit(): Boolean = this in '0'..'9' || this in 'a'..'f' || this in 'A'..'F'

private const val BINARY_PAGE_BYTES = 4_096L
private const val MIN_BYTES_PER_ROW = 4
private const val MAX_BYTES_PER_ROW = 16
private const val MAX_HEX_INPUT_CHARS = 16_384
