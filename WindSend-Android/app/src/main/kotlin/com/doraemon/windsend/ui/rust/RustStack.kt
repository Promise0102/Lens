package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.LayoutScopeMarker
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.ParentDataModifier
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

// Shared ids and buffer format in ui/stack.rs. No strings or callbacks cross
// the layout boundary. Children keep their own Android semantics and focus.
private const val WEIGHTS = 8
private const val ROW = 9
private const val COLUMN = 10
private const val FLOW = 11
private const val BOX = 12

private data class SlotData(val weight: Int = 0, val fill: Boolean = true, val gravity: Int? = null) : ParentDataModifier {
    override fun Density.modifyParentData(parentData: Any?): Any {
        val other = parentData as? SlotData ?: return this@SlotData
        return if (gravity != null) other.copy(gravity = gravity) else copy(gravity = other.gravity)
    }
}

private fun gravity(value: Any): Int = when (value) {
    Alignment.CenterHorizontally, Alignment.CenterVertically, Alignment.TopCenter -> 1
    Alignment.End, Alignment.Bottom, Alignment.TopEnd -> 2
    Alignment.CenterStart -> 3
    Alignment.Center -> 4
    Alignment.CenterEnd -> 5
    Alignment.BottomStart -> 6
    Alignment.BottomCenter -> 7
    Alignment.BottomEnd -> 8
    else -> 0
}

@LayoutScopeMarker
internal object RustStackScope {
    fun Modifier.weight(weight: Float, fill: Boolean = true): Modifier {
        require(weight.isFinite() && weight > 0f)
        return then(SlotData((weight * 100).roundToInt().coerceIn(1, 10_000), fill))
    }

    fun Modifier.align(alignment: Alignment.Horizontal) = then(SlotData(gravity = gravity(alignment)))
    fun Modifier.align(alignment: Alignment) = then(SlotData(gravity = gravity(alignment)))
    fun Modifier.matchParentSize() = then(SlotData(weight = -1))
}

private fun distribution(value: Any): Int = when (value) {
    Arrangement.Center -> 1
    Arrangement.End, Arrangement.Bottom -> 2
    Arrangement.SpaceBetween -> 3
    Arrangement.SpaceEvenly -> 4
    else -> 0
}

@Composable
internal fun RustRow(
    modifier: Modifier = Modifier,
    horizontalArrangement: Arrangement.Horizontal = Arrangement.Start,
    verticalAlignment: Alignment.Vertical = Alignment.Top,
    end: Boolean = false,
    content: @Composable RustStackScope.() -> Unit,
) = Stack(ROW, modifier, horizontalArrangement.spacing, if (end) 2 else distribution(horizontalArrangement), gravity(verticalAlignment), content = content)

@Composable
internal fun RustColumn(
    modifier: Modifier = Modifier,
    verticalArrangement: Arrangement.Vertical = Arrangement.Top,
    horizontalAlignment: Alignment.Horizontal = Alignment.Start,
    content: @Composable RustStackScope.() -> Unit,
) = Stack(COLUMN, modifier, verticalArrangement.spacing, distribution(verticalArrangement), gravity(horizontalAlignment), content = content)

@Composable
internal fun RustFlowRow(
    modifier: Modifier = Modifier,
    horizontalArrangement: Arrangement.Horizontal,
    verticalArrangement: Arrangement.Vertical,
    end: Boolean = false,
    content: @Composable RustStackScope.() -> Unit,
) = Stack(FLOW, modifier, horizontalArrangement.spacing, if (end) 2 else 0, 1, verticalArrangement.spacing, content = content)

@Composable
internal fun RustBox(
    modifier: Modifier = Modifier,
    contentAlignment: Alignment = Alignment.TopStart,
    propagateMinConstraints: Boolean = false,
    content: @Composable RustStackScope.() -> Unit = {},
) = Stack(BOX, modifier, 0.dp, 0, gravity(contentAlignment), propagate = propagateMinConstraints, content = content)

@Composable
private fun Stack(
    kind: Int, modifier: Modifier, spacing: Dp, mode: Int, alignment: Int,
    lineSpacing: Dp = 0.dp, propagate: Boolean = false, content: @Composable RustStackScope.() -> Unit,
) {
    // Layout editor has no native library. Keep children visible for inspection.
    if (LocalInspectionMode.current) {
        val children = @Composable { RustStackScope.content() }
        when (kind) {
            ROW, FLOW -> androidx.compose.foundation.layout.Row(modifier) { children() }
            COLUMN -> androidx.compose.foundation.layout.Column(modifier) { children() }
            else -> androidx.compose.foundation.layout.Box(modifier) { children() }
        }
        return
    }
    Layout(modifier = modifier, content = { RustStackScope.content() }) { children, bounds ->
        val vertical = kind == COLUMN
        val linear = vertical || kind == ROW
        val min = if (vertical) bounds.minHeight else bounds.minWidth
        val max = if (vertical) bounds.maxHeight else bounds.maxWidth
        val low = if (vertical) bounds.minWidth else bounds.minHeight
        val high = if (vertical) bounds.maxWidth else bounds.maxHeight
        val gap = spacing.roundToPx()
        val data = IntArray(8 + children.size * 4)
        data[0] = min
        data[1] = max
        data[2] = low
        data[3] = high
        data[4] = gap
        data[5] = lineSpacing.roundToPx()
        data[6] = mode
        data[7] = if (layoutDirection == LayoutDirection.Rtl) 1 else 0
        val views = arrayOfNulls<Placeable>(children.size)
        fun measure(i: Int, constraints: Constraints): Int {
            val child = children[i].measure(constraints)
            views[i] = child
            val at = 8 + 4 * i
            data[at] = if (vertical) child.height else child.width
            data[at + 1] = if (vertical) child.width else child.height
            return data[at]
        }
        fun limits(from: Int, to: Int) = when {
            propagate -> bounds
            vertical -> Constraints(0, high, from, to)
            else -> Constraints(from, to, 0, high)
        }
        var space = max
        var weighted = false
        for (i in children.indices) {
            val slot = children[i].parentData as? SlotData
            val at = 8 + 4 * i
            val weight = slot?.weight ?: 0
            data[at + 2] = weight
            data[at + 3] = slot?.gravity ?: alignment
            if (kind == BOX && weight < 0) continue
            if (weight > 0 && linear && max != Constraints.Infinity) {
                weighted = true
                continue
            }
            val used = measure(i, limits(0, space))
            if (linear && space != Constraints.Infinity) space = (space - used - gap).coerceAtLeast(0)
        }
        if (weighted) {
            RustUi.place(WEIGHTS, 1f, data)
            for (i in children.indices) if (views[i] == null) {
                val share = data[8 + i * 4]
                val fill = (children[i].parentData as SlotData).fill
                measure(i, limits(if (fill) share else 0, share))
            }
        }
        RustUi.place(kind, 1f, data)
        val width = data[0]
        val height = data[1]
        if (kind == BOX) {
            for (i in children.indices) if (views[i] == null) {
                views[i] = children[i].measure(Constraints.fixed(width, height))
            }
        }
        layout(width, height) {
            for (i in views.indices) {
                val at = 8 + 4 * i
                views[i]!!.place(data[at], data[at + 1])
            }
        }
    }
}
