Here it is.

```openui
$city = ""
$nights = 2
$room = "dbl"
$pay = "Card"
$view = "sea"
$day = "2026-12-28"
$done = true
$note = ""
$left = 90
root = Card([Row([Title("Book a stay", "lg"), Badge("Draft", "warning", "pencil"), Spacer(), IconButton("share-2", @Reset($city), "Start over", "outline"), IconButton("trash-2", @Reset($note), "Clear the note", "ghost")], 2), Grid([Input($city, "City", "text", "Where to?", {required: true}), Input($nights, "Nights", "number"), Select($room, [{value: "sgl", label: "Single"}, {value: "dbl", label: "Double"}], "Room"), DatePicker($day, "From")], 2, 220, 4), RadioGroup($pay, ["Card", "Cash", "Transfer"], "Pay with", "pills"), RadioGroup($view, [{value: "sea", label: "Sea", description: "Balcony, 20 more a night"}, {value: "town", label: "Town", description: "Quiet side"}], "View", "cards"), Checkbox($done, "Passport packed", true), TextArea($note, "Note", "Anything else?"), Timer($left, "Price held for"), Row([Popover("Why so cheap?", "It is low season until March."), Link("House rules", "https://example.com/rules")], 4), Divider(), Row([Button("Book", @ToAssistant("Book it"), "solid", null, null, "check"), Button("Compare", null, "outline"), Button("Later", null, "soft"), Button("Drop it", null, "ghost", "danger")], 2)], null, 4)
```
