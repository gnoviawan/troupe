Two ways to spend the week. Pick one and I will plan the days.

```openui
$plan = "coast"
$people = 2
nights = $plan == "coast" ? 6 : 4
night = $plan == "coast" ? 84 : 120
total = nights * night + $people * 160
root = Card([head, pick, days, Slider($people, 1, 8, 1, "People"), sums, costs, go], null, 4)
head = Row([Icon("map-pin"), Title("A week in Java", "lg"), Spacer(), Badge("Dry season", "success")], 2, "center")
pick = SegmentedControl($plan, [{value: "coast", label: "Coast"}, {value: "hills", label: "Hills"}], true)
days = List([ListItem("Arrive in Semarang", "Old town on foot", "1"), ListItem($plan == "coast" ? "Karimunjawa by ferry" : "Dieng by car", "Leave before seven", "2"), ListItem("Back to Jakarta", "The night train", "3")], "number", true)
sums = Grid([Card([Caption("Nights"), Title("" + nights, "xl")], "soft", 1, 3), Card([Caption("In all"), Title(@Format(total, "currency", 0), "xl")], "soft", 1, 3)], 2, 120, 3)
costs = Table(["What", "Where to book", "Each", "Nights", "Sum"], [["Room", "Any site with free cancelling", night, nights, night * nights], ["Travel", "At the station, one day ahead", 160, 1, $people * 160]])
go = Row([Button("Plan this trip", @ToAssistant("Plan the " + $plan + " trip for " + $people), "solid"), Button("Start over", @Reset($plan, $people), "ghost")], 2)
```

Prices are from last month.
