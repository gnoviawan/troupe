# `:core:cards`

The engine for the cards an agent writes in a reply, as an OpenUI Lang program in an `openui` fence. It reads the program, works it out with what the reader entered, and says what to draw and what to ask of the app. It draws nothing itself. Common Kotlin for Android and iOS: no Compose, no Android types, no coroutines, no callbacks.

It is a port of the engine the desktop app uses (`apps/rune/vendor/openui-lang` and `apps/rune/crates/ui/src/markdown/cards` on `dev`), and it is held to that one by the same recorded results.

## Draw a card

```kotlin
// A function of the text, the card's key and the reader's view. Open it again when one changes.
val page = CardPage.open(program, card = key, view = view, whole = !streaming)

val root = page.root
if (root == null) showAsCode(program) else draw(page, root, place = "0")
if (page.whole && page.broken) note("Part of this card could not be drawn.")
```

- `program` is the text inside the fence. Any text gives a page. One with no `root` stays a code block once the reply is `whole`.
- `card` names the card: the message and the fence in it. The app keeps one `CardView` per card.
- Opening can take some milliseconds. Do it off the main thread, and keep the old page on screen until the new one is there.
- `page.list` says which list the program is written in. `Card`, `Button` and others are on both lists and draw differently.
- A prop is a `CardValue`. `element["title"]` reads it and `words()` gives its text. A flag or a bound prop is read with `page.flag(element, "open")` and `page.value(element, "open")`.
- A program can hold 50,000 components. Put a limit on what one card draws. The desktop app draws 1,500 components, nested 24 deep.

## Let the reader use it

Every change gives a new `CardView`. Store it under the card's key and open the page again.

```kotlin
// A tab strip. `widget` holds while the reply still grows around it.
val widget = page.widget(element, place)
val open = view.pick(widget, default = 0)
onView(view.apply(CardEdit.Open(widget, item = 2)))

// A control. Its value is in the program's `$name` or on its own, and `field` knows which.
val field = page.field(element, prop = "value", place = place, form = formWidget)
val words = view.words(field.slot, field.value)
onView(view.apply(CardEdit.Type(field.slot, "Oslo")))

// A button. `run` is null when it can do nothing here now, so draw it disabled.
val run = page.run(element, label = "Book", plainSends = true)
val (next, asks) = view.press(run, form = CardForm(formWidget, fields))
```

`asks` are the things only the app can do, in order: send a message, open a link, copy text, call a tool. A form with a wrong field sends nothing; the next page's fields say why in `problem`.

`view.tick(now)` moves countdowns and hides notices. Call it at `next`, and stop when that is null.

## Call the project's tools

The card never calls a tool. It says which, and takes the answer.

```kotlin
for (call in page.needed) {                       // the reads it needs, each time it is opened
    val reply = when {
        !tools.changesNothing(call.tool) -> CardReply.Asks
        else -> tools.call(call)                  // CardReply.Done or CardReply.Failed
    }
    onOutcome(view.answer(call, reply))
}
```

- The same call can be in `needed` on every open until it is answered. The app keeps track of what is out.
- A press gives `CardAsk.Call`. Unless it is `allowed`, call the tool only when it changes nothing, and answer `CardReply.Asks` for one that may.
- `view.held` lists what to show under the card: a call that waits for the reader, was declined or failed. `call.argsToRead()` is what they check. Offer "Allow" only when it is `whole`, and hand their word to `view.decide(call, allow)`.
- Always store the view of the outcome, also when it asks for nothing.

## Where the results come from

The files below are copies from `dev` at `00572f103df78b06e9e9ab854ea106cd3d4bda28`. Never edit one here: change it there, copy it again, and make the tests pass.

| Here | There |
| --- | --- |
| `lists/library.json`, `lists/tool.json` | `apps/rune/crates/ui/src/markdown/cards/` |
| `fixtures/functions/cases.json` | `apps/rune/crates/ui/src/markdown/cards/functions/` |
| `fixtures/openui-1.0` | the language's published fixtures, with their licence and commit in the folder |

`git show origin/dev:apps/rune/crates/ui/src/markdown/cards/tool.json | cmp - lists/tool.json` tells whether a copy is behind.

The build writes the two lists into the code, because an iOS library has no resource files. The common tests read `fixtures/` on the JVM and on the iOS simulator, and check how many results they compared.

Of the published fixtures these are not run, because a card never does what they record:

- The five in `editing/`: they merge a patch into a kept program, and a card is always the whole text.
- The write-back half of `grammar/010`: a card is never written out again.
- `streaming/` runs with its pieces put together. A card is read anew at each length, which `HostileProgramTest` does with a sample.
- `formState` in `interactions.json`: a card keeps a field by its place and writes it into the message.

## Limits

An agent's text never throws, hangs or overflows the stack: the tests open hostile programs on a thread with 512 KB, the least a thread has on iOS, and there a debug build needs the most. The deepest known sample nests about 50 levels. What passes a limit is left out, and `page.problems` says so.

| What | Limit |
| --- | --- |
| Program | 64 KB |
| Nesting of the program, names followed | 100 levels |
| Nesting of a value | 64 levels |
| Components after names are put in | 200,000 |
| Steps of one evaluation | 1,000,000 |
| One value | 1,000,000 parts, or 1,000,000 characters |
| Items a function makes | 10,000 |

## Changes to the API

Since the first commit:

- `CardPage.run` takes the pressed `item` of a list, which goes with what the action sends.
- `CardView.decide` no longer takes a `world`.
