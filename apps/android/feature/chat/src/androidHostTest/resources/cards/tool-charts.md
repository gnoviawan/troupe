```openui
rows = [{m: "Jan", Web: 40, App: 24, Shop: 12}, {m: "Feb", Web: 52, App: 31, Shop: 9}, {m: "Mar", Web: 47, App: 38, Shop: 17}]
root = Col([Grid([Card([Title("Stacked bars"), Chart("bar", rows, "m", ["Web", "App", "Shop"], "number", true, 180)]), Card([Title("Donut"), Chart("donut", rows, "m", ["Web"])]), Card([Title("Lines"), Chart("line", rows, "m", ["Web", "App"])]), Card([Title("Scatter"), Chart("scatter", [{x: 1, y: 3}, {x: 4, y: 7}, {x: 6, y: 5}], "x", ["y"])])], 2, 260, 4), Card([Title("Table with parts"), Table(["Plan", "Seats", "State"], [["Free", 1, Badge("on", "success")], ["Team", 12, Badge("trial", "info")], ["Old", 0, Badge("off", "danger")]])])], 4)
```
