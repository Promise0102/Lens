package com.doraemon.windsend.ui.rust

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading

/** The same measured heading, body and controls serve every input mode. */
@Composable
internal fun RustStatus(
    kind: String, title: String, body: String, actions: List<UiAction>,
    modifier: Modifier = Modifier,
) = RustPanel(kind, title, body, modifier, actions = actions)
