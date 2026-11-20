# Hevy CSV fixtures

| File | What it is | Source | License |
|---|---|---|---|
| `hevy-sample.csv` | Hevy kg export, excerpt of five workouts | [DaKheera47/strong-statistics `data_sample/sample_hevy.csv` @ `60adc118f2eeb16b332a9327df090e3a9ba21759`](https://github.com/DaKheera47/strong-statistics/blob/60adc118f2eeb16b332a9327df090e3a9ba21759/data_sample/sample_hevy.csv) | MIT, Copyright 2025 strong-statistics Contributors. See `LICENSE-strong-statistics`. Physical lines 1 and 2–26, 76–99, 260–283, 1085–1109, 2169–2177, copied without changing those lines. Git blob `e3c87df5b762cb25a48a0557cc81d1c7ebd37a63`. |
| `hevy-sample-descriptions.csv` | Hevy kg export, full file, with workout descriptions and emoji titles | [mouadja02/Hevy-Coach `workout_data.csv` @ `8ee0b60fc8d94af897fa128622237656582a0286`](https://github.com/mouadja02/Hevy-Coach/blob/8ee0b60fc8d94af897fa128622237656582a0286/workout_data.csv) | MIT, Copyright 2025 Mouad Jaouhari. See `LICENSE-Hevy-Coach`. Byte-exact. |
| `hevy-sample-lbs-synthetic.csv` | Synthetic Hevy lb/miles file. `set_type` includes `garbage` and `drop_set`, which are not Hevy values | [gossamr/swift-workout-importer `Tests/WorkoutImporterTests/Fixtures/hevy-example.csv` @ `5db7790a1955cf03a73b5451a88092fbde55c43d`](https://github.com/gossamr/swift-workout-importer/blob/5db7790a1955cf03a73b5451a88092fbde55c43d/Tests/WorkoutImporterTests/Fixtures/hevy-example.csv) | MIT, Copyright 2026 gossamr. See `LICENSE-gossamr`. Byte-exact. Used to reject the file, then a test rewrites the illegal `set_type` values and round-trips `lbs` / `mi`. |

Round-trip tests pass `Europe/London` and do not pass a weight or distance unit. Hevy names those units in the column headers.
