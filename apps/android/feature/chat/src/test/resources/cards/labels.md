```openui
root = Card([Title("Force on a slope"), art])
art = Svg([ramp, block, up, axis, mirrored], "0 0 240 160", "A block on a slope of 45 degrees")
ramp = Polygon("20,140 160,140 160,0", "surface", "border", 1)
block = G([Rect(-14, -28, 28, 28, "chart1", null, 1, 1, 3), SvgText("Block", 0, -34, 11, "ink", "middle", "semibold")], "translate(90 70) rotate(-45)")
up = G([Line(0, 0, 44, 0, "chart2", 3), Path("M44 0 L36 -5 L36 5 Z", "chart2"), SvgText("uphill pull", 22, -6, 9, "chart2", "middle")], "translate(108 52) rotate(-45)")
axis = G([SvgText("height in metres", 0, 0, 9, "muted", "middle")], "translate(178 70) rotate(90)")
mirrored = G([SvgText("half size", 0, 0, 18, "muted", "start")], "translate(20 24) scale(0.5)")
```
