/* ==========================================================================
   POCO Panel v2 — Vanilla ES6 Frontend Controller
   Zero-build Offline PWA for POCO F4 munch Android Home Server
   ========================================================================== */

(() => {
  'use strict';

  const POLL_INTERVAL_MS = 3000;
  const HISTORY_POLL_MS = 60000;
  const EVENTS_POLL_MS = 15000;
  const TERMINAL_MAX_CHARS = 120000;
  const BLANK_IMG_DATA_URI =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/%3E";

  const DATETIME_FMT = new Intl.DateTimeFormat('id-ID', {
    year: 'numeric',
    month: 'short',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
  const SHORT_TIME_FMT = new Intl.DateTimeFormat('id-ID', {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
  const SHORT_DATE_FMT = new Intl.DateTimeFormat('id-ID', {
    day: '2-digit',
    month: 'short',
  });
  const CHART_TOOLTIP_FMT = new Intl.DateTimeFormat('id-ID', {
    day: '2-digit',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
  const FULL_TIME_FMT = new Intl.DateTimeFormat('id-ID', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
  });
  const NUM_1_FMT = new Intl.NumberFormat('id-ID', {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  const NUM_2_FMT = new Intl.NumberFormat('id-ID', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  const NUM_INT_FMT = new Intl.NumberFormat('id-ID', {
    maximumFractionDigits: 0,
  });

  const LOG_SOURCES = new Set([
    'hermes-webui',
    'hermes-gateway',
    '9router',
    'uptime-kuma',
    'caddy',
    'cloudflared',
    'n8n',
    'adguardhome',
    'vaultwarden',
    'stirling-pdf',
    'backup',
    'docker-maintenance',
    'poco-panel',
  ]);

  const QUICK_LINK_ENTRIES = [
    { key: 'hermes_webui', label: 'URL Hermes WebUI', anchorId: 'link-hermes-webui', displayId: 'url-display-hermes', inputId: 'input-url-hermes', portSuffix: '' },
    { key: 'nine_router', label: 'URL 9Router Dashboard', anchorId: 'link-nine-router', displayId: 'url-display-ninerouter', inputId: 'input-url-ninerouter', portSuffix: ':8443' },
    { key: 'uptime_kuma', label: 'URL Uptime Kuma', anchorId: 'link-uptime-kuma', displayId: 'url-display-uptimekuma', inputId: 'input-url-uptimekuma', portSuffix: ':9443' },
    { key: 'n8n', label: 'URL n8n', anchorId: 'link-n8n', displayId: 'url-display-n8n', inputId: 'input-url-n8n', portSuffix: ':5443' },
    { key: 'adguard', label: 'URL AdGuard Home', anchorId: 'link-adguard', displayId: 'url-display-adguard', inputId: 'input-url-adguard', portSuffix: ':3443' },
    { key: 'vaultwarden', label: 'URL Vaultwarden', anchorId: 'link-vaultwarden', displayId: 'url-display-vaultwarden', inputId: 'input-url-vaultwarden', portSuffix: ':8243' },
    { key: 'stirling_pdf', label: 'URL Stirling PDF', anchorId: 'link-stirling-pdf', displayId: 'url-display-stirling-pdf', inputId: 'input-url-stirling-pdf', portSuffix: ':8043' },
    { key: 'poco_panel', label: 'URL POCO Panel', anchorId: 'link-poco-panel', displayId: 'url-display-poco-panel', inputId: 'input-url-poco-panel', portSuffix: ':7443' },
    { key: 'public_site', label: 'URL Website Publik', anchorId: 'link-public-site', displayId: 'url-display-public-site', inputId: 'input-url-public-site', portSuffix: ':8080' },
    { key: 'orca_server', label: 'URL Orca Remote', anchorId: 'link-orca-server', displayId: 'url-display-orca-server', inputId: 'input-url-orca-server', portSuffix: ':6768' },
  ];

  const PROFILE_LABELS = {
    0: 'Hemat Daya',
    1: 'Seimbang',
    2: 'Performa',
  };

  const VALID_VIEWS = new Set([
    'overview',
    'power',
    'services',
    'hosting',
    'files',
    'terminal',
    'maintenance',
  ]);

  const THEME_STORAGE_KEY = 'poco_panel_theme';

  const state = {
    activeView: 'overview',
    theme: 'dark',
    authenticated: true,
    authRequired: false,
    overview: null,
    historyRange: '24h',
    historyData: null,
    historyLastFetch: 0,
    powerConfigLoaded: false,
    servicesLoaded: false,
    hostingLoaded: false,
    hostingStatus: null,
    caddyfileOriginal: '',
    caddyfileDirty: false,
    maintenanceLoaded: false,
    updateInfo: null,
    currentVersion: '',
    linksEditorOpen: false,
    pollTimer: null,
    overviewInFlight: false,
    isDisconnected: false,
    busyPowerControl: false,
    lastFocusedEl: null,
    files: {
      loaded: false,
      loading: false,
      rootLabel: 'Home',
      currentPath: '',
      parent: null,
      breadcrumbs: [],
      entries: [],
      totalDirs: 0,
      totalFiles: 0,
      totalSizeBytes: 0,
      maxUploadMb: 100,
      searchQuery: '',
      sortBy: 'name_asc',
      selectedPaths: new Set(),
      dragDepth: 0,
      uploadXhr: null,
      renameTarget: null,
      deleteTargets: [],
      compressPaths: [],
      extractTarget: null,
      preview: {
        open: false,
        mode: null,
        path: '',
        name: '',
        originalContent: '',
        dirty: false,
        truncated: false,
      },
    },
    terminal: {
      ws: null,
      connId: 0,
      connected: false,
      connecting: false,
      history: [],
      historyIdx: -1,
      draft: '',
      pendingCmds: [],
      buffer: '',
    },
    events: {
      items: [],
      unreadCount: 0,
      filter: 'all',
      lastFetch: 0,
      inFlight: false,
    },
    logs: {
      rawLines: [],
      pausedBuffer: [],
      filterQuery: '',
      live: false,
      paused: false,
      eventSource: null,
      maxLines: 1500,
    },
    processes: {
      mode: 'containers',
      sort: 'mem',
      data: null,
      inFlight: false,
    },
    dockerConfirm: {
      mode: null,
      name: '',
    },
    genericConfirm: {
      onConfirm: null,
    },
    cron: {
      jobs: [],
      editId: null,
    },
    ports: {
      items: [],
      filterQuery: '',
    },
    sessions: {
      data: null,
    },
    siteDeploy: {
      selectedFile: null,
      xhr: null,
    },
    analytics: {
      range: '7d',
      host: 'all',
      includeBots: false,
      filterQuery: '',
      data: null,
      recentVisitors: [],
      reqSeq: 0,
    },
  };

  /* ------------------------------------------------------------------------
     DOM Helpers
     ------------------------------------------------------------------------ */
  const $ = (id) => document.getElementById(id);

  function setText(id, value) {
    const el = $(id);
    if (el) el.textContent = value;
  }

  function safeHttpUrl(raw) {
    if (typeof raw !== 'string') return '';
    const trimmed = raw.trim();
    if (!trimmed) return '';
    try {
      const parsed = new URL(trimmed);
      if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
        return parsed.toString();
      }
    } catch (_) {
      return '';
    }
    return '';
  }

  function formatUptime(seconds) {
    const total = Math.max(0, Math.floor(Number(seconds) || 0));
    const days = Math.floor(total / 86400);
    const hours = Math.floor((total % 86400) / 3600);
    const mins = Math.floor((total % 3600) / 60);
    if (days > 0) return `${days}h ${hours}j ${mins}m`;
    if (hours > 0) return `${hours}j ${mins}m`;
    return `${mins}\u00A0menit`;
  }

  function formatBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n < 1024) return `${NUM_INT_FMT.format(Math.round(n))}\u00A0B`;
    if (n < 1024 * 1024) return `${NUM_1_FMT.format(n / 1024)}\u00A0KB`;
    if (n < 1024 * 1024 * 1024) return `${NUM_1_FMT.format(n / (1024 * 1024))}\u00A0MB`;
    return `${NUM_2_FMT.format(n / (1024 * 1024 * 1024))}\u00A0GB`;
  }

  function formatMb(mb) {
    const n = Number(mb) || 0;
    if (n >= 1024) return `${NUM_2_FMT.format(n / 1024)}\u00A0GB`;
    return `${NUM_1_FMT.format(n)}\u00A0MB`;
  }

  function formatTimestamp(isoStr) {
    if (!isoStr) return '--';
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) return isoStr;
    return DATETIME_FMT.format(d);
  }

  function formatShortTime(isoStr) {
    if (!isoStr) return '--:--';
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) return '--:--';
    return SHORT_TIME_FMT.format(d);
  }

  function formatShortDate(isoStr) {
    if (!isoStr) return '--';
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) return '--';
    return SHORT_DATE_FMT.format(d);
  }

  function formatChartTooltipTime(isoStr) {
    if (!isoStr) return '--';
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) return '--';
    return CHART_TOOLTIP_FMT.format(d);
  }

  function nowTimeLabel() {
    return FULL_TIME_FMT.format(new Date());
  }

  function progressColorClass(percent) {
    const p = Number(percent) || 0;
    if (p >= 85) return 'progress-fill--red';
    if (p >= 70) return 'progress-fill--amber';
    return '';
  }

  function setProgressBar(id, percent, forceClass = null) {
    const el = $(id);
    if (!el) return;
    const clamped = Math.max(0, Math.min(100, Number(percent) || 0));
    el.classList.remove('progress-fill--emerald', 'progress-fill--amber', 'progress-fill--red');
    const cls = forceClass !== null ? forceClass : progressColorClass(clamped);
    if (cls) el.classList.add(cls);

    if (el.classList.contains('seg-bar')) {
      const count = Math.max(1, parseInt(el.dataset.segments || '10', 10) || 10);
      if (el.childElementCount !== count) {
        const frag = document.createDocumentFragment();
        for (let i = 0; i < count; i += 1) {
          const blk = document.createElement('span');
          blk.className = 'seg-block';
          frag.appendChild(blk);
        }
        el.innerHTML = '';
        el.appendChild(frag);
      }
      const filled = clamped <= 0 ? 0 : Math.max(1, Math.min(count, Math.round((clamped / 100) * count)));
      for (let i = 0; i < el.children.length; i += 1) {
        el.children[i].classList.toggle('is-filled', i < filled);
      }
      return;
    }

    el.style.transform = `scaleX(${(clamped / 100).toFixed(4)})`;
  }

  /* ------------------------------------------------------------------------
     Theme Manager (Dark Phosphor Charcoal <-> Light Drafting Paper)
     ------------------------------------------------------------------------ */
  function readCssVar(name, fallback) {
    try {
      const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
      return val || fallback;
    } catch {
      return fallback;
    }
  }

  function applyTheme(theme, persist = false) {
    const next = theme === 'light' ? 'light' : 'dark';
    state.theme = next;
    document.documentElement.setAttribute('data-theme', next);

    const metaTheme = document.querySelector('meta[name="theme-color"]');
    if (metaTheme) {
      metaTheme.setAttribute('content', next === 'light' ? '#F2F1EB' : '#0B0C0B');
    }

    const btn = $('btn-theme-toggle');
    const sun = $('icon-theme-sun');
    const moon = $('icon-theme-moon');
    const label = $('theme-toggle-label');
    const isLight = next === 'light';

    if (btn) {
      btn.setAttribute('aria-pressed', isLight ? 'true' : 'false');
      btn.setAttribute('aria-label', isLight ? 'Beralih ke mode gelap' : 'Beralih ke mode terang');
    }
    if (sun) sun.hidden = isLight;
    if (moon) moon.hidden = !isLight;
    if (label) label.textContent = isLight ? 'Gelap' : 'Terang';

    if (persist) {
      try {
        window.localStorage.setItem(THEME_STORAGE_KEY, next);
      } catch {
        // Ignore storage errors in private contexts
      }
    }

    if (state.historyData) {
      renderHistoryCharts(state.historyData);
    }
    if (state.analytics.data) {
      renderAnalyticsChart(state.analytics.data);
    }
  }

  function initTheme() {
    let saved = null;
    try {
      saved = window.localStorage.getItem(THEME_STORAGE_KEY);
    } catch {
      saved = null;
    }
    applyTheme(saved === 'light' ? 'light' : 'dark', false);
  }

  function toggleTheme() {
    applyTheme(state.theme === 'light' ? 'dark' : 'light', true);
  }

  function extractErrorMessage(payload, fallback) {
    if (!payload) return fallback;
    if (typeof payload === 'string') return payload;
    if (typeof payload.detail === 'string') return payload.detail;
    if (Array.isArray(payload.detail) && payload.detail.length > 0) {
      return payload.detail.map((item) => item.msg || JSON.stringify(item)).join('; ');
    }
    if (typeof payload.message === 'string') return payload.message;
    if (typeof payload.error === 'string') return payload.error;
    return fallback;
  }

  function showFormError(el, msg) {
    if (!el) return;
    el.textContent = msg;
    el.hidden = false;
  }

  /* ------------------------------------------------------------------------
     Modal Focus Management Helpers
     ------------------------------------------------------------------------ */
  function getOpenModals() {
    return Array.from(document.querySelectorAll('.modal-backdrop')).filter((el) => !el.hidden);
  }

  function openModalEl(modalId, focusTargetId = null) {
    const modal = $(modalId);
    if (!modal) return;
    if (getOpenModals().length === 0 && document.activeElement instanceof HTMLElement) {
      state.lastFocusedEl = document.activeElement;
    }
    modal.hidden = false;
    window.setTimeout(() => {
      const target = focusTargetId
        ? $(focusTargetId)
        : modal.querySelector(
            'input:not([hidden]):not(:disabled), textarea:not([hidden]):not(:disabled), button:not([hidden]):not(:disabled)'
          );
      if (target && typeof target.focus === 'function') {
        target.focus();
      }
    }, 30);
  }

  function closeModalEl(modalId) {
    const modal = $(modalId);
    if (!modal || modal.hidden) return;
    modal.hidden = true;
    if (getOpenModals().length === 0 && state.lastFocusedEl && typeof state.lastFocusedEl.focus === 'function') {
      const prev = state.lastFocusedEl;
      state.lastFocusedEl = null;
      if (document.contains(prev)) {
        prev.focus();
      }
    }
  }

  function handleModalFocusTrap(event) {
    if (event.key !== 'Tab') return;
    const open = getOpenModals();
    if (open.length === 0) return;
    const activeModal = open[open.length - 1];
    const focusables = Array.from(
      activeModal.querySelectorAll(
        'a[href], button:not(:disabled), input:not(:disabled):not([type="hidden"]), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])'
      )
    ).filter((el) => !el.hidden && el.offsetParent !== null);
    if (focusables.length === 0) return;

    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  /* ------------------------------------------------------------------------
     Toast Notification System
     ------------------------------------------------------------------------ */
  function createToastIcon(type) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '2');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    svg.classList.add('toast-icon');

    const shapes =
      type === 'success'
        ? [
            ['path', { d: 'M22 11.08V12a10 10 0 1 1-5.93-9.14' }],
            ['polyline', { points: '22 4 12 14.01 9 11.01' }],
          ]
        : type === 'error'
          ? [
              ['circle', { cx: '12', cy: '12', r: '10' }],
              ['line', { x1: '15', y1: '9', x2: '9', y2: '15' }],
              ['line', { x1: '9', y1: '9', x2: '15', y2: '15' }],
            ]
          : type === 'warning'
            ? [
                ['path', { d: 'M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z' }],
                ['line', { x1: '12', y1: '9', x2: '12', y2: '13' }],
                ['line', { x1: '12', y1: '17', x2: '12.01', y2: '17' }],
              ]
            : [
                ['circle', { cx: '12', cy: '12', r: '10' }],
                ['line', { x1: '12', y1: '16', x2: '12', y2: '12' }],
                ['line', { x1: '12', y1: '8', x2: '12.01', y2: '8' }],
              ];

    shapes.forEach(([tag, attrs]) => {
      const node = document.createElementNS(ns, tag);
      Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, v));
      svg.appendChild(node);
    });
    return svg;
  }

  function createCloseIconSvg() {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '2');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    [
      ['line', { x1: '18', y1: '6', x2: '6', y2: '18' }],
      ['line', { x1: '6', y1: '6', x2: '18', y2: '18' }],
    ].forEach(([tag, attrs]) => {
      const node = document.createElementNS(ns, tag);
      Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, v));
      svg.appendChild(node);
    });
    return svg;
  }

  function showToast(message, type = 'info', durationMs = 4200) {
    const container = $('toast-container');
    if (!container) return;

    const toast = document.createElement('div');
    toast.className = `toast toast--${type}`;
    toast.setAttribute('role', 'status');

    const msgSpan = document.createElement('span');
    msgSpan.className = 'toast-msg';
    msgSpan.textContent = message;

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'toast-close';
    closeBtn.setAttribute('aria-label', 'Tutup notifikasi');
    closeBtn.appendChild(createCloseIconSvg());

    const remove = () => {
      if (toast.parentNode) toast.parentNode.removeChild(toast);
    };

    closeBtn.addEventListener('click', remove);
    toast.appendChild(createToastIcon(type));
    toast.appendChild(msgSpan);
    toast.appendChild(closeBtn);
    container.appendChild(toast);

    if (durationMs > 0) {
      window.setTimeout(remove, durationMs);
    }
  }

  /* ------------------------------------------------------------------------
     Connection Indicator & Demo Mode Indicator
     ------------------------------------------------------------------------ */
  function setConnectionStatus(connected) {
    const dotSide = $('conn-dot-sidebar');
    const dotMob = $('conn-dot-mobile');
    const textSide = $('conn-text-sidebar');
    const srMob = $('conn-sr-mobile');

    const dotClass = connected ? 'status-dot status-dot--emerald' : 'status-dot status-dot--red';
    if (dotSide) dotSide.className = dotClass;
    if (dotMob) dotMob.className = dotClass;
    if (textSide) textSide.textContent = connected ? 'Terhubung' : 'Terputus';
    if (srMob) srMob.textContent = connected ? 'Status koneksi: Terhubung' : 'Status koneksi: Terputus';

    if (connected) {
      setText('last-sync-sidebar', nowTimeLabel());
    }
  }

  function updateDemoModeVisibility(mode) {
    const isDemo = mode === 'demo';
    ['demo-badge-sidebar', 'demo-badge-mobile', 'demo-badge-overview'].forEach((id) => {
      const el = $(id);
      if (el) el.hidden = !isDemo;
    });
  }

  /* ------------------------------------------------------------------------
     API Client Wrapper
     ------------------------------------------------------------------------ */
  async function apiRequest(url, options = {}) {
    const fetchOpts = {
      method: options.method || 'GET',
      credentials: 'same-origin',
      headers: {
        Accept: 'application/json',
        ...(options.headers || {}),
      },
    };

    if (options.body !== undefined) {
      fetchOpts.headers['Content-Type'] = 'application/json';
      fetchOpts.body = JSON.stringify(options.body);
    }

    let response;
    try {
      response = await fetch(url, fetchOpts);
    } catch (_) {
      throw new Error('Tidak dapat terhubung ke server POCO Panel.');
    }

    let data = null;
    const contentType = response.headers.get('content-type') || '';
    if (contentType.includes('application/json')) {
      try {
        data = await response.json();
      } catch (_) {
        data = null;
      }
    } else {
      const text = await response.text();
      if (text) data = { detail: text };
    }

    if (response.status === 401) {
      state.authenticated = false;
      state.authRequired = true;
      openLoginModal();
      throw new Error(extractErrorMessage(data, 'Sesi autentikasi diperlukan.'));
    }

    if (!response.ok) {
      throw new Error(extractErrorMessage(data, `Permintaan gagal (HTTP ${response.status}).`));
    }

    return data;
  }

  /* ------------------------------------------------------------------------
     Authentication Modal
     ------------------------------------------------------------------------ */
  function openLoginModal() {
    openModalEl('modal-login', 'input-login-password');
  }

  function closeLoginModal() {
    closeModalEl('modal-login');
    const errEl = $('login-error-msg');
    if (errEl) {
      errEl.hidden = true;
      errEl.textContent = '';
    }
  }

  async function checkAuthStatus() {
    try {
      const res = await apiRequest('/api/auth/status');
      state.authRequired = Boolean(res.auth_required);
      state.authenticated = Boolean(res.authenticated);
      if (state.authRequired && !state.authenticated) {
        openLoginModal();
        return false;
      }
      closeLoginModal();
      return true;
    } catch (_) {
      return false;
    }
  }

  async function handleLoginSubmit(event) {
    event.preventDefault();
    const input = $('input-login-password');
    const submitBtn = $('btn-login-submit');
    const errEl = $('login-error-msg');
    const password = input ? input.value : '';

    if (!password) {
      if (errEl) {
        errEl.textContent = 'Masukkan kata sandi terlebih dahulu.';
        errEl.hidden = false;
      }
      input?.focus();
      return;
    }

    if (submitBtn) submitBtn.disabled = true;
    if (errEl) errEl.hidden = true;

    try {
      await apiRequest('/api/auth/login', {
        method: 'POST',
        body: { password },
      });
      state.authenticated = true;
      if (input) input.value = '';
      closeLoginModal();
      showToast('Berhasil masuk ke POCO Panel.', 'success');
      await bootstrapData();
    } catch (err) {
      if (errEl) {
        errEl.textContent = err.message || 'Kata sandi salah.';
        errEl.hidden = false;
      }
    } finally {
      if (submitBtn) submitBtn.disabled = false;
    }
  }

  /* ------------------------------------------------------------------------
     Side Drawer & Collapsible Navigation (Mobile Drawer + Desktop Toggle)
     ------------------------------------------------------------------------ */
  const DESKTOP_MEDIA = window.matchMedia ? window.matchMedia('(min-width: 820px)') : null;

  function isMobileViewport() {
    return DESKTOP_MEDIA ? !DESKTOP_MEDIA.matches : window.innerWidth < 820;
  }

  function openMobileDrawer() {
    const sidebar = $('app-sidebar');
    const backdrop = $('sidebar-backdrop');
    const toggleBtn = $('btn-menu-toggle');
    if (!sidebar) return;

    sidebar.classList.add('is-open');
    document.body.classList.add('is-drawer-open');
    if (backdrop) {
      backdrop.hidden = false;
      requestAnimationFrame(() => backdrop.classList.add('is-open'));
    }
    if (toggleBtn) toggleBtn.setAttribute('aria-expanded', 'true');

    const activeItem = sidebar.querySelector('.nav-item.is-active') || $('btn-sidebar-close');
    if (activeItem) {
      requestAnimationFrame(() => activeItem.focus());
    }
  }

  function closeMobileDrawer(restoreFocus = false) {
    const sidebar = $('app-sidebar');
    const backdrop = $('sidebar-backdrop');
    const toggleBtn = $('btn-menu-toggle');
    if (!sidebar) return;

    const wasOpen = sidebar.classList.contains('is-open');
    sidebar.classList.remove('is-open');
    document.body.classList.remove('is-drawer-open');
    if (backdrop) {
      backdrop.classList.remove('is-open');
      backdrop.hidden = true;
    }
    if (toggleBtn) toggleBtn.setAttribute('aria-expanded', 'false');
    if (restoreFocus && wasOpen && toggleBtn) {
      toggleBtn.focus();
    }
  }

  function setDesktopSidebarCollapsed(collapsed) {
    const shell = document.querySelector('.app-shell');
    const toggleBtn = $('btn-menu-toggle');
    if (!shell) return;
    shell.classList.toggle('is-sidebar-collapsed', collapsed);
    if (toggleBtn) toggleBtn.setAttribute('aria-expanded', collapsed ? 'false' : 'true');
  }

  function toggleNavigationDrawer() {
    if (isMobileViewport()) {
      const sidebar = $('app-sidebar');
      if (sidebar?.classList.contains('is-open')) {
        closeMobileDrawer(true);
      } else {
        openMobileDrawer();
      }
    } else {
      const shell = document.querySelector('.app-shell');
      const currentlyCollapsed = Boolean(shell?.classList.contains('is-sidebar-collapsed'));
      setDesktopSidebarCollapsed(!currentlyCollapsed);
    }
  }

  /* ------------------------------------------------------------------------
     Navigation & View Switching
     ------------------------------------------------------------------------ */
  function switchView(viewName, updateHash = true) {
    if (!VALID_VIEWS.has(viewName)) viewName = 'overview';
    if (state.activeView === 'maintenance' && viewName !== 'maintenance') {
      stopLogStream(false);
    }
    state.activeView = viewName;

    // Update view panels
    document.querySelectorAll('.view-section').forEach((sec) => {
      sec.classList.toggle('is-active', sec.id === `view-${viewName}`);
    });

    // Sync sidebar navigation tabs
    document.querySelectorAll('[data-view]').forEach((btn) => {
      const isActive = btn.dataset.view === viewName;
      btn.classList.toggle('is-active', isActive);
      btn.setAttribute('aria-selected', isActive ? 'true' : 'false');
      btn.tabIndex = isActive ? 0 : -1;
    });

    if (isMobileViewport()) {
      closeMobileDrawer(false);
    }

    if (updateHash && window.location.hash !== `#${viewName}`) {
      window.history.replaceState(null, '', `#${viewName}`);
    }

    if (!state.authenticated && state.authRequired) return;

    // Trigger relevant data fetches on tab entry
    if (viewName === 'overview') {
      fetchOverview();
      if (Date.now() - state.historyLastFetch > HISTORY_POLL_MS || state.historyLastFetch === 0) {
        fetchHistory(state.historyRange);
      }
    } else if (viewName === 'power') {
      fetchOverview();
      if (!state.powerConfigLoaded) fetchPowerConfig();
    } else if (viewName === 'services') {
      fetchServices();
      fetchProcesses();
    } else if (viewName === 'hosting') {
      fetchHostingStatus(false);
      fetchHostingAnalytics(true);
    } else if (viewName === 'files') {
      fetchFiles(state.files.currentPath, false);
    } else if (viewName === 'terminal') {
      ensureTerminalConnected();
    } else if (viewName === 'maintenance') {
      fetchBackups();
      if (!state.logs.live) fetchLogs();
      fetchHealthVersion();
      fetchCronJobs();
      fetchActivePorts();
      fetchAuthSessions();
    }
  }

  /* ------------------------------------------------------------------------
     Battery Status & Thermal Formatting Helpers
     ------------------------------------------------------------------------ */
  function resolveBatteryStatus(battery) {
    const raw = String(battery?.status || '').toLowerCase();
    if (battery?.bypass_charging) {
      return { label: 'Bypass / Idle', badgeClass: 'badge--emerald' };
    }
    if (raw.includes('discharg')) {
      return { label: 'UPS Discharging', badgeClass: 'badge--red' };
    }
    if (raw.includes('not charg') || raw.includes('idle') || raw.includes('full')) {
      return { label: 'Bypass / Idle', badgeClass: 'badge--emerald' };
    }
    if (raw.includes('charg')) {
      return { label: 'Charging', badgeClass: 'badge--amber' };
    }
    return { label: battery?.status || 'Tidak diketahui', badgeClass: '' };
  }

  function tempColorClass(tempC) {
    const t = Number(tempC);
    if (Number.isNaN(t)) return '';
    if (t >= 40) return 'temp-red';
    if (t >= 38) return 'temp-amber';
    return 'temp-emerald';
  }

  /* ------------------------------------------------------------------------
     Renderers: Overview, 24h SVG Charts, & Power Telemetry
     ------------------------------------------------------------------------ */
  function renderBatterySection(battery) {
    if (!battery) return;
    const cap = Number(battery.capacity ?? 0);
    const temp = Number(battery.temp_c ?? 0);
    const volt = Number(battery.voltage_mv ?? 0);
    const curr = Number(battery.current_ma ?? 0);
    const profile = Number(battery.ki_profile ?? 1);
    const statusInfo = resolveBatteryStatus(battery);
    const tClass = tempColorClass(temp);

    // Always-on top rail telemetry sync
    setText('rail-bat', `${cap}%`);
    const railBypass = $('rail-bypass');
    if (railBypass) railBypass.hidden = !battery.bypass_charging;
    const railTemp = $('rail-temp');
    if (railTemp) {
      railTemp.textContent = `${temp.toFixed(1)}°C`;
      railTemp.className = tClass;
    }

    // Overview compact summary
    setText('summary-bat-cap', `${cap}%`);
    const sumBadge = $('summary-bat-badge');
    if (sumBadge) {
      sumBadge.textContent = statusInfo.label;
      sumBadge.className = `badge ${statusInfo.badgeClass}`.trim();
    }

    const sumTemp = $('summary-bat-temp');
    if (sumTemp) {
      sumTemp.textContent = `${temp.toFixed(1)}°C`;
      sumTemp.className = `mono ${tClass}`.trim();
    }

    const sumProf = $('summary-ki-profile');
    if (sumProf) {
      sumProf.textContent = PROFILE_LABELS[profile] || `Profil ${profile}`;
      sumProf.className = `badge ${profile === 2 ? 'badge--amber' : profile === 0 ? 'badge--emerald' : 'badge--blue'}`;
    }

    // Power view readout
    setText('power-capacity', `${cap}%`);
    setProgressBar(
      'power-capacity-bar',
      cap,
      cap < 25 ? 'progress-fill--red' : cap < 45 ? 'progress-fill--amber' : 'progress-fill--emerald'
    );
    setText('power-status-text', statusInfo.label);

    const powerBadge = $('power-status-badge');
    if (powerBadge) {
      powerBadge.textContent = statusInfo.label;
      powerBadge.className = `badge ${statusInfo.badgeClass}`.trim();
    }

    const tempEl = $('power-temp');
    if (tempEl) {
      tempEl.textContent = `${temp.toFixed(1)}°C`;
      tempEl.className = `power-stat-val mono ${tClass}`.trim();
    }
    const tempHint = $('power-temp-hint');
    if (tempHint) {
      if (temp >= 40) tempHint.textContent = 'Panas — periksa pendinginan!';
      else if (temp >= 38) tempHint.textContent = 'Hangat — mendekati batas';
      else tempHint.textContent = 'Optimal (< 38°C)';
    }

    setText('power-voltage', `${NUM_INT_FMT.format(volt)}\u00A0mV`);
    setText('power-current', `${NUM_INT_FMT.format(curr)}\u00A0mA`);
    setText(
      'power-current-hint',
      battery.bypass_charging ? 'Daya langsung ke motherboard' : curr > 0 ? 'Mengisi baterai' : 'Arus baterai aktif'
    );

    // Hardware Controls sync (unless user click is currently in-flight)
    if (!state.busyPowerControl) {
      const bypassBtn = $('switch-bypass-charging');
      if (bypassBtn) {
        bypassBtn.setAttribute('aria-checked', battery.bypass_charging ? 'true' : 'false');
      }

      const fastBtn = $('switch-fast-charge');
      if (fastBtn) {
        fastBtn.setAttribute('aria-checked', battery.fast_charge ? 'true' : 'false');
      }

      [0, 1, 2].forEach((p) => {
        const seg = $(`profile-btn-${p}`);
        if (seg) {
          const selected = p === profile;
          seg.classList.toggle('is-selected', selected);
          seg.setAttribute('aria-checked', selected ? 'true' : 'false');
          seg.tabIndex = selected ? 0 : -1;
        }
      });
    }
  }

  function renderCustomLinksDirectory(customLinks) {
    const container = $('custom-links-list');
    if (!container) return;
    container.textContent = '';

    const items = Array.isArray(customLinks) ? customLinks : [];
    items.forEach((item) => {
      const name = String(item?.name || '').trim();
      const rawUrl = String(item?.url || '').trim();
      const validUrl = safeHttpUrl(rawUrl);
      if (!name || !validUrl) return;

      const port = String(item?.port || '').trim() || 'HTTPS';
      const anchor = document.createElement('a');
      anchor.className = 'endpoint-row';
      anchor.href = validUrl;
      anchor.target = '_blank';
      anchor.rel = 'noopener noreferrer';
      anchor.dataset.configured = 'true';

      const info = document.createElement('div');
      info.className = 'endpoint-info';

      const nameEl = document.createElement('span');
      nameEl.className = 'endpoint-name';
      nameEl.setAttribute('translate', 'no');
      nameEl.textContent = name;

      const urlEl = document.createElement('span');
      urlEl.className = 'endpoint-url mono';
      urlEl.setAttribute('translate', 'no');
      urlEl.textContent = rawUrl;

      info.append(nameEl, urlEl);

      const portEl = document.createElement('span');
      portEl.className = 'endpoint-port mono';
      portEl.setAttribute('translate', 'no');
      portEl.textContent = port;

      anchor.append(info, portEl);
      container.appendChild(anchor);
    });
  }

  function syncCustomLinksEditorEmpty() {
    const rowsEl = $('custom-links-editor-rows');
    const emptyEl = $('custom-links-editor-empty');
    if (!rowsEl || !emptyEl) return;
    emptyEl.hidden = rowsEl.children.length > 0;
  }

  function appendCustomLinkEditorRow(item = { name: '', url: '', port: '' }, shouldFocus = false) {
    const rowsEl = $('custom-links-editor-rows');
    if (!rowsEl) return null;
    if (rowsEl.children.length >= 24) {
      showToast('Maksimal 24 subdomain/tautan tambahan.', 'warning');
      return null;
    }

    const row = document.createElement('div');
    row.className = 'custom-link-editor-row';

    const nameInput = document.createElement('input');
    nameInput.type = 'text';
    nameInput.className = 'form-input custom-link-name';
    nameInput.placeholder = 'Nama layanan (cth: Website www)';
    nameInput.maxLength = 64;
    nameInput.autocomplete = 'off';
    nameInput.value = String(item?.name || '');
    nameInput.setAttribute('aria-label', 'Nama layanan tambahan');

    const urlInput = document.createElement('input');
    urlInput.type = 'url';
    urlInput.className = 'form-input mono custom-link-url';
    urlInput.placeholder = 'https://sub.domain-anda.my.id';
    urlInput.autocomplete = 'off';
    urlInput.spellcheck = false;
    urlInput.value = String(item?.url || '');
    urlInput.setAttribute('aria-label', 'URL layanan tambahan');

    const portInput = document.createElement('input');
    portInput.type = 'text';
    portInput.className = 'form-input mono custom-link-port';
    portInput.placeholder = ':8080';
    portInput.maxLength = 16;
    portInput.autocomplete = 'off';
    portInput.spellcheck = false;
    portInput.value = String(item?.port || '');
    portInput.setAttribute('aria-label', 'Port atau label layanan tambahan');

    const removeBtn = document.createElement('button');
    removeBtn.type = 'button';
    removeBtn.className = 'btn btn--xs btn--ghost custom-link-remove';
    removeBtn.textContent = 'Hapus';
    removeBtn.addEventListener('click', () => {
      row.remove();
      syncCustomLinksEditorEmpty();
    });

    row.append(nameInput, urlInput, portInput, removeBtn);
    rowsEl.appendChild(row);
    syncCustomLinksEditorEmpty();
    if (shouldFocus) nameInput.focus();
    return row;
  }

  function renderCustomLinksEditor(customLinks) {
    const rowsEl = $('custom-links-editor-rows');
    if (!rowsEl) return;
    rowsEl.textContent = '';
    const items = Array.isArray(customLinks) ? customLinks : [];
    items.forEach((item) => appendCustomLinkEditorRow(item, false));
    syncCustomLinksEditorEmpty();
  }

  function renderQuickLinks(links) {
    if (!links) return;

    QUICK_LINK_ENTRIES.forEach(({ key, anchorId, displayId, inputId }) => {
      const rawUrl = links[key] || '';
      const validUrl = safeHttpUrl(rawUrl);
      const anchor = $(anchorId);
      if (anchor) {
        anchor.href = validUrl || '#';
        anchor.dataset.configured = validUrl ? 'true' : 'false';
      }
      setText(displayId, rawUrl || 'Belum diatur');

      // Do not clobber user input while editor is open
      if (!state.linksEditorOpen) {
        const inp = $(inputId);
        if (inp) inp.value = rawUrl;
      }
    });

    renderCustomLinksDirectory(links.custom_links);

    if (!state.linksEditorOpen) {
      const hostInp = $('input-tailnet-host');
      if (hostInp) hostInp.value = links.tailnet_host || '';
      renderCustomLinksEditor(links.custom_links);
    }
  }

  function renderOverview(data) {
    if (!data) return;
    state.overview = data;

    updateDemoModeVisibility(data.mode);

    const hostname = data.hostname || 'poco-server';
    setText('sidebar-hostname', hostname);
    setText('mobile-hostname', hostname);
    setText('meta-hostname', hostname);
    setText('meta-uptime', formatUptime(data.uptime_seconds));
    setText('meta-kernel', data.kernel || '--');

    const tsIp = data.network?.tailscale_ip || '';
    const wifiIp = data.network?.wifi_ip || '';
    const primaryIp = tsIp || wifiIp || '--';
    setText('meta-ip', primaryIp);

    // CPU
    const cpuPct = Number(data.cpu_percent ?? 0);
    setText('rail-cpu', `${cpuPct.toFixed(1)}%`);
    setText('metric-cpu-pct', `${cpuPct.toFixed(1)}%`);
    setProgressBar('bar-cpu', cpuPct);
    const loads = Array.isArray(data.load_avg) ? data.load_avg : [];
    setText(
      'metric-cpu-load',
      loads.length >= 2 ? `${Number(loads[0]).toFixed(2)} / ${Number(loads[1]).toFixed(2)}` : '--'
    );

    // RAM
    const ramUsed = Number(data.ram?.used_mb ?? 0);
    const ramTotal = Number(data.ram?.total_mb ?? 0);
    const ramPct = Number(data.ram?.percent ?? 0);
    setText('metric-ram-used', `${NUM_INT_FMT.format(Math.round(ramUsed))}\u00A0MB`);
    setText('metric-ram-total', `dari ${NUM_INT_FMT.format(Math.round(ramTotal))}\u00A0MB`);
    setText('metric-ram-pct', `${ramPct.toFixed(1)}%`);
    setProgressBar('bar-ram', ramPct);

    // ZRAM
    const zramUsed = Number(data.zram?.used_mb ?? 0);
    const zramTotal = Number(data.zram?.total_mb ?? 0);
    const zramPct = Number(data.zram?.percent ?? 0);
    const zramAlgo = data.zram?.algo || 'zstd';
    setText('metric-zram-used', `${NUM_INT_FMT.format(Math.round(zramUsed))}\u00A0MB`);
    setText('metric-zram-total', `dari ${NUM_INT_FMT.format(Math.round(zramTotal))}\u00A0MB (${zramPct.toFixed(1)}%)`);
    setText('metric-zram-algo', zramAlgo);
    setProgressBar('bar-zram', zramPct);

    // Disk UFS
    const diskUsed = Number(data.disk?.used_gb ?? 0);
    const diskTotal = Number(data.disk?.total_gb ?? 0);
    const diskPct = Number(data.disk?.percent ?? 0);
    setText('metric-disk-used', `${diskUsed.toFixed(1)}\u00A0GB`);
    setText('metric-disk-total', `dari ${diskTotal.toFixed(1)}\u00A0GB`);
    setText('metric-disk-pct', `${diskPct.toFixed(1)}%`);
    setProgressBar('bar-disk', diskPct);

    // Network Summary
    const rxMb = Number(data.network?.rx_mb ?? 0);
    const txMb = Number(data.network?.tx_mb ?? 0);
    setText('summary-net-io', `Rx ${formatMb(rxMb)} / Tx ${formatMb(txMb)}`);
    const ipParts = [tsIp ? `TS ${tsIp}` : null, wifiIp ? `Wi-Fi ${wifiIp}` : null].filter(Boolean);
    setText('summary-net-ips', ipParts.length ? ipParts.join(' / ') : '--');

    // Battery & Links
    renderBatterySection(data.battery);
    renderQuickLinks(data.links);
  }

  async function fetchOverview(silent = true) {
    if (state.overviewInFlight) return;
    if (state.authRequired && !state.authenticated) return;

    state.overviewInFlight = true;
    try {
      const data = await apiRequest('/api/overview');
      renderOverview(data);
      setConnectionStatus(true);
      if (state.isDisconnected) {
        state.isDisconnected = false;
        showToast('Koneksi ke server kembali pulih.', 'success');
      }
    } catch (err) {
      setConnectionStatus(false);
      if (!silent || !state.isDisconnected) {
        if (!state.authRequired || state.authenticated) {
          showToast(err.message || 'Gagal memuat ringkasan server.', 'error');
        }
      }
      state.isDisconnected = true;
    } finally {
      state.overviewInFlight = false;
    }
  }

  /* ------------------------------------------------------------------------
     24-Hour Historical SVG Charts (Zero External Library, Hover + Touch Scrub)
     ------------------------------------------------------------------------ */
  const activeChartContainers = new Set();
  let chartDismissListenerBound = false;

  function hideChartTooltip(container) {
    if (!container) return;
    container._chartPinned = false;
    const refs = container._chartRefs;
    if (refs) {
      if (refs.hoverLayer) refs.hoverLayer.setAttribute('display', 'none');
      if (refs.endDot) refs.endDot.removeAttribute('display');
      if (refs.endDotSecondary) refs.endDotSecondary.removeAttribute('display');
      if (refs.tooltip) refs.tooltip.classList.remove('is-visible');
    }
  }

  function dismissOtherChartTooltips(exceptContainer) {
    activeChartContainers.forEach((el) => {
      if (el !== exceptContainer) hideChartTooltip(el);
    });
  }

  function ensureChartGlobalDismiss() {
    if (chartDismissListenerBound) return;
    chartDismissListenerBound = true;
    document.addEventListener(
      'pointerdown',
      (e) => {
        const target = e.target;
        if (target && typeof target.closest === 'function' && target.closest('.chart-canvas')) {
          return;
        }
        activeChartContainers.forEach((el) => hideChartTooltip(el));
      },
      { passive: true }
    );
  }

  function showAnalyticsChartPoint(container, clientX) {
    const st = container._chartState;
    const refs = container._chartRefs;
    if (!st || !refs || !refs.svg || !Array.isArray(st.series) || !st.series.length) return;

    const svgRect = refs.svg.getBoundingClientRect();
    const contRect = container.getBoundingClientRect();
    if (svgRect.width <= 0 || svgRect.height <= 0) return;

    const svgX = ((clientX - svgRect.left) / svgRect.width) * st.width;
    const clampedPlotX = Math.max(st.padLeft, Math.min(st.padLeft + st.plotW, svgX));

    let idx = 0;
    let cx;
    let cyViews;
    let cyUnique;
    if (st.series.length === 1) {
      idx = 0;
      cx = st.padLeft + st.plotW / 2;
      cyViews = st.viewsCoords[0][1];
      cyUnique = st.uniqueCoords[0][1];
    } else {
      const ratio = (clampedPlotX - st.padLeft) / (st.plotW || 1);
      idx = Math.max(0, Math.min(st.series.length - 1, Math.round(ratio * (st.series.length - 1))));
      cx = st.viewsCoords[idx][0];
      cyViews = st.viewsCoords[idx][1];
      cyUnique = st.uniqueCoords[idx][1];
    }

    const pt = st.series[idx];
    const cxStr = cx.toFixed(1);
    const cyViewsStr = cyViews.toFixed(1);
    const cyUniqueStr = cyUnique.toFixed(1);
    const topCy = Math.min(cyViews, cyUnique);

    if (refs.crosshair) {
      refs.crosshair.setAttribute('x1', cxStr);
      refs.crosshair.setAttribute('x2', cxStr);
      refs.crosshair.setAttribute('y1', topCy.toFixed(1));
      refs.crosshair.setAttribute('y2', st.yBottom.toFixed(1));
    }
    if (refs.halo) {
      refs.halo.setAttribute('cx', cxStr);
      refs.halo.setAttribute('cy', cyViewsStr);
    }
    if (refs.activeDot) {
      refs.activeDot.setAttribute('cx', cxStr);
      refs.activeDot.setAttribute('cy', cyViewsStr);
    }
    if (refs.activeDotSecondary) {
      refs.activeDotSecondary.setAttribute('cx', cxStr);
      refs.activeDotSecondary.setAttribute('cy', cyUniqueStr);
    }
    if (refs.hoverLayer) refs.hoverLayer.removeAttribute('display');
    if (refs.endDot) refs.endDot.setAttribute('display', 'none');
    if (refs.endDotSecondary) refs.endDotSecondary.setAttribute('display', 'none');

    if (refs.tooltip && refs.tooltipViewsText && refs.tooltipUniqueText && refs.tooltipTime) {
      refs.tooltipViewsText.textContent = `${NUM_INT_FMT.format(pt.views)} kunjungan`;
      refs.tooltipUniqueText.textContent = `${NUM_INT_FMT.format(pt.unique_visitors)} pengunjung unik`;
      if (refs.tooltipBotsRow && refs.tooltipBotsText) {
        if (pt.bots > 0) {
          refs.tooltipBotsText.textContent = `${NUM_INT_FMT.format(pt.bots)} bot`;
          refs.tooltipBotsRow.hidden = false;
        } else {
          refs.tooltipBotsRow.hidden = true;
        }
      }
      refs.tooltipTime.textContent = pt.label || formatChartTooltipTime(pt.ts);
      refs.tooltip.classList.add('is-visible');

      const px = svgRect.left - contRect.left + (cx / st.width) * svgRect.width;
      const pyViews = svgRect.top - contRect.top + (cyViews / st.height) * svgRect.height;

      const tipW = refs.tooltip.offsetWidth || 148;
      const tipH = refs.tooltip.offsetHeight || 62;
      const halfW = tipW / 2;
      const minCenter = halfW + 4;
      const maxCenter = Math.max(minCenter, contRect.width - halfW - 4);
      const clampedCenter = Math.max(minCenter, Math.min(maxCenter, px));
      const arrowOffset = Math.max(-(halfW - 10), Math.min(halfW - 10, px - clampedCenter));
      const aboveY = pyViews - tipH - 12;
      const flipBelow = aboveY < -8;
      const topY = flipBelow ? pyViews + 12 : aboveY;

      refs.tooltip.classList.toggle('is-below', flipBelow);
      refs.tooltip.style.left = `${clampedCenter.toFixed(1)}px`;
      refs.tooltip.style.top = `${topY.toFixed(1)}px`;
      refs.tooltip.style.setProperty('--arrow-offset', `${arrowOffset.toFixed(1)}px`);
    }
  }

  function showChartPointAtClientX(container, clientX) {
    const st = container._chartState;
    const refs = container._chartRefs;
    if (!st || !refs || !refs.svg) return;
    if (st.mode === 'analytics') {
      showAnalyticsChartPoint(container, clientX);
      return;
    }
    if (!st.validPoints.length) return;

    const svgRect = refs.svg.getBoundingClientRect();
    const contRect = container.getBoundingClientRect();
    if (svgRect.width <= 0 || svgRect.height <= 0) return;

    const svgX = ((clientX - svgRect.left) / svgRect.width) * st.width;
    const clampedPlotX = Math.max(st.padLeft, Math.min(st.padLeft + st.plotW, svgX));

    let idx = 0;
    let cx;
    let cy;
    if (st.validPoints.length === 1) {
      idx = 0;
      cx = st.padLeft + st.plotW / 2;
      cy = st.coords[0][1];
    } else {
      const ratio = (clampedPlotX - st.padLeft) / (st.plotW || 1);
      idx = Math.round(ratio * (st.validPoints.length - 1));
      idx = Math.max(0, Math.min(st.validPoints.length - 1, idx));
      cx = st.coords[idx][0];
      cy = st.coords[idx][1];
    }

    const pt = st.validPoints[idx];
    const cxStr = cx.toFixed(1);
    const cyStr = cy.toFixed(1);

    if (refs.crosshair) {
      refs.crosshair.setAttribute('x1', cxStr);
      refs.crosshair.setAttribute('x2', cxStr);
      refs.crosshair.setAttribute('y1', cyStr);
      refs.crosshair.setAttribute('y2', st.yBottom.toFixed(1));
    }
    if (refs.halo) {
      refs.halo.setAttribute('cx', cxStr);
      refs.halo.setAttribute('cy', cyStr);
    }
    if (refs.activeDot) {
      refs.activeDot.setAttribute('cx', cxStr);
      refs.activeDot.setAttribute('cy', cyStr);
    }
    if (refs.hoverLayer) refs.hoverLayer.removeAttribute('display');
    if (refs.endDot) refs.endDot.setAttribute('display', 'none');

    if (refs.tooltip && refs.tooltipValText && refs.tooltipTime) {
      refs.tooltipValText.textContent = `${pt.val.toFixed(1)}${st.unit}`;
      refs.tooltipTime.textContent = formatChartTooltipTime(pt.ts);
      refs.tooltip.classList.add('is-visible');

      const px = svgRect.left - contRect.left + (cx / st.width) * svgRect.width;
      const py = svgRect.top - contRect.top + (cy / st.height) * svgRect.height;

      const tipW = refs.tooltip.offsetWidth || 92;
      const tipH = refs.tooltip.offsetHeight || 42;
      const halfW = tipW / 2;
      const minCenter = halfW + 4;
      const maxCenter = Math.max(minCenter, contRect.width - halfW - 4);
      const clampedCenter = Math.max(minCenter, Math.min(maxCenter, px));
      const arrowOffset = Math.max(-(halfW - 10), Math.min(halfW - 10, px - clampedCenter));
      const aboveY = py - tipH - 11;
      const flipBelow = aboveY < -8 && py + 11 + tipH <= contRect.height + 12;
      const topY = flipBelow ? py + 11 : aboveY;

      refs.tooltip.classList.toggle('is-below', flipBelow);
      refs.tooltip.style.left = `${clampedCenter.toFixed(1)}px`;
      refs.tooltip.style.top = `${topY.toFixed(1)}px`;
      refs.tooltip.style.setProperty('--arrow-offset', `${arrowOffset.toFixed(1)}px`);
    }
  }

  function bindChartInteractions(container) {
    activeChartContainers.add(container);
    ensureChartGlobalDismiss();
    if (container._chartBound) return;
    container._chartBound = true;

    let touchMode = 'idle'; // 'idle' | 'undecided' | 'scrub' | 'scroll'
    let touchStartX = 0;
    let touchStartY = 0;

    // Desktop hover (no click required)
    container.addEventListener('pointerenter', (e) => {
      if (e.pointerType === 'touch') return;
      dismissOtherChartTooltips(container);
      showChartPointAtClientX(container, e.clientX);
    });

    container.addEventListener('pointermove', (e) => {
      if (e.pointerType === 'touch') return;
      showChartPointAtClientX(container, e.clientX);
    });

    container.addEventListener('pointerleave', (e) => {
      if (e.pointerType === 'touch') return;
      hideChartTooltip(container);
    });

    // Mobile touch tap & horizontal scrub (preserves native vertical scroll)
    container.addEventListener(
      'touchstart',
      (e) => {
        if (!e.touches || e.touches.length !== 1) return;
        const t = e.touches[0];
        touchMode = 'undecided';
        touchStartX = t.clientX;
        touchStartY = t.clientY;
        dismissOtherChartTooltips(container);
        showChartPointAtClientX(container, t.clientX);
      },
      { passive: true }
    );

    container.addEventListener(
      'touchmove',
      (e) => {
        if (!e.touches || e.touches.length !== 1) return;
        const t = e.touches[0];
        const dx = t.clientX - touchStartX;
        const dy = t.clientY - touchStartY;

        if (touchMode === 'undecided' && (Math.abs(dx) > 6 || Math.abs(dy) > 6)) {
          if (Math.abs(dx) >= Math.abs(dy)) {
            touchMode = 'scrub';
          } else {
            touchMode = 'scroll';
            hideChartTooltip(container);
            return;
          }
        }

        if (touchMode === 'scrub') {
          if (e.cancelable) e.preventDefault();
          showChartPointAtClientX(container, t.clientX);
        }
      },
      { passive: false }
    );

    container.addEventListener(
      'touchend',
      () => {
        if (touchMode !== 'scroll') {
          container._chartPinned = true;
        }
        touchMode = 'idle';
      },
      { passive: true }
    );

    container.addEventListener(
      'touchcancel',
      () => {
        touchMode = 'idle';
        hideChartTooltip(container);
      },
      { passive: true }
    );
  }

  function renderSingleChart({ containerId, latestId, minId, avgId, maxId, gradId, points, accessor, color, unit, clampPercent, isMultiDay = false }) {
    const container = $(containerId);
    if (!container) return;

    const validPoints = (Array.isArray(points) ? points : [])
      .map((pt) => ({ ts: pt.ts, val: Number(accessor(pt)) }))
      .filter((pt) => !Number.isNaN(pt.val));

    if (validPoints.length === 0) {
      container.classList.remove('is-interactive');
      container._chartState = null;
      container._chartRefs = null;
      container.innerHTML = '<div class="chart-empty">Belum ada data historis</div>';
      setText(latestId, `--${unit}`);
      setText(minId, '--');
      setText(avgId, '--');
      setText(maxId, '--');
      return;
    }

    const vals = validPoints.map((p) => p.val);
    const minVal = Math.min(...vals);
    const maxVal = Math.max(...vals);
    const avgVal = vals.reduce((acc, v) => acc + v, 0) / vals.length;
    const latestVal = vals[vals.length - 1];

    setText(latestId, `${latestVal.toFixed(1)}${unit}`);
    setText(minId, `${minVal.toFixed(1)}${unit}`);
    setText(avgId, `${avgVal.toFixed(1)}${unit}`);
    setText(maxId, `${maxVal.toFixed(1)}${unit}`);

    // Compute clean Y-axis range
    let yMin;
    let yMax;
    const span = maxVal - minVal;
    if (span < 0.8) {
      const pad = clampPercent ? 4 : 1.5;
      yMin = minVal - pad;
      yMax = maxVal + pad;
    } else {
      const pad = span * 0.16;
      yMin = minVal - pad;
      yMax = maxVal + pad;
    }
    if (clampPercent) {
      yMin = Math.max(0, yMin);
      yMax = Math.min(100, Math.max(yMin + 4, yMax));
    }
    const yMid = (yMin + yMax) / 2;

    const width = 320;
    const height = 116;
    const padLeft = 38;
    const padRight = 8;
    const padTop = 10;
    const padBottom = 22;
    const plotW = width - padLeft - padRight;
    const plotH = height - padTop - padBottom;
    const yBottom = padTop + plotH;

    const mapY = (v) => {
      const norm = (v - yMin) / (yMax - yMin || 1);
      return padTop + plotH * (1 - Math.max(0, Math.min(1, norm)));
    };

    const coords = [];
    if (validPoints.length === 1) {
      const y = mapY(validPoints[0].val);
      coords.push([padLeft, y]);
      coords.push([padLeft + plotW, y]);
    } else {
      const denom = validPoints.length - 1;
      for (let i = 0; i < validPoints.length; i += 1) {
        const x = padLeft + (plotW * i) / denom;
        const y = mapY(validPoints[i].val);
        coords.push([x, y]);
      }
    }

    const linePath = coords
      .map(([x, y], idx) => `${idx === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`)
      .join(' ');
    const firstX = coords[0][0].toFixed(1);
    const lastX = coords[coords.length - 1][0].toFixed(1);
    const lastY = coords[coords.length - 1][1].toFixed(1);
    const areaPath = `${linePath} L${lastX},${yBottom.toFixed(1)} L${firstX},${yBottom.toFixed(1)} Z`;

    const axisTimeFmt = isMultiDay ? formatShortDate : formatShortTime;
    const startLabel = axisTimeFmt(validPoints[0].ts);
    const midLabel = axisTimeFmt(validPoints[Math.floor(validPoints.length / 2)].ts);
    const endLabel = axisTimeFmt(validPoints[validPoints.length - 1].ts);

    const fmtAxis = (v) => (clampPercent ? `${Math.round(v)}%` : `${v.toFixed(1)}°`);
    const gridStroke = readCssVar('--chart-grid', 'rgba(232,236,230,0.10)');
    const gridMidStroke = readCssVar('--chart-grid-mid', 'rgba(232,236,230,0.07)');
    const axisFill = readCssVar('--chart-axis', '#8E988A');
    const dotStroke = readCssVar('--chart-dot-stroke', '#121412');
    const crosshairStroke = readCssVar('--chart-crosshair', 'rgba(232,236,230,0.42)');

    const svgHtml = [
      `<svg class="chart-svg" viewBox="0 0 ${width} ${height}" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">`,
      `<defs>`,
      `<linearGradient id="${gradId}" x1="0" y1="0" x2="0" y2="1">`,
      `<stop offset="0%" stop-color="${color}" stop-opacity="0.22"/>`,
      `<stop offset="100%" stop-color="${color}" stop-opacity="0.01"/>`,
      `</linearGradient>`,
      `</defs>`,
      `<line x1="${padLeft}" y1="${padTop}" x2="${padLeft + plotW}" y2="${padTop}" stroke="${gridStroke}" stroke-width="1"/>`,
      `<line x1="${padLeft}" y1="${(padTop + plotH / 2).toFixed(1)}" x2="${padLeft + plotW}" y2="${(padTop + plotH / 2).toFixed(1)}" stroke="${gridMidStroke}" stroke-dasharray="2 3" stroke-width="1"/>`,
      `<line x1="${padLeft}" y1="${yBottom}" x2="${padLeft + plotW}" y2="${yBottom}" stroke="${gridStroke}" stroke-width="1"/>`,
      `<text x="${padLeft - 5}" y="${padTop + 3}" text-anchor="end" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${fmtAxis(yMax)}</text>`,
      `<text x="${padLeft - 5}" y="${(padTop + plotH / 2 + 3).toFixed(1)}" text-anchor="end" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${fmtAxis(yMid)}</text>`,
      `<text x="${padLeft - 5}" y="${yBottom + 3}" text-anchor="end" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${fmtAxis(yMin)}</text>`,
      `<text x="${padLeft}" y="${height - 4}" text-anchor="start" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${startLabel}</text>`,
      `<text x="${(padLeft + plotW / 2).toFixed(1)}" y="${height - 4}" text-anchor="middle" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${midLabel}</text>`,
      `<text x="${padLeft + plotW}" y="${height - 4}" text-anchor="end" font-family="var(--font-mono)" font-size="10" fill="${axisFill}">${endLabel}</text>`,
      `<path d="${areaPath}" fill="url(#${gradId})"/>`,
      `<path d="${linePath}" fill="none" stroke="${color}" stroke-width="1.85" stroke-linecap="square" stroke-linejoin="miter"/>`,
      `<circle class="chart-end-dot" cx="${lastX}" cy="${lastY}" r="3.2" fill="${color}" stroke="${dotStroke}" stroke-width="1.6"/>`,
      `<g class="chart-hover-layer" display="none">`,
      `<line class="chart-crosshair" x1="${lastX}" y1="${lastY}" x2="${lastX}" y2="${yBottom.toFixed(1)}" stroke="${crosshairStroke}" stroke-width="1.15" stroke-dasharray="3 3"/>`,
      `<circle class="chart-active-halo" cx="${lastX}" cy="${lastY}" r="6.8" fill="${color}" fill-opacity="0.22"/>`,
      `<circle class="chart-active-dot" cx="${lastX}" cy="${lastY}" r="3.8" fill="${color}" stroke="${dotStroke}" stroke-width="1.8"/>`,
      `</g>`,
      `</svg>`,
    ].join('');

    container.innerHTML = svgHtml;
    container.classList.add('is-interactive');

    // Build floating tooltip pill using safe DOM nodes
    const tooltip = document.createElement('div');
    tooltip.className = 'chart-tooltip';
    tooltip.setAttribute('aria-hidden', 'true');

    const valRow = document.createElement('div');
    valRow.className = 'chart-tooltip-val';
    const swatch = document.createElement('span');
    swatch.className = 'chart-tooltip-swatch';
    swatch.style.backgroundColor = color;
    const valText = document.createElement('span');
    valRow.appendChild(swatch);
    valRow.appendChild(valText);

    const timeRow = document.createElement('div');
    timeRow.className = 'chart-tooltip-time';

    tooltip.appendChild(valRow);
    tooltip.appendChild(timeRow);
    container.appendChild(tooltip);

    const svgEl = container.querySelector('.chart-svg');
    container._chartPinned = false;
    container._chartState = {
      validPoints,
      coords,
      unit,
      width,
      height,
      padLeft,
      plotW,
      yBottom,
    };
    container._chartRefs = {
      svg: svgEl,
      endDot: svgEl ? svgEl.querySelector('.chart-end-dot') : null,
      hoverLayer: svgEl ? svgEl.querySelector('.chart-hover-layer') : null,
      crosshair: svgEl ? svgEl.querySelector('.chart-crosshair') : null,
      halo: svgEl ? svgEl.querySelector('.chart-active-halo') : null,
      activeDot: svgEl ? svgEl.querySelector('.chart-active-dot') : null,
      tooltip,
      tooltipValText: valText,
      tooltipTime: timeRow,
    };

    bindChartInteractions(container);
  }

  function renderHistoryCharts(data) {
    state.historyData = data;
    const points = Array.isArray(data?.points) ? data.points : [];
    const rangeKey = data?.range || state.historyRange;
    const rangeLabel =
      rangeKey === '1h'
        ? '1 jam'
        : rangeKey === '6h'
          ? '6 jam'
          : rangeKey === '7d'
            ? '7 hari'
            : '24 jam';
    const isMultiDay = rangeKey === '7d';
    setText(
      'history-meta-text',
      points.length > 0 ? `${points.length} titik · ${rangeLabel}` : rangeLabel
    );

    const tempColor = readCssVar('--chart-temp', '#F59E0B');
    const cpuColor = readCssVar('--chart-cpu', '#67E8F9');
    const ramColor = readCssVar('--chart-ram', '#4ADE80');

    renderSingleChart({
      containerId: 'chart-temp-svg',
      latestId: 'chart-temp-latest',
      minId: 'chart-temp-min',
      avgId: 'chart-temp-avg',
      maxId: 'chart-temp-max',
      gradId: 'grad-temp',
      points,
      accessor: (p) => p.temp_c,
      color: tempColor,
      unit: '°C',
      clampPercent: false,
      isMultiDay,
    });

    renderSingleChart({
      containerId: 'chart-cpu-svg',
      latestId: 'chart-cpu-latest',
      minId: 'chart-cpu-min',
      avgId: 'chart-cpu-avg',
      maxId: 'chart-cpu-max',
      gradId: 'grad-cpu',
      points,
      accessor: (p) => p.cpu_percent,
      color: cpuColor,
      unit: '%',
      clampPercent: true,
      isMultiDay,
    });

    renderSingleChart({
      containerId: 'chart-ram-svg',
      latestId: 'chart-ram-latest',
      minId: 'chart-ram-min',
      avgId: 'chart-ram-avg',
      maxId: 'chart-ram-max',
      gradId: 'grad-ram',
      points,
      accessor: (p) => p.ram_percent,
      color: ramColor,
      unit: '%',
      clampPercent: true,
      isMultiDay,
    });
  }

  async function fetchHistory(range = state.historyRange) {
    if (state.authRequired && !state.authenticated) return;
    const validRange =
      range === '1h' || range === '6h' || range === '24h' || range === '7d' ? range : '24h';
    state.historyRange = validRange;

    ['1h', '6h', '24h', '7d'].forEach((r) => {
      const btn = $(`btn-range-${r}`);
      if (btn) {
        const selected = r === validRange;
        btn.classList.toggle('is-selected', selected);
        btn.setAttribute('aria-pressed', selected ? 'true' : 'false');
      }
    });

    try {
      const data = await apiRequest(`/api/metrics/history?range=${encodeURIComponent(validRange)}`);
      state.historyLastFetch = Date.now();
      renderHistoryCharts(data);
    } catch (err) {
      if (!state.authRequired || state.authenticated) {
        showToast(err.message || 'Gagal memuat riwayat metrik.', 'error');
      }
    }
  }

  /* ------------------------------------------------------------------------
     Real-Time Event Bell Center (#btn-events-bell & #modal-events)
     ------------------------------------------------------------------------ */
  function resolveEventLevelMeta(level) {
    const norm = String(level || 'info').toLowerCase();
    if (norm === 'error' || norm === 'err' || norm === 'critical') {
      return { label: 'error', badgeClass: 'badge--red', isWarning: true };
    }
    if (norm === 'warn' || norm === 'warning') {
      return { label: 'warn', badgeClass: 'badge--amber', isWarning: true };
    }
    if (norm === 'success' || norm === 'ok') {
      return { label: 'success', badgeClass: 'badge--emerald', isWarning: false };
    }
    return { label: 'info', badgeClass: 'badge--blue', isWarning: false };
  }

  function updateEventsBellBadge() {
    const unread = Math.max(0, Number(state.events.unreadCount) || 0);
    const badge = $('events-unread-badge');
    const bellBtn = $('btn-events-bell');
    if (badge) {
      badge.hidden = unread <= 0;
      badge.textContent = unread > 99 ? '99+' : String(unread);
    }
    if (bellBtn) {
      bellBtn.classList.toggle('has-unread', unread > 0);
      bellBtn.setAttribute(
        'aria-label',
        unread > 0
          ? `Pusat Event & Notifikasi (${unread} belum dibaca)`
          : 'Pusat Event & Notifikasi'
      );
    }
    setText('modal-events-count', `${unread} belum dibaca`);
  }

  function renderEventsModalList() {
    const container = $('events-list');
    if (!container) return;
    container.textContent = '';

    const allEvents = Array.isArray(state.events.items) ? state.events.items : [];
    const filtered =
      state.events.filter === 'warn'
        ? allEvents.filter((ev) => resolveEventLevelMeta(ev.level).isWarning)
        : allEvents;

    if (filtered.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'table-empty';
      empty.textContent =
        state.events.filter === 'warn'
          ? 'Tidak ada event peringatan atau error.'
          : 'Belum ada event tercatat.';
      container.appendChild(empty);
      return;
    }

    const frag = document.createDocumentFragment();
    filtered.forEach((ev) => {
      const meta = resolveEventLevelMeta(ev.level);
      const row = document.createElement('div');
      row.className = `event-row${ev.read ? '' : ' event-row--unread'}`;

      const head = document.createElement('div');
      head.className = 'event-row-head';

      const tags = document.createElement('div');
      tags.className = 'event-row-tags';

      if (!ev.read) {
        const dot = document.createElement('span');
        dot.className = 'status-dot status-dot--amber';
        dot.setAttribute('aria-hidden', 'true');
        tags.appendChild(dot);
      }

      const lvlBadge = document.createElement('span');
      lvlBadge.className = `badge mono ${meta.badgeClass}`;
      lvlBadge.textContent = meta.label;
      tags.appendChild(lvlBadge);

      if (ev.category) {
        const catBadge = document.createElement('span');
        catBadge.className = 'badge mono';
        catBadge.textContent = String(ev.category);
        tags.appendChild(catBadge);
      }

      const timeEl = document.createElement('span');
      timeEl.className = 'event-row-time mono';
      timeEl.textContent = formatTimestamp(ev.ts);

      head.appendChild(tags);
      head.appendChild(timeEl);

      const titleEl = document.createElement('div');
      titleEl.className = 'event-row-title';
      titleEl.textContent = ev.title || '(Tanpa judul)';

      row.appendChild(head);
      row.appendChild(titleEl);

      if (ev.detail) {
        const detailEl = document.createElement('div');
        detailEl.className = 'event-row-detail mono';
        detailEl.textContent = String(ev.detail);
        row.appendChild(detailEl);
      }

      frag.appendChild(row);
    });
    container.appendChild(frag);
  }

  async function fetchEvents(silent = true) {
    if (state.events.inFlight) return;
    if (state.authRequired && !state.authenticated) return;
    state.events.inFlight = true;
    try {
      const data = await apiRequest('/api/events');
      state.events.lastFetch = Date.now();
      state.events.unreadCount = Number(data?.unread_count ?? 0);
      state.events.items = Array.isArray(data?.events) ? data.events : [];
      updateEventsBellBadge();
      const modal = $('modal-events');
      if (modal && !modal.hidden) {
        renderEventsModalList();
      }
    } catch (err) {
      if (!silent && (!state.authRequired || state.authenticated)) {
        showToast(err.message || 'Gagal memuat pusat event.', 'error');
      }
    } finally {
      state.events.inFlight = false;
    }
  }

  function setEventsFilter(mode) {
    state.events.filter = mode === 'warn' ? 'warn' : 'all';
    const allBtn = $('btn-events-filter-all');
    const warnBtn = $('btn-events-filter-warn');
    if (allBtn) {
      allBtn.classList.toggle('is-selected', state.events.filter === 'all');
      allBtn.setAttribute('aria-pressed', state.events.filter === 'all' ? 'true' : 'false');
    }
    if (warnBtn) {
      warnBtn.classList.toggle('is-selected', state.events.filter === 'warn');
      warnBtn.setAttribute('aria-pressed', state.events.filter === 'warn' ? 'true' : 'false');
    }
    renderEventsModalList();
  }

  function openEventsModal() {
    renderEventsModalList();
    openModalEl('modal-events', 'btn-close-events-footer');
    fetchEvents(false);
  }

  function closeEventsModal() {
    closeModalEl('modal-events');
  }

  async function handleMarkEventsRead() {
    const btn = $('btn-events-mark-read');
    if (btn) btn.disabled = true;
    try {
      await apiRequest('/api/events/read', { method: 'POST', body: {} });
      state.events.unreadCount = 0;
      state.events.items = state.events.items.map((ev) => ({ ...ev, read: true }));
      updateEventsBellBadge();
      renderEventsModalList();
      showToast('Semua notifikasi ditandai sudah dibaca.', 'success');
    } catch (err) {
      showToast(err.message || 'Gagal menandai notifikasi dibaca.', 'error');
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  async function handleClearEvents() {
    const btn = $('btn-events-clear');
    if (btn) btn.disabled = true;
    try {
      await apiRequest('/api/events/clear', { method: 'POST' });
      state.events.unreadCount = 0;
      state.events.items = [];
      updateEventsBellBadge();
      renderEventsModalList();
      showToast('Riwayat event berhasil dibersihkan.', 'success');
    } catch (err) {
      showToast(err.message || 'Gagal membersihkan event.', 'error');
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  /* ------------------------------------------------------------------------
     Quick Launch Links Editor
     ------------------------------------------------------------------------ */
  function toggleLinksEditor(forceState) {
    const panel = $('links-editor-panel');
    const toggleBtn = $('btn-toggle-links-editor');
    if (!panel || !toggleBtn) return;

    const nextOpen = typeof forceState === 'boolean' ? forceState : panel.hidden;
    state.linksEditorOpen = nextOpen;
    panel.hidden = !nextOpen;
    toggleBtn.setAttribute('aria-expanded', nextOpen ? 'true' : 'false');

    const errEl = $('links-error-msg');
    if (errEl) errEl.hidden = true;

    if (nextOpen && state.overview?.links) {
      const l = state.overview.links;
      if ($('input-tailnet-host')) $('input-tailnet-host').value = l.tailnet_host || '';
      QUICK_LINK_ENTRIES.forEach(({ key, inputId }) => {
        const inp = $(inputId);
        if (inp) inp.value = l[key] || '';
      });
      renderCustomLinksEditor(l.custom_links);
    }
  }

  function handleAutofillTailnet() {
    const hostInput = $('input-tailnet-host');
    const rawHost = (hostInput?.value || '').trim().replace(/^https?:\/\//i, '').replace(/\/+$/, '');
    if (!rawHost) {
      showToast('Isi Host Tailnet terlebih dahulu (contoh: poco-server.tailnet.ts.net).', 'warning');
      hostInput?.focus();
      return;
    }
    QUICK_LINK_ENTRIES.forEach(({ inputId, portSuffix }) => {
      const inp = $(inputId);
      if (inp) inp.value = `https://${rawHost}${portSuffix}`;
    });
    showToast('Semua URL Tailnet diisi otomatis berdasarkan host.', 'info');
  }

  async function handleSaveLinks(event) {
    event.preventDefault();
    const errEl = $('links-error-msg');
    const saveBtn = $('btn-save-links');
    if (errEl) errEl.hidden = true;

    const rawTailnet = ($('input-tailnet-host')?.value || '').trim();
    const payload = {};
    if (rawTailnet) payload.tailnet_host = rawTailnet;

    for (const { key, label, inputId } of QUICK_LINK_ENTRIES) {
      const val = ($(inputId)?.value || '').trim();
      if (val && !safeHttpUrl(val)) {
        showFormError(errEl, `${label} harus diawali http:// atau https://.`);
        $(inputId)?.focus();
        return;
      }
      if (val) {
        payload[key] = val;
      }
    }

    const customRows = Array.from($('custom-links-editor-rows')?.children || []);
    const customLinks = [];
    for (let i = 0; i < customRows.length; i += 1) {
      const row = customRows[i];
      const nameEl = row.querySelector('.custom-link-name');
      const urlEl = row.querySelector('.custom-link-url');
      const portEl = row.querySelector('.custom-link-port');
      const name = (nameEl?.value || '').trim();
      const url = (urlEl?.value || '').trim();
      const port = (portEl?.value || '').trim();

      if (!name && !url && !port) continue;
      if (!name) {
        showFormError(errEl, `Nama tautan tambahan #${i + 1} wajib diisi.`);
        nameEl?.focus();
        return;
      }
      if (!url || !safeHttpUrl(url)) {
        showFormError(errEl, `URL "${name}" harus diawali http:// atau https://.`);
        urlEl?.focus();
        return;
      }
      if (/\s/.test(port) || port.length > 16) {
        showFormError(errEl, `Label port "${name}" maksimal 16 karakter tanpa spasi.`);
        portEl?.focus();
        return;
      }
      customLinks.push({ name, url, port });
    }
    payload.custom_links = customLinks;

    if (Object.keys(payload).length === 1 && customLinks.length === 0) {
      showFormError(errEl, 'Isi minimal satu kolom Host Tailnet atau URL layanan.');
      $('input-tailnet-host')?.focus();
      return;
    }

    if (saveBtn) saveBtn.disabled = true;
    try {
      const res = await apiRequest('/api/links', { method: 'POST', body: payload });
      const updated = res?.links || res || payload;
      if (state.overview) state.overview.links = updated;
      state.linksEditorOpen = false;
      renderQuickLinks(updated);
      toggleLinksEditor(false);
      showToast('URL akses cepat berhasil disimpan.', 'success');
    } catch (err) {
      showFormError(errEl, err.message);
      showToast(err.message, 'error');
    } finally {
      if (saveBtn) saveBtn.disabled = false;
    }
  }

  /* ------------------------------------------------------------------------
     Power & Kernel Controls + Config
     ------------------------------------------------------------------------ */
  async function toggleBypassCharging() {
    const btn = $('switch-bypass-charging');
    if (!btn || state.busyPowerControl) return;

    const nextEnabled = btn.getAttribute('aria-checked') !== 'true';
    state.busyPowerControl = true;
    btn.disabled = true;
    btn.setAttribute('aria-checked', nextEnabled ? 'true' : 'false');

    try {
      const res = await apiRequest('/api/power/bypass', {
        method: 'POST',
        body: { enabled: nextEnabled },
      });
      state.busyPowerControl = false;
      renderBatterySection(res?.battery || res);
      showToast(
        nextEnabled ? 'Hardware Bypass Charging diaktifkan.' : 'Hardware Bypass Charging dimatikan.',
        'success'
      );
    } catch (err) {
      state.busyPowerControl = false;
      btn.setAttribute('aria-checked', nextEnabled ? 'false' : 'true');
      showToast(err.message || 'Gagal mengubah status Bypass Charging.', 'error');
    } finally {
      btn.disabled = false;
    }
  }

  async function toggleFastCharge() {
    const btn = $('switch-fast-charge');
    if (!btn || state.busyPowerControl) return;

    const nextEnabled = btn.getAttribute('aria-checked') !== 'true';
    state.busyPowerControl = true;
    btn.disabled = true;
    btn.setAttribute('aria-checked', nextEnabled ? 'true' : 'false');

    try {
      const res = await apiRequest('/api/power/fast-charge', {
        method: 'POST',
        body: { enabled: nextEnabled },
      });
      state.busyPowerControl = false;
      renderBatterySection(res?.battery || res);
      showToast(
        nextEnabled ? 'Fast Charge diaktifkan (pantau suhu baterai).' : 'Fast Charge dimatikan (mode dingin 24/7).',
        nextEnabled ? 'warning' : 'success'
      );
    } catch (err) {
      state.busyPowerControl = false;
      btn.setAttribute('aria-checked', nextEnabled ? 'false' : 'true');
      showToast(err.message || 'Gagal mengubah status Fast Charge.', 'error');
    } finally {
      btn.disabled = false;
    }
  }

  async function setKiProfile(profileNum) {
    if (state.busyPowerControl) return;
    state.busyPowerControl = true;

    const buttons = [0, 1, 2].map((p) => $(`profile-btn-${p}`));
    buttons.forEach((b) => {
      if (b) b.disabled = true;
    });

    try {
      const res = await apiRequest('/api/power/profile', {
        method: 'POST',
        body: { profile: profileNum },
      });
      state.busyPowerControl = false;
      renderBatterySection(res?.battery || res);
      showToast(`Ki-Profile diubah ke ${PROFILE_LABELS[profileNum] || profileNum}.`, 'success');
    } catch (err) {
      state.busyPowerControl = false;
      showToast(err.message || 'Gagal mengubah Ki-Profile.', 'error');
    } finally {
      buttons.forEach((b) => {
        if (b) b.disabled = false;
      });
    }
  }

  function applyPowerConfigToForm(cfg) {
    if (!cfg) return;
    if ($('input-resume-pct')) $('input-resume-pct').value = cfg.resume_pct ?? 45;
    if ($('input-pause-pct')) $('input-pause-pct').value = cfg.pause_pct ?? 55;
    if ($('input-max-temp-c')) $('input-max-temp-c').value = cfg.max_temp_c ?? 40;
    if ($('input-telegram-chat-id')) $('input-telegram-chat-id').value = cfg.telegram_chat_id || '';

    const tokenInput = $('input-telegram-token');
    if (tokenInput) {
      tokenInput.value = '';
      tokenInput.placeholder = cfg.telegram_configured
        ? '•••••••• (tersimpan — kosongkan jika tidak diubah)'
        : '123456:ABC-DEF…';
    }

    const tgBadge = $('telegram-status-badge');
    if (tgBadge) {
      if (cfg.telegram_configured) {
        tgBadge.textContent = 'Telegram: Tersimpan';
        tgBadge.className = 'badge badge--emerald';
      } else {
        tgBadge.textContent = 'Telegram: Belum diatur';
        tgBadge.className = 'badge';
      }
    }
  }

  async function fetchPowerConfig() {
    try {
      const cfg = await apiRequest('/api/power/config');
      state.powerConfigLoaded = true;
      applyPowerConfigToForm(cfg);
    } catch (err) {
      showToast(err.message || 'Gagal memuat pengaturan penjaga baterai.', 'error');
    }
  }

  async function handleSavePowerConfig(event) {
    event.preventDefault();
    const errEl = $('power-config-error');
    const saveBtn = $('btn-save-power-config');
    if (errEl) errEl.hidden = true;

    const resumePct = parseInt($('input-resume-pct')?.value || '', 10);
    const pausePct = parseInt($('input-pause-pct')?.value || '', 10);
    const maxTempC = parseInt($('input-max-temp-c')?.value || '', 10);
    const tokenVal = ($('input-telegram-token')?.value || '').trim();
    const chatIdVal = ($('input-telegram-chat-id')?.value || '').trim();

    if (Number.isNaN(resumePct) || resumePct < 20 || resumePct > 70) {
      showFormError(errEl, 'Batas Mulai Cas harus antara 20% dan 70%.');
      $('input-resume-pct')?.focus();
      return;
    }
    if (Number.isNaN(pausePct) || pausePct < 40 || pausePct > 85) {
      showFormError(errEl, 'Batas Bypass harus antara 40% dan 85%.');
      $('input-pause-pct')?.focus();
      return;
    }
    if (resumePct >= pausePct) {
      showFormError(errEl, 'Batas Mulai Cas harus lebih kecil dari Batas Bypass.');
      $('input-resume-pct')?.focus();
      return;
    }
    if (Number.isNaN(maxTempC) || maxTempC < 35 || maxTempC > 50) {
      showFormError(errEl, 'Batas Suhu Alert harus antara 35°C dan 50°C.');
      $('input-max-temp-c')?.focus();
      return;
    }

    const payload = {
      resume_pct: resumePct,
      pause_pct: pausePct,
      max_temp_c: maxTempC,
      telegram_chat_id: chatIdVal,
    };
    if (tokenVal) {
      payload.telegram_bot_token = tokenVal;
    }

    if (saveBtn) saveBtn.disabled = true;
    try {
      const updated = await apiRequest('/api/power/config', {
        method: 'POST',
        body: payload,
      });
      applyPowerConfigToForm(updated?.config || updated);
      showToast('Pengaturan penjaga baterai & alert berhasil disimpan.', 'success');
    } catch (err) {
      showFormError(errEl, err.message);
      showToast(err.message, 'error');
    } finally {
      if (saveBtn) saveBtn.disabled = false;
    }
  }

  /* ------------------------------------------------------------------------
     Services & Docker View
     ------------------------------------------------------------------------ */
  function resolveSystemdLogSource(unitName) {
    if (LOG_SOURCES.has(unitName)) return unitName;
    if (unitName === 'docker') return 'docker-maintenance';
    return null;
  }

  function createActionBtn(id, label, className, onClick) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.id = id;
    btn.className = className;
    btn.textContent = label;
    btn.addEventListener('click', onClick);
    return btn;
  }

  function renderSystemdTable(units) {
    const tbody = $('systemd-tbody');
    if (!tbody) return;
    tbody.innerHTML = '';

    if (!Array.isArray(units) || units.length === 0) {
      tbody.innerHTML = '<tr><td colspan="4" class="table-empty">Belum ada unit systemd terdaftar. Klik Segarkan untuk memeriksa ulang.</td></tr>';
      setText('systemd-count-badge', '0 aktif');
      return;
    }

    const activeCount = units.filter((u) => u.active).length;
    setText('systemd-count-badge', `${activeCount}/${units.length} aktif`);

    units.forEach((unit) => {
      const tr = document.createElement('tr');

      const tdName = document.createElement('td');
      tdName.className = 'cell-primary';
      const nameWrap = document.createElement('div');
      nameWrap.className = 'svc-name-cell';

      const primary = document.createElement('div');
      primary.className = 'svc-primary';
      const labelSpan = document.createElement('span');
      labelSpan.textContent = unit.label || unit.name;
      const unitId = document.createElement('span');
      unitId.className = 'svc-unit-id mono';
      unitId.textContent = unit.name;
      primary.appendChild(labelSpan);
      primary.appendChild(unitId);

      const desc = document.createElement('div');
      desc.className = 'svc-desc';
      desc.textContent = unit.description || '';

      nameWrap.appendChild(primary);
      if (unit.description) nameWrap.appendChild(desc);
      tdName.appendChild(nameWrap);

      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const statusWrap = document.createElement('span');
      statusWrap.className = 'svc-status-cell';
      const dot = document.createElement('span');
      dot.className = `status-dot ${unit.active ? 'status-dot--emerald' : 'status-dot--red'}`;
      dot.setAttribute('aria-hidden', 'true');
      const stText = document.createElement('span');
      stText.className = 'mono';
      stText.textContent = unit.status || (unit.active ? 'active' : 'inactive');
      statusWrap.appendChild(dot);
      statusWrap.appendChild(stText);
      tdStatus.appendChild(statusWrap);

      const tdMem = document.createElement('td');
      tdMem.setAttribute('data-label', 'Memori');
      tdMem.className = 'mono';
      tdMem.textContent = unit.memory_mb > 0 ? `${NUM_1_FMT.format(Number(unit.memory_mb))}\u00A0MB` : '0,0\u00A0MB';

      const tdActions = document.createElement('td');
      tdActions.className = 'cell-actions';
      const actions = document.createElement('div');
      actions.className = 'svc-actions';

      if (!unit.active) {
        const startBtn = createActionBtn(`btn-sys-start-${unit.name}`, 'Start', 'btn btn--xs btn--primary', () =>
          runServiceAction('systemd', unit.name, 'start', startBtn)
        );
        actions.appendChild(startBtn);
      }

      const restartBtn = createActionBtn(`btn-sys-restart-${unit.name}`, 'Restart', 'btn btn--xs', () =>
        runServiceAction('systemd', unit.name, 'restart', restartBtn)
      );
      actions.appendChild(restartBtn);

      if (unit.active) {
        const stopBtn = createActionBtn(`btn-sys-stop-${unit.name}`, 'Stop', 'btn btn--xs btn--danger', () =>
          runServiceAction('systemd', unit.name, 'stop', stopBtn)
        );
        actions.appendChild(stopBtn);
      }

      const logSource = resolveSystemdLogSource(unit.name);
      if (logSource) {
        const logBtn = createActionBtn(`btn-sys-log-${unit.name}`, 'Log', 'btn btn--xs btn--ghost', () =>
          openQuickLogModal(logSource, `Log ${unit.label || unit.name}`)
        );
        actions.appendChild(logBtn);
      }

      tdActions.appendChild(actions);

      tr.appendChild(tdName);
      tr.appendChild(tdStatus);
      tr.appendChild(tdMem);
      tr.appendChild(tdActions);
      tbody.appendChild(tr);
    });
  }

  function renderDockerTable(containers) {
    const tbody = $('docker-tbody');
    if (!tbody) return;
    tbody.innerHTML = '';

    if (!Array.isArray(containers) || containers.length === 0) {
      tbody.innerHTML = '<tr><td colspan="4" class="table-empty">Tidak ada container Docker yang berjalan. Periksa layanan Docker atau klik Segarkan.</td></tr>';
      setText('docker-count-badge', '0 berjalan');
      return;
    }

    const runningCount = containers.filter((c) => String(c.state || '').toLowerCase() === 'running').length;
    setText('docker-count-badge', `${runningCount}/${containers.length} berjalan`);

    containers.forEach((ctr) => {
      const tr = document.createElement('tr');
      const isRunning = String(ctr.state || '').toLowerCase() === 'running';

      const tdName = document.createElement('td');
      tdName.className = 'cell-primary';
      const nameWrap = document.createElement('div');
      nameWrap.className = 'svc-name-cell';
      const primary = document.createElement('div');
      primary.className = 'svc-primary';
      primary.textContent = ctr.name;
      const img = document.createElement('div');
      img.className = 'svc-unit-id mono';
      img.textContent = ctr.image || '--';
      nameWrap.appendChild(primary);
      nameWrap.appendChild(img);
      tdName.appendChild(nameWrap);

      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const statusWrap = document.createElement('span');
      statusWrap.className = 'svc-status-cell';
      const dot = document.createElement('span');
      dot.className = `status-dot ${isRunning ? 'status-dot--emerald' : 'status-dot--red'}`;
      dot.setAttribute('aria-hidden', 'true');
      const stText = document.createElement('span');
      stText.textContent = ctr.status || ctr.state || '--';
      statusWrap.appendChild(dot);
      statusWrap.appendChild(stText);
      tdStatus.appendChild(statusWrap);

      const tdPorts = document.createElement('td');
      tdPorts.setAttribute('data-label', 'Port');
      tdPorts.className = 'mono';
      tdPorts.textContent = ctr.ports || '--';

      const tdActions = document.createElement('td');
      tdActions.className = 'cell-actions';
      const actions = document.createElement('div');
      actions.className = 'svc-actions';

      if (!isRunning) {
        const startBtn = createActionBtn(`btn-docker-start-${ctr.name}`, 'Start', 'btn btn--xs btn--primary', () =>
          runServiceAction('docker', ctr.name, 'start', startBtn)
        );
        actions.appendChild(startBtn);
      }

      const restartBtn = createActionBtn(`btn-docker-restart-${ctr.name}`, 'Restart', 'btn btn--xs', () =>
        runServiceAction('docker', ctr.name, 'restart', restartBtn)
      );
      actions.appendChild(restartBtn);

      if (isRunning) {
        const stopBtn = createActionBtn(`btn-docker-stop-${ctr.name}`, 'Stop', 'btn btn--xs btn--danger', () =>
          runServiceAction('docker', ctr.name, 'stop', stopBtn)
        );
        actions.appendChild(stopBtn);
      }

      const updateBtn = createActionBtn(`btn-docker-update-${ctr.name}`, 'Perbarui', 'btn btn--xs', () =>
        openDockerUpdateConfirm(ctr.name)
      );
      actions.appendChild(updateBtn);

      if (LOG_SOURCES.has(ctr.name)) {
        const logBtn = createActionBtn(`btn-docker-log-${ctr.name}`, 'Log', 'btn btn--xs btn--ghost', () =>
          openQuickLogModal(ctr.name, `Log Container ${ctr.name}`)
        );
        actions.appendChild(logBtn);
      }

      tdActions.appendChild(actions);

      tr.appendChild(tdName);
      tr.appendChild(tdStatus);
      tr.appendChild(tdPorts);
      tr.appendChild(tdActions);
      tbody.appendChild(tr);
    });
  }

  async function fetchServices() {
    try {
      const data = await apiRequest('/api/services');
      state.servicesLoaded = true;
      updateDemoModeVisibility(data.mode);
      renderSystemdTable(data.systemd);
      renderDockerTable(data.docker);
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar layanan.', 'error');
    }
  }

  async function runServiceAction(kind, name, action, btnEl) {
    const origText = btnEl ? btnEl.textContent : '';
    if (btnEl) {
      btnEl.disabled = true;
      btnEl.textContent = '…';
    }

    try {
      await apiRequest(`/api/services/${kind}/${encodeURIComponent(name)}/${action}`, {
        method: 'POST',
      });
      const verb = action === 'start' ? 'dijalankan' : action === 'stop' ? 'dihentikan' : 'di-restart';
      showToast(`${kind === 'docker' ? 'Container' : 'Layanan'} ${name} berhasil ${verb}.`, 'success');
      await fetchServices();
      fetchProcesses();
    } catch (err) {
      showToast(err.message || `Gagal menjalankan ${action} pada ${name}.`, 'error');
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = origText;
      }
    }
  }

  /* -- Docker Container Update & Cache Prune Confirmation Modal -- */
  function openDockerUpdateConfirm(containerName) {
    state.dockerConfirm = { mode: 'update', name: containerName };
    setText('modal-docker-update-title', `Perbarui Container: ${containerName}`);
    setText(
      'modal-docker-update-lead',
      `Tarik image terbaru dan buat ulang container “${containerName}” sekarang?`
    );
    setText(
      'modal-docker-update-note',
      'Layanan container akan terhenti singkat selama proses pull & recreate.'
    );
    const okBtn = $('btn-confirm-docker-update');
    if (okBtn) {
      okBtn.textContent = 'Ya, Perbarui';
      okBtn.className = 'btn btn--sm btn--primary';
    }
    openModalEl('modal-docker-update', 'btn-cancel-docker-update');
  }

  function openDockerPruneConfirm() {
    state.dockerConfirm = { mode: 'prune', name: '' };
    setText('modal-docker-update-title', 'Bersihkan Cache Docker');
    setText(
      'modal-docker-update-lead',
      'Apakah Anda yakin ingin membersihkan image, container berhenti, dan build cache Docker yang tidak terpakai?'
    );
    setText(
      'modal-docker-update-note',
      'Tindakan ini membebaskan ruang penyimpanan UFS tanpa mengganggu container yang sedang berjalan.'
    );
    const okBtn = $('btn-confirm-docker-update');
    if (okBtn) {
      okBtn.textContent = 'Ya, Bersihkan Cache';
      okBtn.className = 'btn btn--sm btn--danger-solid';
    }
    openModalEl('modal-docker-update', 'btn-cancel-docker-update');
  }

  function closeDockerConfirmModal() {
    closeModalEl('modal-docker-update');
    state.dockerConfirm = { mode: null, name: '' };
  }

  async function handleConfirmDockerAction() {
    const { mode, name } = state.dockerConfirm;
    if (!mode) return;

    const okBtn = $('btn-confirm-docker-update');
    const origText = okBtn ? okBtn.textContent : '';
    if (okBtn) {
      okBtn.disabled = true;
      okBtn.textContent = mode === 'prune' ? 'Membersihkan…' : 'Memperbarui…';
    }

    try {
      if (mode === 'update') {
        const res = await apiRequest(`/api/services/docker/${encodeURIComponent(name)}/update`, {
          method: 'POST',
          body: { confirm: true },
        });
        closeDockerConfirmModal();
        const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
        showToast(
          `Update container ${name}: ${statusLabel}.`,
          res?.ok === false ? 'warning' : 'success'
        );
        openOutputModal(
          `Perbarui Container: ${name}`,
          `${statusLabel} — ${nowTimeLabel()}`,
          res?.output || 'Container berhasil diperbarui.'
        );
      } else if (mode === 'prune') {
        const res = await apiRequest('/api/services/docker/prune', {
          method: 'POST',
          body: { confirm: true },
        });
        closeDockerConfirmModal();
        const reclaimed = res?.reclaimed ? String(res.reclaimed) : '';
        const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
        showToast(
          reclaimed
            ? `Cache Docker dibersihkan (${reclaimed}).`
            : `Bersihkan Cache Docker: ${statusLabel}.`,
          res?.ok === false ? 'warning' : 'success'
        );
        const bodyLines = [];
        if (reclaimed) bodyLines.push(`Ruang dibebaskan: ${reclaimed}`);
        if (res?.output) bodyLines.push(String(res.output));
        openOutputModal(
          'Bersihkan Cache Docker',
          `${reclaimed ? `Dibebaskan: ${reclaimed} — ` : ''}${nowTimeLabel()}`,
          bodyLines.join('\n\n') || 'Pembersihan cache Docker selesai.'
        );
      }
      await fetchServices();
      fetchProcesses();
    } catch (err) {
      showToast(err.message || 'Gagal menjalankan tindakan Docker.', 'error');
    } finally {
      if (okBtn) {
        okBtn.disabled = false;
        okBtn.textContent = origText;
      }
    }
  }

  /* -- Mini htop: Per-Container Resource Stats & Top Processes -- */
  function setHtopMode(mode) {
    const next = mode === 'processes' ? 'processes' : 'containers';
    state.processes.mode = next;
    const ctrBtn = $('btn-htop-containers');
    const procBtn = $('btn-htop-processes');
    const ctrWrap = $('htop-containers-wrap');
    const procWrap = $('htop-processes-wrap');

    if (ctrBtn) {
      ctrBtn.classList.toggle('is-selected', next === 'containers');
      ctrBtn.setAttribute('aria-pressed', next === 'containers' ? 'true' : 'false');
    }
    if (procBtn) {
      procBtn.classList.toggle('is-selected', next === 'processes');
      procBtn.setAttribute('aria-pressed', next === 'processes' ? 'true' : 'false');
    }
    if (ctrWrap) ctrWrap.hidden = next !== 'containers';
    if (procWrap) procWrap.hidden = next !== 'processes';
  }

  function setHtopSort(sortBy) {
    const next = sortBy === 'cpu' ? 'cpu' : 'mem';
    state.processes.sort = next;
    const memBtn = $('btn-htop-sort-mem');
    const cpuBtn = $('btn-htop-sort-cpu');
    if (memBtn) {
      memBtn.classList.toggle('is-selected', next === 'mem');
      memBtn.setAttribute('aria-pressed', next === 'mem' ? 'true' : 'false');
    }
    if (cpuBtn) {
      cpuBtn.classList.toggle('is-selected', next === 'cpu');
      cpuBtn.setAttribute('aria-pressed', next === 'cpu' ? 'true' : 'false');
    }
    fetchProcesses();
  }

  function renderProcessesPanel(data) {
    state.processes.data = data;
    setText(
      'processes-updated-badge',
      data?.timestamp ? formatShortTime(data.timestamp) : nowTimeLabel()
    );

    // 1. Containers table
    const ctrTbody = $('htop-containers-tbody');
    if (ctrTbody) {
      ctrTbody.textContent = '';
      const rawContainers = Array.isArray(data?.containers) ? data.containers.slice() : [];
      rawContainers.sort((a, b) => {
        if (state.processes.sort === 'cpu') {
          return (Number(b.cpu_percent) || 0) - (Number(a.cpu_percent) || 0);
        }
        return (Number(b.mem_mb) || 0) - (Number(a.mem_mb) || 0);
      });

      if (rawContainers.length === 0) {
        const tr = document.createElement('tr');
        const td = document.createElement('td');
        td.colSpan = 6;
        td.className = 'table-empty';
        td.textContent = 'Tidak ada statistik resource container saat ini.';
        tr.appendChild(td);
        ctrTbody.appendChild(tr);
      } else {
        rawContainers.forEach((ctr) => {
          const tr = document.createElement('tr');

          const tdName = document.createElement('td');
          tdName.className = 'cell-primary mono';
          tdName.textContent = ctr.name || '--';

          const tdCpu = document.createElement('td');
          tdCpu.className = 'mono';
          tdCpu.setAttribute('data-label', 'CPU %');
          tdCpu.textContent = `${Number(ctr.cpu_percent ?? 0).toFixed(1)}%`;

          const tdMem = document.createElement('td');
          tdMem.className = 'mono';
          tdMem.setAttribute('data-label', 'RAM');
          const limitBytes = Number(ctr.mem_limit_bytes ?? 0);
          tdMem.textContent =
            limitBytes > 0
              ? `${formatMb(ctr.mem_mb)} / ${formatBytes(limitBytes)}`
              : formatMb(ctr.mem_mb);

          const tdNet = document.createElement('td');
          tdNet.className = 'mono';
          tdNet.setAttribute('data-label', 'Net I/O');
          tdNet.textContent = ctr.net_io || '--';

          const tdPids = document.createElement('td');
          tdPids.className = 'mono';
          tdPids.setAttribute('data-label', 'PIDs');
          tdPids.textContent = ctr.pids !== undefined && ctr.pids !== null ? String(ctr.pids) : '--';

          const tdCgroup = document.createElement('td');
          tdCgroup.setAttribute('data-label', 'Cgroup Mem');
          const cgBadge = document.createElement('span');
          const safe = Boolean(ctr.cgroup_mem_safe);
          cgBadge.className = `badge mono ${safe ? 'badge--emerald' : 'badge--red'}`;
          cgBadge.textContent = safe ? 'Aman (Mem=0)' : 'Peringatan (Limit!)';
          tdCgroup.appendChild(cgBadge);

          tr.appendChild(tdName);
          tr.appendChild(tdCpu);
          tr.appendChild(tdMem);
          tr.appendChild(tdNet);
          tr.appendChild(tdPids);
          tr.appendChild(tdCgroup);
          ctrTbody.appendChild(tr);
        });
      }
    }

    // 2. Top processes table
    const procTbody = $('htop-processes-tbody');
    if (procTbody) {
      procTbody.textContent = '';
      const procs = Array.isArray(data?.processes) ? data.processes : [];
      if (procs.length === 0) {
        const tr = document.createElement('tr');
        const td = document.createElement('td');
        td.colSpan = 6;
        td.className = 'table-empty';
        td.textContent = 'Tidak ada data proses ditemukan.';
        tr.appendChild(td);
        procTbody.appendChild(tr);
      } else {
        procs.forEach((proc) => {
          const tr = document.createElement('tr');

          const tdPid = document.createElement('td');
          tdPid.className = 'cell-primary mono';
          tdPid.textContent = String(proc.pid ?? '--');

          const tdName = document.createElement('td');
          tdName.setAttribute('data-label', 'Nama');
          const nameStrong = document.createElement('span');
          nameStrong.className = 'svc-primary';
          nameStrong.textContent = proc.name || '--';
          tdName.appendChild(nameStrong);

          const tdCpu = document.createElement('td');
          tdCpu.className = 'mono';
          tdCpu.setAttribute('data-label', 'CPU %');
          tdCpu.textContent = `${Number(proc.cpu_percent ?? 0).toFixed(1)}%`;

          const tdMem = document.createElement('td');
          tdMem.className = 'mono';
          tdMem.setAttribute('data-label', 'RAM');
          tdMem.textContent = `${formatMb(proc.mem_mb)} (${Number(proc.mem_percent ?? 0).toFixed(1)}%)`;

          const tdStatus = document.createElement('td');
          tdStatus.setAttribute('data-label', 'Status');
          const stBadge = document.createElement('span');
          stBadge.className = 'badge mono';
          stBadge.textContent = proc.status || '--';
          tdStatus.appendChild(stBadge);

          const tdCmd = document.createElement('td');
          tdCmd.setAttribute('data-label', 'Perintah');
          const cmdDiv = document.createElement('div');
          cmdDiv.className = 'proc-cmd-cell mono';
          const cmdText = proc.cmd || proc.name || '--';
          cmdDiv.textContent = cmdText;
          cmdDiv.title = cmdText;
          tdCmd.appendChild(cmdDiv);

          tr.appendChild(tdPid);
          tr.appendChild(tdName);
          tr.appendChild(tdCpu);
          tr.appendChild(tdMem);
          tr.appendChild(tdStatus);
          tr.appendChild(tdCmd);
          procTbody.appendChild(tr);
        });
      }
    }
  }

  async function fetchProcesses() {
    if (state.processes.inFlight) return;
    if (state.authRequired && !state.authenticated) return;
    state.processes.inFlight = true;
    try {
      const sortParam = state.processes.sort === 'cpu' ? 'cpu' : 'mem';
      const data = await apiRequest(`/api/processes?sort=${encodeURIComponent(sortParam)}`);
      renderProcessesPanel(data);
    } catch (err) {
      showToast(err.message || 'Gagal memuat monitor proses & container.', 'error');
    } finally {
      state.processes.inFlight = false;
    }
  }

  /* ------------------------------------------------------------------------
     Hosting & Tunnel View (#view-hosting)
     ------------------------------------------------------------------------ */
  function renderHostingStatus(data, forceEditorSync = false) {
    if (!data) return;
    state.hostingStatus = data;
    state.hostingLoaded = true;
    updateDemoModeVisibility(data.mode);

    const caddyRunning = Boolean(data.caddy?.running);
    const cfRunning = Boolean(data.cloudflared?.running);
    const tokenConfigured = Boolean(data.tunnel_configured);

    const caddyDot = $('hosting-caddy-dot');
    const caddyBadge = $('hosting-caddy-badge');
    if (caddyDot) caddyDot.className = `status-dot ${caddyRunning ? 'status-dot--emerald' : 'status-dot--red'}`;
    if (caddyBadge) {
      caddyBadge.textContent = caddyRunning ? 'Berjalan' : 'Berhenti';
      caddyBadge.className = `badge ${caddyRunning ? 'badge--emerald' : 'badge--red'}`;
    }
    setText('hosting-caddy-status', data.caddy?.status || (caddyRunning ? 'Running' : 'Stopped'));

    const cfDot = $('hosting-cf-dot');
    const cfBadge = $('hosting-cf-badge');
    if (cfDot) cfDot.className = `status-dot ${cfRunning ? 'status-dot--emerald' : 'status-dot--red'}`;
    if (cfBadge) {
      cfBadge.textContent = cfRunning ? 'Terhubung' : 'Berhenti';
      cfBadge.className = `badge ${cfRunning ? 'badge--emerald' : 'badge--red'}`;
    }
    setText('hosting-cf-status', data.cloudflared?.status || (cfRunning ? 'Running' : 'Stopped'));

    const tokenBadge = $('hosting-token-badge');
    if (tokenBadge) {
      tokenBadge.textContent = tokenConfigured ? 'Token Terkonfigurasi' : 'Token Belum Diatur';
      tokenBadge.className = `badge ${tokenConfigured ? 'badge--emerald' : 'badge--amber'}`;
    }

    const isActive = caddyRunning || cfRunning;
    const toggleBtn = $('btn-hosting-toggle');
    if (toggleBtn) {
      toggleBtn.textContent = isActive ? 'Hentikan Hosting' : 'Aktifkan Hosting';
      toggleBtn.className = isActive ? 'btn btn--xs btn--danger' : 'btn btn--xs';
      toggleBtn.dataset.running = isActive ? 'true' : 'false';
    }

    setText('hosting-caddyfile-path', data.caddyfile_path || 'ubuntu/caddy/Caddyfile');

    const incomingContent = typeof data.caddyfile === 'string' ? data.caddyfile : '';
    state.caddyfileOriginal = incomingContent;
    const editor = $('input-caddyfile');
    if (editor && (forceEditorSync || !state.caddyfileDirty)) {
      editor.value = incomingContent;
      state.caddyfileDirty = false;
    }

    // Static sites table
    const sites = Array.isArray(data.sites) ? data.sites : [];
    setText('hosting-sites-badge', `${sites.length} situs`);
    const tbody = $('hosting-sites-tbody');
    if (!tbody) return;
    tbody.innerHTML = '';

    if (sites.length === 0) {
      tbody.innerHTML = '<tr><td colspan="3" class="table-empty">Belum ada situs statis di ubuntu/sites/. Klik “+ Tambah Website” atau unggah berkas HTML di tab Berkas.</td></tr>';
      return;
    }

    sites.forEach((site) => {
      const tr = document.createElement('tr');

      const tdName = document.createElement('td');
      tdName.className = 'cell-primary mono';
      tdName.textContent = site.name || '--';

      const tdCount = document.createElement('td');
      tdCount.setAttribute('data-label', 'File');
      tdCount.className = 'mono';
      tdCount.textContent = `${Number(site.files_count ?? 0)} file`;

      const tdPath = document.createElement('td');
      tdPath.setAttribute('data-label', 'Jalur');
      tdPath.className = 'mono';
      tdPath.textContent = `/srv/sites/${site.name || ''}`;

      tr.appendChild(tdName);
      tr.appendChild(tdCount);
      tr.appendChild(tdPath);
      tbody.appendChild(tr);
    });
  }

  async function fetchHostingStatus(forceEditorSync = false) {
    try {
      const data = await apiRequest('/api/hosting/status');
      renderHostingStatus(data, forceEditorSync);
    } catch (err) {
      showToast(err.message || 'Gagal memuat status hosting.', 'error');
    }
  }

  async function handleToggleHosting() {
    const btn = $('btn-hosting-toggle');
    if (!btn) return;
    const currentlyRunning = btn.dataset.running === 'true';
    const nextEnabled = !currentlyRunning;
    const origText = btn.textContent;
    btn.disabled = true;
    btn.textContent = 'Memproses…';

    try {
      const res = await apiRequest('/api/hosting/toggle', {
        method: 'POST',
        body: { enabled: nextEnabled },
      });
      if (res?.status) {
        renderHostingStatus(res.status, false);
      } else {
        await fetchHostingStatus(false);
      }
      showToast(
        nextEnabled ? 'Layanan Hosting (Caddy & Cloudflared) diaktifkan.' : 'Layanan Hosting dihentikan.',
        res?.ok === false ? 'warning' : 'success'
      );
    } catch (err) {
      showToast(err.message || 'Gagal mengubah status layanan hosting.', 'error');
      btn.textContent = origText;
    } finally {
      btn.disabled = false;
    }
  }

  async function handleReloadCaddy() {
    const btn = $('btn-hosting-reload');
    const origText = btn ? btn.textContent : '';
    if (btn) {
      btn.disabled = true;
      btn.textContent = 'Me-reload…';
    }

    try {
      const res = await apiRequest('/api/hosting/reload', { method: 'POST' });
      showToast(
        res?.ok === false ? (res.output || 'Reload Caddy selesai dengan peringatan.') : 'Konfigurasi Caddy berhasil di-reload.',
        res?.ok === false ? 'warning' : 'success'
      );
      await fetchHostingStatus(false);
      fetchHostingAnalytics(true);
    } catch (err) {
      showToast(err.message || 'Gagal me-reload Caddy.', 'error');
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.textContent = origText;
      }
    }
  }

  async function handleSaveCaddyfile() {
    const editor = $('input-caddyfile');
    const errEl = $('hosting-caddyfile-error');
    const saveBtn = $('btn-save-caddyfile');
    if (errEl) errEl.hidden = true;

    const content = editor ? editor.value : '';
    if (!content.trim()) {
      const msg = 'Isi Caddyfile tidak boleh kosong.';
      showFormError(errEl, msg);
      showToast(msg, 'error');
      editor?.focus();
      return;
    }

    const origText = saveBtn ? saveBtn.textContent : '';
    if (saveBtn) {
      saveBtn.disabled = true;
      saveBtn.textContent = 'Menyimpan…';
    }

    try {
      const res = await apiRequest('/api/hosting/caddyfile', {
        method: 'POST',
        body: { content },
      });
      state.caddyfileOriginal = content;
      state.caddyfileDirty = false;
      showToast(
        res?.ok === false
          ? (res.output || 'Caddyfile disimpan dengan peringatan validasi.')
          : 'Caddyfile berhasil disimpan & Caddy di-reload.',
        res?.ok === false ? 'warning' : 'success'
      );
      await fetchHostingStatus(false);
      fetchHostingAnalytics(true);
    } catch (err) {
      const msg = err.message || 'Gagal menyimpan Caddyfile.';
      showFormError(errEl, msg);
      showToast(msg, 'error');
    } finally {
      if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.textContent = origText;
      }
    }
  }

  function handleResetCaddyfile() {
    const editor = $('input-caddyfile');
    const errEl = $('hosting-caddyfile-error');
    if (editor) editor.value = state.caddyfileOriginal;
    state.caddyfileDirty = false;
    if (errEl) errEl.hidden = true;
    showToast('Isi editor Caddyfile dikembalikan ke versi terakhir tersimpan.', 'info');
  }

  /* -- 1-Click Static Site Deploy Wizard (#modal-site-deploy) -- */
  function setSiteDeployFile(file) {
    state.siteDeploy.selectedFile = file || null;
    const dz = $('site-deploy-dropzone');
    const label = $('site-deploy-file-label');
    const meta = $('site-deploy-file-meta');
    if (file) {
      if (dz) dz.classList.add('has-file');
      if (label) label.textContent = file.name;
      if (meta) meta.textContent = `${formatBytes(file.size)} — siap di-deploy`;
    } else {
      if (dz) dz.classList.remove('has-file');
      if (label) label.textContent = 'Klik atau seret berkas .zip atau index.html';
      if (meta) meta.textContent = 'Mendukung build dist.zip atau halaman tunggal HTML';
    }
  }

  function openSiteDeployModal() {
    if ($('input-site-name')) $('input-site-name').value = '';
    if ($('input-site-hostname')) $('input-site-hostname').value = '';
    if ($('input-site-spa')) $('input-site-spa').checked = false;
    if ($('input-site-file')) $('input-site-file').value = '';
    setSiteDeployFile(null);
    const prog = $('site-deploy-progress');
    if (prog) prog.hidden = true;
    const errEl = $('site-deploy-error');
    if (errEl) errEl.hidden = true;
    openModalEl('modal-site-deploy', 'input-site-name');
  }

  function closeSiteDeployModal() {
    if (state.siteDeploy.xhr) {
      try {
        state.siteDeploy.xhr.abort();
      } catch (_) {
        // ignore
      }
      state.siteDeploy.xhr = null;
    }
    closeModalEl('modal-site-deploy');
  }

  function handleSiteDeploySubmit(event) {
    event.preventDefault();
    if (state.siteDeploy.xhr) return;

    const nameInput = $('input-site-name');
    const hostInput = $('input-site-hostname');
    const spaInput = $('input-site-spa');
    const fileInput = $('input-site-file');
    const errEl = $('site-deploy-error');
    const progBox = $('site-deploy-progress');
    const submitBtn = $('btn-submit-site-deploy');
    if (errEl) errEl.hidden = true;

    const siteName = (nameInput?.value || '').trim().toLowerCase();
    const hostname = (hostInput?.value || '').trim();
    const spaEnabled = Boolean(spaInput?.checked);
    const file = state.siteDeploy.selectedFile || (fileInput?.files && fileInput.files[0]) || null;

    if (!siteName || !/^[a-z0-9-]+$/.test(siteName)) {
      showFormError(errEl, 'Nama folder / slug hanya boleh huruf kecil, angka, dan tanda hubung (a-z, 0-9, -).');
      nameInput?.focus();
      return;
    }
    if (!file) {
      showFormError(errEl, 'Pilih berkas .zip atau index.html terlebih dahulu.');
      $('site-deploy-dropzone')?.focus();
      return;
    }
    const lowerName = String(file.name || '').toLowerCase();
    if (!lowerName.endsWith('.zip') && !lowerName.endsWith('.html') && !lowerName.endsWith('.htm')) {
      showFormError(errEl, 'Format berkas harus .zip atau .html.');
      return;
    }

    const formData = new FormData();
    formData.append('name', siteName);
    formData.append('hostname', hostname);
    formData.append('spa', spaEnabled ? 'true' : 'false');
    formData.append('file', file, file.name);

    const origText = submitBtn ? submitBtn.textContent : '';
    if (submitBtn) {
      submitBtn.disabled = true;
      submitBtn.textContent = 'Men-deploy…';
    }
    if (progBox) progBox.hidden = false;
    setText('site-deploy-progress-text', `Mengunggah ${file.name}…`);
    setText('site-deploy-progress-pct', '0%');
    setProgressBar('site-deploy-progress-bar', 0, '');

    const xhr = new XMLHttpRequest();
    state.siteDeploy.xhr = xhr;
    xhr.open('POST', '/api/hosting/sites/deploy', true);
    xhr.withCredentials = true;
    xhr.setRequestHeader('Accept', 'application/json');

    xhr.upload.addEventListener('progress', (ev) => {
      const denom = ev.lengthComputable && ev.total > 0 ? ev.total : Number(file.size) || 0;
      const pct = denom > 0 ? Math.min(100, Math.round((ev.loaded / denom) * 100)) : 0;
      setText('site-deploy-progress-pct', `${pct}%`);
      setProgressBar('site-deploy-progress-bar', pct, pct >= 100 ? 'progress-fill--emerald' : '');
      if (pct >= 100) {
        setText('site-deploy-progress-text', 'Mengekstrak berkas & memperbarui Caddy…');
      }
    });

    const resetBtn = () => {
      state.siteDeploy.xhr = null;
      if (submitBtn) {
        submitBtn.disabled = false;
        submitBtn.textContent = origText;
      }
    };

    xhr.addEventListener('load', () => {
      let data = null;
      try {
        data = xhr.responseText ? JSON.parse(xhr.responseText) : null;
      } catch (_) {
        data = xhr.responseText ? { detail: xhr.responseText } : null;
      }
      resetBtn();

      if (xhr.status === 401) {
        state.authenticated = false;
        state.authRequired = true;
        closeSiteDeployModal();
        openLoginModal();
        showToast(extractErrorMessage(data, 'Sesi autentikasi diperlukan.'), 'error');
        return;
      }

      if (xhr.status >= 200 && xhr.status < 300) {
        closeSiteDeployModal();
        fetchHostingStatus(true);
        fetchHostingAnalytics(true);
        showToast(
          data?.message || `Website “${siteName}” berhasil di-deploy!`,
          'success'
        );

        const lines = [];
        lines.push(`Website: ${data?.name || siteName}`);
        if (data?.site_path || data?.container_path) {
          lines.push(`Jalur Container: ${data.container_path || `/srv/sites/${siteName}`}`);
        }
        if (data?.files_count !== undefined) {
          lines.push(`Jumlah Berkas: ${data.files_count}`);
        }
        if (data?.hostname) {
          lines.push(`Domain Publik: ${data.hostname}`);
        }
        if (data?.caddy_reloaded !== undefined) {
          lines.push(`Caddy Reload: ${data.caddy_reloaded ? 'Berhasil' : 'Perlu cek manual'}`);
        }
        if (data?.cloudflare_hint) {
          lines.push('');
          lines.push('Panduan Rute Cloudflare Tunnel:');
          lines.push(String(data.cloudflare_hint));
        }
        if (data?.output) {
          lines.push('');
          lines.push(String(data.output));
        }

        openOutputModal(
          `Website Berhasil Di-deploy: ${siteName}`,
          `${hostname || `/srv/sites/${siteName}`} — ${nowTimeLabel()}`,
          lines.join('\n')
        );
      } else {
        const msg = extractErrorMessage(data, `Gagal men-deploy website (HTTP ${xhr.status}).`);
        showFormError(errEl, msg);
        showToast(msg, 'error');
      }
    });

    xhr.addEventListener('error', () => {
      resetBtn();
      const msg = 'Koneksi terputus saat mengunggah website.';
      showFormError(errEl, msg);
      showToast(msg, 'error');
    });

    xhr.addEventListener('abort', () => {
      resetBtn();
    });

    xhr.send(formData);
  }

  /* ------------------------------------------------------------------------
     Website Visitor Analytics (#panel-hosting-analytics) — Pure DOM & SVG
     ------------------------------------------------------------------------ */
  function createSvgNode(tag, attrs = {}, text = null) {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, String(v)));
    if (text !== null) node.textContent = String(text);
    return node;
  }

  function computeAnalyticsNiceMax(maxVal) {
    if (!Number.isFinite(maxVal) || maxVal <= 0) return 4;
    const raw = maxVal * 1.12;
    const mag = Math.pow(10, Math.floor(Math.log10(raw)));
    const norm = raw / mag;
    let nice;
    if (norm <= 1.2) nice = 1.2;
    else if (norm <= 1.6) nice = 1.6;
    else if (norm <= 2) nice = 2;
    else if (norm <= 2.4) nice = 2.4;
    else if (norm <= 3) nice = 3;
    else if (norm <= 4) nice = 4;
    else if (norm <= 5) nice = 5;
    else if (norm <= 6) nice = 6;
    else if (norm <= 8) nice = 8;
    else nice = 10;
    let top = Math.ceil(nice * mag);
    if (top < 4) top = 4;
    if (top % 2 !== 0) top += 1;
    return top;
  }

  function formatAnalyticsAxisVal(n) {
    const v = Math.round(Number(n) || 0);
    if (v >= 1000000) return `${NUM_1_FMT.format(v / 1000000)}M`;
    if (v >= 10000) return `${Math.round(v / 1000)}k`;
    if (v >= 1000) return `${NUM_1_FMT.format(v / 1000)}k`;
    return String(v);
  }

  function syncAnalyticsToolbarUI() {
    ['24h', '7d', '30d'].forEach((r) => {
      const btn = $(`btn-analytics-${r}`);
      if (btn) {
        const selected = state.analytics.range === r;
        btn.classList.toggle('is-selected', selected);
        btn.setAttribute('aria-pressed', selected ? 'true' : 'false');
      }
    });

    const botsBtn = $('btn-analytics-bots');
    if (botsBtn) {
      botsBtn.setAttribute('aria-pressed', state.analytics.includeBots ? 'true' : 'false');
    }
  }

  function syncAnalyticsHostOptions(hosts, selectedHost) {
    const sel = $('select-analytics-host');
    if (!sel) return;

    const currentTarget = String(selectedHost || state.analytics.host || 'all').trim() || 'all';
    const seen = new Set(['all']);
    const domains = [];

    if (Array.isArray(hosts)) {
      hosts.forEach((h) => {
        const clean = String(h || '').trim();
        if (clean && !seen.has(clean)) {
          seen.add(clean);
          domains.push(clean);
        }
      });
    }
    if (currentTarget !== 'all' && !seen.has(currentTarget)) {
      seen.add(currentTarget);
      domains.push(currentTarget);
    }

    sel.textContent = '';
    const allOpt = document.createElement('option');
    allOpt.value = 'all';
    allOpt.textContent = 'Semua Website';
    sel.appendChild(allOpt);

    domains.forEach((domain) => {
      const opt = document.createElement('option');
      opt.value = domain;
      opt.textContent = domain;
      sel.appendChild(opt);
    });

    sel.value = seen.has(currentTarget) ? currentTarget : 'all';
    state.analytics.host = sel.value;
  }

  function renderAnalyticsChart(data) {
    const container = $('analytics-chart-svg');
    if (!container) return;

    const rangeKey = data?.range || state.analytics.range;
    const rangeLabel =
      rangeKey === '24h'
        ? '24 jam terakhir'
        : rangeKey === '30d'
          ? '30 hari terakhir'
          : '7 hari terakhir';

    const rawSeries = Array.isArray(data?.series) ? data.series : [];
    const series = rawSeries.map((pt) => ({
      ts: pt?.ts || '',
      label: String(pt?.label || '').trim() || (pt?.ts ? (rangeKey === '24h' ? formatShortTime(pt.ts) : formatShortDate(pt.ts)) : ''),
      views: Math.max(0, Number(pt?.views) || 0),
      unique_visitors: Math.max(0, Number(pt?.unique_visitors) || 0),
      bots: Math.max(0, Number(pt?.bots) || 0),
    }));

    setText(
      'analytics-chart-meta',
      series.length > 0 ? `${series.length} interval · ${rangeLabel}` : rangeLabel
    );

    container.textContent = '';

    if (series.length === 0) {
      container.classList.remove('is-interactive');
      container._chartState = null;
      container._chartRefs = null;
      const empty = document.createElement('div');
      empty.className = 'chart-empty';
      empty.textContent =
        data?.logging_enabled === false
          ? 'Aktifkan pelacakan pengunjung untuk mulai merekam grafik trafik.'
          : 'Belum ada data kunjungan pada rentang waktu ini.';
      container.appendChild(empty);
      return;
    }

    const maxVal = series.reduce(
      (acc, p) => Math.max(acc, p.views, p.unique_visitors),
      0
    );
    const yMax = computeAnalyticsNiceMax(maxVal);
    const yMid = yMax / 2;

    const width = 640;
    const height = 164;
    const padLeft = 44;
    const padRight = 14;
    const padTop = 14;
    const padBottom = 26;
    const plotW = width - padLeft - padRight;
    const plotH = height - padTop - padBottom;
    const yBottom = padTop + plotH;

    const mapY = (v) => {
      const norm = yMax > 0 ? v / yMax : 0;
      return padTop + plotH * (1 - Math.max(0, Math.min(1, norm)));
    };

    const viewsCoords = [];
    const uniqueCoords = [];
    if (series.length === 1) {
      const yV = mapY(series[0].views);
      const yU = mapY(series[0].unique_visitors);
      viewsCoords.push([padLeft, yV], [padLeft + plotW, yV]);
      uniqueCoords.push([padLeft, yU], [padLeft + plotW, yU]);
    } else {
      const denom = series.length - 1;
      for (let i = 0; i < series.length; i += 1) {
        const x = padLeft + (plotW * i) / denom;
        viewsCoords.push([x, mapY(series[i].views)]);
        uniqueCoords.push([x, mapY(series[i].unique_visitors)]);
      }
    }

    const buildLinePath = (coords) =>
      coords
        .map(([x, y], idx) => `${idx === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`)
        .join(' ');

    const viewsLinePath = buildLinePath(viewsCoords);
    const uniqueLinePath = buildLinePath(uniqueCoords);
    const firstX = viewsCoords[0][0].toFixed(1);
    const lastX =
      series.length === 1
        ? (padLeft + plotW / 2).toFixed(1)
        : viewsCoords[viewsCoords.length - 1][0].toFixed(1);
    const lastViewsY = viewsCoords[viewsCoords.length - 1][1].toFixed(1);
    const lastUniqueY = uniqueCoords[uniqueCoords.length - 1][1].toFixed(1);
    const areaRightX = viewsCoords[viewsCoords.length - 1][0].toFixed(1);
    const viewsAreaPath = `${viewsLinePath} L${areaRightX},${yBottom.toFixed(1)} L${firstX},${yBottom.toFixed(1)} Z`;

    const viewsColor = readCssVar('--chart-temp', '#F59E0B');
    const uniqueColor = readCssVar('--chart-ram', '#4ADE80');
    const botColor = readCssVar('--chart-cpu', '#67E8F9');
    const gridStroke = readCssVar('--chart-grid', 'rgba(232,236,230,0.10)');
    const gridMidStroke = readCssVar('--chart-grid-mid', 'rgba(232,236,230,0.07)');
    const axisFill = readCssVar('--chart-axis', '#8E988A');
    const dotStroke = readCssVar('--chart-dot-stroke', '#121412');
    const crosshairStroke = readCssVar('--chart-crosshair', 'rgba(232,236,230,0.42)');

    const svg = createSvgNode('svg', {
      class: 'chart-svg',
      viewBox: `0 0 ${width} ${height}`,
      'aria-hidden': 'true',
    });

    const defs = createSvgNode('defs');
    const grad = createSvgNode('linearGradient', {
      id: 'grad-analytics-views',
      x1: '0',
      y1: '0',
      x2: '0',
      y2: '1',
    });
    grad.appendChild(createSvgNode('stop', { offset: '0%', 'stop-color': viewsColor, 'stop-opacity': '0.24' }));
    grad.appendChild(createSvgNode('stop', { offset: '100%', 'stop-color': viewsColor, 'stop-opacity': '0.01' }));
    defs.appendChild(grad);
    svg.appendChild(defs);

    const yMidPx = (padTop + plotH / 2).toFixed(1);
    svg.appendChild(createSvgNode('line', { x1: padLeft, y1: padTop, x2: padLeft + plotW, y2: padTop, stroke: gridStroke, 'stroke-width': '1' }));
    svg.appendChild(createSvgNode('line', { x1: padLeft, y1: yMidPx, x2: padLeft + plotW, y2: yMidPx, stroke: gridMidStroke, 'stroke-dasharray': '2 3', 'stroke-width': '1' }));
    svg.appendChild(createSvgNode('line', { x1: padLeft, y1: yBottom, x2: padLeft + plotW, y2: yBottom, stroke: gridStroke, 'stroke-width': '1' }));

    svg.appendChild(createSvgNode('text', { x: padLeft - 6, y: padTop + 3, 'text-anchor': 'end', 'font-family': 'var(--font-mono)', 'font-size': '10', fill: axisFill }, formatAnalyticsAxisVal(yMax)));
    svg.appendChild(createSvgNode('text', { x: padLeft - 6, y: (padTop + plotH / 2 + 3).toFixed(1), 'text-anchor': 'end', 'font-family': 'var(--font-mono)', 'font-size': '10', fill: axisFill }, formatAnalyticsAxisVal(yMid)));
    svg.appendChild(createSvgNode('text', { x: padLeft - 6, y: yBottom + 3, 'text-anchor': 'end', 'font-family': 'var(--font-mono)', 'font-size': '10', fill: axisFill }, '0'));

    // X-axis tick labels (up to 5 evenly spaced ticks, zero overlap)
    const tickSet = new Set();
    if (series.length === 1) {
      tickSet.add(0);
    } else if (series.length <= 5) {
      for (let i = 0; i < series.length; i += 1) tickSet.add(i);
    } else {
      const last = series.length - 1;
      [0, Math.round(last * 0.25), Math.round(last * 0.5), Math.round(last * 0.75), last].forEach((i) => tickSet.add(i));
    }

    const tickIndices = Array.from(tickSet).sort((a, b) => a - b);
    tickIndices.forEach((idx) => {
      const x =
        series.length === 1
          ? padLeft + plotW / 2
          : viewsCoords[idx][0];
      const anchor =
        series.length === 1
          ? 'middle'
          : idx === 0
            ? 'start'
            : idx === series.length - 1
              ? 'end'
              : 'middle';
      svg.appendChild(
        createSvgNode(
          'text',
          {
            x: x.toFixed(1),
            y: height - 5,
            'text-anchor': anchor,
            'font-family': 'var(--font-mono)',
            'font-size': '10',
            fill: axisFill,
          },
          series[idx].label
        )
      );
    });

    svg.appendChild(createSvgNode('path', { d: viewsAreaPath, fill: 'url(#grad-analytics-views)' }));
    svg.appendChild(createSvgNode('path', {
      d: uniqueLinePath,
      fill: 'none',
      stroke: uniqueColor,
      'stroke-width': '1.6',
      'stroke-opacity': '0.92',
      'stroke-linecap': 'square',
      'stroke-linejoin': 'miter',
    }));
    svg.appendChild(createSvgNode('path', {
      d: viewsLinePath,
      fill: 'none',
      stroke: viewsColor,
      'stroke-width': '2',
      'stroke-linecap': 'square',
      'stroke-linejoin': 'miter',
    }));

    const endDotSecondary = createSvgNode('circle', {
      class: 'chart-end-dot-secondary',
      cx: lastX,
      cy: lastUniqueY,
      r: '2.8',
      fill: uniqueColor,
      stroke: dotStroke,
      'stroke-width': '1.4',
    });
    const endDot = createSvgNode('circle', {
      class: 'chart-end-dot',
      cx: lastX,
      cy: lastViewsY,
      r: '3.4',
      fill: viewsColor,
      stroke: dotStroke,
      'stroke-width': '1.6',
    });
    svg.appendChild(endDotSecondary);
    svg.appendChild(endDot);

    const hoverLayer = createSvgNode('g', { class: 'chart-hover-layer', display: 'none' });
    const crosshair = createSvgNode('line', {
      class: 'chart-crosshair',
      x1: lastX,
      y1: lastViewsY,
      x2: lastX,
      y2: yBottom.toFixed(1),
      stroke: crosshairStroke,
      'stroke-width': '1.15',
      'stroke-dasharray': '3 3',
    });
    const halo = createSvgNode('circle', {
      class: 'chart-active-halo',
      cx: lastX,
      cy: lastViewsY,
      r: '7.2',
      fill: viewsColor,
      'fill-opacity': '0.22',
    });
    const activeDotSecondary = createSvgNode('circle', {
      class: 'chart-active-dot-secondary',
      cx: lastX,
      cy: lastUniqueY,
      r: '3.2',
      fill: uniqueColor,
      stroke: dotStroke,
      'stroke-width': '1.6',
    });
    const activeDot = createSvgNode('circle', {
      class: 'chart-active-dot',
      cx: lastX,
      cy: lastViewsY,
      r: '4',
      fill: viewsColor,
      stroke: dotStroke,
      'stroke-width': '1.8',
    });
    hoverLayer.appendChild(crosshair);
    hoverLayer.appendChild(halo);
    hoverLayer.appendChild(activeDotSecondary);
    hoverLayer.appendChild(activeDot);
    svg.appendChild(hoverLayer);

    container.appendChild(svg);
    container.classList.add('is-interactive');

    // Build smart-flipping floating tooltip using pure safe DOM nodes
    const tooltip = document.createElement('div');
    tooltip.className = 'chart-tooltip chart-tooltip--analytics';
    tooltip.setAttribute('aria-hidden', 'true');

    const viewsRow = document.createElement('div');
    viewsRow.className = 'chart-tooltip-val';
    const viewsSwatch = document.createElement('span');
    viewsSwatch.className = 'chart-tooltip-swatch';
    viewsSwatch.style.backgroundColor = viewsColor;
    const viewsText = document.createElement('span');
    viewsRow.appendChild(viewsSwatch);
    viewsRow.appendChild(viewsText);

    const uniqueRow = document.createElement('div');
    uniqueRow.className = 'chart-tooltip-sub';
    const uniqueSwatch = document.createElement('span');
    uniqueSwatch.className = 'chart-tooltip-swatch';
    uniqueSwatch.style.backgroundColor = uniqueColor;
    const uniqueText = document.createElement('span');
    uniqueRow.appendChild(uniqueSwatch);
    uniqueRow.appendChild(uniqueText);

    const botsRow = document.createElement('div');
    botsRow.className = 'chart-tooltip-sub';
    botsRow.hidden = true;
    const botsSwatch = document.createElement('span');
    botsSwatch.className = 'chart-tooltip-swatch';
    botsSwatch.style.backgroundColor = botColor;
    const botsText = document.createElement('span');
    botsRow.appendChild(botsSwatch);
    botsRow.appendChild(botsText);

    const timeRow = document.createElement('div');
    timeRow.className = 'chart-tooltip-time';

    tooltip.appendChild(viewsRow);
    tooltip.appendChild(uniqueRow);
    tooltip.appendChild(botsRow);
    tooltip.appendChild(timeRow);
    container.appendChild(tooltip);

    container._chartPinned = false;
    container._chartState = {
      mode: 'analytics',
      series,
      viewsCoords,
      uniqueCoords,
      width,
      height,
      padLeft,
      plotW,
      yBottom,
    };
    container._chartRefs = {
      svg,
      endDot,
      endDotSecondary,
      hoverLayer,
      crosshair,
      halo,
      activeDot,
      activeDotSecondary,
      tooltip,
      tooltipViewsText: viewsText,
      tooltipUniqueText: uniqueText,
      tooltipBotsRow: botsRow,
      tooltipBotsText: botsText,
      tooltipTime: timeRow,
    };

    bindChartInteractions(container);
  }

  function buildAnalyticsBarRow({ label, labelMono = false, badgeText = '', badgeClass = '', ccCode = '', countText = '0', subText = '', percent = 0, barClass = '', titleText = '' }) {
    const item = document.createElement('div');
    item.className = 'analytics-bar-item';

    const row = document.createElement('div');
    row.className = 'analytics-bar-row';

    const left = document.createElement('div');
    left.className = 'analytics-bar-label-wrap';

    if (ccCode) {
      const cc = document.createElement('span');
      cc.className = 'analytics-cc-badge mono';
      cc.textContent = ccCode;
      left.appendChild(cc);
    }

    const labelEl = document.createElement('span');
    labelEl.className = `analytics-bar-label${labelMono ? ' mono' : ''}`;
    labelEl.textContent = label;
    if (titleText || label) labelEl.title = titleText || label;
    left.appendChild(labelEl);

    if (badgeText) {
      const badge = document.createElement('span');
      badge.className = badgeClass || 'badge analytics-host-tag mono';
      badge.textContent = badgeText;
      badge.title = badgeText;
      left.appendChild(badge);
    }

    const metrics = document.createElement('div');
    metrics.className = 'analytics-bar-metrics mono';

    const countEl = document.createElement('span');
    countEl.className = 'analytics-bar-count';
    countEl.textContent = countText;
    metrics.appendChild(countEl);

    if (subText) {
      const subEl = document.createElement('span');
      subEl.className = 'analytics-bar-sub';
      subEl.textContent = subText;
      metrics.appendChild(subEl);
    }

    row.appendChild(left);
    row.appendChild(metrics);

    const track = document.createElement('div');
    track.className = 'analytics-bar-track';
    track.setAttribute('aria-hidden', 'true');
    const fill = document.createElement('div');
    fill.className = `analytics-bar-fill${barClass ? ` ${barClass}` : ''}`;
    const pct = Math.max(0, Math.min(100, Number(percent) || 0));
    fill.style.width = `${pct > 0 ? Math.max(3, pct).toFixed(1) : '0'}%`;
    track.appendChild(fill);

    item.appendChild(row);
    item.appendChild(track);
    return item;
  }

  function renderAnalyticsTopPages(pages) {
    const list = $('analytics-pages-list');
    if (!list) return;
    list.textContent = '';

    const items = Array.isArray(pages) ? pages : [];
    if (items.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'analytics-list-empty';
      empty.textContent = 'Belum ada data halaman dikunjungi.';
      list.appendChild(empty);
      return;
    }

    const maxViews = Math.max(1, ...items.map((it) => Number(it?.views) || 0));
    const frag = document.createDocumentFragment();
    items.forEach((it) => {
      const pathStr = String(it?.path || '/');
      const hostStr = String(it?.host || '').trim();
      const views = Math.max(0, Number(it?.views) || 0);
      const unique = Math.max(0, Number(it?.unique_visitors) || 0);
      frag.appendChild(
        buildAnalyticsBarRow({
          label: pathStr,
          labelMono: true,
          badgeText: hostStr,
          countText: NUM_INT_FMT.format(views),
          subText: unique > 0 ? `(${NUM_INT_FMT.format(unique)} unik)` : '',
          percent: (views / maxViews) * 100,
          titleText: hostStr ? `${hostStr}${pathStr}` : pathStr,
        })
      );
    });
    list.appendChild(frag);
  }

  function renderAnalyticsTopCountries(countries) {
    const list = $('analytics-countries-list');
    if (!list) return;
    list.textContent = '';

    const items = Array.isArray(countries) ? countries : [];
    if (items.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'analytics-list-empty';
      empty.textContent = 'Belum ada data negara pengunjung.';
      list.appendChild(empty);
      return;
    }

    const maxViews = Math.max(1, ...items.map((it) => Number(it?.views) || 0));
    const frag = document.createDocumentFragment();
    items.forEach((it) => {
      const rawCode = String(it?.code || '').trim().toUpperCase();
      const cc = rawCode && rawCode !== 'XX' && rawCode !== '??' ? rawCode.slice(0, 2) : '--';
      const name = String(it?.name || '').trim() || (cc !== '--' ? cc : 'Tidak Diketahui');
      const views = Math.max(0, Number(it?.views) || 0);
      const unique = Math.max(0, Number(it?.unique_visitors) || 0);
      frag.appendChild(
        buildAnalyticsBarRow({
          ccCode: cc,
          label: name,
          countText: NUM_INT_FMT.format(views),
          subText: unique > 0 ? `(${NUM_INT_FMT.format(unique)} unik)` : '',
          percent: (views / maxViews) * 100,
          barClass: 'analytics-bar-fill--emerald',
          titleText: `${name} (${cc})`,
        })
      );
    });
    list.appendChild(frag);
  }

  function renderAnalyticsDevicesAndBrowsers(devices, browsers) {
    const container = $('analytics-devices-list');
    if (!container) return;
    container.textContent = '';

    const devItems = Array.isArray(devices) ? devices : [];
    const brItems = Array.isArray(browsers) ? browsers : [];

    if (devItems.length === 0 && brItems.length === 0) {
      container.classList.add('analytics-devices-split--empty');
      const empty = document.createElement('div');
      empty.className = 'analytics-list-empty';
      empty.textContent = 'Belum ada data perangkat atau browser.';
      container.appendChild(empty);
      return;
    }

    container.classList.remove('analytics-devices-split--empty');

    const buildSubCol = (title, items, barClass) => {
      const col = document.createElement('div');
      col.className = 'analytics-subcol';
      const heading = document.createElement('div');
      heading.className = 'analytics-subcol-title mono';
      heading.textContent = title;
      col.appendChild(heading);

      if (items.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'analytics-list-empty';
        empty.textContent = 'Belum ada data.';
        col.appendChild(empty);
        return col;
      }

      const total = Math.max(
        1,
        items.reduce((acc, it) => acc + Math.max(0, Number(it?.views) || 0), 0)
      );
      items.forEach((it) => {
        const label = String(it?.label || 'Lainnya');
        const views = Math.max(0, Number(it?.views) || 0);
        const rawPct = Number(it?.percent);
        const pct = Number.isFinite(rawPct) ? rawPct : (views / total) * 100;
        col.appendChild(
          buildAnalyticsBarRow({
            label,
            countText: `${NUM_1_FMT.format(pct)}%`,
            subText: NUM_INT_FMT.format(views),
            percent: pct,
            barClass,
            titleText: `${label}: ${NUM_INT_FMT.format(views)} (${NUM_1_FMT.format(pct)}%)`,
          })
        );
      });
      return col;
    };

    container.appendChild(buildSubCol('Perangkat', devItems, ''));
    container.appendChild(buildSubCol('Browser', brItems, 'analytics-bar-fill--blue'));
  }

  function renderAnalyticsTopReferers(referers) {
    const list = $('analytics-referers-list');
    if (!list) return;
    list.textContent = '';

    const items = Array.isArray(referers) ? referers : [];
    if (items.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'analytics-list-empty';
      empty.textContent = 'Belum ada data sumber trafik.';
      list.appendChild(empty);
      return;
    }

    const maxViews = Math.max(1, ...items.map((it) => Number(it?.views) || 0));
    const frag = document.createDocumentFragment();
    items.forEach((it) => {
      const source = String(it?.source || '').trim() || 'Langsung (Direct)';
      const views = Math.max(0, Number(it?.views) || 0);
      frag.appendChild(
        buildAnalyticsBarRow({
          label: source,
          countText: NUM_INT_FMT.format(views),
          percent: (views / maxViews) * 100,
          barClass: 'analytics-bar-fill--blue',
          titleText: source,
        })
      );
    });
    list.appendChild(frag);
  }

  function resolveHttpStatusBadgeClass(status) {
    const code = Number(status) || 0;
    if (code >= 200 && code < 300) return 'badge--emerald';
    if (code >= 300 && code < 400) return 'badge--blue';
    if (code >= 400 && code < 500) return 'badge--amber';
    if (code >= 500) return 'badge--red';
    return '';
  }

  function renderAnalyticsVisitorsTable() {
    const tbody = $('analytics-visitors-tbody');
    if (!tbody) return;
    tbody.textContent = '';

    const all = Array.isArray(state.analytics.recentVisitors) ? state.analytics.recentVisitors : [];
    const q = (state.analytics.filterQuery || '').trim().toLowerCase();

    const visible = q
      ? all.filter((v) => {
          const hay = [
            v?.ip,
            v?.country_code,
            v?.country_name,
            v?.host,
            v?.path,
            v?.device,
            v?.os,
            v?.browser,
            v?.referer,
            v?.status,
            v?.user_agent,
            v?.is_bot ? 'bot crawler' : '',
          ]
            .map((part) => String(part ?? ''))
            .join(' ')
            .toLowerCase();
          return hay.includes(q);
        })
      : all;

    setText(
      'analytics-visitors-count',
      q
        ? `${NUM_INT_FMT.format(visible.length)} / ${NUM_INT_FMT.format(all.length)} kunjungan`
        : `${NUM_INT_FMT.format(all.length)} kunjungan`
    );

    if (visible.length === 0) {
      const tr = document.createElement('tr');
      const td = document.createElement('td');
      td.colSpan = 6;
      td.className = 'table-empty';
      td.textContent = q
        ? `Tidak ada pengunjung yang cocok dengan “${state.analytics.filterQuery.trim()}”.`
        : 'Belum ada log pengunjung tercatat.';
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    const frag = document.createDocumentFragment();
    visible.forEach((v) => {
      const tr = document.createElement('tr');

      // 1. Waktu
      const tdTime = document.createElement('td');
      tdTime.setAttribute('data-label', 'Waktu');
      tdTime.className = 'analytics-visitor-time mono';
      tdTime.textContent = formatChartTooltipTime(v?.ts);
      if (v?.ts) tdTime.title = formatTimestamp(v.ts);

      // 2. IP & Negara
      const tdIp = document.createElement('td');
      tdIp.setAttribute('data-label', 'IP & Negara');
      const ipWrap = document.createElement('div');
      ipWrap.className = 'analytics-visitor-ip-cell';

      const ipRow = document.createElement('div');
      ipRow.className = 'analytics-visitor-ip-row';
      const rawCc = String(v?.country_code || '').trim().toUpperCase();
      const cc = rawCc && rawCc !== 'XX' && rawCc !== '??' ? rawCc.slice(0, 2) : '--';
      const countryName = String(v?.country_name || '').trim() || (cc !== '--' ? cc : 'Tidak Diketahui');

      const ccBadge = document.createElement('span');
      ccBadge.className = 'analytics-cc-badge mono';
      ccBadge.textContent = cc;
      ccBadge.title = countryName;

      const ipSpan = document.createElement('span');
      ipSpan.className = 'analytics-visitor-ip mono';
      ipSpan.textContent = String(v?.ip || '--');

      ipRow.appendChild(ccBadge);
      ipRow.appendChild(ipSpan);
      ipWrap.appendChild(ipRow);

      const countryEl = document.createElement('span');
      countryEl.className = 'analytics-visitor-country';
      countryEl.textContent = countryName;
      ipWrap.appendChild(countryEl);
      tdIp.appendChild(ipWrap);

      // 3. Website & Halaman
      const tdPage = document.createElement('td');
      tdPage.setAttribute('data-label', 'Website & Halaman');
      const pageWrap = document.createElement('div');
      pageWrap.className = 'analytics-visitor-page';
      const pathStr = String(v?.path || '/');
      const hostStr = String(v?.host || '').trim();

      const pathEl = document.createElement('span');
      pathEl.className = 'analytics-visitor-path mono';
      pathEl.textContent = pathStr;
      pathEl.title = hostStr ? `${hostStr}${pathStr}` : pathStr;
      pageWrap.appendChild(pathEl);

      if (hostStr) {
        const hostEl = document.createElement('span');
        hostEl.className = 'analytics-visitor-host mono';
        hostEl.textContent = hostStr;
        hostEl.title = hostStr;
        pageWrap.appendChild(hostEl);
      }
      tdPage.appendChild(pageWrap);

      // 4. Perangkat & Browser
      const tdAgent = document.createElement('td');
      tdAgent.setAttribute('data-label', 'Perangkat & Browser');
      const agentWrap = document.createElement('div');
      agentWrap.className = 'analytics-visitor-agent';
      const agentParts = [v?.device, v?.os, v?.browser]
        .map((p) => String(p || '').trim())
        .filter(Boolean);
      const agentLabel = document.createElement('span');
      agentLabel.textContent = agentParts.length > 0 ? agentParts.join(' · ') : '--';
      if (v?.user_agent) agentLabel.title = String(v.user_agent);
      agentWrap.appendChild(agentLabel);

      if (v?.is_bot) {
        const botBadge = document.createElement('span');
        botBadge.className = 'badge badge--amber mono';
        botBadge.textContent = 'Bot';
        agentWrap.appendChild(botBadge);
      }
      tdAgent.appendChild(agentWrap);

      // 5. Sumber
      const tdRef = document.createElement('td');
      tdRef.setAttribute('data-label', 'Sumber');
      const refStr = String(v?.referer || '').trim() || 'Langsung (Direct)';
      const refSpan = document.createElement('span');
      refSpan.className = 'analytics-visitor-ref';
      refSpan.textContent = refStr;
      refSpan.title = refStr;
      tdRef.appendChild(refSpan);

      // 6. Status
      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const statusNum = Number(v?.status);
      const stBadge = document.createElement('span');
      const stClass = resolveHttpStatusBadgeClass(statusNum);
      stBadge.className = `badge mono${stClass ? ` ${stClass}` : ''}`;
      stBadge.textContent = Number.isFinite(statusNum) && statusNum > 0 ? String(statusNum) : '--';
      tdStatus.appendChild(stBadge);

      tr.appendChild(tdTime);
      tr.appendChild(tdIp);
      tr.appendChild(tdPage);
      tr.appendChild(tdAgent);
      tr.appendChild(tdRef);
      tr.appendChild(tdStatus);
      frag.appendChild(tr);
    });

    tbody.appendChild(frag);
  }

  function renderHostingAnalytics(data) {
    if (!data) return;
    state.analytics.data = data;
    state.analytics.recentVisitors = Array.isArray(data.recent_visitors) ? data.recent_visitors : [];

    const loggingEnabled = Boolean(data.logging_enabled);
    const badge = $('analytics-logging-badge');
    if (badge) {
      badge.textContent = loggingEnabled ? 'Pelacakan Aktif' : 'Belum Aktif';
      badge.className = `badge ${loggingEnabled ? 'badge--emerald' : 'badge--amber'}`;
    }

    const banner = $('analytics-enable-banner');
    if (banner) {
      banner.hidden = loggingEnabled;
    }
    if (data.log_path) {
      setText('analytics-log-path', String(data.log_path));
    }

    syncAnalyticsHostOptions(data.hosts, data.selected_host || state.analytics.host);
    syncAnalyticsToolbarUI();

    const s = data.summary || {};
    const pageViews = Math.max(0, Number(s.page_views) || 0);
    const totalRequests = Math.max(0, Number(s.total_requests) || 0);
    const uniqueVisitors = Math.max(0, Number(s.unique_visitors) || 0);
    const botViews = Math.max(0, Number(s.bot_views) || 0);
    const bandwidthBytes = Math.max(0, Number(s.bandwidth_bytes) || 0);
    const errorCount = Math.max(0, Number(s.error_4xx_5xx) || 0);

    setText('analytics-kpi-views', NUM_INT_FMT.format(pageViews));
    setText('analytics-kpi-requests', `${NUM_INT_FMT.format(totalRequests)} total req`);
    setText('analytics-kpi-unique', NUM_INT_FMT.format(uniqueVisitors));
    setText('analytics-kpi-bots', NUM_INT_FMT.format(botViews));
    setText('analytics-kpi-bw', formatBytes(bandwidthBytes));

    const errEl = $('analytics-kpi-errors');
    if (errEl) {
      errEl.textContent = `${NUM_INT_FMT.format(errorCount)} error 4xx/5xx`;
      errEl.className = `analytics-kpi-meta mono${
        errorCount >= 20 ? ' analytics-kpi-meta--danger' : errorCount > 0 ? ' analytics-kpi-meta--warn' : ''
      }`;
    }

    renderAnalyticsChart(data);
    renderAnalyticsTopPages(data.top_pages);
    renderAnalyticsTopCountries(data.top_countries);
    renderAnalyticsDevicesAndBrowsers(data.top_devices, data.top_browsers);
    renderAnalyticsTopReferers(data.top_referers);
    renderAnalyticsVisitorsTable();
  }

  async function fetchHostingAnalytics(silent = true) {
    if (state.authRequired && !state.authenticated) return;
    const seq = ++state.analytics.reqSeq;
    syncAnalyticsToolbarUI();

    const params = new URLSearchParams({
      range: state.analytics.range || '7d',
      host: state.analytics.host || 'all',
      include_bots: state.analytics.includeBots ? '1' : '0',
    });

    try {
      const data = await apiRequest(`/api/hosting/analytics?${params.toString()}`);
      if (seq !== state.analytics.reqSeq) return;
      renderHostingAnalytics(data);
    } catch (err) {
      if (seq !== state.analytics.reqSeq) return;
      if (!silent && (!state.authRequired || state.authenticated)) {
        showToast(err.message || 'Gagal memuat statistik pengunjung.', 'error');
      }
    }
  }

  async function handleEnableAnalytics() {
    const btn = $('btn-enable-analytics');
    const origText = btn ? btn.textContent : '';
    if (btn) {
      btn.disabled = true;
      btn.textContent = 'Mengaktifkan…';
    }

    try {
      const res = await apiRequest('/api/hosting/analytics/enable', {
        method: 'POST',
      });
      const ok = res?.ok !== false;
      showToast(
        ok
          ? 'Pelacakan pengunjung berhasil diaktifkan & Caddy di-reload.'
          : (res?.output || 'Pelacakan diaktifkan dengan peringatan.'),
        ok ? 'success' : 'warning'
      );
      await Promise.all([
        fetchHostingStatus(false),
        fetchHostingAnalytics(false),
      ]);
    } catch (err) {
      showToast(err.message || 'Gagal mengaktifkan pelacakan pengunjung.', 'error');
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.textContent = origText;
      }
    }
  }

  function confirmClearAnalytics() {
    openGenericConfirmModal({
      title: 'Reset Log Analitik Pengunjung',
      lead: 'Apakah Anda yakin ingin mengosongkan seluruh data log kunjungan website?',
      note: 'Seluruh statistik kunjungan, halaman terpopuler, negara, dan daftar pengunjung terbaru akan dihapus permanen.',
      confirmText: 'Ya, Reset Log',
      danger: true,
      onConfirm: async () => {
        const res = await apiRequest('/api/hosting/analytics/clear', {
          method: 'POST',
          body: { confirm: true },
        });
        showToast(res?.message || 'Log analitik pengunjung berhasil direset.', 'success');
        await fetchHostingAnalytics(false);
      },
    });
  }

  /* ------------------------------------------------------------------------
     Built-in File Manager View (#view-files)
     ------------------------------------------------------------------------ */
  function buildFileDownloadUrl(relPath, inline = false) {
    return `/api/files/download?path=${encodeURIComponent(relPath || '')}&inline=${inline ? 1 : 0}`;
  }

  function joinRelPath(dir, name) {
    const cleanDir = String(dir || '').replace(/^\/+|\/+$/g, '');
    const cleanName = String(name || '').replace(/^\/+|\/+$/g, '');
    return cleanDir ? `${cleanDir}/${cleanName}` : cleanName;
  }

  function parentRelPath(relPath) {
    const clean = String(relPath || '').replace(/^\/+|\/+$/g, '');
    if (!clean) return '';
    const idx = clean.lastIndexOf('/');
    return idx === -1 ? '' : clean.slice(0, idx);
  }

  function isValidEntryName(name) {
    if (!name || name === '.' || name === '..') return false;
    return !(/[\\/\0]/.test(name));
  }

  function currentDirDisplayLabel() {
    const f = state.files;
    if (!f.currentPath) return f.rootLabel || 'Home';
    return `${f.rootLabel || 'Home'}/${f.currentPath}`;
  }

  function createSvgElement(paths, viewBox = '0 0 24 24') {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', viewBox);
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.85');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');

    paths.forEach(([tag, attrs]) => {
      const node = document.createElementNS(ns, tag);
      Object.entries(attrs).forEach(([k, v]) => node.setAttribute(k, v));
      svg.appendChild(node);
    });
    return svg;
  }

  function createFileIconEl(entry) {
    const wrap = document.createElement('span');
    if (entry.is_dir) {
      wrap.className = 'file-icon file-icon--dir';
      wrap.appendChild(createSvgElement([
        ['path', { d: 'M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z' }],
      ]));
    } else if (entry.is_image) {
      wrap.className = 'file-icon file-icon--image';
      wrap.appendChild(createSvgElement([
        ['rect', { x: '3', y: '3', width: '18', height: '18', rx: '2', ry: '2' }],
        ['circle', { cx: '8.5', cy: '8.5', r: '1.5' }],
        ['polyline', { points: '21 15 16 10 5 21' }],
      ]));
    } else if (entry.is_text) {
      wrap.className = 'file-icon file-icon--text';
      wrap.appendChild(createSvgElement([
        ['path', { d: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z' }],
        ['polyline', { points: '14 2 14 8 20 8' }],
        ['line', { x1: '8', y1: '13', x2: '16', y2: '13' }],
        ['line', { x1: '8', y1: '17', x2: '13', y2: '17' }],
      ]));
    } else {
      wrap.className = 'file-icon';
      wrap.appendChild(createSvgElement([
        ['path', { d: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z' }],
        ['polyline', { points: '14 2 14 8 20 8' }],
      ]));
    }
    return wrap;
  }

  function triggerFileDownload(relPath, fileName) {
    const a = document.createElement('a');
    a.href = buildFileDownloadUrl(relPath, false);
    if (fileName) a.download = fileName;
    a.style.display = 'none';
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  }

  function getFilteredSortedEntries() {
    const f = state.files;
    const query = (f.searchQuery || '').trim().toLowerCase();
    const list = query
      ? f.entries.filter((e) => String(e.name || '').toLowerCase().includes(query))
      : f.entries.slice();

    const cmpName = (a, b) =>
      String(a.name || '').localeCompare(String(b.name || ''), 'id', {
        sensitivity: 'base',
        numeric: true,
      });

    list.sort((a, b) => {
      if (Boolean(a.is_dir) !== Boolean(b.is_dir)) {
        return a.is_dir ? -1 : 1;
      }
      switch (f.sortBy) {
        case 'name_desc':
          return cmpName(b, a);
        case 'size_desc':
          return (Number(b.size_bytes) || 0) - (Number(a.size_bytes) || 0) || cmpName(a, b);
        case 'size_asc':
          return (Number(a.size_bytes) || 0) - (Number(b.size_bytes) || 0) || cmpName(a, b);
        case 'modified_desc': {
          const ta = Date.parse(a.modified || '') || 0;
          const tb = Date.parse(b.modified || '') || 0;
          return tb - ta || cmpName(a, b);
        }
        case 'modified_asc': {
          const ta = Date.parse(a.modified || '') || 0;
          const tb = Date.parse(b.modified || '') || 0;
          return ta - tb || cmpName(a, b);
        }
        case 'name_asc':
        default:
          return cmpName(a, b);
      }
    });

    return list;
  }

  function renderFilesBreadcrumbs() {
    const nav = $('files-breadcrumbs');
    if (!nav) return;
    nav.textContent = '';

    const crumbs = Array.isArray(state.files.breadcrumbs) && state.files.breadcrumbs.length > 0
      ? state.files.breadcrumbs
      : [{ name: state.files.rootLabel || 'Home', path: '' }];

    crumbs.forEach((crumb, idx) => {
      if (idx > 0) {
        const sep = document.createElement('span');
        sep.className = 'files-crumb-sep';
        sep.setAttribute('aria-hidden', 'true');
        sep.textContent = '/';
        nav.appendChild(sep);
      }
      const btn = document.createElement('button');
      btn.type = 'button';
      const isLast = idx === crumbs.length - 1;
      btn.className = `files-crumb-btn${isLast ? ' is-current' : ''}`;
      btn.textContent = crumb.name || 'Home';
      btn.dataset.crumbPath = crumb.path || '';
      if (isLast) {
        btn.setAttribute('aria-current', 'page');
      } else {
        btn.addEventListener('click', () => fetchFiles(crumb.path || '', true));
      }
      nav.appendChild(btn);
    });

    const upBtn = $('btn-files-up');
    if (upBtn) {
      const hasParent = state.files.parent !== null && state.files.parent !== undefined;
      upBtn.disabled = !hasParent && !state.files.currentPath;
    }

    // Highlight active quick directory chip
    document.querySelectorAll('.files-chip[data-path]').forEach((chip) => {
      const chipPath = chip.dataset.path || '';
      const cur = state.files.currentPath || '';
      const active = chipPath === '' ? cur === '' : cur === chipPath || cur.startsWith(`${chipPath}/`);
      chip.classList.toggle('is-active', active);
    });

    setText('files-drop-target-label', currentDirDisplayLabel());
  }

  function isArchiveEntry(entry) {
    if (!entry || entry.is_dir) return false;
    const lower = String(entry.name || '').toLowerCase();
    return (
      lower.endsWith('.zip') ||
      lower.endsWith('.tar.gz') ||
      lower.endsWith('.tgz') ||
      lower.endsWith('.tar')
    );
  }

  function updateFilesSelectionUI() {
    const visible = getFilteredSortedEntries();
    const sel = state.files.selectedPaths;
    const count = sel.size;

    const zipBtn = $('btn-files-compress-selected');
    if (zipBtn) {
      zipBtn.hidden = count === 0;
      zipBtn.textContent = `Kompres ZIP (${count})`;
    }

    const delBtn = $('btn-files-delete-selected');
    if (delBtn) {
      delBtn.hidden = count === 0;
      delBtn.textContent = `Hapus Terpilih (${count})`;
    }

    const visibleSelectedCount = visible.filter((e) => sel.has(e.path)).length;
    const allChecked = visible.length > 0 && visibleSelectedCount === visible.length;
    const someChecked = visibleSelectedCount > 0 && visibleSelectedCount < visible.length;

    ['checkbox-files-all', 'checkbox-files-all-mobile'].forEach((id) => {
      const cb = $(id);
      if (cb) {
        cb.checked = allChecked;
        cb.indeterminate = someChecked;
        cb.disabled = visible.length === 0;
      }
    });

    const tbody = $('files-tbody');
    if (tbody) {
      tbody.querySelectorAll('tr[data-entry-path]').forEach((tr) => {
        const p = tr.dataset.entryPath;
        const checked = sel.has(p);
        tr.classList.toggle('is-selected', checked);
        const cb = tr.querySelector('input.files-row-check');
        if (cb) cb.checked = checked;
      });
    }
  }

  function renderFilesTable() {
    const tbody = $('files-tbody');
    if (!tbody) return;
    tbody.textContent = '';

    const visible = getFilteredSortedEntries();
    const f = state.files;

    setText(
      'files-stats-badge',
      `${f.totalDirs} folder, ${f.totalFiles} berkas (${formatBytes(f.totalSizeBytes)})`
    );
    setText('files-max-upload-hint', `Maks. unggah: ${f.maxUploadMb || 100}\u00A0MB`);

    if (visible.length === 0) {
      const tr = document.createElement('tr');
      tr.className = 'files-empty-row';
      const td = document.createElement('td');
      td.colSpan = 5;
      td.className = 'table-empty';
      td.textContent = f.searchQuery.trim()
        ? `Tidak ada berkas yang cocok dengan “${f.searchQuery.trim()}”.`
        : 'Folder ini kosong. Seret berkas atau folder ke sini, atau klik “Unggah”.';
      tr.appendChild(td);
      tbody.appendChild(tr);
      updateFilesSelectionUI();
      return;
    }

    visible.forEach((entry) => {
      const tr = document.createElement('tr');
      tr.dataset.entryPath = entry.path;
      if (f.selectedPaths.has(entry.path)) {
        tr.classList.add('is-selected');
      }

      // 1. Checkbox column
      const tdCheck = document.createElement('td');
      tdCheck.className = 'cell-check';
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.className = 'files-checkbox files-row-check';
      cb.checked = f.selectedPaths.has(entry.path);
      cb.setAttribute('aria-label', `Pilih ${entry.name}`);
      cb.addEventListener('change', () => {
        if (cb.checked) {
          f.selectedPaths.add(entry.path);
        } else {
          f.selectedPaths.delete(entry.path);
        }
        updateFilesSelectionUI();
      });
      tdCheck.appendChild(cb);

      // 2. Name & Icon column
      const tdName = document.createElement('td');
      tdName.className = 'cell-primary';
      const entryCell = document.createElement('div');
      entryCell.className = 'file-entry-cell';

      const nameBtn = document.createElement('button');
      nameBtn.type = 'button';
      nameBtn.className = 'file-entry-btn';
      nameBtn.appendChild(createFileIconEl(entry));

      const copy = document.createElement('span');
      copy.className = 'file-entry-copy';
      const nameSpan = document.createElement('span');
      nameSpan.className = 'file-entry-name mono';
      nameSpan.textContent = entry.name || '--';
      copy.appendChild(nameSpan);

      if (entry.permissions || entry.extension) {
        const meta = document.createElement('span');
        meta.className = 'file-entry-meta mono';
        const parts = [];
        if (entry.is_dir) parts.push('folder');
        else if (entry.extension) parts.push(`.${entry.extension}`);
        if (entry.permissions) parts.push(entry.permissions);
        meta.textContent = parts.join(' / ');
        copy.appendChild(meta);
      }

      nameBtn.appendChild(copy);
      nameBtn.addEventListener('click', () => {
        if (entry.is_dir) {
          fetchFiles(entry.path, true);
        } else if (entry.is_text || entry.is_image) {
          openFilePreviewModal(entry);
        } else {
          triggerFileDownload(entry.path, entry.name);
        }
      });

      entryCell.appendChild(nameBtn);
      tdName.appendChild(entryCell);

      // 3. Size column
      const tdSize = document.createElement('td');
      tdSize.className = 'mono cell-meta-size';
      tdSize.setAttribute('data-label', 'Ukuran');
      tdSize.textContent = entry.is_dir ? '—' : formatBytes(entry.size_bytes);

      // 4. Modified column
      const tdMod = document.createElement('td');
      tdMod.className = 'mono cell-meta-time';
      tdMod.setAttribute('data-label', 'Diubah');
      tdMod.textContent = formatTimestamp(entry.modified);

      // 5. Actions column
      const tdActions = document.createElement('td');
      tdActions.className = 'cell-actions';
      const actions = document.createElement('div');
      actions.className = 'svc-actions';

      if (entry.is_dir) {
        const openBtn = document.createElement('button');
        openBtn.type = 'button';
        openBtn.className = 'btn btn--xs';
        openBtn.textContent = 'Buka';
        openBtn.addEventListener('click', () => fetchFiles(entry.path, true));
        actions.appendChild(openBtn);

        const zipRowBtn = document.createElement('button');
        zipRowBtn.type = 'button';
        zipRowBtn.className = 'btn btn--xs';
        zipRowBtn.textContent = 'ZIP';
        zipRowBtn.addEventListener('click', () =>
          openFileCompressModal([entry.path], `${entry.name || 'folder'}.zip`)
        );
        actions.appendChild(zipRowBtn);
      } else {
        if (entry.is_text) {
          const editBtn = document.createElement('button');
          editBtn.type = 'button';
          editBtn.className = 'btn btn--xs btn--primary';
          editBtn.textContent = 'Edit';
          editBtn.addEventListener('click', () => openFilePreviewModal(entry));
          actions.appendChild(editBtn);
        } else if (entry.is_image) {
          const prevBtn = document.createElement('button');
          prevBtn.type = 'button';
          prevBtn.className = 'btn btn--xs btn--primary';
          prevBtn.textContent = 'Pratinjau';
          prevBtn.addEventListener('click', () => openFilePreviewModal(entry));
          actions.appendChild(prevBtn);
        } else if (isArchiveEntry(entry)) {
          const extractBtn = document.createElement('button');
          extractBtn.type = 'button';
          extractBtn.className = 'btn btn--xs btn--primary';
          extractBtn.textContent = 'Ekstrak';
          extractBtn.addEventListener('click', () => openFileExtractModal(entry));
          actions.appendChild(extractBtn);
        }

        const dlLink = document.createElement('a');
        dlLink.className = 'btn btn--xs';
        dlLink.href = buildFileDownloadUrl(entry.path, false);
        dlLink.download = entry.name || '';
        dlLink.textContent = 'Unduh';
        actions.appendChild(dlLink);
      }

      const renameBtn = document.createElement('button');
      renameBtn.type = 'button';
      renameBtn.className = 'btn btn--xs';
      renameBtn.textContent = 'Ubah Nama';
      renameBtn.addEventListener('click', () => openRenameModal(entry));
      actions.appendChild(renameBtn);

      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'btn btn--xs btn--danger';
      delBtn.textContent = 'Hapus';
      delBtn.addEventListener('click', () => openFileDeleteModal([entry.path]));
      actions.appendChild(delBtn);

      tdActions.appendChild(actions);

      tr.appendChild(tdCheck);
      tr.appendChild(tdName);
      tr.appendChild(tdSize);
      tr.appendChild(tdMod);
      tr.appendChild(tdActions);
      tbody.appendChild(tr);
    });

    updateFilesSelectionUI();
  }

  async function fetchFiles(relPath = state.files.currentPath, clearSearch = false) {
    if (state.authRequired && !state.authenticated) return;
    const targetPath = typeof relPath === 'string' ? relPath : '';
    state.files.loading = true;

    try {
      const data = await apiRequest(`/api/files/list?path=${encodeURIComponent(targetPath)}`);
      state.files.loaded = true;
      state.files.rootLabel = data.root_label || 'Home';
      state.files.currentPath = typeof data.path === 'string' ? data.path : targetPath;
      state.files.parent = data.parent !== undefined ? data.parent : null;
      state.files.breadcrumbs = Array.isArray(data.breadcrumbs) ? data.breadcrumbs : [];
      state.files.entries = Array.isArray(data.entries) ? data.entries : [];
      state.files.totalDirs = Number(data.total_dirs ?? 0);
      state.files.totalFiles = Number(data.total_files ?? 0);
      state.files.totalSizeBytes = Number(data.total_size_bytes ?? 0);
      state.files.maxUploadMb = Number(data.max_upload_mb ?? 100);
      state.files.selectedPaths.clear();

      if (clearSearch) {
        state.files.searchQuery = '';
        const searchEl = $('input-files-search');
        if (searchEl) searchEl.value = '';
      }

      renderFilesBreadcrumbs();
      renderFilesTable();
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar berkas.', 'error');
      if (!state.files.loaded) {
        const tbody = $('files-tbody');
        if (tbody) {
          tbody.textContent = '';
          const tr = document.createElement('tr');
          tr.className = 'files-empty-row';
          const td = document.createElement('td');
          td.colSpan = 5;
          td.className = 'table-empty';
          td.textContent = err.message || 'Gagal memuat daftar berkas.';
          tr.appendChild(td);
          tbody.appendChild(tr);
        }
      }
    } finally {
      state.files.loading = false;
    }
  }

  function handleSelectAllFiles(checked) {
    const visible = getFilteredSortedEntries();
    if (checked) {
      visible.forEach((e) => state.files.selectedPaths.add(e.path));
    } else {
      visible.forEach((e) => state.files.selectedPaths.delete(e.path));
    }
    updateFilesSelectionUI();
  }

  /* -- Drag & Drop (Recursive Folders) + Multi-File XHR Upload -- */
  function setFilesDropOverlay(visible) {
    const overlay = $('files-drop-overlay');
    const panel = $('files-dropzone');
    if (overlay) {
      overlay.hidden = !visible;
      overlay.setAttribute('aria-hidden', visible ? 'false' : 'true');
    }
    if (panel) {
      panel.classList.toggle('is-dragover', visible);
    }
  }

  function isAnyFileModalOpen() {
    return getOpenModals().length > 0;
  }

  function dataTransferHasFiles(dt) {
    if (!dt || !dt.types) return false;
    return Array.from(dt.types).includes('Files');
  }

  function readAllDirectoryEntries(dirReader) {
    return new Promise((resolve) => {
      const results = [];
      const readBatch = () => {
        dirReader.readEntries(
          (batch) => {
            if (!batch || batch.length === 0) {
              resolve(results);
            } else {
              results.push(...batch);
              readBatch();
            }
          },
          () => resolve(results)
        );
      };
      readBatch();
    });
  }

  async function traverseFileSystemEntry(entry, prefix = '') {
    if (!entry) return [];
    if (entry.isFile) {
      return new Promise((resolve) => {
        entry.file(
          (file) => {
            const rel = prefix ? `${prefix}/${file.name}` : file.name;
            resolve([{ file, relativePath: rel }]);
          },
          () => resolve([])
        );
      });
    }
    if (entry.isDirectory) {
      const dirPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
      const reader = entry.createReader();
      const children = await readAllDirectoryEntries(reader);
      const collected = [];
      for (const child of children) {
        const sub = await traverseFileSystemEntry(child, dirPrefix);
        collected.push(...sub);
      }
      return collected;
    }
    return [];
  }

  async function collectDroppedFiles(dataTransfer) {
    if (!dataTransfer) return [];
    const fallbackFiles = Array.from(dataTransfer.files || []).map((file) => ({
      file,
      relativePath: file.webkitRelativePath || file.name,
    }));

    const items = dataTransfer.items ? Array.from(dataTransfer.items) : [];
    const entries = [];
    for (const item of items) {
      if (item && typeof item.webkitGetAsEntry === 'function') {
        const entry = item.webkitGetAsEntry();
        if (entry) entries.push(entry);
      }
    }

    if (entries.length === 0) {
      return fallbackFiles;
    }

    const collected = [];
    for (const entry of entries) {
      const sub = await traverseFileSystemEntry(entry, '');
      collected.push(...sub);
    }
    return collected.length > 0 ? collected : fallbackFiles;
  }

  function hideUploadProgress() {
    const box = $('files-upload-progress');
    if (box) box.hidden = true;
    state.files.uploadXhr = null;
  }

  function uploadFiles(fileListOrItems) {
    const normalized = Array.from(fileListOrItems || [])
      .map((item) => {
        if (!item) return null;
        if (item.file && typeof item.file.name === 'string') {
          return {
            file: item.file,
            relativePath: item.relativePath || item.file.webkitRelativePath || item.file.name,
          };
        }
        if (typeof item.name === 'string') {
          return {
            file: item,
            relativePath: item.webkitRelativePath || item.name,
          };
        }
        return null;
      })
      .filter(Boolean);

    if (normalized.length === 0) return;

    if (state.files.uploadXhr) {
      showToast('Unggahan lain masih berlangsung. Tunggu selesai atau batalkan terlebih dahulu.', 'warning');
      return;
    }

    const targetDir = state.files.currentPath || '';
    const formData = new FormData();
    let totalBytes = 0;
    normalized.forEach(({ file, relativePath }) => {
      const safeRel = String(relativePath || file.name).replace(/^\/+/, '');
      formData.append('files', file, safeRel);
      totalBytes += Number(file.size) || 0;
    });

    const firstLabel = normalized[0].relativePath || normalized[0].file.name;
    const label =
      normalized.length === 1
        ? firstLabel
        : `${firstLabel} (+${normalized.length - 1} berkas lainnya)`;

    const progressBox = $('files-upload-progress');
    if (progressBox) progressBox.hidden = false;
    setText('files-upload-name', `Mengunggah: ${label}`);
    setText('files-upload-stats', `0 B / ${formatBytes(totalBytes)}`);
    setText('files-upload-pct', '0%');
    setProgressBar('files-upload-bar', 0, '');

    const xhr = new XMLHttpRequest();
    state.files.uploadXhr = xhr;
    const url = `/api/files/upload?path=${encodeURIComponent(targetDir)}&overwrite=true`;

    xhr.open('POST', url, true);
    xhr.withCredentials = true;
    xhr.setRequestHeader('Accept', 'application/json');

    xhr.upload.addEventListener('progress', (event) => {
      const denom = event.lengthComputable && event.total > 0 ? event.total : totalBytes;
      const pct = denom > 0 ? Math.min(100, Math.round((event.loaded / denom) * 100)) : 0;
      setText('files-upload-stats', `${formatBytes(event.loaded)} / ${formatBytes(denom)}`);
      setText('files-upload-pct', `${pct}%`);
      setProgressBar('files-upload-bar', pct, pct >= 100 ? 'progress-fill--emerald' : '');
    });

    xhr.addEventListener('load', () => {
      let data = null;
      try {
        data = xhr.responseText ? JSON.parse(xhr.responseText) : null;
      } catch (_) {
        data = xhr.responseText ? { detail: xhr.responseText } : null;
      }

      hideUploadProgress();

      if (xhr.status === 401) {
        state.authenticated = false;
        state.authRequired = true;
        openLoginModal();
        showToast(extractErrorMessage(data, 'Sesi autentikasi diperlukan.'), 'error');
        return;
      }

      if (xhr.status >= 200 && xhr.status < 300) {
        const uploadedCount = Array.isArray(data?.uploaded)
          ? data.uploaded.length
          : Number(data?.uploaded ?? normalized.length);
        showToast(
          data?.message || `${uploadedCount} berkas berhasil diunggah.`,
          'success'
        );
        fetchFiles(targetDir, false);
      } else {
        showToast(
          extractErrorMessage(data, `Gagal mengunggah berkas (HTTP ${xhr.status}).`),
          'error'
        );
      }
    });

    xhr.addEventListener('error', () => {
      hideUploadProgress();
      showToast('Koneksi terputus saat mengunggah berkas.', 'error');
    });

    xhr.addEventListener('abort', () => {
      hideUploadProgress();
      showToast('Unggahan berkas dibatalkan.', 'warning');
    });

    xhr.send(formData);
  }

  /* -- Modal: Kompres ZIP (#modal-file-compress) -- */
  function openFileCompressModal(paths, defaultArchiveName = 'arsip.zip') {
    const list = Array.isArray(paths) ? paths.filter(Boolean) : [];
    if (list.length === 0) return;

    state.files.compressPaths = list;
    setText('compress-dest-label', currentDirDisplayLabel());
    const ul = $('compress-source-list');
    if (ul) {
      ul.textContent = '';
      list.forEach((p) => {
        const li = document.createElement('li');
        li.textContent = p;
        ul.appendChild(li);
      });
    }

    const input = $('input-compress-name');
    const errEl = $('compress-error-msg');
    if (input) input.value = defaultArchiveName || 'arsip.zip';
    if (errEl) errEl.hidden = true;
    openModalEl('modal-file-compress', 'input-compress-name');
    if (input) {
      window.setTimeout(() => input.select(), 45);
    }
  }

  function closeFileCompressModal() {
    closeModalEl('modal-file-compress');
    state.files.compressPaths = [];
  }

  async function handleFileCompressSubmit(event) {
    event.preventDefault();
    const paths = state.files.compressPaths.slice();
    if (paths.length === 0) return;

    const input = $('input-compress-name');
    const errEl = $('compress-error-msg');
    const submitBtn = $('btn-submit-compress');
    if (errEl) errEl.hidden = true;

    let archiveName = (input?.value || '').trim();
    if (!isValidEntryName(archiveName)) {
      showFormError(errEl, 'Masukkan nama arsip ZIP yang valid tanpa “/” atau “..”.');
      input?.focus();
      return;
    }
    if (!archiveName.toLowerCase().endsWith('.zip')) {
      archiveName = `${archiveName}.zip`;
    }

    const origText = submitBtn ? submitBtn.textContent : '';
    if (submitBtn) {
      submitBtn.disabled = true;
      submitBtn.textContent = 'Mengompres…';
    }

    try {
      const res = await apiRequest('/api/files/compress', {
        method: 'POST',
        body: {
          paths,
          archive_name: archiveName,
          dest_dir: state.files.currentPath || '',
        },
      });
      closeFileCompressModal();
      showToast(res?.message || `Arsip “${archiveName}” berhasil dibuat.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal mengompres berkas ke ZIP.');
    } finally {
      if (submitBtn) {
        submitBtn.disabled = false;
        submitBtn.textContent = origText;
      }
    }
  }

  /* -- Modal: Ekstrak Arsip (#modal-file-extract) -- */
  function openFileExtractModal(entry) {
    if (!entry || entry.is_dir) return;
    state.files.extractTarget = entry;
    setText('extract-source-path', entry.path || entry.name);
    const input = $('input-extract-dest');
    const errEl = $('extract-error-msg');
    if (input) input.value = state.files.currentPath || '';
    if (errEl) errEl.hidden = true;
    openModalEl('modal-file-extract', 'input-extract-dest');
  }

  function closeFileExtractModal() {
    closeModalEl('modal-file-extract');
    state.files.extractTarget = null;
  }

  async function handleFileExtractSubmit(event) {
    event.preventDefault();
    const entry = state.files.extractTarget;
    if (!entry) return;

    const input = $('input-extract-dest');
    const errEl = $('extract-error-msg');
    const submitBtn = $('btn-submit-extract');
    if (errEl) errEl.hidden = true;

    const destDir = (input?.value || '').trim().replace(/^\/+|\/+$/g, '');
    if (destDir.split('/').includes('..')) {
      showFormError(errEl, 'Folder tujuan tidak boleh mengandung “..”.');
      input?.focus();
      return;
    }

    const origText = submitBtn ? submitBtn.textContent : '';
    if (submitBtn) {
      submitBtn.disabled = true;
      submitBtn.textContent = 'Mengekstrak…';
    }

    try {
      const res = await apiRequest('/api/files/extract', {
        method: 'POST',
        body: {
          path: entry.path,
          dest_dir: destDir,
        },
      });
      closeFileExtractModal();
      showToast(res?.message || `Arsip “${entry.name}” berhasil diekstrak.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal mengekstrak arsip.');
    } finally {
      if (submitBtn) {
        submitBtn.disabled = false;
        submitBtn.textContent = origText;
      }
    }
  }

  /* -- Modal: Folder Baru -- */
  function openMkdirModal() {
    setText('mkdir-parent-label', currentDirDisplayLabel());
    const input = $('input-mkdir-name');
    const errEl = $('mkdir-error-msg');
    if (input) input.value = '';
    if (errEl) errEl.hidden = true;
    openModalEl('modal-file-mkdir', 'input-mkdir-name');
  }

  function closeMkdirModal() {
    closeModalEl('modal-file-mkdir');
  }

  async function handleMkdirSubmit(event) {
    event.preventDefault();
    const input = $('input-mkdir-name');
    const errEl = $('mkdir-error-msg');
    const submitBtn = $('btn-submit-mkdir');
    if (errEl) errEl.hidden = true;

    const name = (input?.value || '').trim();
    if (!isValidEntryName(name)) {
      showFormError(errEl, 'Masukkan nama folder yang valid tanpa karakter “/” atau “..”.');
      input?.focus();
      return;
    }

    if (submitBtn) submitBtn.disabled = true;
    try {
      const res = await apiRequest('/api/files/mkdir', {
        method: 'POST',
        body: { path: state.files.currentPath || '', name },
      });
      closeMkdirModal();
      showToast(res?.message || `Folder “${name}” berhasil dibuat.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal membuat folder.');
    } finally {
      if (submitBtn) submitBtn.disabled = false;
    }
  }

  /* -- Modal: Berkas Baru -- */
  function openNewFileModal() {
    setText('newfile-parent-label', currentDirDisplayLabel());
    const nameInput = $('input-newfile-name');
    const contentInput = $('input-newfile-content');
    const errEl = $('newfile-error-msg');
    if (nameInput) nameInput.value = '';
    if (contentInput) contentInput.value = '';
    if (errEl) errEl.hidden = true;
    openModalEl('modal-file-new', 'input-newfile-name');
  }

  function closeNewFileModal() {
    closeModalEl('modal-file-new');
  }

  async function handleNewFileSubmit(event) {
    event.preventDefault();
    const nameInput = $('input-newfile-name');
    const contentInput = $('input-newfile-content');
    const errEl = $('newfile-error-msg');
    const submitBtn = $('btn-submit-newfile');
    if (errEl) errEl.hidden = true;

    const name = (nameInput?.value || '').trim();
    const content = contentInput ? contentInput.value : '';
    if (!isValidEntryName(name)) {
      showFormError(errEl, 'Masukkan nama berkas yang valid tanpa karakter “/” atau “..”.');
      nameInput?.focus();
      return;
    }

    const fullPath = joinRelPath(state.files.currentPath, name);
    if (submitBtn) submitBtn.disabled = true;
    try {
      const res = await apiRequest('/api/files/content', {
        method: 'POST',
        body: { path: fullPath, content },
      });
      closeNewFileModal();
      showToast(res?.message || `Berkas “${name}” berhasil dibuat.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal membuat berkas baru.');
    } finally {
      if (submitBtn) submitBtn.disabled = false;
    }
  }

  /* -- Modal: Ubah Nama / Pindah -- */
  function openRenameModal(entry) {
    if (!entry) return;
    state.files.renameTarget = entry;
    setText('rename-source-path', entry.path || entry.name);
    const nameInput = $('input-rename-name');
    const destInput = $('input-rename-dest');
    const errEl = $('rename-error-msg');
    if (nameInput) nameInput.value = entry.name || '';
    if (destInput) destInput.value = parentRelPath(entry.path);
    if (errEl) errEl.hidden = true;

    openModalEl('modal-file-rename', 'input-rename-name');
    if (nameInput) {
      window.setTimeout(() => {
        nameInput.select();
      }, 45);
    }
  }

  function closeRenameModal() {
    closeModalEl('modal-file-rename');
    state.files.renameTarget = null;
  }

  async function handleRenameSubmit(event) {
    event.preventDefault();
    const target = state.files.renameTarget;
    if (!target) return;

    const nameInput = $('input-rename-name');
    const destInput = $('input-rename-dest');
    const errEl = $('rename-error-msg');
    const submitBtn = $('btn-submit-rename');
    if (errEl) errEl.hidden = true;

    const newName = (nameInput?.value || '').trim();
    const rawDest = (destInput?.value || '').trim().replace(/^\/+|\/+$/g, '');
    const origParent = parentRelPath(target.path);

    if (!isValidEntryName(newName)) {
      showFormError(errEl, 'Masukkan nama baru yang valid tanpa karakter “/” atau “..”.');
      nameInput?.focus();
      return;
    }
    if (rawDest.split('/').includes('..')) {
      showFormError(errEl, 'Folder tujuan tidak boleh mengandung “..”.');
      destInput?.focus();
      return;
    }

    const payload = {
      path: target.path,
      new_name: newName,
    };
    if (rawDest !== origParent) {
      payload.dest_dir = rawDest;
    }

    if (submitBtn) submitBtn.disabled = true;
    try {
      const res = await apiRequest('/api/files/rename', {
        method: 'POST',
        body: payload,
      });
      closeRenameModal();
      showToast(res?.message || `Berhasil diubah menjadi “${newName}”.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal mengubah nama atau memindahkan item.');
    } finally {
      if (submitBtn) submitBtn.disabled = false;
    }
  }

  /* -- Modal: Konfirmasi Hapus (Single & Batch) -- */
  function openFileDeleteModal(paths) {
    const list = Array.isArray(paths) ? paths.filter(Boolean) : [];
    if (list.length === 0) return;

    state.files.deleteTargets = list;
    setText(
      'file-delete-desc',
      list.length === 1
        ? 'Apakah Anda yakin ingin menghapus item berikut?'
        : `Apakah Anda yakin ingin menghapus ${list.length} item terpilih berikut?`
    );

    const ul = $('file-delete-list');
    if (ul) {
      ul.textContent = '';
      list.forEach((p) => {
        const li = document.createElement('li');
        li.textContent = p;
        ul.appendChild(li);
      });
    }

    openModalEl('modal-file-delete', 'btn-cancel-file-delete');
  }

  function closeFileDeleteModal() {
    closeModalEl('modal-file-delete');
    state.files.deleteTargets = [];
  }

  async function handleConfirmFileDelete() {
    const targets = state.files.deleteTargets.slice();
    if (targets.length === 0) return;

    const confirmBtn = $('btn-confirm-file-delete');
    const origText = confirmBtn ? confirmBtn.textContent : '';
    if (confirmBtn) {
      confirmBtn.disabled = true;
      confirmBtn.textContent = 'Menghapus…';
    }

    try {
      const res = await apiRequest('/api/files/delete', {
        method: 'POST',
        body: { paths: targets },
      });
      closeFileDeleteModal();
      const deletedCount = Array.isArray(res?.deleted)
        ? res.deleted.length
        : Number(res?.deleted ?? targets.length);
      showToast(res?.message || `${deletedCount} item berhasil dihapus.`, 'success');
      await fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showToast(err.message || 'Gagal menghapus item.', 'error');
    } finally {
      if (confirmBtn) {
        confirmBtn.disabled = false;
        confirmBtn.textContent = origText;
      }
    }
  }

  /* -- Modal: Pratinjau & Editor Berkas -- */
  function updateFileEditorDirtyBadge() {
    const badge = $('file-preview-dirty-badge');
    if (badge) {
      badge.hidden = !(state.files.preview.mode === 'text' && state.files.preview.dirty);
    }
  }

  function closeFilePreviewModal() {
    closeModalEl('modal-file-preview');
    const img = $('img-file-preview');
    if (img) img.src = BLANK_IMG_DATA_URI;
    state.files.preview = {
      open: false,
      mode: null,
      path: '',
      name: '',
      originalContent: '',
      dirty: false,
      truncated: false,
    };
    updateFileEditorDirtyBadge();
  }

  async function openFilePreviewModal(entry) {
    if (!entry || entry.is_dir) return;

    const loadingEl = $('file-preview-loading');
    const editorWrap = $('file-editor-wrap');
    const imageWrap = $('file-image-wrap');
    const saveBtn = $('btn-file-editor-save');
    const dlLink = $('btn-file-preview-download');
    const hintEl = $('file-preview-hint');
    const errEl = $('file-editor-error');
    const imgErrEl = $('file-image-error');
    const truncEl = $('file-editor-truncated');

    setText('file-preview-title', entry.name || '--');
    setText('file-preview-meta', `${entry.path} — ${formatBytes(entry.size_bytes)}`);
    if (dlLink) {
      dlLink.href = buildFileDownloadUrl(entry.path, false);
      dlLink.download = entry.name || '';
    }
    if (errEl) errEl.hidden = true;
    if (imgErrEl) imgErrEl.hidden = true;
    if (truncEl) truncEl.hidden = true;

    state.files.preview = {
      open: true,
      mode: entry.is_image ? 'image' : 'text',
      path: entry.path,
      name: entry.name,
      originalContent: '',
      dirty: false,
      truncated: false,
    };
    updateFileEditorDirtyBadge();

    openModalEl('modal-file-preview', 'btn-close-file-preview');

    if (entry.is_image) {
      if (loadingEl) loadingEl.hidden = true;
      if (editorWrap) editorWrap.hidden = true;
      if (saveBtn) saveBtn.hidden = true;
      if (imageWrap) imageWrap.hidden = false;
      if (hintEl) hintEl.textContent = 'Pratinjau gambar langsung dari server';
      const img = $('img-file-preview');
      if (img) {
        img.alt = entry.name || 'Pratinjau gambar';
        img.hidden = false;
        img.src = buildFileDownloadUrl(entry.path, true);
      }
      return;
    }

    // Text / Code Editor Mode
    if (imageWrap) imageWrap.hidden = true;
    if (editorWrap) editorWrap.hidden = true;
    if (saveBtn) {
      saveBtn.hidden = false;
      saveBtn.disabled = true;
    }
    if (loadingEl) loadingEl.hidden = false;
    if (hintEl) hintEl.textContent = 'Tekan Ctrl+S untuk menyimpan perubahan';

    try {
      const data = await apiRequest(`/api/files/content?path=${encodeURIComponent(entry.path)}`);
      if (!state.files.preview.open || state.files.preview.path !== entry.path) return;

      const content = typeof data?.content === 'string' ? data.content : '';
      const truncated = Boolean(data?.truncated);
      const sizeBytes = Number(data?.size_bytes ?? entry.size_bytes ?? 0);

      state.files.preview.originalContent = content;
      state.files.preview.truncated = truncated;
      state.files.preview.dirty = false;
      updateFileEditorDirtyBadge();

      setText('file-preview-meta', `${data?.path || entry.path} — ${formatBytes(sizeBytes)}`);

      const editor = $('input-file-editor');
      if (editor) {
        editor.value = content;
        editor.readOnly = truncated;
      }
      if (truncEl) truncEl.hidden = !truncated;
      if (loadingEl) loadingEl.hidden = true;
      if (editorWrap) editorWrap.hidden = false;
      if (saveBtn) {
        saveBtn.hidden = truncated;
        saveBtn.disabled = truncated;
      }
      if (hintEl) {
        hintEl.textContent = truncated
          ? 'Mode baca saja karena ukuran berkas terpotong'
          : 'Tekan Ctrl+S untuk menyimpan perubahan';
      }
      if (editor && !truncated) {
        window.setTimeout(() => editor.focus(), 40);
      }
    } catch (err) {
      if (loadingEl) loadingEl.hidden = true;
      if (editorWrap) editorWrap.hidden = false;
      const editor = $('input-file-editor');
      if (editor) {
        editor.value = '';
        editor.readOnly = true;
      }
      if (saveBtn) saveBtn.hidden = true;
      showFormError(errEl, err.message || 'Gagal membaca isi berkas.');
      showToast(err.message || 'Gagal membuka berkas.', 'error');
    }
  }

  async function handleSaveFileEditor() {
    const pv = state.files.preview;
    if (!pv.open || pv.mode !== 'text' || pv.truncated || !pv.path) return;

    const editor = $('input-file-editor');
    const saveBtn = $('btn-file-editor-save');
    const errEl = $('file-editor-error');
    if (errEl) errEl.hidden = true;

    const content = editor ? editor.value : '';
    const origText = saveBtn ? saveBtn.textContent : '';
    if (saveBtn) {
      saveBtn.disabled = true;
      saveBtn.textContent = 'Menyimpan…';
    }

    try {
      const res = await apiRequest('/api/files/content', {
        method: 'POST',
        body: { path: pv.path, content },
      });
      pv.originalContent = content;
      pv.dirty = false;
      updateFileEditorDirtyBadge();
      if (res?.size_bytes !== undefined) {
        setText('file-preview-meta', `${pv.path} — ${formatBytes(res.size_bytes)}`);
      }
      showToast(res?.message || `Berkas “${pv.name}” berhasil disimpan.`, 'success');
      fetchFiles(state.files.currentPath, false);
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal menyimpan berkas.');
      showToast(err.message || 'Gagal menyimpan berkas.', 'error');
    } finally {
      if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.textContent = origText;
      }
    }
  }

  /* ------------------------------------------------------------------------
     WebSocket Interactive Terminal (#view-terminal)
     ------------------------------------------------------------------------ */
  function setTerminalStatus(status, dotVariant) {
    setText('term-status-text', status);
    const dot = $('term-status-dot');
    if (dot) {
      dot.className = `status-dot ${dotVariant}`.trim();
    }
  }

  function cleanTerminalChunk(raw) {
    if (typeof raw !== 'string' || !raw) return { clear: false, text: '' };

    let text = raw;
    let shouldClear = false;

    // Detect ANSI clear-screen escape sequences (\x1b[2J or \x1b[H\x1b[2J)
    const clearIdx = text.lastIndexOf('\x1b[2J');
    if (clearIdx !== -1) {
      shouldClear = true;
      text = text.slice(clearIdx + 4);
    }

    // Strip OSC sequences, CSI sequences, and single-char ESC codes
    text = text
      .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, '')
      .replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, '')
      .replace(/\x1b[@-Z\\-_]/g, '')
      .replace(/\x07/g, '')
      .replace(/\r\n/g, '\n');

    return { clear: shouldClear, text };
  }

  function appendTerminalOutput(raw) {
    const outEl = $('terminal-output');
    if (!outEl) return;

    const { clear, text } = cleanTerminalChunk(raw);
    if (clear) {
      state.terminal.buffer = '';
    }

    if (text) {
      // Handle basic backspace (\b) and bare carriage return (\r)
      let buf = state.terminal.buffer;
      for (let i = 0; i < text.length; i += 1) {
        const ch = text[i];
        if (ch === '\b') {
          if (buf.length > 0 && buf[buf.length - 1] !== '\n') {
            buf = buf.slice(0, -1);
          }
        } else if (ch === '\r') {
          const lastNl = buf.lastIndexOf('\n');
          buf = lastNl === -1 ? '' : buf.slice(0, lastNl + 1);
        } else {
          buf += ch;
        }
      }
      if (buf.length > TERMINAL_MAX_CHARS) {
        buf = buf.slice(buf.length - TERMINAL_MAX_CHARS);
      }
      state.terminal.buffer = buf;
    }

    outEl.textContent = state.terminal.buffer;
    outEl.scrollTop = outEl.scrollHeight;
  }

  function clearTerminalOutput() {
    state.terminal.buffer = '';
    const outEl = $('terminal-output');
    if (outEl) outEl.textContent = '';
  }

  function computeTerminalSize() {
    const outEl = $('terminal-output');
    if (!outEl) return { cols: 80, rows: 24 };
    const w = outEl.clientWidth || 640;
    const h = outEl.clientHeight || 400;
    const cols = Math.max(40, Math.min(180, Math.floor((w - 36) / 7.8)));
    const rows = Math.max(14, Math.min(50, Math.floor((h - 32) / 20)));
    return { cols, rows };
  }

  function sendTerminalResize() {
    const ws = state.terminal.ws;
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    const { cols, rows } = computeTerminalSize();
    try {
      ws.send(JSON.stringify({ type: 'resize', cols, rows }));
    } catch (_) {
      // ignore transient socket error
    }
  }

  function disconnectTerminal() {
    state.terminal.connId += 1;
    state.terminal.connected = false;
    state.terminal.connecting = false;
    if (state.terminal.ws) {
      try {
        state.terminal.ws.close();
      } catch (_) {
        // ignore
      }
      state.terminal.ws = null;
    }
  }

  function connectTerminal(forceReconnect = false) {
    if (state.authRequired && !state.authenticated) return;
    const currentWs = state.terminal.ws;
    if (
      !forceReconnect &&
      currentWs &&
      (currentWs.readyState === WebSocket.OPEN || currentWs.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }

    disconnectTerminal();
    const myConnId = state.terminal.connId;
    state.terminal.connecting = true;
    setTerminalStatus('Menghubungkan…', 'status-dot--amber');

    const wsProto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${wsProto}//${window.location.host}/api/terminal/ws`;

    let ws;
    try {
      ws = new WebSocket(wsUrl);
    } catch (err) {
      state.terminal.connecting = false;
      setTerminalStatus('Gagal', 'status-dot--red');
      appendTerminalOutput(`[Error] Gagal membuka WebSocket: ${err.message}\n`);
      return;
    }

    state.terminal.ws = ws;

    ws.addEventListener('open', () => {
      if (state.terminal.connId !== myConnId) {
        try { ws.close(); } catch (_) {}
        return;
      }
      state.terminal.connecting = false;
      state.terminal.connected = true;
      setTerminalStatus('Terhubung', 'status-dot--emerald');
      sendTerminalResize();

      while (state.terminal.pendingCmds.length > 0) {
        const queued = state.terminal.pendingCmds.shift();
        try {
          ws.send(JSON.stringify({ type: 'input', data: `${queued}\n` }));
        } catch (_) {
          break;
        }
      }
    });

    ws.addEventListener('message', (event) => {
      if (state.terminal.connId !== myConnId) return;
      try {
        const msg = JSON.parse(event.data);
        if (msg.type === 'output' && typeof msg.data === 'string') {
          appendTerminalOutput(msg.data);
        } else if (msg.type === 'exit') {
          appendTerminalOutput(`\n[Sesi shell selesai, kode ${msg.code ?? 0}]\n`);
          state.terminal.connected = false;
          setTerminalStatus('Selesai', 'status-dot--amber');
        }
      } catch (_) {
        if (typeof event.data === 'string') {
          appendTerminalOutput(event.data);
        }
      }
    });

    ws.addEventListener('error', () => {
      if (state.terminal.connId !== myConnId) return;
      setTerminalStatus('Koneksi bermasalah', 'status-dot--red');
    });

    ws.addEventListener('close', () => {
      if (state.terminal.connId !== myConnId) return;
      const wasConnected = state.terminal.connected;
      state.terminal.connected = false;
      state.terminal.connecting = false;
      state.terminal.ws = null;
      setTerminalStatus('Terputus', 'status-dot--red');
      if (wasConnected) {
        appendTerminalOutput('\n[Koneksi terminal terputus — klik Sambung Ulang untuk menyambung kembali]\n');
      }
    });
  }

  function ensureTerminalConnected() {
    connectTerminal(false);
    const inp = $('terminal-input');
    if (inp && window.innerWidth >= 820) {
      window.setTimeout(() => inp.focus(), 60);
    }
  }

  function sendTerminalCommand(cmd) {
    const trimmed = cmd.trim();
    if (trimmed) {
      const hist = state.terminal.history;
      if (hist.length === 0 || hist[hist.length - 1] !== trimmed) {
        hist.push(trimmed);
        if (hist.length > 100) hist.shift();
      }
    }
    state.terminal.historyIdx = -1;
    state.terminal.draft = '';

    const ws = state.terminal.ws;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'input', data: `${cmd}\n` }));
    } else if (ws && ws.readyState === WebSocket.CONNECTING) {
      state.terminal.pendingCmds.push(cmd);
    } else {
      state.terminal.pendingCmds.push(cmd);
      connectTerminal(true);
    }
  }

  function sendTerminalInterrupt() {
    const ws = state.terminal.ws;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'input', data: '\x03' }));
    } else {
      showToast('Terminal belum terhubung.', 'warning');
    }
  }

  function handleTerminalFormSubmit(event) {
    event.preventDefault();
    const input = $('terminal-input');
    if (!input) return;
    const cmd = input.value;
    input.value = '';
    sendTerminalCommand(cmd);
    input.focus();
  }

  function handleTerminalKeydown(event) {
    const input = event.currentTarget;
    const hist = state.terminal.history;

    if (event.key === 'ArrowUp') {
      if (hist.length === 0) return;
      event.preventDefault();
      if (state.terminal.historyIdx === -1) {
        state.terminal.draft = input.value;
        state.terminal.historyIdx = hist.length - 1;
      } else if (state.terminal.historyIdx > 0) {
        state.terminal.historyIdx -= 1;
      }
      input.value = hist[state.terminal.historyIdx] || '';
      input.setSelectionRange(input.value.length, input.value.length);
    } else if (event.key === 'ArrowDown') {
      if (state.terminal.historyIdx === -1) return;
      event.preventDefault();
      if (state.terminal.historyIdx < hist.length - 1) {
        state.terminal.historyIdx += 1;
        input.value = hist[state.terminal.historyIdx] || '';
      } else {
        state.terminal.historyIdx = -1;
        input.value = state.terminal.draft;
      }
      input.setSelectionRange(input.value.length, input.value.length);
    } else if (event.ctrlKey && event.key.toLowerCase() === 'c' && !input.value) {
      event.preventDefault();
      sendTerminalInterrupt();
    }
  }

  /* ------------------------------------------------------------------------
     Backup, Logs, Auto-Update & Maintenance Actions (#view-maintenance)
     ------------------------------------------------------------------------ */
  function buildBackupDownloadUrl(filename) {
    return `/api/backups/${encodeURIComponent(filename || '')}/download`;
  }

  function renderBackupsTable(data) {
    const tbody = $('backups-tbody');
    const rcloneBadge = $('rclone-status-badge');

    if (rcloneBadge) {
      if (data?.rclone_configured) {
        rcloneBadge.textContent = `rclone: ${data.rclone_remote || 'Aktif'}`;
        rcloneBadge.className = 'badge badge--emerald';
      } else {
        rcloneBadge.textContent = 'rclone: Lokal Saja';
        rcloneBadge.className = 'badge';
      }
    }

    if (!tbody) return;
    tbody.innerHTML = '';

    const backups = Array.isArray(data?.backups) ? data.backups : [];
    if (backups.length === 0) {
      tbody.innerHTML = '<tr><td colspan="4" class="table-empty">Belum ada arsip backup ditemukan. Klik Backup Sekarang untuk membuat cadangan pertama.</td></tr>';
      return;
    }

    backups.forEach((item) => {
      const tr = document.createElement('tr');
      const fname = item.filename || '';

      const tdFile = document.createElement('td');
      tdFile.className = 'cell-primary mono';
      tdFile.textContent = fname || '--';

      const tdSize = document.createElement('td');
      tdSize.setAttribute('data-label', 'Ukuran');
      tdSize.className = 'mono';
      tdSize.textContent = formatBytes(item.size_bytes);

      const tdTime = document.createElement('td');
      tdTime.setAttribute('data-label', 'Waktu');
      tdTime.className = 'mono';
      tdTime.textContent = formatTimestamp(item.modified_iso);

      const tdActions = document.createElement('td');
      tdActions.className = 'cell-actions';
      const actions = document.createElement('div');
      actions.className = 'svc-actions';

      if (fname) {
        const inspectBtn = document.createElement('button');
        inspectBtn.type = 'button';
        inspectBtn.className = 'btn btn--xs';
        inspectBtn.textContent = 'Isi';
        inspectBtn.addEventListener('click', () => openBackupInspectModal(fname));
        actions.appendChild(inspectBtn);

        const dlLink = document.createElement('a');
        dlLink.className = 'btn btn--xs';
        dlLink.href = buildBackupDownloadUrl(fname);
        dlLink.download = fname;
        dlLink.textContent = 'Unduh';
        actions.appendChild(dlLink);
      }

      tdActions.appendChild(actions);

      tr.appendChild(tdFile);
      tr.appendChild(tdSize);
      tr.appendChild(tdTime);
      tr.appendChild(tdActions);
      tbody.appendChild(tr);
    });
  }

  async function openBackupInspectModal(filename) {
    if (!filename) return;
    setText('backup-inspect-title', filename);
    setText('backup-inspect-meta', 'Memeriksa isi arsip…');
    const dlLink = $('btn-backup-inspect-download');
    if (dlLink) {
      dlLink.href = buildBackupDownloadUrl(filename);
      dlLink.download = filename;
    }
    const loadingEl = $('backup-inspect-loading');
    const tableWrap = $('backup-inspect-table-wrap');
    const tbody = $('backup-inspect-tbody');
    if (loadingEl) loadingEl.hidden = false;
    if (tableWrap) tableWrap.hidden = true;
    if (tbody) tbody.textContent = '';

    openModalEl('modal-backup-inspect', 'btn-close-backup-inspect-footer');

    try {
      const data = await apiRequest(`/api/backups/${encodeURIComponent(filename)}/inspect`);
      const entries = Array.isArray(data?.entries)
        ? data.entries
        : Array.isArray(data?.files)
          ? data.files
          : Array.isArray(data?.items)
            ? data.items
            : [];
      const totalSize = entries.reduce((acc, it) => acc + (Number(it.size_bytes ?? it.size ?? 0) || 0), 0);
      setText(
        'backup-inspect-meta',
        `${entries.length} berkas · Total ${formatBytes(data?.total_size_bytes ?? totalSize)}`
      );

      if (tbody) {
        tbody.textContent = '';
        if (entries.length === 0) {
          const tr = document.createElement('tr');
          const td = document.createElement('td');
          td.colSpan = 2;
          td.className = 'table-empty';
          td.textContent = 'Arsip backup ini tidak berisi berkas yang terdeteksi.';
          tr.appendChild(td);
          tbody.appendChild(tr);
        } else {
          const frag = document.createDocumentFragment();
          entries.forEach((entry) => {
            const tr = document.createElement('tr');
            const tdPath = document.createElement('td');
            tdPath.className = 'cell-primary mono backup-inspect-path';
            tdPath.textContent = entry.path || entry.name || '--';

            const tdSize = document.createElement('td');
            tdSize.className = 'cell-actions mono';
            tdSize.setAttribute('data-label', 'Ukuran');
            tdSize.textContent = formatBytes(entry.size_bytes ?? entry.size ?? 0);

            tr.appendChild(tdPath);
            tr.appendChild(tdSize);
            frag.appendChild(tr);
          });
          tbody.appendChild(frag);
        }
      }
    } catch (err) {
      setText('backup-inspect-meta', 'Gagal memeriksa arsip');
      if (tbody) {
        tbody.textContent = '';
        const tr = document.createElement('tr');
        const td = document.createElement('td');
        td.colSpan = 2;
        td.className = 'table-empty';
        td.textContent = err.message || 'Gagal membaca isi arsip backup.';
        tr.appendChild(td);
        tbody.appendChild(tr);
      }
      showToast(err.message || 'Gagal membaca isi backup.', 'error');
    } finally {
      if (loadingEl) loadingEl.hidden = true;
      if (tableWrap) tableWrap.hidden = false;
    }
  }

  function closeBackupInspectModal() {
    closeModalEl('modal-backup-inspect');
  }

  async function fetchBackups() {
    try {
      const data = await apiRequest('/api/backups');
      state.maintenanceLoaded = true;
      renderBackupsTable(data);
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar backup.', 'error');
    }
  }

  /* -- Live Log Viewer (Snapshot, SSE Live Tail, Pause Buffer, Keyword Filter, Download) -- */
  function updateLogStreamControlsUI() {
    const liveBtn = $('btn-logs-live');
    const liveLabel = $('logs-live-label');
    const pauseBtn = $('btn-logs-pause');
    const isLive = Boolean(state.logs.live);
    const isPaused = Boolean(state.logs.paused);
    const bufCount = state.logs.pausedBuffer.length;

    if (liveBtn) {
      liveBtn.classList.toggle('is-live', isLive);
      liveBtn.setAttribute('aria-pressed', isLive ? 'true' : 'false');
    }
    if (liveLabel) {
      liveLabel.textContent = isLive ? 'Live Aktif' : 'Live Tail';
    }
    if (pauseBtn) {
      pauseBtn.disabled = !isLive;
      if (!isLive) {
        pauseBtn.textContent = 'Pause';
      } else if (isPaused) {
        pauseBtn.textContent = bufCount > 0 ? `Lanjut (+${bufCount})` : 'Lanjut';
      } else {
        pauseBtn.textContent = 'Pause';
      }
    }
  }

  function renderLogOutput(autoScroll = true) {
    const viewer = $('log-viewer-output');
    const allLines = state.logs.rawLines;
    const total = allLines.length;
    const query = (state.logs.filterQuery || '').trim().toLowerCase();
    const filtered = query
      ? allLines.filter((line) => String(line).toLowerCase().includes(query))
      : allLines;

    const bufSuffix =
      state.logs.live && state.logs.paused && state.logs.pausedBuffer.length > 0
        ? ` (+${state.logs.pausedBuffer.length} ditahan)`
        : '';

    if (query) {
      setText('log-line-count', `${filtered.length} / ${total} baris${bufSuffix}`);
    } else {
      setText('log-line-count', `${total} baris${bufSuffix}`);
    }

    if (viewer) {
      if (total === 0) {
        viewer.textContent = state.logs.live
          ? 'Menunggu entri log masuk…'
          : '(Tidak ada entri log untuk sumber ini)';
      } else if (filtered.length === 0) {
        viewer.textContent = `(Tidak ada baris yang cocok dengan “${state.logs.filterQuery.trim()}”)`;
      } else {
        viewer.textContent = filtered.join('\n');
      }
      if (autoScroll && !state.logs.paused) {
        viewer.scrollTop = viewer.scrollHeight;
      }
    }
  }

  function appendStreamedLogLines(incoming) {
    if (!Array.isArray(incoming) || incoming.length === 0) return;
    if (state.logs.paused) {
      state.logs.pausedBuffer.push(...incoming);
      if (state.logs.pausedBuffer.length > 2000) {
        state.logs.pausedBuffer = state.logs.pausedBuffer.slice(-2000);
      }
      updateLogStreamControlsUI();
      renderLogOutput(false);
      return;
    }

    state.logs.rawLines.push(...incoming);
    if (state.logs.rawLines.length > state.logs.maxLines) {
      state.logs.rawLines = state.logs.rawLines.slice(-state.logs.maxLines);
    }
    renderLogOutput(true);
  }

  function stopLogStream(flushBuffer = true) {
    if (state.logs.eventSource) {
      try {
        state.logs.eventSource.close();
      } catch (_) {
        // ignore
      }
      state.logs.eventSource = null;
    }
    const wasLive = state.logs.live;
    state.logs.live = false;
    state.logs.paused = false;
    if (flushBuffer && state.logs.pausedBuffer.length > 0) {
      state.logs.rawLines.push(...state.logs.pausedBuffer);
      if (state.logs.rawLines.length > state.logs.maxLines) {
        state.logs.rawLines = state.logs.rawLines.slice(-state.logs.maxLines);
      }
    }
    state.logs.pausedBuffer = [];
    updateLogStreamControlsUI();
    if (wasLive) {
      renderLogOutput(false);
    }
  }

  function startLogStream() {
    if (state.authRequired && !state.authenticated) return;
    if (typeof window.EventSource !== 'function') {
      showToast('Browser tidak mendukung Server-Sent Events (EventSource).', 'error');
      return;
    }

    stopLogStream(false);
    const source = $('select-log-source')?.value || 'hermes-webui';
    state.logs.live = true;
    state.logs.paused = false;
    state.logs.pausedBuffer = [];
    state.logs.rawLines = [];
    updateLogStreamControlsUI();

    const viewer = $('log-viewer-output');
    if (viewer) viewer.textContent = `Menghubungkan Live Tail untuk ${source}…`;

    const url = `/api/logs/stream?source=${encodeURIComponent(source)}&lines=80`;
    let es;
    try {
      es = new EventSource(url, { withCredentials: true });
    } catch (err) {
      state.logs.live = false;
      updateLogStreamControlsUI();
      showToast(err.message || 'Gagal memulai Live Tail log.', 'error');
      return;
    }

    state.logs.eventSource = es;

    const handleSsePayload = (rawData) => {
      if (state.logs.eventSource !== es || typeof rawData !== 'string') return;
      let linesToAdd = [];
      const trimmed = rawData.trim();
      if (trimmed.startsWith('{') && trimmed.endsWith('}')) {
        try {
          const parsed = JSON.parse(trimmed);
          if (typeof parsed.line === 'string') {
            linesToAdd = [parsed.line];
          } else if (Array.isArray(parsed.lines)) {
            linesToAdd = parsed.lines.map(String);
          } else if (typeof parsed.data === 'string') {
            linesToAdd = [parsed.data];
          } else if (typeof parsed.message === 'string') {
            linesToAdd = [parsed.message];
          } else {
            linesToAdd = [rawData];
          }
        } catch (_) {
          linesToAdd = [rawData];
        }
      } else {
        linesToAdd = [rawData];
      }
      appendStreamedLogLines(linesToAdd);
    };

    es.onmessage = (e) => handleSsePayload(e.data);
    es.addEventListener('line', (e) => handleSsePayload(e.data));
    es.addEventListener('log', (e) => handleSsePayload(e.data));
    es.addEventListener('error', () => {
      if (state.logs.eventSource !== es) return;
      if (es.readyState === EventSource.CLOSED && state.logs.live) {
        stopLogStream(true);
        showToast('Koneksi Live Tail terputus.', 'warning');
      }
    });
  }

  function toggleLogLive() {
    if (state.logs.live) {
      stopLogStream(true);
      showToast('Live Tail dihentikan.', 'info');
    } else {
      startLogStream();
    }
  }

  function toggleLogPause() {
    if (!state.logs.live) return;
    if (state.logs.paused) {
      state.logs.paused = false;
      if (state.logs.pausedBuffer.length > 0) {
        state.logs.rawLines.push(...state.logs.pausedBuffer);
        if (state.logs.rawLines.length > state.logs.maxLines) {
          state.logs.rawLines = state.logs.rawLines.slice(-state.logs.maxLines);
        }
        state.logs.pausedBuffer = [];
      }
      updateLogStreamControlsUI();
      renderLogOutput(true);
    } else {
      state.logs.paused = true;
      updateLogStreamControlsUI();
      renderLogOutput(false);
    }
  }

  function downloadCurrentLogs() {
    const source = $('select-log-source')?.value || 'hermes-webui';
    const url = `/api/logs/download?source=${encodeURIComponent(source)}&lines=500`;
    const a = document.createElement('a');
    a.href = url;
    a.download = `${source}.log`;
    a.style.display = 'none';
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  }

  async function fetchLogs() {
    if (state.logs.live) {
      stopLogStream(false);
    }
    const source = $('select-log-source')?.value || 'hermes-webui';
    const lines = parseInt($('select-log-lines')?.value || '100', 10);
    const viewer = $('log-viewer-output');
    if (viewer) viewer.textContent = `Memuat log ${source}…`;

    try {
      const data = await apiRequest(`/api/logs?source=${encodeURIComponent(source)}&lines=${lines}`);
      const list = Array.isArray(data?.lines) ? data.lines : [];
      state.logs.rawLines = list;
      renderLogOutput(true);
    } catch (err) {
      state.logs.rawLines = [];
      setText('log-line-count', 'Error');
      if (viewer) viewer.textContent = `Gagal memuat log: ${err.message}`;
      showToast(err.message || 'Gagal mengambil log.', 'error');
    }
  }

  /* ------------------------------------------------------------------------
     Visual Cron Manager (#panel-cron & #modal-cron-edit)
     ------------------------------------------------------------------------ */
  const CRON_PRESETS = new Set([
    '*/10 * * * *',
    '*/15 * * * *',
    '0 * * * *',
    '0 3 * * *',
    '0 4 * * 0',
  ]);

  function renderCronTable(jobs) {
    const tbody = $('cron-tbody');
    if (!tbody) return;
    tbody.textContent = '';

    const list = Array.isArray(jobs) ? jobs : [];
    const activeCount = list.filter((j) => j.enabled).length;
    setText('cron-count-badge', `${activeCount}/${list.length} aktif`);

    if (list.length === 0) {
      const tr = document.createElement('tr');
      const td = document.createElement('td');
      td.colSpan = 4;
      td.className = 'table-empty';
      td.textContent = 'Belum ada jadwal cron terdaftar. Klik “+ Tambah Jadwal” untuk membuat tugas otomatis.';
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    list.forEach((job) => {
      const tr = document.createElement('tr');

      // 1. Schedule & human label
      const tdSched = document.createElement('td');
      tdSched.className = 'cell-primary';
      const schedWrap = document.createElement('div');
      schedWrap.className = 'cron-schedule-cell';

      const lblBadge = document.createElement('span');
      lblBadge.className = `badge ${job.enabled ? 'badge--blue' : ''}`;
      lblBadge.textContent = job.human_label || job.schedule || '--';

      const exprCode = document.createElement('code');
      exprCode.className = 'cron-expr mono';
      exprCode.textContent = job.schedule || '--';

      schedWrap.appendChild(lblBadge);
      schedWrap.appendChild(exprCode);
      tdSched.appendChild(schedWrap);

      // 2. Script name & command
      const tdCmd = document.createElement('td');
      tdCmd.setAttribute('data-label', 'Perintah');
      const cmdWrap = document.createElement('div');
      cmdWrap.className = 'cron-cmd-cell';
      if (job.script_name) {
        const scriptSpan = document.createElement('span');
        scriptSpan.className = 'svc-primary mono';
        scriptSpan.textContent = job.script_name;
        cmdWrap.appendChild(scriptSpan);
      }
      const rawSpan = document.createElement('span');
      rawSpan.className = 'cron-cmd-raw mono';
      rawSpan.textContent = job.command || '--';
      cmdWrap.appendChild(rawSpan);
      tdCmd.appendChild(cmdWrap);

      // 3. Enabled switch
      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const sw = document.createElement('button');
      sw.type = 'button';
      sw.className = 'switch-btn';
      sw.setAttribute('role', 'switch');
      sw.setAttribute('aria-checked', job.enabled ? 'true' : 'false');
      sw.setAttribute('aria-label', `Aktifkan atau jeda jadwal ${job.script_name || job.id}`);
      const thumb = document.createElement('span');
      thumb.className = 'switch-thumb';
      sw.appendChild(thumb);
      sw.addEventListener('click', () => handleToggleCronJob(job, sw));
      tdStatus.appendChild(sw);

      // 4. Actions
      const tdActions = document.createElement('td');
      tdActions.className = 'cell-actions';
      const actions = document.createElement('div');
      actions.className = 'svc-actions';

      const runBtn = document.createElement('button');
      runBtn.type = 'button';
      runBtn.className = 'btn btn--xs';
      runBtn.textContent = 'Jalankan';
      runBtn.addEventListener('click', () => handleRunCronJob(job, runBtn));
      actions.appendChild(runBtn);

      const editBtn = document.createElement('button');
      editBtn.type = 'button';
      editBtn.className = 'btn btn--xs';
      editBtn.textContent = 'Edit';
      editBtn.addEventListener('click', () => openCronEditModal(job));
      actions.appendChild(editBtn);

      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'btn btn--xs btn--danger';
      delBtn.textContent = 'Hapus';
      delBtn.addEventListener('click', () => confirmDeleteCronJob(job));
      actions.appendChild(delBtn);

      tdActions.appendChild(actions);

      tr.appendChild(tdSched);
      tr.appendChild(tdCmd);
      tr.appendChild(tdStatus);
      tr.appendChild(tdActions);
      tbody.appendChild(tr);
    });
  }

  async function fetchCronJobs() {
    if (state.authRequired && !state.authenticated) return;
    try {
      const data = await apiRequest('/api/cron');
      state.cron.jobs = Array.isArray(data?.jobs) ? data.jobs : [];
      renderCronTable(state.cron.jobs);
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar jadwal cron.', 'error');
    }
  }

  async function handleToggleCronJob(job, switchBtn) {
    const nextEnabled = !job.enabled;
    if (switchBtn) {
      switchBtn.disabled = true;
      switchBtn.setAttribute('aria-checked', nextEnabled ? 'true' : 'false');
    }
    try {
      await apiRequest(`/api/cron/${encodeURIComponent(job.id)}/toggle`, {
        method: 'POST',
        body: { enabled: nextEnabled },
      });
      showToast(
        nextEnabled ? `Jadwal “${job.script_name || job.id}” diaktifkan.` : `Jadwal “${job.script_name || job.id}” dijeda.`,
        'success'
      );
      await fetchCronJobs();
    } catch (err) {
      if (switchBtn) {
        switchBtn.setAttribute('aria-checked', job.enabled ? 'true' : 'false');
      }
      showToast(err.message || 'Gagal mengubah status jadwal cron.', 'error');
    } finally {
      if (switchBtn) switchBtn.disabled = false;
    }
  }

  async function handleRunCronJob(job, btnEl) {
    const origText = btnEl ? btnEl.textContent : '';
    if (btnEl) {
      btnEl.disabled = true;
      btnEl.textContent = 'Menjalankan…';
    }
    try {
      const res = await apiRequest(`/api/cron/${encodeURIComponent(job.id)}/run`, {
        method: 'POST',
      });
      const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
      showToast(
        `Cron “${job.script_name || job.id}”: ${statusLabel}.`,
        res?.ok === false ? 'warning' : 'success'
      );
      openOutputModal(
        `Jalankan Cron: ${job.script_name || job.id}`,
        `${statusLabel} — ${nowTimeLabel()}`,
        res?.output || 'Perintah cron selesai dijalankan tanpa keluaran.'
      );
    } catch (err) {
      showToast(err.message || 'Gagal menjalankan jadwal cron.', 'error');
    } finally {
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = origText;
      }
    }
  }

  function confirmDeleteCronJob(job) {
    openGenericConfirmModal({
      title: 'Hapus Jadwal Cron',
      lead: `Hapus jadwal cron “${job.script_name || job.command}”?`,
      note: `Ekspresi: ${job.schedule || '--'} — Tugas ini tidak akan berjalan lagi secara otomatis.`,
      confirmText: 'Ya, Hapus Jadwal',
      danger: true,
      onConfirm: async () => {
        await apiRequest(`/api/cron/${encodeURIComponent(job.id)}/delete`, {
          method: 'POST',
        });
        showToast('Jadwal cron berhasil dihapus.', 'success');
        await fetchCronJobs();
      },
    });
  }

  function openCronEditModal(job = null) {
    state.cron.editId = job ? job.id : null;
    setText('modal-cron-title', job ? 'Edit Jadwal Cron' : 'Tambah Jadwal Cron');

    const scheduleVal = job?.schedule || '*/15 * * * *';
    const presetSel = $('select-cron-preset');
    const schedInp = $('input-cron-schedule');
    const cmdInp = $('input-cron-command');
    const enabledCb = $('checkbox-cron-enabled');
    const errEl = $('cron-edit-error');

    if (presetSel) presetSel.value = CRON_PRESETS.has(scheduleVal) ? scheduleVal : '';
    if (schedInp) schedInp.value = scheduleVal;
    if (cmdInp) cmdInp.value = job?.command || '';
    if (enabledCb) enabledCb.checked = job ? Boolean(job.enabled) : true;
    if (errEl) errEl.hidden = true;

    openModalEl('modal-cron-edit', job ? 'input-cron-command' : 'select-cron-preset');
  }

  function closeCronEditModal() {
    closeModalEl('modal-cron-edit');
    state.cron.editId = null;
  }

  async function handleCronEditSubmit(event) {
    event.preventDefault();
    const schedInp = $('input-cron-schedule');
    const cmdInp = $('input-cron-command');
    const enabledCb = $('checkbox-cron-enabled');
    const errEl = $('cron-edit-error');
    const submitBtn = $('btn-submit-cron-edit');
    if (errEl) errEl.hidden = true;

    const schedule = (schedInp?.value || '').trim().replace(/\s+/g, ' ');
    const command = (cmdInp?.value || '').trim();
    const enabled = Boolean(enabledCb?.checked);

    const fields = schedule.split(' ').filter(Boolean);
    if (fields.length !== 5) {
      showFormError(errEl, 'Ekspresi cron harus memiliki tepat 5 kolom (contoh: */15 * * * *).');
      schedInp?.focus();
      return;
    }
    if (!command) {
      showFormError(errEl, 'Perintah cron tidak boleh kosong.');
      cmdInp?.focus();
      return;
    }

    const origText = submitBtn ? submitBtn.textContent : '';
    if (submitBtn) {
      submitBtn.disabled = true;
      submitBtn.textContent = 'Menyimpan…';
    }

    try {
      const editId = state.cron.editId;
      if (editId) {
        await apiRequest(`/api/cron/${encodeURIComponent(editId)}/update`, {
          method: 'POST',
          body: { schedule, command, enabled },
        });
        showToast('Jadwal cron berhasil diperbarui.', 'success');
      } else {
        await apiRequest('/api/cron', {
          method: 'POST',
          body: { schedule, command, enabled },
        });
        showToast('Jadwal cron baru berhasil ditambahkan.', 'success');
      }
      closeCronEditModal();
      await fetchCronJobs();
    } catch (err) {
      showFormError(errEl, err.message || 'Gagal menyimpan jadwal cron.');
    } finally {
      if (submitBtn) {
        submitBtn.disabled = false;
        submitBtn.textContent = origText;
      }
    }
  }

  /* ------------------------------------------------------------------------
     Active Ports Inspector (#panel-ports)
     ------------------------------------------------------------------------ */
  function resolvePortExposureBadge(exposure) {
    const raw = String(exposure || '').trim();
    const norm = raw.toLowerCase();
    if (norm.includes('local') || norm.includes('lokal') || norm.includes('loopback')) {
      return { label: 'Lokal', badgeClass: 'badge--emerald' };
    }
    if (norm.includes('lan') || norm.includes('tail') || norm.includes('private') || norm.includes('internal')) {
      return { label: 'LAN', badgeClass: 'badge--amber' };
    }
    return { label: 'Publik', badgeClass: 'badge--red' };
  }

  function renderActivePortsTable() {
    const tbody = $('ports-tbody');
    if (!tbody) return;
    tbody.textContent = '';

    const allPorts = Array.isArray(state.ports.items) ? state.ports.items : [];
    const q = (state.ports.filterQuery || '').trim().toLowerCase();
    const visible = q
      ? allPorts.filter((p) => {
          const hay = `${p.proto || ''} ${p.port || ''} ${p.address || ''} ${p.process || ''} ${p.known_service || ''} ${p.exposure || ''}`.toLowerCase();
          return hay.includes(q);
        })
      : allPorts;

    setText(
      'ports-count-badge',
      q ? `${visible.length} / ${allPorts.length} port` : `${allPorts.length} port`
    );

    if (visible.length === 0) {
      const tr = document.createElement('tr');
      const td = document.createElement('td');
      td.colSpan = 4;
      td.className = 'table-empty';
      td.textContent = q
        ? `Tidak ada port yang cocok dengan “${state.ports.filterQuery.trim()}”.`
        : 'Tidak ada port aktif yang terdeteksi.';
      tr.appendChild(td);
      tbody.appendChild(tr);
      return;
    }

    const frag = document.createDocumentFragment();
    visible.forEach((p) => {
      const tr = document.createElement('tr');

      const tdPort = document.createElement('td');
      tdPort.className = 'cell-primary mono';
      const proto = String(p.proto || 'tcp').toUpperCase();
      tdPort.textContent = `${p.port ?? '--'}/${proto}`;

      const tdAddr = document.createElement('td');
      tdAddr.className = 'mono';
      tdAddr.setAttribute('data-label', 'Alamat');
      tdAddr.textContent = p.address || '--';

      const tdProc = document.createElement('td');
      tdProc.setAttribute('data-label', 'Proses');
      const procWrap = document.createElement('div');
      procWrap.className = 'svc-name-cell';
      const primary = document.createElement('span');
      primary.className = 'svc-primary';
      primary.textContent = p.known_service || p.process || '--';
      procWrap.appendChild(primary);
      if (p.known_service && p.process) {
        const sub = document.createElement('span');
        sub.className = 'svc-unit-id mono';
        sub.textContent = p.process;
        procWrap.appendChild(sub);
      }
      tdProc.appendChild(procWrap);

      const tdExp = document.createElement('td');
      tdExp.setAttribute('data-label', 'Eksposur');
      const expMeta = resolvePortExposureBadge(p.exposure);
      const badge = document.createElement('span');
      badge.className = `badge mono ${expMeta.badgeClass}`;
      badge.textContent = expMeta.label;
      tdExp.appendChild(badge);

      tr.appendChild(tdPort);
      tr.appendChild(tdAddr);
      tr.appendChild(tdProc);
      tr.appendChild(tdExp);
      frag.appendChild(tr);
    });
    tbody.appendChild(frag);
  }

  async function fetchActivePorts() {
    if (state.authRequired && !state.authenticated) return;
    try {
      const data = await apiRequest('/api/network/ports');
      state.ports.items = Array.isArray(data?.ports) ? data.ports : [];
      renderActivePortsTable();
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar port aktif.', 'error');
    }
  }

  /* ------------------------------------------------------------------------
     Security & Login Session Manager (#panel-sessions)
     ------------------------------------------------------------------------ */
  function renderAuthSessions(data) {
    state.sessions.data = data;
    const authRequired = Boolean(data?.auth_required);
    const currentId = data?.current_session_id || '';
    const sessions = Array.isArray(data?.sessions) ? data.sessions : [];
    const recentLogins = Array.isArray(data?.recent_logins) ? data.recent_logins : [];

    const authBadge = $('sessions-auth-badge');
    if (authBadge) {
      authBadge.textContent = authRequired
        ? `Kata Sandi Aktif · ${sessions.length} sesi`
        : 'Tanpa Autentikasi';
      authBadge.className = `badge ${authRequired ? 'badge--emerald' : 'badge--amber'}`;
    }

    const revokeOthersBtn = $('btn-sessions-revoke-others');
    const revokeAllBtn = $('btn-sessions-revoke-all');
    const otherCount = sessions.filter((s) => !(s.current || (currentId && s.id === currentId))).length;
    if (revokeOthersBtn) revokeOthersBtn.disabled = otherCount === 0;
    if (revokeAllBtn) revokeAllBtn.disabled = sessions.length === 0;

    // Sessions table
    const tbody = $('sessions-tbody');
    if (tbody) {
      tbody.textContent = '';
      if (sessions.length === 0) {
        const tr = document.createElement('tr');
        const td = document.createElement('td');
        td.colSpan = 3;
        td.className = 'table-empty';
        td.textContent = authRequired
          ? 'Tidak ada sesi login aktif.'
          : 'Autentikasi kata sandi (POCO_PANEL_PASSWORD) belum diaktifkan.';
        tr.appendChild(td);
        tbody.appendChild(tr);
      } else {
        sessions.forEach((sess) => {
          const isCurrent = Boolean(sess.current) || (Boolean(currentId) && sess.id === currentId);
          const tr = document.createElement('tr');

          const tdInfo = document.createElement('td');
          tdInfo.className = 'cell-primary';
          const wrap = document.createElement('div');
          wrap.className = 'svc-name-cell';

          const head = document.createElement('div');
          head.className = 'event-row-tags';
          const ipEl = document.createElement('span');
          ipEl.className = 'svc-primary mono';
          ipEl.textContent = sess.ip || 'IP tidak diketahui';
          head.appendChild(ipEl);

          if (isCurrent) {
            const curBadge = document.createElement('span');
            curBadge.className = 'badge badge--emerald';
            curBadge.textContent = 'Sesi ini';
            head.appendChild(curBadge);
          }

          wrap.appendChild(head);
          if (sess.user_agent) {
            const uaEl = document.createElement('span');
            uaEl.className = 'session-ua mono';
            const ua = String(sess.user_agent);
            uaEl.textContent = ua.length > 72 ? `${ua.slice(0, 72)}…` : ua;
            uaEl.title = ua;
            wrap.appendChild(uaEl);
          }
          tdInfo.appendChild(wrap);

          const tdTimes = document.createElement('td');
          tdTimes.setAttribute('data-label', 'Aktivitas');
          const timesDiv = document.createElement('div');
          timesDiv.className = 'session-times mono';
          const lastEl = document.createElement('span');
          lastEl.textContent = `Aktif: ${formatTimestamp(sess.last_seen)}`;
          const createdEl = document.createElement('span');
          createdEl.textContent = `Masuk: ${formatTimestamp(sess.created_at)}`;
          timesDiv.appendChild(lastEl);
          timesDiv.appendChild(createdEl);
          tdTimes.appendChild(timesDiv);

          const tdActions = document.createElement('td');
          tdActions.className = 'cell-actions';
          const revokeBtn = document.createElement('button');
          revokeBtn.type = 'button';
          revokeBtn.className = 'btn btn--xs btn--danger';
          revokeBtn.textContent = 'Cabut';
          revokeBtn.addEventListener('click', () => handleRevokeSession(sess, isCurrent, revokeBtn));
          tdActions.appendChild(revokeBtn);

          tr.appendChild(tdInfo);
          tr.appendChild(tdTimes);
          tr.appendChild(tdActions);
          tbody.appendChild(tr);
        });
      }
    }

    // Recent logins sub-list
    setText('recent-logins-badge', `${recentLogins.length} entri`);
    const listEl = $('recent-logins-list');
    if (listEl) {
      listEl.textContent = '';
      if (recentLogins.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'table-empty';
        empty.textContent = 'Belum ada riwayat login tercatat.';
        listEl.appendChild(empty);
      } else {
        const frag = document.createDocumentFragment();
        recentLogins.forEach((entry) => {
          const row = document.createElement('div');
          row.className = 'login-history-row';

          const meta = document.createElement('div');
          meta.className = 'login-history-meta';

          const ipLine = document.createElement('span');
          ipLine.className = 'login-history-ip mono';
          ipLine.textContent = `${entry.ip || '--'} · ${formatTimestamp(entry.ts)}`;
          meta.appendChild(ipLine);

          if (entry.reason || entry.user_agent) {
            const sub = document.createElement('span');
            sub.className = 'login-history-sub mono';
            const parts = [];
            if (entry.reason) parts.push(String(entry.reason));
            if (entry.user_agent) {
              const ua = String(entry.user_agent);
              parts.push(ua.length > 54 ? `${ua.slice(0, 54)}…` : ua);
            }
            sub.textContent = parts.join(' — ');
            meta.appendChild(sub);
          }

          const badge = document.createElement('span');
          badge.className = `badge ${entry.ok ? 'badge--emerald' : 'badge--red'}`;
          badge.textContent = entry.ok ? 'Berhasil' : 'Gagal';

          row.appendChild(meta);
          row.appendChild(badge);
          frag.appendChild(row);
        });
        listEl.appendChild(frag);
      }
    }
  }

  async function fetchAuthSessions() {
    if (state.authRequired && !state.authenticated) return;
    try {
      const data = await apiRequest('/api/auth/sessions');
      renderAuthSessions(data);
    } catch (err) {
      showToast(err.message || 'Gagal memuat daftar sesi login.', 'error');
    }
  }

  async function handleRevokeSession(sess, isCurrent, btnEl) {
    const origText = btnEl ? btnEl.textContent : '';
    if (btnEl) {
      btnEl.disabled = true;
      btnEl.textContent = '…';
    }
    try {
      await apiRequest(`/api/auth/sessions/${encodeURIComponent(sess.id)}/revoke`, {
        method: 'POST',
      });
      showToast('Sesi login berhasil dicabut.', 'success');
      if (isCurrent) {
        await checkAuthStatus();
      } else {
        await fetchAuthSessions();
      }
    } catch (err) {
      showToast(err.message || 'Gagal mencabut sesi login.', 'error');
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = origText;
      }
    }
  }

  function confirmRevokeSessions(keepCurrent) {
    openGenericConfirmModal({
      title: keepCurrent ? 'Keluar Perangkat Lain' : 'Keluar Semua Perangkat',
      lead: keepCurrent
        ? 'Cabut semua sesi login di perangkat lain dan pertahankan sesi saat ini?'
        : 'Cabut seluruh sesi login aktif termasuk perangkat ini?',
      note: keepCurrent
        ? 'Perangkat lain perlu memasukkan kata sandi lagi untuk mengakses panel.'
        : 'Anda akan langsung keluar dan perlu login ulang.',
      confirmText: keepCurrent ? 'Ya, Keluar Perangkat Lain' : 'Ya, Keluar Semua',
      danger: true,
      onConfirm: async () => {
        await apiRequest('/api/auth/sessions/revoke-all', {
          method: 'POST',
          body: { keep_current: keepCurrent },
        });
        showToast(
          keepCurrent ? 'Semua sesi perangkat lain berhasil dicabut.' : 'Seluruh sesi login telah dicabut.',
          'success'
        );
        if (!keepCurrent) {
          await checkAuthStatus();
        } else {
          await fetchAuthSessions();
        }
      },
    });
  }

  /* ------------------------------------------------------------------------
     Generic Confirmation Modal (#modal-confirm)
     ------------------------------------------------------------------------ */
  function openGenericConfirmModal({ title, lead, note, confirmText = 'Ya, Lanjutkan', danger = true, onConfirm }) {
    state.genericConfirm.onConfirm = typeof onConfirm === 'function' ? onConfirm : null;
    setText('modal-confirm-title', title || 'Konfirmasi Tindakan');
    setText('modal-confirm-lead', lead || 'Apakah Anda yakin ingin melanjutkan?');
    setText('modal-confirm-note', note || '');
    const okBtn = $('btn-ok-confirm');
    if (okBtn) {
      okBtn.textContent = confirmText;
      okBtn.className = danger ? 'btn btn--sm btn--danger-solid' : 'btn btn--sm btn--primary';
    }
    openModalEl('modal-confirm', 'btn-cancel-confirm');
  }

  function closeGenericConfirmModal() {
    closeModalEl('modal-confirm');
    state.genericConfirm.onConfirm = null;
  }

  async function handleGenericConfirmOk() {
    const fn = state.genericConfirm.onConfirm;
    if (!fn) {
      closeGenericConfirmModal();
      return;
    }
    const okBtn = $('btn-ok-confirm');
    const origText = okBtn ? okBtn.textContent : '';
    if (okBtn) {
      okBtn.disabled = true;
      okBtn.textContent = 'Memproses…';
    }
    try {
      await fn();
      closeGenericConfirmModal();
    } catch (err) {
      showToast(err.message || 'Gagal menyelesaikan tindakan.', 'error');
    } finally {
      if (okBtn) {
        okBtn.disabled = false;
        okBtn.textContent = origText;
      }
    }
  }

  async function fetchHealthVersion() {
    if (state.currentVersion) {
      setText('update-current-version', `v${state.currentVersion.replace(/^v/i, '')}`);
      return;
    }
    try {
      const data = await apiRequest('/api/health');
      if (data?.version) {
        state.currentVersion = String(data.version);
        setText('update-current-version', `v${state.currentVersion.replace(/^v/i, '')}`);
      }
    } catch (_) {
      // silent
    }
  }

  function renderUpdateInfo(info) {
    if (!info) return;
    state.updateInfo = info;

    const cur = info.current_version ? `v${String(info.current_version).replace(/^v/i, '')}` : '--';
    const lat = info.latest_version ? `v${String(info.latest_version).replace(/^v/i, '')}` : '--';
    if (info.current_version) state.currentVersion = String(info.current_version);

    setText('update-current-version', cur);
    setText('update-latest-version', lat);
    setText('update-arch', info.arch || '--');
    setText('update-repo-label', `Repo: ${info.repo || 'Zakkkk223/poco-f4-homeserver'}`);

    const badge = $('update-status-badge');
    if (badge) {
      if (info.update_available) {
        badge.textContent = `Update Tersedia (${lat})`;
        badge.className = 'badge badge--blue';
      } else {
        badge.textContent = 'Sudah Versi Terbaru';
        badge.className = 'badge badge--emerald';
      }
    }

    const notesWrap = $('update-notes-wrap');
    const notesEl = $('update-notes');
    const linkEl = $('update-release-link');
    const safeRelUrl = safeHttpUrl(info.release_url || '');
    const notesText = (info.notes || '').trim();

    if (notesWrap) {
      notesWrap.hidden = !notesText && !safeRelUrl;
    }
    if (notesEl) {
      notesEl.textContent = notesText || (info.update_available ? 'Rilis baru tersedia di GitHub Releases.' : 'Binary POCO Panel sudah menggunakan rilis terbaru.');
    }
    if (linkEl) {
      if (safeRelUrl) {
        linkEl.href = safeRelUrl;
        linkEl.hidden = false;
      } else {
        linkEl.hidden = true;
      }
    }
  }

  async function handleCheckUpdate() {
    const btn = $('btn-check-update');
    const origText = btn ? btn.textContent : '';
    if (btn) {
      btn.disabled = true;
      btn.textContent = 'Memeriksa…';
    }

    try {
      const info = await apiRequest('/api/update/check');
      renderUpdateInfo(info);
      showToast(
        info.update_available
          ? `Pembaruan tersedia: v${String(info.latest_version).replace(/^v/i, '')}`
          : `POCO Panel sudah versi terbaru (v${String(info.current_version || '').replace(/^v/i, '')}).`,
        info.update_available ? 'info' : 'success'
      );
    } catch (err) {
      showToast(err.message || 'Gagal memeriksa pembaruan POCO Panel.', 'error');
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.textContent = origText;
      }
    }
  }

  function openUpdateModal() {
    const descEl = $('modal-update-desc');
    if (descEl) {
      if (state.updateInfo) {
        const cur = `v${String(state.updateInfo.current_version || '').replace(/^v/i, '')}`;
        const lat = `v${String(state.updateInfo.latest_version || '').replace(/^v/i, '')}`;
        descEl.textContent = state.updateInfo.update_available
          ? `Perbarui POCO Panel dari ${cur} ke ${lat} (${state.updateInfo.arch || 'aarch64'}) sekarang?`
          : `Versi terpasang (${cur}) sudah sama dengan rilis terbaru (${lat}). Tetap jalankan proses update/pasang ulang binary?`;
      } else {
        descEl.textContent = 'Apakah Anda yakin ingin memperbarui binary POCO Panel ke rilis terbaru dari GitHub sekarang?';
      }
    }
    openModalEl('modal-update', 'btn-cancel-update');
  }

  function closeUpdateModal() {
    closeModalEl('modal-update');
  }

  async function handleConfirmUpdate() {
    const confirmBtn = $('btn-confirm-update');
    const origText = confirmBtn ? confirmBtn.textContent : '';
    if (confirmBtn) {
      confirmBtn.disabled = true;
      confirmBtn.textContent = 'Memperbarui…';
    }

    try {
      const res = await apiRequest('/api/update/apply', {
        method: 'POST',
        body: { confirm: true },
      });
      closeUpdateModal();
      const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
      showToast(
        res?.restarting
          ? 'Update berhasil diterapkan — POCO Panel sedang dimulai ulang…'
          : `Update POCO Panel: ${statusLabel}.`,
        res?.ok === false ? 'warning' : 'success'
      );
      openOutputModal(
        'Update POCO Panel',
        `${statusLabel} — ${nowTimeLabel()}`,
        res?.output || 'Proses pembaruan selesai.'
      );
    } catch (err) {
      showToast(err.message || 'Gagal menerapkan update POCO Panel.', 'error');
    } finally {
      if (confirmBtn) {
        confirmBtn.disabled = false;
        confirmBtn.textContent = origText;
      }
    }
  }

  async function copyTextToClipboard(text, successMsg) {
    if (!text) return;
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
      }
      showToast(successMsg, 'success');
    } catch (_) {
      showToast('Gagal menyalin ke clipboard.', 'error');
    }
  }

  /* ------------------------------------------------------------------------
     Command Output Modal & Quick Log Preview
     ------------------------------------------------------------------------ */
  function openOutputModal(title, meta, bodyText) {
    setText('modal-output-title', title);
    setText('modal-output-meta', meta || '');
    const bodyEl = $('modal-output-body');
    if (bodyEl) {
      bodyEl.textContent = bodyText || '(Tidak ada keluaran)';
      bodyEl.scrollTop = 0;
    }
    openModalEl('modal-output', 'btn-close-output-footer');
  }

  function closeOutputModal() {
    closeModalEl('modal-output');
  }

  async function openQuickLogModal(source, title) {
    openOutputModal(title, `Sumber: ${source} (100 baris terakhir)`, 'Memuat log…');
    try {
      const data = await apiRequest(`/api/logs?source=${encodeURIComponent(source)}&lines=100`);
      const list = Array.isArray(data?.lines) ? data.lines : [];
      const bodyEl = $('modal-output-body');
      if (bodyEl) {
        bodyEl.textContent = list.length ? list.join('\n') : '(Belum ada log tercatat)';
        bodyEl.scrollTop = bodyEl.scrollHeight;
      }
    } catch (err) {
      const bodyEl = $('modal-output-body');
      if (bodyEl) bodyEl.textContent = `Gagal memuat log: ${err.message}`;
      showToast(err.message, 'error');
    }
  }

  async function runSystemAction(action, title, triggerBtn, body = undefined) {
    const origText = triggerBtn ? triggerBtn.textContent : '';
    if (triggerBtn) {
      triggerBtn.disabled = true;
      triggerBtn.textContent = 'Memproses…';
    }

    try {
      const res = await apiRequest(`/api/actions/${action}`, {
        method: 'POST',
        body,
      });
      const ts = res?.timestamp ? formatTimestamp(res.timestamp) : nowTimeLabel();
      const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
      showToast(`${title}: ${statusLabel}.`, res?.ok === false ? 'warning' : 'success');
      openOutputModal(title, `${statusLabel} — ${ts}`, res?.output || 'Perintah selesai dijalankan.');

      if (action === 'backup-now') {
        await fetchBackups();
      } else if (action === 'update-stack' || action === 'docker-prune') {
        await fetchServices();
      }
    } catch (err) {
      showToast(err.message || `Gagal menjalankan ${title}.`, 'error');
    } finally {
      if (triggerBtn) {
        triggerBtn.disabled = false;
        triggerBtn.textContent = origText;
      }
    }
  }

  /* ------------------------------------------------------------------------
     Reboot Confirmation Modal
     ------------------------------------------------------------------------ */
  function openRebootModal() {
    openModalEl('modal-reboot', 'btn-cancel-reboot');
  }

  function closeRebootModal() {
    closeModalEl('modal-reboot');
  }

  async function handleConfirmReboot() {
    const confirmBtn = $('btn-confirm-reboot');
    await runSystemAction('reboot', 'Reboot Server', confirmBtn, { confirm: true });
    closeRebootModal();
  }

  /* ------------------------------------------------------------------------
     Polling Lifecycle (3s Live Telemetry on Overview & Power + Quiet Events)
     ------------------------------------------------------------------------ */
  function startPolling() {
    if (state.pollTimer) window.clearInterval(state.pollTimer);
    state.pollTimer = window.setInterval(() => {
      if (document.hidden) return;
      if (state.authRequired && !state.authenticated) return;
      if (state.activeView === 'overview' || state.activeView === 'power') {
        fetchOverview(true);
      }
      if (state.activeView === 'overview' && Date.now() - state.historyLastFetch >= HISTORY_POLL_MS) {
        fetchHistory(state.historyRange);
      }
      if (Date.now() - state.events.lastFetch >= EVENTS_POLL_MS) {
        fetchEvents(true);
      }
    }, POLL_INTERVAL_MS);
  }

  /* ------------------------------------------------------------------------
     Event Binding & Initialization
     ------------------------------------------------------------------------ */
  function bindEvents() {
    // Theme toggle, event bell & sidebar drawer controls
    $('btn-theme-toggle')?.addEventListener('click', toggleTheme);
    $('btn-events-bell')?.addEventListener('click', openEventsModal);
    $('btn-close-events')?.addEventListener('click', closeEventsModal);
    $('btn-close-events-footer')?.addEventListener('click', closeEventsModal);
    $('btn-events-filter-all')?.addEventListener('click', () => setEventsFilter('all'));
    $('btn-events-filter-warn')?.addEventListener('click', () => setEventsFilter('warn'));
    $('btn-events-mark-read')?.addEventListener('click', handleMarkEventsRead);
    $('btn-events-clear')?.addEventListener('click', handleClearEvents);
    $('modal-events')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeEventsModal();
    });

    $('btn-menu-toggle')?.addEventListener('click', toggleNavigationDrawer);
    $('btn-sidebar-close')?.addEventListener('click', () => {
      if (isMobileViewport()) {
        closeMobileDrawer(true);
      } else {
        setDesktopSidebarCollapsed(true);
        $('btn-menu-toggle')?.focus();
      }
    });
    $('sidebar-backdrop')?.addEventListener('click', () => closeMobileDrawer(true));
    if (DESKTOP_MEDIA && typeof DESKTOP_MEDIA.addEventListener === 'function') {
      DESKTOP_MEDIA.addEventListener('change', (ev) => {
        if (ev.matches) {
          closeMobileDrawer(false);
        }
      });
    }

    // Tab navigation (sidebar drawer / desktop rail)
    document.querySelectorAll('[data-view]').forEach((btn) => {
      btn.addEventListener('click', () => switchView(btn.dataset.view));
    });

    // WAI-ARIA keyboard navigation for tablists (Arrow keys, Home, End)
    document.querySelectorAll('[role="tablist"]').forEach((tablist) => {
      const isVertical = tablist.getAttribute('aria-orientation') === 'vertical';
      tablist.addEventListener('keydown', (e) => {
        const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
        const idx = tabs.indexOf(document.activeElement);
        if (idx === -1 || tabs.length === 0) return;

        let nextIdx = null;
        if ((isVertical && e.key === 'ArrowDown') || (!isVertical && e.key === 'ArrowRight')) {
          nextIdx = (idx + 1) % tabs.length;
        } else if ((isVertical && e.key === 'ArrowUp') || (!isVertical && e.key === 'ArrowLeft')) {
          nextIdx = (idx - 1 + tabs.length) % tabs.length;
        } else if (e.key === 'Home') {
          nextIdx = 0;
        } else if (e.key === 'End') {
          nextIdx = tabs.length - 1;
        }

        if (nextIdx !== null) {
          e.preventDefault();
          const nextTab = tabs[nextIdx];
          if (nextTab.dataset.view) {
            switchView(nextTab.dataset.view);
          }
          nextTab.focus();
        }
      });
    });

    // Sync view on browser hash back/forward
    window.addEventListener('hashchange', () => {
      const hashView = window.location.hash.replace(/^#/, '');
      if (VALID_VIEWS.has(hashView) && hashView !== state.activeView) {
        switchView(hashView, false);
      }
    });

    // WAI-ARIA keyboard navigation for Ki-Profile radiogroup
    const profileGroup = document.querySelector('[role="radiogroup"]');
    if (profileGroup) {
      profileGroup.addEventListener('keydown', (e) => {
        const radios = Array.from(profileGroup.querySelectorAll('[role="radio"]'));
        const idx = radios.indexOf(document.activeElement);
        if (idx === -1 || radios.length === 0) return;

        let nextIdx = null;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
          nextIdx = (idx + 1) % radios.length;
        } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
          nextIdx = (idx - 1 + radios.length) % radios.length;
        } else if (e.key === 'Home') {
          nextIdx = 0;
        } else if (e.key === 'End') {
          nextIdx = radios.length - 1;
        }

        if (nextIdx !== null) {
          e.preventDefault();
          const nextRadio = radios[nextIdx];
          const profileNum = parseInt(nextRadio.dataset.profile || '', 10);
          nextRadio.focus();
          if (!Number.isNaN(profileNum)) {
            setKiProfile(profileNum);
          }
        }
      });
    }

    // Manual refresh buttons
    $('btn-refresh-overview')?.addEventListener('click', () => {
      fetchOverview(false);
      fetchHistory(state.historyRange);
      fetchEvents(true);
    });
    $('btn-mobile-refresh')?.addEventListener('click', () => {
      fetchEvents(true);
      if (state.activeView === 'services') {
        fetchServices();
        fetchProcesses();
      } else if (state.activeView === 'hosting') {
        fetchHostingStatus(false);
        fetchHostingAnalytics(true);
      } else if (state.activeView === 'files') {
        fetchFiles(state.files.currentPath, false);
      } else if (state.activeView === 'terminal') {
        connectTerminal(true);
      } else if (state.activeView === 'maintenance') {
        fetchBackups();
        if (!state.logs.live) fetchLogs();
        fetchCronJobs();
        fetchActivePorts();
        fetchAuthSessions();
      } else {
        fetchOverview(false);
        if (state.activeView === 'overview') fetchHistory(state.historyRange);
      }
    });

    // Historical Charts range buttons (1J, 6J, 24J, 7H)
    ['1h', '6h', '24h', '7d'].forEach((r) => {
      $(`btn-range-${r}`)?.addEventListener('click', () => fetchHistory(r));
    });

    // Quick Launch unconfigured link guard (all 7 links)
    QUICK_LINK_ENTRIES.forEach(({ anchorId }) => {
      $(anchorId)?.addEventListener('click', (e) => {
        if (e.currentTarget.dataset.configured !== 'true') {
          e.preventDefault();
          toggleLinksEditor(true);
          showToast('Atur URL Tailnet terlebih dahulu untuk membuka tautan ini.', 'warning');
        }
      });
    });

    // Tailnet URL editor
    $('btn-toggle-links-editor')?.addEventListener('click', () => toggleLinksEditor());
    $('btn-cancel-links')?.addEventListener('click', () => toggleLinksEditor(false));
    $('btn-autofill-tailnet')?.addEventListener('click', handleAutofillTailnet);
    $('btn-add-custom-link')?.addEventListener('click', () => appendCustomLinkEditorRow({}, true));
    $('form-links')?.addEventListener('submit', handleSaveLinks);

    // Power & Kernel controls
    $('switch-bypass-charging')?.addEventListener('click', toggleBypassCharging);
    $('switch-fast-charge')?.addEventListener('click', toggleFastCharge);
    [0, 1, 2].forEach((p) => {
      $(`profile-btn-${p}`)?.addEventListener('click', () => setKiProfile(p));
    });
    $('form-power-config')?.addEventListener('submit', handleSavePowerConfig);

    // Services, Docker & Mini htop toolbar
    $('btn-refresh-services')?.addEventListener('click', () => {
      fetchServices();
      fetchProcesses();
    });
    $('btn-update-stack')?.addEventListener('click', (e) =>
      runSystemAction('update-stack', 'Update Stack Docker', e.currentTarget)
    );
    $('btn-docker-prune')?.addEventListener('click', openDockerPruneConfirm);
    $('btn-close-docker-update')?.addEventListener('click', closeDockerConfirmModal);
    $('btn-cancel-docker-update')?.addEventListener('click', closeDockerConfirmModal);
    $('btn-confirm-docker-update')?.addEventListener('click', handleConfirmDockerAction);
    $('modal-docker-update')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeDockerConfirmModal();
    });

    $('btn-htop-containers')?.addEventListener('click', () => setHtopMode('containers'));
    $('btn-htop-processes')?.addEventListener('click', () => setHtopMode('processes'));
    $('btn-htop-sort-mem')?.addEventListener('click', () => setHtopSort('mem'));
    $('btn-htop-sort-cpu')?.addEventListener('click', () => setHtopSort('cpu'));
    $('btn-refresh-processes')?.addEventListener('click', () => fetchProcesses());

    // Hosting, Tunnel, Website Visitor Analytics & 1-Click Static Site Deploy Wizard
    $('btn-hosting-deploy-site')?.addEventListener('click', openSiteDeployModal);
    $('btn-refresh-hosting')?.addEventListener('click', () => {
      fetchHostingStatus(true);
      fetchHostingAnalytics(true);
    });
    $('btn-hosting-toggle')?.addEventListener('click', handleToggleHosting);
    $('btn-hosting-reload')?.addEventListener('click', handleReloadCaddy);
    $('btn-save-caddyfile')?.addEventListener('click', handleSaveCaddyfile);
    $('btn-reset-caddyfile')?.addEventListener('click', handleResetCaddyfile);
    $('input-caddyfile')?.addEventListener('input', () => {
      state.caddyfileDirty = true;
    });

    // Website Visitor Analytics controls (#panel-hosting-analytics)
    $('select-analytics-host')?.addEventListener('change', (e) => {
      state.analytics.host = e.currentTarget.value || 'all';
      fetchHostingAnalytics(false);
    });
    ['24h', '7d', '30d'].forEach((r) => {
      $(`btn-analytics-${r}`)?.addEventListener('click', () => {
        state.analytics.range = r;
        syncAnalyticsToolbarUI();
        fetchHostingAnalytics(false);
      });
    });
    $('btn-analytics-bots')?.addEventListener('click', () => {
      state.analytics.includeBots = !state.analytics.includeBots;
      syncAnalyticsToolbarUI();
      fetchHostingAnalytics(false);
    });
    $('btn-refresh-analytics')?.addEventListener('click', () => fetchHostingAnalytics(false));
    $('btn-clear-analytics')?.addEventListener('click', confirmClearAnalytics);
    $('btn-enable-analytics')?.addEventListener('click', handleEnableAnalytics);
    $('input-analytics-visitor-filter')?.addEventListener('input', (e) => {
      state.analytics.filterQuery = e.currentTarget.value || '';
      renderAnalyticsVisitorsTable();
    });

    $('form-site-deploy')?.addEventListener('submit', handleSiteDeploySubmit);
    $('btn-close-site-deploy')?.addEventListener('click', closeSiteDeployModal);
    $('btn-cancel-site-deploy')?.addEventListener('click', closeSiteDeployModal);
    $('modal-site-deploy')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeSiteDeployModal();
    });
    $('input-site-file')?.addEventListener('change', (e) => {
      const f = e.currentTarget.files && e.currentTarget.files[0];
      if (f) setSiteDeployFile(f);
    });
    const siteDz = $('site-deploy-dropzone');
    if (siteDz) {
      const triggerPick = () => {
        const inp = $('input-site-file');
        if (inp) {
          inp.value = '';
          inp.click();
        }
      };
      siteDz.addEventListener('click', triggerPick);
      siteDz.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          triggerPick();
        }
      });
      siteDz.addEventListener('dragenter', (e) => {
        e.preventDefault();
        e.stopPropagation();
        siteDz.classList.add('is-dragover');
      });
      siteDz.addEventListener('dragover', (e) => {
        e.preventDefault();
        e.stopPropagation();
        if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
        siteDz.classList.add('is-dragover');
      });
      siteDz.addEventListener('dragleave', (e) => {
        e.preventDefault();
        e.stopPropagation();
        siteDz.classList.remove('is-dragover');
      });
      siteDz.addEventListener('drop', (e) => {
        e.preventDefault();
        e.stopPropagation();
        siteDz.classList.remove('is-dragover');
        const dropped = e.dataTransfer?.files;
        if (dropped && dropped.length > 0) {
          setSiteDeployFile(dropped[0]);
        }
      });
    }

    // File Manager (#view-files) controls
    $('btn-files-upload')?.addEventListener('click', () => {
      const inp = $('input-files-upload');
      if (inp) {
        inp.value = '';
        inp.click();
      }
    });
    $('input-files-upload')?.addEventListener('change', (e) => {
      const files = e.currentTarget.files;
      if (files && files.length > 0) {
        uploadFiles(files);
      }
      e.currentTarget.value = '';
    });
    $('btn-files-upload-folder')?.addEventListener('click', () => {
      const inp = $('input-files-folder');
      if (inp) {
        inp.value = '';
        inp.click();
      }
    });
    $('input-files-folder')?.addEventListener('change', (e) => {
      const files = e.currentTarget.files;
      if (files && files.length > 0) {
        const items = Array.from(files).map((file) => ({
          file,
          relativePath: file.webkitRelativePath || file.name,
        }));
        uploadFiles(items);
      }
      e.currentTarget.value = '';
    });
    $('btn-files-upload-cancel')?.addEventListener('click', () => {
      if (state.files.uploadXhr) {
        state.files.uploadXhr.abort();
      }
    });
    $('btn-files-mkdir')?.addEventListener('click', openMkdirModal);
    $('btn-files-newfile')?.addEventListener('click', openNewFileModal);
    $('btn-files-refresh')?.addEventListener('click', () => fetchFiles(state.files.currentPath, false));
    $('btn-files-up')?.addEventListener('click', () => {
      if (state.files.parent !== null && state.files.parent !== undefined) {
        fetchFiles(state.files.parent, true);
      } else if (state.files.currentPath) {
        fetchFiles(parentRelPath(state.files.currentPath), true);
      }
    });
    document.querySelectorAll('.files-chip[data-path]').forEach((chip) => {
      chip.addEventListener('click', () => {
        fetchFiles(chip.dataset.path || '', true);
      });
    });
    $('input-files-search')?.addEventListener('input', (e) => {
      state.files.searchQuery = e.currentTarget.value || '';
      renderFilesTable();
    });
    $('select-files-sort')?.addEventListener('change', (e) => {
      state.files.sortBy = e.currentTarget.value || 'name_asc';
      renderFilesTable();
    });
    $('checkbox-files-all')?.addEventListener('change', (e) => {
      handleSelectAllFiles(Boolean(e.currentTarget.checked));
    });
    $('checkbox-files-all-mobile')?.addEventListener('change', (e) => {
      handleSelectAllFiles(Boolean(e.currentTarget.checked));
    });
    $('btn-files-compress-selected')?.addEventListener('click', () => {
      const paths = Array.from(state.files.selectedPaths);
      if (paths.length > 0) {
        const baseName = paths.length === 1 ? `${paths[0].split('/').pop() || 'arsip'}.zip` : 'arsip.zip';
        openFileCompressModal(paths, baseName);
      }
    });
    $('btn-files-delete-selected')?.addEventListener('click', () => {
      const paths = Array.from(state.files.selectedPaths);
      if (paths.length > 0) openFileDeleteModal(paths);
    });

    // Drag & drop upload across window / Files panel (recursive folder traversal)
    window.addEventListener('dragenter', (e) => {
      if (state.activeView !== 'files' || isAnyFileModalOpen()) return;
      if (!dataTransferHasFiles(e.dataTransfer)) return;
      e.preventDefault();
      state.files.dragDepth += 1;
      setFilesDropOverlay(true);
    });
    window.addEventListener('dragover', (e) => {
      if (state.activeView !== 'files' || isAnyFileModalOpen()) return;
      if (!dataTransferHasFiles(e.dataTransfer)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
      setFilesDropOverlay(true);
    });
    window.addEventListener('dragleave', (e) => {
      if (state.activeView !== 'files') return;
      if (!dataTransferHasFiles(e.dataTransfer)) return;
      state.files.dragDepth = Math.max(0, state.files.dragDepth - 1);
      if (state.files.dragDepth === 0) {
        setFilesDropOverlay(false);
      }
    });
    window.addEventListener('drop', (e) => {
      if (state.activeView !== 'files' || isAnyFileModalOpen()) return;
      if (!dataTransferHasFiles(e.dataTransfer)) return;
      e.preventDefault();
      state.files.dragDepth = 0;
      setFilesDropOverlay(false);
      collectDroppedFiles(e.dataTransfer).then((items) => {
        if (items && items.length > 0) {
          uploadFiles(items);
        }
      });
    });
    window.addEventListener('dragend', () => {
      state.files.dragDepth = 0;
      setFilesDropOverlay(false);
    });

    // File Manager Modals
    $('form-file-mkdir')?.addEventListener('submit', handleMkdirSubmit);
    $('btn-close-mkdir')?.addEventListener('click', closeMkdirModal);
    $('btn-cancel-mkdir')?.addEventListener('click', closeMkdirModal);
    $('modal-file-mkdir')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeMkdirModal();
    });

    $('form-file-new')?.addEventListener('submit', handleNewFileSubmit);
    $('btn-close-newfile')?.addEventListener('click', closeNewFileModal);
    $('btn-cancel-newfile')?.addEventListener('click', closeNewFileModal);
    $('modal-file-new')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeNewFileModal();
    });

    $('form-file-rename')?.addEventListener('submit', handleRenameSubmit);
    $('btn-close-rename')?.addEventListener('click', closeRenameModal);
    $('btn-cancel-rename')?.addEventListener('click', closeRenameModal);
    $('modal-file-rename')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeRenameModal();
    });

    $('form-file-compress')?.addEventListener('submit', handleFileCompressSubmit);
    $('btn-close-compress')?.addEventListener('click', closeFileCompressModal);
    $('btn-cancel-compress')?.addEventListener('click', closeFileCompressModal);
    $('modal-file-compress')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeFileCompressModal();
    });

    $('form-file-extract')?.addEventListener('submit', handleFileExtractSubmit);
    $('btn-close-extract')?.addEventListener('click', closeFileExtractModal);
    $('btn-cancel-extract')?.addEventListener('click', closeFileExtractModal);
    $('modal-file-extract')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeFileExtractModal();
    });

    $('btn-close-file-delete')?.addEventListener('click', closeFileDeleteModal);
    $('btn-cancel-file-delete')?.addEventListener('click', closeFileDeleteModal);
    $('btn-confirm-file-delete')?.addEventListener('click', handleConfirmFileDelete);
    $('modal-file-delete')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeFileDeleteModal();
    });

    $('btn-close-file-preview')?.addEventListener('click', closeFilePreviewModal);
    $('btn-close-file-preview-footer')?.addEventListener('click', closeFilePreviewModal);
    $('btn-file-editor-save')?.addEventListener('click', handleSaveFileEditor);
    $('modal-file-preview')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeFilePreviewModal();
    });
    $('input-file-editor')?.addEventListener('input', (e) => {
      state.files.preview.dirty = e.currentTarget.value !== state.files.preview.originalContent;
      updateFileEditorDirtyBadge();
    });
    $('img-file-preview')?.addEventListener('error', () => {
      if (!state.files.preview.open || state.files.preview.mode !== 'image') return;
      const img = $('img-file-preview');
      const errEl = $('file-image-error');
      if (img) img.hidden = true;
      if (errEl) errEl.hidden = false;
    });
    $('img-file-preview')?.addEventListener('load', () => {
      const errEl = $('file-image-error');
      if (errEl) errEl.hidden = true;
    });

    // WebSocket Terminal controls
    $('btn-term-reconnect')?.addEventListener('click', () => connectTerminal(true));
    $('btn-term-clear')?.addEventListener('click', clearTerminalOutput);
    $('btn-term-ctrlc')?.addEventListener('click', sendTerminalInterrupt);
    $('form-terminal-input')?.addEventListener('submit', handleTerminalFormSubmit);
    $('terminal-input')?.addEventListener('keydown', handleTerminalKeydown);
    document.querySelectorAll('.cmd-chip[data-cmd]').forEach((chip) => {
      chip.addEventListener('click', () => {
        const cmd = chip.dataset.cmd || '';
        if (cmd) sendTerminalCommand(cmd);
        $('terminal-input')?.focus();
      });
    });

    let resizeTimer = null;
    window.addEventListener('resize', () => {
      if (state.activeView !== 'terminal') return;
      if (resizeTimer) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(sendTerminalResize, 180);
    });
    window.addEventListener('beforeunload', (e) => {
      disconnectTerminal();
      stopLogStream(false);
      if (state.caddyfileDirty || state.files.preview.dirty) {
        e.preventDefault();
        e.returnValue = '';
      }
    });

    // Backup, Backup Inspect, Live Logs, Cron, Ports, Sessions, Update & Maintenance
    $('btn-backup-now')?.addEventListener('click', (e) =>
      runSystemAction('backup-now', 'Backup Sekarang', e.currentTarget)
    );
    $('btn-close-backup-inspect')?.addEventListener('click', closeBackupInspectModal);
    $('btn-close-backup-inspect-footer')?.addEventListener('click', closeBackupInspectModal);
    $('modal-backup-inspect')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeBackupInspectModal();
    });

    $('select-log-source')?.addEventListener('change', () => {
      stopLogStream(false);
      fetchLogs();
    });
    $('select-log-lines')?.addEventListener('change', () => {
      if (!state.logs.live) fetchLogs();
    });
    $('input-logs-filter')?.addEventListener('input', (e) => {
      state.logs.filterQuery = e.currentTarget.value || '';
      renderLogOutput(false);
    });
    $('btn-logs-live')?.addEventListener('click', toggleLogLive);
    $('btn-logs-pause')?.addEventListener('click', toggleLogPause);
    $('btn-refresh-logs')?.addEventListener('click', () => fetchLogs());
    $('btn-copy-logs')?.addEventListener('click', () =>
      copyTextToClipboard($('log-viewer-output')?.textContent || '', 'Log berhasil disalin ke clipboard.')
    );
    $('btn-logs-download')?.addEventListener('click', downloadCurrentLogs);

    // Visual Cron Manager controls
    $('btn-cron-refresh')?.addEventListener('click', () => fetchCronJobs());
    $('btn-cron-add')?.addEventListener('click', () => openCronEditModal(null));
    $('select-cron-preset')?.addEventListener('change', (e) => {
      const val = e.currentTarget.value;
      const inp = $('input-cron-schedule');
      if (val && inp) inp.value = val;
    });
    $('input-cron-schedule')?.addEventListener('input', (e) => {
      const val = (e.currentTarget.value || '').trim().replace(/\s+/g, ' ');
      const presetSel = $('select-cron-preset');
      if (presetSel) {
        presetSel.value = CRON_PRESETS.has(val) ? val : '';
      }
    });
    $('form-cron-edit')?.addEventListener('submit', handleCronEditSubmit);
    $('btn-close-cron-edit')?.addEventListener('click', closeCronEditModal);
    $('btn-cancel-cron-edit')?.addEventListener('click', closeCronEditModal);
    $('modal-cron-edit')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeCronEditModal();
    });

    // Active Ports Inspector & Login Session Manager
    $('btn-ports-refresh')?.addEventListener('click', () => fetchActivePorts());
    $('input-ports-filter')?.addEventListener('input', (e) => {
      state.ports.filterQuery = e.currentTarget.value || '';
      renderActivePortsTable();
    });
    $('btn-sessions-refresh')?.addEventListener('click', () => fetchAuthSessions());
    $('btn-sessions-revoke-others')?.addEventListener('click', () => confirmRevokeSessions(true));
    $('btn-sessions-revoke-all')?.addEventListener('click', () => confirmRevokeSessions(false));

    // Generic confirmation modal
    $('btn-close-confirm')?.addEventListener('click', closeGenericConfirmModal);
    $('btn-cancel-confirm')?.addEventListener('click', closeGenericConfirmModal);
    $('btn-ok-confirm')?.addEventListener('click', handleGenericConfirmOk);
    $('modal-confirm')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeGenericConfirmModal();
    });

    $('btn-check-update')?.addEventListener('click', handleCheckUpdate);
    $('btn-apply-update')?.addEventListener('click', openUpdateModal);

    $('btn-hermes-doctor')?.addEventListener('click', (e) =>
      runSystemAction('hermes-doctor', 'Hermes Doctor', e.currentTarget)
    );
    $('btn-hermes-update')?.addEventListener('click', (e) =>
      runSystemAction('hermes-update', 'Update Hermes', e.currentTarget)
    );
    $('btn-reboot-server')?.addEventListener('click', openRebootModal);

    // Modals
    $('form-login')?.addEventListener('submit', handleLoginSubmit);

    $('btn-close-output')?.addEventListener('click', closeOutputModal);
    $('btn-close-output-footer')?.addEventListener('click', closeOutputModal);
    $('btn-copy-output')?.addEventListener('click', () =>
      copyTextToClipboard($('modal-output-body')?.textContent || '', 'Keluaran disalin ke clipboard.')
    );
    $('modal-output')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeOutputModal();
    });

    $('btn-close-update')?.addEventListener('click', closeUpdateModal);
    $('btn-cancel-update')?.addEventListener('click', closeUpdateModal);
    $('btn-confirm-update')?.addEventListener('click', handleConfirmUpdate);
    $('modal-update')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeUpdateModal();
    });

    $('btn-close-reboot')?.addEventListener('click', closeRebootModal);
    $('btn-cancel-reboot')?.addEventListener('click', closeRebootModal);
    $('btn-confirm-reboot')?.addEventListener('click', handleConfirmReboot);
    $('modal-reboot')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeRebootModal();
    });

    // Global keyboard shortcuts (Tab trap in modals, Escape closes non-auth modals, Ctrl+S saves text editor)
    document.addEventListener('keydown', (e) => {
      handleModalFocusTrap(e);
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        if (state.files.preview.open && state.files.preview.mode === 'text' && !state.files.preview.truncated) {
          e.preventDefault();
          handleSaveFileEditor();
          return;
        }
      }
      if (e.key === 'Escape') {
        if (isMobileViewport() && $('app-sidebar')?.classList.contains('is-open')) {
          closeMobileDrawer(true);
          return;
        }
        closeOutputModal();
        closeUpdateModal();
        closeRebootModal();
        closeMkdirModal();
        closeNewFileModal();
        closeRenameModal();
        closeFileDeleteModal();
        closeFilePreviewModal();
        closeFileCompressModal();
        closeFileExtractModal();
        closeBackupInspectModal();
        closeEventsModal();
        closeDockerConfirmModal();
        closeCronEditModal();
        closeSiteDeployModal();
        closeGenericConfirmModal();
      }
    });

    // Resume polling cleanly when tab regains focus
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && (!state.authRequired || state.authenticated)) {
        if (state.activeView === 'overview' || state.activeView === 'power') {
          fetchOverview(true);
        }
        fetchEvents(true);
      }
    });
  }

  async function bootstrapData() {
    const initialHash = window.location.hash.replace(/^#/, '');
    const startView = VALID_VIEWS.has(initialHash) ? initialHash : 'overview';
    switchView(startView, false);
    if (startView !== 'overview') {
      fetchOverview(true);
    }
    fetchEvents(true);
    fetchHealthVersion();
    startPolling();
  }

  async function init() {
    initTheme();
    const toggleBtn = $('btn-menu-toggle');
    if (toggleBtn) {
      toggleBtn.setAttribute('aria-expanded', isMobileViewport() ? 'false' : 'true');
    }
    bindEvents();
    const ok = await checkAuthStatus();
    if (ok) {
      await bootstrapData();
    }
  }

  document.addEventListener('DOMContentLoaded', init);
})();
