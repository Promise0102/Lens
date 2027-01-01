package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.HoverInteraction
import androidx.compose.foundation.interaction.Interaction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.invalidateDraw
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Clickable, selectable and toggleable keep Android's input arbitration.
 * A recycled lazy row must never inherit the previous occupant's press. */
internal data class RustIndication(private val tint: Int) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = FeedbackNode(interactionSource, tint)
}

private class FeedbackNode(
    private val source: InteractionSource,
    private val tint: Int,
) : Modifier.Node(), DrawModifierNode {
    private val active = mutableSetOf<Interaction>()
    private val port = CanvasPort()
    private val metrics = FloatArray(6)
    private var motion: Job? = null
    private var amount = 0f
    private var target = 0f
    private var focused = false

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collect { event ->
                when (event) {
                    is PressInteraction.Press, is HoverInteraction.Enter, is FocusInteraction.Focus -> active.add(event)
                    is PressInteraction.Release -> active.remove(event.press)
                    is PressInteraction.Cancel -> active.remove(event.press)
                    is FocusInteraction.Unfocus -> active.remove(event.focus)
                    is HoverInteraction.Exit -> active.remove(event.enter)
                    else -> return@collect
                }
                focused = active.any { it is FocusInteraction.Focus }
                val next = RustUi.motion(29, active.any { it is PressInteraction.Press }.bit().toFloat(),
                    active.any { it is HoverInteraction.Enter }.bit().toFloat(), focused.bit().toFloat())
                if (next != target) {
                    target = next
                    motion?.cancel()
                    if (event is PressInteraction.Press) amount = RustUi.motion(30, amount, 0f, next)
                    motion = coroutineScope.launch {
                        playRustMotion(amount, next, 8) { amount = it; invalidateDraw() }
                    }
                }
                invalidateDraw()
            }
        }
    }

    override fun onReset() {
        motion?.cancel()
        motion = null
        active.clear()
        focused = false
        amount = 0f
        target = 0f
    }

    override fun onDetach() = onReset()

    override fun ContentDrawScope.draw() {
        drawContent()
        if (amount <= 0f && !focused) return
        metrics[0] = size.width / density
        metrics[1] = size.height / density
        metrics[2] = amount
        metrics[3] = if (focused) 1f else 0f
        drawIntoCanvas {
            val canvas = it.nativeCanvas
            val saved = canvas.save()
            try {
                canvas.scale(density, density)
                port.canvas = canvas
                RustUi.control(Chrome.Feedback.id, metrics, 0, tint, 0, port)
            } finally {
                port.canvas = null
                canvas.restoreToCount(saved)
            }
        }
    }
}
