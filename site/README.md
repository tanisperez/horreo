# Hórreo website

https://horreo.tanis.codes, made from ted's: plain HTML, CSS and JavaScript. The `Website` workflow
publishes it on every push to `main` that touches `site/`, and after each stable release.

- `index.html` and `install.html`: the home and download pages, written by hand.
- `install.sh`: the install script for Linux, tested by `packaging/linux/test-install.sh`.
- `docs-src/`: the sources of the user docs. `make docs` writes `docs/`, `sitemap.xml` and
  `llms.txt`, which git ignores. It fails on a broken link, a missing image or an em dash.
- `screenshots/`: `make screenshots` takes `img/*.webp` again, light and dark, and `img/og.png`. The
  app runs in a headless sway with a made-up home folder, so no real file shows.

`make site` serves it on http://127.0.0.1:8000.
