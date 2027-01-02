```openui
$ask = false
root = Card([CardHeader("Seaside house", "Three nights, two people"), rooms, Buttons([Button("Change the dates", Action([@Set($ask, true)]), "primary")]), dates])
rooms = Table([Col("Room", ["Harbour", "Garden", "Attic"]), Col("Per night", [120, 95, 80], "number")])
dates = Modal("Change the dates", $ask, [Form("stay", Buttons([Button("Save", Action([@ToAssistant("Use the new dates"), @Set($ask, false)]), "primary"), Button("Cancel", Action([@Set($ask, false)]), "secondary")]), [FormControl("From", DatePicker("from", "single")), FormControl("Guest", Input("guest", "Name", "text"))])])
```
