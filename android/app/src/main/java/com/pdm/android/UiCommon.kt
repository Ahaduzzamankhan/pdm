package com.pdm.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Download
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun LoadingSpinner(size: Dp = 18.dp, color: Color = pdmColors().text) {
    CircularProgressIndicator(
        modifier = Modifier.size(size),
        strokeWidth = 2.dp,
        color = color,
    )
}

@Composable
fun StatusPill(status: DlStatus, labelOverride: String? = null) {
    val c = pdmColors()
    val (fg, bg) = when (status) {
        DlStatus.Downloading -> c.primary to c.primary.copy(alpha = 0.12f)
        DlStatus.Paused -> c.warning to c.warning.copy(alpha = 0.10f)
        DlStatus.Queued -> c.muted to c.surface2
        DlStatus.Completed -> c.success to c.success.copy(alpha = 0.10f)
        DlStatus.Failed -> c.danger to c.danger.copy(alpha = 0.10f)
        DlStatus.Canceled -> c.muted to c.surface2
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .border(1.dp, fg, RoundedCornerShape(999.dp))
            .padding(horizontal = 9.dp, vertical = 3.dp),
    ) {
        if (status == DlStatus.Completed) {
            Icon(Icons.Filled.Check, contentDescription = null, tint = fg, modifier = Modifier.size(11.dp))
        } else {
            Box(
                Modifier
                    .size(6.dp)
                    .clip(CircleShape)
                    .background(fg),
            )
        }
        Text(
            text = labelOverride ?: status.label(),
            color = fg,
            fontSize = 10.5.sp,
            fontWeight = FontWeight.Bold,
        )
    }
}

@Composable
fun PdmProgress(progress: Float, status: DlStatus, height: Dp = 6.dp) {
    val c = pdmColors()
    val barColor = when (status) {
        DlStatus.Completed -> c.success.copy(alpha = 0.55f)
        DlStatus.Failed -> c.danger
        DlStatus.Paused -> c.warning
        else -> c.primary
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(height)
            .clip(RoundedCornerShape(999.dp))
            .background(c.border),
    ) {
        Box(
            Modifier
                .fillMaxWidth(progress.coerceIn(0f, 1f))
                .height(height)
                .clip(RoundedCornerShape(999.dp))
                .background(barColor),
        )
    }
}

@Composable
fun PrimaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val c = pdmColors()
    Button(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier.height(48.dp),
        shape = RoundedCornerShape(10.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = c.primary,
            contentColor = c.primaryFg,
            disabledContainerColor = c.primary.copy(alpha = 0.4f),
            disabledContentColor = c.primaryFg,
        ),
    ) {
        Text(text, fontSize = 14.sp, fontWeight = FontWeight.Bold)
    }
}

@Composable
fun GhostButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    danger: Boolean = false,
) {
    val c = pdmColors()
    val fg = if (danger) c.danger else c.text
    OutlinedButton(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier.height(48.dp),
        shape = RoundedCornerShape(10.dp),
        border = androidx.compose.foundation.BorderStroke(
            1.dp,
            if (danger) c.danger else c.border,
        ),
        colors = ButtonDefaults.outlinedButtonColors(contentColor = fg),
    ) {
        Text(text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
fun SectionLabel(text: String) {
    val c = pdmColors()
    Text(
        text = text.uppercase(),
        color = c.muted,
        fontSize = 11.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = 1.2.sp,
    )
}

@Composable
fun CardBox(
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val c = pdmColors()
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(14.dp))
            .background(c.surface)
            .border(1.dp, c.border, RoundedCornerShape(14.dp))
            .then(if (onClick != null) Modifier.clickable { onClick() } else Modifier)
            .padding(14.dp),
        content = { content() },
    )
}

@Composable
fun AppBar(
    title: String,
    subtitle: String,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    logo: Boolean = false,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val c = pdmColors()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier
            .fillMaxWidth()
            .background(c.sidebar)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        if (onBack != null) {
            IconButton(onClick = onBack) {
                Icon(Icons.Filled.ArrowBack, contentDescription = "Back", tint = c.muted)
            }
        }
        if (logo) {
            Box(
                modifier = Modifier
                    .size(30.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(c.primary),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Filled.Download,
                    contentDescription = null,
                    tint = Color.White,
                    modifier = Modifier.size(17.dp),
                )
            }
            Box(Modifier.size(10.dp))
        }
        Column {
            Text(title, color = c.text, fontSize = 16.sp, fontWeight = FontWeight.Bold)
            Text(subtitle, color = c.muted, fontSize = 11.5.sp)
        }
        Box(Modifier.weight(1f))
        actions()
    }
}

@Composable
fun SwitchRow(
    title: String,
    desc: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val c = pdmColors()
    CardBox(modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, color = c.text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
                Text(desc, color = c.muted, fontSize = 11.5.sp, lineHeight = 16.sp)
            }
            Switch(
                checked = checked,
                onCheckedChange = onCheckedChange,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Color.White,
                    checkedTrackColor = c.primary,
                    uncheckedThumbColor = c.text.copy(alpha = 0.8f),
                    uncheckedTrackColor = c.border,
                ),
            )
        }
    }
}

@Composable
fun StepperRow(
    title: String,
    desc: String,
    value: Int,
    onMinus: () -> Unit,
    onPlus: () -> Unit,
) {
    val c = pdmColors()
    CardBox(modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, color = c.text, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold)
                Text(desc, color = c.muted, fontSize = 11.5.sp, lineHeight = 16.sp)
            }
            StepperButton("−", onMinus)
            Text(
                text = value.toString(),
                color = c.text,
                fontSize = 14.sp,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier.padding(horizontal = 10.dp),
            )
            StepperButton("+", onPlus)
        }
    }
}

@Composable
private fun StepperButton(symbol: String, onClick: () -> Unit) {
    val c = pdmColors()
    Box(
        modifier = Modifier
            .size(34.dp)
            .clip(RoundedCornerShape(9.dp))
            .background(c.surface2)
            .border(1.dp, c.border, RoundedCornerShape(9.dp))
            .clickable { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Text(symbol, color = c.text, fontSize = 17.sp)
    }
}

@Composable
fun SegmentedControl(
    options: List<String>,
    selected: String,
    onSelect: (String) -> Unit,
) {
    val c = pdmColors()
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(c.surface)
            .border(1.dp, c.border, RoundedCornerShape(10.dp))
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        options.forEach { option ->
            val isOn = option == selected
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(32.dp)
                    .clip(RoundedCornerShape(7.dp))
                    .background(if (isOn) c.primary else Color.Transparent)
                    .clickable { onSelect(option) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option,
                    color = if (isOn) c.primaryFg else c.muted,
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

@Composable
fun FilterChipPill(
    text: String,
    selected: Boolean,
    onClick: () -> Unit,
    leading: (@Composable () -> Unit)? = null,
) {
    val c = pdmColors()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) c.primary else c.surface)
            .border(1.dp, if (selected) c.primary else c.border, RoundedCornerShape(999.dp))
            .clickable { onClick() }
            .padding(horizontal = 13.dp, vertical = 7.dp),
    ) {
        if (leading != null) leading()
        Text(
            text,
            color = if (selected) c.primaryFg else c.muted,
            fontSize = 12.5.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
fun IconBadge(
    icon: ImageVector,
    tint: Color,
    size: Dp = 42.dp,
    bg: Color = pdmColors().accent,
) {
    Box(
        modifier = Modifier
            .size(size)
            .clip(RoundedCornerShape(10.dp))
            .background(bg),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(size * 0.5f))
    }
}

@Composable
fun ExtBadge(label: String, modifier: Modifier = Modifier, big: Boolean = false) {
    val c = pdmColors()
    Box(
        modifier = modifier
            .size(if (big) 54.dp else 42.dp)
            .clip(RoundedCornerShape(if (big) 14.dp else 10.dp))
            .background(c.accent),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            label,
            color = c.primary,
            fontSize = if (big) 14.sp else 12.sp,
            fontWeight = FontWeight.Bold,
            fontFamily = FontFamily.Monospace,
        )
    }
}
