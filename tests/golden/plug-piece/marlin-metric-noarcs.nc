; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 1/8in flat end mill, T2 60 V-bit -1/4in-. The program pauses 1 time
; for you to change the tool -to 6.35 mm: 60 V -bit -1/4in --.
; At a tool change (!):   Touch off Z0 again with the new tool before you resume: the controller
; does not know how long each tool is.
; Pauses:                 The program stops 3 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Start the spindle at 18000 rpm, then
; resume', 'Stop the spindle, then resume'. Resume it when you are
; ready; the spindle starts again by itself.
; Cutting:                Down to Z -3 mm. 516 mm of cutting, about 27 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; PatioCNC - Marlin (no spindle control)
; Stock 200 x 150 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
G0 Z5
; Tool: 1/8in flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: inlay pocket, clear the floor, flat 3.175 mm
G0 X46.68 Y43.32
G0 Z0.5
G1 Z0 F600
; Pass 1
G1 F1800
G1 Y46.68 Z-0.151
G1 X33.32 Z-0.75
G1 Y43.32 Z-0.901
G1 X46.68 Z-1.5
; Pass 1, levelling lap
G1 Y46.68
G1 X33.32
G1 Y43.32
G1 X46.68
; Pass 1
G1 X45.41 Y44.59
G1 X34.59
G1 Y45.41
G1 X45.41
G1 Y44.59
G0 Z5
G0 X46.68 Y43.32
G0 Z-1
G1 Z-1.5 F600
; Pass 2
G1 F1800
G1 Y46.68 Z-1.651
G1 X33.32 Z-2.25
G1 Y43.32 Z-2.401
G1 X46.68 Z-3
; Pass 2, levelling lap
G1 Y46.68
G1 X33.32
G1 Y43.32
G1 X46.68
; Pass 2
G1 X45.41 Y44.59
G1 X34.59
G1 Y45.41
G1 X45.41
G1 Y44.59
G0 Z5
M0 Stop the spindle and change tool to 6.35 mm: 60 V -bit -1/4in -, then touch off Z 0 and resume
; Tool: 60 V-bit -1/4in-
G0 Z5
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: inlay pocket, sloped walls, 60 deg V-bit 6.35 mm
G0 X49.7 Y40.3
; Pass 1
G1 Z-0.52 F600
G1 F1800
G1 X30.3
G1 Y49.7
G1 X49.7
G1 Y40.3
G0 Z1
G0 X49.4 Y40.6
; Pass 2
G1 Z-1.039 F600
G1 F1800
G1 X30.6
G1 Y49.4
G1 X49.4
G1 Y40.6
G0 Z1
G0 X49.1 Y40.9
; Pass 3
G1 Z-1.559 F600
G1 F1800
G1 X30.9
G1 Y49.1
G1 X49.1
G1 Y40.9
G0 Z1
G0 X48.8 Y41.2
; Pass 4
G1 Z-2.078 F600
G1 F1800
G1 X31.2
G1 Y48.8
G1 X48.8
G1 Y41.2
G0 Z1
G0 X48.5 Y41.5
; Pass 5
G1 Z-2.598 F600
G1 F1800
G1 X31.5
G1 Y48.5
G1 X48.5
G1 Y41.5
G0 Z1
G0 X48.268 Y41.732
; Pass 6
G1 Z-3 F600
G1 F1800
G1 X31.732
G1 Y48.268
G1 X48.268
G1 Y41.732
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
; End of program