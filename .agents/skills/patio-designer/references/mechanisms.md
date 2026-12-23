# Moving parts and generators

Lessons from the [star map](../../../../website/gallery/star-map.html) and the [iris box](../../../../website/gallery/iris-box.html). Take what helps. Another mechanism may need another approach.

## Parts that move

- **Let the material choose the mechanism.** Thin metal bends, wood does not. The blades of a camera overlap and flex, so the iris box uses wedges that slide side by side in one layer. Ask which way each part may move, what stops it from twisting, and what moves it.
- **Look for hidden freedom.** Count what holds each part at the middle of the stroke, not only at its ends. A single pin in a slot can let a part turn at one position and then go the wrong way. A longer runner, a second guide or a neighbour's edge prevents that.
- **Try the whole movement, for more than one size.** Put the parts at ten or so positions from end to end and measure the gaps, the guidance and what is covered or free. Repeat for the smallest, the largest and odd combinations. On the iris box the example was fine while a small box with ten blades had a runner sticking out of its blade.
- **Check it in two ways** when a mistake would be costly. A geometry library such as Shapely is quick for exploring. A small test with its own arithmetic, kept in the repository, then guards the result.
- **Think of putting it together:** the order, the direction in which each part goes in, access for glue and screws, and how it comes apart when it binds.
- **Name what geometry cannot tell:** friction, wax, wood that swells, a cutter that bends, wear. Choose the play as a starting point, make it adjustable and offer a [fit test](joinery.md#test-on-scrap).

## Projects made by a script

A script suits a design that people will want in their own size, place or words. A single piece is often quicker in the app or with the core.

- **Keep one source for the dimensions.** Sheets, drawings, animation, renders and instructions that all read the same module cannot drift apart. In the iris box that is [box.mjs](../../../../website/gallery/iris-box/box.mjs).
- **Plain modules without dependencies** run both on a web page and on the command line. See [project pages](../../../../docs/engineering/website.md#project-pages) for how the site uses them.
- **Refuse what cannot work** with the reason and the limit in the message: a floor that gets too thin, a ring that ends below its cover.
- **Test through the core.** `patio-gcode validate` is the quickest check of one file: it makes every program and lists the [problems](../../../../docs/reference/cli-json.md). For a test that stays, load every written file, generate it and expect no findings, as [tests/iris_box.rs](../../../../tests/iris_box.rs) does. Lettering that must stay editable has to match the outlines of the core, as [tests/star_map.rs](../../../../tests/star_map.rs) checks.
- **Compare the simulated cut with the design.** Take the depth at every point of the [height map](../../../../examples/heightmap.rs) away from the edges and compare it with the depth you meant. This finds a missed island, a wrong side or a wrong depth that no warning mentions.
- **Check facts from outside against another source.** The star map was compared with an astronomy library over hundreds of random dates.
