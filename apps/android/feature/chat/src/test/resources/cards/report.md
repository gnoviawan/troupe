```openui
root = Card([head, call, steps, lines, asks, tags], [{title: "The paper", url: "https://example.com/p"}])
head = InlineHeader("Findings", "From three runs")
call = Callout("info", "Note", "It was quick.")
steps = Steps([StepsItem("Open", "The door"), StepsItem("Close", "It again")])
lines = ListBlock([ListItem("One", "The first", null, "Open", Action([@ToAssistant("One")]))], "number", "small")
asks = FollowUpBlock([FollowUpItem("And then?")])
tags = Stack([Tag("New", null, "sm", "info"), Tag("Plain")], "row")
```
