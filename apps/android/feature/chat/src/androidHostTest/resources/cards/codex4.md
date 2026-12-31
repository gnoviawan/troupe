Here it is.

```openui
root = Col([header,filters,summary,confirmation,feedback,issueList])
$search = ""
$label = "All labels"
$sort = "newest"
$selected = 0
issues = Query("mcp__github__list_issues",{repo:"acme/shop",state:"open"},{items:[]},60)
close = Mutation("mcp__github__close_issue",{repo:"acme/shop",number:$selected})
header = Row([Col([Title("Open issues","lg"),Caption("acme/shop")],1),Spacer(),IconButton("refresh-cw",@Run(issues),"Refresh issues")])
labels = @Unique(@Flatten(issues.items.labels))
filters = Col([Input($search,"Search issues","text","Title or issue number"),Grid([Select($label,@Prepend(labels,"All labels"),"Label"),Select($sort,[{value:"newest",label:"Recently updated"},{value:"oldest",label:"Least recently updated"},{value:"number",label:"Issue number"}],"Sort by")],2)],3)
indexed = @Each(issues.items,"i",{number:i.number,title:i.title,labels:i.labels,updated_at:i.updated_at,match:@Includes(@Lower(i.title + " #" + i.number),@Lower(@Trim($search))) && ($label == "All labels" || @Includes(i.labels,$label))})
filtered = @Filter(indexed,"match","==",true)
rows = @Sort(filtered,$sort == "number" ? "number" : "updated_at",$sort == "newest" ? "desc" : "asc")
current = @Find(issues.items,"number",$selected)
summary = Row([Badge(@Count(rows) + " of " + @Count(issues.items) + " open","info"),Spacer(),Button("Clear filters",Action([@Reset($search),@Reset($label),@Reset($sort)]),"ghost",null,"sm")])
confirmation = $selected != 0 && current != null ? Card([Row([Icon("alert-triangle","md","warning"),Title("Close issue #" + $selected + "?","md")],2),Text(current.title,"sm",null,"semibold"),Caption("This will close the issue in acme/shop on GitHub."),Row([Button("Confirm close",Action([@Run(close),@Set($selected,0),@Run(issues)]),"solid","danger","md","check",close.status == "loading"),Button("Cancel",@Set($selected,0),"outline",null,"md",null,close.status == "loading")])],"soft") : null
feedback = close.status == "error" ? Text("Could not close the issue. " + close.error,"sm","danger") : close.status == "loading" ? Text("Closing issue…","sm","muted") : close.status == "success" && $selected == 0 ? Badge("Issue closed","success","check-circle") : null
issueList = issues.status == "error" ? Card([Text("Could not load issues. " + issues.error,"sm","danger"),Button("Retry",@Run(issues),"outline")]) : issues.status == "loading" && @Count(issues.items) == 0 ? Caption("Loading open issues…") : @Count(rows) == 0 ? Card([Text(@Count(issues.items) == 0 ? "No open issues." : "No issues match these filters.","sm","muted")]) : Col(@Each(rows,"i",Card([Row([Badge("#" + i.number,"neutral"),Spacer(),Caption("Updated " + @FormatDate(i.updated_at,"date"))]),Text(i.title,"md",null,"semibold"),@Count(i.labels) > 0 ? Row(@Each(i.labels,"l",Badge(l,"info")),1,null,null,true) : Caption("Unlabelled"),Row([Button("View issue",@OpenUrl("https://github.com/acme/shop/issues/" + i.number),"outline",null,"sm","external-link"),Spacer(),Button($selected == i.number ? "Selected" : "Close issue",@Set($selected,i.number),"outline","danger","sm","circle-check",$selected == i.number || close.status == "loading")])])),3)
```
