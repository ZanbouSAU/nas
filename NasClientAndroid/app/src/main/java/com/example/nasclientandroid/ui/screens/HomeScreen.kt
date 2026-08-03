package com.example.nasclientandroid.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.automirrored.outlined.Sort
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.FilePresent
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.LightMode
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.MoveToInbox
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.PlayCircle
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material.icons.outlined.SyncAlt
import androidx.compose.material.icons.outlined.Upload
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.example.nasclientandroid.data.BrowserSort
import com.example.nasclientandroid.data.ActiveTransfer
import com.example.nasclientandroid.data.TransferDirection
import com.example.nasclientandroid.data.MainSection
import com.example.nasclientandroid.data.PendingUpload
import com.example.nasclientandroid.data.RemoteFileEntry
import com.example.nasclientandroid.data.RemotePath
import com.example.nasclientandroid.data.ThemePreference
import com.example.nasclientandroid.ui.AppUiState
import com.example.nasclientandroid.ui.AppViewModel
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.launch

@Composable
@OptIn(ExperimentalMaterial3Api::class)
fun HomeScreen(
    model: AppViewModel,
    state: AppUiState,
    contentPadding: PaddingValues,
) {
    val scope = rememberCoroutineScope()
    var showingSettings by rememberSaveable { mutableStateOf(false) }
    var showingEmailChange by rememberSaveable { mutableStateOf(false) }
    var showingLogoutAll by rememberSaveable { mutableStateOf(false) }
    var showingDeleteAccount by rememberSaveable { mutableStateOf(false) }
    var showingCreateFile by rememberSaveable { mutableStateOf(false) }
    var showingCreateDirectory by rememberSaveable { mutableStateOf(false) }
    var showingMove by rememberSaveable { mutableStateOf(false) }
    var showingCopy by rememberSaveable { mutableStateOf(false) }
    var showingDelete by rememberSaveable { mutableStateOf(false) }
    var showingEditor by rememberSaveable { mutableStateOf(false) }
    var showingHexEditor by rememberSaveable { mutableStateOf(false) }
    var showingUploadOptions by rememberSaveable { mutableStateOf(false) }
    var pendingUploads by remember { mutableStateOf<List<PendingUpload>>(emptyList()) }
    var pendingUploadUnzip by rememberSaveable { mutableStateOf(false) }
    var accountMenu by remember { mutableStateOf(false) }
    var newMenu by remember { mutableStateOf(false) }
    var uploadMenu by remember { mutableStateOf(false) }
    var sortMenu by remember { mutableStateOf(false) }

    val uploadLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris ->
        pendingUploads = model.describeUploads(uris)
        showingUploadOptions = pendingUploads.isNotEmpty()
    }
    val zipLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        pendingUploads = uri?.let { model.describeUploads(listOf(it)) }.orEmpty()
        showingUploadOptions = pendingUploads.isNotEmpty()
    }
    val downloadLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream"),
    ) { uri ->
        if (uri != null) model.downloadSelected(uri)
    }
    val downloadDirectoryLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) model.downloadSelectedToDirectory(uri)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(contentPadding),
    ) {
        TopAppBar(
            title = {
                Column {
                    Text(
                        if (state.currentPath.isEmpty()) "Nas Client" else state.currentPath,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        state.session?.email.orEmpty(),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            navigationIcon = {
                if (state.section == MainSection.Files && state.currentPath.isNotEmpty()) {
                    IconButton(onClick = { model.navigate(RemotePath.parent(state.currentPath)) }) {
                        Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "上一级")
                    }
                }
            },
            actions = {
                if (state.section == MainSection.Files) {
                    IconButton(onClick = model::refreshFiles, enabled = !state.loadingFiles) {
                        Icon(Icons.Outlined.Refresh, contentDescription = "刷新")
                    }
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
                Box {
                    IconButton(onClick = { accountMenu = true }) {
                        Icon(Icons.Outlined.MoreVert, contentDescription = "账户与设置")
                    }
                    DropdownMenu(expanded = accountMenu, onDismissRequest = { accountMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("服务器设置") },
                            leadingIcon = { Icon(Icons.Outlined.Settings, null) },
                            onClick = {
                                accountMenu = false
                                showingSettings = true
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("修改邮箱") },
                            leadingIcon = { Icon(Icons.Outlined.Person, null) },
                            onClick = {
                                accountMenu = false
                                showingEmailChange = true
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("退出登录") },
                            leadingIcon = { Icon(Icons.AutoMirrored.Outlined.Logout, null) },
                            onClick = {
                                accountMenu = false
                                model.logout()
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("退出所有设备") },
                            leadingIcon = { Icon(Icons.Outlined.Delete, null) },
                            onClick = {
                                accountMenu = false
                                showingLogoutAll = true
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("永久删除账户") },
                            leadingIcon = { Icon(Icons.Outlined.Delete, null) },
                            onClick = {
                                accountMenu = false
                                showingDeleteAccount = true
                            },
                        )
                    }
                }
            },
            colors = TopAppBarDefaults.topAppBarColors(
                containerColor = MaterialTheme.colorScheme.surface.copy(alpha = 0.68f),
            ),
        )

        BoxWithConstraints(Modifier.fillMaxSize()) {
            val wide = maxWidth >= 760.dp
            if (wide) {
                Row(Modifier.fillMaxSize()) {
                    MainNavigationRail(state, model)
                    VerticalDivider(Modifier.fillMaxHeight().width(1.dp))
                    HomeContent(
                        modifier = Modifier.weight(1f),
                        model = model,
                        state = state,
                        onCreateFile = { showingCreateFile = true },
                        onCreateDirectory = { showingCreateDirectory = true },
                        onUpload = {
                            pendingUploadUnzip = false
                            uploadLauncher.launch(arrayOf("*/*"))
                        },
                        onUploadZip = {
                            pendingUploadUnzip = true
                            zipLauncher.launch(arrayOf("application/zip", "application/octet-stream"))
                        },
                        onDownload = {
                            val entry = state.selectedEntry
                            if (entry != null) {
                                val name = if (entry.isDirectory) "${entry.name}.zip" else entry.name
                                downloadLauncher.launch(name)
                            } else if (state.selectedPaths.isNotEmpty()) {
                                downloadDirectoryLauncher.launch(null)
                            }
                        },
                        onEdit = { showingEditor = true },
                        onHexEdit = { showingHexEditor = true },
                        onMove = { showingMove = true },
                        onCopy = { showingCopy = true },
                        onDelete = { showingDelete = true },
                        newMenu = newMenu,
                        onNewMenu = { newMenu = it },
                        uploadMenu = uploadMenu,
                        onUploadMenu = { uploadMenu = it },
                        sortMenu = sortMenu,
                        onSortMenu = { sortMenu = it },
                    )
                }
            } else {
                Column(Modifier.fillMaxSize()) {
                    HomeContent(
                        modifier = Modifier.weight(1f),
                        model = model,
                        state = state,
                        onCreateFile = { showingCreateFile = true },
                        onCreateDirectory = { showingCreateDirectory = true },
                        onUpload = {
                            pendingUploadUnzip = false
                            uploadLauncher.launch(arrayOf("*/*"))
                        },
                        onUploadZip = {
                            pendingUploadUnzip = true
                            zipLauncher.launch(arrayOf("application/zip", "application/octet-stream"))
                        },
                        onDownload = {
                            val entry = state.selectedEntry
                            if (entry != null) {
                                downloadLauncher.launch(
                                    if (entry.isDirectory) "${entry.name}.zip" else entry.name,
                                )
                            } else if (state.selectedPaths.isNotEmpty()) {
                                downloadDirectoryLauncher.launch(null)
                            }
                        },
                        onEdit = { showingEditor = true },
                        onHexEdit = { showingHexEditor = true },
                        onMove = { showingMove = true },
                        onCopy = { showingCopy = true },
                        onDelete = { showingDelete = true },
                        newMenu = newMenu,
                        onNewMenu = { newMenu = it },
                        uploadMenu = uploadMenu,
                        onUploadMenu = { uploadMenu = it },
                        sortMenu = sortMenu,
                        onSortMenu = { sortMenu = it },
                    )
                    MainNavigationBar(state, model)
                }
            }
        }
    }

    if (showingSettings) {
        ServerSettingsDialog(
            currentAddress = state.serverAddress,
            busy = state.busy,
            onDismiss = { showingSettings = false },
            onSave = { value ->
                scope.launch {
                    if (model.applyServerAddress(value)) showingSettings = false
                }
            },
        )
    }
    if (showingEmailChange) {
        ChangeEmailDialog(model, state.busy) { showingEmailChange = false }
    }
    if (showingCreateFile) {
        CreateItemDialog(
            directory = false,
            onDismiss = { showingCreateFile = false },
            onCreate = { model.create(it, directory = false) },
        )
    }
    if (showingCreateDirectory) {
        CreateItemDialog(
            directory = true,
            onDismiss = { showingCreateDirectory = false },
            onCreate = { model.create(it, directory = true) },
        )
    }
    val selectedEntries = state.selectedEntries
    if (selectedEntries.isNotEmpty()) {
        if (showingMove) {
            TransferItemDialog(
                selectedEntries,
                copy = false,
                onDismiss = { showingMove = false },
                onConfirm = { path, overwrite ->
                    model.transferSelected(path, copy = false, overwrite)
                },
            )
        }
        if (showingCopy) {
            TransferItemDialog(
                selectedEntries,
                copy = true,
                onDismiss = { showingCopy = false },
                onConfirm = { path, overwrite ->
                    model.transferSelected(path, copy = true, overwrite)
                },
            )
        }
        if (showingDelete) {
            DeleteConfirmationDialog(
                selectedEntries,
                onDismiss = { showingDelete = false },
                onConfirm = model::deleteSelected,
            )
        }
        if (showingEditor && selectedEntries.size == 1) {
            val entry = selectedEntries.single()
            TextEditorDialog(model, entry) { showingEditor = false }
        }
        if (showingHexEditor && selectedEntries.size == 1 && !selectedEntries.single().isDirectory) {
            HexEditorDialog(model, selectedEntries.single()) { showingHexEditor = false }
        }
    }
    if (showingUploadOptions) {
        UploadOptionsDialog(
            items = pendingUploads,
            unzip = pendingUploadUnzip,
            onDismiss = {
                showingUploadOptions = false
                pendingUploads = emptyList()
            },
            onConfirm = { overwrite ->
                model.upload(pendingUploads, pendingUploadUnzip, overwrite)
            },
        )
    }
    state.preparedPreview?.let { preview ->
        MediaPreviewDialog(
            preview = preview,
            mediaDataSourceFactory = model.mediaDataSourceFactory(preview.entry.path),
            onDismiss = model::closePreview,
        )
    }
    if (showingLogoutAll) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { showingLogoutAll = false },
            title = { Text("退出所有设备") },
            text = { Text("该账户的所有 Access Token 和 Refresh Token 都会失效。") },
            confirmButton = {
                Button(
                    onClick = {
                        showingLogoutAll = false
                        model.logoutAll()
                    },
                ) { Text("确认退出") }
            },
            dismissButton = {
                androidx.compose.material3.TextButton(
                    onClick = { showingLogoutAll = false },
                ) { Text("取消") }
            },
        )
    }
    if (showingDeleteAccount) {
        DeleteAccountDialog(
            model = model,
            email = state.session?.email.orEmpty(),
            onDismiss = { showingDeleteAccount = false },
        )
    }
}

@Composable
private fun MainNavigationRail(state: AppUiState, model: AppViewModel) {
    NavigationRail(
        containerColor = MaterialTheme.colorScheme.surface.copy(alpha = 0.58f),
    ) {
        Spacer(Modifier.height(12.dp))
        MainSection.entries.forEach { section ->
            NavigationRailItem(
                selected = state.section == section,
                onClick = { model.setSection(section) },
                icon = {
                    Icon(
                        if (section == MainSection.Files) Icons.Outlined.Folder
                        else Icons.Outlined.SyncAlt,
                        null,
                    )
                },
                label = { Text(if (section == MainSection.Files) "文件" else "传输") },
            )
        }
    }
}

@Composable
private fun MainNavigationBar(state: AppUiState, model: AppViewModel) {
    NavigationBar(containerColor = MaterialTheme.colorScheme.surface.copy(alpha = 0.78f)) {
        MainSection.entries.forEach { section ->
            NavigationBarItem(
                selected = state.section == section,
                onClick = { model.setSection(section) },
                icon = {
                    Icon(
                        if (section == MainSection.Files) Icons.Outlined.Folder
                        else Icons.Outlined.SyncAlt,
                        null,
                    )
                },
                label = { Text(if (section == MainSection.Files) "所有文件" else "传输记录") },
            )
        }
    }
}

@Composable
private fun HomeContent(
    modifier: Modifier,
    model: AppViewModel,
    state: AppUiState,
    onCreateFile: () -> Unit,
    onCreateDirectory: () -> Unit,
    onUpload: () -> Unit,
    onUploadZip: () -> Unit,
    onDownload: () -> Unit,
    onEdit: () -> Unit,
    onHexEdit: () -> Unit,
    onMove: () -> Unit,
    onCopy: () -> Unit,
    onDelete: () -> Unit,
    newMenu: Boolean,
    onNewMenu: (Boolean) -> Unit,
    uploadMenu: Boolean,
    onUploadMenu: (Boolean) -> Unit,
    sortMenu: Boolean,
    onSortMenu: (Boolean) -> Unit,
) {
    Box(modifier.fillMaxSize()) {
        if (state.section == MainSection.Transfers) {
            TransferHistoryScreen(
                records = state.transfers,
                activeTransfers = state.activeTransfers.values.toList(),
                onClear = model::clearTransfers,
            )
        } else {
            Column(Modifier.fillMaxSize()) {
                FileToolbar(
                    state,
                    model,
                    onCreateFile,
                    onCreateDirectory,
                    onUpload,
                    onUploadZip,
                    newMenu,
                    onNewMenu,
                    uploadMenu,
                    onUploadMenu,
                    sortMenu,
                    onSortMenu,
                )
                HorizontalDivider()
                when {
                    state.loadingFiles && state.entries.isEmpty() ->
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                    state.visibleEntries.isEmpty() ->
                        EmptyFiles(searching = state.searchText.isNotBlank())
                    else -> FileList(state, model)
                }
            }
            if (state.selectedPaths.isNotEmpty()) {
                SelectionActions(
                    entry = state.selectedEntry,
                    selectedCount = state.selectedPaths.size,
                    onDownload = onDownload,
                    onEdit = onEdit,
                    onHexEdit = onHexEdit,
                    onMove = onMove,
                    onCopy = onCopy,
                    onDelete = onDelete,
                    onPreview = { state.selectedEntry?.let(model::preparePreview) },
                    onClear = model::clearSelection,
                    modifier = Modifier.align(Alignment.BottomCenter),
                )
            }
        }
        if (state.activeTransfers.isNotEmpty()) {
            TransferStatusSurface(
                transfers = state.activeTransfers.values.toList(),
                modifier = Modifier.align(Alignment.TopCenter).padding(top = 8.dp),
            )
        } else if (state.busy) {
            Surface(
                modifier = Modifier.align(Alignment.TopCenter).padding(top = 8.dp),
                shape = MaterialTheme.shapes.large,
                color = MaterialTheme.colorScheme.surface.copy(alpha = 0.9f),
                tonalElevation = 6.dp,
            ) {
                Row(
                    Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(8.dp))
                    Text("正在处理…", style = MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}

@Composable
private fun TransferStatusSurface(transfers: List<ActiveTransfer>, modifier: Modifier = Modifier) {
    val totalRate = transfers.sumOf(ActiveTransfer::currentBytesPerSecond)
    val progress = if (transfers.size == 1) transfers.single().fraction else null
    Surface(
        modifier = modifier,
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surface.copy(alpha = 0.94f),
        tonalElevation = 6.dp,
    ) {
        Column(Modifier.width(280.dp).padding(horizontal = 14.dp, vertical = 10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(8.dp))
                Text(
                    if (transfers.size == 1) {
                        val transfer = transfers.single()
                        "正在${if (transfer.direction == TransferDirection.Upload) "上传" else "下载"} " +
                            transfer.fileName
                    } else {
                        "${transfers.size} 个传输正在进行"
                    },
                    modifier = Modifier.weight(1f),
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "${formatBytes(totalRate)}/s",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.secondary,
                )
            }
            if (progress != null) {
                Spacer(Modifier.height(7.dp))
                LinearProgressIndicator(
                    progress = { progress },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    "${(progress * 100).toInt()}% · 已传输 " +
                        "${formatBytes(transfers.single().bytesTransferred)} · 平均 " +
                        "${formatBytes(transfers.single().averageBytesPerSecond)}/s",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else if (transfers.size == 1) {
                Spacer(Modifier.height(5.dp))
                Text(
                    "已传输 ${formatBytes(transfers.single().bytesTransferred)} · 平均 " +
                        "${formatBytes(transfers.single().averageBytesPerSecond)}/s",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                transfers.take(3).forEach { transfer ->
                    Spacer(Modifier.height(5.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            transfer.fileName,
                            modifier = Modifier.weight(1f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.labelSmall,
                        )
                        Text(
                            "${formatBytes(transfer.currentBytesPerSecond)}/s",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.secondary,
                        )
                    }
                    transfer.fraction?.let { fraction ->
                        LinearProgressIndicator(
                            progress = { fraction },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun FileToolbar(
    state: AppUiState,
    model: AppViewModel,
    onCreateFile: () -> Unit,
    onCreateDirectory: () -> Unit,
    onUpload: () -> Unit,
    onUploadZip: () -> Unit,
    newMenu: Boolean,
    onNewMenu: (Boolean) -> Unit,
    uploadMenu: Boolean,
    onUploadMenu: (Boolean) -> Unit,
    sortMenu: Boolean,
    onSortMenu: (Boolean) -> Unit,
) {
    Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            OutlinedTextField(
                value = state.searchText,
                onValueChange = model::setSearchText,
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                placeholder = { Text("搜索") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            Box {
                IconButton(onClick = { onSortMenu(true) }) {
                    Icon(Icons.AutoMirrored.Outlined.Sort, contentDescription = "排序")
                }
                DropdownMenu(expanded = sortMenu, onDismissRequest = { onSortMenu(false) }) {
                    BrowserSort.entries.forEach { sort ->
                        DropdownMenuItem(
                            text = {
                                Text(
                                    when (sort) {
                                        BrowserSort.Name -> "名称"
                                        BrowserSort.Modified -> "修改时间"
                                        BrowserSort.Size -> "大小"
                                    },
                                )
                            },
                            onClick = {
                                model.setSort(sort)
                                onSortMenu(false)
                            },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text(if (state.ascending) "切换为降序" else "切换为升序") },
                        leadingIcon = { Icon(Icons.Outlined.SwapVert, null) },
                        onClick = {
                            model.toggleSortDirection()
                            onSortMenu(false)
                        },
                    )
                }
            }
            Box {
                IconButton(onClick = { onUploadMenu(true) }) {
                    Icon(Icons.Outlined.Upload, contentDescription = "上传")
                }
                DropdownMenu(expanded = uploadMenu, onDismissRequest = { onUploadMenu(false) }) {
                    DropdownMenuItem(
                        text = { Text("上传文件") },
                        leadingIcon = { Icon(Icons.Outlined.Upload, null) },
                        onClick = {
                            onUploadMenu(false)
                            onUpload()
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("上传并解压 ZIP") },
                        leadingIcon = { Icon(Icons.Outlined.Archive, null) },
                        onClick = {
                            onUploadMenu(false)
                            onUploadZip()
                        },
                    )
                }
            }
            Box {
                IconButton(onClick = { onNewMenu(true) }) {
                    Icon(Icons.Outlined.Add, contentDescription = "新建")
                }
                DropdownMenu(expanded = newMenu, onDismissRequest = { onNewMenu(false) }) {
                    DropdownMenuItem(
                        text = { Text("新建文件夹") },
                        leadingIcon = { Icon(Icons.Outlined.CreateNewFolder, null) },
                        onClick = {
                            onNewMenu(false)
                            onCreateDirectory()
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("新建文件") },
                        leadingIcon = { Icon(Icons.Outlined.Description, null) },
                        onClick = {
                            onNewMenu(false)
                            onCreateFile()
                        },
                    )
                }
            }
        }
        if (state.usesUnencryptedHttp) {
            Text(
                "本地 HTTP · 未加密",
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier.padding(start = 4.dp, top = 3.dp),
            )
        }
        if (state.selectedPaths.isNotEmpty()) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "已选择 ${state.selectedPaths.size} 项",
                    style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = model::selectAllVisible) { Text("全选") }
                TextButton(onClick = model::clearSelection) { Text("取消") }
            }
        }
    }
}

@Composable
private fun EmptyFiles(searching: Boolean) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(
                if (searching) Icons.Outlined.Search else Icons.Outlined.FolderOpen,
                null,
                Modifier.size(52.dp),
                tint = MaterialTheme.colorScheme.primary,
            )
            Spacer(Modifier.height(10.dp))
            Text(if (searching) "没有匹配的文件" else "此文件夹为空")
            Text(
                if (searching) "请尝试其他关键词。" else "上传文件或创建新项目。",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FileList(state: AppUiState, model: AppViewModel) {
    LazyColumn(
        contentPadding = PaddingValues(bottom = if (state.selectedPaths.isNotEmpty()) 92.dp else 12.dp),
    ) {
        items(state.visibleEntries, key = RemoteFileEntry::path) { entry ->
            val selected = entry.path in state.selectedPaths
            ListItem(
                headlineContent = {
                    Text(entry.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
                supportingContent = {
                    Text(
                        if (entry.isDirectory) {
                            formatModified(entry)
                        } else {
                            "${formatBytes(entry.size)} · ${formatModified(entry)}"
                        },
                        maxLines = 1,
                    )
                },
                leadingContent = {
                    Icon(
                        if (selected) Icons.Outlined.CheckCircle else fileIcon(entry),
                        contentDescription = null,
                        tint = if (entry.isDirectory) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.secondary
                        },
                    )
                },
                trailingContent = {
                    if (entry.isDirectory) {
                        IconButton(onClick = { model.open(entry) }) {
                            Icon(Icons.Outlined.FolderOpen, contentDescription = "打开文件夹")
                        }
                    }
                },
                colors = ListItemDefaults.colors(
                    containerColor = if (selected) {
                        MaterialTheme.colorScheme.primaryContainer
                    } else {
                        Color.Transparent
                    },
                ),
                modifier = Modifier.combinedClickable(
                    onClick = { model.select(entry) },
                    onDoubleClick = { model.open(entry) },
                    onLongClick = { model.select(entry) },
                ),
            )
            HorizontalDivider()
        }
    }
}

@Composable
private fun SelectionActions(
    entry: RemoteFileEntry?,
    selectedCount: Int,
    onDownload: () -> Unit,
    onEdit: () -> Unit,
    onHexEdit: () -> Unit,
    onMove: () -> Unit,
    onCopy: () -> Unit,
    onDelete: () -> Unit,
    onPreview: () -> Unit,
    onClear: () -> Unit,
    modifier: Modifier,
) {
    Surface(
        // 约束浮层宽度后在内部滚动；否则长操作行会按固有宽度越过窄屏右边界。
        modifier = modifier.fillMaxWidth().padding(12.dp),
        color = MaterialTheme.colorScheme.surface.copy(alpha = 0.92f),
        shape = MaterialTheme.shapes.extraLarge,
        tonalElevation = 10.dp,
    ) {
        Row(
            Modifier
                .horizontalScroll(rememberScrollState())
                .padding(start = 10.dp, top = 8.dp, end = 16.dp, bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(0.dp),
        ) {
            Text(
                "$selectedCount 项",
                modifier = Modifier.padding(horizontal = 8.dp).align(Alignment.CenterVertically),
                style = MaterialTheme.typography.labelMedium,
            )
            if (entry?.isLikelyEditableText == true) {
                ActionButton("编辑", Icons.Outlined.Edit, onEdit)
            }
            if (entry != null && !entry.isDirectory) {
                ActionButton("十六进制", Icons.Outlined.Description, onHexEdit)
            }
            if (entry?.canPreviewMedia == true) {
                ActionButton("预览", Icons.Outlined.PlayCircle, onPreview)
            }
            ActionButton("下载", Icons.Outlined.Download, onDownload)
            ActionButton("移动", Icons.Outlined.MoveToInbox, onMove)
            ActionButton("复制", Icons.Outlined.ContentCopy, onCopy)
            ActionButton("删除", Icons.Outlined.Delete, onDelete)
            ActionButton("取消", Icons.Outlined.Close, onClear)
        }
    }
}

@Composable
private fun ActionButton(label: String, icon: ImageVector, action: () -> Unit) {
    FilledTonalButton(onClick = action, contentPadding = PaddingValues(horizontal = 10.dp)) {
        Icon(icon, null, Modifier.size(18.dp))
        Spacer(Modifier.width(4.dp))
        Text(label)
    }
}

private fun fileIcon(entry: RemoteFileEntry): ImageVector = when {
    entry.isDirectory -> Icons.Outlined.Folder
    entry.extension in setOf("jpg", "jpeg", "png", "gif", "webp", "heic", "svg") ->
        Icons.Outlined.Image
    entry.extension in setOf("zip", "7z", "rar", "tar", "gz") -> Icons.Outlined.Archive
    entry.isLikelyEditableText -> Icons.Outlined.Description
    else -> Icons.Outlined.FilePresent
}

private fun formatBytes(value: Long): String {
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

private fun formatModified(entry: RemoteFileEntry): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT)
        .withLocale(Locale.getDefault())
        .withZone(ZoneId.systemDefault())
        .format(entry.modifiedAt)
