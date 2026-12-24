# Tool cards

The components for a card the reader works with: a calculator, a planner, a quiz, a checklist, a how-to with drawings. The root is `Col`.

## Layout

- `Col(children: Node[], gap?: number, align?: "start" | "center" | "end" | "stretch")` Vertical layout. Without gap it spaces blocks like an article.
- `Row(children: Node[], gap?: number, align?: "start" | "center" | "end" | "stretch", justify?: "start" | "center" | "end" | "between", wrap?: boolean)` Horizontal layout; items are vertically centered.
- `Box(children?: Node[], direction?: "row" | "col", gap?: number, padding?: number, background?: Color, radius?: Radius, border?: boolean, width?: Length, height?: Length, flex?: number, align?: "start" | "center" | "end" | "stretch", justify?: "start" | "center" | "end" | "between", wrap?: boolean)` Flex container, a column by default. radius also clips the content.
- `Grid(children: Node[], columns?: number, minChildWidth?: number, gap?: number)` Equal columns, 1 to 12 (default 2). With minChildWidth (px), columns drop on narrow screens.
- `Card(children: Node[], variant?: "outline" | "soft", gap?: number, padding?: number)` Panel with a border; soft is a filled panel for summaries.
- `Carousel(children: Node[], itemWidth?: number, gap?: number)` Horizontal row that scrolls and snaps, each child an item itemWidth px wide (default 240): photos, cards, options, days.
- `Popover(trigger: string | Node[], content: string | Node[])` Shows content in a small panel when the trigger is clicked: a definition, a source, details behind an Icon("info", "sm"). The trigger is text or an Icon, never a Button: it is a button already.
- `Divider()` A thin horizontal rule between blocks.
- `Spacer()` Fills the free space in a Row.

- gap and padding count 4px steps. Length is px or a CSS length like "50%". Radius is "sm", "md", "lg", "xl", "full" or px.
- Color is "ink", "muted", "faint", "surface", "info", "success", "warning", "danger", "purple", "pink", "chart1" to "chart6", or a CSS color. As a background, status colors are soft tints.

## Text

- `Title(text: string, size?: "sm" | "md" | "lg" | "xl" | "2xl" | "3xl", color?: Color)` Heading; md for a card title, lg for a section, 2xl for a big number.
- `Text(text: string | Node[], size?: "xs" | "sm" | "md" | "lg", color?: Color, weight?: "normal" | "medium" | "semibold", italic?: boolean, lineThrough?: boolean, tabularNums?: boolean, maxLines?: number)` Paragraph; supports **bold**, *italic*, `code` and [links](https://…). text may be a list mixing strings and inline components: [Icon("clock", "sm"), " 25 min · ", Badge("Easy")].
- `Caption(text: string, color?: Color)` Small secondary text.
- `Label(text: string)` Field or group label.
- `Badge(text: string, color?: "neutral" | "info" | "success" | "warning" | "danger" | "purple" | "pink", icon?: string)` Pill tag; icon is an optional leading lucide name.
- `Link(text: string, url: string)` Opens an http(s) URL in a new tab.
- `List(items: (string | ListItem)[], marker?: "bullet" | "number" | "none", timeline?: boolean)` timeline joins the markers with a line.
- `ListItem(title: string, description?: string, marker?: string, children?: Node[])` marker replaces the bullet or number, e.g. a time or an emoji.
- `Markdown(text: string)` Prose with headings, lists, quotes, code and tables.
- `Quote(text: string, cite?: string)` A quotation or a callout with a side rule; cite names the source.
- `Code(code: string, language?: string)` Code block with a copy button.
- `Math(tex: string, inline?: boolean)` LaTeX formula, e.g. Math("E = mc^2"); inline true to sit in a Text list.

## Inputs

- `Button(label: string, action?: ActionExpression, variant?: "solid" | "outline" | "soft" | "ghost", color?: "primary" | "danger" | "success", size?: "sm" | "md" | "lg", icon?: string, disabled?: boolean, block?: boolean)` icon is a lucide name. Without an action it sends its label to the assistant.
- `IconButton(icon: string, action?: ActionExpression, label?: string, variant?: "outline" | "ghost" | "solid")` Round icon-only button; label is read aloud. Needs an action.
- `Pressable(children: Node[], action?: ActionExpression, selected?: boolean, padding?: number, background?: Color, radius?: Radius)` Makes any content clickable, such as a tile or a swatch. Needs an action.
- `Input(value: $binding<string | number>, label?: string, type?: "text" | "number", placeholder?: string, rules?: Rules)` Text or number field; a number field stores numbers, and null when emptied.
- `TextArea(value: $binding<string>, label?: string, placeholder?: string, rows?: number, rules?: Rules)` Multi-line text field; rows is 2 to 20 (default 3).
- `Select(value: $binding<string>, options: (string | {value: string, label: string})[], label?: string, placeholder?: string, rules?: Rules)` Dropdown, for long option lists.
- `SegmentedControl(value: $binding<string>, options: (string | {value: string, label: string})[], block?: boolean)` 2 to 4 short choices in a row.
- `Slider(value: $binding<number>, min: number, max: number, step?: number, label?: string, unit?: string, marks?: {value: number, label: string}[])` Shows label and value; unit like "%" or "$" formats the value.
- `Checkbox(checked: $binding<boolean>, label: string, lineThrough?: boolean, rules?: Rules)` lineThrough strikes the label when checked, for to-do lists. rules takes only required.
- `RadioGroup(value: $binding<string>, options: (string | {value: string, label: string, description?: string})[], label?: string, variant?: "list" | "pills" | "cards", rules?: Rules)` pills for short choices; cards for choices that need a description line.
- `DatePicker(value: $binding<string>, label?: string, min?: string, max?: string, rules?: Rules)` Dates, min and max are "YYYY-MM-DD". rules takes only required.
- `Timer(seconds: $binding<number>, label?: string)` Countdown with start, pause and reset. It counts the bound seconds down to 0, so other statements can react, e.g. $left == 0.
- `Form(children: Node[])` Groups fields; their values go with any @ToAssistant inside, once every field's rules pass.

- An input's first argument is its value, usually a $variable that other statements read.
- Every input either changes something shown on the page, or sits in a Form whose submit Button sends a short first-person @ToAssistant ("Help me choose a bike"); the form values go with it. No dead inputs.
- In a Form, a field's last argument rules is checked before the form sends, and an error shows under the field. Rules is {required?, min?, max?, minLength?, maxLength?, email?, url?, numeric?, pattern?}: Input($email, "Email", "text", null, {required: true, email: true}).

## Media and data

- `Image(src: string, alt: string, aspectRatio?: number, radius?: Radius, fit?: "cover" | "contain")` Photo from a URL the user or a tool gave; never invent a URL. If it fails to load, an empty photo placeholder shows. aspectRatio is 0.2 to 5 (default 1.5).
- `Icon(name: string, size?: "sm" | "md" | "lg" | "xl", color?: Color)` Lucide icon by name, e.g. "map-pin".
- `Table(columns: string[], rows: any[][])` Each row lists its cells in column order; a cell may be a component. Number columns align right.
- `Chart(type: "bar" | "line" | "area" | "pie" | "donut" | "scatter", data: Record<string, string | number>[], x?: string, series?: string[], format?: "number" | "percent", stacked?: boolean, height?: number)` Rows of data; x is the category key (a number key for scatter), series the value keys (default: every number key). format applies to pie and donut only: "percent" shows each slice as a share of the total, "number" its value. stacked stacks bar and area series. height sets the plot height in px; pie and donut ignore it and size themselves.
- `YouTube(video: string, title?: string)` Embedded YouTube video by id or URL. Only a video you know exists.

## Play

- `Flashcard(front: string | Node[], back: string | Node[], hint?: string)` Card that flips between front and back when tapped. Put several in a Carousel or Grid.
- `Celebration(when: boolean)` Bursts confetti when its condition turns true, e.g. Celebration($score == 5) at the end of a quiz.

## Drawing

- `Svg(children: (Circle | Ellipse | Rect | Line | Path | Polyline | Polygon | SvgText | G)[], viewBox: string, label?: string, width?: Length, height?: Length)` A drawing for steps, parts, mechanisms, diagrams and layouts. Scales to its width; its shapes take expressions, so state can move them. label says in a few words what it shows, for screen readers: always give one.
- `G(children: (Circle | Ellipse | Rect | Line | Path | Polyline | Polygon | SvgText)[], transform?: string, opacity?: number)` Group; transform like "rotate(30 50 50)" or "translate(10 0)"; one with the wrong number of arguments is dropped.
- `Circle(cx: number, cy: number, r: number, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number)` fill defaults to the text color; with only a stroke it stays unfilled.
- `Ellipse(cx: number, cy: number, rx: number, ry: number, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number)` fill defaults to the text color; with only a stroke it stays unfilled.
- `Rect(x: number, y: number, width: number, height: number, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number, rx?: number)` rx rounds the corners; fill defaults to the text color, and with only a stroke it stays unfilled.
- `Line(x1: number, y1: number, x2: number, y2: number, stroke?: Color, strokeWidth?: number, opacity?: number)` Stroked in the text color, 2 wide, unless stroke and strokeWidth are set.
- `Path(d: string, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number)` d is SVG path data only (M, L, C, A, Z...), else nothing draws; unfilled unless fill is set.
- `Polyline(points: string, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number)` points like "0,0 10,5 20,0".
- `Polygon(points: string, fill?: Color, stroke?: Color, strokeWidth?: number, opacity?: number)` Closed shape; points like "0,0 10,5 20,0". fill defaults to the text color; with only a stroke it stays unfilled.
- `SvgText(text: string, x: number, y: number, size?: number, fill?: Color, anchor?: "start" | "middle" | "end", weight?: "normal" | "medium" | "semibold")` A text label at x, y; anchor sets which end sits on x.
- `HtmlView(html: string, height?: number, title?: string, data?: Record<string, number>)` Sandboxed HTML page with inline JS, for games and canvas. No network except script CDNs. Keep controls inside the html, or pass numbers as the fourth argument, e.g. {level: $level}, and read them from the message events of parent. Fits its content unless height is set.

`Rules` is `{required?: boolean, email?: boolean, url?: boolean, numeric?: boolean, min?: number, max?: number, minLength?: number, maxLength?: number, pattern?: string}`.

`HtmlView` runs in Troupe in the browser only. `data` holds numbers for the page, such as `{speed: $speed}`. The page gets them as a message at the start and on each change: `addEventListener("message", (e) => { speed = e.data.speed })`.

## How to compose one

- Compose the answer like a page, not a form letter: a Title, a short Text, then a mix of blocks that show the content. Row, Grid and Carousel to set things side by side; Badge rows for quick facts; Card only to group a block; Popover for an aside.
- Use Image only with a URL the user or a tool gave in this conversation. Never write an image URL yourself, even for a famous place or product: it will often be wrong. Without a URL, show the subject with an Icon, Badges or an Svg drawing instead.
- Spacing is a system with three tiers that always nest: inner (gap 1-2, 4-8px) for a title with its subtitle, tags or line; group (gap 3-4, 12-16px) between blocks inside a Card or grid cell; section (24px) between the blocks of the page. Leave gap unset on the page's root Col and on a Card's own contents: the app applies these tiers. Set it on a Row, a Grid or an inner Col. Never use one gap for everything, and never a gap larger than the section gap.
- A photo beside text is a media row: Row([Box([Image(url, alt, 1.33)]), Col([Title(..., "md"), Row([Badge(...), Badge(...)], 1, null, null, true), Text(..., "sm")], 2)], 4, "start"). The app sizes the photo to a third of the row (at most 200px) and top-aligns the text. Facts are Badges, never Buttons or boxed pills.
- Keep cards compact and scannable: Title "md" for a card heading (xl or 2xl only for a single big number), Text "sm" for the body, at most one short paragraph, then facts as Badges or label/value rows (Caption label, Spacer, Text value). Don't write bold-lead paragraphs like "**Weekend rhythm:** ..." or long prose in a card. Cards side by side in a Grid share the same blocks in the same order and the same Image aspect ratio, so they line up. For example: c = Card([Col([Title("Sonoma", "md"), Row([Badge("1 h drive", null, "car"), Badge("Wine country", "purple")], 1, null, null, true)], 2), Text("A slow plaza, tasting rooms and quiet back roads.", "sm"), Col([Row([Caption("Best for"), Spacer(), Text("Food and wine", "sm")]), Row([Caption("Trade-off"), Spacer(), Text("Tastings add up", "sm")])], 1)])
- Answer with a working tool whenever the request involves numbers, choices, lists, steps, a game or something to explore: keep inputs and lists in $variables, compute everything shown from them with expressions and @functions, and change them with @Set. The page must work on its own, without another message.
- When the request leaves out a detail the answer depends on (a model, a size, a count), don't stop to ask: assume the most common case, say so in one short line, and build the whole answer, with a SegmentedControl or Select to switch to the other cases where they differ.
- Use @ToAssistant only for what the page cannot compute: a Form's submit Button, or a new request ("Plan another day"). Its message is short and first person, like the user typing it ("Help me choose a bike"); the form values travel with it, so never repeat them in the message.
- $variable defaults are literals (numbers, strings, lists, objects), never expressions or @calls. Edit lists with @Append, @Remove, @RemoveAt and @Update; track selections with @Toggle and @Includes.
- cond ? a : b also picks between components; there is no @If. Use only the listed @functions; you cannot define your own.
- Derive rows once in a statement with @Each(list, "x", {...}), then reuse them in @Each, Table, Chart, @Sum(rows.field) and @Join. @Each(@Range(0, n), "i", ...) builds a series or repeats a step.
- @Random, @Pick and @Shuffle give a new value on every evaluation: call them inside @Set, so a click draws once and the page stays still.
- Pick the medium that shows the idea: Chart for numbers across time or categories; Svg drawings for shapes, parts and movement; Table for comparisons; Flashcard and Celebration for learning and games; HtmlView only for a game or animation that needs a loop.
- Draw with Svg whenever the user would otherwise have to picture it: assembly and how-to steps (a simple drawing for each step, like an instruction leaflet), knots and folds, how a machine, mechanism or the body works, geometry and science diagrams, the layout of a room, garden or board, chord and clock faces. A photo shows what a thing looks like; a drawing shows how it goes together or works, so a how-to or how-it-works answer has drawings even when it also has a photo. Keep each drawing simple: a viewBox about 240 wide, a dozen or so shapes in the listed colors with SvgText labels, a Line with a small Polygon head for an arrow, and let $variables such as the current step drive it.
- Format money, percentages and big numbers with @Format, counts with @Plural and dates with @FormatDate. @Percent is unrounded, so show it as @Format(@Percent(part, total), "percent"), never @Percent(...) + "%".
- Dates relative to now (today, this week, next month) start from @Today(), never a fixed date. <, >, <= and >= compare numbers only, so order two dates with @DaysBetween(a, b) > 0.
- To change a page from an earlier answer, keep its $variable names and start them from that answer's "context and form values", so what the user typed, added or ticked carries over.
- Read a number input for a count or amount through @Default and @Clamp with a sensible minimum, e.g. @Clamp(@Default($people, 1), 1, 50), so 0, empty or negative cannot divide by zero or zero out the page.
- Answer a plain knowledge or safety question with Markdown text, adding a Quote only where it helps.

## Example 1: A guest stepper that rescales a shopping list, with a checklist and a button that clears it:

```openui
root = Col([title, card])
card = Card([stepper, list, clear])
$guests = 4
$got = []
title = Title("Pasta night for " + @Plural($guests, "guest"), "lg")
stepper = Row([IconButton("minus", @Set($guests, @Clamp($guests - 1, 1, 20)), "Fewer"), Text($guests + "", "lg", null, "semibold"), IconButton("plus", @Set($guests, @Clamp($guests + 1, 1, 20)), "More")], 3)
lines = @Each(base, "i", {name: i.name, qty: @Round(i.qty * $guests / 4) + i.unit})
list = Col(@Each(lines, "l", Pressable([Row([Icon(@Includes($got, l.name) ? "check-circle" : "circle", "sm"), Text(l.qty + " " + l.name, "sm", null, null, false, @Includes($got, l.name))], 2)], @Set($got, @Toggle($got, l.name)), @Includes($got, l.name), 2)), 1)
clear = Button("Clear ticks", @Set($got, []), "outline", null, "sm", "rotate-ccw", @Count($got) == 0)
base = [{name: "spaghetti", qty: 400, unit: " g"}, {name: "tomatoes", qty: 6, unit: ""}, {name: "parmesan", qty: 80, unit: " g"}]
```

## Example 2: A composed trip answer: facts, day cards and a short form:

```openui
root = Col([title, intro, facts, Title("Day by day", "md"), days, prefs])
$pace = "Relaxed"
title = Title("Three days in Lisbon", "xl")
intro = Text("Hills, tiled facades and the Tagus: start in **Alfama**, give a day to Belém, then take the train to Sintra.")
facts = Row([Badge("Best in April to June"), Badge("Tram 28", "info"), Badge("About €120 a day", "success")], 2, null, null, true)
days = Col(@Each(plan, "d", Card([Row([Badge("Day " + d.day, "info"), Text(d.title, "md", null, "semibold")], 2), Text([Icon("map-pin", "sm"), " " + d.place], "sm"), Text(d.text, "sm", "muted")], "soft")), 3)
prefs = Card([Title("Make it yours", "sm"), Form([RadioGroup($pace, ["Relaxed", "Packed"], "Pace", "pills"), Button("Plan my trip", @ToAssistant("Tailor my Lisbon trip"))])], "soft")
plan = [{day: 1, title: "Alfama", place: "São Jorge Castle", text: "Climb to the castle, then lunch on grilled sardines."}, {day: 2, title: "Belém", place: "Jerónimos Monastery", text: "The monastery, the tower and pastéis de Belém."}, {day: 3, title: "Sintra", place: "Pena Palace", text: "Train from Rossio; book the palace for 9 AM."}]
```
