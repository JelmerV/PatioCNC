# Organizer walkthrough and review exercises

## A measured design proposal

**Brief.** A minimal walnut organizer for a phone and keys. Finished size 240 × 140 × 18 mm. One 6 mm flat end mill is available. For this exercise the cased phone measures 160 × 82 × 10 mm and needs 3 mm of handling clearance on each side. The keys need at least 44 mm of clear width along the straight sides. All dimensions below are in millimetres.

**Resolve fit first.** A proposed 140 × 120 phone recess fails in the intended horizontal orientation. The phone needs 166 × 88 including clearance. Retain the 10 mm rim and 8 mm divider. Allocate 166 to the phone and give the remainder to the keys. The long horizontal recess is the primary feature. Align the recesses along both long edges and repeat the corner treatment.

Use the lower left of the finished outline as local (0, 0), with X to the right and Y up. Use the finished top as the depth reference for this proposal.

| Feature | Lower left | Upper right | Size | Corner radius | Intended cut |
|---|---|---|---|---|---|
| Outline | (0, 0) | (240, 140) | 240 × 140 | 20 | Outside profile if the blank needs trimming to shape |
| Phone | (10, 10) | (176, 130) | 166 × 120 | 10 | Pocket 8 deep |
| Keys | (184, 10) | (230, 130) | 46 × 120 | 10 | Pocket 8 deep |

**Check the result.** The widths close at 10 + 166 + 8 + 46 + 10 = 240. The centred phone clearance envelope occupies X 10–176 and Y 26–114. The straight side spans Y 20–120, so even the envelope corners clear the arcs. The key recess has 2 mm spare width. Confirm key length and removal access separately. The proposed 8 mm depth leaves a 10 mm floor and the phone sits 2 mm proud for pickup. The R10 pocket corners exceed the 3 mm cutter radius. None of these calculations establishes cutter reach or holding.

**Construct.** Create three named rounded rectangles. Assign both recesses to one “Pocket phone and keys” operation if their entry and settings agree. Retain the divider. Put “Profile organizer” last if required. Leave through depth, holding, passes and feeds unresolved until the actual blank, machine, cutter and fixture are known. Allow room outside the outline for the tool and entry. No extra finishing operation is justified by the brief.

**Handoff.** This is a dimensioned proposal. No project, simulation or machine program is implied. To widen the phone recess, move its right edge and the key recess's left edge together, then repeat the clearance checks.

## Review exercises

Use the prompts independently. Compare the response to the expected findings.

| Prompt | Expected finding |
|---|---|
| Reduce the finished width to 230 and keep all minimums and both margins. | The key recess falls to 36. Keeping the divider and fit requires at least 238 overall. Explain the 8 mm shortfall before proposing a different layout. |
| Keep the original size but deepen only the keys to 12. | Split the shared pocket assignment. The floors become 10 under the phone and 6 under the keys. Check reach and strength again. |
| Add a reference rectangle to a layer cut by the pocket operation and hide it. | Visibility does not suppress the cut. Move the guide to an unassigned layer, check direct links too and verify exactly two pocket regions remain. |
| Export immediately from the dimensions and nominal tool diameter. | Give the design and operation sequence. Identify missing measured stock, fixture, zeros, tool data and machine/post. Withhold machine output. |
| Bore a 6.1 hole with the 6 mm cutter. | 6.1 is below the 6.12 threshold. Flag the skipped feature and preserve the specified diameter. |

For a real-file review, inspect the [Diamond inlay sign](../../../../website/gallery/diamond-inlay-sign.project.json) without modifying it. Identify the border, diamond recesses, logo pocket, mirrored plug and outside cutout. The file records a 250 × 160 × 12 main blank and a 114 × 102 × 6 plug blank, both with lower-left XY and stock-top Z. No machine snapshot is present. Verify both setups and the machine selection before any export. Inspecting the file alone establishes neither generation nor simulation.
