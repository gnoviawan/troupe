package dev.usetroupe.android.core.design

import kotlinx.cinterop.readValue
import platform.CoreGraphics.CGRectZero
import platform.QuartzCore.CALayer
import platform.QuartzCore.CATransaction
import platform.UIKit.UIView

/** A view that is all [picture]: what a camera sees, or a video. */
class LayerView(private val picture: CALayer) : UIView(frame = CGRectZero.readValue()) {
    init {
        layer.addSublayer(picture)
    }

    override fun layoutSubviews() {
        super.layoutSubviews()
        // A layer moves to its new size by itself, a quarter of a second behind the page.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.setFrame(bounds)
        CATransaction.commit()
    }
}
