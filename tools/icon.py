# Draws the application icon (an original design: a star sinking through the water, with a
# progress ring) and writes assets/icon/icon.ico, icon-256.png and a preview sheet.
# Usage: python tools/icon.py [out dir]
import math, struct, sys, zlib

CANVAS = 768
SKY_TOP, SKY_BOTTOM = (0x0b, 0x1a, 0x2a), (0x0a, 0x22, 0x34)
WATER_TOP, WATER_BOTTOM = (0x12, 0x5a, 0x84), (0x08, 0x2e, 0x48)
CREST = (0x8f, 0xd6, 0xf0)
GOLD, GOLD_DEEP = (0xf5, 0xd8, 0x4a), (0xb9, 0x97, 0x30)
RING, RING_REST = (0xf1, 0xe6, 0xc4), (0x24, 0x3a, 0x4c)
WATERLINE, WAVE_AMP, WAVE_N = 0.60, 0.022, 2.0
STAR_C, STAR_R, STAR_r, STAR_TILT = (0.50, 0.53), 0.29, 0.122, math.radians(-14)
RING_R, RING_W, RING_FROM, RING_SWEEP = 0.445, 0.042, 135.0, 270.0
CORNER = 0.22

def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))

def smooth(d, aa):
    # coverage of a shape whose signed distance (negative inside) is d, antialiased over aa
    return min(1.0, max(0.0, 0.5 - d / aa))

def star_polygon():
    pts = []
    for k in range(10):
        ang = STAR_TILT - math.pi / 2 + k * math.pi / 5
        rad = STAR_R if k % 2 == 0 else STAR_r
        pts.append((STAR_C[0] + rad * math.cos(ang), STAR_C[1] + rad * math.sin(ang)))
    return pts

def sd_polygon(p, pts):
    # signed distance to a simple polygon (negative inside)
    x, y = p
    d = float('inf')
    inside = False
    n = len(pts)
    for i in range(n):
        ax, ay = pts[i]
        bx, by = pts[(i + 1) % n]
        ex, ey = bx - ax, by - ay
        wx, wy = x - ax, y - ay
        t = max(0.0, min(1.0, (wx * ex + wy * ey) / (ex * ex + ey * ey)))
        dx, dy = wx - ex * t, wy - ey * t
        d = min(d, dx * dx + dy * dy)
        if (ay > y) != (by > y) and x < ax + (y - ay) * ex / ey:
            inside = not inside
    d = math.sqrt(d)
    return -d if inside else d

def sd_rounded_square(p):
    x, y = abs(p[0] - 0.5) - (0.5 - CORNER), abs(p[1] - 0.5) - (0.5 - CORNER)
    ox, oy = max(x, 0.0), max(y, 0.0)
    return math.sqrt(ox * ox + oy * oy) + min(max(x, y), 0.0) - CORNER

def waterline_at(x):
    return WATERLINE + WAVE_AMP * math.sin(x * WAVE_N * 2 * math.pi + 0.6)

def ring_coverage(p, aa):
    dx, dy = p[0] - 0.5, p[1] - 0.5
    r = math.hypot(dx, dy)
    d = abs(r - RING_R) - RING_W / 2
    cov = smooth(d, aa)
    if cov <= 0.0:
        return 0.0, False
    ang = (math.degrees(math.atan2(dy, dx)) - RING_FROM) % 360.0
    done = ang <= RING_SWEEP
    # round the ends of the done arc
    if not done:
        for end in (0.0, RING_SWEEP):
            ea = math.radians(RING_FROM + end)
            ex, ey = 0.5 + RING_R * math.cos(ea), 0.5 + RING_R * math.sin(ea)
            if math.hypot(p[0] - ex, p[1] - ey) <= RING_W / 2:
                done = True
    return cov, done

def render(size):
    aa = 1.0 / size
    star = star_polygon()
    px = bytearray()
    for j in range(size):
        y = (j + 0.5) / size
        for i in range(size):
            x = (i + 0.5) / size
            p = (x, y)
            shape = smooth(sd_rounded_square(p), aa)
            if shape <= 0.0:
                px += b'\0\0\0\0'
                continue
            wl = waterline_at(x)
            under = smooth(wl - y, aa)  # 1 below the water
            sky = mix(SKY_TOP, SKY_BOTTOM, y / WATERLINE if y < WATERLINE else 1.0)
            water = mix(WATER_TOP, WATER_BOTTOM, max(0.0, (y - WATERLINE) / (1 - WATERLINE)))
            col = mix(sky, water, under)
            # the ring, behind the star
            cov, done = ring_coverage(p, aa)
            if cov > 0.0:
                col = mix(col, RING if done else RING_REST, cov)
            # the star: the part under the water is darker and shifted a little (refraction)
            d_above = sd_polygon(p, star)
            d_below = sd_polygon((x - 0.012, y), star)
            s_above = smooth(d_above, aa) * (1.0 - under)
            s_below = smooth(d_below, aa) * under
            col = mix(col, GOLD, s_above)
            col = mix(col, mix(GOLD_DEEP, water, 0.35), s_below)
            # the crest line on the water
            crest = smooth(abs(y - wl) - 0.012, aa)
            col = mix(col, CREST, crest * 0.85)
            a = shape
            px += bytes((int(round(col[0])), int(round(col[1])), int(round(col[2])), int(round(255 * a))))
    return bytes(px)

def downsample(img, size, factor):
    out = bytearray()
    small = size // factor
    n = factor * factor
    for j in range(small):
        for i in range(small):
            r = g = b = a = 0
            for dj in range(factor):
                row = (j * factor + dj) * size
                for di in range(factor):
                    k = (row + i * factor + di) * 4
                    pa = img[k + 3]
                    r += img[k] * pa; g += img[k + 1] * pa; b += img[k + 2] * pa; a += pa
            if a:
                out += bytes((r // a, g // a, b // a, a // n))
            else:
                out += b'\0\0\0\0'
    return bytes(out), small

def png(img, size):
    raw = b''.join(b'\0' + img[j * size * 4:(j + 1) * size * 4] for j in range(size))
    def chunk(t, d):
        c = t + d
        return struct.pack('>I', len(d)) + c + struct.pack('>I', zlib.crc32(c) & 0xffffffff)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')

def ico(pngs):
    head = struct.pack('<HHH', 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries, data = b'', b''
    for size, blob in pngs:
        entries += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    return head + entries + data

def sheet(images):
    # the sizes side by side on the app's panel colour, for a look
    gap = 24
    h = 256 + 2 * gap
    w = gap + sum(s + gap for s, _ in images)
    bg = (0x04, 0x0c, 0x12)
    out = bytearray(bytes(bg + (255,)) * (w * h))
    x = gap
    for s, img in images:
        y0 = h - gap - s
        for j in range(s):
            for i in range(s):
                k = (j * s + i) * 4
                a = img[k + 3] / 255
                o = ((y0 + j) * w + x + i) * 4
                for c in range(3):
                    out[o + c] = int(round(bg[c] + (img[k + c] - bg[c]) * a))
        x += s + gap
    raw = b''.join(b'\0' + bytes(out[j * w * 4:(j + 1) * w * 4]) for j in range(h))
    def chunk(t, d):
        c = t + d
        return struct.pack('>I', len(d)) + c + struct.pack('>I', zlib.crc32(c) & 0xffffffff)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')

def main():
    out = sys.argv[1] if len(sys.argv) > 1 else 'assets/icon'
    big = render(CANVAS)
    images = {}
    for size in (256, 128, 64, 48, 32, 24, 16):
        factor = CANVAS // size
        if CANVAS % size:
            # 768 is not a multiple of 48, 24: render those directly at 4x and box them down
            img4 = render(size * 4)
            images[size], _ = downsample(img4, size * 4, 4)
        else:
            images[size], _ = downsample(big, CANVAS, factor)
    pngs = [(s, png(images[s], s)) for s in (256, 128, 64, 48, 32, 24, 16)]
    open(f'{out}/icon.ico', 'wb').write(ico(pngs))
    open(f'{out}/icon-256.png', 'wb').write(pngs[0][1])
    open(f'{out}/icon-preview.png', 'wb').write(sheet([(s, images[s]) for s in (256, 64, 48, 32, 24, 16)]))
    print('wrote', out)

main()
