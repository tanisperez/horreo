#!/usr/bin/env python3
"""Writes the made-up home folder of the screenshots: folders, files with believable sizes and
dates, and drawn landscapes as the pictures. Standard library and ImageMagick (`magick`).

    python3 site/screenshots/demo_home.py HOME_DIR
"""
import math
import os
import random
import subprocess
import sys
from datetime import datetime
from pathlib import Path

# name, sky (top, bottom), sun, hills from far to near
PICTURES = {
    "Ancares at dawn": (("#2b3a67", "#f7b267"), "#ffe8b6", ["#8d6a9f", "#5c4b7d", "#2f2d52"]),
    "Beach of Carnota": (("#5ec2e8", "#dff3f5"), "#fffbe6", ["#7fc8c2", "#3f9a9c", "#e8d5a3"]),
    "Cíes islands": (("#3b8fd1", "#cbe9f7"), "#ffffff", ["#6fb1a0", "#2f7f73", "#155e63"]),
    "Courel in autumn": (("#e9a15b", "#fbe3b9"), "#fff3d0", ["#d9822b", "#a8481f", "#5b2a1b"]),
    "Fisterra sunset": (("#41295a", "#ff7e5f"), "#ffd59e", ["#b34a5f", "#6e2f53", "#2a1a3a"]),
    "Frost on the field": (("#a9c9e8", "#f3f7fb"), "#ffffff", ["#c5d8e6", "#8fb0c7", "#5b7f99"]),
    "Green valley": (("#8fd3f4", "#e6f7e1"), "#fffde0", ["#9ccc65", "#558b2f", "#2e5a1c"]),
    "Lighthouse road": (("#1f4068", "#e4a672"), "#ffe0ac", ["#53688f", "#2f4666", "#16263f"]),
    "Moon over Lugo": (("#0b132b", "#3a506b"), "#f4f1de", ["#2c3e5c", "#1c2541", "#0b132b"]),
    "Ribeira Sacra": (("#f6d365", "#fda085"), "#fff6d5", ["#c0785a", "#7d4f50", "#3c2a3d"]),
    "Storm coming": (("#373b44", "#7f8c9a"), "#cfd8dc", ["#5d6d7e", "#3e4a59", "#20272f"]),
    "Vineyards": (("#a1c4fd", "#fdf6e3"), "#fff9d6", ["#b5c779", "#7c9a3d", "#46611f"]),
}

NOTES = """# Trip to the north

Three days in October, with the car half empty on the way there.

## Before leaving

- [x] Book the house in Muxía
- [x] Tires and oil
- [ ] Charge the camera

## Day 1

Santiago, then the coast road. Lunch in Noia, the beach of Carnota in the
afternoon and the lighthouse of Fisterra for the sunset.

## Day 2

The islands, if the sea allows it. The boat leaves at 10:15.
"""

# path: (size in bytes, date)
FILES = {
    "Documents/Budget 2026.ods": (48_213, "2026-12-18 19:02"),
    "Documents/Contract.pdf": (1_284_112, "2026-11-30 12:41"),
    "Documents/House plans.pdf": (6_410_775, "2026-10-08 10:20"),
    "Documents/Letter to the school.odt": (22_480, "2026-12-14 21:15"),
    "Documents/Talk.odp": (3_902_114, "2026-12-09 17:33"),
    "Documents/backup.tar.gz": (184_220_310, "2026-12-01 08:00"),
    "Documents/Invoices/Invoice 2026-10.pdf": (88_210, "2026-10-31 18:00"),
    "Documents/Invoices/Invoice 2026-11.pdf": (91_044, "2026-11-30 18:00"),
    "Documents/Invoices/Invoice 2026-12.pdf": (90_377, "2026-12-20 18:00"),
    "Documents/Recipes/Bread.md": (2_110, "2026-09-12 11:10"),
    "Documents/Recipes/Chestnut soup.md": (1_840, "2026-11-11 20:45"),
    "Documents/Taxes/Invoice summary.ods": (31_900, "2026-12-02 09:30"),
    "Documents/Taxes/Return 2025.pdf": (402_118, "2026-06-20 13:05"),
    "Documents/Travel/Boat tickets.pdf": (120_400, "2026-10-02 16:22"),
    "Documents/Travel/Route.gpx": (74_002, "2026-10-03 22:10"),
    "Downloads/cachyos-desktop.iso": (2_914_680_832, "2026-12-15 23:01"),
    "Downloads/Invoice electricity.pdf": (143_900, "2026-12-19 08:12"),
    "Downloads/fonts.zip": (8_204_118, "2026-12-11 14:50"),
    "Downloads/manual.pdf": (9_114_020, "2026-12-05 10:02"),
    "Music/Muiñeira.flac": (31_402_118, "2026-03-02 10:00"),
    "Videos/Carnota.mp4": (482_113_900, "2026-10-12 20:31"),
    "Videos/Birthday.mp4": (913_204_551, "2026-05-23 19:10"),
    "Projects/website/index.html": (9_120, "2026-12-21 18:40"),
    "Projects/website/style.css": (14_300, "2026-12-21 18:42"),
    "Projects/weather/main.rs": (6_204, "2026-12-17 22:15"),
    "Projects/weather/Cargo.toml": (410, "2026-12-16 21:00"),
}


def hill(rng, width, height, base, rough):
    phases = [(rng.uniform(0, 6.3), rng.uniform(0.6, 1.4) * k) for k in (1, 2.3, 5.1)]
    points = []
    for step in range(81):
        x = step / 80
        y = sum(math.sin(p + x * 6.3 * f) / (i + 1) for i, (p, f) in enumerate(phases))
        points.append(f"{x * width:.0f},{(base + y * rough) * height:.0f}")
    return " ".join(points + [f"{width},{height}", f"0,{height}"])


def picture(path, name, colors):
    (top, bottom), sun, hills = colors
    rng = random.Random(name)
    width, height = 1600, 1067
    shapes = "".join(
        f'<polygon points="{hill(rng, width, height, 0.56 + i * 0.15, 0.07 - i * 0.012)}" '
        f'fill="{color}"/>'
        for i, color in enumerate(hills)
    )
    x, y, r = rng.randint(350, 1250), rng.randint(230, 420), rng.randint(55, 85)
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" '
        f'stop-color="{top}"/><stop offset=".75" stop-color="{bottom}"/></linearGradient></defs>'
        f'<rect width="{width}" height="{height}" fill="url(#s)"/>'
        f'<circle cx="{x}" cy="{y}" r="{r * 2.2}" fill="{sun}" opacity=".18"/>'
        f'<circle cx="{x}" cy="{y}" r="{r}" fill="{sun}"/>{shapes}</svg>'
    )
    subprocess.run(["magick", "svg:-", "-quality", "92", f"jpg:{path}"], input=svg.encode(), check=True)


def stamp(path, date):
    seconds = datetime.strptime(date, "%Y-%m-%d %H:%M").timestamp()
    os.utime(path, (seconds, seconds))


def main():
    home = Path(sys.argv[1])
    folders = ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"]
    for folder in folders + ["Pictures/North 2026", ".config/horreo", ".local/state", ".local/share"]:
        (home / folder).mkdir(parents=True, exist_ok=True)
    (home / ".config/user-dirs.dirs").write_text(
        "".join(
            f'XDG_{key}_DIR="$HOME/{folder}"\n'
            for key, folder in zip(
                ["DESKTOP", "DOCUMENTS", "DOWNLOAD", "MUSIC", "PICTURES", "VIDEOS"], folders
            )
        )
    )
    for name, (size, date) in FILES.items():
        path = home / name
        path.parent.mkdir(parents=True, exist_ok=True)
        # Sparse: the size of the file without taking the disk.
        with open(path, "wb") as file:
            file.truncate(size)
        stamp(path, date)
    notes = home / "Documents/Trip.md"
    notes.write_text(NOTES)
    stamp(notes, "2026-12-20 22:31")
    for day, (name, colors) in enumerate(PICTURES.items(), start=8):
        path = home / "Pictures/North 2026" / f"{name}.jpg"
        picture(path, name, colors)
        stamp(path, f"2026-10-{day:02} 18:{day + 20}")
    # Two pictures on their own, and one that is also in the other folder, for the conflict.
    for name in ["Ribeira Sacra", "Fisterra sunset", "Green valley"]:
        copy = home / "Pictures" / f"{name}.jpg"
        picture(copy, name, PICTURES[name])
        stamp(copy, "2026-09-28 12:15")
    for folder in ["Documents", "Documents/Travel"]:
        name = "Cíes islands" if folder == "Documents" else "Beach of Carnota"
        copy = home / folder / f"{name}.jpg"
        picture(copy, name, PICTURES[name])
        stamp(copy, "2026-10-12 20:05")


if __name__ == "__main__":
    main()
