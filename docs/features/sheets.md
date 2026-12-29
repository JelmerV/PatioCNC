# Sheets

A project can have more than one sheet: boards side by side in the drawing, each with its own size, material, zero, clamps and program. How they are cut: [operations](operations.md).

- *+ Sheet* on the Job setup card (also Edit → Add sheet) puts a sheet like the active one beside it. With one sheet nothing else in the window speaks of sheets.
- With two or more, the navigator lists them: a picture of what lies on each, the board, and the checks found on it (a tick when something is cut from it and nothing was found). A click makes a sheet the active one and, in Design, shows its form in the inspector: name, size, zero, clamps. A double-click zooms to it. A right-click on the row, or on the label above the sheet in the drawing, has *Rename*, *Duplicate* (with everything on it and its operations; of a group with parts on other sheets too, the parts on this one, as a group of their own), *Zoom to sheet* and *Remove*. The same commands are in Edit → Sheet and the command palette.
- The active sheet follows the work: the sheet of what is selected, or the one a shape is drawn on. Coordinates, rulers, the grid, imports, pasted text and the tools count from it. Making a sheet active is no edit.
- Drag a part to another sheet, or use *Move to sheet* (right-click, or Edit → Sheet), which keeps its place on the sheet. While it is dragged, the sheet it would be cut from has a coloured edge.
- What has an operation but lies on no sheet is framed and labelled as not cut. When it all lies beside the only sheet, *Add a sheet here* in the Checks list puts one under it.
- A sheet's clamps are those of the first sheet, at the same places from its corner, until *Clamps of its own* is ticked.
- A removed sheet leaves its parts in the drawing, where they are no longer cut. When one sheet is left, everything is cut from that one, also what lies beside it. The message about it has an *Undo* button. Sheets that grow push their neighbours and what lies on them aside.

## Nesting over sheets

- When parts do not fit on the stock, [Nest](drawing.md) offers *Add sheets for them*: new sheets like this one. With several sheets, *Fill* chooses *This sheet*, *All sheets* or *All sheets, and add more when needed*. Each sheet is filled before the next. With all sheets, a part goes only on a sheet as thick as the one it lies on and of the same material; *This sheet* takes every selected part. The new sheets are drawn dashed before Apply, a line says how much of the sheets is used ("3 sheets, 74 % used. 1 sheet is new."), and one undo takes the sheets away with the rest. What a second sheet leaves uncut is said before Apply.
- Over several sheets each part of a group finds its own place and the group stays a group. *Keep groups together* nests a group as one part: use it for parts that share a groove or a pocket. In an opened group Nest fills only the active sheet. A group with a tile fill or a linked inlay goes as one part too while parts may turn.
- An inlay's plug that was put on a sheet stays there, with what is cut around it or in it and every part that shares a pocket or a groove with it. With a pocket or an engraving over the whole sheet that is every part on it: leave the plug out of the selection to nest the others.
- *Nest this sheet…* and *Lock for nesting* are in a sheet's menu (right-click its row or its label, or Edit → Sheet). Nest puts nothing on a locked sheet and leaves what lies on it, for instance because it is cut already. The lock does not stop you from drawing on it.
