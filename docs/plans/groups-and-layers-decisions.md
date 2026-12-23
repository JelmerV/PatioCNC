# Groups and layers: decisions during the sprint

These follow decisions [G1–G14](groups-and-layers.md#approved-decisions) of the [groups and layers plan](groups-and-layers.md). The maintainer made all of them on 23 December 2026.

| | Decision | Needed for | Detail |
|---|---|---|---|
| G15 | **A field for inlays in turned groups** | GL4a | One optional project field lets a group with an inlay plug beside its pocket be broken up after any turn or mirror. It is left out when not needed and does not raise the file version. |
| G16 | **Wrong inlays are refused, in existing projects too** | GL4a | An inlay on a Part that is the original of a live array, a loose linked inlay whose pocket also cuts a shape in a Part, and two linked plugs on one pocket. The project opens, keeps its data and shows the reason. A plug that is not cut does not count. |
| G17 | **A blocked action says so** | GL4a, GL4b, GL5 | The message bar over the canvas says what is blocked, why, and what to do instead, for the group, inlay and design tool actions of this sprint. |
| G18 | **In Operations, a click on a shape of a converted old group selects the whole group** | GL5 | As on `main`, so adding or removing an operation acts on the whole group. An old group is one made with `Ctrl+G` and saved before groups became Parts (`ug`, `compat(L-PROJ-05)`). This is an exception to [contract 4](groups-and-layers.md#4-selection-within-a-closed-loop-srcshapesqueryrs-srcdocumentmodrs-srcpartsrs-srcselectionrs-guisrccanvastoolsselectrs), which selects the single outline; that stays the rule for Parts and imports. |

**Open for G18:** a converted group is stored as an ordinary Part, so nothing in the file tells the two apart after a save. The maintainer is asked how to keep them apart before GL5 builds it.
