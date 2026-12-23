# Robin feeder

A hanging bird feeder shaped like a robin, about 240 mm wide, 270 mm high and 245 mm deep. Its wings are the roof and slide up to fill it, its feet are the tenons of the tray, and its beak is the end of the ridge pole. There are no screws in it.

![The feeder from the front](front.jpg)

| ![The back, with a wreath and lettering](back.jpg) | ![The right wing slid up](open.jpg) | ![The parts](parts.jpg) |
|---|---|---|
| The back | A wing slides up to fill it | The parts |

These are renders. The wooden parts are the simulated cuts of the projects below; the grain, colours, seed and cord are for the picture. **The feeder has not been cut in wood yet.**

## Files

Every board fits a machine with 300 × 200 mm of travel. The times are PatioCNC's estimates with the starter tools.

| Project | Board (mm) | Time | What it shows of PatioCNC |
|---|---|---|---|
| [0-fit-test](0-fit-test.patio) | scrap 170 × 100 × 12 | 4 min | All the joints on one scrap. Cut this first |
| [1-panel-inside](1-panel-inside.patio), cut twice | 300 × 200 × 12 | 2 × 12 min | Pockets with dogbones, helical bores, locating holes to turn the board over |
| [2-front-robin](2-front-robin.patio) | the first panel, turned over, and red wood 180 × 146 × 5 | 10 + 3 min | Native curves, a linked inlay with its own blank, V-carving, stroke carving, a chamfer |
| [3-back-wreath](3-back-wreath.patio) | the second panel, turned over | 17 min | Editable V-carved lettering, leaves, stems that fade out |
| [4-wing-right](4-wing-right.patio) | 260 × 200 × 12 | 34 min | 3D relief, quills carved along a ramp, tabs placed by hand |
| [5-wing-left](5-wing-left.patio) | 260 × 200 × 12 | 31 min | The same for the narrower wing |
| [6-tray](6-tray.patio) | 300 × 200 × 12 | 23 min | A pocket with an island, live arrays of drain holes, toes |
| [7-panes](7-panes.patio) | acrylic 260 × 200 × 3 | 4 min | Both panes |

You also need a 12 mm dowel of 267 mm, four 6 mm dowels, 1.2 m of cord and waterproof glue. The cutters are a 6 mm and a 1/8″ flat end mill, a 60° V-bit and a 6 mm ball nose.

The notes in each project give its order of work. Turning the board over is in 1-panel-inside, gluing in the breast in 2-front-robin, and putting it all together in 7-panes.

## Changing it

Words, curves, leaves and holes can be edited in the app. Sizes that several parts share are in [design.rs](../../robin_feeder/design.rs). After a change there:

```bash
cargo run --example robin_feeder                       # writes the projects again
cargo test --test integration robin_feeder::           # the parts still fit in the simulated cuts
```

[robin-feeder-render.py](../../../scripts/robin-feeder-render.py) makes the pictures.
