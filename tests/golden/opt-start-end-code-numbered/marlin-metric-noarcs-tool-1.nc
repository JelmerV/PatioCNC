N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; SPINDLE:                Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 3 mm flat end mill. No tool change.
N80 ; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
N90 ; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
N100 ; when you are ready; the spindle starts again by itself.
N110 ; Cutting:                Down to Z -1 mm. 61 mm of cutting, about 4 s in all.
N120 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N130 ; File 1 of 2: 3 mm flat end mill operation 1
N140 ; PatioCNC - Marlin (no spindle control)
N150 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N160 G21 G90
N170 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N180 ; Spindle: by hand. The program stops to ask you to start and stop it
N190 ; start code: dust shoe down
N200 M8
N210 G4 P1
N220 G0 Z5
N230 ; Tool: 3 mm flat end mill
N240 M0 Start the spindle at 18000 rpm, then resume
N250 ; Operation 1: outside, tool 3 mm
N260 G0 X20 Y3.5
N270 G0 Z0.5
N280 G1 Z0 F500
N290 ; Pass 1
N300 G1 Z-1
N310 G1 F1600
N320 G1 X5
N330 G1 X4.633 Y3.546
N340 G1 X4.324 Y3.661
N350 G1 X4.047 Y3.842
N360 G1 X3.817 Y4.078
N370 G1 X3.644 Y4.359
N380 G1 X3.536 Y4.672
N390 G1 X3.5 Y5
N400 G1 X3.501 Y15.04
N410 G1 X3.546 Y15.367
N420 G1 X3.661 Y15.676
N430 G1 X3.842 Y15.953
N440 G1 X4.078 Y16.183
N450 G1 X4.359 Y16.356
N460 G1 X4.672 Y16.464
N470 G1 X5 Y16.5
N480 G1 X20
N490 G1 X20.367 Y16.454
N500 G1 X20.676 Y16.339
N510 G1 X20.953 Y16.158
N520 G1 X21.183 Y15.922
N530 G1 X21.356 Y15.641
N540 G1 X21.464 Y15.328
N550 G1 X21.5 Y15
N560 G1 X21.499 Y4.96
N570 G1 X21.454 Y4.633
N580 G1 X21.339 Y4.324
N590 G1 X21.158 Y4.047
N600 G1 X20.922 Y3.817
N610 G1 X20.641 Y3.644
N620 G1 X20.328 Y3.536
N630 G1 X20 Y3.5
N640 G0 Z5
N650 M0 Stop the spindle, then resume
N660 G0 X0 Y0
N670 M9
N680 ; end code: dust shoe up
N690 ; End of program