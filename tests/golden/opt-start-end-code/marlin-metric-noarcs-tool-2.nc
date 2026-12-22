; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 6 mm flat end mill. No tool change.
; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
; when you are ready; the spindle starts again by itself.
; Cutting:                Down to Z -1 mm. 33 mm of cutting, about 3 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; File 2 of 2: 6 mm flat end mill operation 2
; Before you start: change to 6 mm flat end mill and touch off Z0 again.
; PatioCNC - Marlin (no spindle control)
; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
; start code: dust shoe down
M8
G4 P1
G0 Z5
; Tool: 6 mm flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 2: inside, tool 6 mm
G0 X44.511 Y20.025
G0 Z0.5
G1 Z0 F800
; Pass 1
G1 Z-1
G1 F3000
G1 X44.022 Y20.097
G1 X43.528 Y20.222
G1 X43.079 Y20.384
G1 X42.617 Y20.604
G1 X42.174 Y20.875
G1 X41.804 Y21.156
G1 X41.437 Y21.492
G1 X41.095 Y21.877
G1 X40.803 Y22.282
G1 X40.553 Y22.714
G1 X40.384 Y23.079
G1 X40.222 Y23.528
G1 X40.097 Y24.022
G1 X40.025 Y24.511
G1 X40 Y25
G1 X40.025 Y25.489
G1 X40.097 Y25.978
G1 X40.222 Y26.472
G1 X40.384 Y26.921
G1 X40.604 Y27.383
G1 X40.875 Y27.826
G1 X41.156 Y28.196
G1 X41.492 Y28.563
G1 X41.877 Y28.905
G1 X42.282 Y29.197
G1 X42.714 Y29.447
G1 X43.079 Y29.616
G1 X43.528 Y29.778
G1 X44.022 Y29.903
G1 X44.511 Y29.975
G1 X45 Y30
G1 X45.489 Y29.975
G1 X45.978 Y29.903
G1 X46.472 Y29.778
G1 X46.921 Y29.616
G1 X47.383 Y29.396
G1 X47.826 Y29.125
G1 X48.196 Y28.844
G1 X48.563 Y28.508
G1 X48.905 Y28.123
G1 X49.197 Y27.718
G1 X49.447 Y27.286
G1 X49.616 Y26.921
G1 X49.778 Y26.472
G1 X49.903 Y25.978
G1 X49.975 Y25.489
G1 X50 Y25
G1 X49.975 Y24.511
G1 X49.903 Y24.022
G1 X49.778 Y23.528
G1 X49.616 Y23.079
G1 X49.396 Y22.617
G1 X49.125 Y22.174
G1 X48.844 Y21.804
G1 X48.508 Y21.437
G1 X48.123 Y21.095
G1 X47.718 Y20.803
G1 X47.286 Y20.553
G1 X46.921 Y20.384
G1 X46.472 Y20.222
G1 X45.978 Y20.097
G1 X45.489 Y20.025
G1 X45 Y20
G1 X44.511 Y20.025
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
M9
; end code: dust shoe up
; End of program