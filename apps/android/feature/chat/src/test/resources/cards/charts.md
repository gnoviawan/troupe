```openui
root = Stack([kpis, chart, area, table])
kpis = OverviewCardBlock([OverviewCardItem("p50", IconText(Icon("gauge"), "info", "s", "Median"), MetricIndicatorInline("112 ms", "was 180 ms", {direction: "down", value: 38})), OverviewCardItem("err", IconText(Icon("bug"), "danger", "s", "Errors"), MetricIndicatorInline("0.4%", "of 12,400"))])
chart = Card([CardHeader("Time per request", "Milliseconds, median"), BarChart(["GET /a", "GET /b", "POST /c"], [Series("Before", [180, 410, 260]), Series("After", [112, 205, 150])], "stacked")])
area = Card([CardHeader("Visitors", "Per day"), AreaChart(["Mon", "Tue", "Wed", "Thu", "Fri"], [Series("New", [12, 30, 22, 41, 38]), Series("Back", [8, 12, 18, 20, 31])], "natural")])
table = Card([CardHeader("Failures"), Table([Col("Test", ["login", "upload"]), Col("Runs", [3, 1], "number"), Col("State", [Tag("open", null, "sm", "danger"), Tag("fixed", null, "sm", "success")])])])
```
