package com.example.nasclientandroid.ui.screens

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.annotation.OptIn
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Fullscreen
import androidx.compose.material.icons.outlined.FullscreenExit
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import com.example.nasclientandroid.data.PreparedMediaPreview
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** 图片从私有缓存解码；音视频经鉴权 Range 请求边下边播。 */
@Composable
@OptIn(UnstableApi::class)
fun MediaPreviewDialog(
    preview: PreparedMediaPreview,
    mediaDataSourceFactory: DataSource.Factory,
    onDismiss: () -> Unit,
) {
    var fullscreen by remember(preview.id) { mutableStateOf(false) }
    ImmersiveFullscreenEffect(fullscreen)
    Dialog(
        onDismissRequest = {
            if (fullscreen) fullscreen = false else onDismiss()
        },
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            decorFitsSystemWindows = !fullscreen,
        ),
    ) {
        Surface(
            modifier = if (fullscreen) {
                Modifier.fillMaxSize()
            } else {
                Modifier.fillMaxWidth(0.96f).fillMaxHeight(0.9f)
            },
            shape = if (fullscreen) RectangleShape else MaterialTheme.shapes.extraLarge,
            tonalElevation = 10.dp,
        ) {
            Column(
                if (fullscreen) Modifier.fillMaxSize()
                else Modifier.fillMaxSize().padding(16.dp),
            ) {
                if (!fullscreen) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            preview.entry.name,
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            if (preview.entry.isPreviewableImage) {
                                "系统图片解码"
                            } else {
                                "Media3 / 系统解码器"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.width(12.dp))
                        if (!preview.entry.isPreviewableImage) {
                            IconButton(onClick = { fullscreen = true }) {
                                Icon(
                                    imageVector = Icons.Outlined.Fullscreen,
                                    contentDescription = "全屏播放",
                                )
                            }
                        }
                        Button(onClick = onDismiss) { Text("关闭") }
                    }
                }
                Box(
                    Modifier
                        .fillMaxSize()
                        .then(if (fullscreen) Modifier else Modifier.padding(top = 12.dp)),
                ) {
                    if (preview.entry.isPreviewableImage) {
                        val localPath = requireNotNull(preview.localPath) {
                            "图片预览缺少缓存文件。"
                        }
                        CachedImagePreview(File(localPath))
                    } else {
                        StreamingMediaPlayer(
                            fileName = preview.entry.name,
                            remotePath = preview.entry.path,
                            dataSourceFactory = mediaDataSourceFactory,
                        )
                    }
                    if (fullscreen) {
                        IconButton(
                            onClick = { fullscreen = false },
                            modifier = Modifier.align(Alignment.TopEnd).padding(12.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.FullscreenExit,
                                contentDescription = "退出全屏",
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ImmersiveFullscreenEffect(enabled: Boolean) {
    val context = LocalContext.current
    val activity = remember(context) { context.findActivity() }
    DisposableEffect(activity, enabled) {
        if (enabled && activity != null) {
            val window = activity.window
            WindowCompat.getInsetsController(window, window.decorView).apply {
                systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsetsCompat.Type.systemBars())
            }
        }
        onDispose {
            if (enabled && activity != null) {
                val window = activity.window
                WindowCompat.getInsetsController(window, window.decorView)
                    .show(WindowInsetsCompat.Type.systemBars())
            }
        }
    }
}

@Composable
private fun CachedImagePreview(file: File) {
    val result by produceState<Result<Bitmap>?>(initialValue = null, file) {
        value = withContext(Dispatchers.IO) {
            runCatching { decodeBoundedBitmap(file) }
        }
    }
    val decoded = result
    when {
        decoded == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            CircularProgressIndicator()
        }
        decoded.isSuccess -> {
            val bitmap = decoded.getOrThrow()
            DisposableEffect(bitmap) {
                onDispose { bitmap.recycle() }
            }
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = null,
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Fit,
            )
        }
        else -> PreviewFailure("当前设备无法解码该图片。")
    }
}

@Composable
@OptIn(UnstableApi::class)
private fun StreamingMediaPlayer(
    fileName: String,
    remotePath: String,
    dataSourceFactory: DataSource.Factory,
) {
    val context = LocalContext.current
    val player = remember(remotePath) {
        val mediaSourceFactory = DefaultMediaSourceFactory(dataSourceFactory)
        val mediaUri = Uri.Builder()
            .scheme("nas")
            .authority("media")
            .appendPath(fileName)
            .build()
        ExoPlayer.Builder(context)
            .setMediaSourceFactory(mediaSourceFactory)
            .build()
            .apply {
                setMediaItem(MediaItem.fromUri(mediaUri))
                playWhenReady = false
                prepare()
            }
    }
    var errorMessage by remember(player) { mutableStateOf<String?>(null) }
    DisposableEffect(player) {
        val listener = object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                errorMessage = "当前设备不支持该容器或音视频编码。"
            }
        }
        player.addListener(listener)
        onDispose {
            player.removeListener(listener)
            player.release()
        }
    }

    val playbackFailure = errorMessage
    if (playbackFailure != null) {
        PreviewFailure(playbackFailure)
    } else {
        AndroidView(
            factory = { viewContext ->
                PlayerView(viewContext).apply {
                    this.player = player
                    useController = true
                    keepScreenOn = true
                }
            },
            update = { it.player = player },
            modifier = Modifier.fillMaxSize(),
        )
    }
}

@Composable
private fun PreviewFailure(message: String) {
    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("无法播放或显示", style = MaterialTheme.typography.titleMedium)
        Text(
            message,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

private fun decodeBoundedBitmap(file: File): Bitmap {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.absolutePath, bounds)
    require(bounds.outWidth > 0 && bounds.outHeight > 0) { "图片尺寸无效。" }
    var sampleSize = 1
    while (bounds.outWidth / sampleSize > MAX_IMAGE_DIMENSION ||
        bounds.outHeight / sampleSize > MAX_IMAGE_DIMENSION
    ) {
        sampleSize *= 2
    }
    val options = BitmapFactory.Options().apply {
        inSampleSize = sampleSize
        inPreferredConfig = Bitmap.Config.HARDWARE
        inScaled = false
    }
    return requireNotNull(BitmapFactory.decodeFile(file.absolutePath, options)) {
        "图片解码失败。"
    }
}

private const val MAX_IMAGE_DIMENSION = 4_096

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
