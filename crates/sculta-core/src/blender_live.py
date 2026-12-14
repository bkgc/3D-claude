# SPDX-License-Identifier: GPL-3.0-or-later
"""Rebuild Sculta's live modifier stacks as real Blender modifiers.

Sculta applies every operation at once. For the parts whose last operations Blender can replay
(simple deform, cast, smooth, displace, subdivision surface and booleans), the .blend export gives the object the mesh
from before those operations and adds them as editable modifiers, so the object still looks the
same and every setting can be changed afterwards. Deformations get an empty as their origin,
parented to the object; boolean cutters become wireframe objects in the "Sculta cutters"
collection.

`build(path)` reads the JSON written by the exporter: a list of parts, each with "object" (the
imported object's name), "base" (vertices in object space, faces, a material name per face, UVs
and the smoothing angle), "mods" and "colors" (fallback colours by material name).
"""

import json
import math

import bpy
from mathutils import Matrix


def _material(ob, name, colors):
    if name is None:
        return None
    for slot in ob.material_slots:
        m = slot.material
        if m is not None and (m.name == name or m.name.rsplit(".", 1)[0] == name):
            return m
    m = bpy.data.materials.get(name)
    if m is not None:
        return m
    m = bpy.data.materials.new(name)
    c = colors.get(name, [0.8, 0.8, 0.8, 1.0])
    # Sculta colours are display sRGB; Blender stores linear.
    lin = [((x / 12.92) if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4) for x in c[:3]]
    m.diffuse_color = (*lin, c[3] if len(c) > 3 else 1.0)
    m.use_nodes = True
    bsdf = m.node_tree.nodes.get("Principled BSDF")
    if bsdf is not None:
        bsdf.inputs["Base Color"].default_value = (*lin, 1.0)
    return m


def _mesh(name, spec, ob, colors):
    me = bpy.data.meshes.new(name)
    me.from_pydata([tuple(v) for v in spec["verts"]], [], [list(f) for f in spec["faces"]])
    me.update()
    names = []
    for n in spec["mats"]:
        if n not in names:
            names.append(n)
    if any(n is not None for n in names):
        for n in names:
            me.materials.append(_material(ob, n, colors))
    index = {n: i for i, n in enumerate(names)}
    me.polygons.foreach_set("material_index", [index[n] for n in spec["mats"]])
    uvs = spec.get("uvs")
    if uvs:
        layer = me.uv_layers.new(name="UVMap")
        for poly, fuv in zip(me.polygons, uvs):
            if not fuv:
                continue
            for li, uv in zip(poly.loop_indices, fuv):
                # Sculta's V already points up, as Blender's does (the GLB writer flips it).
                layer.data[li].uv = (uv[0], uv[1])
    angle = spec.get("smooth_angle")
    if angle is None:
        me.polygons.foreach_set("use_smooth", [False] * len(me.polygons))
    else:
        me.polygons.foreach_set("use_smooth", [True] * len(me.polygons))
        if hasattr(me, "set_sharp_from_angle"):
            me.set_sharp_from_angle(angle=math.radians(angle))
    me.update()
    return me


def _empty(ob, label, frame, size):
    e = bpy.data.objects.new(f"{ob.name} {label}", None)
    e.empty_display_type = "ARROWS"
    e.empty_display_size = size
    for c in ob.users_collection:
        c.objects.link(e)
    e.parent = ob
    e.matrix_parent_inverse = Matrix.Identity(4)
    x, y, z, o = frame["x"], frame["y"], frame["z"], frame["origin"]
    e.matrix_basis = Matrix((
        (x[0], y[0], z[0], o[0]),
        (x[1], y[1], z[1], o[1]),
        (x[2], y[2], z[2], o[2]),
        (0.0, 0.0, 0.0, 1.0),
    ))
    return e


def _cutters_collection():
    col = bpy.data.collections.get("Sculta cutters")
    if col is None:
        col = bpy.data.collections.new("Sculta cutters")
        bpy.context.scene.collection.children.link(col)
    return col


def _height_image(name, size, height):
    img = bpy.data.images.new(name, size, size, alpha=False)
    img.colorspace_settings.name = "Non-Color"
    px = [0.0] * (size * size * 4)
    for row in range(size):
        # Row 0 of the height map is the top of the image; Blender's first row is the bottom.
        src = (size - 1 - row) * size
        dst = row * size * 4
        for x in range(size):
            v = height[src + x] / 255.0
            i = dst + 4 * x
            px[i] = px[i + 1] = px[i + 2] = v
            px[i + 3] = 1.0
    img.pixels.foreach_set(px)
    img.pack()
    return img


def _find(name):
    """The imported object of a Sculta part: by the part name kept in its extras, else by name."""
    for ob in bpy.data.objects:
        meta = ob.get("sculta")
        if ob.type == "MESH" and meta is not None and meta.get("part") == name:
            return ob
    ob = bpy.data.objects.get(name)
    return ob if ob is not None and ob.type == "MESH" else None


def build_part(part):
    ob = _find(part["object"])
    if ob is None:
        return False
    colors = part.get("colors", {})
    old = ob.data
    me = _mesh(old.name, part["base"], ob, colors)
    ob.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    dims = max(ob.dimensions) if max(ob.dimensions) > 0 else 1.0
    n = {"SIMPLE_DEFORM": 0, "CAST": 0, "SMOOTH": 0, "DISPLACE": 0, "BOOLEAN": 0, "SUBSURF": 0}
    for spec in part["mods"]:
        kind = spec["type"]
        n[kind] += 1
        k = n[kind]
        if kind == "SIMPLE_DEFORM":
            label = spec["mode"].title()
            md = ob.modifiers.new(f"{label}" if k == 1 else f"{label} {k}", "SIMPLE_DEFORM")
            md.deform_method = spec["mode"]
            md.deform_axis = "Z"
            if spec["mode"] in ("BEND", "TWIST"):
                md.angle = spec["value"]
            else:
                md.factor = spec["value"]
            md.origin = _empty(ob, f"{label.lower()} origin", spec["frame"], 0.25 * dims)
        elif kind == "CAST":
            md = ob.modifiers.new("Cast" if k == 1 else f"Cast {k}", "CAST")
            md.cast_type = spec["shape"]
            md.factor = spec["factor"]
            md.use_radius_as_size = False
            md.size = spec["size"]
            md.use_transform = True
            md.object = _empty(ob, "cast center", spec["frame"], 0.25 * dims)
        elif kind == "SMOOTH":
            md = ob.modifiers.new("Smooth" if k == 1 else f"Smooth {k}", "SMOOTH")
            md.factor = spec["factor"]
            md.iterations = spec["repeat"]
        elif kind == "DISPLACE":
            uv_name = f"Displace UV {k}"
            layer = me.uv_layers.new(name=uv_name)
            uvs = spec["uvs"]
            for loop in me.loops:
                layer.data[loop.index].uv = uvs[loop.vertex_index]
            tex = bpy.data.textures.new(f"{ob.name} displace {k}", "IMAGE")
            tex.image = _height_image(f"{ob.name} height {k}", spec["size"], spec["height"])
            tex.extension = "REPEAT"
            md = ob.modifiers.new("Displace" if k == 1 else f"Displace {k}", "DISPLACE")
            md.texture = tex
            md.texture_coords = "UV"
            md.uv_layer = uv_name
            md.direction = "NORMAL"
            md.strength = spec["strength"]
            md.mid_level = spec["mid"]
        elif kind == "BOOLEAN":
            col = _cutters_collection()
            objs = []
            for i, c in enumerate(spec["cutters"]):
                cm = _mesh(f"{ob.name} cutter {k}.{i}", c, ob, colors)
                co = bpy.data.objects.new(f"{ob.name} cutter {k}" + (f".{i}" if len(spec["cutters"]) > 1 else ""), cm)
                col.objects.link(co)
                co.parent = ob
                co.matrix_parent_inverse = Matrix.Identity(4)
                co.display_type = "WIRE"
                co.hide_render = True
                objs.append(co)
            md = ob.modifiers.new("Boolean" if k == 1 else f"Boolean {k}", "BOOLEAN")
            md.operation = spec["op"]
            md.solver = "EXACT"
            if hasattr(md, "material_mode"):
                md.material_mode = "TRANSFER"
            if len(objs) == 1:
                md.operand_type = "OBJECT"
                md.object = objs[0]
            else:
                sub = bpy.data.collections.new(f"{ob.name} cutters {k}")
                col.children.link(sub)
                for co in objs:
                    col.objects.unlink(co)
                    sub.objects.link(co)
                md.operand_type = "COLLECTION"
                md.collection = sub
        elif kind == "SUBSURF":
            creases = {(min(a, b), max(a, b)) for a, b in spec["creases"]}
            values = [0.0] * len(me.edges)
            for e in me.edges:
                a, b = e.vertices
                if (min(a, b), max(a, b)) in creases:
                    values[e.index] = 1.0
            if creases:
                attr = me.attributes.get("crease_edge") or me.attributes.new("crease_edge", "FLOAT", "EDGE")
                attr.data.foreach_set("value", values)
            if part["base"].get("smooth_angle") is not None and "sharp_edge" in me.attributes:
                # Sculta smooths the subdivided mesh by angle, where only the creases stay
                # sharp; marking the base's sharp corners instead would carry facets through.
                me.attributes["sharp_edge"].data.foreach_set("value", [v > 0.0 for v in values])
            md = ob.modifiers.new("Subdivision" if k == 1 else f"Subdivision {k}", "SUBSURF")
            md.subdivision_type = "CATMULL_CLARK"
            md.levels = spec["levels"]
            md.render_levels = spec["render_levels"]
            # Sculta subdivides exactly (no limit surface), keeps UVs linear and smooths borders.
            md.use_limit_surface = False
            md.uv_smooth = "NONE"
            md.boundary_smooth = "ALL"
            md.use_creases = True
    return True


def build(path):
    with open(path, encoding="utf-8") as f:
        parts = json.load(f)
    done = sum(1 for p in parts if build_part(p))
    print(f"sculta: live modifiers on {done} of {len(parts)} parts")
    return done
