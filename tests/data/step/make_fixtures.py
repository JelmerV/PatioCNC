#!/usr/bin/env python3
"""Makes the STEP files in this folder with OpenCascade, which FreeCAD and other CAD programs write STEP with.

    python3 -m venv /tmp/occ && /tmp/occ/bin/pip install cadquery-ocp==8.0.1.1.0
    /tmp/occ/bin/python tests/data/step/make_fixtures.py [folder]

The files are inputs of tests/step_solids.rs and tests/hostile.rs and are not made again by any test: run this only to add or
change one, and read what changed. Everything here is made up for the tests; README.md says what each file holds.
"""
import re
import sys
from math import pi
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge,
    BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakeWire,
)
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox,
    BRepPrimAPI_MakeCone,
    BRepPrimAPI_MakeCylinder,
    BRepPrimAPI_MakePrism,
    BRepPrimAPI_MakeSphere,
)
from OCP.collections import Array1_double, Array1_gp_Pnt, Array1_int
from OCP.Geom import Geom_BSplineCurve
from OCP.GeomAPI import GeomAPI_PointsToBSpline
from OCP.GeomAbs import GeomAbs_Circle
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Elips, gp_Pnt, gp_Trsf, gp_Vec
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.Message import Message_ProgressRange
from OCP.STEPCAFControl import STEPCAFControl_Writer
from OCP.STEPControl import STEPControl_AsIs
from OCP.TCollection import TCollection_ExtendedString
from OCP.TDataStd import TDataStd_Name
from OCP.TDocStd import TDocStd_Document
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS
from OCP.XCAFDoc import XCAFDoc_DocumentTool

UP = gp_Dir(0, 0, 1)


def box(x, y, z, w, h, t):
    return BRepPrimAPI_MakeBox(gp_Pnt(x, y, z), w, h, t).Shape()


def bore(x, y, z, d, t):
    return BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(x, y, z), UP), d / 2, t).Shape()


def cut(a, *tools):
    for t in tools:
        a = BRepAlgoAPI_Cut(a, t).Shape()
    return a


def prism(z, t, *curves):
    """A solid of thickness `t` on the closed profile `curves`, at height `z`."""
    wire = BRepBuilderAPI_MakeWire()
    for c in curves:
        wire.Add(BRepBuilderAPI_MakeEdge(c).Edge() if not hasattr(c, "ShapeType") else c)
    face = BRepBuilderAPI_MakeFace(wire.Wire()).Face()
    return BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, t)).Shape()


def upright_edges(shape, near):
    """The edges parallel to Z at one of the corners `near`."""
    out, x = [], TopExp_Explorer(shape, TopAbs_EDGE)
    while x.More():
        e = TopoDS.Edge(x.Current())
        c = BRepAdaptor_Curve(e)
        a, b = c.Value(c.FirstParameter()), c.Value(c.LastParameter())
        if abs(a.X() - b.X()) + abs(a.Y() - b.Y()) < 1e-9 and any(
            abs(a.X() - p[0]) + abs(a.Y() - p[1]) < 1e-6 for p in near
        ):
            if not any(e.IsSame(o) for o in out):
                out.append(e)
        x.Next()
    return out


def rounded(shape, r, corners):
    f = BRepFilletAPI_MakeFillet(shape)
    for e in upright_edges(shape, corners):
        f.Add(r, e)
    return f.Shape()


def plate():
    """120 x 80 x 18, two corners rounded 10, a 6 deep pocket with rounded corners, a bore through and one 12 deep."""
    p = rounded(box(0, 0, 0, 120, 80, 18), 10, [(0, 0), (120, 80)])
    pocket = rounded(box(20, 20, 12, 40, 30, 6), 5, [(20, 20), (60, 20), (20, 50), (60, 50)])
    return cut(p, pocket, bore(90, 25, 0, 5, 18), bore(90, 55, 6, 8, 12))


def curves():
    """Three solids side by side: an ellipse, a rational B-spline and a free B-spline, each cut to a half or closed by a line."""
    el = gp_Elips(gp_Ax2(gp_Pnt(0, 0, 0), UP), 30, 12)
    whole = prism(0, 5, el)
    # a half circle of radius 20 as a rational quadratic, closed by its diameter
    s = 2 ** -0.5
    pts = [(120, 0), (120, 20), (100, 20), (80, 20), (80, 0)]
    poles, weights = Array1_gp_Pnt(1, 5), Array1_double(1, 5)
    for i, (x, y) in enumerate(pts, 1):
        poles.SetValue(i, gp_Pnt(x, y, 0))
        weights.SetValue(i, s if i % 2 == 0 else 1.0)
    knots, mults = Array1_double(1, 3), Array1_int(1, 3)
    for i, (k, m) in enumerate([(0, 3), (1, 2), (2, 3)], 1):
        knots.SetValue(i, k)
        mults.SetValue(i, m)
    half = prism(
        0, 5, Geom_BSplineCurve(poles, weights, knots, mults, 2),
        BRepBuilderAPI_MakeEdge(gp_Pnt(80, 0, 0), gp_Pnt(120, 0, 0)).Edge(),
    )
    way = [(200, 0), (215, 18), (235, 10), (250, 25), (270, 0)]
    through = Array1_gp_Pnt(1, len(way))
    for i, (x, y) in enumerate(way, 1):
        through.SetValue(i, gp_Pnt(x, y, 0))
    free = prism(
        0, 5, GeomAPI_PointsToBSpline(through).Curve(),
        BRepBuilderAPI_MakeEdge(gp_Pnt(270, 0, 0), gp_Pnt(200, 0, 0)).Edge(),
    )
    return [("Ellipse", whole), ("Half round", half), ("Free form", free)]


def shapes():
    """Every other kind of face: a countersunk and chamfered plate, a slat with rounded edges, a ball, a hollow box."""
    p = box(0, 0, 0, 60, 40, 12)
    c = BRepFilletAPI_MakeChamfer(p)
    for e in upright_edges(p, [(0, 0)]):
        c.Add(2, e)
    sunk = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(30, 20, 9), UP), 2, 5, 3).Shape()
    p = cut(c.Shape(), bore(30, 20, 0, 4, 12), sunk)
    slat = box(0, 100, 0, 200, 30, 20)
    f, x = BRepFilletAPI_MakeFillet(slat), TopExp_Explorer(slat, TopAbs_EDGE)
    while x.More():
        f.Add(3, TopoDS.Edge(x.Current()))
        x.Next()
    hollow = cut(box(0, 200, 0, 30, 30, 30), box(10, 210, 10, 10, 10, 10))
    ball = BRepPrimAPI_MakeSphere(gp_Pnt(100, 215, 15), 15).Shape()
    return [("Countersunk", p), ("Slat", f.Shape()), ("Ball", ball), ("Hollow", hollow)]


def round_rims(shape, r, *heights):
    """`shape` with the full circles at each of the `heights` rounded."""
    for z in heights:
        f, x = BRepFilletAPI_MakeFillet(shape), TopExp_Explorer(shape, TopAbs_EDGE)
        while x.More():
            c = BRepAdaptor_Curve(TopoDS.Edge(x.Current()))
            if c.GetType() == GeomAbs_Circle and abs(c.Circle().Location().Z() - z) < 1e-6:
                f.Add(r, TopoDS.Edge(x.Current()))
            x.Next()
        shape = f.Shape()
    return shape


def rims():
    """Round fillets, of which OpenCascade writes some with their bounds the wrong way round."""
    block = box(0, 200, 0, 60, 60, 18)
    return [
        ("Round top", round_rims(bore(0, 0, 0, 200, 18), 2, 0, 18)),
        ("Rounded bore", round_rims(cut(block, bore(30, 230, 0, 20, 18)), 2, 0, 18)),
        ("Bowl", round_rims(cut(block, bore(30, 230, 8, 20, 10)), 2, 8)),
        ("Boss", round_rims(BRepAlgoAPI_Fuse(block, bore(30, 230, 17, 20, 13)).Shape(), 2, 18)),
    ]


def at(x=0.0, y=0.0, z=0.0, turn=0.0):
    t = gp_Trsf()
    t.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), UP), turn)
    m = gp_Trsf()
    m.SetTranslation(gp_Vec(x, y, z))
    return TopLoc_Location(m.Multiplied(t))


class File:
    """A document of parts and assemblies."""

    def __init__(self):
        self.doc = TDocStd_Document(TCollection_ExtendedString("doc"))
        self.shapes = XCAFDoc_DocumentTool.ShapeTool_s(self.doc.Main())

    def named(self, label, name):
        TDataStd_Name.Set_s(label, TCollection_ExtendedString(name, True))
        return label

    def part(self, name, shape):
        return self.named(self.shapes.AddShape(shape, False), name)

    def assembly(self, name, *children):
        a = self.named(self.shapes.NewShape(), name)
        for label, place in children:
            self.shapes.AddComponent(a, label, place)
        return a

    def write(self, path, unit="MM", schema="AP214IS", surface_curves=True):
        """`surface_curves`: each edge also has its curve on both faces, as OpenCascade writes it by default."""
        self.shapes.UpdateAssemblies()
        w = STEPCAFControl_Writer()
        assert Interface_Static.SetCVal_s("write.step.unit", unit)
        assert Interface_Static.SetCVal_s("write.step.schema", schema)
        assert Interface_Static.SetIVal_s("write.surfacecurve.mode", int(surface_curves))
        assert w.Transfer(self.doc, STEPControl_AsIs)
        assert w.Write(str(path)) == IFSelect_RetDone
        # the same file each time it is made
        s = path.read_text()
        s = re.sub(r"FILE_NAME\(.*?\);", f"FILE_NAME('{path.name}','2026-12-23T00:00:00',(''),(''),'','','');", s, flags=re.S)
        s = re.sub(r"CALENDAR_DATE\(.*?\)", "CALENDAR_DATE(2026,23,12)", s)
        s = re.sub(r"LOCAL_TIME\(\d+,\d+", "LOCAL_TIME(9,11", s)
        path.write_text(s)
        print(path.name, len(s))


def main(out):
    for name, unit, schema in [
        ("plate_mm", "MM", "AP214IS"),
        ("plate_inch", "INCH", "AP203"),
        ("plate_metre", "M", "AP242DIS"),
    ]:
        f = File()
        f.part("Plate", plate())
        f.write(out / f"{name}.step", unit, schema, surface_curves=unit == "MM")
    f = File()
    for name, shape in curves():
        f.part(name, shape)
    f.write(out / "curves.step", surface_curves=False)
    f = File()
    for name, shape in shapes():
        f.part(name, shape)
    f.write(out / "shapes.step")
    f = File()
    for name, shape in rims():
        f.part(name, shape)
    f.write(out / "rims.step", surface_curves=False)
    # a row of 3 cabinets, one of them turned, and a loose shelf: 3 x 2 sides, 3 x 4 + 1 shelves, 3 x 4 x 2 pins
    f = File()
    side = f.part("Side é", box(0, 0, 0, 300, 700, 18))
    shelf = f.part("Shelf", box(0, 0, 0, 500, 300, 18))
    pin = f.part("Pin", bore(0, 0, 0, 5, 20))
    held = f.assembly("Shelf with pins", (shelf, at()), (pin, at(10, 10, -20)), (pin, at(490, 10, -20)))
    cabinet = f.assembly(
        "Cabinet", (side, at()), (side, at(z=500)), *[(held, at(y=150.0 * i)) for i in range(4)]
    )
    f.assembly("Row", (cabinet, at()), (cabinet, at(600)), (cabinet, at(1200, turn=pi / 2)), (shelf, at(y=900)))
    f.write(out / "cabinets.step")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent)
