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
; Cutting:                Down to Z -1 mm. 61 mm of cutting, about 4 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; File 1 of 2: 3 mm flat end mill operation 1
; PatioCNC - Marlin (no spindle control)
; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
; start code: dust shoe down
M8
G4 P1
G0 Z5
; Tool: 3 mm flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: outside, tool 3 mm
G0 X20 Y3.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-1
G1 F1600
G1 X5
G1 X4.633 Y3.546
G1 X4.324 Y3.661
G1 X4.047 Y3.842
G1 X3.817 Y4.078
G1 X3.644 Y4.359
G1 X3.536 Y4.672
G1 X3.5 Y5
G1 X3.501 Y15.04
G1 X3.546 Y15.367
G1 X3.661 Y15.676
G1 X3.842 Y15.953
G1 X4.078 Y16.183
G1 X4.359 Y16.356
G1 X4.672 Y16.464
G1 X5 Y16.5
G1 X20
G1 X20.367 Y16.454
G1 X20.676 Y16.339
G1 X20.953 Y16.158
G1 X21.183 Y15.922
G1 X21.356 Y15.641
G1 X21.464 Y15.328
G1 X21.5 Y15
G1 X21.499 Y4.96
G1 X21.454 Y4.633
G1 X21.339 Y4.324
G1 X21.158 Y4.047
G1 X20.922 Y3.817
G1 X20.641 Y3.644
G1 X20.328 Y3.536
G1 X20 Y3.5
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
M9
; end code: dust shoe up
; End of program