The payment on a loan follows from one formula.

```openui
root = Card([Title("Loan payment"), body, loan, where, steps, inline])
body = Text("The monthly payment is")
loan = Math("M = P \\frac{r(1+r)^n}{(1+r)^n - 1}")
where = Text("where $P$ is the loan, $r$ the monthly rate and $n$ the number of months.")
steps = Text("Over all months:\n\n$$\\sum_{k=1}^{n} \\frac{M}{(1+r)^k} = P$$")
inline = Math("\\frac{r}{12} < 1\\%", true)
```
