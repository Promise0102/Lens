package com.doraemon.windsend.ui.home

import android.content.res.Resources
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.RustUi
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

internal fun Resources.aboutPrompt(onOpenUrl: (String) -> Unit, onDismiss: () -> Unit): Prompt {
    val tree = RustUi.page(27, intArrayOf(configuration.screenWidthDp, (configuration.fontScale * 1000).toInt()))
    return Prompt(onDismiss, getString(R.string.home_about_title),
        getString(R.string.home_about_body, BuildConfig.VERSION_NAME, BuildConfig.APPLICATION_ID),
        actions = listOf(UiAction("filled", getString(R.string.common_close), tap = onDismiss)),
        rows = tree.drop(2).map { id ->
            val link = AboutLink.entries[id]
            PanelRow("row", getString(link.title), getString(link.subtitle), link.icon.takeIf { tree[0] != 0 },
                actions = listOf(UiAction("main") { onOpenUrl(link.url) }), owner = link)
        }, gap = tree[1])
}
