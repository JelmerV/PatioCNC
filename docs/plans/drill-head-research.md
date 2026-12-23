# Drill head research: how routers with a drill block are programmed

Background for the [drill head plan](drill-head.md), collected on 23 December 2026. It covers the TX-35, which is the target, and other
makers' machines, so that PatioCNC's design fits both. **The machine codes below belong to the machines they are quoted from. None of
them may be used for the TX-35**: its codes come from the [example program](drill-head.md#what-the-example-program-must-contain).

**Evidence.** Three labels, used throughout:

- **Read**: the page or manual was opened and the passage read.
- **Excerpt**: the site refused the session or could not be reached, so only a search engine's summary of the page was seen. Open the
  source before relying on it.
- **Inferred**: a conclusion of this page, not a statement of any source.

Forum posts, read or not, are one user's account of one machine. Nothing here was tried on a machine.

## The TX-35

| Point | Evidence |
|---|---|
| Open CNC (Rotterdam) sells the TX-35 as a nesting machine. Drill units ("Boorunits, automatisch boring") are an optional extra | **Read**: [opencnc.nl, TX-35](https://opencnc.nl/tx-35/) |
| The control system differs per machine: the maker offers "various brands" of motors and "control systems". Its controllers have a built-in PLC and run "general G-code". No brand is named | **Read**: same page |
| Working range X 1300 to 2100 mm, Y 2500 to 4000 mm, Z 200 to 400 mm; 15 000 to 40 000 mm/min, depending on the model | **Read**: same page. The package has the [maintainer's](../../examples/machines/tx35/README.md#figures-to-check) 2100 × 3100 × 200 mm and 25 000 mm/min |
| The maintainer's TX-35 has vertical bits on one motor and runs on a Windows industrial PC, with software that appears to be Open CNC's own. The name is still to be checked | The maintainer, 23 December 2026 |
| Dealers list other TX-35 machines with an "OSAI ATC Controller" | **Excerpt**: [werktuigen.nl](https://www.werktuigen.nl/open+cnc-tx-35/wt-196-14756), [used-machines.com](https://www.used-machines.com/open+cnc-tx-35/gm-196-14756) |
| No public page found shows how a TX-35 program selects a drill bit | Search result, not proof that none exists |

**Is it an OSAI?** The machine's own VCarve post ([TX-35_ATC.pp](../../tests/data/tx35/TX-35_ATC.pp)) does not fit OSAI's standard language.
OSAI's [OPENcontrol programming manual](https://newcnc.com/wp-content/uploads/Osai_Programming_Manual.pdf) (**read**, release 3.1, 2013) differs on each code:

| Code | In the TX-35 post | In the OSAI manual |
|---|---|---|
| `G43 H#` | tool length offset | not in the manual; the offset is part of the tool word, `T4.4 M6` (pages 174 and 175 of the PDF) |
| `G53`, `G54` | machine coordinates, work offset | moving and rotating the coordinate system (pages 30 and 240) |
| `G28` | go to the reference point, with `G91` | continuous motion without slowing at corners (page 96) |

**Inferred:** either the maintainer's machine is not an OSAI, or its software translates Fanuc-style code. `M06T11` alone fits both. So no
controller manual can be treated as the TX-35's until the software's name and version are known.

## How a program drills with a drill block

### Selecting a bit

| Machine or control | What the program writes | Evidence |
|---|---|---|
| Router with OSAI Series 10, block of 9 | `M06 T21.21`, one line per bit; several lines in a row lower several bits together. Bits are T21 to T28, each with its own offset number | **Read** (a user's program): [eMastercam forum](https://www.emastercam.com/forums/topic/57465-setting-up-for-block-drill/) |
| OSAI OPENcontrol, the control itself | `T1.2 /20,33,45` names several tools at once "on perforating machines"; the machine's PLC decides what the numbers do | **Read**: [programming manual](https://newcnc.com/wp-content/uploads/Osai_Programming_Manual.pdf), page 175 |
| Router with Syntec, head T21 to T29 | `T21 G43H21 M33`: no `M6` and no `S` | **Excerpt**: [Autodesk forum](https://forums.autodesk.com/t5/hsm-post-processor-forum/syntec-with-drill-block/td-p/10710447) |
| MultiCam, gang drill | `M38` lowers the bank, then `G98 P300 D496` lowers bits by bit mask (496 = bits 5 to 9) | **Read**: [MultiCam code list](https://resources.finalsite.net/images/v1728366160/brightonk12com/krxipfysemntzjk5txaj/Multi_CamCompleteMandGCodelist.pdf), pages 4 and 51 of the PDF |
| MultiCam, single pneumatic drill | `G00 T11`, then `M11` fires the drill and `M21` retracts it at every hole, with no Z move | **Read**: same document, page 10 |
| Techno CNC, own control | `M91OUT127` lowers the bank and `M91OUT102` extends bit 1; `M90` with the same number reverses each | **Read**: [Techno drill bank setup](https://www.technocnc.com/drill-bank-set-up/) |
| WinCNC (Laguna, Techno) | `M11 d#`, a bit mask of the bits to lower | **Excerpt**: [WinCNC guide 2.4](https://www.wincnc.com/webfiles/CNC%20Windows/Manuals/WinManual_2.4r3.pdf), [Laguna manual page](https://www.manualslib.com/manual/2776547/Laguna-Tools-Cnc-Swift-Series.html?page=49) |

**Inferred:** there are three families: a tool change like any other (`T` and `M6`), a tool word with a special M-code and no `M6`, and codes
per bit or per bit mask with no tool number. In the first two, the head has a **range of tool numbers of its own**. This supports D1: a
number is enough to know where a tool sits. For the third family, the number stays PatioCNC's name for the bit and the post turns it into the code.

### Starting the drill motor

| Machine | What starts it | Evidence |
|---|---|---|
| Syntec router | `M33`, which also selects the drill; the head runs at one fixed speed, and the post leaves out `S` and `M3`. A second thread has `M33` as start and `M35` as stop | **Excerpt**: [first thread](https://forums.autodesk.com/t5/hsm-post-processor-forum/syntec-with-drill-block/td-p/10710447), [second thread](https://forums.autodesk.com/t5/hsm-post-processor-forum/post-processor-edit-syntec-drilling-unit/td-p/11158499) |
| MultiCam | `M38`: "Lowers the drill bank into place and turns on the drill motor" | **Read**: code list, page 4 |
| Techno | its own code, `M91OUT115` | **Read**: Techno page |
| Holz-Her with OSAI 10/110 | `M23` on, `M25` off | **Excerpt**: a user's report on [CNCzone](https://www.cnczone.com/forums/cncwiki/362264-cnc-software.html) |
| Onsrud with OSAI | on the operator's screen, the motor only turns on when at least one bit is down | **Excerpt**: [Onsrud OSAI manual](https://www.scribd.com/doc/311706033/Osai-Controller-Manual) |
| OSAI router (eMastercam) | no motor code in the posted part of the program | **Read** |

**Inferred:** a separate drill motor is common, and the routing spindle's `M3` and `S` are often not what runs it. PatioCNC's check for a
cut with the spindle off must therefore learn what counts as running for a bit (D4). It must not simply be switched off.

### Who applies the bit offsets

| Machine | Who | Evidence |
|---|---|---|
| Techno | the control: X, Y and length per bit in its tool table. The common setup is one "master bit", with the CAM program knowing the other bits relative to it. The page calls one offset per bit, as with a tool changer, possible but rare, and warns to extend only one bit at a time then | **Read** |
| MultiCam, single drills | the control: `M31`, "Drill 1 ON (Enable & Offset)" | **Read**: code list, page 24 |
| Syntec router | length by the program's `G43 H21`; the excerpt does not say who applies X and Y | **Excerpt** |
| OSAI router (eMastercam) | **the program**: a list of X and Y offsets at the top (`E1=-92.5,-335.,…`) and an origin shift (`UIO`) before each group | **Read** |
| Mach3 with one air drill | the program selects a second work offset (`G55`) for the drill's X and Y | **Excerpt**: [MechMate forum](https://www.mechmate.com/forums/archive/index.php/t-228.html) |

**Inferred:** it is not safe to assume that the control does it. If it does not, every hole is off by the distance between the bit and the
spindle (92.5 and 335 mm for the first bit of the OSAI example). The example program settles it, if the holes' positions on the drawing are known.

### The routing tool while drilling

- Techno's setup teaches lengths with an empty holder in the spindle and says to make sure its bottom "extends below any other tools or bits"
  of the retracted drill bank. The bits are extended afterwards. **Read.**
- No source found says that the routing tool must be unloaded before drilling, and none promises that it may stay. **Inferred:** bits or the
  whole bank come down on cylinders so that they reach below what is in the spindle. Whether they do depends on how far the routing tool
  sticks out, which no program states.

### Retracts, release and waiting

- **Lift before selecting.** On the OSAI router, "each time new drills are selected" the machine "goes to Z home first then drops the next
  lot of drills". The user finds it slow. **Read.** The MultiCam sample changes bits at its normal rapid height, 0.5 inch above the stock. **Read.**
- **Between holes** both programs lift only a little: 10 mm above work zero, and 0.5 inch. **Read.** Neither says anything about clamps.
- **Release is a step of its own.** MultiCam `M48` retracts all bits, raises the bank and stops the motor; Techno has `M90OUT…` per bit
  (**read**). On the Syntec router, without the `M33` call the current drill "stays down" while the next one comes down (**excerpt**). In the OSAI
  program an `M88` follows the holes of every group. **Inferred:** it releases the bits, since the next block selects them again; the thread does not explain it.
- **Waiting.** No program that was read waits (`G4`) after a selection. Techno's control watches limit switches and reports an error when the
  bank has not moved after about 3 seconds (**read**); the Mach3 builder also used a sensor (**excerpt**). **Inferred:** the machine
  normally does the waiting, so a wait in the program is an exception for the post.

## What this changes in the plan

| Finding | Effect |
|---|---|
| Heads commonly have tool numbers of their own | D1: the number decides the place; no field on the rack slot |
| Selecting takes three different forms, and one of them has no tool word | D2 stays open, and the post declares its codes instead of choosing from two fixed forms |
| Releasing the bit is a separate step on several machines | New in the plan: a declared release, checked before the next tool and at the end |
| Offsets are sometimes applied by the program | New in the plan: the example must prove who applies them, and the read-back refuses a changed work origin in the program |
| A bit drops on a cylinder, below the height the last tool was at | D5: lift to the park height before every selection and release |
| The motor often has its own code and one fixed speed | D4 stays open; the setup sheet must not promise the tool's speed for such a head |

## Not found or not usable

- The Syntec wood operation manuals ([60WA](https://syntecvietnam.com/wp-content/uploads/2023/12/60WA600WA610WA-H610WB-H-Wood-Operation-Manual.pdf),
  [60W-E](https://syntecvietnam.com/wp-content/uploads/2023/12/60W-E-Wood-Operation-Manual.pdf); text searched) do not mention drills or
  drill blocks. **Inferred:** those M-codes come from the machine builder. The [CanCam OSAI router manual](https://www.cancam.ca/wp-content/uploads/2016/03/osai-manual-2015.pdf) has none either.
- Homag, Biesse, SCM and Felder machines were not researched: from memory, not from a source, they are mostly programmed in the maker's own software.
- Weihong, LNC, Centroid and LinuxCNC: the searches returned nothing specific on drill blocks.
