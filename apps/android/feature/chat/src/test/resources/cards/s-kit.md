Here it is.

```openui
root = Card([Title("Trip", "sm"), Text("Small print", "xs"), Caption("As of today"), Label("Pick"), badges, link, list, more, days, go, fold, note])
badges = Row([Badge("Early", "info"), Badge("Late", "purple")])
link = Link("Read more", "https://example.com/a")
list = List(["First", "Second"], "number")
more = Popover("What is this?", ["A trip."])
days = RadioGroup($days, ["1", "2"], "Days", "pills")
$days = "1"
go = Row([Button("Go"), IconButton("plus", Action([@Set($days, "2")]), "Add"), IconButton("minus", Action([@Set($days, "1")]), "Less", "ghost")])
fold = Pressable([Text("Whole tile")], Action([@Set($days, "2")]), true)
note = Checkbox($coat, "Pack a coat")
$coat = false
```
