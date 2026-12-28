# Report cards

The components for a card that shows findings: tables, charts, metrics, sections, forms. The root is `Stack`.

## Content

- `Card(children: Block[], variant?: "card" | "sunk" | "clear", direction?: "row" | "column", gap?: "none" | "xs" | "s" | "m" | "l" | "xl" | "2xl", align?: "start" | "center" | "end" | "stretch" | "baseline", justify?: "start" | "center" | "end" | "between" | "around" | "evenly", wrap?: boolean, sources?: {title: string, sourceName?: string, url?: string}[])` Styled container. variant: "card" (default, elevated) | "sunk" (recessed) | "clear" (transparent). Always full width. Accepts all Stack flex params (default: direction "column"). Cards flex to share space in row/wrap layouts.
- `CardHeader(title?: string, subtitle?: string)` Header with optional title and subtitle
- `TextContent(text: string, size?: "small" | "default" | "large" | "small-heavy" | "large-heavy")` Text block. Supports markdown. Optional size: "small" | "default" | "large" | "small-heavy" | "large-heavy".
- `MarkDownRenderer(textMarkdown: string, variant?: "clear" | "card" | "sunk")` Renders markdown text with optional container variant
- `Callout(variant: "info" | "warning" | "error" | "success" | "neutral", title: string, description: string, visible?: $binding<boolean>)` Callout banner. Optional visible is a reactive $boolean: auto-dismisses after 3s by setting $visible to false.
- `TextCallout(variant?: "neutral" | "info" | "warning" | "success" | "danger", title?: string, description?: string)` Text callout with variant, title, and description
- `Image(alt: string, src?: string)` Image with alt text and optional URL
- `ImageBlock(src: string, alt?: string)` Image block with loading state
- `ImageGallery(images: {src: string, alt?: string, details?: string}[])` Gallery grid of images with modal preview
- `CodeBlock(language: string, codeString: string)` Syntax-highlighted code block
- `InlineHeader(heading: string, description?: string)` Compact section heading with an optional one-line description, for use inside cards.
- `Separator(orientation?: "horizontal" | "vertical", decorative?: boolean)` Visual divider between content sections

- InlineHeader is a compact heading + description pair for labelling a block (lighter than CardHeader).
- Use Cards to group related KPIs or sections. Stack with direction "row" for side-by-side layouts.
- Success toast: Callout("success", "Saved", "Done.", $showSuccess): use @Set($showSuccess, true) in save action, auto-dismisses after 3s. For errors: result.status == "error" ? Callout("error", "Failed", result.error) : null
- KPI card: Card([TextContent("Label", "small"), TextContent("" + @Count(@Filter(data.rows, "field", "==", "value")), "large-heavy")])
- InlineHeader is a compact heading + description pair for labelling a block inside the response (lighter than CardHeader).
- Pass sources on Card ([{ title, sourceName, url }]) when the answer relies on references, and cite them inline in TextContent as [1], [2] (1-based index into sources). A Sources strip renders at the bottom of the card.

## Tables

- `Table(columns: Col[])` Data table: column-oriented. Each Col holds its own data array.
- `Col(label: string, data: any, type?: "string" | "number" | "action")` Column definition: holds label + data array
- `EditableTable(name?: string = "", columns?: {type: "text" | "number" | "date-single" | "select" | "url", key?: string = "default", header?: string = "", width?: number, options?: {value: string, label: string}[]}[] = [], data?: {id: string, values: (string | number)[]}[] = [])` Spreadsheet-like table whose cells the user can edit inline (text, number, url, date, select columns); edits are saved back as a form field

- EditableTable lets the user edit cells inline. Give it a unique name, columns of { type, key, header } with type one of text | number | date-single | select | url (select also needs options: [{ value, label }]).
- data is an array of { id, values } rows where values are ordered positionally to match columns. Edited data is submitted when the user clicks Save Changes.
- Table is COLUMN-oriented: Table([Col("Label", dataArray), Col("Count", countArray, "number")]). Use array pluck for data: data.rows.fieldName
- Col data can be component arrays for styled cells: Col("Status", @Each(data.rows, "item", Tag(item.status, null, "sm", item.status == "open" ? "success" : "danger")))
- Row actions: Col("Actions", @Each(data.rows, "t", Button("Edit", Action([@Set($showEdit, true), @Set($editId, t.id)]))))
- Sortable: sorted = @Sort(data.rows, $sortField, "desc"). Bind $sortField to Select. Use sorted.fieldName for Col data
- Searchable: filtered = @Filter(data.rows, "title", "contains", $search). Bind $search to Input
- Chain sort + filter: filtered = @Filter(...) then sorted = @Sort(filtered, ...): use sorted for both Table and Charts
- Empty state: @Count(data.rows) > 0 ? Table([...]) : TextContent("No data yet")

## Charts (2D)

- `BarChart(labels: string[], series: Series[], variant?: "grouped" | "stacked", xLabel?: string, yLabel?: string, height?: number, stackGroups?: Record<string, string>)` Vertical bars; use for comparing values across categories with one or more series
- `LineChart(labels: string[], series: Series[], variant?: "linear" | "natural" | "step", xLabel?: string, yLabel?: string, height?: number)` Lines over categories; use for trends and continuous data over time
- `AreaChart(labels: string[], series: Series[], variant?: "linear" | "natural" | "step", xLabel?: string, yLabel?: string, height?: number)` Filled area under lines; use for cumulative totals or volume trends over time
- `RadarChart(labels: string[], series: Series[])` Spider/web chart; use for comparing multiple variables across one or more entities
- `HorizontalBarChart(labels: string[], series: Series[], variant?: "grouped" | "stacked", xLabel?: string, yLabel?: string)` Horizontal bars; prefer when category labels are long or for ranked lists
- `Series(category: string, values: (number | null)[])` One data series; use null for a missing value

- Charts accept column arrays: LineChart(labels, [Series("Name", values)]). Use array pluck: LineChart(data.rows.day, [Series("Views", data.rows.views)])
- Use Cards to wrap charts with CardHeader for titled sections
- Chart + Table from same source: use @Sort or @Filter result for both LineChart and Table Col data
- Multiple chart views: use Tabs: Tabs([TabItem("line", "Line", [LineChart(...)]), TabItem("bar", "Bar", [BarChart(...)])])

## Charts (1D)

- `PieChart(labels: string[], values: number[], variant?: "pie" | "donut", appearance?: "circular" | "semiCircular")` Circular slices; use plucked arrays: PieChart(data.categories, data.values)
- `RadialChart(labels: string[], values: number[])` Radial bars; use plucked arrays: RadialChart(data.categories, data.values)
- `SingleStackedBarChart(labels: string[], values: number[])` Single horizontal stacked bar; use plucked arrays: SingleStackedBarChart(data.categories, data.values)
- `Slice(category: string, value: number)` One slice with label and numeric value

- PieChart and BarChart need NUMBERS, not objects. For list data, use @Count(@Filter(...)) to aggregate:
- PieChart from list: `PieChart(["Low", "Med", "High"], [@Count(@Filter(data.rows, "priority", "==", "low")), @Count(@Filter(data.rows, "priority", "==", "medium")), @Count(@Filter(data.rows, "priority", "==", "high"))], "donut")`
- KPI from count: `TextContent("" + @Count(@Filter(data.rows, "status", "==", "open")), "large-heavy")`

## Charts (Scatter)

- `ScatterChart(datasets: ScatterSeries[], xLabel?: string, yLabel?: string)` X/Y scatter plot; use for correlations, distributions, and clustering
- `ScatterSeries(name: string, points: Point[])` Named dataset
- `Point(x: number, y: number, z?: number)` Data point with numeric coordinates

## Forms

- `Form(name: string, buttons: Buttons, fields?: FormControl[] = [])` Form container with fields and explicit action buttons
- `FormControl(label: string, input: Input | TextArea | Select | DatePicker | Slider | CheckBoxGroup | RadioGroup | Chips | OptionCards, hint?: string)` Field with label, input component, and optional hint text
- `Label(text: string)` Text label
- `Input(name: string, placeholder?: string, type?: "text" | "email" | "password" | "number" | "url", rules?: Rules, value?: $binding<string>)`
- `TextArea(name: string, placeholder?: string, rows?: number, rules?: Rules, value?: $binding<string>)`
- `Select(name: string, items: SelectItem[], placeholder?: string, rules?: Rules, value?: $binding<string>, size?: "small" | "medium" | "large")`
- `SelectItem(value: string, label: string)` Option for Select
- `DatePicker(name: string, mode?: "single" | "range", rules?: Rules, value?: $binding<any>)`
- `Slider(name: string, variant: "continuous" | "discrete", min: number, max: number, step?: number, defaultValue?: number[], label?: string, rules?: Rules, value?: $binding<number[]>)` Numeric slider input; supports continuous and discrete (stepped) variants
- `CheckBoxGroup(name: string, items: CheckBoxItem[], rules?: Rules, value?: $binding<Record<string, boolean>>)`
- `CheckBoxItem(label: string, description: string, name: string, defaultChecked?: boolean)`
- `RadioGroup(name: string, items: RadioItem[], defaultValue?: string, rules?: Rules, value?: $binding<string>)`
- `RadioItem(label: string, description: string, value: string)`
- `SwitchGroup(name: string, items: SwitchItem[], variant?: "clear" | "card" | "sunk", value?: $binding<Record<string, boolean>>)` Group of switch toggles
- `SwitchItem(label?: string, description?: string, name: string, defaultChecked?: boolean)` Individual switch toggle
- `Chips(name: string, type?: "single" | "multiple" = "multiple", items?: ChipItem[] = [], rules?: Rules, defaultValue?: string | string[])` A form field of compact selectable chips for choosing one or many short options; the selection is stored under `name`.
- `ChipItem(value: string, label: string, icon?: Icon, disabled?: boolean)` A single selectable chip inside a Chips group, with a value, label and optional icon.
- `OptionCards(name: string, type?: "single" | "multiple" = "single", items?: OptionCard[] = [], rules?: Rules, defaultValue?: string | string[])` A form field of selectable cards (title, optional subtitle, optional icon or image) laid out in a responsive grid for choosing one or many options; the selection is stored under `name`.
- `OptionCard(value: string, title: string, subtitle?: string, topContent?: Icon | Image, disabled?: boolean)` A single selectable card inside an OptionCards group, with a value, title, optional subtitle and an optional Icon or Image on top.

- Chips: compact single/multiple selection pills. Use ChipItem references for each option.
- OptionCards: larger selectable cards with title, subtitle and an optional Icon or Image on top. Use OptionCard references for each option.
- For Form fields, define EACH FormControl as its own reference: do NOT inline all controls in one array. This allows progressive field-by-field streaming.
- NEVER nest Form inside Form: each Form should be a standalone container.
- Form requires explicit buttons. Always pass a Buttons(...) reference as the third Form argument.
- rules is an optional object: {required: true, email: true, minLength: 8, maxLength: 100}
- Available rules: required, email, min, max, minLength, maxLength, pattern, url, numeric
- The renderer shows error messages automatically: do NOT generate error text in the UI
- Conditional fields: $country == "US" ? stateField : $country == "UK" ? postcodeField : addressField
- Edit form in Modal: Modal("Edit", $showEdit, [Form("edit", Buttons([saveBtn, cancelBtn]), [fields...])]). Save button should include @Set($showEdit, false) to close modal.
- Define EACH FormControl as its own reference: do NOT inline all controls in one array.
- NEVER nest Form inside Form.
- Form requires explicit buttons. Always pass a Buttons(...) reference as the second Form argument: Form(name, buttons, fields).
- rules is an optional object: { required: true, email: true, min: 8, maxLength: 100 }

## Buttons

- `Button(label: string, action?: ActionExpression, variant?: "primary" | "secondary" | "tertiary", type?: "normal" | "destructive", size?: "extra-small" | "small" | "medium" | "large")` Clickable button
- `Buttons(buttons: Button[], direction?: "row" | "column")` Group of Button components. direction: "row" (default) | "column".
- `IconButton(name: string, icon: Icon, action?: ActionExpression, variant?: "primary" | "secondary" | "tertiary", size?: "extra-small" | "small" | "medium" | "large", shape?: "square" | "circle")` Icon-only button. name is the accessible label and the action label; icon is an Icon; action fires on click.
- `Icon(name: string, category?: string)` A lucide icon by kebab-case name (e.g. 'circle-check'). Optional category picks a topical fallback when the name doesn't resolve.

- Icon renders a lucide icon by kebab-case name; it is also used as the icon of IconButton, IconText and OptionCard.
- Toggle in @Each: @Each(rows, "t", Button(t.status == "open" ? "Close" : "Reopen", Action([...])))

## Lists & Follow-ups

- `ListBlock(items: ListItem[], variant?: "number" | "image", size?: "default" | "small")` A list of items with number or image indicators. Each item can optionally have an action. size small renders a compact list.
- `ListItem(title: string, subtitle?: string, image?: {src: string, alt: string}, actionLabel?: string, action?: ActionExpression)` Item in a ListBlock: displays a title with an optional subtitle and image. When action is provided, the item becomes clickable.
- `FollowUpBlock(items: FollowUpItem[])` List of clickable follow-up suggestions placed at the end of a response
- `FollowUpItem(text: string)` Clickable follow-up suggestion: when clicked, sends text as user message

- Use ListBlock with ListItem references for numbered lists.
- Use FollowUpBlock with FollowUpItem references at the end of a response to suggest next actions.
- A ListItem is clickable ONLY when given an action (5th argument); without one it is plain text.
- Clicking a FollowUpItem, or a ListItem with a @ToAssistant action, sends text to the LLM as a user message.
- Example: list = ListBlock([item1, item2])  item1 = ListItem("Option A", "Details about A", null, null, @ToAssistant("Option A"))

## Sections

- `SectionBlock(sections: SectionItem[], isFoldable?: boolean)` Collapsible accordion sections. Auto-opens sections as they stream in. Use SectionItem for each section.
- `SectionItem(value: string, trigger: string, content: Block[])` Section with a label and collapsible content: used inside SectionBlock

- SectionBlock renders collapsible accordion sections that auto-open as they stream.
- Each section needs a unique `value` id, a `trigger` label, and a `content` array.
- Example: sections = SectionBlock([s1, s2])  s1 = SectionItem("intro", "Introduction", [content1])
- Set isFoldable=false to render sections as flat headers instead of accordion.

## Layout

- `Stack(children: any[], direction?: "row" | "column", gap?: "none" | "xs" | "s" | "m" | "l" | "xl" | "2xl", align?: "start" | "center" | "end" | "stretch" | "baseline", justify?: "start" | "center" | "end" | "between" | "around" | "evenly", wrap?: boolean)` Flex container. direction: "row"|"column" (default "column"). gap: "none"|"xs"|"s"|"m"|"l"|"xl"|"2xl" (default "m"). align: "start"|"center"|"end"|"stretch"|"baseline". justify: "start"|"center"|"end"|"between"|"around"|"evenly".
- `Tabs(items: TabItem[])` Tabbed container
- `TabItem(value: string, trigger: string, content: Block[])` value is unique id, trigger is tab label, content is array of components
- `Accordion(items: AccordionItem[])` Collapsible sections
- `AccordionItem(value: string, trigger: string, content: Block[])` value is unique id, trigger is section title
- `Steps(items: StepsItem[])` Step-by-step guide
- `StepsItem(title: string, details: string)` title and details text for one step
- `Carousel(children: Block[][], variant?: "card" | "sunk")` Horizontal scrollable carousel
- `Modal(title: string, open?: $binding<boolean>, children: Block[], size?: "sm" | "md" | "lg")` Modal dialog. open is a reactive $boolean binding: set to true to open, X/Escape/backdrop auto-closes. Put Form with buttons inside children.

- For grid-like layouts, use Stack with direction "row" and wrap set to true.
- Prefer justify "start" (or omit justify) with wrap=true for stable columns instead of uneven gutters.
- Use nested Stacks when you need explicit rows/sections.
- Show/hide sections: $editId != "" ? Card([editForm]) : null
- Modal: Modal("Title", $showModal, [content]): $showModal is boolean, X/Escape auto-closes. Put Form with its own buttons inside children.
- Use Tabs for alternative views (chart types, data sections): no $variable needed
- Shared filter across Tabs: same $days binding in Query args works across all TabItems
- Use Tabs to present alternative views: each TabItem has a value id, trigger label, and content array.
- Carousel takes an array of slides, where each slide is an array of content: carousel = Carousel([[t1, img1], [t2, img2]])
- IMPORTANT: Every slide in a Carousel must have the same structure: same component types in the same order.
- For image carousels use: [[title, image, description, tags], ...]: every slide must follow this exact pattern.
- Use real, publicly accessible image URLs (e.g. https://picsum.photos/seed/KEYWORD/800/500). Never hallucinate image URLs.

## Data Display

- `TagBlock(tags: string[], size?: "sm" | "md" | "lg")` tags is an array of strings; optional size sm | md | lg
- `Tag(text: string, icon?: Icon, size?: "sm" | "md" | "lg", variant?: "neutral" | "info" | "success" | "warning" | "danger")` Styled tag/badge with optional Icon and variant
- `EntityList(rows?: {left: string, right: string, rightVariant?: "text" | "number" = "text"}[] = [], size?: "small" | "default" = "default", header?: {left: string, right: string, rightVariant?: "text" | "number" = "text"}, footer?: {left: string, right: string, rightVariant?: "text" | "number" = "text"})` Two-column key/value rows (left label, right value). size 'default' supports optional header and footer rows; rightVariant 'number' uses tabular numbers.

- Color-mapped Tag: Tag(value, null, "sm", value == "high" ? "danger" : value == "medium" ? "warning" : "neutral")
- EntityList is a compact two-column list of { left, right } rows (e.g. name / value). size='default' also supports a header and footer row; size='small' does not.
- ListBlock is a numbered or image list of ListItem references. An action on ListItem is optional.

## Cards

- `SnippetCardBlock(items: SnippetCardItem[], layout?: "grid" = "grid", responsive?: boolean = true, action?: ActionExpression, gap?: number | string)` A responsive grid of compact label/value cards (2 per row) for showing several short facts side by side; optionally clickable with a shared action.
- `SnippetCardItem(id?: string, lhs: IconText | ImageText, rhs?: Text | BoldText)` One row-style snippet card: a label on the left (IconText or ImageText) and an optional value on the right (Text or BoldText).
- `OverviewCardBlock(items: OverviewCardItem[], layout?: "grid" | "carousel" = "grid", responsive?: boolean = true, action?: ActionExpression, gap?: number | string)` A grid or horizontal carousel of compact overview cards, each with a heading (icon/image/text) on top and an inline metric below; optionally clickable with a shared action.
- `OverviewCardItem(id?: string, top: IconText | ImageText | Text, bottom?: MetricIndicatorInline)` One overview card: a heading slot at the top (IconText, ImageText or Text) and an optional MetricIndicatorInline at the bottom.
- `ContextCardBlock(items: ContextCardItem[], layout?: "grid" | "carousel" = "grid", responsive?: boolean = true, action?: ActionExpression, gap?: number | string)` A grid or carousel of compact tinted context cards (title or tag plus a short bold body); an optional action makes every card clickable.
- `ContextCardItem(id?: string, title: string | Tag, body?: string, bgColor?: "gray", bgImageSrc?: string, bgImageAlt?: string)` A single card inside a ContextCardBlock: a title (plain string or Tag), an optional markdown body, and an optional gray tint or background image.
- `CompositeCardBlock(items: CompositeCardItem[], layout?: "grid" | "carousel" = "grid", responsive?: boolean = true, action?: ActionExpression, gap?: number | string)` A two-per-row grid or carousel of rich cards, each with an optional header, stacked body content (text, metrics, charts, lists, tags) and a price/button footer; an optional action makes every card clickable.
- `CompositeCardItem(id?: string, header?: IconText | ImageText | ImageTextLarge | Text | Image, body?: (Text | BoldText | MetricIndicatorInline | IconText | Image | AreaChart | BarChart | LineChart | ListBlock | TagBlock | EntityList)[] = [], footer?: {price?: BoldText | MetricIndicatorWithStrikethrough, button?: Button})` A single card inside a CompositeCardBlock: an optional header (icon/image/text), a stack of body elements (text, metrics, charts, lists, tags), and an optional price/button footer.
- `VisualCardBlock(items: VisualCardItem[], layout?: "grid" | "carousel" = "grid", responsive?: boolean = true, action?: ActionExpression, gap?: number | string)` A grid or carousel of photo-first cards: a full-bleed background image with a tag on top and a bold text panel at the bottom; an optional action makes every card clickable.
- `VisualCardItem(body: BoldText, id?: string, bgImageSrc?: string, tag?: Tag, bgImageAlt?: string)` A single photo-first card inside a VisualCardBlock: a BoldText body panel, an optional Tag, and a background image (bgImageSrc must be a real URL; bgImageAlt is its alt text).
- `Text(variant?: "text" | "number" = "text", value: string, subtext?: string, subtextVariant?: "text" | "number" | "metric" = "text", size?: "xs" | "sm" | "md" | "lg" = "sm")` Plain text line with optional subtext. variant 'number' uses tabular number styling; subtextVariant 'metric' colors a leading +/- subtext green/red.
- `BoldText(variant?: "text" | "number" = "text", value: string, subtext?: string, subtextVariant?: "text" | "number" | "metric" = "text", size?: "xs" | "sm" | "md" | "lg" = "sm")` Emphasized (bold) text line with optional subtext. variant 'number' uses tabular number styling; subtextVariant 'metric' colors a leading +/- subtext green/red.
- `IconText(icon: Icon, iconVariant?: "neutral" | "info" | "success" | "warning" | "danger" | "inverted" | "filled" | "soft" = "neutral", iconSize?: "xs" | "s" | "m" | "l" | "xl" | "sm" | "md" | "lg" = "m", title: string, subtitle?: string, bold?: boolean = false, layout?: "horizontal" | "vertical" = "horizontal")` An icon badge with a title and optional subtitle, laid out horizontally or vertically. iconVariant sets the badge color.
- `ImageText(src: string, alt?: string, title: string, subtitle?: string, bold?: boolean = false, layout?: "horizontal" | "vertical" = "horizontal", imageSize?: number)` A small square image (thumbnail/avatar) with a title and optional subtitle. src must be a real image URL.
- `ImageTextLarge(src: string, alt?: string, title: string, subtitle?: string, bold?: boolean = false)` A full-width banner image above a bold title and optional subtitle. src must be a real image URL.
- `MetricIndicatorInline(value: string, subtext?: string, trend?: {direction: "up" | "down", value: number})` Headline metric value with an optional +/- percentage trend and subtext, all on one line.
- `MetricIndicatorWithStrikethrough(value: string, subtext?: string, previousValue?: string, trend?: {direction: "up" | "down", value: number})` Headline metric value with an optional struck-through previousValue, a +/- percentage trend, and subtext below.

- Card blocks lay out 2+ items in a responsive grid (or carousel where supported). Every item in a block must have the same structure.
- SnippetCardItem: small card with lhs (IconText | ImageText) and optional rhs (Text | BoldText): good for key/value facts.
- OverviewCardItem: small card with top (IconText | ImageText | Text) and optional bottom MetricIndicatorInline: good for KPIs.
- ContextCardItem: medium card with a title (string or Tag), body text and optional background image: good for summaries.
- CompositeCardItem: rich card with header, body array (Text, BoldText, MetricIndicatorInline, IconText, Image, charts, ListBlock, TagBlock, EntityList) and footer (price + Button): good for products/offers.
- VisualCardItem: image-first card with a BoldText body and optional Tag.
- Text / BoldText / IconText / ImageText / ImageTextLarge / MetricIndicator* are the inline building blocks used INSIDE card items; do not place them directly in the root Card.

## Named types

- `Block` is any component of this list that shows something.
- `Rules` is `{required?: boolean, email?: boolean, url?: boolean, numeric?: boolean, min?: number, max?: number, minLength?: number, maxLength?: number, pattern?: string}`.

## Example

```openui
root = Stack([kpis, chart, table])
kpis = OverviewCardBlock([OverviewCardItem("p50", IconText(Icon("gauge"), "info", "s", "Median"), MetricIndicatorInline("112 ms", "was 180 ms", {direction: "down", value: 38})), OverviewCardItem("err", IconText(Icon("bug"), "danger", "s", "Errors"), MetricIndicatorInline("0.4%", "of 12,400"))])
chart = Card([CardHeader("Time per request", "Milliseconds, median"), BarChart(["GET /a", "GET /b"], [Series("Before", [180, 410]), Series("After", [112, 205])])])
table = Card([CardHeader("Failures"), Table([Col("Test", ["login", "upload"]), Col("Runs", [3, 1], "number"), Col("State", [Tag("open", null, "sm", "danger"), Tag("fixed", null, "sm", "success")])])])
```
