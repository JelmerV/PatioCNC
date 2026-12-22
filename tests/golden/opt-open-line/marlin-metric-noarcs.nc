; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 3 mm flat end mill. No tool change.
; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
; when you are ready; the spindle starts again by itself.
; Cutting:                Down to Z -3 mm. 154 mm of cutting, about 8 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; PatioCNC - Marlin (no spindle control)
; Stock 60 x 40 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
G0 Z5
; Tool: 3 mm flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: online, tool 3 mm
G0 X10 Y10
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-1
G1 F1600
G1 X40
G1 Y30
; Pass 2
G1 Z-2 F500
G1 F1600
G1 Y10
G1 X10
; Pass 3
G1 Z-3 F500
G1 F1600
G1 X40
G1 Y30
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
; End of program