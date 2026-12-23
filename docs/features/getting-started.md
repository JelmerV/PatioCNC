# Getting started

The setup assistant and machine catalogue, the quick tour, sample projects and installers. Part of the [feature reference](../features.md).

- Linux packages: an AppImage, and a Flatpak manifest ([`packaging/io.github.jelmerv.patiocnc.yml`](../../packaging/io.github.jelmerv.patiocnc.yml), described in [flatpak.md](../flatpak.md)). The Flatpak workflow builds and smoke-tests the bundle for Actions. Flathub publication is pending.
- Windows: release builds produce an `.msi` installer beside the portable zip. The installer adds PatioCNC to the Start menu and to *Apps & features*, where it can be removed again, and puts the icon, README, licence and third-party notices next to `PatioCNC.exe` in `C:\Program Files\PatioCNC` (the folder can be changed in setup); the uninstaller takes the programme and the Start-menu entry away and leaves your projects, tools and settings alone. The portable zip stays available for a USB stick and registers nothing. The `.msi` is unsigned, so SmartScreen warns the first time it is opened: *More info*, then *Run anyway*. How it is built and what it does and does not do: [`windows.md`](../windows.md).

## Setup assistant

The first time the app runs (no settings file yet) a five-step assistant asks for the units, the machine (picked from a list), its details (a size class to start from, then travel, rapid speed, feed/plunge/spindle limits, controller and rigidity) and which starter tools to add (straight end mills in metric or inch sizes are always included; V-bits, ball nose, surfacing and pens are optional). On the first run it replaces the default machine and the tools of the current library; **Help → Setup assistant…** runs it again later and only adds a new machine and a new library "My tools". The size classes are round figures, not product specifications: check the machine's manual.

The assistant is one fixed-size window over a dimmed program, with a blue panel at the left (what the program is, and "Step n of 4") and the step at the right. Units are two large cards with a ruler; the machine step is a searchable grid of cards (maker, model, work area; "Other / not listed" first); the details step has a card that draws the work area to scale, lets you rename the machine and shows the work area, spindle and controller, with every value (size class for a machine that is not listed, travel, rapid rate, limits, controller, rigidity) below it. The tools step is four tick cards, and the last step a summary of machine, units and tools with Start.

### Machine catalogue

The setup assistant's machine step starts with a searchable catalogue covering the Carbide 3D Shapeoko 3, 4, Pro and 5 Pro, FoxAlien, Genmitsu, Lunyee, NymoLabs, Sienci and VEVOR. Selecting a machine fills in its travel, rapid rate and supplied spindle's top speed where published, and saves the source page in its notes. **Libraries → Machines → From catalogue** adds a machine at any time.

- `libraries/machines.json` holds the figures. Fields stay empty where the maker publishes none. The maker's top speed is used for rapids. Cutting-feed limits require a separate published figure.
- Eleven machines carry a starting acceleration from factory `$120` settings shared by owners: 300 mm/s², 20 mm/s² for the 4040-PRO, 400 mm/s² for the Shapeoko 3 and 500 mm/s² for the Shapeoko Pro. Each entry cites its source. For these machines the time estimate models acceleration with a correction of 1.
- The stiffness ratings (light or medium) are estimates. Check the published figures against your own machine before using its preset.
- **Shapeoko 3, 4 and Pro.** The travel comes from Easel's pages (3 and 4) and the table on Carbide 3D's forum (Pro), not from a specification page of the maker. Where sources differ the catalogue uses the smaller figure. The rapid rate is left at the default 2000 mm/min; for the 3 and the Pro the machine notes give what owners' settings listings show.
- **FoxAlien.** GRBL is assumed for the Masuter 3S and XE-Ultra because their product pages omit the firmware. The machine notes record that assumption.
- **Genmitsu.** The 3020-PRO MAX points to the maker's V2 comparison table, which includes the original model. The old product URL redirects to SainSmart's home page.
- **VEVOR.** Each entry cites VEVOR's product page. The 4030 listing gives two Z figures and the catalogue uses the smaller one, 100 mm. VEVOR calls both the 60 mm and 75 mm Z versions of the 300 W machine S4040.

- Fractions (File > Preferences > Units > Fractions, inches only): lengths from 1/16 in up are shown as the nearest fraction of an inch, 1/64 by default (`2 1/4`, `3/16`), in fields, readouts and messages (not the status bar's pointer position, which keeps fixed decimals); smaller values (tolerances, passes under 1/16 in) stay decimals. A field that is clicked starts with the exact decimal unless the value is an exact fraction, so leaving it as it is changes nothing. Fields accept fractions (`1/8`, `1 3/16`) and typed units whatever the setting.
- Hints (File > Preferences > Appearance, Show): *Navigation hints* hides the hints for moving the 3D view and the select-mode hints of the 2D view at the left of the status bar (a tool's own instructions, while it is in use, always show). *Explanations in the cards* hides the sentences that explain a setting: the Draw card's, the 3D relief's model height, the plug's "smaller than the pocket, for glue", the empty Operations tab's and the empty Clamps card's. Words that complete a setting, counts, warnings, the tool summary and tooltips stay. Both are on unless turned off; asked for in issue #24, for laptop screens with both views open.
- Millimetre precision (File > Preferences > Units, millimetres only): *Decimals in millimetres* (0 to 2, default 2), for the length fields and the lengths in messages. Every field moves by the same amount (one made for 1 decimal shows 0 at 1), and a field clicked to be typed in opens with at least the decimals it was made for. Three decimals are not offered: the narrow fields of the operation cards have no room for them. Only what is shown: typed values are kept in full.
- Inch precision (File > Preferences > Units, inches only): *Decimals in inches* (2 to 5, default 4; fields show that many for a field that shows 2 in mm, and the text only drops decimals when it must, never below 3) and *Smallest fraction* (1/2 to 1/128, default 1/64; a value that would round to nothing stays a decimal). Both only change how values are shown, as the window says: what is typed is kept in full. Length fields are a little wider in inches, and in the Stock, Clamps and Imported cards the two fields of a row share all the room between the labels and the units.

- Long names: an imported file's name, a 3D model's name and the tool and file lines of an operation card end in an ellipsis (the whole name is the tooltip) instead of widening the panel. A number field that is clicked and left with its text as it was does not change the value (it used to round it to the decimals shown, which made the reset arrow appear).

- Tool windows: Box generator, Finger joint, Fit joints and Combine have OK (does it and closes the window) and Cancel; Offset, Array and Fillet and chamfer have Apply (does it and stays open, to go again) and Close.

## Quick tour

Help → "Quick tour" (also offered at the end of the setup assistant) walks through the
window in 8 short steps: tools, left panel, operations panel, view tabs, time and checks,
G-code, and what to do next. The rest of the window is dimmed and the part being explained
is outlined. Next/Back, Enter/arrow keys, Esc or "Skip tour" to leave.

## Sample projects

Open **Diamond inlay sign** from Generate → Sample projects to see a framed field of recessed, V-carved diamonds around a light wood inlay that fills the white areas of the PatioCNC mark. The 204 × 120 mm sign uses a V-bit, a flat end mill up to 6 mm, and a 250 × 160 mm work area. Linked offsets set the borders of the Tile Fill, and the mirrored inlay follows the circular pocket. The Notes tab walks through the operations, separate plug export and assembly.

The setup assistant also offers the name plate. The **name plate** is a small plate (cut-out with tabs, a shallow recess and engraved lettering) made to fit the machine and tools in use: the stock and the plate are sized to the work area, the depths stay inside the Z travel, the cutters come from your tool library (a V-bit or engraving bit for the lettering when there is one), and the sizes are round numbers in your units. The Notes tab explains the sample and how to try it as an air cut first.

An air cut lifts the operation by 10 mm, or by its depth + 2 mm when that is higher (a 12 mm cut-out is lifted 14 mm), so even its lowest move stays 2 mm above the stock. A clamp more than 2 mm high can still be hit. Nothing is removed in the 3D preview: turn on "Toolpaths" to see the moves.

The **finger-joint box** is the five plates of an open box with finger joints (fingers twice the material thickness, dogbone reliefs for a round cutter) laid out in rows on the stock, with one outside cut through all of them with holding tabs. The box is as large as the stock takes it (up to 80 x 60 x 40 mm), the plates are cut from the stock's own thickness (6 mm, or 1/4 in, or less on a machine with little Z travel), and the Notes tab explains how to change it with Edit → Box with finger joints.
The **3D relief** is a six-petal rosette (up to 60 mm square and 6 mm high, made by the program from a formula, so no model file is needed) carved in one Relief operation: the widest flat end mill up to 6.5 mm roughs it in layers, the largest ball nose up to 7 mm finishes it, and the next smaller ball nose is the Detail tool that finishes the dimple in the middle and the corners where the petals meet the floor. A project without a ball nose gets the 1/8 and 1/4 inch ones of the starter set added, and the notes say so; with only one ball nose there is no detail pass and the notes say how to add one. Test: `relief_sample_fits_every_machine` (five machines, metric and inch: the model stays on the stock, roughing and detail both cut, no warnings).
