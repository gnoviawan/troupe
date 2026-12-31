```openui
days = ["1 Dec", "2 Dec", "3 Dec", "4 Dec", "5 Dec", "6 Dec", "7 Dec", "8 Dec", "9 Dec", "10 Dec", "11 Dec", "12 Dec", "13 Dec", "14 Dec"]
root = Stack([grouped, line, gain, wide, rings, half, pie, radar, sizes])
grouped = Card([CardHeader("Grouped"), BarChart(["Quarter one", "Quarter two"], [Series("Planned", [120, 90]), Series("Spent", [80, 140])], "grouped", "Quarter", "Thousand euros")])
line = Card([CardHeader("A long line"), LineChart(days, [Series("Visits", [1200, 1500, 900, 2300, 4100, 3900, 1200, 1800, 2600, 3100, 2900, 5200, 6100, 5800]), Series("Sales", [200, 210, 190, 260, 400, 380, 160, 240, 300, 320, 310, 500, 640, 600])], "linear", "Day", "Count")])
gain = Card([CardHeader("Gain and loss"), BarChart(["January", "February", "March", "April", "May", "June"], [Series("Result", [12, -8, 5, -14, 20, 3])])])
wide = Card([CardHeader("Rows"), HorizontalBarChart(["A country with a long name", "Peru", "Oman"], [Series("Men", [31, 12, 9]), Series("Women", [29, 14, 7])], "stacked")])
rings = Card([CardHeader("Rings"), RadialChart(["Move", "Exercise", "Stand"], [82, 54, 100])])
half = Card([CardHeader("Half a donut"), PieChart(["Yes", "No", "Undecided"], [48, 40, 12], "donut", "semiCircular")])
pie = Card([CardHeader("Eight parts"), PieChart(["Rent", "Food", "Travel", "Phone", "Books", "Music", "Gifts", "Coffee"], [900, 420, 180, 60, 45, 30, 25, 22])])
radar = Card([CardHeader("Eight spokes"), RadarChart(["Communication", "Speed", "Accuracy", "Teamwork", "Planning", "Creativity", "Endurance", "Listening"], [Series("Now", [6, 8, 7, 5, 4, 9, 6, 7]), Series("Goal", [8, 8, 9, 8, 7, 9, 8, 9])])])
sizes = Card([CardHeader("Bubbles"), ScatterChart([ScatterSeries("Cities", [Point(3, 40, 9), Point(8, 62, 21), Point(14, 71, 4), Point(22, 80, 1)])], "Millions of people", "Percent online")])
```
