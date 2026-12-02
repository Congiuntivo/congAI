> Extracted from the Conga AI brand kit. This directory reproduces
> only the committed subset (the README banner pair); the site-served
> subset (favicons, marks) lives in `web/static/`. The original zip,
> with every derivative (PNGs, PWA icons, social images), is kept out
> of git.

# Conga AI — brand kit

Mark: **clean split**. A card cut corner to corner by the slash from `conga/`:
one hand split into two perfect melds. Wordmark: `conga/` in JetBrains Mono Bold,
with the slash in blue. All text in the SVGs is converted to outlines, so the files
render the same without the fonts installed.

## What goes where

| File | Size | Use |
|---|---|---|
| `favicon/favicon.ico` | 16, 32, 48 | Legacy browsers, `/favicon.ico` fallback |
| `favicon/favicon.svg` | vector | Modern browsers; switches to Latte in light mode |
| `favicon/favicon-16/32/48.png` | as named | Anywhere a PNG favicon is needed |
| `favicon/apple-touch-icon.png` | 180×180 | iOS home screen (iOS rounds the corners) |
| `favicon/icon-192.png`, `icon-512.png` | 192, 512 | PWA / Android, rounded tile |
| `favicon/icon-maskable-512.png` | 512 | Android adaptive icon (mark inside the safe zone) |
| `favicon/site.webmanifest` | — | Web app manifest pointing at the icons above |
| `logo/conga-mark-{frappe,latte}.svg` | vector | The mark alone, transparent background |
| `logo/conga-mark-{frappe,latte}-1024.png` | 1024 | Same, as PNG |
| `logo/conga-mark-mono.svg` | vector | One colour, follows `currentColor` (docs, print, stamps) |
| `logo/conga-lockup-{frappe,latte}.svg/.png` | vector / 4× | Mark + wordmark |
| `logo/conga-wordmark-{frappe,latte}.svg` | vector | `conga/` alone |
| `social/og-image.png` (+ `-latte`) | 1200×630 | `og:image` for link previews |
| `social/github-social-preview.png` (+ `-latte`) | 1280×640 | GitHub → Settings → Social preview |
| `social/readme-banner-{frappe,latte}.svg/.png` | 1280×300 | Top of the README |
| `social/avatar-512.png` (+ `-latte`) | 512 | GitHub / social profile picture; survives a circle crop |

`.svg` sources are included for the social images too, if you want to edit them.

## Setup

1. Copy everything in `favicon/` to the site root.
2. Paste `head.html` into `<head>` and replace `[YOUR-DOMAIN]`.
3. Copy `social/og-image.png` to the site root as well (the meta tags point there).

README banner that follows GitHub's light/dark theme:

```html
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme-banner-frappe.svg">
  <img alt="conga/ — A Rust engine and AI for Conga, the Uruguayan card game." src="assets/readme-banner-latte.svg">
</picture>
```

## Rules

- **Clear space:** keep at least half the card's width empty around the mark.
- **Small sizes:** at 48px and below, use the `favicon-*` files. They use heavier strokes drawn for that size; don't shrink the big mark.
- **Colours:** card in `text`, slash in `blue`, on `base`. Use only Catppuccin Frappé or Latte, never mixed in one image.
- **Don't** fill the card, rotate the slash, or set the wordmark in another font.

| Token | Frappé | Latte |
|---|---|---|
| base | `#303446` | `#eff1f5` |
| mantle | `#292c3c` | `#e6e9ef` |
| crust | `#232634` | `#dce0e8` |
| text | `#c6d0f5` | `#4c4f69` |
| subtext | `#a5adce` | `#6c6f85` |
| blue | `#8caaee` | `#1e66f5` |

Fonts: JetBrains Mono (wordmark, code), Inter (body). Both are under the SIL Open Font License.
