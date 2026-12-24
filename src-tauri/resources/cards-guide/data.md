# Live data

A card may use the tools of the MCP servers installed in the user's project, through Troupe. Use only tools you can see in this chat or know the project has, with the argument names of their schema. Try the tool yourself first, so you know the shape of its result. A card cannot call Troupe's own tools or your client's.

A tool is named as you see it: `mcp__<server>__<tool>`, or `<server>.<tool>`.

## Read

```
issues = Query("mcp__github__list_issues", {repo: "acme/app", state: $state}, {items: []}, 60)
```

- The arguments are the tool, its arguments, what to show until it answers, and optionally how many seconds until it reads again (at least 10).
- It runs by itself when your reply is complete, and again when a `$variable` in its arguments changes.
- Only a tool its server marks as read-only runs by itself. For any other the card asks the user first, each time.
- Read the result with dots: `issues.items.title` is the title of every item. The result is the tool's structured result, or its text read as JSON.
- `@Run(issues)` in a button reads it again.
- `issues` is the result itself and has no status. While it reads, and when it fails, the card says so by itself and offers to try again.

## Change something

```
close = Mutation("mcp__github__close_issue", {number: $number})
root = Col([Button("Close it", Action([@Run(close), @Run(issues)])), close.status == "error" ? Text(close.error, "sm", "danger") : null])
```

- A `Mutation` runs only from a button. Unless the tool is read-only, the user sees its name and arguments and has to allow it.
- `close.status` is "idle", "loading", "success" or "error". `close.data` is the result and `close.error` the reason.
- The steps after `@Run(close)` wait for it, and do not run when it fails.
- Give the value inputs a sensible check first, for example `rules` of a field or a `disabled` button.

`Query` and `Mutation` results are plain names, never `$names`.
