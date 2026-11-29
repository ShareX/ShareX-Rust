"""Writes paths.txt, the corpus AaaRef fills with SkiaSharp (see Program.cs). Deterministic: run it again for the same
file. python -I scripts/aaa-parity/gen.py > crates/sharex-render/tests/golden/aaa_paths.txt"""
import math
import struct

seed = 12345


def rnd():
    global seed
    seed = (seed * 1103515245 + 12345) & 0x7FFFFFFF
    return seed / 0x7FFFFFFF


def f32(v):
    """The shortest text that parses back to the same f32."""
    v = struct.unpack('f', struct.pack('f', v))[0]
    for digits in range(1, 12):
        s = f'{v:.{digits}g}'
        if struct.unpack('f', struct.pack('f', float(s)))[0] == v:
            return s
    return repr(v)


out = []


def case(name, w, h, fill, cmds, aa='aa'):
    out.append(f'case {name} {w} {h} {fill} {aa}')
    for c in cmds:
        out.append(c[0] + ''.join(' ' + f32(v) for v in c[1:]))
    out.append('end')


def poly(points, close=True):
    cmds = [('M', *points[0])] + [('L', *p) for p in points[1:]]
    if close:
        cmds.append(('Z',))
    return cmds


def regular(cx, cy, r, n, rot=0.0, step=1):
    return [(cx + r * math.cos(rot + 2 * math.pi * k * step / n), cy + r * math.sin(rot + 2 * math.pi * k * step / n)) for k in range(n)]


def circle(cx, cy, r):
    k = 0.5522847498 * r
    return [('M', cx + r, cy), ('C', cx + r, cy + k, cx + k, cy + r, cx, cy + r), ('C', cx - k, cy + r, cx - r, cy + k, cx - r, cy),
            ('C', cx - r, cy - k, cx - k, cy - r, cx, cy - r), ('C', cx + k, cy - r, cx + r, cy - k, cx + r, cy), ('Z',)]


# Rectangles: fat (blitFatAntiRect when small), thin, large, clipped.
for i in range(12):
    x, y = rnd() * 40 - 5, rnd() * 40 - 5
    w, h = 0.3 + rnd() * (4 if i < 4 else 50), 0.3 + rnd() * (4 if i < 4 else 50)
    case(f'rect{i}', 64, 64, 'winding', poly([(x, y), (x + w, y), (x + w, y + h), (x, y + h)]))
# Convex polygons at many sizes, some across the canvas edges.
for i in range(40):
    n = 3 + i % 6
    r = [3, 8, 15, 22, 30, 45, 70, 120][i % 8] * (0.8 + rnd() * 0.4)
    cx, cy = rnd() * 64, rnd() * 64
    if i % 5 == 0:
        cx, cy = -r * 0.4, rnd() * 64
    case(f'convex{i}', 64, 64, 'winding', poly(regular(cx, cy, r, n, rnd() * 6.3)))
# Stars (self-intersecting) under both rules, and concave arrows.
for i in range(16):
    n = [5, 7, 9, 11][i % 4]
    r = [10, 25, 40, 90][i // 4] * (0.9 + rnd() * 0.2)
    pts = regular(32 + rnd() * 4, 32 + rnd() * 4, r, n, rnd() * 6.3, step=(n - 1) // 2)
    case(f'star{i}', 64, 64, 'evenodd' if i % 2 else 'winding', poly(pts))
for i in range(8):
    s = 4 + i * 6
    x, y = 10 + rnd() * 5, 10 + rnd() * 5
    pts = [(x, y), (x + s, y + s * 0.3), (x + s * 0.6, y + s * 0.5), (x + s * 1.2, y + s * 1.4), (x + s * 0.3, y + s * 0.8), (x + s * 0.1, y + s * 1.6)]
    case(f'concave{i}', 64, 64, 'winding', poly(pts))
# Curves: quads, cubics, circles, a cubic across the left edge.
for i in range(16):
    s = [6, 14, 30, 60][i % 4]
    x, y = rnd() * 30, rnd() * 30
    case(f'quad{i}', 64, 64, 'winding', [('M', x, y), ('Q', x + s * 1.5, y + s * rnd(), x + s, y + s), ('Q', x + s * 0.2, y + s * 1.3, x, y), ('Z',)])
    case(f'cubic{i}', 64, 64, 'winding' if i % 3 else 'evenodd',
         [('M', x, y), ('C', x + s * 2, y - s * 0.5, x - s, y + s * 1.5, x + s, y + s), ('L', x + s * 0.1, y + s * 1.2), ('Z',)])
for i in range(12):
    r = [1.5, 4, 9, 17, 26, 40][i % 6] * (0.9 + rnd() * 0.2)
    cx, cy = (rnd() * 64, rnd() * 64) if i < 9 else (-r * 0.3, 20 + rnd() * 20)
    case(f'circle{i}', 64, 64, 'winding', circle(cx, cy, r))
for i in range(4):
    x = -8 - rnd() * 6
    case(f'clipcubic{i}', 64, 64, 'winding', [('M', x, 2), ('C', x + 60, 10, x - 20, 40, x + 50, 60), ('L', x + 30, 62), ('C', x - 10, 30, x + 10, 15, x, 2), ('Z',)])
# Holes: two contours, same or opposite direction, both rules.
for i in range(8):
    outer = regular(32, 32, 28 - i, 6 + i % 3, rnd())
    inner = regular(32 + rnd() * 3, 32, 12 - i * 0.5, 5, rnd())
    if i % 2:
        inner = inner[::-1]
    case(f'hole{i}', 64, 64, 'evenodd' if i % 4 >= 2 else 'winding', poly(outer) + poly(inner))
# Inverse fills.
for i in range(6):
    case(f'inverse{i}', 64, 64, 'inverse-evenodd' if i % 2 else 'inverse-winding', poly(regular(20 + i * 5, 30, 8 + i * 4, 3 + i, rnd())))
# Slivers, near-horizontal and near-vertical edges, sub-pixel paths.
for i in range(10):
    a = rnd() * 0.05 + (0 if i % 2 else math.pi / 2)
    x, y = 5 + rnd() * 10, 5 + rnd() * 10
    l = 30 + rnd() * 25
    t = 0.05 + rnd() * 0.8
    dx, dy = math.cos(a), math.sin(a)
    case(f'sliver{i}', 64, 64, 'winding', poly([(x, y), (x + dx * l, y + dy * l), (x + dx * l - dy * t, y + dy * l + dx * t), (x - dy * t, y + dx * t)]))
for i in range(8):
    x, y = 10 + rnd() * 40, 10 + rnd() * 40
    s = 0.1 + rnd() * 1.5
    case(f'tiny{i}', 64, 64, 'winding', poly([(x, y), (x + s, y + s * 0.3), (x + s * 0.4, y + s)]))
# Many points against the bounds (Skia's supersampling) and big shapes on a wide canvas.
for i in range(6):
    case(f'dense{i}', 64, 64, 'winding', poly(regular(32, 32, 10 + i * 4, 60 + i * 20, rnd())))
for i in range(6):
    case(f'big{i}', 300, 200, 'evenodd' if i % 2 else 'winding', poly(regular(150 + rnd() * 20, 100, 90 + i * 20, 5 + i, rnd(), step=2 if i > 2 else 1)))
# Without antialiasing, for the edge clipper.
for i in range(4):
    case(f'bw{i}', 64, 64, 'winding', circle(-3 + i * 20, 32, 20), aa='bw')

# Random paths: mixed lines, quads and cubics, several contours, every fill rule, on a larger canvas and across its
# edges, at sizes from a few pixels to more than the canvas.
for i in range(240):
    w, h = (96, 80) if i % 3 else (200, 150)
    size = [4, 10, 24, 60, 140, 260][i % 6] * (0.7 + rnd() * 0.6)
    cx, cy = rnd() * w * 1.2 - w * 0.1, rnd() * h * 1.2 - h * 0.1
    cmds = []
    for c in range(1 + (i % 4 == 0) + (i % 7 == 0)):
        q = lambda: (cx + (rnd() - 0.5) * size, cy + (rnd() - 0.5) * size)
        cmds.append(('M', *q()))
        for k in range(3 + int(rnd() * 6)):
            kind = int(rnd() * 3)
            if kind == 0:
                cmds.append(('L', *q()))
            elif kind == 1:
                cmds.append(('Q', *q(), *q()))
            else:
                cmds.append(('C', *q(), *q(), *q()))
        if rnd() < 0.8:
            cmds.append(('Z',))
    fill = ['winding', 'evenodd', 'inverse-winding', 'inverse-evenodd'][int(rnd() * 4) if i % 5 == 0 else int(rnd() * 2)]
    case(f'random{i}', w, h, fill, cmds, aa='bw' if i % 17 == 0 else 'aa')

# Large devices and coordinates: SkiaSharp draws in 8191-pixel tiles and clamps huge bounds.
case('large_tri_x', 10000, 64, 'winding', poly([(9000, 5), (9500, 5), (9000, 55)]))
case('large_tri_x_inv', 10000, 64, 'inverse-winding', poly([(9000, 5), (9500, 5), (9000, 55)]))
case('large_tri_y', 64, 10000, 'winding', poly([(5, 9000), (55, 9000), (5, 9500)]))
case('large_quad', 20001, 64, 'winding', [('M', 0, 0), ('Q', 20000, 30, 0, 60), ('Z',)])
case('large_quad_bw', 20001, 64, 'winding', [('M', 0, 0), ('Q', 20000, 30, 0, 60), ('Z',)], aa='bw')
case('large_cubic', 11001, 64, 'winding', [('M', 0, 0), ('C', 11000, 10, 0, 40, 11000, 60), ('L', 0, 60), ('Z',)])
case('large_wide_small', 40000, 50, 'winding', regular_poly := poly(regular(40, 25, 22, 7, 0.3)))
case('large_wide_small_inv', 40000, 50, 'inverse-evenodd', poly(regular(40, 25, 22, 7, 0.3)))
case('large_span', 17000, 40, 'evenodd', poly([(100, 2), (16900, 10), (16800, 38), (8000, 20), (120, 36)]))
case('huge_rect', 64, 64, 'winding', poly([(-1e10, -1e10), (1e10, -1e10), (1e10, 1e10), (-1e10, 1e10)]))
case('huge_rect_inv', 64, 64, 'inverse-winding', poly([(-1e10, -1e10), (1e10, -1e10), (1e10, 1e10), (-1e10, 1e10)]))
case('huge_half', 64, 64, 'winding', poly([(-3e9, 10), (50, 10), (50, 40), (-3e9, 40)]))
case('huge_tri', 64, 64, 'winding', poly([(-1e12, -1e12), (1e12, 5), (30, 1e12)]))
case('huge_rect_bw', 64, 64, 'winding', poly([(-1e10, -1e10), (1e10, -1e10), (1e10, 1e10), (-1e10, 1e10)]), aa='bw')

print('\n'.join(out))
