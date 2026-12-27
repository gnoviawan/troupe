The payment on a loan follows from one formula.

```openui
root = Card([CardHeader("Loan payment", "Fixed rate, paid monthly"), body, steps])
body = MarkDownRenderer("The monthly payment is\n\n$$M = P \\frac{r(1+r)^n}{(1+r)^n - 1}$$\n\nwhere **P** is the loan, **r** the monthly rate and **n** the number of months.")
steps = MarkDownRenderer("Over all months:\n\n$$\\sum_{k=1}^{n} \\frac{M}{(1+r)^k} = P$$")
```
