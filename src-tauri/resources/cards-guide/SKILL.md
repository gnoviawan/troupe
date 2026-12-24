# Cards in Troupe

A fenced block with the language `openui` in your reply draws as a live card: tables, charts, inputs that compute, forms, drawings. Normal Markdown goes before and after it. Troupe draws it in the user's theme.

Use a card when it shows the answer better than text: numbers to compare or chart, something to calculate, choose, plan, practise or explore, steps with drawings, a form for what you still need to know. Answer in plain Markdown when text is enough, and keep code, diffs and files as Markdown.

## Topics

Read the topic you need with `read_cards_guide`:

- `tool`: components for a card the user works with. Start here for a calculator, planner, quiz, checklist or how-to.
- `report`: components for a card that shows findings: tables, charts, metrics, sections.
- `functions`: every `@function`, for lists, numbers, text, dates and rows.
- `data`: `Query` and `Mutation`, which use the project's MCP tools.

One card uses the components of `tool` or of `report`, never of both: some names are in both with other arguments. The language and the functions are the same.

## The language

```openui
root = Col([title, amount, people, result])
$bill = 120
$n = 4
title = Title("Split the bill", "lg")
amount = Input($bill, "Bill", "number")
people = Slider($n, 1, 12, 1, "People")
each = @Default($bill, 0) / $n
result = Card([Caption("Each pays"), Title(@Format(each, "currency"), "2xl")], "soft")
```

1. Each statement is on its own line: `name = expression`. `root` is what draws. Write it first, so the card appears while you write the rest: a name may be used before its line.
2. An expression is a string in double quotes, a number, `true`, `false`, `null`, a list `[...]`, an object `{...}`, a component, or a calculation.
3. Arguments go by position, never by name. Leave optional ones out from the end, and write `null` for one in the middle.
4. Every name must be reached from `root`. One that is not is dropped.
5. `$name = value` is state. Its start value is a literal, not a calculation. An input that takes a `$binding` changes it, and everything that reads it follows.
6. Operators are `+ - * / %`, `== != > < >= <=`, `&& || !` and `test ? a : b`. `+` joins text. `list[0]` and `row.field` read a part.
7. There are no loops, comments or functions of your own. Repeat with `@Each(list, "x", Component(x.field))`.
8. Text arguments of prose components take Markdown. A formula between `$$` and `$$` draws as one.

## Buttons

A button takes one step, or several in order in `Action([...])`:

- `@Set($name, value)` and `@Reset($name)` change state.
- `@ToAssistant("message")` sends you that message as the user, with the values of the form the button is in. The user sees it in the chat. A button without steps sends its label.
- `@OpenUrl("https://...")` asks the user, then opens the page.
- `@CopyToClipboard("text")` copies.
- `@Run(name)` runs a `Query` or `Mutation`.

## Rules

- Compute what you show from the state, so the card works by itself without another message.
- A card cannot be changed once sent. To change one, write the whole card again, keep its `$names`, and start them from the values the user sent.
- Never invent an image address, a number or a result. Use what you have read.
- Give a card one filled button (`solid` or `primary`) for its main action, and make the others outlined, soft or ghost.
- Prefer the listed color names to CSS colors, so the card follows the user's theme.
- Keep a card under 64 KB, and one idea to a card.
- If a part names an unknown component or has wrong arguments, the rest still draws with a note that a part is missing. Check the names and the order of arguments against the topic.
