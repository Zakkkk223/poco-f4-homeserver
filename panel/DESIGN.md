# POCO F4 (`munch`) — Design System Specification & UI Audit

> **Scope:** Authoritative design specification and Web Interface Guidelines / Impeccable audit for **POCO Panel v2.1** (`panel/static/*`, v2.1.2) and the **Public Edge Default Page** (`ubuntu/sites/default/index.html`).
>
> **Hard Build Constraint:** Do **NOT** modify `panel/src/lib.rs` or any `.rs` file. All 5 static assets (`index.html`, `styles.css`, `app.js`, `icon.svg`, `manifest.json`) are already embedded via `include_bytes!`, and `PANEL_CSP` already permits self-hosted assets plus Google Fonts (`https://fonts.googleapis.com` / `https://fonts.gstatic.com`) and `data:` images.

---

## 1. Product Truth & Surface Modes

Every design decision derives from real hardware, real operational constraints, and the physical environment where this software runs 24/7.

### Hardware & Stack Truth (Do Not Invent Claims or Fake Stats)
- **Device:** Xiaomi POCO F4 (`munch`), Qualcomm Snapdragon 870 (7 nm, 8-core ARM64 `aarch64`), 4500 mAh Li-Po cell under 24/7 hardware bypass charging (`45%–55%`, target thermal envelope `< 38°C`, alert `>= 40°C`).
- **Host / OS:** LineageOS 23.2 Official Vanilla + **Ki-Kernel** (AOSP, `/proc/bypass_charging`, `/proc/fast_charge`, `/proc/ki_profile`, ZRAM `zstd` 3 GiB, BBRv3) running **Ubuntu 24.04 LTS ARM64** via **Droidspaces-OSS** with native `systemd` (PID 1).
- **Control Plane (`POCO Panel v2.1`):** Single Rust (`Axum`) binary (~6–12 MB RAM), zero-build Vanilla HTML/CSS/JS PWA embedded in the binary, bound strictly to `127.0.0.1:7777` and exposed privately via **Tailscale Serve HTTPS (`:7443`)**.
- **Public Edge (`ubuntu/sites/default/index.html`):** Static default landing response served by **Caddy** (`:80`) behind **Cloudflare Tunnel** inside the isolated Docker `public-edge` network. Admin ports (`7777`, `8787`, `20128`, `3001`, `5678`, `8222`, `3000`, `3080`, `8082`) are strictly private on Tailscale and never proxied publicly.

### Surface Mode Split

| Surface | Mode | Primary Job | Physical Use Scene | Ambition & Restraint Bar |
|---|---|---|---|---|
| **POCO Panel v2.1** (`panel/static/*`) | **Operate** | Monitor 24/7 telemetry, control Ki-Kernel power/thermals, manage systemd/Docker/Caddy, edit files, and run WebSocket PTY commands. | Accessed via phone PWA (Add to Home Screen, often in dim rooms/bedside thermal checks) and laptop over Tailscale. | **Precision & restraint.** Earned familiarity, dense scanability, fixed `rem` scale, instant state-driven motion (`140–200ms`), zero ornament. The tool disappears into the task. |
| **Public Edge Default** (`ubuntu/sites/default/index.html`) | **Persuade / Experience** hybrid | Confirm Caddy + Cloudflare Tunnel edge health honestly, communicate the bespoke POCO F4 ARM64 architecture, and guide the operator to deploy their first site. | Opened in desktop/mobile browsers over Cloudflare Tunnel when hitting an unmapped public hostname or verifying deployment. | **Distinctive architectural presence.** Asymmetric hardware spec plate + operator quick-start; zero SaaS card clichés, zero fake live counters, fast single-file first paint. |

---

## 2. Cohesive Anti-AI-Slop Visual Direction: "Anodized Silicon Instrument"

### What We Are Replacing (Anti-Reference)
The current UI ships a generic dark-template kit: GitHub-dark blue-slate (`#111315` / `#181B1F`), stock Tailwind accents (`#38BDF8`, `#22C55E`, `#F59E0B`, `#EF4444`), failing `#6B7280` muted ink (`3.27:1–3.97:1`), unloaded `'Inter'` font declarations, double-declared elevation (`1px` border + wide drop shadow + inset highlight), decorative `backdrop-filter: blur()`, left-bar accent stripes on rounded notices/toasts, ALL-CAPS tracked labels, middle-dot meta chains (`A · B · C`), Unicode glyph buttons (`✕`, `↗`), and an eyebrow kicker on `ubuntu/sites/default/index.html`.

### The Replacement World
Grounded in **Xiaomi POCO's industrial hardware heritage** (matte anodized tungsten-black chassis + POCO Signal Gold accents) and **laboratory bench telemetry instruments** (Tektronix / Fluke / Braun industrial panels):
- **Warm Anodized Obsidian Surfaces** — zero blue-SaaS cast, zero pure `#000`/`#0B0B0B` void.
- **POCO Signal Gold (`#E8B923`)** reserved strictly for **user intent & hardware identity** (primary CTA buttons, active tab selection, keyboard `:focus-visible` rings, brand mark). Never used for warnings or decorative washes.
- **Four Orthogonal Telemetry Channels** separated cleanly in hue from Signal Gold so color-blind and high-speed scanning never collide (cool-to-warm progression on load bars: Steel-Cyan → Thermal Copper → Fault Crimson).
- **Single-Declared Elevation (Border-Only Architecture):** Zero wide drop shadows and zero inset shine on panels, cards, inputs, or buttons. Hierarchy comes strictly from stepped matte surface tones + crisp `1px` structural hairlines. Floating modals/toasts sit on a distinct raised plate (`#22241F`) with a crisp `1px solid var(--border-strong)` border over a flat opaque scrim (no `backdrop-filter: blur()`).

### Core Base Palette (6 Named Hex Tokens)

| Token Name | CSS Variable | Hex | Role | Verified WCAG 2.1 Contrast |
|---|---|---|---|---|
| **Obsidian Chassis** | `--bg-base` | `#111210` | Page canvas, input wells, `<meta name="theme-color">`, PWA background | — |
| **Anodized Plate** | `--bg-surface` | `#191A17` | Primary panels, telemetry strips, tables (rail step: `--bg-sidebar: #141512`; terminal/code well: `--bg-console: #0B0C0A`) | — |
| **Machined Control** | `--bg-elevated` | `#22241F` | Buttons, active tabs, chips, modal/toast plates (hover step: `--bg-hover: #2A2D27`) | — |
| **Titanium Ink** | `--text-primary` | `#F0EFEA` | Primary copy, headings, telemetry figures, active labels | **16.32:1** on `#111210` · **15.18:1** on `#191A17` · **13.61:1** on `#22241F` |
| **Brushed Pewter** | `--text-muted` | `#96978D` | Captions, table headers, placeholders, chart axis ticks, hints (mid step `--text-secondary: #B8B8AE`) | **6.36:1** on `#111210` · **5.92:1** on `#191A17` · **5.30:1** on `#22241F` (secondary: **7.84:1–9.40:1**) |
| **POCO Signal Gold** | `--accent-gold` | `#E8B923` | Primary CTA fill (`#111210` ink), active nav indicator, `:focus-visible` ring, brand emblem (hover: `#F2C94C`) | **10.19:1** (`#111210` on `#E8B923`) · **9.48:1** (`#E8B923` on `#191A17`) · **8.50:1** on `#22241F` |

### Functional State Vocabulary (Telemetry & Alerts)

| Semantic Role | CSS Variable | Dot / Stroke / Bar | Text / Badge Ink | Soft Tinted Bg (14% on `#191A17`) | Verified Text Contrast |
|---|---|---|---|---|---|
| **Nominal / Bypass / RAM** | `--accent-emerald` | `#3CC878` | `#5CE094` | `rgba(60, 200, 120, 0.14)` (`#1E3225`) | **8.16:1** in badge · **8.09:1** stroke on surface |
| **Telemetry / CPU / Info** | `--accent-blue` | `#56B4D3` | `#7CCCE6` | `rgba(86, 180, 211, 0.14)` (`#223031`) | **7.58:1** in badge · **7.38:1** stroke on surface |
| **Thermal Warm / Warning** | `--accent-amber` | `#F08338` | `#F7A163` | `rgba(240, 131, 56, 0.14)` (`#37291C`) | **6.84:1** in badge · **6.67:1** stroke on surface |
| **Fault / Stop / Critical** | `--accent-red` | `#F26464` | `#FCA5A5` | `rgba(242, 100, 100, 0.14)` (`#372422`) | **7.69:1** in badge · **5.06:1** on `#22241F` |
| **Destructive Solid CTA** | `--btn-danger-bg` | `#B91C1C` (hover `#991B1B`) | `#FFFFFF` | Solid destructive confirm button only | **6.47:1** (`#FFFFFF` on `#B91C1C`, fixes current `3.76:1` fail!) |

**Hairline Borders (Warm-Tinted, Not Cool White):**
- `--border-divider: rgba(240, 239, 234, 0.07)` — internal row/cell dividers.
- `--border-subtle: rgba(240, 239, 234, 0.12)` — outer panel & control boundaries.
- `--border-strong: rgba(240, 239, 234, 0.24)` — interactive hover borders, modal & toast boundaries.

> **JS Chart Color Sync (`panel/static/app.js`):** Update hardcoded SVG chart colors in `renderSingleChart` / `renderHistoryCharts`:
> - Axis ticks (`app.js:817-823`): `#6B7280` → `#96978D`
> - Endpoint ring stroke (`app.js:827`): `#181B1F` → `#191A17`
> - Suhu Baterai (`app.js:853`): `#F59E0B` → `#F08338`
> - CPU (`app.js:867`): `#38BDF8` → `#56B4D3`
> - RAM (`app.js:881`): `#22C55E` → `#3CC878`

---

### Typography Plan (CSP-Safe & Offline-Resilient)

- **Selected Families:** **`IBM Plex Sans`** (`400;500;600;700`) for all UI chrome, headings, prose, and controls + **`IBM Plex Mono`** (`400;500;600`) strictly for live numeric telemetry, paths (`/proc/*`, `ubuntu/*`), hostnames/IPs, ports, timestamps, Caddyfile/text editors, logs, and terminal PTY output.
  - **Why:** Engineered explicitly for precision hardware/industrial instrumentation; zero overlap with AI-overused faces (`Inter`, `Roboto`, `Geist`, `Plus Jakarta Sans`, `Space Grotesk`, `Fraunces`); matched x-height between Sans and Mono; unambiguous `0`/`O` and `1`/`l`/`I` glyphs.
  - **CSP & Zero-Rust Loading Strategy:** Because `panel/src/lib.rs` must remain untouched and `PANEL_CSP` already allows `style-src 'self' 'unsafe-inline' https://fonts.googleapis.com` and `font-src 'self' https://fonts.gstatic.com`, load via non-blocking `<link rel="preconnect">` + Google Fonts stylesheet with `&display=swap` in `panel/static/index.html` (and optionally in `ubuntu/sites/default/index.html`, where Cloudflare Tunnel guarantees WAN access).
  - **Offline Fallback Stack (Zero Overused Names):**
    ```css
    --font-sans: 'IBM Plex Sans', system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
    --font-mono: 'IBM Plex Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    ```
    *Do NOT list `'Inter'` or `'Roboto'` anywhere in `font-family`.*
- **Operate Mode Scale (Fixed `rem`, Tight ~1.15–1.2 Ratio, Hard `12px` Floor):**
  - Page title (`h1.page-title` / `h2.page-title`): `1.375rem` (`22px`), weight `600`, tracking `-0.02em`, `line-height: 1.25`, `text-wrap: balance`.
  - Panel heading (`h2.panel-title` / `h3.panel-title`): `0.9375rem` (`15px`), weight `600`, tracking `-0.01em`, `text-wrap: balance`.
  - Telemetry primary readout (`.telemetry-value` / `.power-stat-val`): `1.5rem` (`24px`), weight `600`, tracking `-0.025em`, `font-variant-numeric: tabular-nums`.
  - Body & table cells: `0.875rem` (`14px`), `line-height: 1.5`, prose measure capped at `65ch–72ch`.
  - Secondary descriptions & hints (`.panel-desc`, `.control-hint`, `.form-hint`): `0.8125rem` (`13px`) — never below `12px`.
  - Compact labels, table headers, badges, chart ticks, mobile tab labels: **`0.75rem` (`12px`) MINIMUM** — zero `0.6rem` / `0.7rem` / `0.72rem` anywhere!
- **Typographic Craft Rules:**
  - Zero `text-transform: uppercase` with wide letter-spacing on labels, subheads, or table headers. Use clean sentence/Title case with `font-weight: 500` and `--text-muted` (`#96978D`).
  - Zero middle-dot metadata chains (`A · B · C`). Separate metadata chips using clean flex gaps (`gap: 12px`) or thin vertical rules (`border-left: 1px solid var(--border-divider)`).
  - Apply `font-variant-numeric: tabular-nums` to all numeric displays, badges, chart stats, timestamps, and table columns.
  - Proper punctuation: `…` (`U+2026`, never `...`), curly quotes `“` `”` in Indonesian prose, `&nbsp;` between values and units (`38°C`, `100&nbsp;MB`, `8&nbsp;Core`).
  - Wrap technical identifiers/paths/brand names (`POCO Panel`, `munch`, `Snapdragon 870`, `Ki-Kernel`, `Caddyfile`, `<code class="mono">`, `<pre>`) with `translate="no"`.

---

### Layout, Surface Architecture & Navigation

#### POCO Panel v2.1 (`Operate` Mode)
```text
Desktop (>= 820px)                              Mobile (< 820px)
+--------------+----------------------------+   +------------------------------+
| POCO Panel   | POCO F4 Home Server   [Ref]|   | [Icon] POCO Panel  ●  [Ref]  | <- sticky opaque rail
| munch/ubuntu | Host | Uptime | Kernel | IP|   +------------------------------+
|--------------|----------------------------+   | Content Container (14px pad) |
| [■] Ringkasan| +------------------------+ |   | - 2x2 Telemetry Grid         |
| [ ] Daya     | | CPU | RAM | ZRAM | UFS | |   | - 2x2 Summary Strip          |
| [ ] Layanan  | | Net | TS  | Bat  | Temp| |   | - Stacked Charts / Rows      |
| [ ] Hosting  | +------------------------+ |   |                              |
| [ ] Berkas   | +------------------------+ |   +------------------------------+
| [ ] Terminal | | Tren 24 Jam  [1J|6J|24J] |   | [Ringkasan][Daya][Layanan]→  | <- scrollable rail,
| [ ] Sistem   | | Temp  |  CPU  |  RAM   | |   +------------------------------+    min 68x48px/tab,
|--------------| +------------------------+ |                                       12px labels, 0 page overflow
| ● Terhubung  | +------------------------+ |
|     14:22:09 | | Akses Cepat  [Atur URL]| |
+--------------+----------------------------+
```

1. **Panel Padding Hygiene (Fixes `impeccable detect` `[cramped-padding]`):**
   - Every bordered `.panel` must give inner content breathing room (`>= 12px`) rather than letting raw text sit flush against the outer border.
   - For headerless grid panels (`index.html:160` Telemetri Server and `index.html:747` Status Layanan Hosting), either add a clean `.panel-header` bar (`padding: 14px 20px`) OR add `padding: 12px` on the wrapper (`.panel--padded-grid`) with cleanly divided inner cells so no child text lands flush against `.panel`'s border.
2. **Zero Side-Stripe Borders (Fixes `impeccable detect` `[side-tab]`):**
   - `.security-notice` (`styles.css:1065`) and `.toast` (`styles.css:1849-1863`): delete `border-left: 3px solid ...`. Use a **uniform `1px` semantic border** around all 4 sides, a subtle tinted surface (`rgba(..., 0.10)`), and a crisp leading SVG icon (`16px`, `stroke-width: 1.85`, `aria-hidden="true"`).
3. **Zero Nested Cards & Consistent Radii:**
   - Outer `.panel`: `border-radius: 12px` (`--radius-lg`).
   - Inner controls, inputs, buttons, code wells, notices, toasts: `border-radius: 6px` (`--radius-sm`).
   - Status pills/switches: `border-radius: 999px` (pill for small status/toggle controls only).
   - Keep zero nested `.panel` inside `.panel`.
4. **Mobile Bottom Navigation (`< 820px`, Fixes `[tiny-text]` & Touch Targets):**
   - Replace the cramped 7-column grid (`55px` wide, `9.6px` font) with a horizontally scrollable, snap-assisted opaque rail (`background: var(--bg-sidebar); border-top: 1px solid var(--border-subtle); display: flex; overflow-x: auto; overscroll-behavior-x: contain; scroll-snap-type: x proximity; scrollbar-width: none; padding: 6px max(8px, env(safe-area-inset-right)) calc(6px + env(safe-area-inset-bottom)) max(8px, env(safe-area-inset-left));`).
   - Each `.mobile-tab`: `flex: 1 0 auto; min-width: 68px; min-height: 48px; padding: 6px 10px; font-size: 0.75rem; scroll-snap-align: center;` — active tab marked with crisp top indicator or `--bg-elevated` pill + `--accent-gold` icon & ink.
   - Guarantees: `>= 48px` touch height, `12px` legible labels, all 7 `#tab-*` buttons remain directly clickable in DOM, and `document.documentElement.scrollWidth <= window.innerWidth` (`0` page horizontal overflow at `390px`!).
5. **Iconography & PWA Identity (`panel/static/icon.svg` & `manifest.json`):**
   - Replace ALL raw Unicode glyphs (`✕` on 8 modal close buttons, `×` in toast close button, `↗` on GitHub release link, `↓`/`↑` in network summary if styled as icons) with consistent `16px–18px` inline SVGs (`fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"`).
   - Redesign `panel/static/icon.svg` to the new palette: `#111210` maskable chassis, `#191A17` recessed rack blades, `#E8B923` POCO Signal Gold primary rail, `#3CC878` bypass LED, `#56B4D3` telemetry channel.
   - Update `manifest.json` `background_color` & `theme_color` and `index.html` `<meta name="theme-color">` from `#111315` → `#111210`.

#### Public Edge Default Page (`ubuntu/sites/default/index.html` — `Persuade / Experience` Hybrid)
```text
Desktop (1440px, left-aligned max-width 980px)
+-------------------------------------------------------------------+
| [Logo] POCO F4 Edge Node          munch / aarch64 / Caddy :80     | <- <header> hardware bar
+-------------------------------------------------------------------+
| POCO F4 Home Server                          [● Edge Aktif]       | <- <h1> + honest static status
| Reverse proxy Caddy dan Cloudflare Tunnel berjalan pada Ubuntu    |    (NO eyebrow kicker above h1!)
| 24.04 ARM64 di atas hardware Xiaomi POCO F4 (munch).              |
|                                                                   |
| +---------------------------------+ +---------------------------+ |
| | Mulai Hosting Situs             | | Spesifikasi Node          | | <- Asymmetric 1.15fr / 0.85fr
| | 1. Taruh berkas di ubuntu/sites/| | Perangkat  POCO F4 munch  | |    border-ruled ledger
| | 2. Petakan di Caddyfile         | | SoC        Snapdragon 870 | |
| | +-----------------------------+ | | Kernel     Ki-Kernel AOSP | |
| | | http://web.domainanda.com { | | | Sistem     Ubuntu 24.04   | |
| | |   root * /srv/sites/web     | | | Edge       Caddy + CF     | |
| | |   file_server               | | | Isolasi    public-edge    | |
| | +-----------------------------+ | +---------------------------+ |
| +---------------------------------+                               |
| ----------------------------------------------------------------- |
| Batas Keamanan: Port admin & homelab hanya melalui Tailscale.     | <- <footer>
+-------------------------------------------------------------------+
```
- **Shared DNA:** Exact same 6-token Obsidian/Anodized/Gold palette + `IBM Plex Sans` / `IBM Plex Mono` (`display=swap` with instant system fallback), border-only elevation, zero glass blur, zero eyebrow kickers, zero 3-card grids, zero nested cards, zero fake telemetry numbers.
- **Standalone Self-Containment:** Single HTML file with inline CSS, inline SVG favicon (`data:image/svg+xml,...`) so zero `/favicon.ico` 404s, `<meta name="description">`, `<meta name="theme-color" content="#111210">`, skip link, semantic `<header>/<main>/<section>/<footer>`, `:focus-visible`, `prefers-reduced-motion`, responsive down to `360px` with zero horizontal overflow.

---

## 3. Preserved Technical Contract (Strict Invariants for `@panel-designer`)

### A. Rust Backend & `api_tests.rs` Invariants (DO NOT BREAK)
1. **Read-Only Rust Code:** Do NOT edit `panel/src/*` or `panel/tests/*`.
2. **Exact Cache-Busting Strings (`panel/src/lib.rs:953-966`):** `panel/static/index.html` MUST retain these exact double-quoted substrings verbatim so Axum injects `?v={APP_VERSION}`:
   - `href="/styles.css"`
   - `src="/app.js"`
3. **Static Asset Routes (`panel/tests/api_tests.rs:52-83`):** All 5 files must remain valid, non-empty, and served at `/`, `/styles.css`, `/app.js`, `/manifest.json`, `/icon.svg`.
4. **CSP Compliance (`panel/src/lib.rs:51`):**
   - `script-src 'self'` → **ZERO inline `<script>` blocks and ZERO inline `on*=""` attributes** in `index.html`.
   - `style-src 'self' 'unsafe-inline' https://fonts.googleapis.com` and `font-src 'self' https://fonts.gstatic.com` → Google Fonts links allowed; no other external CSS/font origins.
   - `img-src 'self' data:` → Local images and `data:` SVGs allowed; no external image hosts.
   - Remove all inline `style="..."` from `index.html` anyway for CSS cleanliness.

### B. Required Query Selectors & `data-*` Contracts Used by `app.js`
Preserve EVERY selector and attribute below verbatim:
- **View Switching & Navigation:**
  - `.view-section` with IDs: `view-overview`, `view-power`, `view-services`, `view-hosting`, `view-files`, `view-terminal`, `view-maintenance` (toggles `.is-active`).
  - `[data-view]` buttons for all 7 views (`overview`, `power`, `services`, `hosting`, `files`, `terminal`, `maintenance`) in BOTH desktop sidebar (`nav-*`) and mobile nav (`tab-*`) — toggles `.is-active` & `aria-selected`.
- **Interactive Chip & Selector Attributes:**
  - `.files-chip[data-path]` (`""`, `"stacks"`, `"backups"`, `"scripts"`) — toggles `.is-active`.
  - `.cmd-chip[data-cmd]` (`"docker ps"`, `"free -h"`, `"df -h"`, `"hermes doctor"`, `"cat /proc/bypass_charging"`, `"uptime"`).
  - `data-profile="0"|"1"|"2"` on `#profile-btn-0..2`; `data-range="1h"|"6h"|"24h"` on `#btn-range-1h|6h|24h`.
  - `data-testid="log-source-select"` on `#select-log-source`.
  - Dynamic JS attributes/classes styled by CSS: `data-label` (mobile stacked table cells), `data-configured`, `data-running`, `data-entry-path`, `data-crumb-path`, `tr.is-selected`, `input.files-row-check`, `.files-panel.is-dragover`, `.files-crumb-btn.is-current`, `.files-empty-row`, `.segment-btn.is-selected`.
- **Dynamic Class Hooks Applied by `app.js` (CSS MUST Define All of These):**
  - Status dots: `.status-dot`, `.status-dot--emerald`, `.status-dot--amber`, `.status-dot--red`, `.status-dot--blue`
  - Badges: `.badge`, `.badge--emerald`, `.badge--amber`, `.badge--red`, `.badge--blue`
  - Progress bars: `.progress-fill`, `.progress-fill--emerald`, `.progress-fill--amber`, `.progress-fill--red`
  - Temperature text: `.temp-emerald`, `.temp-amber`, `.temp-red`
  - Buttons: `.btn`, `.btn--primary`, `.btn--danger`, `.btn--danger-solid`, `.btn--ghost`, `.btn--sm`, `.btn--xs`
  - Toasts: `.toast`, `.toast--info`, `.toast--success`, `.toast--warning`, `.toast--error`, `.toast-close`
  - Tables/Files: `.cell-primary`, `.cell-check`, `.cell-meta-size`, `.cell-meta-time`, `.cell-actions`, `.svc-name-cell`, `.svc-primary`, `.svc-unit-id`, `.svc-desc`, `.svc-status-cell`, `.svc-actions`, `.table-empty`, `.file-entry-cell`, `.file-entry-btn`, `.file-entry-copy`, `.file-entry-name`, `.file-entry-meta`, `.file-icon`, `.file-icon--dir`, `.file-icon--image`, `.file-icon--text`, `.files-checkbox`, `.files-crumb-btn`, `.files-crumb-sep`, `.chart-svg`, `.chart-empty`

### C. Exhaustive DOM ID Checklist (All 296 Static IDs Must Remain Verbatim)
- **Shell & Navigation (23):** `sidebar-hostname`, `nav-overview`, `nav-power`, `nav-services`, `nav-hosting`, `nav-files`, `nav-terminal`, `nav-maintenance`, `demo-badge-sidebar`, `conn-dot-sidebar`, `conn-text-sidebar`, `last-sync-sidebar`, `mobile-hostname`, `demo-badge-mobile`, `conn-dot-mobile`, `btn-mobile-refresh`, `tab-overview`, `tab-power`, `tab-services`, `tab-hosting`, `tab-files`, `tab-terminal`, `tab-maintenance`, `toast-container` (24 total).
- **View 1 — Overview (78):** `view-overview`, `overview-title`, `meta-hostname`, `meta-uptime`, `meta-kernel`, `meta-ip`, `demo-badge-overview`, `btn-refresh-overview`, `metric-cpu-load`, `metric-cpu-pct`, `bar-cpu`, `metric-ram-pct`, `metric-ram-used`, `bar-ram`, `metric-ram-total`, `metric-zram-algo`, `metric-zram-used`, `bar-zram`, `metric-zram-total`, `metric-disk-pct`, `metric-disk-used`, `bar-disk`, `metric-disk-total`, `summary-net-io`, `summary-net-ips`, `summary-bat-cap`, `summary-bat-badge`, `summary-bat-temp`, `summary-ki-profile`, `panel-history`, `history-meta-text`, `btn-range-1h`, `btn-range-6h`, `btn-range-24h`, `chart-temp-latest`, `chart-temp-svg`, `chart-temp-min`, `chart-temp-avg`, `chart-temp-max`, `chart-cpu-latest`, `chart-cpu-svg`, `chart-cpu-min`, `chart-cpu-avg`, `chart-cpu-max`, `chart-ram-latest`, `chart-ram-svg`, `chart-ram-min`, `chart-ram-avg`, `chart-ram-max`, `btn-toggle-links-editor`, `link-hermes-webui`, `url-display-hermes`, `link-nine-router`, `url-display-ninerouter`, `link-uptime-kuma`, `url-display-uptimekuma`, `link-n8n`, `url-display-n8n`, `link-adguard`, `url-display-adguard`, `link-vaultwarden`, `url-display-vaultwarden`, `link-stirling-pdf`, `url-display-stirling-pdf`, `links-editor-panel`, `form-links`, `btn-autofill-tailnet`, `input-tailnet-host`, `input-url-hermes`, `input-url-ninerouter`, `input-url-uptimekuma`, `input-url-n8n`, `input-url-adguard`, `input-url-vaultwarden`, `input-url-stirling-pdf`, `links-error-msg`, `btn-cancel-links`, `btn-save-links`.
- **View 2 — Power & Kernel (24):** `view-power`, `power-status-badge`, `power-capacity`, `power-capacity-bar`, `power-status-text`, `power-temp`, `power-temp-hint`, `power-voltage`, `power-current`, `power-current-hint`, `switch-bypass-charging`, `switch-fast-charge`, `profile-btn-0`, `profile-btn-1`, `profile-btn-2`, `telegram-status-badge`, `form-power-config`, `input-resume-pct`, `input-pause-pct`, `input-max-temp-c`, `input-telegram-token`, `input-telegram-chat-id`, `power-config-error`, `btn-save-power-config`.
- **View 3 — Services & Docker (8):** `view-services`, `btn-refresh-services`, `btn-update-stack`, `btn-docker-prune`, `systemd-count-badge`, `systemd-tbody`, `docker-count-badge`, `docker-tbody`.
- **View 4 — Hosting & Tunnel (18):** `view-hosting`, `btn-refresh-hosting`, `btn-hosting-reload`, `btn-hosting-toggle`, `hosting-caddy-dot`, `hosting-caddy-badge`, `hosting-caddy-status`, `hosting-cf-dot`, `hosting-cf-badge`, `hosting-cf-status`, `hosting-token-badge`, `hosting-sites-badge`, `hosting-sites-tbody`, `hosting-caddyfile-path`, `input-caddyfile`, `hosting-caddyfile-error`, `btn-reset-caddyfile`, `btn-save-caddyfile`.
- **View 5 — File Manager (28):** `view-files`, `input-files-upload`, `btn-files-upload`, `btn-files-mkdir`, `btn-files-newfile`, `btn-files-refresh`, `files-dropzone`, `files-drop-overlay`, `files-drop-target-label`, `btn-files-up`, `files-breadcrumbs`, `files-upload-progress`, `files-upload-name`, `files-upload-stats`, `files-upload-pct`, `btn-files-upload-cancel`, `files-upload-bar`, `input-files-search`, `select-files-sort`, `checkbox-files-all-mobile`, `btn-files-delete-selected`, `files-stats-badge`, `files-table`, `checkbox-files-all`, `files-tbody`, `files-drop-hint`, `files-max-upload-hint`.
- **View 6 — Terminal (16):** `view-terminal`, `term-status-dot`, `term-status-text`, `btn-term-reconnect`, `btn-term-clear`, `chip-cmd-docker-ps`, `chip-cmd-free`, `chip-cmd-df`, `chip-cmd-hermes-doctor`, `chip-cmd-bypass`, `chip-cmd-uptime`, `terminal-output`, `form-terminal-input`, `terminal-input`, `btn-term-ctrlc`, `btn-term-send`.
- **View 7 — Maintenance & Logs (24):** `view-maintenance`, `rclone-status-badge`, `btn-backup-now`, `backups-tbody`, `log-line-count`, `select-log-source`, `select-log-lines`, `btn-refresh-logs`, `btn-copy-logs`, `log-viewer-output`, `panel-update`, `update-status-badge`, `update-current-version`, `update-latest-version`, `update-arch`, `update-notes-wrap`, `update-notes`, `update-release-link`, `update-repo-label`, `btn-check-update`, `btn-apply-update`, `btn-hermes-doctor`, `btn-hermes-update`, `btn-reboot-server`.
- **Modals (76):**
  - Login: `modal-login`, `login-modal-title`, `form-login`, `input-login-password`, `login-error-msg`, `btn-login-submit`
  - Output: `modal-output`, `modal-output-title`, `modal-output-meta`, `btn-close-output`, `modal-output-body`, `btn-copy-output`, `btn-close-output-footer`
  - Update: `modal-update`, `modal-update-title`, `btn-close-update`, `modal-update-desc`, `btn-cancel-update`, `btn-confirm-update`
  - Reboot: `modal-reboot`, `modal-reboot-title`, `btn-close-reboot`, `btn-cancel-reboot`, `btn-confirm-reboot`
  - File Mkdir: `modal-file-mkdir`, `modal-mkdir-title`, `btn-close-mkdir`, `form-file-mkdir`, `mkdir-parent-label`, `input-mkdir-name`, `mkdir-error-msg`, `btn-cancel-mkdir`, `btn-submit-mkdir`
  - File New: `modal-file-new`, `modal-newfile-title`, `btn-close-newfile`, `form-file-new`, `newfile-parent-label`, `input-newfile-name`, `input-newfile-content`, `newfile-error-msg`, `btn-cancel-newfile`, `btn-submit-newfile`
  - File Rename: `modal-file-rename`, `modal-rename-title`, `btn-close-rename`, `form-file-rename`, `rename-source-path`, `input-rename-name`, `input-rename-dest`, `rename-error-msg`, `btn-cancel-rename`, `btn-submit-rename`
  - File Delete: `modal-file-delete`, `modal-file-delete-title`, `btn-close-file-delete`, `file-delete-desc`, `file-delete-list`, `btn-cancel-file-delete`, `btn-confirm-file-delete`
  - File Preview/Editor: `modal-file-preview`, `file-preview-title`, `file-preview-dirty-badge`, `file-preview-meta`, `btn-close-file-preview`, `file-preview-loading`, `file-editor-wrap`, `file-editor-truncated`, `input-file-editor`, `file-editor-error`, `file-image-wrap`, `img-file-preview`, `file-image-error`, `file-preview-hint`, `btn-file-preview-download`, `btn-close-file-preview-footer`, `btn-file-editor-save`

---

## 4. Actionable Web Interface Guidelines & Impeccable Audit (`file:line`)

### `panel/static/index.html`

- `panel/static/index.html:7` — `<meta name="theme-color" content="#111315">` → update to `#111210` to match Obsidian Chassis.
- `panel/static/index.html:12-15` — missing Google Fonts `<link rel="preconnect" href="https://fonts.googleapis.com">`, `<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>`, and `IBM Plex Sans` + `IBM Plex Mono` (`display=swap`); keep exact `href="/styles.css"` and `src="/app.js"` for Rust cache-busting.
- `panel/static/index.html:17-18` — missing skip-to-content link before `.app-shell` (`<a href="#main-content" class="skip-link">Lompat ke konten utama</a>`) and `id="main-content" tabindex="-1"` on `<main class="main-content">` (line 125).
- `panel/static/index.html:26,139,141,143,172,965` — middle-dot meta chains (`·`) → replace with clean spacing/hairline separators or commas; wrap brand/hardware tokens (`POCO Panel`, `munch`, `Snapdragon 870`, `Ki-Kernel`) in `translate="no"`.
- `panel/static/index.html:95,115,752,761,1012` — decorative `.status-dot` elements missing `aria-hidden="true"` (add sr-only status label next to `#conn-dot-mobile` instead of `title`-only).
- `panel/static/index.html:160,747` — `[cramped-padding]` headerless `.panel` wraps flush grid children directly against panel border → add `.panel-header` or `12px` wrapper inset so `impeccable detect` passes cleanly.
- `panel/static/index.html:246,316` — `[skipped-heading]` `<h1>` (`line 136`) skips `<h2>` directly to `<h3 class="panel-title">` → change both overview panel headings to `<h2 class="panel-title">` (and modal titles `lines 1308,1333,1354,1378,1402,1428,1461,1494,1517` to `<h2 class="modal-title">`).
- `panel/static/index.html:428-463,602-636,829,945-949,1039,1113-1130,1315,1410-1476,1541` — all `<input>`, `<select>`, `<textarea>` lack `name` attribute; add meaningful `name`, `autocomplete="off"` + `spellcheck="false"` on technical/non-auth fields, and `inputmode="numeric"` on `input-resume-pct`, `input-pause-pct`, `input-max-temp-c`, `input-telegram-chat-id`.
- `panel/static/index.html:467,639,831,1317,1412,1445,1478,1542,1548` — inline `.form-error-msg` containers missing `role="alert"` (or `aria-live="polite"`).
- `panel/static/index.html:628,690,721,755,764,770,799,829,923,945,986,1047,1091,1144,1315,1443,1526` — ASCII `"..."` → typographic `"…"` (`U+2026`).
- `panel/static/index.html:685,716,1312,1320,1334,1358,1361,1382,1385` — inline `style="..."` attributes → move to semantic CSS classes (`.col-actions`, `.modal-lead`, `.modal-note`, `.btn--full`).
- `panel/static/index.html:817,1530` — `[side-tab]` `.security-notice` styled with `border-left: 3px` on rounded box → switch to uniform `1px` semantic border + subtle tint + leading icon.
- `panel/static/index.html:875` — copy inconsistency `"Muat Ulang"` vs `"Segarkan"` (`lines 150,660,740,1138`) → standardize to `"Segarkan"`.
- `panel/static/index.html:1015-1016` — mixed English button labels `"Reconnect"` / `"Clear"` → localize to `"Sambung Ulang"` / `"Bersihkan"`.
- `panel/static/index.html:1049` — `#btn-term-ctrlc` relies on `title` only → add `aria-label="Kirim sinyal interupsi Ctrl+C"`.
- `panel/static/index.html:1058` — comment typo `VIEW 6: SISTEM...` → `VIEW 7: SISTEM...`.
- `panel/static/index.html:1176` — `"Buka halaman rilis GitHub ↗"` appends Unicode arrow `↗` to link text → replace with crisp external-link `<svg aria-hidden="true">`.
- `panel/static/index.html:1336,1355,1379,1403,1429,1462,1495,1522` — modal close buttons use raw Unicode `"✕"` → replace with consistent `16px` close `<svg aria-hidden="true">`.
- `panel/static/index.html:1547` — `[broken-image]` `<img id="img-file-preview">` missing `src` and `width`/`height` → set safe blank SVG placeholder `src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/%3E"` + `width="1" height="1"` (CSS controls rendered size).

### `panel/static/styles.css`

- `panel/static/styles.css:6-46` — replace generic GitHub/Tailwind palette and `'Inter'`/`'JetBrains Mono'` (`[overused-font]`) with the **Anodized Silicon Instrument** tokens and `IBM Plex Sans` / `IBM Plex Mono` stack from Section 2.
- `panel/static/styles.css:20` — `[low-contrast]` `--text-muted: #6B7280` fails WCAG AA across all surfaces (`3.27:1–3.97:1`) → `#96978D` (`5.30:1–6.36:1`).
- `panel/static/styles.css:68-90` — missing `::selection`, `caret-color`, `text-underline-offset`, `touch-action: manipulation`, `-webkit-tap-highlight-color`, `scrollbar-color`, `scroll-margin-top`, and `@media (pointer: fine) { html { overscroll-behavior: none; } }`.
- `panel/static/styles.css:178,259,482,657,732,850,899,988,1022,1146,1369,1513,1589,1630,2230,2607,2777` — `[tiny-text]` sizes below `12px` (`0.6rem`–`0.74rem`) → enforce **`0.75rem` (`12px`) hard minimum** (`0.8125rem` for hints/descriptions).
- `panel/static/styles.css:229,385,525,624,1304,1472,1769,1851` — double-declared elevation (`1px border` + `box-shadow` / inset highlight) → remove `box-shadow` and `--surface-highlight` on in-flow surfaces & modals; declare elevation once via stepped surface + crisp `1px` border.
- `panel/static/styles.css:295-315` — `.view-section` slide-up animation + `styles.css:1756,1879` animations have **zero `@media (prefers-reduced-motion: reduce)`** override → add global reduced-motion block disabling keyframe motion & transitions; simplify `viewFade` to fast `140ms` opacity-only (no `translateY` bounce on Operate tab switches).
- `panel/static/styles.css:331,405,1786` — headings missing `text-wrap: balance`.
- `panel/static/styles.css:577-586` — `.btn--danger-solid` (`#FFFFFF` on `#EF4444`) is `3.76:1` (FAILS AA!) → `#B91C1C` (hover `#991B1B`) with `#FFFFFF` ink (`6.47:1` PASS).
- `panel/static/styles.css:659,852,1148,1591,2609` — ALL-CAPS tracked labels (`text-transform: uppercase; letter-spacing: 0.05–0.06em`) → remove uppercase transform; use clean sentence/Title case (`font-size: 0.75rem`, `font-weight: 500`, `letter-spacing: 0`).
- `panel/static/styles.css:693` — `.progress-fill` transitions layout property `width` → prefer compositor-only `transform: scaleX()` with `transform-origin: left center` (paired with `app.js:211`).
- `panel/static/styles.css:1065,1849-1863` — `[side-tab]` `border-left: 3px solid` on rounded `.security-notice` and `.toast` → replace with uniform `1px` semantic border + subtle tint + leading SVG icon.
- `panel/static/styles.css:1108-1111,1192-1194,1223-1225,1537-1542` — `outline: none` without `:focus-visible` replacement on `.code-editor`, `.terminal-console`, `.terminal-input` → add crisp `2px solid var(--accent-gold)` `:focus-visible` ring to ALL interactive controls (`.mobile-tab`, `.launch-row`, `.launch-tile`, `.files-crumb-btn`, `.toast-close`, `.update-release-link`, `.files-checkbox`, `.code-editor`, `.terminal-console`, `.skip-link`) and `:focus-within` on `.terminal-input-bar` & `.files-search-wrap`.
- `panel/static/styles.css:1518-1544` — native `<select>` lacks explicit `<option>` dark styling → add `.form-select option { background-color: var(--bg-surface); color: var(--text-primary); }`.
- `panel/static/styles.css:1749,1915,2453,2759` — decorative `backdrop-filter: blur(...)` on `.modal-backdrop`, `.files-drop-overlay`, `.mobile-topbar`, `.mobile-bottom-nav` → remove decorative blur; use solid stepped rail surfaces and flat opaque modal scrim (`rgba(11, 12, 10, 0.82)`).
- `panel/static/styles.css:1744,1810,1699,1180,2269,2310` — missing `overscroll-behavior: contain` on `.modal-backdrop`, `.modal-output-pre`, `.log-console`, `.terminal-console`, `.file-delete-list`, `.file-preview-body`.
- `panel/static/styles.css:2447-2455` — `.mobile-topbar` missing `env(safe-area-inset-top/left/right)` and `#btn-mobile-refresh` needs `>= 44×44px` touch target on mobile.
- `panel/static/styles.css:2752-2798` — `.mobile-bottom-nav` squeezes 7 tabs into `repeat(7, minmax(0, 1fr))` with `0.6rem` (`9.6px`) text and `< 44px` height → convert to horizontally scrollable snapped rail (`min-width: 68px; min-height: 48px; font-size: 0.75rem`) with `overscroll-behavior-x: contain` and safe-area insets.
- *Guardrail:* Never introduce `transition: all` anywhere in `styles.css`.

### `panel/static/app.js`

- `panel/static/app.js:211` — if switching `.progress-fill` to compositor-friendly `transform: scaleX()`, update `el.style.width` → `el.style.transform = \`scaleX(${(clamped / 100).toFixed(4)})\`` (with CSS `width: 100%; transform-origin: left center;`).
- `panel/static/app.js:250-255` — toast close button uses raw Unicode `'×'` and `.toast` relies on left-edge border → inject consistent `14px` SVG close icon (`aria-hidden="true"`) and leading semantic status SVG icon (`info`/`success`/`warning`/`error`).
- `panel/static/app.js:350,2216,2262,2313,2389,2478,3079,3161,3230` — modals do not trap/move focus consistently (`openUpdateModal`, `openRebootModal`, `openOutputModal`, `openFileDeleteModal` skip focus) and none restore focus to `document.activeElement` on close → track `lastFocusedEl` and restore focus when closing modals.
- `panel/static/app.js:427-460,3268` — `role="tablist"` (`sidebar-nav`, `mobile-bottom-nav`) and `role="radiogroup"` (`Ki-Profile`) lack Arrow-key / Home / End keyboard navigation → add keyboard handler per WAI-ARIA tablist/radiogroup pattern.
- `panel/static/app.js:666,668,840,1861,1923,2500,2549,2615,2796,3123,3214` — middle-dot separators (`·`) and Unicode arrows (`↓`/`↑`) in dynamic strings → replace `·` with crisp comma/`|` or structured spans; use clean `"Rx 12.4 MB / Tx 4.1 MB"` (or SVG arrows).
- `panel/static/app.js:813-828,853,867,881` — hardcoded legacy SVG chart colors (`#6B7280`, `#181B1F`, `#F59E0B`, `#38BDF8`, `#22C55E`) → update to `#96978D`, `#191A17`, `#F08338`, `#56B4D3`, `#3CC878` and warm gridlines `rgba(240,239,234,0.08)`.
- `panel/static/app.js:970,1135,1585,2241,2292,2357` — form validation errors do not focus the first invalid input → `.focus()` the offending input on validation failure.
- `panel/static/app.js:1096,1401,1527,1556,1593,2429,2602,2754,2973,3057,3106,3118,3179,3199` — ASCII `"..."` → `"…"` (`U+2026`).
- `panel/static/app.js:1236,1327` — dynamically created `.status-dot` elements missing `aria-hidden="true"`.
- `panel/static/app.js:1872-1873,2241,2253,2292,2304,2357,2361,2379,2617` — straight quotes `"` in Indonesian prose → curly quotes `“` `”`; empty states for `backups-tbody` (`line 2931`), `hosting-sites-tbody` (`line 1484`), `systemd-tbody` (`line 1201`), `docker-tbody` (`line 1301`) should state the next actionable step.
- `panel/static/app.js:2465` — `img.removeAttribute('src')` leaves `<img id="img-file-preview">` without `src` after closing → reset to transparent `1×1` SVG data URI placeholder instead.
- `panel/static/app.js:3525` — `beforeunload` disconnects terminal only; add unsaved-changes guard (`if (state.caddyfileDirty || state.files.preview.dirty) { e.preventDefault(); e.returnValue = ''; }`).
- `panel/static/app.js:176-198` — `toLocaleString('id-ID', ...)` / `toLocaleTimeString('id-ID', ...)` is good; use `Intl.NumberFormat('id-ID', ...)` or consistent `tabular-nums` spacing (`\u00A0` before units) in `formatBytes`/`formatMb`.

### `panel/static/icon.svg` & `panel/static/manifest.json`

- `panel/static/icon.svg:1-12` — legacy dark blue-gray/Tailwind colors (`#181B1F`, `#2D333B`, `#38BDF8`, `#22C55E`, `#94A3B8`) → update to Anodized Obsidian (`#111210` / `#191A17`), POCO Signal Gold (`#E8B923`), Nominal Green (`#3CC878`), Telemetry Cyan (`#56B4D3`).
- `panel/static/manifest.json:9-10` — `"background_color": "#111315"` & `"theme_color": "#111315"` → `"#111210"`.

### `ubuntu/sites/default/index.html`

- `ubuntu/sites/default/index.html:1-73` — generic centered 520px dark card (`#111315` / `#181b1f`) with zero hardware character → rebuild into the asymmetric **Anodized Silicon Instrument** edge page (Section 2) sharing the exact 6-token Obsidian/Gold palette and `IBM Plex Sans`/`Mono`.
- `ubuntu/sites/default/index.html:4-6` — missing `<meta name="description">`, `<meta name="theme-color" content="#111210">`, and inline SVG `<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,...">` (prevents `/favicon.ico` 404).
- `ubuntu/sites/default/index.html:8-59` — missing `box-sizing: border-box`, `:focus-visible` ring (`2px solid #E8B923`), `@media (prefers-reduced-motion: reduce)`, `text-wrap: balance` on `h1`, `tabular-nums` on specs/ports, `::selection` theming, and `env(safe-area-inset-*)` mobile padding.
- `ubuntu/sites/default/index.html:62` — missing skip link (`<a href="#main-content" class="skip-link">`), missing semantic `<header>`, `<section>`, `<footer>` landmarks.
- `ubuntu/sites/default/index.html:64` — **BANNED eyebrow kicker** (`<div class="status"><span class="dot"></span>CADDY + CLOUDFLARE TUNNEL ONLINE</div>`) in ALL-CAPS monospace directly above `<h1>`, plus decorative `.dot` without `aria-hidden="true"` → **DELETE eyebrow above `<h1>`**. Place an honest static edge status indicator beside/below the heading or inside the hardware status bar, never above `<h1>`.
- `ubuntu/sites/default/index.html:66-71` — bare 2-sentence notice lacks truthful hardware & deployment guidance → present accurate POCO F4 (`munch`) / Snapdragon 870 / Ki-Kernel / Ubuntu 24.04 Droidspaces / Caddy + Cloudflare Tunnel (`public-edge`) spec ledger and concrete `ubuntu/sites/` + `ubuntu/caddy/Caddyfile` quick-start snippet with explicit Tailscale privacy boundary notice (never expose private admin ports).
