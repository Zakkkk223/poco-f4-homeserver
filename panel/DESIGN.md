# POCO Panel v3.0 — Precision Technical Grid Design System

> **Architecture:** Zero-build Vanilla HTML/CSS/JS embedded in Rust (`Axum`) single binary (`panel/static/*`).
> **Direction:** *Precision Technical Grid* (`btop++` / Bare-Metal Hardware Workbench) with dual **Dark (Phosphor Charcoal)** and **Light (Drafting Instrument Paper)** themes.

## 1. Visual Architecture & Layout Principles

- **Always-On Single-Line Top Instrument Rail (`.top-rail`):** Spans full viewport on both Desktop (`>= 820px`) and Mobile (`< 820px`). Houses the `≡` hamburger toggle on the top-left (collapsible desktop sidebar / slide-out mobile drawer), hardware identity (`POCO-F4 / poco-server`), live telemetry strip (`CPU · Bat · Bypass · Temp`), **Light/Dark theme toggle**, connection indicator, and refresh control.
- **Zero-Radius 1px Hairline Grid:** Eliminates floating rounded SaaS cards and verbose header descriptions. Views divide directly along 1px structural hairlines (`--radius-lg: 0px`, `--radius-xs/sm: 2px`), keeping Overview scannable in a single desktop screen and cutting mobile scroll height significantly.
- **Action Locality:** Overview (`Ringkasan`) is pure read-only telemetry + Tailnet endpoints. Every mutating control stays strictly inside its own operational tab (`Daya & Kernel`, `Layanan & Docker`, `Hosting & Tunnel`, `Berkas`, `Terminal`, `Sistem & Log`).
- **Discrete 10-Segment Hardware Block Meters (`.seg-bar`):** CPU, RAM, ZRAM, UFS, and Power Capacity render as 10 discrete hardware blocks (with 45–55% bypass zone markers on the Power capacity meter).

## 2. Dual-Theme Token System (WCAG AA >= 4.5:1)

| Role | Dark (`[data-theme="dark"]`) | Light (`[data-theme="light"]`) |
| --- | --- | --- |
| Base / Canvas | `#0B0C0B` | `#F2F1EB` |
| Surface | `#121412` | `#FAF9F5` |
| Sidebar / Rail | `#0E100E` | `#EAE8DF` |
| Elevated Control | `#1A1D19` | `#E4E2D8` |
| Console (Terminal/Log) | `#070807` (`#D7E0D4`) | `#111311` (`#E2E8DF`) |
| Primary Ink | `#E8ECE6` | `#111311` |
| Secondary Ink | `#B4BDB0` | `#373C36` |
| Muted Ink | `#8E988A` | `#52584F` |
| Primary Accent | `#F59E0B` (ink `#0B0C0B`) | `#B45309` (ink `#FFFFFF`) |
| Nominal / Bypass | `#4ADE80` | `#15803D` |
| Compute Cyan/Blue | `#67E8F9` | `#0369A1` |
| Fault / Destructive | `#F87171` / `#B91C1C` | `#B91C1C` |

- **Typography:** `IBM Plex Sans` + `IBM Plex Mono` (`display=swap`), hard `12px` (`0.75rem`) floor, `tabular-nums`, `text-wrap: balance`, zero `Inter`/`Roboto`, zero ALL-CAPS eyebrows.
- **Theme Persistence:** Stored in `localStorage` (`poco_panel_theme`), syncs `data-theme`, `<meta name="theme-color">`, and re-renders inline SVG charts from live CSS variables (`--chart-*`).

## 3. Preserved Technical Contract

- All Rust backend source files (`panel/src/*.rs`) remain untouched.
- Exact `href="/styles.css"` and `src="/app.js"` strings preserved for Rust `APP_VERSION` cache-busting; zero inline `<script>`, `style=`, or `on*=` attributes (strict `PANEL_CSP`).
- All static DOM IDs across all 7 views and 9 modals remain intact for `app.js` and `panel/tests/api_tests.rs`.
