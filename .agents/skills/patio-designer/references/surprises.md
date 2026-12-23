# Surprises in PatioCNC

Behaviour that cost time on earlier projects. The program changes: if one of these no longer holds, trust what you see and correct or delete the line.

| What you see | Why, and what helps |
|---|---|
| The 3D preview shows an uncut board | Generation was refused. Read the message in the Export step. A V-carve beyond the travel of the machine is one cause, and a project without a machine gets the machine of the person who opens it, 300 × 200 mm by default. |
| The machine inside a project is ignored | It has no `id`. With an `id` the app adds it to that person's own list of machines. For a project to share, leave the machine out and state the travel it needs. |
| An island stands where two shapes cross | Outlines in one Pocket count as even and odd: where two overlap, the material stays. Merge them, or put them in two operations. |
| A groove in the floor of a recess takes long | A Pocket starts at the top of the stock, so its first passes run through air. Use a wider cutter or fewer, deeper passes, or build the part from two layers. |
| A warning that the cutting length is not set | The cut is deeper than three times the diameter of the cutter. Set the cutting length of a cutter that really exists, tell the maker, or change the design. Setting a number only to silence it hides a real problem. |
| Text can no longer be edited in place | Its outlines are not exactly those the core makes. Let the core lay the text, or test a copy against it. |
