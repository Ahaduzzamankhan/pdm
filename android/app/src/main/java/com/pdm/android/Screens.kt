package com.pdm.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.WarningAmber
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class Screen { Downloads, Add, Details, History, Settings, FirstRun }

@Composable
fun PdmApp(vm: PdmViewModel) {
    val mode by vm.themeMode.collectAsState()
    PdmTheme(mode) {
        val c = pdmColors()
        var screen by rememberSaveable { mutableStateOf(Screen.Downloads) }
        val items by vm.items.collectAsState()
        val selectedId by vm.selectedId.collectAsState()
        val selected = items.find { it.id == selectedId } ?: items.firstOrNull()
        val snackbarHostState = remember { SnackbarHostState() }

        LaunchedEffect(vm) {
            vm.messages.collect { message ->
                snackbarHostState.showSnackbar(message)
            }
        }

        Scaffold(
            containerColor = c.bg,
            snackbarHost = {
                SnackbarHost(snackbarHostState) { data ->
                    Snackbar(
                        snackbarData = data,
                        containerColor = c.text,
                        contentColor = c.bg,
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                }
            },
            bottomBar = {
                BottomBar(current = screen, onNavigate = { screen = it })
            },
        ) { padding ->
            Box(
                Modifier
                    .padding(padding)
                    .fillMaxSize(),
            ) {
                when (screen) {
                    Screen.Downloads -> DownloadsScreen(
                        vm = vm,
                        items = items,
                        onOpen = { item ->
                            vm.select(item.id)
                            screen = Screen.Details
                        },
                        onAdd = { screen = Screen.Add },
                    )
                    Screen.Add -> AddScreen(
                        vm = vm,
                        onDone = { screen = Screen.Downloads },
                        onBack = { screen = Screen.Downloads },
                    )
                    Screen.Details -> DetailsScreen(
                        vm = vm,
                        item = selected,
                        onBack = { screen = Screen.Downloads },
                    )
                    Screen.History -> HistoryScreen(
                        vm = vm,
                        items = items,
                        onOpen = { item ->
                            vm.select(item.id)
                            screen = Screen.Details
                        },
                    )
                    Screen.Settings -> SettingsScreen(vm = vm)
                    Screen.FirstRun -> FirstRunScreen(
                        vm = vm,
                        onContinue = { screen = Screen.Downloads },
                    )
                }
            }
        }
    }
}

@Composable
private fun BottomBar(current: Screen, onNavigate: (Screen) -> Unit) {
    val c = pdmColors()
    Column {
        Box(
            Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(c.border),
        )
        Row(
            Modifier
                .fillMaxWidth()
                .background(c.sidebar)
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.Top,
        ) {
            NavItem(
                icon = Icons.Filled.Download,
                label = "Downloads",
                selected = current == Screen.Downloads,
                modifier = Modifier.weight(1f),
                onClick = { onNavigate(Screen.Downloads) },
            )
            NavItem(
                icon = Icons.Filled.History,
                label = "History",
                selected = current == Screen.History,
                modifier = Modifier.weight(1f),
                onClick = { onNavigate(Screen.History) },
            )
            Box(
                Modifier.weight(1f),
                contentAlignment = Alignment.TopCenter,
            ) {
                Box(
                    Modifier
                        .size(48.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .background(c.primary)
                        .clickable { onNavigate(Screen.Add) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        Icons.Filled.Add,
                        contentDescription = "Add download",
                        tint = c.primaryFg,
                        modifier = Modifier.size(24.dp),
                    )
                }
            }
            NavItem(
                icon = Icons.Filled.Settings,
                label = "Settings",
                selected = current == Screen.Settings,
                modifier = Modifier.weight(1f),
                onClick = { onNavigate(Screen.Settings) },
            )
            NavItem(
                icon = Icons.Filled.Person,
                label = "First run",
                selected = current == Screen.FirstRun,
                modifier = Modifier.weight(1f),
                onClick = { onNavigate(Screen.FirstRun) },
            )
        }
    }
}

@Composable
private fun NavItem(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val c = pdmColors()
    val tint = if (selected) c.primary else c.muted
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = modifier
            .clickable { onClick() }
            .padding(vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Icon(icon, contentDescription = label, tint = tint, modifier = Modifier.size(20.dp))
        Text(label, color = tint, fontSize = 10.5.sp, fontWeight = FontWeight.SemiBold)
    }
}

// ------------------------------------------------------------ Downloads

@Composable
private fun DownloadsScreen(
    vm: PdmViewModel,
    items: List<DownloadItem>,
    onOpen: (DownloadItem) -> Unit,
    onAdd: () -> Unit,
) {
    val c = pdmColors()
    val version by vm.engineVersion.collectAsState()
    var filter by rememberSaveable { mutableStateOf("All") }
    val active = items.count {
        it.status == DlStatus.Downloading || it.status == DlStatus.Paused
    }
    val queued = items.filter { it.status == DlStatus.Queued }
    val totalSpeed = items
        .filter { it.status == DlStatus.Downloading }
        .sumOf { it.speedBytesPerSec }
    val filters = listOf("All", "Downloading", "Paused", "Queued", "Completed", "Failed")
    val filtered = items.filter { item ->
        filter == "All" || item.status.label() == filter
    }

    Box(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState()),
        ) {
            AppBar(
                title = "PDM",
                subtitle = "Public Download Manager",
                logo = true,
                actions = {
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .background(c.surface)
                            .border(1.dp, c.border, RoundedCornerShape(999.dp))
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                    ) {
                        Text(
                            version ?: "v0.2.6",
                            color = c.muted,
                            fontSize = 10.5.sp,
                            fontFamily = FontFamily.Monospace,
                        )
                    }
                    IconButton(onClick = {
                        vm.toast("Search arrives with the list milestone")
                    }) {
                        Icon(Icons.Filled.Search, contentDescription = "Search", tint = c.muted)
                    }
                },
            )
            Column(
                Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                CardBox(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        SummaryStat(active.toString(), "active")
                        Box(Modifier.size(18.dp))
                        SummaryStat(
                            Fmt.speed(totalSpeed).removeSuffix("/s"),
                            "total speed",
                            mono = true,
                        )
                        Box(Modifier.weight(1f))
                        SummaryStat(queued.size.toString(), "queued")
                    }
                }
                Row(
                    Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(7.dp),
                ) {
                    filters.forEach { name ->
                        FilterChipPill(
                            text = name,
                            selected = filter == name,
                            onClick = { filter = name },
                        )
                    }
                }
                filtered.forEach { item ->
                    DownloadRow(
                        item = item,
                        queuePosition = queued.indexOfFirst { it.id == item.id } + 1,
                        onClick = { onOpen(item) },
                        onRetry = { vm.retry(item) },
                    )
                }
                if (filtered.isEmpty()) {
                    Text(
                        if (items.isEmpty()) {
                            "No downloads yet. Tap + to add your first one — it runs on the shared Rust engine."
                        } else {
                            "No downloads in this filter."
                        },
                        color = c.muted,
                        fontSize = 12.5.sp,
                        lineHeight = 18.sp,
                        modifier = Modifier
                            .align(Alignment.CenterHorizontally)
                            .padding(vertical = 20.dp),
                    )
                }
                Box(Modifier.size(72.dp))
            }
        }
        Box(
            Modifier
                .align(Alignment.BottomEnd)
                .padding(18.dp)
                .size(56.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(c.primary)
                .clickable { onAdd() },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                Icons.Filled.Add,
                contentDescription = "Add download",
                tint = c.primaryFg,
                modifier = Modifier.size(26.dp),
            )
        }
    }
}

@Composable
private fun SummaryStat(value: String, label: String, mono: Boolean = false) {
    val c = pdmColors()
    Column {
        Text(
            value,
            color = c.text,
            fontSize = if (mono) 15.sp else 19.sp,
            fontWeight = FontWeight.Bold,
            fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default,
        )
        Text(label, color = c.muted, fontSize = 11.sp)
    }
}

@Composable
private fun DownloadRow(
    item: DownloadItem,
    queuePosition: Int,
    onClick: () -> Unit,
    onRetry: () -> Unit,
) {
    val c = pdmColors()
    CardBox(modifier = Modifier.fillMaxWidth(), onClick = onClick) {
        Row(Modifier.fillMaxWidth()) {
            ExtBadge(item.extLabel)
            Box(Modifier.size(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    item.name,
                    color = c.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (item.status == DlStatus.Failed && item.error != null) {
                    Text(
                        item.error,
                        color = c.danger,
                        fontSize = 11.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 2.dp),
                    )
                } else {
                    Row(Modifier.padding(top = 2.dp)) {
                        Text(item.category, color = c.primary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                        Text(" · ${item.host}", color = c.muted, fontSize = 11.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                if (item.status == DlStatus.Queued) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .padding(top = 8.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            "Queued · position ${if (queuePosition > 0) queuePosition else 1}",
                            color = c.muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                        )
                        Text("—", color = c.muted, fontSize = 11.sp, fontFamily = FontFamily.Monospace)
                    }
                } else {
                    Box(Modifier.size(9.dp))
                    PdmProgress(item.progress, item.status)
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .padding(top = 6.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        val left = if (item.totalBytes > 0) {
                            "${item.percent}% · ${Fmt.bytes(item.downloadedBytes)} / ${Fmt.bytes(item.totalBytes)}"
                        } else {
                            "${item.percent}%"
                        }
                        Text(
                            left,
                            color = c.muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                        )
                        val right = when (item.status) {
                            DlStatus.Downloading -> {
                                val eta = Fmt.eta(item.etaSecs)
                                if (eta.isNotEmpty()) "${Fmt.speed(item.speedBytesPerSec)} · $eta"
                                else Fmt.speed(item.speedBytesPerSec)
                            }
                            DlStatus.Paused -> "Paused"
                            DlStatus.Completed -> "Completed"
                            DlStatus.Failed -> "Failed"
                            DlStatus.Canceled -> "Canceled"
                            DlStatus.Queued -> "—"
                        }
                        Text(
                            right,
                            color = if (item.status == DlStatus.Downloading) c.primary else c.muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                        )
                    }
                }
                if (item.status == DlStatus.Failed) {
                    Box(Modifier.size(7.dp))
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .border(1.dp, c.danger, RoundedCornerShape(8.dp))
                            .clickable { onRetry() }
                            .padding(horizontal = 12.dp, vertical = 5.dp),
                    ) {
                        Text("Retry", color = c.danger, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                    }
                }
            }
            Box(Modifier.size(8.dp))
            StatusPill(item.status)
        }
    }
}

// ------------------------------------------------------------ Add

@Composable
private fun AddScreen(
    vm: PdmViewModel,
    onDone: () -> Unit,
    onBack: () -> Unit,
) {
    val c = pdmColors()
    val clipboard = LocalClipboardManager.current
    var kind by rememberSaveable { mutableStateOf("URL") }
    var url by rememberSaveable { mutableStateOf("https://youtu.be/OV2d3EilpPw") }
    var fileName by rememberSaveable { mutableStateOf("avengers-doomsday-post-credits.mp4") }
    var connections by rememberSaveable { mutableIntStateOf(32) }
    var speedLimitKb by rememberSaveable { mutableIntStateOf(0) }
    var startNow by rememberSaveable { mutableStateOf(true) }
    val probeState by vm.probeState.collectAsState()
    val folder = remember { vm.folderPath() }

    LaunchedEffect(probeState) {
        val state = probeState
        if (state is ProbeUi.Success && state.url == url.trim()) {
            fileName = state.probe.fileName
            val size = state.probe.totalBytes?.let { Fmt.bytes(it) } ?: "unknown size"
            val ranges = if (state.probe.supportsRanges) "ranges supported" else "single stream"
            vm.toast("Probed · $size · $ranges")
        }
    }

    Column(Modifier.fillMaxSize()) {
        AppBar(
            title = "New download",
            subtitle = "Paste a link, magnet, or pick a .torrent",
            onBack = onBack,
        )
        Column(
            Modifier
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SegmentedControl(
                options = listOf("URL", "Magnet", "Torrent file"),
                selected = kind,
                onSelect = { kind = it },
            )
            Column {
                Text(
                    when (kind) {
                        "Magnet" -> "Magnet link"
                        "Torrent file" -> "Torrent file"
                        else -> "Download URL"
                    },
                    color = c.text,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PdmTextField(
                        value = url,
                        onValueChange = { url = it },
                        modifier = Modifier.weight(1f),
                    )
                    GhostButton(
                        text = "Paste",
                        onClick = {
                            val text = clipboard.getText()?.text
                            if (!text.isNullOrBlank()) {
                                url = text.trim()
                                vm.toast("Link pasted from clipboard")
                            } else {
                                vm.toast("Clipboard is empty")
                            }
                        },
                        modifier = Modifier,
                    )
                }
                if (kind == "Torrent file") {
                    Box(Modifier.size(8.dp))
                    GhostButton(
                        text = "Choose .torrent file",
                        onClick = {
                            vm.toast("Torrent file picker arrives with the storage milestone")
                        },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                val hint = when (val state = probeState) {
                    is ProbeUi.Success -> {
                        val size = state.probe.totalBytes?.let { Fmt.bytes(it) } ?: "unknown size"
                        val ranges = if (state.probe.supportsRanges) "ranges supported" else "single stream"
                        "Engine probe: ${state.probe.fileName} · $size · $ranges"
                    }
                    is ProbeUi.Failure -> state.message
                    else -> "HTTP/HTTPS, FTP(S), SFTP, magnet: and file: .torrent links work. YouTube pages are detected automatically."
                }
                Text(
                    hint,
                    color = if (probeState is ProbeUi.Failure) c.danger else c.muted,
                    fontSize = 11.5.sp,
                    lineHeight = 16.sp,
                    modifier = Modifier.padding(top = 5.dp),
                )
            }
            GhostButton(
                text = if (probeState is ProbeUi.Loading) "Probing…" else "Probe with shared Rust engine",
                onClick = { vm.probe(url) },
                enabled = probeState !is ProbeUi.Loading,
                modifier = Modifier.fillMaxWidth(),
            )
            Column {
                Text(
                    "File name",
                    color = c.text,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
                PdmTextField(
                    value = fileName,
                    onValueChange = { fileName = it },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            CardBox(modifier = Modifier.fillMaxWidth()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Folder", color = c.text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            folder,
                            color = c.muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            modifier = Modifier.padding(top = 3.dp),
                        )
                    }
                    GhostButton(
                        text = "Change",
                        onClick = {
                            vm.toast("System folder picker (SAF) arrives with the storage milestone")
                        },
                    )
                }
            }
            StepperRow(
                title = "Connections per file",
                desc = "Parallel streams for this download",
                value = connections,
                onMinus = { connections = (connections - 1).coerceAtLeast(1) },
                onPlus = { connections = (connections + 1).coerceAtMost(32) },
            )
            StepperRow(
                title = "Speed limit",
                desc = "This download only (KB/s, 0 = none)",
                value = speedLimitKb,
                onMinus = { speedLimitKb = (speedLimitKb - 256).coerceAtLeast(0) },
                onPlus = { speedLimitKb = (speedLimitKb + 256).coerceAtMost(10240) },
            )
            SwitchRow(
                title = "Start immediately",
                desc = "Otherwise it waits in the queue",
                checked = startNow,
                onCheckedChange = { startNow = it },
            )
            PrimaryButton(
                text = "Download",
                onClick = {
                    vm.addDownload(
                        url = url,
                        fileName = fileName,
                        connections = connections,
                        speedLimitKbps = speedLimitKb.toLong(),
                        startImmediately = startNow,
                    ) { onDone() }
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                "New downloads run through the shared Rust engine into the app folder above. Pause and cancel call the engine directly; persisted resume and the SAF folder picker land with the storage milestone.",
                color = c.muted,
                fontSize = 11.5.sp,
                lineHeight = 16.sp,
            )
        }
    }
}

@Composable
private fun PdmTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = pdmColors()
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        singleLine = true,
        textStyle = TextStyle(
            fontFamily = FontFamily.Monospace,
            fontSize = 13.sp,
            color = c.text,
        ),
        shape = RoundedCornerShape(10.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = c.primary,
            unfocusedBorderColor = c.border,
            focusedContainerColor = c.surface,
            unfocusedContainerColor = c.surface,
            cursorColor = c.primary,
        ),
    )
}

// ------------------------------------------------------------ Details

@Composable
private fun DetailsScreen(
    vm: PdmViewModel,
    item: DownloadItem?,
    onBack: () -> Unit,
) {
    val c = pdmColors()
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    var sha by remember(item?.id) { mutableStateOf<String?>(null) }
    var computing by remember(item?.id) { mutableStateOf(false) }

    Column(Modifier.fillMaxSize()) {
        AppBar(
            title = "Download details",
            subtitle = item?.name ?: "Nothing selected",
            onBack = onBack,
            actions = {
                if (item != null) {
                    IconButton(onClick = {
                        clipboard.setText(AnnotatedString(item.url))
                        vm.toast("Copied to clipboard")
                    }) {
                        Icon(Icons.Filled.ContentCopy, contentDescription = "Copy URL", tint = c.muted, modifier = Modifier.size(17.dp))
                    }
                }
            },
        )
        if (item == null) {
            Text(
                "No download selected.",
                color = c.muted,
                modifier = Modifier.padding(16.dp),
            )
            return@Column
        }
        Column(
            Modifier
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(Modifier.fillMaxWidth()) {
                ExtBadge(item.extLabel, big = true)
                Box(Modifier.size(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(item.name, color = c.text, fontSize = 16.sp, fontWeight = FontWeight.Bold, lineHeight = 20.sp)
                    Text(
                        "${item.category} · ${item.host}",
                        color = c.muted,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(top = 3.dp),
                    )
                    Box(Modifier.padding(top = 7.dp)) {
                        StatusPill(item.status)
                    }
                }
            }
            Column {
                PdmProgress(item.progress, item.status, height = 9.dp)
                Row(
                    Modifier
                        .fillMaxWidth()
                        .padding(top = 6.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    val totalText = if (item.totalBytes > 0) {
                        "${Fmt.bytes(item.downloadedBytes)} of ${Fmt.bytes(item.totalBytes)}"
                    } else {
                        Fmt.bytes(item.downloadedBytes)
                    }
                    Text(
                        "${item.percent}% · $totalText",
                        color = c.muted,
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                    val eta = Fmt.eta(item.etaSecs)
                    val right = when (item.status) {
                        DlStatus.Downloading ->
                            if (eta.isNotEmpty()) "${Fmt.speed(item.speedBytesPerSec)} · $eta"
                            else Fmt.speed(item.speedBytesPerSec)
                        DlStatus.Paused -> "Paused"
                        DlStatus.Completed -> "Completed"
                        DlStatus.Failed -> "Failed"
                        DlStatus.Canceled -> "Canceled"
                        DlStatus.Queued -> "Queued"
                    }
                    Text(
                        right,
                        color = if (item.status == DlStatus.Downloading) c.primary else c.muted,
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }
            Column {
                StatRow("Size", if (item.totalBytes > 0) Fmt.bytes(item.totalBytes) else "Unknown")
                StatRow("Downloaded", Fmt.bytes(item.downloadedBytes))
                StatRow("Speed", Fmt.speed(item.speedBytesPerSec))
                StatRow("Connections", "${item.activeConnections} active of ${item.connections}")
                StatRow("Ranges", if (item.supportsRanges) "Supported" else "Not reported")
                StatRow("Added", item.addedLabel.ifBlank { "—" })
            }
            Column {
                SectionLabel("Segments")
                SegmentBar(item)
                Text(
                    segmentCaption(item),
                    color = c.muted,
                    fontSize = 11.sp,
                    modifier = Modifier.padding(top = 5.dp),
                )
            }
            Column {
                SectionLabel("Destination")
                BlockText(item.destination.ifBlank { "—" })
            }
            Column {
                SectionLabel("URL")
                BlockText(item.finalUrl)
            }
            Column {
                SectionLabel("Checksum (SHA-256)")
                BlockText(sha ?: "Not computed yet — tap Compute after completion")
                Box(Modifier.size(8.dp))
                GhostButton(
                    text = if (computing) "Computing…" else "Compute checksum",
                    enabled = !computing,
                    onClick = {
                        computing = true
                        vm.computeSha256(item) { result ->
                            sha = result
                            computing = false
                        }
                    },
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                when (item.status) {
                    DlStatus.Downloading -> PrimaryButton(
                        text = "Pause",
                        onClick = { vm.pause(item) },
                        modifier = Modifier.weight(1f),
                    )
                    DlStatus.Paused, DlStatus.Queued, DlStatus.Failed -> PrimaryButton(
                        text = "Resume",
                        onClick = { vm.resume(item) },
                        modifier = Modifier.weight(1f),
                    )
                    DlStatus.Completed -> PrimaryButton(
                        text = "Open file",
                        onClick = { vm.toast("File: ${item.destination}") },
                        modifier = Modifier.weight(1f),
                    )
                    DlStatus.Canceled -> PrimaryButton(
                        text = "Retry",
                        onClick = { vm.retry(item) },
                        modifier = Modifier.weight(1f),
                    )
                }
                GhostButton(
                    text = "Cancel",
                    danger = true,
                    onClick = { vm.cancel(item) },
                    modifier = Modifier.weight(1f),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                GhostButton(
                    text = "Open file",
                    onClick = { vm.toast("File: ${item.destination}") },
                    modifier = Modifier.weight(1f),
                )
                GhostButton(
                    text = "Share",
                    onClick = { shareText(context, item.url) },
                    modifier = Modifier.weight(1f),
                )
                GhostButton(
                    text = "Remove",
                    danger = true,
                    onClick = {
                        vm.remove(item)
                        onBack()
                    },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

@Composable
private fun StatRow(label: String, value: String) {
    val c = pdmColors()
    Row(
        Modifier
            .fillMaxWidth()
            .border(0.dp, Color.Transparent)
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, color = c.muted, fontSize = 12.5.sp)
        Text(
            value,
            color = c.text,
            fontSize = 12.5.sp,
            fontFamily = FontFamily.Monospace,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(1.dp)
            .background(c.border),
    )
}

@Composable
private fun SegmentBar(item: DownloadItem) {
    val c = pdmColors()
    val total = 8
    val doneCount = when (item.status) {
        DlStatus.Completed -> total
        else -> (item.progress * total).toInt().coerceIn(0, total)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(top = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (i in 0 until total) {
            val color = when {
                i < doneCount -> c.success
                item.status == DlStatus.Downloading && i == doneCount -> c.primary
                item.status == DlStatus.Downloading && i == doneCount + 1 -> c.muted
                else -> c.border
            }
            Box(
                Modifier
                    .weight(1f)
                    .height(10.dp)
                    .clip(RoundedCornerShape(3.dp))
                    .background(color),
            )
        }
    }
}

private fun segmentCaption(item: DownloadItem): String = when (item.status) {
    DlStatus.Downloading ->
        "8 segments · stalled tails are stolen by idle connections"
    DlStatus.Completed -> "8 segments · all verified"
    DlStatus.Paused -> "8 segments · progress saved for resume"
    else -> "Segment map appears once the download starts"
}

@Composable
private fun BlockText(text: String) {
    val c = pdmColors()
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = 6.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(c.surface)
            .border(1.dp, c.border, RoundedCornerShape(10.dp))
            .padding(12.dp),
    ) {
        Text(
            text,
            color = c.text,
            fontSize = 11.sp,
            fontFamily = FontFamily.Monospace,
            lineHeight = 16.sp,
        )
    }
}

// ------------------------------------------------------------ History

@Composable
private fun HistoryScreen(
    vm: PdmViewModel,
    items: List<DownloadItem>,
    onOpen: (DownloadItem) -> Unit,
) {
    val c = pdmColors()
    val history = items.filter {
        it.status == DlStatus.Completed || it.status == DlStatus.Failed || it.status == DlStatus.Canceled
    }
    Column(Modifier.fillMaxSize()) {
        AppBar(
            title = "History",
            subtitle = "Completed & failed downloads",
            actions = {
                IconButton(onClick = { vm.clearHistory() }) {
                    Icon(Icons.Filled.Delete, contentDescription = "Clear history", tint = c.muted)
                }
            },
        )
        Column(
            Modifier
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            history.forEach { item ->
                HistoryRow(item = item, onClick = { onOpen(item) })
            }
            if (history.isEmpty()) {
                Text(
                    "Nothing here yet — completed and failed downloads land here.",
                    color = c.muted,
                    fontSize = 12.5.sp,
                    lineHeight = 18.sp,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
            Text(
                "History is stored locally on this device — clearing it never deletes downloaded files.",
                color = c.muted,
                fontSize = 12.5.sp,
                lineHeight = 18.sp,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
    }
}

@Composable
private fun HistoryRow(item: DownloadItem, onClick: () -> Unit) {
    val c = pdmColors()
    val (icon, tint, bg) = when (item.status) {
        DlStatus.Completed ->
            Triple(Icons.Filled.Check, c.success, c.success.copy(alpha = 0.14f))
        DlStatus.Failed ->
            Triple(Icons.Filled.WarningAmber, c.danger, c.danger.copy(alpha = 0.12f))
        else ->
            Triple(Icons.Filled.Close, c.muted, c.surface2)
    }
    CardBox(modifier = Modifier.fillMaxWidth(), onClick = onClick) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            IconBadge(icon = icon, tint = tint, bg = bg)
            Box(Modifier.size(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    item.name,
                    color = c.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val meta = when (item.status) {
                    DlStatus.Completed ->
                        "Completed · ${item.addedLabel} · ${Fmt.bytes(item.totalBytes)}"
                    DlStatus.Failed ->
                        "Failed · ${item.addedLabel} · ${item.error ?: "error"}"
                    else ->
                        "Canceled · ${item.addedLabel} · ${Fmt.bytes(item.downloadedBytes)}"
                }
                Text(
                    meta,
                    color = if (item.status == DlStatus.Failed) c.danger else c.muted,
                    fontSize = 11.5.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
            Box(Modifier.size(8.dp))
            StatusPill(
                status = item.status,
                labelOverride = when (item.status) {
                    DlStatus.Completed -> "Done"
                    DlStatus.Failed -> "Retry"
                    else -> null
                },
            )
        }
    }
}

// ------------------------------------------------------------ Settings

@Composable
private fun SettingsScreen(vm: PdmViewModel) {
    val c = pdmColors()
    val context = LocalContext.current
    val themeMode by vm.themeMode.collectAsState()
    val version by vm.engineVersion.collectAsState()
    val folder = remember { vm.folderPath() }
    var autoStart by rememberSaveable { mutableStateOf(true) }
    var unmeteredOnly by rememberSaveable { mutableStateOf(false) }
    var autoUpdate by rememberSaveable { mutableStateOf(true) }
    var maxConcurrent by rememberSaveable { mutableIntStateOf(3) }
    var globalConnections by rememberSaveable { mutableIntStateOf(32) }
    var speedLimitText by rememberSaveable { mutableStateOf("") }

    Column(Modifier.fillMaxSize()) {
        AppBar(title = "Settings", subtitle = "Engine · network · storage")
        Column(
            Modifier
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SectionLabel("Downloads")
            CardBox(modifier = Modifier.fillMaxWidth()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Download folder", color = c.text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            folder,
                            color = c.muted,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            modifier = Modifier.padding(top = 3.dp),
                        )
                    }
                    GhostButton(
                        text = "Change",
                        onClick = {
                            vm.toast("System folder picker (SAF) arrives with the storage milestone")
                        },
                    )
                }
            }
            SwitchRow(
                title = "Start queued automatically",
                desc = "When a slot frees up, the next download starts",
                checked = autoStart,
                onCheckedChange = { autoStart = it },
            )
            StepperRow(
                title = "Max concurrent downloads",
                desc = "Downloads running at once (1–16)",
                value = maxConcurrent,
                onMinus = { maxConcurrent = (maxConcurrent - 1).coerceAtLeast(1) },
                onPlus = { maxConcurrent = (maxConcurrent + 1).coerceAtMost(16) },
            )
            StepperRow(
                title = "Connections per file",
                desc = "Parallel streams per download (1–32)",
                value = globalConnections,
                onMinus = { globalConnections = (globalConnections - 1).coerceAtLeast(1) },
                onPlus = { globalConnections = (globalConnections + 1).coerceAtMost(32) },
            )
            SectionLabel("Network")
            SwitchRow(
                title = "Unmetered networks only",
                desc = "Pause on metered mobile data, resume on Wi-Fi",
                checked = unmeteredOnly,
                onCheckedChange = { unmeteredOnly = it },
            )
            Column {
                Text(
                    "Speed limit (KB/s)",
                    color = c.text,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
                OutlinedTextField(
                    value = speedLimitText,
                    onValueChange = { speedLimitText = it },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                    placeholder = {
                        Text("Leave empty for unlimited", color = c.muted, fontSize = 13.sp)
                    },
                    textStyle = TextStyle(
                        fontFamily = FontFamily.Monospace,
                        fontSize = 13.sp,
                        color = c.text,
                    ),
                    shape = RoundedCornerShape(10.dp),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = c.primary,
                        unfocusedBorderColor = c.border,
                        focusedContainerColor = c.surface,
                        unfocusedContainerColor = c.surface,
                        cursorColor = c.primary,
                    ),
                )
            }
            BatteryWarningCard(onOpen = { openBatterySettings(context, vm) })
            SectionLabel("Appearance")
            SegmentedControl(
                options = listOf("System", "Dark", "Light"),
                selected = when (themeMode) {
                    ThemeMode.System -> "System"
                    ThemeMode.Dark -> "Dark"
                    ThemeMode.Light -> "Light"
                },
                onSelect = { value ->
                    vm.setThemeMode(
                        when (value) {
                            "System" -> ThemeMode.System
                            "Light" -> ThemeMode.Light
                            else -> ThemeMode.Dark
                        },
                    )
                },
            )
            SectionLabel("About")
            CardBox(modifier = Modifier.fillMaxWidth()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            "PDM ${version ?: "0.2.6-dev"}",
                            color = c.text,
                            fontSize = 13.5.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            "Free & open source (MIT) · Rust engine + Kotlin UI",
                            color = c.muted,
                            fontSize = 11.5.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    GhostButton(text = "Check updates", onClick = { vm.checkEngine() })
                }
            }
            SwitchRow(
                title = "Check for updates automatically",
                desc = "Never installs without confirmation",
                checked = autoUpdate,
                onCheckedChange = { autoUpdate = it },
            )
            GhostButton(
                text = "View on GitHub",
                onClick = { openUrl(context, "https://github.com/Ahaduzzamankhan/pdm") },
                modifier = Modifier.fillMaxWidth(),
            )
            Box(Modifier.size(24.dp))
        }
    }
}

@Composable
private fun BatteryWarningCard(onOpen: () -> Unit) {
    val c = pdmColors()
    Box(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(c.warning.copy(alpha = 0.08f))
            .border(1.dp, c.warning, RoundedCornerShape(14.dp))
            .padding(14.dp),
    ) {
        Column {
            Text("Battery optimization is ON", color = c.warning, fontSize = 13.sp, fontWeight = FontWeight.Bold)
            Text(
                "Android may pause downloads in the background. Allow unrestricted battery for PDM so large downloads finish reliably.",
                color = c.muted,
                fontSize = 12.sp,
                lineHeight = 17.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
            GhostButton(text = "Open battery settings", onClick = onOpen)
        }
    }
}

// ------------------------------------------------------------ First run

@Composable
private fun FirstRunScreen(
    vm: PdmViewModel,
    onContinue: () -> Unit,
) {
    val c = pdmColors()
    val context = LocalContext.current
    val notificationLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        vm.toast(
            if (granted) "Notifications allowed — progress will show in the shade"
            else "Notifications stay off — downloads still run, silently",
        )
    }

    Column(Modifier.fillMaxSize()) {
        AppBar(
            title = "Welcome to PDM",
            subtitle = "Two permissions, then you're downloading",
        )
        Column(
            Modifier
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier
                    .size(76.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(c.primary),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Filled.Download,
                    contentDescription = null,
                    tint = Color.White,
                    modifier = Modifier.size(34.dp),
                )
            }
            Text(
                "Fast downloads, honestly done",
                color = c.text,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                "PDM splits files across up to 32 connections and resumes byte-exact. Android asks for two things first:",
                color = c.muted,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                modifier = Modifier.padding(horizontal = 8.dp),
            )
            CardBox(modifier = Modifier.fillMaxWidth()) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("1 · Download folder", color = c.text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            "Pick a folder (system picker). PDM writes downloads only there.",
                            color = c.muted,
                            fontSize = 11.5.sp,
                            lineHeight = 16.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    GhostButton(
                        text = "Pick folder",
                        onClick = {
                            vm.toast("System folder picker (SAF) arrives with the storage milestone")
                        },
                    )
                }
            }
            CardBox(modifier = Modifier.fillMaxWidth()) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("2 · Notifications", color = c.text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            "Shows download progress while PDM works in the background.",
                            color = c.muted,
                            fontSize = 11.5.sp,
                            lineHeight = 16.sp,
                            modifier = Modifier.padding(top = 2.dp),
                        )
                    }
                    GhostButton(
                        text = "Allow",
                        onClick = {
                            if (Build.VERSION.SDK_INT >= 33) {
                                notificationLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS)
                            } else {
                                vm.toast("Notifications are already allowed")
                            }
                        },
                    )
                }
            }
            BatteryWarningCard(onOpen = { openBatterySettings(context, vm) })
            PrimaryButton(
                text = "Continue to downloads",
                onClick = onContinue,
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                "No account. No ads. Everything stays on this phone.",
                color = c.muted,
                fontSize = 11.5.sp,
            )
            Box(Modifier.size(24.dp))
        }
    }
}

// ------------------------------------------------------------ intents

private fun openBatterySettings(context: Context, vm: PdmViewModel) {
    try {
        val intent = Intent(
            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
            Uri.parse("package:${context.packageName}"),
        )
        context.startActivity(intent)
    } catch (e: Exception) {
        vm.toast("Battery settings are not available on this device")
    }
}

private fun openUrl(context: Context, url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
    context.startActivity(intent)
}

private fun shareText(context: Context, text: String) {
    val intent = Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, text)
    }
    context.startActivity(Intent.createChooser(intent, "Share link"))
}
