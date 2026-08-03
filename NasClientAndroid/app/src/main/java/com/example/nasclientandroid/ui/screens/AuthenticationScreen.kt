package com.example.nasclientandroid.ui.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.LightMode
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Mail
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.example.nasclientandroid.data.Challenge
import com.example.nasclientandroid.data.ThemePreference
import com.example.nasclientandroid.ui.AppUiState
import com.example.nasclientandroid.ui.AppViewModel
import com.example.nasclientandroid.ui.theme.glassSurface
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private enum class AuthMode(val title: String) {
    Login("登录"),
    Register("注册"),
    PasswordReset("找回密码"),
}

@Composable
fun AuthenticationScreen(
    model: AppViewModel,
    state: AppUiState,
    contentPadding: PaddingValues,
) {
    var mode by rememberSaveable { mutableStateOf(AuthMode.Login) }
    var email by rememberSaveable { mutableStateOf("") }
    var fullName by rememberSaveable { mutableStateOf("") }
    // Secrets must not enter Android's saved-instance-state Bundle.
    var password by remember { mutableStateOf("") }
    var confirmation by remember { mutableStateOf("") }
    var verificationCode by remember { mutableStateOf("") }
    var challenge by remember { mutableStateOf<Challenge?>(null) }
    var resendAtMillis by rememberSaveable { mutableLongStateOf(0L) }
    var nowMillis by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var showingServerSettings by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current

    LaunchedEffect(resendAtMillis) {
        while (resendAtMillis > System.currentTimeMillis()) {
            nowMillis = System.currentTimeMillis()
            delay(1_000)
        }
        nowMillis = System.currentTimeMillis()
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(contentPadding)
            .padding(20.dp),
    ) {
        Row(
            modifier = Modifier.align(Alignment.TopEnd),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            IconButton(onClick = { showingServerSettings = true }) {
                Icon(Icons.Outlined.Settings, contentDescription = "服务器设置")
            }
            IconButton(
                onClick = {
                    model.setTheme(
                        if (state.theme == ThemePreference.Dark) ThemePreference.Light
                        else ThemePreference.Dark,
                    )
                },
            ) {
                Icon(
                    if (state.theme == ThemePreference.Dark) Icons.Outlined.LightMode
                    else Icons.Outlined.DarkMode,
                    contentDescription = "切换亮暗主题",
                )
            }
        }

        Surface(
            modifier = Modifier
                .align(Alignment.Center)
                .fillMaxWidth()
                .widthIn(max = 520.dp)
                .glassSurface(28),
            color = MaterialTheme.colorScheme.surface.copy(alpha = 0.76f),
            tonalElevation = 8.dp,
            shape = MaterialTheme.shapes.extraLarge,
        ) {
            Column(
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 26.dp, vertical = 28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(
                    Icons.Outlined.Dns,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(46.dp),
                )
                Spacer(Modifier.height(10.dp))
                Text(
                    "Nas Client",
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    if (state.usesUnencryptedHttp) "本地 HTTP · 未加密" else "HTTPS · 已加密",
                    color = if (state.usesUnencryptedHttp) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.secondary
                    },
                    style = MaterialTheme.typography.labelMedium,
                )
                Spacer(Modifier.height(20.dp))

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    AuthMode.entries.forEach { candidate ->
                        FilterChip(
                            selected = mode == candidate,
                            onClick = {
                                mode = candidate
                                challenge = null
                                password = ""
                                confirmation = ""
                                verificationCode = ""
                                resendAtMillis = 0
                            },
                            label = { Text(candidate.title) },
                        )
                    }
                }
                Spacer(Modifier.height(18.dp))

                AnimatedContent(
                    targetState = mode,
                    transitionSpec = {
                        fadeIn(tween(220)) togetherWith fadeOut(tween(160))
                    },
                    label = "authMode",
                ) { currentMode ->
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (currentMode == AuthMode.Register) {
                            AuthTextField(
                                value = fullName,
                                onValueChange = { fullName = it.take(50) },
                                label = "姓名（可选）",
                                icon = Icons.Outlined.Person,
                                imeAction = ImeAction.Next,
                            )
                        }
                        AuthTextField(
                            value = email,
                            onValueChange = {
                                email = it.take(254)
                                if (challenge != null) challenge = null
                            },
                            label = "邮箱",
                            icon = Icons.Outlined.Mail,
                            keyboardType = KeyboardType.Email,
                            imeAction = ImeAction.Next,
                            contentType = ContentType.EmailAddress,
                        )

                        if (
                            currentMode != AuthMode.Login ||
                            challenge == null
                        ) {
                            AuthTextField(
                                value = password,
                                onValueChange = { password = it },
                                label = if (currentMode == AuthMode.PasswordReset) {
                                    "新密码"
                                } else {
                                    "密码"
                                },
                                icon = Icons.Outlined.Lock,
                                password = true,
                                imeAction = ImeAction.Next,
                                contentType = if (currentMode == AuthMode.Register) {
                                    ContentType.NewPassword
                                } else {
                                    ContentType.Password
                                },
                            )
                        }
                        if (currentMode != AuthMode.Login) {
                            AuthTextField(
                                value = confirmation,
                                onValueChange = { confirmation = it },
                                label = "确认密码",
                                icon = Icons.Outlined.Lock,
                                password = true,
                                imeAction = ImeAction.Next,
                                contentType = ContentType.NewPassword,
                            )
                        }

                        AnimatedVisibility(challenge != null) {
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(
                                    "验证码已发送至 ${maskedEmail(email)}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                AuthTextField(
                                    value = verificationCode,
                                    onValueChange = {
                                        verificationCode = asciiVerificationCode(it)
                                    },
                                    label = "6 位验证码",
                                    icon = Icons.Outlined.Lock,
                                    keyboardType = KeyboardType.NumberPassword,
                                    imeAction = ImeAction.Done,
                                    contentType = ContentType.SmsOtpCode,
                                )
                            }
                        }

                        if (currentMode != AuthMode.Login) {
                            OutlinedButton(
                                onClick = {
                                    focusManager.clearFocus()
                                    scope.launch {
                                        val issued = when (currentMode) {
                                            AuthMode.Register ->
                                                model.requestRegistrationCode(email)
                                            AuthMode.PasswordReset ->
                                                model.requestPasswordResetCode(email)
                                            AuthMode.Login -> null
                                        }
                                        if (issued != null) {
                                            challenge = issued
                                            verificationCode = ""
                                            resendAtMillis = System.currentTimeMillis() +
                                                issued.resendAfterSeconds * 1_000
                                        }
                                    }
                                },
                                enabled = !state.busy &&
                                    validEmail(email) &&
                                    nowMillis >= resendAtMillis,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                val remaining = ((resendAtMillis - nowMillis + 999) / 1_000)
                                    .coerceAtLeast(0)
                                Text(
                                    if (remaining > 0) "${remaining} 秒后可重发"
                                    else if (challenge == null) "发送验证码" else "重新发送验证码",
                                )
                            }
                        }
                        if (currentMode == AuthMode.Login && challenge != null) {
                            OutlinedButton(
                                onClick = {
                                    challenge = null
                                    verificationCode = ""
                                    resendAtMillis = 0
                                },
                                enabled = !state.busy,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text("重新输入密码获取验证码")
                            }
                        }

                        Button(
                            onClick = {
                                focusManager.clearFocus()
                                scope.launch {
                                    when (currentMode) {
                                        AuthMode.Login -> {
                                            if (challenge == null) {
                                                val issued = model.beginLogin(email, password)
                                                if (issued != null) {
                                                    challenge = issued
                                                    password = ""
                                                    resendAtMillis = System.currentTimeMillis() +
                                                        issued.resendAfterSeconds * 1_000
                                                }
                                            } else if (
                                                model.verifyLogin(
                                                    challenge!!.challengeId,
                                                    verificationCode,
                                                )
                                            ) {
                                                password = ""
                                                verificationCode = ""
                                            }
                                        }
                                        AuthMode.Register -> {
                                            val issued = challenge ?: return@launch
                                            if (
                                                model.register(
                                                    email,
                                                    password,
                                                    confirmation,
                                                    fullName,
                                                    issued.challengeId,
                                                    verificationCode,
                                                )
                                            ) {
                                                password = ""
                                                confirmation = ""
                                                verificationCode = ""
                                            }
                                        }
                                        AuthMode.PasswordReset -> {
                                            val issued = challenge ?: return@launch
                                            if (
                                                model.resetPassword(
                                                    issued.challengeId,
                                                    verificationCode,
                                                    password,
                                                    confirmation,
                                                )
                                            ) {
                                                mode = AuthMode.Login
                                                challenge = null
                                                password = ""
                                                confirmation = ""
                                                verificationCode = ""
                                            }
                                        }
                                    }
                                }
                            },
                            enabled = !state.busy && when (currentMode) {
                                AuthMode.Login -> if (challenge == null) {
                                    validEmail(email) && validPassword(password)
                                } else {
                                    validCode(verificationCode)
                                }
                                AuthMode.Register -> challenge != null &&
                                    validEmail(email) &&
                                    validPassword(password) &&
                                    password == confirmation &&
                                    validCode(verificationCode)
                                AuthMode.PasswordReset -> challenge != null &&
                                    validPassword(password) &&
                                    password == confirmation &&
                                    validCode(verificationCode)
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            if (state.busy) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(18.dp),
                                    strokeWidth = 2.dp,
                                )
                                Spacer(Modifier.width(8.dp))
                            }
                            Text(
                                when (currentMode) {
                                    AuthMode.Login ->
                                        if (challenge == null) "发送登录验证码" else "登录"
                                    AuthMode.Register -> "创建账户"
                                    AuthMode.PasswordReset -> "重置密码"
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    if (showingServerSettings) {
        ServerSettingsDialog(
            currentAddress = state.serverAddress,
            busy = state.busy,
            onDismiss = { showingServerSettings = false },
            onSave = { value ->
                scope.launch {
                    if (model.applyServerAddress(value)) showingServerSettings = false
                }
            },
        )
    }
}

@Composable
private fun AuthTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    icon: ImageVector,
    keyboardType: KeyboardType = KeyboardType.Text,
    imeAction: ImeAction,
    password: Boolean = false,
    contentType: ContentType? = null,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = Modifier
            .fillMaxWidth()
            .then(
                if (contentType != null) Modifier.semantics { this.contentType = contentType }
                else Modifier,
            ),
        label = { Text(label) },
        leadingIcon = { Icon(icon, contentDescription = null) },
        singleLine = true,
        visualTransformation = if (password) {
            PasswordVisualTransformation()
        } else {
            androidx.compose.ui.text.input.VisualTransformation.None
        },
        keyboardOptions = KeyboardOptions(
            keyboardType = keyboardType,
            imeAction = imeAction,
        ),
    )
}

private fun validEmail(value: String): Boolean {
    val trimmed = value.trim()
    val at = trimmed.indexOf('@')
    return trimmed.length <= 254 && at > 0 && at < trimmed.lastIndex
}

private fun validPassword(value: String): Boolean = value.toByteArray().size in 8..72

private fun validCode(value: String): Boolean =
    value.length == 6 && value.all { it in '0'..'9' }

private fun asciiVerificationCode(value: String): String =
    value.filter { it in '0'..'9' }.take(6)

private fun maskedEmail(value: String): String {
    val parts = value.trim().split('@', limit = 2)
    return if (parts.size == 2 && parts[0].isNotEmpty()) {
        "${parts[0].first()}***@${parts[1]}"
    } else {
        value
    }
}
