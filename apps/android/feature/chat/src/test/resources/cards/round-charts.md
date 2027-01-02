```openui
root = Stack([pie, radar, dots, bar])
pie = Card([CardHeader("Tickets"), PieChart(["Low", "Medium", "High"], [12, 7, 3], "donut")])
radar = Card([CardHeader("Skills"), RadarChart(["Speed", "Power", "Range", "Comfort", "Price"], [Series("Bike A", [8, 5, 7, 6, 9]), Series("Bike B", [5, 9, 6, 8, 4])])])
dots = Card([CardHeader("Size and price"), ScatterChart([ScatterSeries("Flats", [Point(30, 200), Point(55, 340), Point(80, 420)]), ScatterSeries("Houses", [Point(90, 510), Point(140, 760)])], "Square metres", "Thousands")])
bar = Card([CardHeader("Disk"), SingleStackedBarChart(["Rust", "Media", "Free"], [150, 100, 40])])
```
