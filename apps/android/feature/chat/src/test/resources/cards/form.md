```openui
root = Card([form])
form = Form("visit", Buttons([Button("Book", null, "primary"), Button("Skip", Action([@ToAssistant("Skip it")]), "secondary")]), [who, size, days, extras, news, colour, plan])
who = FormControl("Your name", Input("who", "Name", "text", {required: true}), "As on the ticket")
size = FormControl("Party", Slider("size", "discrete", 1, 9, 1, [2]))
days = FormControl("Stay", RadioGroup("days", [RadioItem("One night", "", "1"), RadioItem("A week", "Seven nights", "7")], "1"))
extras = FormControl("Extras", CheckBoxGroup("extras", [CheckBoxItem("Breakfast", "", "food", true), CheckBoxItem("Parking", "", "car")]))
news = SwitchGroup("news", [SwitchItem("Send me news", "", "mail")])
colour = FormControl("Colours", Chips("colour", "multiple", [ChipItem("r", "Red"), ChipItem("b", "Blue")], null, ["b"]))
plan = FormControl("Plan", OptionCards("plan", "single", [OptionCard("s", "Simple", "Room only", Icon("bed")), OptionCard("f", "Full", "All meals")]))
```
