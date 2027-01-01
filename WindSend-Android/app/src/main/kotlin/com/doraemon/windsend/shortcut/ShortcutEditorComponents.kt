package com.doraemon.windsend.shortcut

import com.doraemon.windsend.runtime.RustRuntime
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustStackScope
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import com.doraemon.windsend.ui.rust.rustScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustModalBottomSheet
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ShortcutEditorSheet(
    @StringRes title: Int,
    spacing: Dp,
    onDismiss: () -> Unit,
    content: @Composable RustStackScope.() -> Unit,
) {
    RustModalBottomSheet(
        onDismissRequest = onDismiss,
        skipPartiallyExpanded = true,
    ) {
        RustColumn(
            Modifier.fillMaxWidth().rustScroll(rememberScrollState()).padding(horizontal = 24.dp)
                .padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(spacing),
        ) {
            RustRow(verticalAlignment = Alignment.CenterVertically) {
                RustText(stringResource(title), Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                RustIconButton(onClick = onDismiss) {
                    RustIcon("close", stringResource(R.string.common_close))
                }
            }
            content()
        }
    }
}

@Composable
internal fun ShortcutNameField(
    name: String,
    @StringRes label: Int,
    placeholder: String,
    maxLength: Int,
    enabled: Boolean,
    suffix: @Composable (() -> Unit)? = null,
    onChange: (String) -> Unit,
) {
    RustField(
        value = name,
        onValueChange = {
            RustRuntime.shortcutLabel(it, maxLength, restore = false)?.let(onChange)
        },
        label = { RustText(stringResource(label)) },
        placeholder = { RustText(placeholder) },
        trailingIcon = if (name.isEmpty()) null else {
            {
                RustIconButton(onClick = { onChange("") }, enabled = enabled) {
                    RustIcon("close", stringResource(R.string.common_clear))
                }
            }
        },
        suffix = suffix,
        enabled = enabled,
        singleLine = true,
        modifier = Modifier.fillMaxWidth(),
    )
}
