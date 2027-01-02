package dev.usetroupe.android.core.terminal.vt

// A port of the `vte` 0.15 crate (std feature) that Rust's `troupe-term` parses with: Paul
// Williams' DEC ANSI state machine with UTF-8 in the ground state.

internal const val MAX_PARAMS = 32
private const val MAX_INTERMEDIATES = 2
private const val MAX_OSC_PARAMS = 16
private const val REPLACEMENT = 0xFFFD

/**
 * What the parser found. `intermediates` packs the collected intermediate bytes into one Int:
 * 0 for none, the byte for one, `(first shl 8) or second` for two. Intermediates are 0x20 to
 * 0x3F, so the three shapes never collide.
 */
internal interface Perform {
    fun print(c: Int)

    fun execute(byte: Int)

    fun hook(params: Params, intermediates: Int, ignore: Boolean, action: Char) {}

    fun put(byte: Int) {}

    fun unhook() {}

    fun oscDispatch(params: List<ByteArray>, bellTerminated: Boolean) {}

    fun csiDispatch(params: Params, intermediates: Int, ignore: Boolean, action: Char) {}

    fun escDispatch(intermediates: Int, ignore: Boolean, byte: Int) {}
}

/** CSI and DCS parameters: up to [MAX_PARAMS] values, `:`-separated subparameters grouped with their parameter. */
internal class Params {
    private val subparams = IntArray(MAX_PARAMS)
    private val values = IntArray(MAX_PARAMS)
    private var currentSubparams = 0
    var size = 0
        private set

    fun isEmpty(): Boolean = size == 0

    fun isFull(): Boolean = size == MAX_PARAMS

    fun clear() {
        currentSubparams = 0
        size = 0
    }

    fun push(item: Int) {
        subparams[size - currentSubparams] = currentSubparams + 1
        values[size] = item
        currentSubparams = 0
        size++
    }

    fun extend(item: Int) {
        subparams[size - currentSubparams] = currentSubparams + 1
        values[size] = item
        currentSubparams++
        size++
    }

    /** Each parameter with its subparameters. */
    fun groups(): List<IntArray> {
        val out = ArrayList<IntArray>()
        var i = 0
        while (i < size) {
            val n = subparams[i]
            out.add(values.copyOfRange(i, i + n))
            i += n
        }
        return out
    }

    /** The first value of each parameter, at least one. */
    fun firsts(): IntArray {
        if (size == 0) return intArrayOf(0)
        var count = 0
        var i = 0
        while (i < size) {
            count++
            i += subparams[i]
        }
        val out = IntArray(count)
        i = 0
        for (k in 0 until count) {
            out[k] = values[i]
            i += subparams[i]
        }
        return out
    }
}

private enum class State {
    CsiEntry,
    CsiIgnore,
    CsiIntermediate,
    CsiParam,
    DcsEntry,
    DcsIgnore,
    DcsIntermediate,
    DcsParam,
    DcsPassthrough,
    Escape,
    EscapeIntermediate,
    OscString,
    SosPmApcString,
    Ground,
}

internal class Parser {
    private var state = State.Ground
    private val intermediates = IntArray(MAX_INTERMEDIATES)
    private var intermediateIdx = 0
    private val params = Params()
    private var param = 0
    private var oscRaw = ByteArray(64)
    private var oscLen = 0
    private val oscParams = IntArray(MAX_OSC_PARAMS * 2)
    private var oscNumParams = 0
    private var ignoring = false
    private val partialUtf8 = ByteArray(4)
    private var partialUtf8Len = 0

    /** The code point [decodeUtf8] read last. */
    private var decoded = 0

    /** Runs [bytes] through the state machine. A sequence or UTF-8 character split across calls continues. */
    fun advance(performer: Perform, bytes: ByteArray) {
        var i = 0
        if (partialUtf8Len != 0) i += advancePartialUtf8(performer, bytes)
        while (i < bytes.size) {
            if (state == State.Ground) {
                i += advanceGround(performer, bytes, i)
            } else {
                changeState(performer, bytes[i].toInt() and 0xFF)
                i++
            }
        }
    }

    private fun intermediatesCode(): Int = when (intermediateIdx) {
        0 -> 0
        1 -> intermediates[0]
        else -> (intermediates[0] shl 8) or intermediates[1]
    }

    private fun changeState(p: Perform, byte: Int) {
        when (state) {
            State.CsiEntry -> csiEntry(p, byte)
            State.CsiIgnore -> csiIgnore(p, byte)
            State.CsiIntermediate -> csiIntermediate(p, byte)
            State.CsiParam -> csiParam(p, byte)
            State.DcsEntry -> dcsEntry(p, byte)
            State.DcsIgnore -> anywhere(p, byte)
            State.DcsIntermediate -> dcsIntermediate(p, byte)
            State.DcsParam -> dcsParam(p, byte)
            State.DcsPassthrough -> dcsPassthrough(p, byte)
            State.Escape -> esc(p, byte)
            State.EscapeIntermediate -> escIntermediate(p, byte)
            State.OscString -> oscString(p, byte)
            State.SosPmApcString -> anywhere(p, byte)
            State.Ground -> error("the ground state is not byte-driven")
        }
    }

    /** The C0 controls a CSI or ESC sequence runs as it goes: all but CAN, SUB and ESC. */
    private fun isExecutable(byte: Int): Boolean =
        byte in 0x00..0x17 || byte == 0x19 || byte in 0x1C..0x1F

    private fun csiEntry(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x2F -> {
                collect(byte)
                state = State.CsiIntermediate
            }
            byte in 0x30..0x39 -> {
                paramNext(byte)
                state = State.CsiParam
            }
            byte == 0x3A -> {
                subparam()
                state = State.CsiParam
            }
            byte == 0x3B -> {
                nextParam()
                state = State.CsiParam
            }
            byte in 0x3C..0x3F -> {
                collect(byte)
                state = State.CsiParam
            }
            byte in 0x40..0x7E -> csiDispatch(p, byte)
            else -> anywhere(p, byte)
        }
    }

    private fun csiIgnore(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x3F -> Unit
            byte in 0x40..0x7E -> state = State.Ground
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun csiIntermediate(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x2F -> collect(byte)
            byte in 0x30..0x3F -> state = State.CsiIgnore
            byte in 0x40..0x7E -> csiDispatch(p, byte)
            else -> anywhere(p, byte)
        }
    }

    private fun csiParam(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x2F -> {
                collect(byte)
                state = State.CsiIntermediate
            }
            byte in 0x30..0x39 -> paramNext(byte)
            byte == 0x3A -> subparam()
            byte == 0x3B -> nextParam()
            byte in 0x3C..0x3F -> state = State.CsiIgnore
            byte in 0x40..0x7E -> csiDispatch(p, byte)
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun dcsEntry(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> Unit
            byte in 0x20..0x2F -> {
                collect(byte)
                state = State.DcsIntermediate
            }
            byte in 0x30..0x39 -> {
                paramNext(byte)
                state = State.DcsParam
            }
            byte == 0x3A -> {
                subparam()
                state = State.DcsParam
            }
            byte == 0x3B -> {
                nextParam()
                state = State.DcsParam
            }
            byte in 0x3C..0x3F -> {
                collect(byte)
                state = State.DcsParam
            }
            byte in 0x40..0x7E -> hook(p, byte)
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun dcsIntermediate(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> Unit
            byte in 0x20..0x2F -> collect(byte)
            byte in 0x30..0x3F -> state = State.DcsIgnore
            byte in 0x40..0x7E -> hook(p, byte)
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun dcsParam(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> Unit
            byte in 0x20..0x2F -> {
                collect(byte)
                state = State.DcsIntermediate
            }
            byte in 0x30..0x39 -> paramNext(byte)
            byte == 0x3A -> subparam()
            byte == 0x3B -> nextParam()
            byte in 0x3C..0x3F -> state = State.DcsIgnore
            byte in 0x40..0x7E -> hook(p, byte)
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun dcsPassthrough(p: Perform, byte: Int) {
        when {
            byte in 0x00..0x17 || byte == 0x19 || byte in 0x1C..0x7E -> p.put(byte)
            byte == 0x18 || byte == 0x1A -> {
                p.unhook()
                p.execute(byte)
                state = State.Ground
            }
            byte == 0x1B -> {
                p.unhook()
                resetParams()
                state = State.Escape
            }
            byte == 0x9C -> {
                p.unhook()
                state = State.Ground
            }
            else -> Unit
        }
    }

    private fun esc(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x2F -> {
                collect(byte)
                state = State.EscapeIntermediate
            }
            byte == 0x50 -> {
                resetParams()
                state = State.DcsEntry
            }
            byte == 0x58 || byte == 0x5E || byte == 0x5F -> state = State.SosPmApcString
            byte == 0x5B -> {
                resetParams()
                state = State.CsiEntry
            }
            byte == 0x5D -> {
                oscLen = 0
                oscNumParams = 0
                state = State.OscString
            }
            byte in 0x30..0x7E -> {
                p.escDispatch(intermediatesCode(), ignoring, byte)
                state = State.Ground
            }
            byte == 0x18 || byte == 0x1A -> {
                p.execute(byte)
                state = State.Ground
            }
            else -> Unit
        }
    }

    private fun escIntermediate(p: Perform, byte: Int) {
        when {
            isExecutable(byte) -> p.execute(byte)
            byte in 0x20..0x2F -> collect(byte)
            byte in 0x30..0x7E -> {
                p.escDispatch(intermediatesCode(), ignoring, byte)
                state = State.Ground
            }
            byte == 0x7F -> Unit
            else -> anywhere(p, byte)
        }
    }

    private fun oscString(p: Perform, byte: Int) {
        when {
            byte in 0x00..0x06 || byte in 0x08..0x17 || byte == 0x19 || byte in 0x1C..0x1F -> Unit
            byte == 0x07 -> {
                oscEnd(p, byte)
                state = State.Ground
            }
            byte == 0x18 || byte == 0x1A -> {
                oscEnd(p, byte)
                p.execute(byte)
                state = State.Ground
            }
            byte == 0x1B -> {
                oscEnd(p, byte)
                resetParams()
                state = State.Escape
            }
            byte == 0x3B -> oscPutParam()
            else -> oscPut(byte)
        }
    }

    private fun anywhere(p: Perform, byte: Int) {
        when (byte) {
            0x18, 0x1A -> {
                p.execute(byte)
                state = State.Ground
            }
            0x1B -> {
                resetParams()
                state = State.Escape
            }
        }
    }

    private fun csiDispatch(p: Perform, byte: Int) {
        if (params.isFull()) ignoring = true else params.push(param)
        p.csiDispatch(params, intermediatesCode(), ignoring, Char(byte))
        state = State.Ground
    }

    private fun hook(p: Perform, byte: Int) {
        if (params.isFull()) ignoring = true else params.push(param)
        p.hook(params, intermediatesCode(), ignoring, Char(byte))
        state = State.DcsPassthrough
    }

    private fun collect(byte: Int) {
        if (intermediateIdx == MAX_INTERMEDIATES) {
            ignoring = true
        } else {
            intermediates[intermediateIdx] = byte
            intermediateIdx++
        }
    }

    private fun subparam() {
        if (params.isFull()) {
            ignoring = true
        } else {
            params.extend(param)
            param = 0
        }
    }

    private fun nextParam() {
        if (params.isFull()) {
            ignoring = true
        } else {
            params.push(param)
            param = 0
        }
    }

    /** A digit; the value saturates at 65535 like vte's `u16`. */
    private fun paramNext(byte: Int) {
        if (params.isFull()) {
            ignoring = true
        } else {
            param = minOf(param * 10 + (byte - '0'.code), 0xFFFF)
        }
    }

    private fun oscPutParam() {
        val idx = oscLen
        val n = oscNumParams
        when (n) {
            0 -> {
                oscParams[0] = 0
                oscParams[1] = idx
            }
            MAX_OSC_PARAMS -> return
            else -> {
                oscParams[2 * n] = oscParams[2 * (n - 1) + 1]
                oscParams[2 * n + 1] = idx
            }
        }
        oscNumParams++
    }

    private fun oscPut(byte: Int) {
        if (oscLen == oscRaw.size) oscRaw = oscRaw.copyOf(oscRaw.size * 2)
        oscRaw[oscLen++] = byte.toByte()
    }

    private fun oscEnd(p: Perform, byte: Int) {
        oscPutParam()
        val slices = List(oscNumParams) { i -> oscRaw.copyOfRange(oscParams[2 * i], oscParams[2 * i + 1]) }
        p.oscDispatch(slices, byte == 0x07)
        oscLen = 0
        oscNumParams = 0
    }

    private fun resetParams() {
        intermediateIdx = 0
        ignoring = false
        param = 0
        params.clear()
    }

    private fun groundDispatch(p: Perform, c: Int) {
        if (c <= 0x1F || c in 0x80..0x9F) p.execute(c) else p.print(c)
    }

    /**
     * vte's `advance_ground`: the text up to the next ESC, decoded as UTF-8. An invalid sequence
     * prints U+FFFD (a stray C1 byte runs as a control); a character the input ends inside waits
     * in [partialUtf8] for the next call. Returns how many bytes it used.
     */
    private fun advanceGround(p: Perform, bytes: ByteArray, start: Int): Int {
        val end = bytes.size
        var plain = start
        while (plain < end && bytes[plain].toInt() != 0x1B) plain++
        if (plain == start) {
            state = State.Escape
            resetParams()
            return 1
        }
        var i = start
        while (i < plain) {
            val b = bytes[i].toInt() and 0xFF
            if (b < 0x80) {
                groundDispatch(p, b)
                i++
                continue
            }
            val r = decodeUtf8(bytes, i, plain)
            when {
                r > 0 -> {
                    groundDispatch(p, decoded)
                    i += r
                }
                r < 0 -> {
                    if (r == -1 && b <= 0x9F) p.execute(b) else p.print(REPLACEMENT)
                    return i - r - start
                }
                plain < end -> {
                    p.print(REPLACEMENT)
                    state = State.Escape
                    resetParams()
                    return plain + 1 - start
                }
                else -> {
                    val extra = end - i
                    bytes.copyInto(partialUtf8, partialUtf8Len, i, end)
                    partialUtf8Len += extra
                    return end - start
                }
            }
        }
        var processed = plain - start
        if (plain < end) {
            state = State.Escape
            resetParams()
            processed++
        }
        return processed
    }

    /** vte's `advance_partial_utf8`: completes the character the last call ended inside. */
    private fun advancePartialUtf8(p: Perform, bytes: ByteArray): Int {
        val old = partialUtf8Len
        val toCopy = minOf(bytes.size, partialUtf8.size - old)
        bytes.copyInto(partialUtf8, old, 0, toCopy)
        partialUtf8Len += toCopy
        val len = partialUtf8Len
        val first = decodeUtf8(partialUtf8, 0, len)
        if (first > 0) {
            val c = decoded
            var valid = first
            while (valid < len) {
                val r = decodeUtf8(partialUtf8, valid, len)
                if (r <= 0) break
                valid += r
            }
            p.print(c)
            partialUtf8Len = 0
            // Rust's `str::from_utf8` of the whole buffer: valid throughout uses only the first
            // character, otherwise everything up to the first error counts as used.
            return (if (valid == len) first else valid) - old
        }
        if (first < 0) {
            p.print(REPLACEMENT)
            partialUtf8Len = 0
            return -first - old
        }
        return toCopy
    }

    /**
     * One character of `bytes[i until end]` by Rust's `str::from_utf8` rules: its length with the
     * code point in [decoded], `-n` for an invalid sequence whose `error_len` is n, or 0 when the
     * input ends inside the character.
     */
    private fun decodeUtf8(bytes: ByteArray, i: Int, end: Int): Int {
        val b0 = bytes[i].toInt() and 0xFF
        if (b0 < 0x80) {
            decoded = b0
            return 1
        }
        val width = when (b0) {
            in 0xC2..0xDF -> 2
            in 0xE0..0xEF -> 3
            in 0xF0..0xF4 -> 4
            else -> return -1
        }
        if (i + 1 >= end) return 0
        val b1 = bytes[i + 1].toInt() and 0xFF
        val secondOk = when (width) {
            2 -> b1 in 0x80..0xBF
            3 -> when (b0) {
                0xE0 -> b1 in 0xA0..0xBF
                0xED -> b1 in 0x80..0x9F
                else -> b1 in 0x80..0xBF
            }
            else -> when (b0) {
                0xF0 -> b1 in 0x90..0xBF
                0xF4 -> b1 in 0x80..0x8F
                else -> b1 in 0x80..0xBF
            }
        }
        if (!secondOk) return -1
        if (width == 2) {
            decoded = ((b0 and 0x1F) shl 6) or (b1 and 0x3F)
            return 2
        }
        if (i + 2 >= end) return 0
        val b2 = bytes[i + 2].toInt() and 0xFF
        if (b2 !in 0x80..0xBF) return -2
        if (width == 3) {
            decoded = ((b0 and 0x0F) shl 12) or ((b1 and 0x3F) shl 6) or (b2 and 0x3F)
            return 3
        }
        if (i + 3 >= end) return 0
        val b3 = bytes[i + 3].toInt() and 0xFF
        if (b3 !in 0x80..0xBF) return -3
        decoded = ((b0 and 0x07) shl 18) or ((b1 and 0x3F) shl 12) or ((b2 and 0x3F) shl 6) or (b3 and 0x3F)
        return 4
    }
}
