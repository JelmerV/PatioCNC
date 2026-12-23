# Example projects

Open them with File → Open in PatioCNC.

- [Diamond inlay sign](../../website/gallery/diamond-inlay-sign.project.json) pairs a live Tile Fill of V-carved diamonds with a circular, linked inlay that fills the white areas of the PatioCNC mark. The plug cuts from a separate blank, and the outer profile leaves four holding tabs. It also opens from Generate → Sample projects. [3D preview](../../website/gallery/diamond-inlay-sign.png)
- `oval-sign.project.json`: an oval plate (260 × 170 × 15 mm wood). "PatioCNC" is V-carved in the middle (60° V-bit), and "design and CAM" and "free open source software" follow the inside of the oval (30° engraving bit). A fine border line is engraved, and the oval is cut out last with four holding tabs. The text is stored as outlines, so it looks the same without the fonts (Inter SemiBold and Inter Regular, bundled in `assets/fonts/`). `cargo run --release --example ovalsign` built the plate with PutiaCNC's words and fonts; `cargo run --release --example gallery -- --relay-oval-sample` re-lays that lettering as PatioCNC's.
- [Robin feeder](robin-feeder/README.md): a hanging bird feeder shaped like a robin, in eight projects with an inlaid breast, a roof of carved feathers that slides up for filling, and glued joints without screws. `cargo run --example robin_feeder` writes the files.
