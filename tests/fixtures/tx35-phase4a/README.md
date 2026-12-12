# The TX-35 program as phase 4a wrote it

`rack_two_tools.nc` is what `patio-gcode tests/data/rack_two_tools.project.json --machine <folder> -o …` wrote at the end of
phase 4a (commit dd8dd5e), with the folder made of `machine.json` (the project's two tools in the rack as T11 and T10) and
`post.toml` (the TX-35 manifest exactly as the spec,
[original post specification](https://github.com/JelmerV/PatioCNC/blob/687b9fd7bc12af22955f4b18b79ab21db092ee7c/docs/devlog/post-processors-and-machines/spec.md), showed it then). Bytes as written: CRLF on every line.

It is unsafe on the real machine, which is why it is kept: phase 4b's checks must refuse it (`tests/tx35.rs`).

- `G0Z5.000` before the first `M06T11` / `G43H11`: a work Z move with no length offset;
- `G0X78.413Y21.588Z5.000` right after each tool change: X, Y and Z together from the changer's height;
- `M5` / `M5` before `M06T10` and an `M5` before the first `M06T11`, when the spindle never ran;
- `S12000M03` and `M3 S12000`: the spindle started twice for one tool;
- `G0Z5.000` at the end: the park writes the height it is at, not a park height.

Do not regenerate it: it is the record of the old output.
