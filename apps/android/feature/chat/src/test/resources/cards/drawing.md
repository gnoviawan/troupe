```openui
$turn = 20
root = Card([Title("Two gears", "lg"), Text("The small gear has half the teeth, so it turns twice as fast.", "sm", "muted"), drawing, Slider($turn, 0, 360, 1, "Turn", "°")], null, 4)
drawing = Svg([big, small, SvgText("40 teeth", 90, 172, 9, "muted", "middle"), SvgText("20 teeth", 194, 172, 9, "muted", "middle")], "0 0 260 180", "Two gears that mesh", "100%")
big = G([Circle(90, 85, 60, null, "chart1", 3), Line(90, 85, 90, 30, "chart1", 4), Circle(90, 85, 6, "chart1")], "rotate(" + $turn + " 90 85)")
small = G([Circle(182, 85, 30, null, "chart2", 3), Line(182, 85, 182, 60, "chart2", 4), Circle(182, 85, 5, "chart2")], "rotate(" + (0 - $turn * 2) + " 182 85)")
```
