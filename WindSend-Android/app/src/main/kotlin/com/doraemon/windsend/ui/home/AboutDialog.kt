package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustDivider
import com.doraemon.windsend.ui.rust.RustIcon
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.BuildConfig
import com.doraemon.windsend.R

private const val WINDSEND_GITHUB_URL: String = "https://github.com/doraemonkeys/WindSend"
private const val WINDSEND_RELEASES_URL: String = "https://github.com/doraemonkeys/WindSend/releases"
private const val WINDSEND_DONATE_URL: String = "https://doraemonkeys.github.io/donate_page"

private enum class AboutLink(val icon: String, val title: Int, val subtitle: Int, val url: String) {
    Code("code", R.string.about_link_github_title, R.string.about_link_github_subtitle, WINDSEND_GITHUB_URL),
    Releases("download", R.string.about_link_releases_title, R.string.about_link_releases_subtitle, WINDSEND_RELEASES_URL),
    Donate("favorite", R.string.about_link_donate_title, R.string.about_link_donate_subtitle, WINDSEND_DONATE_URL),
}

@Composable
internal fun AboutDialog(
    onOpenUrl: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val tree = RustUi.page(27, intArrayOf(LocalWindowInfo.current.containerDpSize.width.value.toInt(),
        (LocalDensity.current.fontScale * 1000).toInt()))
    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(R.string.home_about_title)) },
        text = {
            RustColumn(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(tree[1].dp),
            ) {
                RustText(
                    text = stringResource(
                        R.string.home_about_body,
                        BuildConfig.VERSION_NAME,
                        BuildConfig.APPLICATION_ID,
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                RustDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f))
                for (id in tree.drop(2)) {
                    val link = AboutLink.entries[id]
                    AboutLinkRow(if (tree[0] != 0) link.icon else null,
                        stringResource(link.title), stringResource(link.subtitle)) { onOpenUrl(link.url) }
                }
            }
        },
        confirmButton = {
            RustLabelAction(stringResource(R.string.common_close), onClick = onDismiss)
        },
    )
}

@Composable
private fun AboutLinkRow(
    glyph: String?,
    title: String,
    subtitle: String,
    onClick: () -> Unit,
) {
    RustRow(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) {
            RustIcon(glyph, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.primary)
            Spacer(modifier = Modifier.width(12.dp))
        }
        RustColumn(modifier = Modifier.weight(1f)) {
            RustText(text = title, style = MaterialTheme.typography.titleSmall)
            RustText(
                text = subtitle,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(modifier = Modifier.width(8.dp))
        RustIcon(
            glyph = "open_in_new",
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(18.dp),
        )
    }
}
