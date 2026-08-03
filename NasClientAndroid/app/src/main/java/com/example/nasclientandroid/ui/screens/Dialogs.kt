package com.example.nasclientandroid.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.example.nasclientandroid.data.Challenge
import com.example.nasclientandroid.data.PendingUpload
import com.example.nasclientandroid.data.RemoteFileEntry
import com.example.nasclientandroid.ui.AppViewModel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun ServerSettingsDialog(
    currentAddress: String,
    busy: Boolean,
    onDismiss: () -> Unit,
    onSave: (String) -> Unit,
) {
    var value by rememberSaveable(currentAddress) { mutableStateOf(currentAddress) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("服务器设置") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(
                    value = value,
                    onValueChange = { value = it.take(2048) },
                    label = { Text("服务器地址") },
                    placeholder = { Text("http://10.0.2.2:6182") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    "公网地址必须使用 HTTPS；HTTP 仅允许模拟器、本机或局域网。",
                    style = androidx.compose.material3.MaterialTheme.typography.bodySmall,
                )
            }
        },
        confirmButton = {
            Button(onClick = { onSave(value) }, enabled = !busy && value.isNotBlank()) {
                Text("保存")
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

@Composable
fun CreateItemDialog(
    directory: Boolean,
    onDismiss: () -> Unit,
    onCreate: (String) -> Unit,
) {
    var name by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (directory) "新建文件夹" else "新建文件") },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it.take(255) },
                label = { Text("名称") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            Button(
                onClick = {
                    onCreate(name)
                    onDismiss()
                },
                enabled = name.isNotBlank(),
            ) {
                Text("创建")
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

@Composable
fun TransferItemDialog(
    entries: List<RemoteFileEntry>,
    copy: Boolean,
    onDismiss: () -> Unit,
    onConfirm: (String, Boolean) -> Unit,
) {
    val single = entries.singleOrNull()
    var destination by rememberSaveable(entries.map(RemoteFileEntry::path)) {
        mutableStateOf(single?.path ?: "")
    }
    var overwrite by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (copy) "复制" else "移动或重命名") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    if (single != null) {
                        single.path
                    } else {
                        "已选择 ${entries.size} 个项目；各项目保留原名称，留空表示根目录。"
                    },
                    style = androidx.compose.material3.MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = destination,
                    onValueChange = { destination = it.take(2048) },
                    label = { Text(if (single == null) "目标文件夹相对路径" else "目标相对路径") },
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = overwrite, onCheckedChange = { overwrite = it })
                    Text("覆盖同名目标")
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    onConfirm(destination, overwrite)
                    onDismiss()
                },
                enabled = destination.isNotBlank() || single == null,
            ) {
                Text(if (copy) "复制" else "移动")
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

@Composable
fun DeleteConfirmationDialog(
    entries: List<RemoteFileEntry>,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val single = entries.singleOrNull()
    AlertDialog(
        onDismissRequest = onDismiss,
        icon = { Icon(Icons.Outlined.Warning, contentDescription = null) },
        title = { Text("确认删除") },
        text = {
            Text(
                if (single == null) {
                    "所选 ${entries.size} 个文件和文件夹将永久删除；文件夹内容也会一并删除。"
                } else if (single.isDirectory) {
                    "“${single.name}”及其中的所有内容将从服务器永久删除。"
                } else {
                    "“${single.name}”将从服务器永久删除。"
                },
            )
        },
        confirmButton = {
            Button(
                onClick = {
                    onConfirm()
                    onDismiss()
                },
            ) { Text("删除") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

@Composable
fun DeleteAccountDialog(
    model: AppViewModel,
    email: String,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var password by remember { mutableStateOf("") }
    var confirmation by remember { mutableStateOf("") }
    var deleting by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = { if (!deleting) onDismiss() },
        icon = { Icon(Icons.Outlined.Warning, contentDescription = null) },
        title = { Text("永久删除账户") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("账户、登录会话以及服务端的全部文件将立即永久删除，无法恢复。")
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it.take(72) },
                    label = { Text("当前密码") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = confirmation,
                    onValueChange = { confirmation = it.take(254) },
                    label = { Text("输入当前邮箱以确认") },
                    supportingText = { Text(email) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    deleting = true
                    scope.launch {
                        if (model.deleteAccount(password)) onDismiss()
                        deleting = false
                    }
                },
                enabled = !deleting && password.isNotEmpty() && confirmation == email,
            ) {
                if (deleting) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(6.dp))
                }
                Text("永久删除")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !deleting) { Text("取消") }
        },
    )
}

@Composable
fun TextEditorDialog(
    model: AppViewModel,
    entry: RemoteFileEntry,
    onDismiss: () -> Unit,
) {
    var content by remember(entry.path) { mutableStateOf("") }
    var loading by remember(entry.path) { mutableStateOf(true) }
    var loaded by remember(entry.path) { mutableStateOf(false) }
    LaunchedEffect(entry.path) {
        val result = model.loadSelectedText()
        if (result != null) {
            content = result.content
            loaded = true
        }
        loading = false
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth(0.94f)
                .fillMaxHeight(0.86f)
                .widthIn(max = 1_000.dp),
            shape = androidx.compose.material3.MaterialTheme.shapes.extraLarge,
            tonalElevation = 8.dp,
        ) {
            Column(Modifier.padding(20.dp)) {
                Text(entry.name, fontWeight = FontWeight.Bold)
                Text(
                    entry.path,
                    style = androidx.compose.material3.MaterialTheme.typography.bodySmall,
                )
                Spacer(Modifier.height(12.dp))
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    if (loading) {
                        CircularProgressIndicator(Modifier.align(Alignment.Center))
                    } else {
                        OutlinedTextField(
                            value = content,
                            onValueChange = { content = it },
                            enabled = loaded,
                            label = { Text("UTF-8 文本") },
                            modifier = Modifier.fillMaxWidth().fillMaxHeight(),
                        )
                    }
                }
                Spacer(Modifier.height(12.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    TextButton(onClick = onDismiss) { Text("取消") }
                    Spacer(Modifier.width(8.dp))
                    Button(
                        onClick = {
                            model.saveText(entry.path, content)
                            onDismiss()
                        },
                        enabled = loaded && content.toByteArray().size <= MAX_TEXT_BYTES,
                    ) {
                        Text("保存")
                    }
                }
            }
        }
    }
}

@Composable
fun UploadOptionsDialog(
    items: List<PendingUpload>,
    unzip: Boolean,
    onDismiss: () -> Unit,
    onConfirm: (Boolean) -> Unit,
) {
    var overwrite by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (unzip) "上传并解压 ZIP" else "上传文件") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items.take(20).forEach {
                    Text("• ${it.displayName}", maxLines = 1)
                }
                if (items.size > 20) Text("以及其他 ${items.size - 20} 个文件")
                HorizontalDivider()
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(checked = overwrite, onCheckedChange = { overwrite = it })
                    Spacer(Modifier.width(10.dp))
                    Text("覆盖同名文件")
                }
                if (unzip) {
                    Text("ZIP 将由服务器安全检查后解压到当前目录。")
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    onConfirm(overwrite)
                    onDismiss()
                },
            ) { Text("开始上传") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

@Composable
fun ChangeEmailDialog(
    model: AppViewModel,
    busy: Boolean,
    onDismiss: () -> Unit,
) {
    var newEmail by rememberSaveable { mutableStateOf("") }
    // Passwords and verification codes must not be serialized into saved instance state.
    var password by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var challenge by remember { mutableStateOf<Challenge?>(null) }
    var resendAt by remember { mutableLongStateOf(0L) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current

    LaunchedEffect(resendAt) {
        while (resendAt > System.currentTimeMillis()) {
            now = System.currentTimeMillis()
            delay(1_000)
        }
        now = System.currentTimeMillis()
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("修改邮箱") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(
                    value = newEmail,
                    onValueChange = {
                        newEmail = it.take(254)
                        challenge = null
                    },
                    label = { Text("新邮箱") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    label = { Text("当前密码") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedButton(
                    onClick = {
                        focusManager.clearFocus()
                        scope.launch {
                            val issued = model.requestEmailChange(newEmail, password)
                            if (issued != null) {
                                challenge = issued
                                password = ""
                                resendAt = System.currentTimeMillis() +
                                    issued.resendAfterSeconds * 1_000
                            }
                        }
                    },
                    enabled = !busy && now >= resendAt && newEmail.contains('@') &&
                        password.toByteArray().size in 8..72,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    val remaining = ((resendAt - now + 999) / 1_000).coerceAtLeast(0)
                    Text(if (remaining > 0) "${remaining} 秒" else "发送新邮箱验证码")
                }
                if (challenge != null) {
                    OutlinedTextField(
                        value = code,
                        onValueChange = { value ->
                            code = value.filter { it in '0'..'9' }.take(6)
                        },
                        label = { Text("6 位验证码") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    val issued = challenge ?: return@Button
                    scope.launch {
                        if (model.changeEmail(issued.challengeId, code)) onDismiss()
                    }
                },
                enabled = !busy && challenge != null &&
                    code.length == 6 && code.all { it in '0'..'9' },
            ) {
                if (busy) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(6.dp))
                }
                Text("确认修改")
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("取消") } },
    )
}

private const val MAX_TEXT_BYTES = 5 * 1024 * 1024
