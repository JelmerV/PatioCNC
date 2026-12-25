# Groups and layers: decisions during the sprint

These follow decisions [G1–G14](groups-and-layers.md#approved-decisions) of the [groups and layers plan](groups-and-layers.md). The maintainer made all of them on 23 December 2026.

| | Decision | Needed for | Detail |
|---|---|---|---|
| G15 | **A field for inlays in turned groups** | GL4a | One optional project field lets a group with an inlay plug beside its pocket be broken up after any turn or mirror. It is left out when not needed and does not raise the file version. Built as `turn_deg` of the plug's settings: see [document](../architecture/document.md). |
| G16 | **Wrong inlays are refused, in existing projects too** | GL4a | An inlay on a Part that is the original of a live array, a loose linked inlay whose pocket also cuts a shape in a Part, and two linked plugs on one pocket. The project opens, keeps its data and shows the reason. A plug that is not cut does not count. |
| G17 | **A blocked action says so** | GL4a, GL4b, GL5 | The message bar over the canvas says what is blocked, why, and what to do instead, for the group, inlay and design tool actions of this sprint. In core, a command that does nothing leaves the reason in the follow note (`commands::did_nothing`). In the app, an action joins by being listed in `tells` in `gui/src/app/blocked.rs`; a drag, a click on the drawing or a control without an action calls `App::blocked` with the reason from `why`. GL5 does this for the actions it adds. |
| G18 | **In Operations, a click on a shape of a converted old group selects the whole group** | GL5 | As on `main`, so adding or removing an operation acts on the whole group. An old group is one made with `Ctrl+G` and saved before groups became Parts (`ug`, `compat(L-PROJ-05)`). It now concerns groups made with `Ctrl+G` in this version and PutiaCNC groups (G22). This is an exception to [contract 4](groups-and-layers.md#4-selection-within-a-closed-loop-srcshapesqueryrs-srcdocumentmodrs-srcpartsrs-srcselectionrs-guisrccanvastoolsselectrs), which selects the single outline; that stays the rule for Parts and imports. |
| G19 | **A field marks groups made with `Ctrl+G`** | GL4a-3 stores it, GL5 reads it | A converted old group is stored as an ordinary Part, so after a save nothing else tells the two apart. One optional field on the group marks converted old groups and new `Ctrl+G` groups, and G18 applies to marked groups only; Parts and imports keep selecting one outline per click. It is left out when not needed, does not raise the file version and never changes the program: it affects selection only. |

**For the implementer of G19:** editing, nesting and copying a group keep the mark, and *Make Part* does not set it. Test that a marked and an unmarked project give the same G-code, that save, undo and recovery keep the mark, and that a build without the field still opens the file.

## No compatibility with earlier PatioCNC versions

Also decided by the maintainer on 23 December 2026: PatioCNC has no users or real projects yet. Where G11 and G14 to G19 speak of older versions, older files or converted old groups, these replace them.

| | Decision | Needed for | Detail |
|---|---|---|---|
| G20 | **Earlier PatioCNC projects are not supported** | GL3c | Only projects of upstream PutiaCNC must still open. No new compatibility code for older PatioCNC files until the maintainer says there is a release to support ([policy](../legacy.md)). |
| G21 | **One project format** | GL3c | Every save writes the same format number. A PatioCNC file with another number is refused with a clear message. Our own samples and fixtures are saved again in it; a G-code change is allowed only with its reason in the PR. |
| G22 | **PutiaCNC groups open by the simplest safe rule** | GL3c | The normal grouping code makes them groups. One that cannot be grouped comes in as loose shapes, with one note for the file. No shape, operation, tab, lock or air cut is lost, and nothing different is cut; saved bytes and the exact cutting order need not match. It replaces `compat(L-PROJ-05)`. `compat(L-PROJ-06)`, and the search and comparison code only these two rules use, go with their tests, unless a PutiaCNC file needs them. |
| G23 | **Machine and settings files of earlier PatioCNC versions are not supported** | GL4a | Decided on 24 December 2026: "No, machine and settings files from older PatioCNC versions don't need to keep opening. Refuse them clearly or reset them." A machine without a safe Z and a machine index of another version are refused with a message that names the file. The machine's folder is left as it is, and the index is kept beside its place. No safe Z or units are made up for a machine. A key that a current file leaves out because it has the default stays valid. The import of PutiaCNC's config folder stays ([policy](../legacy.md)). |
| G24 | **The cutting order of grouped shapes is not stored** | after the sprint | Decided on 24 December 2026; replaces G14. Since #281 an operation visits shapes by where they lie, so the stored order only decided for Draw and between equally long ways, and keeping it right took about 3,000 lines. Grouping can now change the order in which one operation cuts, never what it cuts; inside cuts still come first. The key `cut_order` is gone from the project; the format number stays, and a file that has the key opens without it. |

Findings of the test report that only concern old PatioCNC files are dropped; those that also happen with new groups and Parts are fixed.

**GL3c** does this after GL4a-2, whose grouping commands it uses, and before GL4a-3. The number is 5, which no build has written. Plans that had reserved 5 and up for their own features raise the one number instead, when they change the format.
