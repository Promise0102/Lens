package com.doraemon.windsend.ui.home

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.layout.layout
import kotlin.math.roundToInt
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.Body

internal enum class LensCommand {
    Devices, Manage, Options, Add, Theme, Palette, History, Settings, Send, Folder, Receive,
    Retry, Connect, Restore, Reload, Diagnostics, Clipboard, Background,
}

@Immutable
internal data class LensPeer(
    val name: String,
    val address: String,
    val state: Int,
    val canSend: Boolean,
    val canReceive: Boolean,
    val canConnect: Boolean,
    val canRetry: Boolean,
    val foreground: Boolean,
)

internal val LensBlue = Color(0xFF2866FA)

@Composable
internal fun lensText(zh: String, en: String): String =
    if (LocalResources.current.configuration.locales[0].language == "zh") zh else en

@Composable
internal fun LensHomePage(
    dark: Boolean,
    body: Body,
    peer: LensPeer?,
    sync: LensSync,
    recent: List<LensRecent>,
    accent: Color = LensBlue,
    active: Boolean = true,
    onCommand: (LensCommand) -> Unit,
    onRecent: (LensRecent) -> Unit,
    transfers: @Composable () -> Unit = {},
    feedback: @Composable () -> Unit = {},
    pullHost: @Composable (@Composable () -> Unit) -> Unit = { it() },
) {
    val c = remember(dark, accent) { LensColors(dark, accent) }
    val click: (LensCommand) -> Unit = { if (active) onCommand(it) }
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing)) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val wide = maxWidth >= 620.dp && (maxHeight < 820.dp || maxWidth > maxHeight)
            val portraitTablet = maxWidth >= 600.dp && !wide
            val short = maxHeight < 606.dp
            val height = maxHeight
            val width = maxWidth
            val margin = if (maxWidth < 355.dp) 15.dp else 20.dp
            val top = if (short) 49.dp else 62.dp
            val scroll = rememberScrollState()
            Column(Modifier.widthIn(max = 1080.dp).fillMaxSize().align(Alignment.TopCenter)) {
                Box(Modifier.fillMaxWidth().height(top)) {
                    LensHeader(c, click, active, margin)
                }
                Box(Modifier.fillMaxWidth().weight(1f)) {
                    pullHost {
                        val content = Modifier.fillMaxWidth().verticalScroll(scroll)
                        val heroHeight = when {
                            wide -> minOf(width * .259f, 268.dp)
                            portraitTablet -> minOf(width * .52f, height * .337f, 366.dp)
                            short -> minOf(width * .538f, (height * .214f).coerceAtLeast(111.dp))
                            else -> minOf(width * .54f, (height * .254f).coerceIn(132.dp, 262.dp))
                        }
                        val left: @Composable () -> Unit = {
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                OpticalLink(c, peer?.state == 1, peer?.state == 3 || body == Body.Loading,
                                    Modifier.fillMaxWidth().height(heroHeight))
                                if (body == Body.Content && peer != null) {
                                    LensIdentity(c, peer, click)
                                } else {
                                    LensWelcome(c, body, click)
                                }
                            }
                        }
                        val right: @Composable () -> Unit = {
                            Column(Modifier.widthIn(max = 568.dp).fillMaxWidth().padding(horizontal = margin)) {
                                if (body == Body.Content && peer != null) {
                                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                        LensActionButton(c, true, Mark.Send, lensText("发送文件", "Send files"),
                                            enabled = peer.canSend, held = { click(LensCommand.Folder) },
                                            tap = { click(LensCommand.Send) })
                                        LensActionButton(c, false, Mark.Receive, lensText("接收文件", "Receive files"),
                                            enabled = peer.canReceive, tap = { click(LensCommand.Receive) })
                                    }
                                    transfers()
                                    Spacer(Modifier.height(if (short) 10.dp else 15.dp))
                                    Column(Modifier.fillMaxWidth().lensGlass(c, 21.dp)) {
                                        LensSwitch(c, Mark.Clipboard, lensText("共享剪贴板", "Shared clipboard"),
                                            sync.clipboard, active) { click(LensCommand.Clipboard) }
                                        Separator(c, Modifier.padding(horizontal = 16.dp))
                                        LensSwitch(c, Mark.Link, lensText("后台互联", "Background link"),
                                            sync.background, active) { click(LensCommand.Background) }
                                    }
                                    Spacer(Modifier.height(if (short) 12.dp else 17.dp))
                                }
                                if (body != Body.Loading) RecentFiles(c, recent, click, onRecent)
                                Spacer(Modifier.height(14.dp))
                            }
                        }
                        if (wide && body == Body.Content) {
                            Row(content.heightIn(min = (height - top).coerceAtLeast(0.dp)).padding(vertical = 12.dp),
                                verticalAlignment = Alignment.CenterVertically) {
                                Box(Modifier.weight(.95f)) { left() }
                                Box(Modifier.weight(1.05f)) { right() }
                            }
                        } else {
                            Column(content, horizontalAlignment = Alignment.CenterHorizontally) {
                                left()
                                Spacer(Modifier.height(if (short) 12.dp else 18.dp))
                                right()
                            }
                        }
                    }
                    Box(Modifier.align(Alignment.BottomCenter)) { feedback() }
                }
            }
        }
    }
}

// These indices describe physical neighbours independently of the route back stack.
internal val LensCommand.tabIndex: Int
    get() = when (this) {
        LensCommand.Devices -> 0
        LensCommand.History -> 1
        LensCommand.Settings -> 2
        else -> error("Not a primary destination: $this")
    }

@Composable
internal fun LensNavigation(
    c: LensColors, selected: LensCommand, compact: Boolean, margin: Dp, select: (LensCommand) -> Unit,
) {
    val position = animateFloatAsState(
        targetValue = selected.tabIndex.toFloat(), animationSpec = tween(280), label = "Lens tab position",
    )
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Box(
            Modifier.widthIn(max = 500.dp).fillMaxWidth().heightIn(min = if (compact) 62.dp else 74.dp)
                .padding(horizontal = margin, vertical = 4.dp).lensGlass(c, 34.dp, LensGlass.Floating)
                .padding(4.dp),
        ) {
            // Read animated state during placement only. Keep the glass surface cached while it
            // travels, including on interrupted taps, split-screen resize and RTL layouts.
            Box(Modifier.matchParentSize().layout { child, bounds ->
                val width = bounds.maxWidth
                val cell = (width / 3f).roundToInt()
                val indicator = child.measure(Constraints.fixed(cell, bounds.maxHeight))
                layout(width, bounds.maxHeight) {
                    indicator.placeRelative(((width - cell) * position.value / 2f).roundToInt(), 0)
                }
            }.lensGlass(c, 32.dp, LensGlass.Selected))
            Row(Modifier.fillMaxWidth().selectableGroup(), verticalAlignment = Alignment.CenterVertically) {
                LensTab(c, Mark.Laptop, lensText("设备", "Devices"), selected == LensCommand.Devices, compact) {
                    select(LensCommand.Devices)
                }
                LensTab(c, Mark.Transfer, lensText("传输", "Transfers"), selected == LensCommand.History, compact) {
                    select(LensCommand.History)
                }
                LensTab(c, Mark.Settings, lensText("设置", "Settings"), selected == LensCommand.Settings, compact) {
                    select(LensCommand.Settings)
                }
            }
        }
    }
}

@Composable
private fun LensHeader(c: LensColors, click: (LensCommand) -> Unit, active: Boolean, margin: Dp) {
    Row(Modifier.fillMaxSize().padding(horizontal = margin - 4.dp), verticalAlignment = Alignment.CenterVertically) {
        val more = stringResource(R.string.home_more_options)
        Row(
            Modifier.clip(RoundedCornerShape(16.dp))
                .clickable(enabled = active, onClickLabel = more) { click(LensCommand.Manage) }
                .heightIn(min = 48.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Image(painterResource(R.drawable.ic_lens_logo), contentDescription = null, Modifier.size(34.dp))
            Spacer(Modifier.width(10.dp))
            Text("Lens", color = c.ink, fontSize = 27.sp, fontWeight = FontWeight.Bold, letterSpacing = (-.75).sp)
        }
        Spacer(Modifier.weight(1f))
        val brightness = stringResource(R.string.home_toggle_brightness)
        val palette = stringResource(R.string.home_select_color)
        Box(Modifier.size(48.dp).clip(CircleShape).semantics { contentDescription = brightness }
            .combinedClickable(enabled = active, role = Role.Button, onLongClickLabel = palette,
                onLongClick = { click(LensCommand.Palette) }, onClick = { click(LensCommand.Theme) }),
            contentAlignment = Alignment.Center) {
            Glyph(if (c.dark) Mark.Sun else Mark.Moon, c.ink, 24.dp, 1.65f)
        }
        val add = stringResource(R.string.home_add_device)
        Box(Modifier.size(48.dp).clip(CircleShape).semantics { contentDescription = add }
            .clickable(enabled = active, role = Role.Button) { click(LensCommand.Add) },
            contentAlignment = Alignment.Center) { Glyph(Mark.Plus, c.ink, 28.dp, 1.65f) }
    }
}

@Composable
private fun LensIdentity(c: LensColors, peer: LensPeer, click: (LensCommand) -> Unit) {
    val label = when (peer.state) {
        1 -> lensText("已连接", "Connected")
        2 -> lensText("重连中", "Reconnecting")
        3 -> lensText("连接中", "Connecting")
        4 -> lensText("其他设备在线", "Another PC active")
        5 -> lensText("未连接", "Disconnected")
        else -> lensText("已配对", "Paired")
    }
    val dot = when (peer.state) { 1 -> c.good; 2, 3 -> c.waiting; else -> c.muted }
    Spacer(Modifier.height(4.dp))
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
        Row(Modifier.weight(1f, fill = false).heightIn(min = 44.dp).clip(RoundedCornerShape(15.dp))
            .combinedClickable(role = Role.Button, onClickLabel = lensText("选择设备", "Choose a device"),
                onLongClickLabel = stringResource(R.string.home_more_options),
                onLongClick = { click(LensCommand.Options) }, onClick = { click(LensCommand.Devices) })
            .padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(peer.name, color = c.ink, fontSize = 24.sp, fontWeight = FontWeight.Bold,
                maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
            Spacer(Modifier.width(7.dp))
            Glyph(Mark.Down, c.ink, 19.dp, 2.4f)
        }
        Spacer(Modifier.width(9.dp))
        Row(
            Modifier.lensGlass(c, 19.dp).clickable(role = Role.Button) { click(LensCommand.Options) }
                .padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(8.dp).background(dot, CircleShape))
            Spacer(Modifier.width(7.dp))
            Text(label, color = c.ink, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
        }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center) {
        Text(peer.address, color = c.secondary, fontSize = 13.sp, letterSpacing = .2.sp,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, false))
        if (peer.canConnect) {
            Spacer(Modifier.width(8.dp))
            if (peer.canRetry) ActionLink(c, stringResource(R.string.common_retry)) { click(LensCommand.Retry) }
            ActionLink(c, if (peer.foreground) lensText("暂停", "Pause") else lensText("连接", "Connect")) {
                click(LensCommand.Connect)
            }
        }
    }
}

@Composable
private fun ActionLink(c: LensColors, label: String, tap: () -> Unit) {
    Text(label, color = c.ink, fontWeight = FontWeight.SemiBold, fontSize = 13.sp,
        modifier = Modifier.clip(CircleShape).clickable(role = Role.Button, onClick = tap)
            .padding(horizontal = 8.dp, vertical = 6.dp))
}

@Composable
private fun LensWelcome(c: LensColors, body: Body, click: (LensCommand) -> Unit) {
    val failed = body == Body.Failed
    if (body == Body.Loading) return
    Text(if (failed) stringResource(R.string.err_device_load_failed) else lensText("连接你的电脑", "Connect a computer"),
        color = c.ink, fontWeight = FontWeight.Bold, fontSize = 22.sp, textAlign = TextAlign.Center,
        modifier = Modifier.padding(horizontal = 22.dp, vertical = 5.dp))
    if (!failed) Text(lensText("将两台设备接入同一网络，然后添加电脑。", "Join the same network, then add your computer."),
        color = c.secondary, fontSize = 14.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(horizontal = 20.dp))
    Row(Modifier.padding(start = 22.dp, end = 22.dp, top = 15.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        LensActionButton(c, true, Mark.Plus, stringResource(if (failed) R.string.common_retry else R.string.home_add_device),
            tap = { click(if (failed) LensCommand.Reload else LensCommand.Add) })
        LensActionButton(c, false, Mark.Receive, stringResource(R.string.home_restore_from_backup),
            tap = { click(LensCommand.Restore) })
    }
    if (failed) ActionLink(c, stringResource(R.string.feedback_action_diagnostics)) { click(LensCommand.Diagnostics) }
}

@Composable
private fun RowScope.LensActionButton(
    c: LensColors, primary: Boolean, glyph: Mark, label: String, enabled: Boolean = true,
    held: (() -> Unit)? = null, tap: () -> Unit,
) {
    val ink = if (primary) if (c.dark) Color(0xFF0C1017) else Color.White else c.ink
    Row(
        Modifier.weight(1f).alpha(if (enabled) 1f else .46f)
            .lensGlass(c, 18.dp, if (primary) LensGlass.Primary else LensGlass.Action)
            .combinedClickable(enabled = enabled, role = Role.Button, onLongClick = held,
                onLongClickLabel = if (held == null) null else stringResource(R.string.device_menu_send_folder),
                onClick = tap)
            .heightIn(min = 57.dp).padding(horizontal = 9.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center,
    ) {
        Glyph(glyph, ink, 24.dp, 1.8f)
        Spacer(Modifier.width(9.dp))
        Text(label, fontWeight = FontWeight.SemiBold, color = ink, fontSize = 16.sp, textAlign = TextAlign.Center,
            maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun LensSwitch(c: LensColors, icon: Mark, label: String, on: Boolean, enabled: Boolean, tap: () -> Unit) {
    val progress by animateFloatAsState(if (on) 1f else 0f, tween(175), label = "switch")
    val track by animateColorAsState(if (on) c.accent else if (c.dark) Color(0xFF485064)
        else Color(0xFFB3BCCC), tween(175), label = "track")
    val action = if (on) lensText("管理", "Manage") else lensText("进入同步页开启", "Open sync controls")
    Row(
        Modifier.fillMaxWidth().semantics {
            toggleableState = if (on) androidx.compose.ui.state.ToggleableState.On
                else androidx.compose.ui.state.ToggleableState.Off
        }.clickable(enabled = enabled, role = Role.Switch, onClickLabel = action, onClick = tap)
            .heightIn(min = 51.dp).padding(horizontal = 17.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(icon, c.ink, 21.dp)
        Spacer(Modifier.width(15.dp))
        Text(label, fontSize = 16.sp, fontWeight = FontWeight.Medium, color = c.ink,
            modifier = Modifier.weight(1f).padding(end = 6.dp))
        Box(Modifier.size(40.dp, 24.dp).background(track, CircleShape).padding(2.5.dp)) {
            Box(Modifier.offset(x = (16 * progress).dp).size(19.dp).background(Color.White, CircleShape))
        }
    }
}

@Composable
private fun Separator(c: LensColors, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(.65.dp).background(c.line))
}

@Composable
private fun RecentFiles(
    c: LensColors, items: List<LensRecent>, click: (LensCommand) -> Unit,
    open: (LensRecent) -> Unit,
) {
    Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(lensText("最近传输", "Recent transfers"), fontSize = 18.sp, fontWeight = FontWeight.Bold,
            color = c.ink, modifier = Modifier.weight(1f))
        Row(Modifier.clip(CircleShape).clickable(role = Role.Button) { click(LensCommand.History) }
            .padding(start = 10.dp, end = 1.dp, top = 9.dp, bottom = 9.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Text(lensText("全部", "All"), color = c.secondary, fontSize = 14.sp)
            Spacer(Modifier.width(4.dp))
            Glyph(Mark.Right, c.secondary, 14.dp, 2f)
        }
    }
    Separator(c)
    if (items.isEmpty()) {
        Row(Modifier.fillMaxWidth().heightIn(min = 84.dp).padding(vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
            Glyph(Mark.Transfer, c.muted, 18.dp)
            Spacer(Modifier.width(9.dp))
            Text(stringResource(R.string.history_empty_title), color = c.secondary, fontSize = 14.sp)
        }
    }
    items.take(2).forEach { item ->
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { open(item) }
            .heightIn(min = 60.dp).padding(horizontal = 4.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically) {
            val tone = when (item.kind) {
                "pdf" -> Color(0xFFEA5461)
                "folder", "archive" -> Color(0xFFE99A2A)
                "image" -> Color(0xFF4C8BEE)
                else -> Color(0xFF7660CE)
            }
            Box(Modifier.size(34.dp).background(Brush.linearGradient(listOf(
                androidx.compose.ui.graphics.lerp(tone, Color.White, .25f), tone,
                androidx.compose.ui.graphics.lerp(tone, Color.Black, .12f))), RoundedCornerShape(9.dp)),
                contentAlignment = Alignment.Center) {
                when (item.kind) {
                    "pdf" -> Text("PDF", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Bold)
                    "image" -> Glyph(Mark.Image, Color.White, 21.dp)
                    "folder" -> Glyph(Mark.Send, Color.White, 21.dp)
                    else -> Glyph(Mark.File, Color.White, 20.dp)
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(item.name, color = c.ink, fontSize = 15.sp, maxLines = 1,
                    fontWeight = FontWeight.Medium, overflow = TextOverflow.Ellipsis)
                Text(item.info, fontSize = 12.sp, color = c.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            val direction = if (item.incoming) lensText("接收", "Received") else lensText("发送", "Sent")
            Box(Modifier.padding(horizontal = 7.dp).semantics { contentDescription = direction }) {
                Glyph(if (item.incoming) Mark.In else Mark.Out, c.secondary, 16.dp, 2f)
            }
            Text(item.time, fontSize = 12.sp, color = c.secondary, maxLines = 1)
        }
        Separator(c)
    }
}

@Composable
private fun RowScope.LensTab(
    c: LensColors, icon: Mark, title: String, selected: Boolean, compact: Boolean, tap: () -> Unit,
) {
    val tint by animateColorAsState(if (selected) c.ink else c.secondary, tween(180), label = "Tab ink")
    val stroke by animateFloatAsState(if (selected) 1.95f else 1.65f, tween(180), label = "Tab stroke")
    Column(Modifier.weight(1f).heightIn(min = if (compact) 46.dp else 58.dp).clip(CircleShape)
        .selectable(selected, interactionSource = null, indication = null, role = Role.Tab, onClick = tap),
        verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
        Glyph(icon, tint, if (compact) 20.dp else 23.dp, stroke)
        Text(title, fontSize = 12.sp, lineHeight = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
            fontWeight = FontWeight.Medium, color = tint)
    }
}
