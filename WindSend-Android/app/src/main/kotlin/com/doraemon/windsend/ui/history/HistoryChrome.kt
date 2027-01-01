package com.doraemon.windsend.ui.history

import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustStatus
import com.doraemon.windsend.ui.rust.rustScroll
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.CanvasSegments
import com.doraemon.windsend.ui.rust.CanvasTool
import androidx.compose.foundation.horizontalScroll
import com.doraemon.windsend.ui.rust.RustFling
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustDropdownMenu
import com.doraemon.windsend.ui.rust.RustDropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustFilterChip
import com.doraemon.windsend.ui.rust.RustDivider
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTopBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryDirectionFilter
import com.doraemon.windsend.history.HistoryPeerOption
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth

@Composable
private fun HistoryDropdownMenu(
    interactions: HistoryInteractions,
    anchor: HistoryMenuAnchor,
    trigger: @Composable (open: () -> Unit) -> Unit,
    content: @Composable (select: (() -> Unit) -> Unit) -> Unit,
) {
    // Other rows needn't recompose when the active interaction changes elsewhere.
    val owner = remember(interactions, anchor) {
        derivedStateOf { interactions.menuAt(anchor) }
    }.value
    if (owner != null) {
        // A lazy row or filter can disappear while its popup is open.
        DisposableEffect(interactions, owner) {
            onDispose { interactions.dismiss(owner) }
        }
    }
    RustBox {
        trigger { interactions.openMenu(anchor) }
        RustDropdownMenu(
            expanded = owner != null,
            onDismissRequest = { if (owner != null) interactions.dismiss(owner) },
        ) {
            content { action -> if (owner != null) interactions.selectMenuItem(owner, action) }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HistoryTopBar(
    interactions: HistoryInteractions,
    searchActive: Boolean,
    rawSearchQuery: String,
    searchFocusRequester: FocusRequester,
    onSearchQueryChange: (String) -> Unit,
    onEnterSearch: () -> Unit,
    onExitSearch: () -> Unit,
    onBack: () -> Unit,
    onRequestCleanup: () -> Unit,
    onRequestClear: () -> Unit,
) {
    val search = intArrayOf(searchActive.bit(), rawSearchQuery.isNotEmpty().bit(), 0)
    RustUi.place(22, 0f, search)
    RustTopBar(
        title = {
            if (search[0] != 0) {
                RustField(
                    value = rawSearchQuery,
                    onValueChange = onSearchQueryChange,
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().focusRequester(searchFocusRequester),
                    placeholder = {
                        RustText(
                            text = stringResource(R.string.history_search_placeholder),
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                )
            } else {
                RustText(stringResource(R.string.history_title))
            }
        },
        navigationIcon = {
            CanvasTool("back", stringResource(R.string.common_back), onClick = { if (search[0] != 0) onExitSearch() else onBack() })
        },
        actions = {
            if (search[2] == 0) {
                if (search[1] != 0) {
                    CanvasTool("cancel", stringResource(R.string.common_clear), onClick = { onSearchQueryChange("") })
                }
            } else {
                CanvasTool("search", stringResource(R.string.history_search), onClick = onEnterSearch)
                HistoryDropdownMenu(
                    interactions = interactions,
                    anchor = HistoryMenuAnchor.Toolbar,
                    trigger = { open ->
                        CanvasTool("more", stringResource(R.string.history_more_actions), onClick = open)
                    },
                ) { select ->
                    RustDropdownMenuItem(
                        text = { RustText(stringResource(R.string.history_menu_cleanup)) },
                        leadingIcon = {
                            RustIcon("cleaning_services", contentDescription = null)
                        },
                        onClick = { select(onRequestCleanup) },
                    )
                    RustDropdownMenuItem(
                        text = {
                            RustText(
                                text = stringResource(R.string.history_menu_clear),
                                color = MaterialTheme.colorScheme.error,
                            )
                        },
                        leadingIcon = {
                            RustIcon(
                                glyph = "delete_sweep",
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
                            )
                        },
                        onClick = { select(onRequestClear) },
                    )
                }
            }
        },
    )
}

@Composable
internal fun HistoryFilterBar(
    interactions: HistoryInteractions,
    directionFilter: HistoryDirectionFilter,
    peerFilterId: String?,
    distinctPeers: List<HistoryPeerOption>,
    devicesById: Map<String, DeviceProfile>,
    onDirectionFilterChange: (HistoryDirectionFilter) -> Unit,
    onPeerFilterChange: (String?) -> Unit,
    onResetBarFilters: () -> Unit,
) {
    RustRow(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState(), flingBehavior = RustFling)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CanvasSegments(listOf(
            HistoryDirectionFilter.ALL to stringResource(R.string.history_filter_all),
            HistoryDirectionFilter.OUTGOING to stringResource(R.string.history_filter_sent),
            HistoryDirectionFilter.INCOMING to stringResource(R.string.history_filter_received),
        ), directionFilter, modifier = Modifier.width(252.dp), onSelect = onDirectionFilterChange)

        if (distinctPeers.isNotEmpty()) {
            val selectedPeerLabel = peerFilterId?.let { id ->
                distinctPeers.firstOrNull { it.deviceId == id }?.resolveDisplayName(devicesById)
                    ?: devicesById[id]?.name
                    ?: id
            } ?: stringResource(R.string.history_filter_device_all)
            HistoryDropdownMenu(
                interactions = interactions,
                anchor = HistoryMenuAnchor.DeviceFilter,
                trigger = { open ->
                    RustFilterChip(
                        selected = peerFilterId != null,
                        onClick = open,
                        leadingIcon = {
                            RustIcon(
                                glyph = "devices",
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                        },
                        label = {
                            RustText(
                                text = selectedPeerLabel,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                    )
                },
            ) { select ->
                RustDropdownMenuItem(
                    text = { RustText(stringResource(R.string.history_filter_device_all)) },
                    onClick = { select { onPeerFilterChange(null) } },
                )
                RustDivider()
                distinctPeers.forEach { peer ->
                    RustDropdownMenuItem(
                        text = {
                            RustText(
                                text = peer.resolveDisplayName(devicesById),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                        onClick = { select { onPeerFilterChange(peer.deviceId) } },
                    )
                }
            }
        }

        if (directionFilter != HistoryDirectionFilter.ALL || peerFilterId != null) {
            RustIconButton(
                onClick = onResetBarFilters,
                modifier = Modifier.size(32.dp),
            ) {
                RustIcon(
                    glyph = "close",
                    contentDescription = stringResource(R.string.history_filter_reset),
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}

@Composable
internal fun HistoryStatus(
    failed: Boolean, filtered: Boolean, onRetry: () -> Unit, onResetFilters: () -> Unit, modifier: Modifier,
) {
    RustColumn(modifier.rustScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        val width = Modifier.centeredMaxContentWidth()
        when {
            failed -> RustStatus("history_error",
                stringResource(R.string.history_load_failed_title), stringResource(R.string.history_load_failed_body),
                listOf(UiAction("retry", stringResource(R.string.common_retry), tap = onRetry)), width)
            filtered -> RustStatus("history_filter",
                stringResource(R.string.history_filtered_empty_title), stringResource(R.string.history_filtered_empty_body),
                listOf(UiAction("reset", stringResource(R.string.history_filter_reset), tap = onResetFilters)), width)
            else -> RustStatus("history_empty", stringResource(R.string.history_empty_title),
                stringResource(R.string.history_empty_body), emptyList(), width)
        }
    }
}
