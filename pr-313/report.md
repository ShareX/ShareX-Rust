# Parity report

Reference `cs`, port `rs`. Threshold 8.

5 screens: 0 identical, 5 differ, 0 missing.

| Screen | Result | Pixels differing | Areas | Notes |
|---|---|---:|---:|---|
| `gradient` | differs | 0.122% | 27 |  |
| `grayscale` | differs | 0.100% | 19 |  |
| `motion` | differs | 59.080% | 86 |  |
| `pattern` | differs | 0.116% | 24 |  |
| `rgb` | differs | 0.115% | 31 |  |

## `gradient`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![gradient](gradient/compare.png)

Largest areas, zoomed:

![gradient](gradient/focus-1.png)


## `grayscale`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![grayscale](grayscale/compare.png)

Largest areas, zoomed:

![grayscale](grayscale/focus-1.png)


## `motion`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![motion](motion/compare.png)


## `pattern`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![pattern](pattern/compare.png)

Largest areas, zoomed:

![pattern](pattern/focus-1.png)


## `rgb`

Reference (blue) | port (green) | difference (magenta, boxed; orange edge: rows that only moved)

![rgb](rgb/compare.png)

Largest areas, zoomed:

![rgb](rgb/focus-1.png)

