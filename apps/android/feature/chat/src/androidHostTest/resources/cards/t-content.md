Here it is.

```openui
$n = 0
root = Card([Title("Learn the tides", "lg"), Markdown("### Why it happens\nThe **moon** pulls the sea.\n\n- Two highs a day\n- Two lows a day\n\n> Spring tides are the largest."), Quote("Time and tide wait for no man.", "Geoffrey Chaucer"), List([ListItem("Low", "0.4 m", "06:10"), ListItem("High", "3.9 m", "12:25"), ListItem("Low", "0.5 m", "18:40")], "none", true), Carousel([Flashcard("Neap tide", "The smallest range", "Tap to turn"), Flashcard("Spring tide", "The largest range"), Flashcard("Slack water", "No current")], 220), Code("let range = high - low;", "rust"), Text([Icon("clock", "sm"), " 25 min, ", Badge("Easy", "success"), " with ", Math("h = 3.5", true)]), Image("https://example.invalid/sea.jpg", "The bay at low tide", 2.4)], null, 4)
```
