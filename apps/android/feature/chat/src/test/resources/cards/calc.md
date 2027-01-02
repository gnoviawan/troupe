Here is a calculator for the CI bill. Drag the sliders to try your own numbers.

```openui
root = Card([head, kpis, chart, controls, note], null, 4)
$prs = 40
$jobs = 12
$minutes = 9
$cached = 0
rate = 0.008
perDay = $prs * $jobs * $minutes * (1 - $cached / 100)
month = perDay * 22 * rate
full = $prs * $jobs * $minutes * 22 * rate
head = Row([Col([Title("CI cost calculator", "lg"), Text("What a busy repository pays for runners each month.", "sm", "muted")], 1), Spacer(), Button("Reset", @Reset($prs, $jobs, $minutes, $cached), "outline", null, "sm")], 3, "start")
kpis = Grid([k1, k2, k3], 3, 140, 3)
k1 = Card([Caption("Per month"), Title(@Format(month, "currency", 0), "xl")], "soft", 1, 3)
k2 = Card([Caption("Runner time per day"), Title(@Format(perDay / 60, "number", 0) + " h", "xl")], "soft", 1, 3)
k3 = Card([Caption("Saved by the cache"), Title(@Format(full - month, "currency", 0), "xl", "success")], "soft", 1, 3)
rows = @Each(@Range(1, 13), "m", {month: "M" + m, "Without cache": full * m, "With cache": month * m})
chart = Chart("area", rows, "month", ["Without cache", "With cache"])
controls = Grid([Slider($prs, 1, 200, 1, "Pull requests per day"), Slider($jobs, 1, 60, 1, "Jobs per pull request"), Slider($minutes, 1, 60, 1, "Minutes per job", " min"), Slider($cached, 0, 90, 5, "Time saved by caching", "%")], 2, 240, 5)
note = Text($cached == 0 ? "No cache yet. Move the last slider to see what one would save." : "A cache that saves **" + $cached + "%** keeps " + @Format(12 * (full - month), "currency", 0) + " in a year.", "sm")
```

The rate is $0.008 per minute for a standard Linux runner.
