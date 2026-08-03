package com.example.nasclientandroid.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.example.nasclientandroid.data.ThemePreference

private val LightScheme = lightColorScheme(
    primary = Color(0xFF1667C1),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD7E9FF),
    onPrimaryContainer = Color(0xFF002F60),
    secondary = Color(0xFF23745A),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFC0EFDA),
    onSecondaryContainer = Color(0xFF002117),
    tertiary = Color(0xFF536D3C),
    background = Color(0xFFF8FBFF),
    onBackground = Color(0xFF141C24),
    surface = Color(0xFFF8FBFF),
    onSurface = Color(0xFF141C24),
    surfaceVariant = Color(0xFFE2EAF2),
    outline = Color(0xFF6F7882),
    error = Color(0xFFBA1A1A),
)

private val DarkScheme = darkColorScheme(
    primary = Color(0xFFA6C8FF),
    onPrimary = Color(0xFF00315D),
    primaryContainer = Color(0xFF312054),
    onPrimaryContainer = Color(0xFFEBDDFF),
    secondary = Color(0xFF70DBAC),
    onSecondary = Color(0xFF003829),
    secondaryContainer = Color(0xFF123D31),
    onSecondaryContainer = Color(0xFFB4F1D5),
    tertiary = Color(0xFFB7D599),
    background = Color(0xFF090B10),
    onBackground = Color(0xFFE4EAF1),
    surface = Color(0xFF10131A),
    onSurface = Color(0xFFE4EAF1),
    surfaceVariant = Color(0xFF24232E),
    outline = Color(0xFF8D8D9A),
    error = Color(0xFFFFB4AB),
)

@Composable
fun NasClientTheme(
    preference: ThemePreference,
    content: @Composable () -> Unit,
) {
    val target = if (preference == ThemePreference.Dark) DarkScheme else LightScheme
    MaterialTheme(
        colorScheme = animatedColorScheme(target),
        typography = MaterialTheme.typography,
        content = content,
    )
}

@Composable
private fun animatedColorScheme(target: ColorScheme): ColorScheme {
    @Composable
    fun animate(color: Color): Color {
        val value by animateColorAsState(color, tween(420), label = "themeColor")
        return value
    }
    return target.copy(
        primary = animate(target.primary),
        onPrimary = animate(target.onPrimary),
        primaryContainer = animate(target.primaryContainer),
        onPrimaryContainer = animate(target.onPrimaryContainer),
        secondary = animate(target.secondary),
        onSecondary = animate(target.onSecondary),
        secondaryContainer = animate(target.secondaryContainer),
        onSecondaryContainer = animate(target.onSecondaryContainer),
        background = animate(target.background),
        onBackground = animate(target.onBackground),
        surface = animate(target.surface),
        onSurface = animate(target.onSurface),
        surfaceVariant = animate(target.surfaceVariant),
        outline = animate(target.outline),
        error = animate(target.error),
    )
}

@Composable
fun GradientBackground(
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Box(
        modifier = modifier
            .fillMaxSize()
            .background(
                Brush.linearGradient(
                    listOf(
                        colors.background,
                        colors.primaryContainer.copy(alpha = 0.58f),
                        colors.secondaryContainer.copy(alpha = 0.46f),
                    ),
                ),
            ),
        content = content,
    )
}

@Stable
fun Modifier.glassSurface(radius: Int = 24): Modifier {
    val shape = RoundedCornerShape(radius.dp)
    return clip(shape)
        .background(Color.White.copy(alpha = 0.09f))
        .border(BorderStroke(1.dp, Color.White.copy(alpha = 0.15f)), shape)
}
