package dev.usetroupe.android.feature.chat.transcript.highlight

internal enum class LexKind { Code, Json, Yaml, Toml, Css, Markup, Diff, Markdown }

/** How the generic lexer reads one language. */
internal class LangSpec(
    val kind: LexKind,
    val keywords: Set<String> = emptySet(),
    val constants: Set<String> = emptySet(),
    val lineComments: List<String> = emptyList(),
    val blockComment: Pair<String, String>? = null,
    /** Single-line string delimiters. */
    val quotes: String = "\"'",
    /** Delimiters of strings that may span lines (JS template literals, Go raw strings). */
    val multilineQuotes: String = "",
    /** `"""` strings (and `'''` when [quotes] has `'` and [charLiterals] is off). */
    val tripleQuotes: Boolean = false,
    /** `'` starts a char literal (`'a'`, `'\n'`); anything else after `'` is plain (Rust lifetimes). */
    val charLiterals: Boolean = false,
    /** A capitalized identifier is a type. */
    val typeCaps: Boolean = true,
    /** `$` is an identifier character (JS). */
    val dollarIdent: Boolean = false,
    /** `$NAME` and `${...}` are variables (shell). */
    val shellVars: Boolean = false,
    /** `name!(` is a call (Rust macros). */
    val macroBang: Boolean = false,
    /** `#word` at a line start is a keyword (C preprocessor). */
    val preprocessor: Boolean = false,
    /** `${...}` inside a template literal stays unhighlighted. */
    val templateInterpolation: Boolean = false,
    val caseInsensitive: Boolean = false,
)

internal object Languages {
    private fun words(s: String): Set<String> = s.trim().split(Regex("\\s+")).toSet()

    private val C_COMMENTS = listOf("//")
    private val C_BLOCK = "/*" to "*/"

    private val TS = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            break case catch class const continue debugger default delete do else enum export extends
            finally for from function if implements import in instanceof interface let new of package
            private protected public return static super switch this throw try typeof var void while with
            yield async await as type declare namespace module readonly abstract keyof infer is satisfies
            string number boolean any unknown never object symbol bigint
            """,
        ),
        constants = words("true false null undefined NaN Infinity"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        multilineQuotes = "`",
        dollarIdent = true,
        templateInterpolation = true,
    )

    private val KOTLIN = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            package import class interface fun val var object companion data sealed enum annotation open
            override private protected public internal abstract final if else when for while do return
            break continue throw try catch finally in is as typealias by init constructor this super
            suspend inline reified crossinline noinline lateinit const operator infix tailrec vararg out
            where expect actual value
            """,
        ),
        constants = words("true false null"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        tripleQuotes = true,
        charLiterals = true,
    )

    private val JAVA = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            abstract assert boolean break byte case catch char class const continue default do double else
            enum extends final finally float for goto if implements import instanceof int interface long
            native new package private protected public return short static strictfp super switch
            synchronized this throw throws transient try void volatile while var record yield sealed permits
            """,
        ),
        constants = words("true false null"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        tripleQuotes = true,
        charLiterals = true,
    )

    private val SWIFT = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            associatedtype class deinit enum extension fileprivate func import init inout internal let open
            operator private protocol public rethrows static struct subscript typealias var break case
            continue default defer do else fallthrough for guard if in repeat return switch where while as
            catch is super self Self throw throws try async await some any final override mutating lazy weak
            """,
        ),
        constants = words("true false nil"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"",
        tripleQuotes = true,
    )

    private val RUST = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            as async await break const continue crate dyn else enum extern fn for if impl in let loop match
            mod move mut pub ref return self Self static struct super trait type unsafe use where while
            i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str
            """,
        ),
        constants = words("true false"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        charLiterals = true,
        macroBang = true,
    )

    private val GO = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            break case chan const continue default defer else fallthrough for func go goto if import
            interface map package range return select struct switch type var string int int8 int16 int32
            int64 uint uint8 uint16 uint32 uint64 uintptr float32 float64 bool byte rune error any
            """,
        ),
        constants = words("true false nil iota"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        multilineQuotes = "`",
        charLiterals = true,
    )

    private val C_FAMILY = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            auto break case char const continue default do double else enum extern float for goto if inline
            int long register return short signed sizeof static struct switch typedef union unsigned void
            volatile while class namespace template typename public private protected virtual override new
            delete this using try catch throw bool constexpr noexcept static_cast dynamic_cast
            reinterpret_cast const_cast friend operator explicit mutable var string object async await
            foreach in is as base readonly sealed internal
            """,
        ),
        constants = words("true false null nullptr NULL"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"'",
        charLiterals = true,
        preprocessor = true,
    )

    private val PYTHON = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            and as assert async await break class continue def del elif else except finally for from global
            if import in is lambda nonlocal not or pass raise return try while with yield match case self
            """,
        ),
        constants = words("True False None"),
        lineComments = listOf("#"),
        quotes = "\"'",
        tripleQuotes = true,
    )

    private val RUBY = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            alias and begin break case class def do else elsif end ensure for if in module next not or redo
            rescue retry return self super then undef unless until when while yield require
            """,
        ),
        constants = words("true false nil"),
        lineComments = listOf("#"),
        quotes = "\"'",
    )

    private val SHELL = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            if then else elif fi case esac for while until do done in function return local export readonly
            declare unset shift exit break continue select time source alias
            """,
        ),
        constants = words("true false"),
        lineComments = listOf("#"),
        quotes = "\"'",
        typeCaps = false,
        shellVars = true,
    )

    private val SQL = LangSpec(
        kind = LexKind.Code,
        keywords = words(
            """
            select from where insert into values update set delete create table drop alter add column index
            primary key foreign references join inner left right outer full on as and or not is in like
            between order by group having limit offset distinct union all case when then else end exists
            default unique constraint view with returning begin commit rollback transaction if int integer
            varchar text boolean date timestamp serial bigint asc desc
            """,
        ),
        constants = words("true false null"),
        lineComments = listOf("--"),
        blockComment = C_BLOCK,
        quotes = "'\"",
        typeCaps = false,
        caseInsensitive = true,
    )

    val JSON = LangSpec(
        kind = LexKind.Json,
        constants = words("true false null"),
        lineComments = C_COMMENTS,
        blockComment = C_BLOCK,
        quotes = "\"",
        typeCaps = false,
    )

    /** Scalar values inside YAML and TOML lines. */
    val VALUE = LangSpec(
        kind = LexKind.Code,
        constants = words("true false null yes no on off ~ True False Null"),
        lineComments = listOf("#"),
        quotes = "\"'",
        typeCaps = false,
    )

    private val YAML = LangSpec(kind = LexKind.Yaml, typeCaps = false)
    private val TOML = LangSpec(kind = LexKind.Toml, typeCaps = false)
    private val CSS = LangSpec(kind = LexKind.Css, blockComment = C_BLOCK, typeCaps = false)
    private val MARKUP = LangSpec(kind = LexKind.Markup, typeCaps = false)
    private val DIFF = LangSpec(kind = LexKind.Diff, typeCaps = false)
    private val MARKDOWN = LangSpec(kind = LexKind.Markdown, typeCaps = false)

    private val BY_NAME: Map<String, LangSpec> = buildMap {
        for (n in listOf("ts", "typescript", "tsx", "js", "javascript", "jsx", "mjs", "cjs", "mts", "cts")) put(n, TS)
        for (n in listOf("kotlin", "kt", "kts")) put(n, KOTLIN)
        put("java", JAVA)
        put("swift", SWIFT)
        for (n in listOf("rust", "rs")) put(n, RUST)
        for (n in listOf("go", "golang")) put(n, GO)
        for (n in listOf("c", "cpp", "c++", "h", "hpp", "cc", "cs", "csharp", "objc")) put(n, C_FAMILY)
        for (n in listOf("python", "py")) put(n, PYTHON)
        for (n in listOf("ruby", "rb")) put(n, RUBY)
        for (n in listOf("bash", "sh", "shell", "zsh", "console", "shellscript", "fish")) put(n, SHELL)
        put("sql", SQL)
        for (n in listOf("json", "jsonc", "json5")) put(n, JSON)
        for (n in listOf("yaml", "yml")) put(n, YAML)
        put("toml", TOML)
        for (n in listOf("css", "scss", "less")) put(n, CSS)
        for (n in listOf("html", "xml", "svg", "vue", "svelte", "xhtml")) put(n, MARKUP)
        for (n in listOf("diff", "patch")) put(n, DIFF)
        for (n in listOf("markdown", "md")) put(n, MARKDOWN)
    }

    fun forName(name: String): LangSpec? = BY_NAME[name]
}
