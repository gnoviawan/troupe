package dev.usetroupe.android.core.cards.lang

import dev.usetroupe.android.core.cards.CardValue

/** A statement as split from the tokens: `name = …`. */
internal class RawStatement(val id: String, val state: Boolean, val tokens: List<Token>)

/** The statements in [tokens] (spec 1.4). A line that is not `name = …` is skipped. */
internal fun split(tokens: List<Token>): List<RawStatement> {
    val out = ArrayList<RawStatement>()
    var pos = 0
    while (true) {
        while (tokens[pos].kind == Tok.Newline) pos++
        val head = tokens[pos]
        if (head.kind == Tok.Eof) return out
        val named = head.kind == Tok.Ident || head.kind == Tok.Type || head.kind == Tok.State
        if (named) pos++
        if (!named || tokens[pos].kind != Tok.Equals) {
            while (tokens[pos].kind != Tok.Newline && tokens[pos].kind != Tok.Eof) pos++
            continue
        }
        pos++
        val expression = ArrayList<Token>()
        var depth = 0
        var ternary = 0
        while (tokens[pos].kind != Tok.Eof) {
            val token = tokens[pos]
            if (token.kind == Tok.Newline) {
                val end = pos
                while (tokens[pos].kind == Tok.Newline) pos++
                // A `? …` on the next line goes on with this one.
                if (depth <= 0 && ternary <= 0 && tokens[pos].kind != Tok.Question) {
                    pos = end
                    break
                }
                continue
            }
            when (token.kind) {
                Tok.LParen, Tok.LBrack, Tok.LBrace -> depth++
                Tok.RParen, Tok.RBrack, Tok.RBrace -> if (depth > 0) depth--
                Tok.Question -> if (depth == 0) ternary++
                Tok.Colon -> if (depth == 0 && ternary > 0) ternary--
                else -> {}
            }
            expression += token
            pos++
        }
        if (expression.isNotEmpty()) out += RawStatement(head.text, head.kind == Tok.State, expression)
    }
}

/** How deep an expression may nest: brackets, operators, a chain of `.field`s. Deeper text is cut off. */
private const val MAX_NESTING = 64

private const val TERNARY = 1
private const val UNARY = 8
private const val MEMBER = 9

private val EOF = Token(Tok.Eof)

/** The expression in [tokens] (spec 1.5). */
internal fun expression(tokens: List<Token>): Node = ExpressionParser(tokens).expression(0)

private class ExpressionParser(private val tokens: List<Token>) {
    private var pos = 0
    private var depth = 0

    private val current: Token get() = tokens.getOrElse(pos) { EOF }

    private fun advance(): Token = current.also { pos++ }

    private fun eat(kind: Tok) {
        if (current.kind == kind) pos++
    }

    private fun opensCall(): Boolean = tokens.getOrNull(pos + 1)?.kind == Tok.LParen

    private fun binary(kind: Tok): Op? = when (kind) {
        Tok.Plus -> Op.Add
        Tok.Minus -> Op.Sub
        Tok.Star -> Op.Mul
        Tok.Slash -> Op.Div
        Tok.Percent -> Op.Rem
        Tok.EqEq -> Op.Eq
        Tok.NotEq -> Op.Ne
        Tok.Gt -> Op.Gt
        Tok.Lt -> Op.Lt
        Tok.Ge -> Op.Ge
        Tok.Le -> Op.Le
        Tok.And -> Op.And
        Tok.Or -> Op.Or
        else -> null
    }

    private fun infix(): Int = when (val kind = current.kind) {
        Tok.Question -> TERNARY
        Tok.Dot, Tok.LBrack -> MEMBER
        else -> binary(kind)?.precedence ?: 0
    }

    fun expression(least: Int): Node {
        if (depth >= MAX_NESTING) return tooDeep()
        depth++
        var left = prefix()
        var chain = 0
        while (infix() > least) {
            chain++
            if (depth + chain >= MAX_NESTING) {
                left = tooDeep()
                break
            }
            left = postfix(left)
        }
        depth--
        return left
    }

    private fun tooDeep(): Node {
        pos = tokens.size
        return Node.TooDeep
    }

    private fun prefix(): Node {
        val token = current
        return when (token.kind) {
            Tok.LBrack -> list()
            Tok.LBrace -> fields()
            // A built-in needs its `@`. Only Action works without.
            Tok.Type -> if (opensCall() && (!isBuiltin(token.text) || token.text == "Action")) call(func = false) else reference()
            Tok.At -> if (opensCall()) call(func = !isBuiltin(token.text)) else reference()
            Tok.Ident -> reference()
            else -> {
                pos++
                when (token.kind) {
                    Tok.Str -> Node.Str(token.text)
                    Tok.Num -> Node.Num(CardValue.Num(token.number))
                    Tok.True -> Node.Bool(true)
                    Tok.False -> Node.Bool(false)
                    Tok.State -> if (current.kind == Tok.Equals) {
                        pos++
                        Node.Assign(token.text, expression(0))
                    } else {
                        Node.State(token.text)
                    }
                    Tok.Not -> Node.Not(expression(UNARY))
                    Tok.Minus -> Node.Neg(expression(UNARY))
                    Tok.LParen -> expression(0).also { eat(Tok.RParen) }
                    else -> Node.Null
                }
            }
        }
    }

    private fun reference(): Node = Node.Ref(advance().text)

    private fun postfix(left: Node): Node {
        val kind = advance().kind
        val op = binary(kind)
        return when {
            op != null -> Node.Bin(op, left, expression(op.precedence))
            kind == Tok.Question -> {
                val then = expression(0)
                eat(Tok.Colon)
                Node.Cond(left, then, expression(0))
            }
            kind == Tok.Dot -> Node.Member(left, fieldName(advance()))
            else -> {
                val index = expression(0)
                eat(Tok.RBrack)
                Node.Index(left, index)
            }
        }
    }

    private fun fieldName(token: Token): String = when (token.kind) {
        Tok.Ident, Tok.Type, Tok.Str -> token.text
        Tok.Num -> jsNumberText(token.number)
        Tok.State -> token.text.removePrefix("$")
        else -> "?"
    }

    private fun call(func: Boolean): Node {
        val name = advance().text
        eat(Tok.LParen)
        return Node.Call(name, items(Tok.RParen) { expression(0) }, func = func)
    }

    private fun list(): Node {
        pos++
        return Node.Items(items(Tok.RBrack) { expression(0) })
    }

    private fun fields(): Node {
        pos++
        return Node.Fields(
            items(Tok.RBrace) {
                val name = fieldName(advance())
                eat(Tok.Colon)
                Arg(name, expression(0))
            },
        )
    }

    private inline fun <T> items(close: Tok, read: () -> T): List<T> {
        val out = ArrayList<T>()
        while (current.kind != close && current.kind != Tok.Eof) {
            out += read()
            eat(Tok.Comma)
        }
        eat(close)
        return out
    }
}
