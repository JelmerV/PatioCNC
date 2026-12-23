#!/usr/bin/env python3
"""Small projects for the stock probe: mk.py NAME  -> cases/NAME.json  (throwaway)"""
import json, sys, copy
import os
HERE=os.path.dirname(os.path.abspath(__file__))+'/'
S=HERE  # cases are written to cases/ beside this script
T=json.load(open(HERE+'template.json'))
def rect(x0,y0,x1,y1): return [x0,y0,x1,y0,x1,y1,x0,y1]
def proj(stock, ops, loops):
    d=copy.deepcopy(T); d['stock'].update(dict(w=stock[0],h=stock[1],t=stock[2]))
    d['ops']=[]; d['loops']=[]
    for i,o in enumerate(ops):
        p=dict(type='pocket',dir='climb',depth=3.0,ramp=False,tool='f6',tabs=False); p.update(o)
        d['ops'].append(dict(id=i+1,p=p))
    for i,(op,pts,*rest) in enumerate(loops):
        d['loops'].append(dict(id=i+1,c=(rest[0] if rest else 1),op=op,pts=[int(round(v*1000)) for v in pts]))
    d['oid']=len(ops)+1; d['sid']=len(loops)+1
    return d
C={}
# adaptive and trochoidal on a plain rectangle, pass depth raised to 9 mm as the tooltip invites
C['adaptive-rect']=proj((100,70,18),[dict(depth=9,passD=9,adaptive=True,adaptiveSo=12)],[(1,rect(15,12,85,58))])
C['plain-rect']=proj((100,70,18),[dict(depth=9,passD=3)],[(1,rect(15,12,85,58))])
C['troch-rect']=proj((100,70,18),[dict(depth=9,passD=9,troch=True,ramp=True)],[(1,rect(15,12,85,58))])
C['troch-slot']=proj((100,70,18),[dict(depth=9,passD=9,troch=True,ramp=True,tool='f3')],[(1,rect(20,30,70,35))])
# an L-shaped pocket whose leg is a neck 9 mm wide: trochoidal and adaptive in a neck
L=[15,12,85,12,85,58,60,58,60,21,15,21]
C['troch-L']=proj((100,70,18),[dict(depth=9,passD=9,troch=True,ramp=True)],[(1,L)])
C['adaptive-L']=proj((100,70,18),[dict(depth=9,passD=9,adaptive=True,adaptiveSo=12)],[(1,L)])
# a dumbbell: two 30 mm rooms joined by a 7 mm neck
D=[10,15,40,15,40,31.5,60,31.5,60,15,90,15,90,55,60,55,60,38.5,40,38.5,40,55,10,55]
C['adaptive-dumbbell']=proj((100,70,18),[dict(depth=9,passD=9,adaptive=True,adaptiveSo=12)],[(1,D)])
C['troch-dumbbell']=proj((100,70,18),[dict(depth=9,passD=9,troch=True,ramp=True)],[(1,D)])
# pocket with an island that leaves a 6.3 mm channel: finishing pass in the channel (T3 with an island)
C['island-channel']=proj((100,70,18),[dict(depth=18,passD=3,wLeave=0.2)],[(1,rect(15,12,85,58)),(1,rect(21.3,20,70,50))])
# a wedge notch in an inside profile, finishing pass
W=[15,12,85,12,85,58,52,58,50,30,48,58,15,58]
C['wedge-inside']=proj((100,70,18),[dict(type='inside',depth=18,passD=3,wLeave=0.5)],[(1,W)])
C['wedge-inside-2']=proj((100,70,18),[dict(type='inside',depth=18,passD=3,wLeave=2.0)],[(1,W)])
# V-bit outside profile, 90 degree 12.7 mm, 6 mm deep in passes of 2
C['vbit-outside']=proj((100,70,18),[dict(type='outside',depth=6,passD=2,tool='v90')],[(1,rect(30,20,70,50))])
C['vbit-online']=proj((100,70,18),[dict(type='online',depth=6,passD=2,tool='v90')],[(1,rect(30,20,70,50))])
# pocket then an inside profile through the same shape: the profile cuts air
C['pocket-then-inside']=proj((100,70,18),[dict(depth=9,passD=3),dict(type='inside',depth=18,passD=3)],[(1,rect(15,12,85,58)),(2,rect(15,12,85,58))])
# two pockets that overlap: the second assumes fresh stock
C['overlap-pockets']=proj((100,70,18),[dict(depth=6,passD=3),dict(depth=12,passD=3)],[(1,rect(15,12,60,58)),(2,rect(40,12,85,58))])
# an outside profile after a pocket that already cut its kerf deeper on one side
# finishing pass on an outside profile with tabs and ramp
C['outside-tabs-finish']=proj((100,70,12),[dict(type='outside',depth=12,passD=3,ramp=True,tabs=True,wLeave=0.5)],[(1,rect(30,20,70,50))])
# ball nose pocket with finishing
C['ball-pocket-finish']=proj((100,70,12),[dict(depth=6,passD=2,tool='b6',wLeave=0.5)],[(1,rect(25,18,75,52))])
# rest machining: 8 mm tool then 2 mm corners tool with stock left on the walls
C['rest-leave']=proj((100,70,18),[dict(depth=8,passD=4,tool='f8',rest='f2',wLeave=1.0)],[(1,rect(15,12,85,58))])
# deep narrow inside profile next to a wide one with a lead-in
C['open-line-ramp']=proj((100,70,18),[dict(type='online',depth=9,passD=3,ramp=True)],[(1,[20,20,80,20,80,50],0)])
C['open-line-ramp-short']=proj((100,70,18),[dict(type='online',depth=9,passD=3,ramp=True)],[(1,[20,20,24,20],0)])
C['helix-small']=proj((100,70,18),[dict(depth=9,passD=3,helix=True)],[(1,rect(20,20,27.5,27.5))])
# the hunt's own examples and the finishing-pass cases (fPass 0: the finishing pass takes the full depth at once)
C['t3-slot']=proj((100,70,18),[dict(type='inside',depth=18,passD=3,wLeave=0.2,fPass=0)],[(1,rect(20,30,80,36.3))])
C['t3-hunt']=proj((120,70,18),[dict(type='inside',depth=18,passD=3,wLeave=0.2,fPass=0)],[(1,rect(15,15,55,55)),(1,rect(70,15,76.35,55))])
C['t8-hunt']=proj((100,70,6),[dict(type='outside',depth=6,passD=3,ramp=True,tabs=True)],[(1,rect(20,15,80,55))])
C['t17-opening']=proj((100,70,18),[dict(type='inside',depth=18,passD=3,wLeave=0.2,fPass=0,corners='tbone')],[(1,rect(25,15,75,55))])
C['ball-fillet']=proj((100,70,18),[dict(depth=6,passD=1,tool='b6',wLeave=0.5,fPass=0)],[(1,rect(25,18,75,52))])
C['ball-fillet-3']=proj((100,70,18),[dict(depth=6,passD=1,tool='b3',wLeave=0.5,fPass=0)],[(1,rect(25,18,75,52))])
C['island-channel']=proj((100,70,18),[dict(depth=18,passD=3,wLeave=0.2,fPass=0)],[(1,rect(15,12,85,58)),(1,rect(21.3,20,70,50))])
C['wedge-inside']=proj((100,70,18),[dict(type='inside',depth=18,passD=3,wLeave=0.5,fPass=0)],[(1,W)])
if __name__=='__main__':
    os.makedirs(S+'cases',exist_ok=True)
    for k,v in C.items(): json.dump(v,open(S+'cases/'+k+'.json','w'))
    print(len(C),'cases')
