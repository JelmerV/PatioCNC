; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 3 mm flat end mill, T2 Fine pen 0.5 mm, T3 6 mm flat end mill. The
; program pauses 1 time for you to change the tool -to the pen Fine pen
; 0.5 mm-.
; At a tool change (!):   Touch off Z0 again with the new tool before you resume: the controller
; does not know how long each tool is.
; Pauses:                 The program stops 5 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Stop the spindle . Operation 1 done: resume
; when ready', 'Stop the spindle and change tool to 6 mm, then touch off
; Z 0 and resume', 'Start the spindle at 18000 rpm, then resume', 'Stop
; the spindle, then resume'. Resume it when you are ready; the spindle
; starts again by itself.
; Cutting:                Down to Z -1 mm. 139 mm of cutting, about 10 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; PatioCNC - Marlin (no spindle control)
; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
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
G1 X20.328 Y3.536
G1 X20.641 Y3.644
G1 X20.922 Y3.817
G1 X21.158 Y4.047
G1 X21.339 Y4.324
G1 X21.454 Y4.633
G1 X21.499 Y4.96
G1 X21.5 Y15
G1 X21.464 Y15.328
G1 X21.356 Y15.641
G1 X21.183 Y15.922
G1 X20.953 Y16.158
G1 X20.676 Y16.339
G1 X20.367 Y16.454
G1 X20 Y16.5
G1 X5
G1 X4.672 Y16.464
G1 X4.359 Y16.356
G1 X4.078 Y16.183
G1 X3.842 Y15.953
G1 X3.661 Y15.676
G1 X3.546 Y15.367
G1 X3.501 Y15.04
G1 X3.5 Y5
G1 X3.536 Y4.672
G1 X3.644 Y4.359
G1 X3.817 Y4.078
G1 X4.047 Y3.842
G1 X4.324 Y3.661
G1 X4.633 Y3.546
G1 X5 Y3.5
G1 X20
G0 Z5
M0 Stop the spindle . Operation 1 done: resume when ready
G0 Z5
M0 Change tool to the pen Fine pen 0.5 mm, then touch off Z 0 on the paper and resume
; Tool: Fine pen 0.5 mm
G0 Z5
; Pen: the spindle stays off
; Operation 2: draw with Fine pen 0.5 mm, pen down at 0 mm below Z0, up at 2 mm above it
G0 X25 Y5
; Pass 1
G1 Z0 F300
G1 X35 F1500
G1 Y15
G1 X25
G1 Y5
G0 Z2
G0 Z5
M0 Stop the spindle and change tool to 6 mm, then touch off Z 0 and resume
; Tool: 6 mm flat end mill
G0 Z5
M0 Start the spindle at 18000 rpm, then resume
; Operation 3: inside, tool 6 mm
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
; End of program