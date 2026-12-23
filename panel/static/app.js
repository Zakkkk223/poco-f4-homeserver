/* ==========================================================================
   POCO Panel — Vanilla ES6 Frontend Controller
   Zero-build PWA for POCO F4 munch Android Home Server
   ========================================================================== */

(() => {
  'use strict';

  const POLL_INTERVAL_MS = 3000;
  const LOG_SOURCES = new Set([
    'hermes-webui',
    'hermes-gateway',
    '9router',
    'uptime-kuma',
    'backup',
    'docker-maintenance',
    'poco-panel',
  ]);

  const PROFILE_LABELS = {
    0: 'Hemat Daya',
    1: 'Seimbang',
    2: 'Performa',
  };

  const state = {
    activeView: 'overview',
    authenticated: true,
    authRequired: false,
    overview: null,
    powerConfigLoaded: false,
    servicesLoaded: false,
    maintenanceLoaded: false,
    linksEditorOpen: false,
    pollTimer: null,
    overviewInFlight: false,
    isDisconnected: false,
    busyPowerControl: false,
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
    return `${mins} menit`;
  }

  function formatBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function formatMb(mb) {
    const n = Number(mb) || 0;
    if (n >= 1024) return `${(n / 1024).toFixed(2)} GB`;
    return `${n.toFixed(1)} MB`;
  }

  function formatTimestamp(isoStr) {
    if (!isoStr) return '--';
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) return isoStr;
    return d.toLocaleString('id-ID', {
      year: 'numeric',
      month: 'short',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  }

  function nowTimeLabel() {
    return new Date().toLocaleTimeString('id-ID', {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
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
    el.style.width = `${clamped.toFixed(1)}%`;
    el.classList.remove('progress-fill--emerald', 'progress-fill--amber', 'progress-fill--red');
    const cls = forceClass !== null ? forceClass : progressColorClass(clamped);
    if (cls) el.classList.add(cls);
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

  /* ------------------------------------------------------------------------
     Toast Notification System
     ------------------------------------------------------------------------ */
  function showToast(message, type = 'info', durationMs = 4200) {
    const container = $('toast-container');
    if (!container) return;

    const toast = document.createElement('div');
    toast.className = `toast toast--${type}`;
    toast.setAttribute('role', 'status');

    const msgSpan = document.createElement('span');
    msgSpan.textContent = message;

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'toast-close';
    closeBtn.setAttribute('aria-label', 'Tutup notifikasi');
    closeBtn.textContent = '×';

    const remove = () => {
      if (toast.parentNode) toast.parentNode.removeChild(toast);
    };

    closeBtn.addEventListener('click', remove);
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

    const dotClass = connected ? 'status-dot status-dot--emerald' : 'status-dot status-dot--red';
    if (dotSide) dotSide.className = dotClass;
    if (dotMob) dotMob.className = dotClass;
    if (textSide) textSide.textContent = connected ? 'Terhubung' : 'Terputus';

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
    } catch (err) {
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
    const modal = $('modal-login');
    if (!modal) return;
    modal.hidden = false;
    const input = $('input-login-password');
    if (input) {
      window.setTimeout(() => input.focus(), 40);
    }
  }

  function closeLoginModal() {
    const modal = $('modal-login');
    if (modal) modal.hidden = true;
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
     Navigation & View Switching
     ------------------------------------------------------------------------ */
  const VALID_VIEWS = new Set(['overview', 'power', 'services', 'maintenance']);

  function switchView(viewName, updateHash = true) {
    if (!VALID_VIEWS.has(viewName)) viewName = 'overview';
    state.activeView = viewName;

    // Update view panels
    document.querySelectorAll('.view-section').forEach((sec) => {
      sec.classList.toggle('is-active', sec.id === `view-${viewName}`);
    });

    // Sync desktop sidebar & mobile bottom tabs
    document.querySelectorAll('[data-view]').forEach((btn) => {
      const isActive = btn.dataset.view === viewName;
      btn.classList.toggle('is-active', isActive);
      btn.setAttribute('aria-selected', isActive ? 'true' : 'false');
    });

    if (updateHash && window.location.hash !== `#${viewName}`) {
      window.history.replaceState(null, '', `#${viewName}`);
    }

    if (!state.authenticated && state.authRequired) return;

    // Trigger relevant data fetches on tab entry
    if (viewName === 'overview') {
      fetchOverview();
    } else if (viewName === 'power') {
      fetchOverview();
      if (!state.powerConfigLoaded) fetchPowerConfig();
    } else if (viewName === 'services') {
      fetchServices();
    } else if (viewName === 'maintenance') {
      fetchBackups();
      fetchLogs();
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
     Renderers: Overview & Power Telemetry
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

    setText('power-voltage', `${volt} mV`);
    setText('power-current', `${curr} mA`);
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
        }
      });
    }
  }

  function renderQuickLinks(links) {
    if (!links) return;

    const entries = [
      { key: 'hermes_webui', anchorId: 'link-hermes-webui', displayId: 'url-display-hermes', inputId: 'input-url-hermes' },
      { key: 'nine_router', anchorId: 'link-nine-router', displayId: 'url-display-ninerouter', inputId: 'input-url-ninerouter' },
      { key: 'uptime_kuma', anchorId: 'link-uptime-kuma', displayId: 'url-display-uptimekuma', inputId: 'input-url-uptimekuma' },
    ];

    entries.forEach(({ key, anchorId, displayId, inputId }) => {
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

    if (!state.linksEditorOpen) {
      const hostInp = $('input-tailnet-host');
      if (hostInp) hostInp.value = links.tailnet_host || '';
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
    setText('metric-ram-used', `${Math.round(ramUsed)} MB`);
    setText('metric-ram-total', `dari ${Math.round(ramTotal)} MB`);
    setText('metric-ram-pct', `${ramPct.toFixed(1)}%`);
    setProgressBar('bar-ram', ramPct);

    // ZRAM
    const zramUsed = Number(data.zram?.used_mb ?? 0);
    const zramTotal = Number(data.zram?.total_mb ?? 0);
    const zramPct = Number(data.zram?.percent ?? 0);
    const zramAlgo = data.zram?.algo || 'zstd';
    setText('metric-zram-used', `${Math.round(zramUsed)} MB`);
    setText('metric-zram-total', `dari ${Math.round(zramTotal)} MB (${zramPct.toFixed(1)}%)`);
    setText('metric-zram-algo', zramAlgo);
    setProgressBar('bar-zram', zramPct);

    // Disk UFS
    const diskUsed = Number(data.disk?.used_gb ?? 0);
    const diskTotal = Number(data.disk?.total_gb ?? 0);
    const diskPct = Number(data.disk?.percent ?? 0);
    setText('metric-disk-used', `${diskUsed.toFixed(1)} GB`);
    setText('metric-disk-total', `dari ${diskTotal.toFixed(1)} GB`);
    setText('metric-disk-pct', `${diskPct.toFixed(1)}%`);
    setProgressBar('bar-disk', diskPct);

    // Network Summary
    const rxMb = Number(data.network?.rx_mb ?? 0);
    const txMb = Number(data.network?.tx_mb ?? 0);
    setText('summary-net-io', `↓ ${formatMb(rxMb)}  ↑ ${formatMb(txMb)}`);
    const ipParts = [tsIp ? `TS ${tsIp}` : null, wifiIp ? `Wi-Fi ${wifiIp}` : null].filter(Boolean);
    setText('summary-net-ips', ipParts.length ? ipParts.join(' · ') : '--');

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
      if ($('input-url-hermes')) $('input-url-hermes').value = l.hermes_webui || '';
      if ($('input-url-ninerouter')) $('input-url-ninerouter').value = l.nine_router || '';
      if ($('input-url-uptimekuma')) $('input-url-uptimekuma').value = l.uptime_kuma || '';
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
    if ($('input-url-hermes')) $('input-url-hermes').value = `https://${rawHost}`;
    if ($('input-url-ninerouter')) $('input-url-ninerouter').value = `https://${rawHost}:8443`;
    if ($('input-url-uptimekuma')) $('input-url-uptimekuma').value = `https://${rawHost}:9443`;
    showToast('URL Tailnet diisi otomatis berdasarkan host.', 'info');
  }

  async function handleSaveLinks(event) {
    event.preventDefault();
    const errEl = $('links-error-msg');
    const saveBtn = $('btn-save-links');
    if (errEl) errEl.hidden = true;

    const rawTailnet = ($('input-tailnet-host')?.value || '').trim();
    const rawHermes = ($('input-url-hermes')?.value || '').trim();
    const rawNineRouter = ($('input-url-ninerouter')?.value || '').trim();
    const rawUptimeKuma = ($('input-url-uptimekuma')?.value || '').trim();

    for (const [label, val] of [
      ['URL Hermes WebUI', rawHermes],
      ['URL 9Router Dashboard', rawNineRouter],
      ['URL Uptime Kuma', rawUptimeKuma],
    ]) {
      if (val && !safeHttpUrl(val)) {
        if (errEl) {
          errEl.textContent = `${label} harus diawali http:// atau https://`;
          errEl.hidden = false;
        }
        return;
      }
    }

    const payload = {};
    if (rawTailnet) payload.tailnet_host = rawTailnet;
    if (rawHermes) payload.hermes_webui = rawHermes;
    if (rawNineRouter) payload.nine_router = rawNineRouter;
    if (rawUptimeKuma) payload.uptime_kuma = rawUptimeKuma;

    if (Object.keys(payload).length === 0) {
      if (errEl) {
        errEl.textContent = 'Isi minimal satu field Host Tailnet atau URL layanan.';
        errEl.hidden = false;
      }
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
      if (errEl) {
        errEl.textContent = err.message;
        errEl.hidden = false;
      }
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
        : '123456:ABC-DEF...';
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
      return;
    }
    if (Number.isNaN(pausePct) || pausePct < 40 || pausePct > 85) {
      showFormError(errEl, 'Batas Bypass harus antara 40% dan 85%.');
      return;
    }
    if (resumePct >= pausePct) {
      showFormError(errEl, 'Batas Mulai Cas harus lebih kecil dari Batas Bypass.');
      return;
    }
    if (Number.isNaN(maxTempC) || maxTempC < 35 || maxTempC > 50) {
      showFormError(errEl, 'Batas Suhu Alert harus antara 35°C dan 50°C.');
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

  function showFormError(el, msg) {
    if (!el) return;
    el.textContent = msg;
    el.hidden = false;
  }

  /* ------------------------------------------------------------------------
     Services & Docker View
     ------------------------------------------------------------------------ */
  function resolveSystemdLogSource(unitName) {
    if (LOG_SOURCES.has(unitName)) return unitName;
    if (unitName === 'docker') return 'docker-maintenance';
    return null;
  }

  function renderSystemdTable(units) {
    const tbody = $('systemd-tbody');
    if (!tbody) return;
    tbody.innerHTML = '';

    if (!Array.isArray(units) || units.length === 0) {
      tbody.innerHTML = '<tr><td colspan="4" class="table-empty">Tidak ada unit systemd yang terdaftar.</td></tr>';
      setText('systemd-count-badge', '0 aktif');
      return;
    }

    const activeCount = units.filter((u) => u.active).length;
    setText('systemd-count-badge', `${activeCount}/${units.length} aktif`);

    units.forEach((unit) => {
      const tr = document.createElement('tr');

      // Name + description cell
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

      // Status cell
      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const statusWrap = document.createElement('span');
      statusWrap.className = 'svc-status-cell';
      const dot = document.createElement('span');
      dot.className = `status-dot ${unit.active ? 'status-dot--emerald' : 'status-dot--red'}`;
      const stText = document.createElement('span');
      stText.className = 'mono';
      stText.textContent = unit.status || (unit.active ? 'active' : 'inactive');
      statusWrap.appendChild(dot);
      statusWrap.appendChild(stText);
      tdStatus.appendChild(statusWrap);

      // Memory cell
      const tdMem = document.createElement('td');
      tdMem.setAttribute('data-label', 'Memori');
      tdMem.className = 'mono';
      tdMem.textContent = unit.memory_mb > 0 ? `${Number(unit.memory_mb).toFixed(1)} MB` : '0.0 MB';

      // Actions cell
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
      tbody.innerHTML = '<tr><td colspan="4" class="table-empty">Tidak ada container Docker ditemukan.</td></tr>';
      setText('docker-count-badge', '0 berjalan');
      return;
    }

    const runningCount = containers.filter((c) => String(c.state || '').toLowerCase() === 'running').length;
    setText('docker-count-badge', `${runningCount}/${containers.length} berjalan`);

    containers.forEach((ctr) => {
      const tr = document.createElement('tr');
      const isRunning = String(ctr.state || '').toLowerCase() === 'running';

      // Name + image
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

      // Status
      const tdStatus = document.createElement('td');
      tdStatus.setAttribute('data-label', 'Status');
      const statusWrap = document.createElement('span');
      statusWrap.className = 'svc-status-cell';
      const dot = document.createElement('span');
      dot.className = `status-dot ${isRunning ? 'status-dot--emerald' : 'status-dot--red'}`;
      const stText = document.createElement('span');
      stText.textContent = ctr.status || ctr.state || '--';
      statusWrap.appendChild(dot);
      statusWrap.appendChild(stText);
      tdStatus.appendChild(statusWrap);

      // Ports
      const tdPorts = document.createElement('td');
      tdPorts.setAttribute('data-label', 'Port');
      tdPorts.className = 'mono';
      tdPorts.textContent = ctr.ports || '--';

      // Actions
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

  function createActionBtn(id, label, className, onClick) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.id = id;
    btn.className = className;
    btn.textContent = label;
    btn.addEventListener('click', onClick);
    return btn;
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
      btnEl.textContent = '...';
    }

    try {
      await apiRequest(`/api/services/${kind}/${encodeURIComponent(name)}/${action}`, {
        method: 'POST',
      });
      const verb = action === 'start' ? 'dijalankan' : action === 'stop' ? 'dihentikan' : 'di-restart';
      showToast(`${kind === 'docker' ? 'Container' : 'Layanan'} ${name} berhasil ${verb}.`, 'success');
      await fetchServices();
    } catch (err) {
      showToast(err.message || `Gagal menjalankan ${action} pada ${name}.`, 'error');
      if (btnEl) {
        btnEl.disabled = false;
        btnEl.textContent = origText;
      }
    }
  }

  /* ------------------------------------------------------------------------
     Backup, Logs & Maintenance Actions
     ------------------------------------------------------------------------ */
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
      tbody.innerHTML = '<tr><td colspan="3" class="table-empty">Belum ada arsip backup ditemukan.</td></tr>';
      return;
    }

    backups.forEach((item) => {
      const tr = document.createElement('tr');

      const tdFile = document.createElement('td');
      tdFile.className = 'cell-primary mono';
      tdFile.textContent = item.filename || '--';

      const tdSize = document.createElement('td');
      tdSize.setAttribute('data-label', 'Ukuran');
      tdSize.className = 'mono';
      tdSize.textContent = formatBytes(item.size_bytes);

      const tdTime = document.createElement('td');
      tdTime.setAttribute('data-label', 'Waktu');
      tdTime.className = 'mono';
      tdTime.textContent = formatTimestamp(item.modified_iso);

      tr.appendChild(tdFile);
      tr.appendChild(tdSize);
      tr.appendChild(tdTime);
      tbody.appendChild(tr);
    });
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

  async function fetchLogs() {
    const source = $('select-log-source')?.value || 'hermes-webui';
    const lines = parseInt($('select-log-lines')?.value || '100', 10);
    const viewer = $('log-viewer-output');
    if (viewer) viewer.textContent = `Memuat log ${source}...`;

    try {
      const data = await apiRequest(`/api/logs?source=${encodeURIComponent(source)}&lines=${lines}`);
      const list = Array.isArray(data?.lines) ? data.lines : [];
      setText('log-line-count', `${list.length} baris`);
      if (viewer) {
        viewer.textContent = list.length ? list.join('\n') : '(Tidak ada entri log untuk sumber ini)';
        viewer.scrollTop = viewer.scrollHeight;
      }
    } catch (err) {
      setText('log-line-count', 'Error');
      if (viewer) viewer.textContent = `Gagal memuat log: ${err.message}`;
      showToast(err.message || 'Gagal mengambil log.', 'error');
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
    const modal = $('modal-output');
    if (modal) modal.hidden = false;
  }

  function closeOutputModal() {
    const modal = $('modal-output');
    if (modal) modal.hidden = true;
  }

  async function openQuickLogModal(source, title) {
    openOutputModal(title, `Sumber: ${source} (100 baris terakhir)`, 'Memuat log...');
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
      triggerBtn.textContent = 'Memproses...';
    }

    try {
      const res = await apiRequest(`/api/actions/${action}`, {
        method: 'POST',
        body,
      });
      const ts = res?.timestamp ? formatTimestamp(res.timestamp) : nowTimeLabel();
      const statusLabel = res?.ok === false ? 'Selesai dengan peringatan' : 'Berhasil';
      showToast(`${title}: ${statusLabel}.`, res?.ok === false ? 'warning' : 'success');
      openOutputModal(title, `${statusLabel} · ${ts}`, res?.output || 'Perintah selesai dijalankan.');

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
    const modal = $('modal-reboot');
    if (modal) modal.hidden = false;
  }

  function closeRebootModal() {
    const modal = $('modal-reboot');
    if (modal) modal.hidden = true;
  }

  async function handleConfirmReboot() {
    const confirmBtn = $('btn-confirm-reboot');
    await runSystemAction('reboot', 'Reboot Server', confirmBtn, { confirm: true });
    closeRebootModal();
  }

  /* ------------------------------------------------------------------------
     Polling Lifecycle (3s Live Telemetry on Overview & Power)
     ------------------------------------------------------------------------ */
  function startPolling() {
    if (state.pollTimer) window.clearInterval(state.pollTimer);
    state.pollTimer = window.setInterval(() => {
      if (document.hidden) return;
      if (state.authRequired && !state.authenticated) return;
      if (state.activeView === 'overview' || state.activeView === 'power') {
        fetchOverview(true);
      }
    }, POLL_INTERVAL_MS);
  }

  /* ------------------------------------------------------------------------
     Event Binding & Initialization
     ------------------------------------------------------------------------ */
  function bindEvents() {
    // Tab navigation (both desktop sidebar & mobile bottom bar)
    document.querySelectorAll('[data-view]').forEach((btn) => {
      btn.addEventListener('click', () => switchView(btn.dataset.view));
    });

    // Manual refresh buttons
    $('btn-refresh-overview')?.addEventListener('click', () => {
      fetchOverview(false);
    });
    $('btn-mobile-refresh')?.addEventListener('click', () => {
      if (state.activeView === 'services') fetchServices();
      else if (state.activeView === 'maintenance') {
        fetchBackups();
        fetchLogs();
      } else {
        fetchOverview(false);
      }
    });

    // Quick Launch unconfigured link guard
    ['link-hermes-webui', 'link-nine-router', 'link-uptime-kuma'].forEach((id) => {
      $(id)?.addEventListener('click', (e) => {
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
    $('form-links')?.addEventListener('submit', handleSaveLinks);

    // Power & Kernel controls
    $('switch-bypass-charging')?.addEventListener('click', toggleBypassCharging);
    $('switch-fast-charge')?.addEventListener('click', toggleFastCharge);
    [0, 1, 2].forEach((p) => {
      $(`profile-btn-${p}`)?.addEventListener('click', () => setKiProfile(p));
    });
    $('form-power-config')?.addEventListener('submit', handleSavePowerConfig);

    // Services & Docker toolbar
    $('btn-refresh-services')?.addEventListener('click', () => fetchServices());
    $('btn-update-stack')?.addEventListener('click', (e) =>
      runSystemAction('update-stack', 'Update Stack Docker', e.currentTarget)
    );
    $('btn-docker-prune')?.addEventListener('click', (e) =>
      runSystemAction('docker-prune', 'Bersihkan Cache Docker', e.currentTarget)
    );

    // Backup, Logs & Maintenance
    $('btn-backup-now')?.addEventListener('click', (e) =>
      runSystemAction('backup-now', 'Backup Sekarang', e.currentTarget)
    );
    $('select-log-source')?.addEventListener('change', () => fetchLogs());
    $('select-log-lines')?.addEventListener('change', () => fetchLogs());
    $('btn-refresh-logs')?.addEventListener('click', () => fetchLogs());
    $('btn-copy-logs')?.addEventListener('click', () =>
      copyTextToClipboard($('log-viewer-output')?.textContent || '', 'Log berhasil disalin ke clipboard.')
    );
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

    $('btn-close-reboot')?.addEventListener('click', closeRebootModal);
    $('btn-cancel-reboot')?.addEventListener('click', closeRebootModal);
    $('btn-confirm-reboot')?.addEventListener('click', handleConfirmReboot);
    $('modal-reboot')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) closeRebootModal();
    });

    // Global keyboard Escape closes non-auth modals
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        closeOutputModal();
        closeRebootModal();
      }
    });

    // Resume polling cleanly when tab regains focus
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && (!state.authRequired || state.authenticated)) {
        if (state.activeView === 'overview' || state.activeView === 'power') {
          fetchOverview(true);
        }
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
    startPolling();
  }

  async function init() {
    bindEvents();
    const ok = await checkAuthStatus();
    if (ok) {
      await bootstrapData();
    }
  }

  document.addEventListener('DOMContentLoaded', init);
})();
