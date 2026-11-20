# Strong CSV fixtures

Three files are byte-exact copies of MIT-licensed exports. The fourth file is
synthetic and was written for this crate.

| File | Layout | Source | License |
|---|---|---|---|
| `strong-sample.csv` | Strong B, comma, 12 columns | [AlexandrosKyriakakis/StrongAppAnalytics `Data/strong.csv` @ `1e1e371d9d9b4e3adecd0d8a783199f009ef9d4c`](https://github.com/AlexandrosKyriakakis/StrongAppAnalytics/blob/1e1e371d9d9b4e3adecd0d8a783199f009ef9d4c/Data/strong.csv) | MIT, Copyright 2021 Alexandros Kyriakakis. See `LICENCE-StrongAppAnalytics`. Git blob `4a98b454237575318f9a2c1c241f938f9c165147`. |
| `strong-sample-semicolon-metric.csv` | Strong C, semicolon, kilograms and meters | [DaKheera47/strong-statistics `data_sample/sample_strong.csv` @ `a2821e215288f12a26afcbe2aa097b584d7b82fd`](https://github.com/DaKheera47/strong-statistics/blob/a2821e215288f12a26afcbe2aa097b584d7b82fd/data_sample/sample_strong.csv) | MIT, Copyright 2025 strong-statistics Contributors. See `LICENSE-strong-statistics`. Git blob `d9b8dfd5375e6fbc2a670301152cc884d528a1af`. |
| `strong-sample-comma-10col.csv` | Strong D, comma, 10 columns | [DaKheera47/strong-statistics `data_sample/sample_strong.csv` @ `60adc118f2eeb16b332a9327df090e3a9ba21759`](https://github.com/DaKheera47/strong-statistics/blob/60adc118f2eeb16b332a9327df090e3a9ba21759/data_sample/sample_strong.csv) | MIT, same `LICENSE-strong-statistics`. Git blob `ab0ee277ca094c0329836c05bb5b9ee1f5163b2c`. |
| `strong-c-setcodes-synthetic.csv` | Strong C, CRLF, synthetic | Written here. Not a copy of any export. | MIT OR Apache-2.0, same as this repository. |

`strong-c-setcodes-synthetic.csv` uses the Strong C header and includes warmup
rows, drop rows, a failure row, rest-timer rows, exercise-note rows, a fully
empty set, a repeated set number, a warmup after working sets, a multiline
workout note, a URL, U+00A0, and a tab. It does not reproduce the pastebin
excerpt that those structures were checked against.

Round-trip tests call the importer with `Europe/London`. Strong B and D also
get `weight_unit = kg` and `distance_unit = m`. Those units are the caller's
choice for layouts whose files do not name a unit.
