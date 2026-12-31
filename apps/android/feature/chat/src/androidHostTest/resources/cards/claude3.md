Here it is.

```openui
root = Col([title, intro, controls, drawing, stats, quiz])
$front = "50"
$rear = 17
$angle = 0
$q1 = ""
$q2 = ""
title = Title("How a bicycle gear works", "lg")
intro = Text("One pedal turn pulls as many chain links as the front ring has teeth. The rear cog turns once for every *its own* number of teeth pulled, so the wheel turns **front ÷ rear** times per pedal turn.", "sm")
controls = Card([Row([Label("Front chainring"), Spacer(), SegmentedControl($front, ["34", "50"])]), Slider($rear, 11, 32, 1, "Rear cog teeth"), Slider($angle, 0, 360, 15, "Turn the pedals", "°")])
ft = $front == "50" ? 50 : 34
ratio = ft / $rear
rf = ft * 0.9
rr = $rear * 0.9
wheelAngle = $angle * ratio
drawing = Svg([wheel, chainTop, chainBot, ring, cog, crank, spoke, Circle(65, 75, 3, "ink"), Circle(190, 75, 3, "ink"), SvgText(ft + " teeth", 65, 147, 9, "muted", "middle"), SvgText($rear + " teeth", 190, 147, 9, "muted", "middle")], "0 0 260 150", "Chainring, chain, rear cog and wheel; the crank and a wheel spoke rotate as the pedals turn", "100%")
wheel = Circle(190, 75, 60, null, "faint", 3)
ring = Circle(65, 75, rf, null, "chart1", 4)
cog = Circle(190, 75, rr, null, "chart2", 4)
chainTop = Line(65, 75 - rf, 190, 75 - rr, "muted", 2)
chainBot = Line(65, 75 + rf, 190, 75 + rr, "muted", 2)
crank = G([Line(65, 75, 65, 61 - rf, "ink", 4), Circle(65, 61 - rf, 5, "chart3")], "rotate(" + $angle + " 65 75)")
spoke = G([Line(190, 75, 190, 15, "chart2", 2), Circle(190, 15, 4, "chart2"), Circle(190, 75 - rr, 3, "chart2")], "rotate(" + wheelAngle + " 190 75)")
stats = Grid([stat1, stat2, stat3], 3)
stat1 = Card([Caption("Gear ratio"), Title(@Format(ratio, "number", 2), "lg"), Badge(ratio < 1.6 ? "Easy: climbing" : ratio < 2.8 ? "Medium" : "Hard: speed", ratio < 1.6 ? "success" : ratio < 2.8 ? "info" : "warning")], "soft")
stat2 = Card([Caption("Wheel turns so far"), Title(@Format($angle / 360 * ratio, "number", 2), "lg"), Caption("for " + $angle + "° of pedalling")], "soft")
stat3 = Card([Caption("Distance per pedal turn"), Title(@Format(ratio * 2.1, "number", 1) + " m", "lg"), Caption("700c wheel ≈ 2.1 m around")], "soft")
quiz = Card([Title("Quick check", "md"), RadioGroup($q1, [{value: "big", label: "A bigger rear cog"}, {value: "small", label: "A smaller rear cog"}], "1. To climb a steep hill with less effort, shift to…"), fb1, RadioGroup($q2, ["0.5", "2", "25"], "2. Front 50 teeth, rear 25 teeth: how many times does the wheel turn per pedal turn?", "pills"), fb2, Celebration($q1 == "big" && $q2 == "2")])
fb1 = $q1 == "" ? null : $q1 == "big" ? Text("Right: a bigger cog lowers the ratio, so each pedal turn moves you less but needs less force.", "sm", "success") : Text("Not quite: a smaller cog raises the ratio and makes each turn harder. Try both with the slider.", "sm", "danger")
fb2 = $q2 == "" ? null : $q2 == "2" ? Text("Right: 50 ÷ 25 = 2 wheel turns.", "sm", "success") : Text("Not quite: divide the front teeth by the rear teeth.", "sm", "danger")
```
