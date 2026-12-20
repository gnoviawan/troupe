package dev.usetroupe.android.core.terminal.vt

// The escape sequence dispatch: each CSI and ESC sequence runs the operation xterm.js registers
// for it (`InputHandler`'s constructor).

private const val NONE = 0
private const val SPACE = ' '.code
private const val QUOTE = '\''.code
private const val QUESTION = '?'.code
private const val GREATER = '>'.code
private const val BANG = '!'.code

internal fun Emu.csi(params: Params, intermediates: Int, action: Char) {
    val p = params.firsts()
    val n = maxOf(p[0], 1)
    when (intermediates) {
        NONE -> csiPlain(params, p, n, action)
        SPACE -> when (action) {
            '@' -> shiftColumns(0, n, insert = false)
            'A' -> shiftColumns(0, n, insert = true)
            'q' -> cursorStyle(if (params.isEmpty()) 1 else p[0])
        }
        QUOTE -> when (action) {
            '}' -> shiftColumns(buf().x, n, insert = true)
            '~' -> shiftColumns(buf().x, n, insert = false)
        }
        QUESTION -> when (action) {
            'J' -> eraseInDisplay(p[0])
            'K' -> eraseInLineCommand(p[0])
            'h', 'l' -> {
                for (m in p) decMode(m, action == 'h')
            }
            'n' -> if (p[0] == 6) {
                val b = buf()
                reply("\u001b[?${b.y + 1};${b.x + 1}R")
            }
        }
        GREATER -> if (action == 'c' && p[0] == 0) reply("\u001b[>0;276;0c")
        BANG -> if (action == 'p') softReset()
    }
}

private fun Emu.csiPlain(params: Params, p: IntArray, n: Int, action: Char) {
    when (action) {
        '@' -> {
            restrictCursor(cols - 1)
            val b = buf()
            row(b.y).insertCells(b.x, n, eraseStyle())
        }
        'A' -> cursorUp(n)
        'B' -> cursorDown(n)
        'C', 'a' -> moveCursor(n, 0)
        'D' -> moveCursor(-n, 0)
        'E' -> {
            cursorDown(n)
            buf().x = 0
        }
        'F' -> {
            cursorUp(n)
            buf().x = 0
        }
        'G', '`' -> setCursor(n - 1, buf().y)
        'H', 'f' -> {
            val col = if (p.size >= 2) maxOf(p[1], 1) - 1 else 0
            setCursor(col, n - 1)
        }
        'I' -> {
            val b = buf()
            if (b.x < cols) repeat(n) { b.x = b.nextStop(cols) }
        }
        'Z' -> {
            val b = buf()
            if (b.x < cols) repeat(n) { b.x = b.prevStop(cols) }
        }
        'J' -> eraseInDisplay(p[0])
        'K' -> eraseInLineCommand(p[0])
        'L', 'M' -> {
            restrictCursor(cols - 1)
            val b = buf()
            val y = b.y
            if (y <= b.bottom && y >= b.top) {
                shiftRegion(y, minOf(n, b.bottom - y + 1), action == 'M', eraseStyle())
                buf().x = 0
            }
        }
        'P' -> {
            restrictCursor(cols - 1)
            val b = buf()
            row(b.y).deleteCells(b.x, n, eraseStyle())
        }
        'S' -> {
            val b = buf()
            shiftRegion(b.top, minOf(n, b.bottom - b.top + 1), true, eraseStyle())
        }
        'T', '^' -> {
            val b = buf()
            shiftRegion(b.top, minOf(n, b.bottom - b.top + 1), false, Style.DEFAULT)
        }
        'X' -> {
            restrictCursor(cols - 1)
            val b = buf()
            row(b.y).replaceCells(b.x, b.x + n, eraseStyle())
        }
        'b' -> repeatPreceding(n)
        'c' -> if (p[0] == 0) reply("\u001b[?1;2c")
        'd' -> setCursor(buf().x, n - 1)
        'e' -> moveCursor(0, n)
        'g' -> {
            val b = buf()
            when (p[0]) {
                0 -> if (b.x in b.tabs.indices) b.tabs[b.x] = false
                3 -> b.tabs.fill(false)
            }
        }
        'h', 'l' -> {
            for (m in p) {
                if (m == 4) modes = modes.copy(insert = action == 'h')
            }
        }
        'm' -> sgr(params)
        'n' -> when (p[0]) {
            5 -> reply("\u001b[0n")
            6 -> {
                val b = buf()
                reply("\u001b[${b.y + 1};${b.x + 1}R")
            }
        }
        'r' -> {
            val top = maxOf(p[0], 1)
            var bottom = if (p.size >= 2) p[1] else rows
            if (p.size < 2 || bottom > rows || bottom == 0) bottom = rows
            if (bottom > top) {
                val b = buf()
                b.top = top - 1
                b.bottom = bottom - 1
                setCursor(0, 0)
            }
        }
        's' -> saveCursor()
        'u' -> restoreCursor()
    }
}

private fun Emu.cursorUp(n: Int) {
    val b = buf()
    val toTop = b.y - b.top
    val d = if (toTop >= 0) minOf(toTop, n) else n
    moveCursor(0, -d)
}

private fun Emu.cursorDown(n: Int) {
    val b = buf()
    val toBottom = b.bottom - b.y
    val d = if (toBottom >= 0) minOf(toBottom, n) else n
    moveCursor(0, d)
}

/** `DECSCUSR`. */
private fun Emu.cursorStyle(param: Int) {
    if (param == 0) {
        cursorShape = null
        cursorBlink = null
    } else {
        cursorShape = when (param) {
            1, 2 -> CursorShape.Block
            3, 4 -> CursorShape.Underline
            5, 6 -> CursorShape.Bar
            else -> cursorShape
        }
        cursorBlink = param % 2 == 1
    }
}

/**
 * `scrollLeft`, `scrollRight`, `insertColumns` and `deleteColumns`: every row of the region
 * shifts its cells from [at]. Each clears the rows' wrap flags.
 */
private fun Emu.shiftColumns(at: Int, n: Int, insert: Boolean) {
    val b = buf()
    if (b.y > b.bottom || b.y < b.top) return
    val fill = eraseStyle()
    for (r in b.top..b.bottom) {
        val line = row(r)
        if (insert) line.insertCells(at, n, fill) else line.deleteCells(at, n, fill)
        line.wrapped = false
    }
}

private fun Emu.eraseInLineCommand(kind: Int) {
    restrictCursor(cols)
    val b = buf()
    val x = b.x
    val y = b.y
    when (kind) {
        0 -> eraseInLine(y, x, cols, x == 0)
        1 -> eraseInLine(y, 0, x + 1, false)
        2 -> eraseInLine(y, 0, cols, true)
    }
}

private fun Emu.eraseInDisplay(kind: Int) {
    restrictCursor(cols)
    val b = buf()
    val x = b.x
    val y = b.y
    when (kind) {
        0 -> {
            eraseInLine(y, x, cols, x == 0)
            for (j in y + 1 until rows) resetLine(j)
        }
        1 -> {
            eraseInLine(y, 0, x + 1, true)
            // xterm.js reads this index as absolute, not as a screen row.
            if (x + 1 >= cols) buf().lines.getOrNull(y + 1)?.wrapped = false
            for (j in y - 1 downTo 0) resetLine(j)
        }
        2 -> for (j in rows - 1 downTo 0) resetLine(j)
        3 -> {
            val extra = maxOf(b.lines.size - rows, 0)
            repeat(extra) { b.lines.removeFirst() }
            // xterm.js's `trimStart` counts the lines it lets go, so a position taken in the
            // buffer moves up with the lines that stayed.
            b.dropped += extra
        }
    }
}

/** `REP`: the last printed character again [n] times. */
private fun Emu.repeatPreceding(n: Int) {
    val w = preceding
    if (w == 0) return
    val b = buf()
    val at = b.x - w
    if (at < 0) return
    val text = b.lines[b.base(rows) + b.y].slots.getOrNull(at)?.text ?: ""
    repeat(minOf(n, cols * rows)) {
        forEachCodePoint(text) { this.print(it) }
    }
}

private fun Emu.decMode(mode: Int, on: Boolean) {
    when (mode) {
        1 -> modes = modes.copy(applicationCursorKeys = on)
        2 -> if (on) charsets = Charset.ascii()
        6 -> {
            modes = modes.copy(origin = on)
            setCursor(0, 0)
        }
        7 -> modes = modes.copy(wraparound = on)
        45 -> modes = modes.copy(reverseWraparound = on)
        66 -> modes = modes.copy(applicationKeypad = on)
        9, 1000, 1002, 1003 -> {
            val mouse = when {
                !on -> MouseProtocol.None
                mode == 9 -> MouseProtocol.X10
                mode == 1000 -> MouseProtocol.Vt200
                mode == 1002 -> MouseProtocol.Drag
                else -> MouseProtocol.Any
            }
            modes = modes.copy(mouse = mouse)
        }
        1004 -> modes = modes.copy(sendFocus = on)
        1006 -> modes = modes.copy(mouseEncoding = if (on) MouseEncoding.Sgr else MouseEncoding.Default)
        1016 -> modes = modes.copy(mouseEncoding = if (on) MouseEncoding.SgrPixels else MouseEncoding.Default)
        25 -> cursorHidden = !on
        1048 -> if (on) saveCursor() else restoreCursor()
        47, 1047, 1049 -> if (on) {
            if (mode == 1049) saveCursor()
            activateAlt()
        } else {
            activateNormal()
            if (mode == 1049) restoreCursor()
        }
        2004 -> modes = modes.copy(bracketedPaste = on)
        2026 -> modes = modes.copy(synchronizedOutput = on)
    }
}

/** `DECSTR`. */
private fun Emu.softReset() {
    cursorHidden = false
    pen = Style.DEFAULT
    modes = Modes(mouse = modes.mouse, mouseEncoding = modes.mouseEncoding)
    cursorShape = null
    cursorBlink = null
    charsets = Charset.ascii()
    glevel = 0
    val b = buf()
    b.top = 0
    b.bottom = rows - 1
    b.saved.x = 0
    b.saved.y = b.base(rows)
    b.saved.style = Style.DEFAULT
    b.saved.charsets = Charset.ascii()
    b.saved.glevel = 0
}

internal fun Emu.esc(intermediates: Int, byte: Int) {
    if (intermediates == NONE) {
        when (Char(byte)) {
            '7' -> saveCursor()
            '8' -> restoreCursor()
            'D' -> index()
            'E' -> {
                buf().x = 0
                index()
            }
            'H' -> {
                val b = buf()
                if (b.x in b.tabs.indices) b.tabs[b.x] = true
            }
            'M' -> reverseIndex()
            '=' -> modes = modes.copy(applicationKeypad = true)
            '>' -> modes = modes.copy(applicationKeypad = false)
            'c' -> fullReset()
            'n', '}' -> glevel = 2
            'o', '|' -> glevel = 3
            '~' -> glevel = 1
        }
        return
    }
    when (Char(intermediates)) {
        '%' -> if (byte == '@'.code || byte == 'G'.code) {
            glevel = 0
            charsets[0] = Charset.Ascii
        }
        '(', ')', '*', '+', '-', '.' -> {
            val slot = when (Char(intermediates)) {
                '(' -> 0
                ')', '-' -> 1
                '*', '.' -> 2
                else -> 3
            }
            charsets[slot] = when (byte) {
                '0'.code -> Charset.DecGraphics
                'A'.code -> Charset.Uk
                else -> Charset.Ascii
            }
        }
        '#' -> if (byte == '8'.code) alignmentPattern()
    }
}

/** `DECALN`: the screen fills with `E`. */
private fun Emu.alignmentPattern() {
    val style = pen
    setCursor(0, 0)
    val y = buf().y
    val cell = Cell("E", 1, style)
    for (offset in 0 until rows) {
        val b = buf()
        val line = b.lines.getOrNull(b.base(rows) + y + offset) ?: continue
        line.fill(cell)
        line.wrapped = false
    }
    setCursor(0, 0)
}

/** `charAttributes`. */
private fun Emu.sgr(params: Params) {
    val groups = params.groups()
    if (groups.isEmpty()) {
        pen = Style.DEFAULT
        return
    }
    var i = 0
    while (i < groups.size) {
        val g = groups[i]
        val p = g[0]
        when (p) {
            0 -> pen = Style.DEFAULT
            1 -> setFlag(Flags.BOLD, true)
            2 -> setFlag(Flags.DIM, true)
            3 -> setFlag(Flags.ITALIC, true)
            4 -> pen = underline(pen, if (g.size > 1) g[1] else 1)
            5 -> setFlag(Flags.BLINK, true)
            7 -> setFlag(Flags.INVERSE, true)
            8 -> setFlag(Flags.INVISIBLE, true)
            9 -> setFlag(Flags.STRIKE, true)
            21 -> pen = underline(pen, 2)
            22 -> pen = pen.copy(flags = pen.flags.with(Flags.BOLD, false).with(Flags.DIM, false))
            23 -> setFlag(Flags.ITALIC, false)
            24 -> pen = underline(pen, 0)
            25 -> setFlag(Flags.BLINK, false)
            27 -> setFlag(Flags.INVERSE, false)
            28 -> setFlag(Flags.INVISIBLE, false)
            29 -> setFlag(Flags.STRIKE, false)
            in 30..37 -> pen = pen.copy(fg = Color.Indexed(p - 30))
            39 -> pen = pen.copy(fg = Color.Default)
            in 40..47 -> pen = pen.copy(bg = Color.Indexed(p - 40))
            49 -> pen = pen.copy(bg = Color.Default)
            53 -> setFlag(Flags.OVERLINE, true)
            55 -> setFlag(Flags.OVERLINE, false)
            in 90..97 -> pen = pen.copy(fg = Color.Indexed(p - 90 + 8))
            in 100..107 -> pen = pen.copy(bg = Color.Indexed(p - 100 + 8))
            221 -> setFlag(Flags.BOLD, false)
            222 -> setFlag(Flags.DIM, false)
            38, 48, 58 -> {
                val spec = extractColor(groups, i)
                val color = when (spec.mode) {
                    2 -> Color.Rgb(spec.v0, spec.v1, spec.v2)
                    5 -> Color.Indexed(spec.v0)
                    else -> null
                }
                if (color != null) {
                    when (spec.target) {
                        38 -> pen = pen.copy(fg = color)
                        48 -> pen = pen.copy(bg = color)
                    }
                }
                i += spec.advance
            }
        }
        i++
    }
}

private fun Emu.setFlag(flag: Flags, on: Boolean) {
    pen = pen.copy(flags = pen.flags.with(flag, on))
}

/** `_processUnderline`: 0 turns it off, an unknown style reads as single. */
private fun underline(pen: Style, style0: Int): Style {
    val style = if (style0 !in 0..5) 1 else style0
    val shape = when (style) {
        2 -> Underline.Double
        3 -> Underline.Curly
        4 -> Underline.Dotted
        5 -> Underline.Dashed
        else -> Underline.Single
    }
    return pen.copy(underline = shape, flags = pen.flags.with(Flags.UNDERLINE, style != 0))
}

/** A colour `_extractColor` read: the target (38, 48 or 58), the mode, its values (an index or r, g, b) and how many more parameters it took. */
private class ColorSpec(val target: Int, val mode: Int, val v0: Int, val v1: Int, val v2: Int, val advance: Int)

/** `_extractColor`: reads `38;5;n`, `38;2;r;g;b` and their colon forms from parameter [pos]. */
private fun extractColor(groups: List<IntArray>, pos: Int): ColorSpec {
    val accu = intArrayOf(0, 0, -1, 0, 0, 0)
    var cspace = 0
    var advance = 0
    while (true) {
        val g = groups[pos + advance]
        accu[advance + cspace] = g[0]
        if (g.size > 1) {
            var k = 0
            while (true) {
                if (accu[1] == 5) cspace = 1
                val at = advance + k + 1 + cspace
                if (at < accu.size) accu[at] = g[k + 1]
                k++
                if (!(k < g.size - 1 && k + advance + 1 + cspace < accu.size)) break
            }
            break
        }
        if ((accu[1] == 5 && advance + cspace >= 2) || (accu[1] == 2 && advance + cspace >= 5)) break
        if (accu[1] != 0) cspace = 1
        advance++
        if (!(advance + pos < groups.size && advance + cspace < accu.size)) break
    }
    for (j in 2 until accu.size) {
        if (accu[j] == -1) accu[j] = 0
    }
    val v0 = accu[3] and 0xFF
    return if (accu[1] == 5) {
        ColorSpec(accu[0], accu[1], v0, 0, 0, advance)
    } else {
        ColorSpec(accu[0], accu[1], v0, accu[4] and 0xFF, accu[5] and 0xFF, advance)
    }
}
