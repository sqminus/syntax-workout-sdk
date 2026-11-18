# 2026-06-02 Streams

type: run
distance: 2km
source: syntax

## Running
- 2km × 10:00

```streams:heartrate
0,120;5,130;10,140
```

```streams:speed
0,3.0;5,3.1;10,3.2
```

```streams:position
0,0.0000,0.0000,10;5,0.0001,0.0001,11
```

```laps
| # | Name | Distance | Duration | Avg HR | Trigger |
|---|------|----------|----------|--------|---------|
| 1 | km 1 | 1000m | 5:00 | 125 | distance |
| 2 | km 2 | 1000m | 5:00 | 135 | manual |
```

---
*syntax*
