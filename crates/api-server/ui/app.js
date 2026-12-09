/* DeviceLab operator console.
 *
 * Plain browser ES2020: no build step, no dependencies, no network. The server
 * embeds this file, so it must parse on the oldest engine the project targets.
 *
 * Everything rendered here comes from the local database or the local build.
 * There is no placeholder health score: a missing measurement renders as a gap.
 */
(() => {
  "use strict";

  // ---------------------------------------------------------------- i18n

  const MESSAGES = Object.create(null);
  const LOCALES = [];
  const S = {
    locale: "en",
    dir: "ltr",
    view: "overview",
    runId: null,
    runs: null,
    runsAt: 0,
    detail: null,
    detailId: null,
    summary: null,
    system: null,
    definitions: null,
    benchmarks: null,
    component: "ALL",
    status: "ALL",
    query: "",
    reportRun: null,
    lastFocus: null,
    loading: false,
  };

  const qs = (selector, scope = document) => scope.querySelector(selector);
  const qsa = (selector, scope = document) => Array.from(scope.querySelectorAll(selector));

  function t(key, fallback) {
    const value = MESSAGES[key];
    if (typeof value === "string" && value.length > 0) return value;
    return fallback === undefined ? key : fallback;
  }

  function esc(value) {
    return String(value === null || value === undefined ? "" : value)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function attr(value) {
    return esc(value);
  }

  // ---------------------------------------------------------------- format

  const HTML_LANG = { ar: "ar", he: "he", fa: "fa", ur: "ur" };

  function fmtDate(iso) {
    if (!iso) return "—";
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return String(iso);
    try {
      return new Intl.DateTimeFormat(HTML_LANG[S.locale] || S.locale, {
        year: "numeric",
        month: "short",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
      }).format(date);
    } catch {
      return date.toISOString();
    }
  }

  function fmtTime(iso) {
    const full = fmtDate(iso);
    return full;
  }

  function fmtNumber(value, digits) {
    if (value === null || value === undefined || Number.isNaN(Number(value))) return "—";
    const n = Number(value);
    const places = digits === undefined ? (Math.abs(n) >= 100 ? 0 : Math.abs(n) >= 1 ? 1 : 2) : digits;
    return new Intl.NumberFormat(HTML_LANG[S.locale] || S.locale, {
      minimumFractionDigits: 0,
      maximumFractionDigits: places,
    }).format(n);
  }

  function pct(value) {
    if (value === null || value === undefined || Number.isNaN(Number(value))) return null;
    return Math.max(0, Math.min(100, Number(value) * 100));
  }

  function fmtDuration(ms) {
    if (ms === null || ms === undefined) return "—";
    const value = Number(ms);
    if (!Number.isFinite(value)) return "—";
    if (value < 1000) return `${value} ms`;
    if (value < 60000) return `${(value / 1000).toFixed(value < 10000 ? 2 : 1)} s`;
    const minutes = Math.floor(value / 60000);
    const seconds = Math.round((value % 60000) / 1000);
    return `${minutes}m ${seconds}s`;
  }

  function shortId(id) {
    if (!id) return "—";
    return id.length > 13 ? `${id.slice(0, 8)}…` : id;
  }

  function shortHash(hash) {
    if (!hash) return "—";
    return hash.length > 18 ? `${hash.slice(0, 16)}…` : hash;
  }

  function isEmpty(value) {
    return value === null || value === undefined || value === "";
  }

  // ---------------------------------------------------------------- status

  const STATUS_KEYS = {
    pass: "status-pass",
    fail: "status-fail",
    warning: "status-warning",
    inconclusive: "status-inconclusive",
    "not-available": "status-not-available",
    "not-tested": "status-not-tested",
  };

  const STATUS_SYMBOL = {
    pass: "P",
    fail: "F",
    warning: "W",
    inconclusive: "?",
    "not-available": "—",
    "not-tested": "·",
  };

  function safeClassToken(value) {
    return String(value || "").toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 48);
  }

  function statusSlug(status) {
    return safeClassToken(String(status || "NOT_TESTED").replaceAll("_", "-")) || "not-tested";
  }

  function statusLabel(status) {
    const slug = statusSlug(status);
    return t(STATUS_KEYS[slug] || "status-not-tested", slug.replace(/-/g, " ").toUpperCase());
  }

  function chip(status, extra = "", hint = "") {
    const slug = statusSlug(status);
    const safeExtra = safeClassToken(extra);
    const title = hint ? ` title="${attr(hint)}"` : "";
    const hintText = hint ? `<span class="sr-only">${esc(hint)}</span>` : "";
    const symbol = STATUS_SYMBOL[slug] || "·";
    const label = esc(statusLabel(status));
    return `<span class="chip ${slug} ${safeExtra}"${title}><span class="sym" aria-hidden="true">${symbol}</span>${label}${hintText}</span>`;
  }

  function lampTone(status) {
    const slug = statusSlug(status);
    if (slug === "pass") return "pass";
    if (slug === "fail") return "fail";
    if (slug === "warning") return "warning";
    if (slug === "inconclusive") return "inconclusive";
    return "";
  }

  const COMPONENT_KEYS = {
    CPU: "component-cpu",
    GPU: "component-gpu",
    RAM: "component-ram",
    STORAGE: "component-storage",
    BATTERY: "component-battery",
    DISPLAY: "component-display",
    AUDIO: "component-audio",
    CAMERA: "component-camera",
    NETWORK: "component-network",
    PORTS: "component-ports",
    THERMAL: "component-thermal",
    SENSORS: "component-sensors",
    SYSTEM: "component-system",
    OTHER: "component-other",
  };

  function componentLabel(component) {
    const key = COMPONENT_KEYS[component];
    if (!key) return String(component || "—");
    return t(key, String(component));
  }

  const GRADE_KEYS = {
    Excellent: "grade-excellent",
    Good: "grade-good",
    Acceptable: "grade-acceptable",
    NeedsReview: "grade-needs-review",
    HighRisk: "grade-high-risk",
    NotAssessable: "grade-not-assessable",
  };

  function gradeLabel(grade) {
    const key = GRADE_KEYS[grade];
    return key ? t(key, grade) : String(grade || "—");
  }

  function componentTone(results) {
    if (!results || results.length === 0) return "not-tested";
    const counts = countStatuses(results);
    if (counts.FAIL) return "fail";
    if (counts.WARNING) return "warning";
    if (counts.INCONCLUSIVE) return "inconclusive";
    if (counts.PASS && !counts.NOT_AVAILABLE && !counts.NOT_TESTED) return "pass";
    if (counts.PASS) return "pass";
    if (counts.NOT_AVAILABLE) return "not-available";
    return "not-tested";
  }

  function countStatuses(results) {
    const counts = {
      PASS: 0,
      FAIL: 0,
      WARNING: 0,
      INCONCLUSIVE: 0,
      NOT_AVAILABLE: 0,
      NOT_TESTED: 0,
    };
    for (const result of results || []) {
      if (counts[result.status] === undefined) counts[result.status] = 0;
      counts[result.status] += 1;
    }
    return counts;
  }

  // ---------------------------------------------------------------- api

  async function api(path) {
    const response = await fetch(path, { headers: { accept: "application/json" } });
    if (!response.ok) {
      let detail = "";
      try {
        const body = await response.json();
        detail = body.error || body.message || "";
      } catch {
        detail = "";
      }
      throw new Error(`${response.status}${detail ? ` — ${detail}` : ""}`);
    }
    return response.json();
  }

  function toast(message) {
    const node = qs("#toast");
    if (!node) return;
    node.textContent = message;
    node.classList.add("show");
    window.clearTimeout(toast.timer);
    toast.timer = window.setTimeout(() => node.classList.remove("show"), 6000);
  }

  function errorPanel(error, retryView) {
    return `<div class="panel"><div class="panel-body">
      <div class="empty" role="alert">
        <strong>${esc(t("common-error", "The console could not read the inspection store."))}</strong>
        <span>${esc(error.message || String(error))}</span>
        <button class="btn" type="button" data-action="retry" data-view="${attr(retryView)}">${esc(
          t("action-retry", "Retry"),
        )}</button>
      </div>
    </div></div>`;
  }

  // ---------------------------------------------------------------- styles

  function hydrateMeters(scope = document) {
    qsa("[data-gauge]", scope).forEach((node) => {
      const raw = Number(node.dataset.gauge);
      const value = Number.isFinite(raw) ? Math.max(0, Math.min(100, raw)) : 0;
      node.style.setProperty("--v", String(value));
      if (!node.hasAttribute("role")) node.setAttribute("role", "img");
      const label = node.dataset.gaugeLabel;
      if (label) node.setAttribute("aria-label", `${label}: ${Math.round(value)}%`);
    });
    qsa("[data-meter]", scope).forEach((node) => {
      const raw = Number(node.dataset.meter);
      const value = Number.isFinite(raw) ? Math.max(0, Math.min(100, raw)) : 0;
      node.style.width = `${value}%`;
      if (value < 40) node.parentElement.classList.add("low");
    });
  }

  // ---------------------------------------------------------------- nav

  const VIEWS = [
    { id: "overview", num: "01", key: "nav-overview", fallback: "Overview" },
    { id: "diagnostic", num: "02", key: "nav-diagnostics", fallback: "Diagnostics" },
    { id: "reports", num: "03", key: "nav-reports", fallback: "Reports" },
    { id: "catalogue", num: "04", key: "nav-catalogue", fallback: "Test catalogue" },
    { id: "benchmarks", num: "05", key: "nav-benchmarks", fallback: "Benchmarks" },
    { id: "languages", num: "06", key: "nav-languages", fallback: "Languages" },
    { id: "about", num: "07", key: "nav-about", fallback: "About" },
  ];

  function renderRail() {
    const rail = qs("#rail");
    const restoreFocus = document.activeElement?.classList.contains("rail-btn") || false;
    const focusedView = restoreFocus ? document.activeElement.dataset.view : null;
    rail.innerHTML = VIEWS.map(
      (view) => `<li class="rail-item"><button class="rail-btn" type="button" data-view="${view.id}"
        ${S.view === view.id ? 'aria-current="page"' : ""}>
        <span class="rail-num" aria-hidden="true">${view.num}</span>
        <span>${esc(t(view.key, view.fallback))}</span>
        <span class="rail-dot" aria-hidden="true"></span>
      </button></li>`,
    ).join("");
    qsa("[data-view]", rail).forEach((button) => {
      button.addEventListener("click", () => go(button.dataset.view));
    });
    if (restoreFocus && focusedView) {
      const button = qsa("[data-view]", rail).find((candidate) => candidate.dataset.view === focusedView);
      if (button) button.focus({ preventScroll: true });
    }
  }

  // ---------------------------------------------------------------- routing

  function parseHash() {
    const raw = String(window.location.hash || "").replace(/^#\/?/, "");
    const [view, ...rest] = raw.split("/");
    if (!view) return { view: "overview", param: null };
    const known = VIEWS.find((candidate) => candidate.id === view);
    return { view: known ? view : "overview", param: rest.join("/") || null };
  }

  function go(view, param) {
    const next = param ? `#/${view}/${param}` : `#/${view}`;
    if (window.location.hash === next) {
      route();
      return;
    }
    window.location.hash = next;
  }

  async function route() {
    const { view, param } = parseHash();
    S.view = view;
    if (view === "diagnostic" && param) S.runId = param;
    renderRail();
    await render();
  }

  // ---------------------------------------------------------------- boot

  async function boot() {
    // `?theme=light&locale=ar` renders a specific presentation. It exists so
    // documentation screenshots are reproducible, and it is never required.
    const params = new URLSearchParams(window.location.search);
    const themeParam = params.get("theme");
    const localeParam = params.get("locale");
    const stored = safeLocal("devicelab.locale");
    const browser = (navigator.languages && navigator.languages[0]) || navigator.language || "en";
    const initial = localeParam || stored || browser.split("-")[0] || "en";

    const theme = themeParam === "light" || themeParam === "dark" ? themeParam : safeLocal("devicelab.theme") || "dark";
    applyTheme(theme);
    await loadLocaleIndex();
    await loadLocale(initial);
    try {
      S.system = await api("/api/system");
      qs("#app-version").textContent = `v${S.system.version} · api ${S.system.api}`;
      // The header plate is global: load the newest inspection once even when
      // the first view is the catalogue or the language table.
      S.summary = await api("/api/summary");
      if (S.summary.latest_run) {
        S.detail = await api(`/api/runs/${encodeURIComponent(S.summary.latest_run.id)}`);
        S.detailId = S.summary.latest_run.id;
      }
    } catch (error) {
      toast(String(error.message || error));
    }
    bindChrome();
    if (!routerBound) {
      routerBound = true;
      window.addEventListener("hashchange", route);
    }
    await route();
  }

  function safeLocal(key) {
    try {
      return window.localStorage.getItem(key);
    } catch {
      return null;
    }
  }

  function storeLocal(key, value) {
    try {
      window.localStorage.setItem(key, value);
    } catch {
      /* private mode: the preference simply does not persist */
    }
  }

  async function loadLocaleIndex() {
    try {
      const locales = await api("/api/locales");
      localeLoadError = null;
      LOCALES.length = 0;
      (locales || []).forEach((locale) => LOCALES.push(locale));
      const select = qs("#locale-select");
      if (select) {
        const options = [];
        for (const locale of locales || []) {
          const code = String(locale.code || "");
          const option = document.createElement("option");
          option.value = code;
          option.lang = code;
          option.textContent = `${locale.native_name || ""} · ${code.toUpperCase()}`;
          options.push(option);
        }
        select.replaceChildren(...options);
        select.value = S.locale;
      }
      return true;
    } catch (error) {
      localeLoadError = String(error.message || error);
      toast(localeLoadError);
      return false;
    }
  }

  let localeRequest = 0;
  let localeLoadError = null;

  async function loadLocale(code) {
    const request = ++localeRequest;
    let payload;
    try {
      payload = await api(`/api/i18n/${encodeURIComponent(code)}`);
    } catch (error) {
      if (request !== localeRequest) return false;
      try {
        payload = await api("/api/i18n/en");
      } catch {
        throw error;
      }
    }
    if (request !== localeRequest) return false;
    for (const key of Object.keys(MESSAGES)) delete MESSAGES[key];
    Object.assign(MESSAGES, payload.messages || {});
    S.locale = payload.code;
    S.dir = payload.direction === "rtl" || payload.direction === "Rtl" ? "rtl" : "ltr";
    document.documentElement.lang = S.locale;
    document.documentElement.dir = S.dir;
    const select = qs("#locale-select");
    if (select) select.value = S.locale;
    storeLocal("devicelab.locale", S.locale);
    applyStaticText();
    applyTheme(document.documentElement.dataset.theme === "light" ? "light" : "dark");
    return true;
  }

  function applyStaticText() {
    qsa("[data-i18n]").forEach((node) => {
      const key = node.dataset.i18n;
      const value = MESSAGES[key];
      if (typeof value === "string" && value.length > 0) node.textContent = value;
    });
    const brandSub = qs("#brand-sub");
    if (brandSub) brandSub.textContent = t("app-tagline", "Hardware diagnostics");
    const skip = qs(".skip");
    if (skip) skip.textContent = t("common-skip", "Skip to content");
    const rail = qs(".rail");
    if (rail) rail.setAttribute("aria-label", t("nav-sections", "Sections"));
    const languageGroup = qs(".switch");
    if (languageGroup) languageGroup.setAttribute("aria-label", t("settings-language", "Language"));
    document.title = `${t("app-name", "DeviceLab")} — ${t("nav-console", "operator console")}`;
  }

  let chromeBound = false;
  let routerBound = false;
  let localeListenerBound = false;

  function bindChrome() {
    if (chromeBound) return;
    chromeBound = true;
    qs("#theme-toggle").addEventListener("click", () => {
      const current = document.documentElement.dataset.theme === "light" ? "dark" : "light";
      applyTheme(current);
      storeLocal("devicelab.theme", current);
    });
    const skip = qs(".skip");
    if (skip) {
      skip.addEventListener("click", (event) => {
        event.preventDefault();
        main().focus();
      });
    }
    const select = qs("#locale-select");
    if (select && !localeListenerBound) {
      localeListenerBound = true;
      select.addEventListener("change", async () => {
        if (await loadLocale(select.value)) {
          renderRail();
          await render();
        }
      });
    }
  }

  function applyTheme(theme) {
    const current = theme === "light" ? "light" : "dark";
    document.documentElement.dataset.theme = current;
    const button = qs("#theme-toggle");
    if (button) {
      const next = current === "light" ? "dark" : "light";
      const nextLabel = t(`settings-theme-${next}`, next);
      const label = `${t("settings-theme", "Theme")}: ${nextLabel}`;
      button.setAttribute("aria-label", label);
      button.title = label;
    }
  }

  // ---------------------------------------------------------------- render

  let renderToken = 0;

  const FOCUSABLE = "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])";

  function captureRenderFocus() {
    const root = main();
    const active = document.activeElement;
    if (!root || !active || !root.contains(active)) return null;
    const snapshot = {
      id: active.id || "",
      tagName: active.tagName || "",
      name: active.getAttribute("name") || "",
      view: active.dataset.view || "",
      action: active.dataset.action || "",
      component: active.dataset.component || "",
      status: active.dataset.status || "",
      result: active.dataset.result || "",
      selectionStart: null,
      selectionEnd: null,
      selectionDirection: "none",
    };
    if (typeof active.selectionStart === "number") {
      snapshot.selectionStart = active.selectionStart;
      snapshot.selectionEnd = active.selectionEnd;
      snapshot.selectionDirection = active.selectionDirection || "none";
    }
    return snapshot;
  }

  function restoreRenderFocus(snapshot) {
    if (!snapshot) return;
    const root = main();
    if (!root) return;
    const candidates = qsa(FOCUSABLE, root).filter((node) => !node.disabled && !node.hidden);
    let target = null;
    if (snapshot.id) {
      const byId = document.getElementById(snapshot.id);
      if (byId && root.contains(byId)) target = byId;
    }
    const match = (key, value) => value && candidates.find((node) => node.dataset[key] === value);
    target = target || match("result", snapshot.result) || match("component", snapshot.component);
    target = target || match("status", snapshot.status) || match("view", snapshot.view);
    target = target || match("action", snapshot.action);
    if (!target && snapshot.name) target = candidates.find((node) => node.getAttribute("name") === snapshot.name);
    if (!target && snapshot.id) target = candidates.find((node) => node.id === snapshot.id);
    if (!target) return;
    target.focus({ preventScroll: true });
    if (snapshot.selectionStart !== null && typeof target.setSelectionRange === "function") {
      const length = String(target.value || "").length;
      const start = Math.max(0, Math.min(snapshot.selectionStart, length));
      const end = Math.max(start, Math.min(snapshot.selectionEnd === null ? start : snapshot.selectionEnd, length));
      target.setSelectionRange(start, end, snapshot.selectionDirection || "none");
    }
  }

  async function render() {
    const token = ++renderToken;
    const focusSnapshot = captureRenderFocus();
    main().setAttribute("aria-busy", "true");
    main().innerHTML = loadingSheet();
    let html;
    try {
      if (S.view === "overview") html = await renderOverview(token);
      else if (S.view === "diagnostic") html = await renderDiagnostic(token);
      else if (S.view === "reports") html = await renderReports(token);
      else if (S.view === "catalogue") html = await renderCatalogue();
      else if (S.view === "benchmarks") html = await renderBenchmarks();
      else if (S.view === "languages") html = await renderLanguages();
      else html = await renderAbout();
    } catch (error) {
      html = errorPanel(error, S.view);
    }
    if (token !== renderToken) return;
    main().innerHTML = html;
    main().removeAttribute("aria-busy");
    hydrateMeters(main());
    bindView();
    restoreRenderFocus(focusSnapshot);
    updatePlate();
  }

  function main() {
    return qs("#view");
  }

  function loadingSheet() {
    return `<div class="sheet"><p class="loading" role="status"><i></i><i></i><i></i>${esc(
      t("common-loading", "Reading the inspection store"),
    )}</p></div>`;
  }

  function sheetHead(eyebrow, title, subtitle, actions = "") {
    return `<div class="sheet-head reveal">
      <div>
        <p class="eyebrow">${esc(eyebrow)}</p>
        <h1>${esc(title)}</h1>
        <p class="sheet-sub">${esc(subtitle)}</p>
      </div>
      <div class="head-actions">${actions}</div>
    </div>`;
  }

  function refreshButton(view) {
    return `<button class="btn" type="button" data-action="refresh" data-view="${attr(view)}">
      ${esc(t("action-refresh", "Refresh"))}</button>`;
  }

  function updatePlate() {
    const plateDevice = qs("#plate-device");
    const plateRun = qs("#plate-run");
    const plateTime = qs("#plate-time");
    const lamp = qs("#status-lamp");
    const text = qs("#status-text");
    const detail = S.detail;
    if (detail) {
      const device = detail.device || {};
      plateDevice.textContent = [device.manufacturer, device.model].filter(Boolean).join(" ") || "—";
      plateDevice.title = plateDevice.textContent;
      plateRun.textContent = shortId(detail.id);
      plateRun.title = detail.id;
      plateTime.textContent = fmtDate(detail.started_at);
      plateTime.title = detail.started_at;
    } else {
      plateDevice.textContent = "—";
      plateRun.textContent = "—";
      plateTime.textContent = "—";
    }
    const audit = S.summary ? S.summary.audit_valid : null;
    const healthy = audit !== false;
    if (lamp) lamp.classList.toggle("off", !healthy);
    if (text) {
      if (audit === false) {
        text.textContent = t("status-api-degraded", "Audit chain broken");
      } else if (detail) {
        text.textContent = detail.cancelled
          ? t("ov-cancelled", "Cancelled")
          : `${detail.mode} · ${t("ov-recorded", "recorded")}`;
      } else {
        text.textContent = t("status-api-online", "Store reachable");
      }
    }
  }

  // ---------------------------------------------------------------- overview

  function renderOverviewBody(latest) {
    if (!latest || !S.detail) {
      return `<div class="panel reveal"><div class="panel-body">${emptyState(
        t("dash-no-runs", "No inspection has been stored yet."),
        t(
          "dash-start-hint",
          "Run an inspection with persistence enabled, then refresh this console.",
        ),
        "devicelab inspect --db devicelab.db",
      )}</div></div>`;
    }
    return `<div class="grid-main">
      <div class="stack">
        ${specimenPanel(S.detail)}
        ${componentPanel(S.detail)}
        ${resultsPanel(S.detail, { compact: true })}
      </div>
      <div class="stack">
        ${scorePanel(S.detail)}
        ${findingsPanel(S.detail)}
        ${inventoryPanel()}
      </div>
    </div>`;
  }

  async function renderOverview(token) {
    const nextSummary = await api("/api/summary");
    if (token !== renderToken) return "";
    S.summary = nextSummary;
    const latest = S.summary.latest_run;
    if (latest) {
      if (!S.detail || S.detailId !== latest.id) {
        const nextDetail = await api(`/api/runs/${encodeURIComponent(latest.id)}`);
        if (token !== renderToken) return "";
        if (S.summary?.latest_run?.id !== latest.id) return "";
        S.detail = nextDetail;
        S.detailId = latest.id;
      }
    } else {
      S.detail = null;
      S.detailId = null;
    }
    if (token !== renderToken) return "";

    const actions = refreshButton("overview");
    const body = renderOverviewBody(latest);

    return `<div class="sheet">
      ${sheetHead(
        t("nav-console", "Operator console"),
        t("ov-title", "Inspection overview"),
        t(
          "ov-subtitle",
          "The newest stored inspection, read back from the local database with its evidence hashes re-checked.",
        ),
        actions,
      )}
      ${S.summary.audit_valid === false ? auditNotice() : ""}
      ${body}
    </div>`;
  }

  function auditNotice() {
    return `<div class="notice" role="alert"><span class="tag copper">AUDIT</span>
      <span>${esc(
        t("ov-audit-broken", "The audit chain failed verification. Records may have been altered outside the tool."),
      )}</span></div>`;
  }

  function runVerdict(detail) {
    if (detail.cancelled) return "NOT_TESTED";
    const results = detail.results || [];
    if (results.length === 0) return "NOT_TESTED";
    const counts = countStatuses(results);
    if (counts.FAIL) return "FAIL";
    if (counts.WARNING) return "WARNING";
    if (counts.INCONCLUSIVE) return "INCONCLUSIVE";
    if (counts.PASS) return "PASS";
    if (counts.NOT_AVAILABLE) return "NOT_AVAILABLE";
    return "NOT_TESTED";
  }

  function specimenPanel(detail) {
    const device = detail.device || {};
    const rows = [
      [t("device-manufacturer", "Manufacturer"), device.manufacturer],
      [t("device-model", "Model"), device.model],
      [t("device-class", "Device class"), device.device_class],
      [t("device-platform", "Platform"), device.platform],
      [t("device-os", "Operating system"), device.os_version],
      [t("device-serial", "Serial (redacted)"), device.serial_redacted],
      [t("table-run", "Run"), detail.id],
      [t("table-mode", "Mode"), detail.mode],
      [t("table-started", "Started"), fmtDate(detail.started_at)],
      [t("ov-finished", "Finished"), fmtDate(detail.finished_at)],
      [t("ov-orchestrator", "Orchestrator"), detail.orchestrator_version],
      [t("ov-cancelled", "Cancelled"), detail.cancelled ? t("common-yes", "Yes") : t("common-no", "No")],
    ];
    return `<section class="panel reveal">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("sec-specimen", "Specimen"))}</h2>
        ${chip(runVerdict(detail), "", t("ov-verdict-hint", "Derived from the stored test statuses; not a certification."))}
      </div>
      <div class="panel-body">
        <div class="spec">
          <dl class="spec-col">${rows
            .slice(0, Math.ceil(rows.length / 2))
            .map(([key, value]) => field(key, value))
            .join("")}</dl>
          <dl class="spec-col">${rows
            .slice(Math.ceil(rows.length / 2))
            .map(([key, value]) => field(key, value))
            .join("")}</dl>
        </div>
        ${
          detail.aborted_reason
            ? `<p class="small muted mt">${esc(t("ov-aborted", "Aborted"))}: ${esc(detail.aborted_reason)}</p>`
            : ""
        }
      </div>
    </section>`;
  }

  function field(key, value, mono = false) {
    const text = isEmpty(value) ? "—" : String(value);
    return `<div class="field"><dt>${esc(key)}</dt><dd class="${mono ? "mono" : ""}"><bdi dir="${
      mono ? "ltr" : "auto"
    }">${esc(text)}</bdi></dd></div>`;
  }

  function scorePanel(detail) {
    const assessment = detail.assessment;
    const coverage = assessment ? assessment.coverage : detail.coverage;
    const coveragePct = pct(coverage);
    const overall = assessment && assessment.overall !== null ? Number(assessment.overall) : null;
    const confidence = assessment ? pct(assessment.confidence) : null;
    const provisional = coveragePct !== null && coveragePct < 50;
    const tone = overall === null ? "idle" : overall >= 80 ? "ok" : overall >= 55 ? "" : "bad";
    return `<section class="panel reveal">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("dash-component-health", "Health"))}</h2>
        <span class="tag ${provisional ? "copper" : ""}">${esc(
          provisional ? t("status-provisional", "Provisional") : t("ov-measured", "Measured"),
        )}</span>
      </div>
      <div class="panel-body">
        <div class="score-pair">
          <div class="gauge-block">
            <div class="gauge-top"><span class="gauge-label">${esc(t("status-health", "Health"))}</span></div>
            <div class="gauge-value ${overall === null ? "is-null" : ""}">${
              overall === null ? "—" : fmtNumber(overall, 0)
            }<small>/100</small></div>
            <div class="gauge ${tone}" data-gauge="${overall === null ? 0 : overall}" data-gauge-label="${attr(
              t("status-health", "Health"),
            )}"><i></i></div>
            <div class="gauge-scale"><span>0</span><span>50</span><span>100</span></div>
          </div>
          <div class="gauge-block">
            <div class="gauge-top"><span class="gauge-label">${esc(t("status-coverage", "Coverage"))}</span></div>
            <div class="gauge-value ${coveragePct === null ? "is-null" : ""}">${
              coveragePct === null ? "—" : fmtNumber(coveragePct, 0)
            }<small>%</small></div>
            <div class="gauge ${provisional ? "provisional" : "ok"}" data-gauge="${
              coveragePct === null ? 0 : coveragePct
            }" data-gauge-label="${attr(t("status-coverage", "Coverage"))}"><i></i></div>
            <div class="gauge-scale"><span>0</span><span>50</span><span>100</span></div>
          </div>
        </div>
        <dl class="kv-list mt">
          ${field(t("ov-grade", "Grade"), assessment ? gradeLabel(assessment.grade) : t("common-na", "n/a"))}
          ${field(
            t("status-confidence", "Confidence"),
            confidence === null ? t("common-na", "n/a") : `${fmtNumber(confidence, 0)}%`,
          )}
          ${field(
            t("ov-critical", "Critical failures"),
            assessment && assessment.critical_failures && assessment.critical_failures.length
              ? String(assessment.critical_failures.length)
              : "0",
          )}
        </dl>
        ${
          provisional
            ? `<p class="small muted mt">${esc(
                t(
                  "status-provisional-note",
                  "Coverage is below 50%, so the grade describes only the tests that executed.",
                ),
              )}</p>`
            : ""
        }
      </div>
    </section>`;
  }

  function findingsPanel(detail) {
    const findings = (detail.assessment && detail.assessment.findings) || [];
    const order = { HIGH: 0, MEDIUM: 1, LOW: 2, SAFE: 3 };
    const sorted = [...findings].sort((a, b) => (order[a.severity] ?? 9) - (order[b.severity] ?? 9));
    const body = sorted.length
      ? `<ul class="findings">${sorted
          .map(
            (finding) => `<li class="finding ${safeClassToken(finding.severity || "safe")}">
              <span class="severity">${esc(finding.severity || "SAFE")}</span>
              <div>
                <p class="finding-title">${esc(pick(finding.title_en, finding.title_ar))}</p>
                <p class="finding-detail">${esc(pick(finding.detail_en, finding.detail_ar))}</p>
              </div>
              <div class="finding-refs">${(finding.test_ids || [])
                .slice(0, 3)
                .map((id) => `<span class="mono"><bdi dir="ltr">${esc(id)}</bdi></span>`)
                .join("")}</div>
            </li>`,
          )
          .join("")}</ul>`
      : `<div class="panel-body"><p class="small muted">${esc(
          t("ov-no-findings", "No finding was raised for this inspection."),
        )}</p></div>`;
    return `<section class="panel reveal">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("dash-findings", "Findings"))}</h2>
        <span class="panel-note">${sorted.length}</span>
      </div>
      ${body}
    </section>`;
  }

  function inventoryPanel() {
    const counts = S.summary ? S.summary.tables || [] : [];
    return `<section class="panel reveal">
      <div class="panel-head"><h2 class="panel-title">${esc(
        t("ov-inventory", "Store inventory"),
      )}</h2></div>
      <div class="panel-body flush"><table class="table-plain"><tbody>
        ${counts
          .map(
            (row) => `<tr><td>${esc(row.table)}</td><td class="num">${fmtNumber(row.rows, 0)}</td></tr>`,
          )
          .join("")}
      </tbody></table></div>
    </section>`;
  }

  // ---------------------------------------------------------------- topology

  const NODE_W = 92;
  const NODE_H = 24;

  const TOPOLOGY = {
    DESKTOP: {
      chassis:
        '<rect class="outline" x="250" y="40" width="120" height="224" rx="3"/><path class="detail" d="M262 56h96M262 248h96M262 72h40M262 82h40M262 92h40"/>',
      nodes: [
        ["CPU", 8, 44],
        ["GPU", 8, 90],
        ["RAM", 8, 136],
        ["STORAGE", 8, 182],
        ["PORTS", 8, 226],
        ["THERMAL", 520, 44],
        ["NETWORK", 520, 90],
        ["AUDIO", 520, 136],
        ["SYSTEM", 520, 182],
      ],
      box: { x: 250, y: 40, w: 120, h: 224 },
    },
    LAPTOP: {
      chassis:
        '<rect class="outline" x="218" y="34" width="184" height="124" rx="4"/><path class="outline" d="M182 192h256l-26 26H208z"/><path class="detail" d="M234 48h152M234 58h152M250 206h120"/>',
      nodes: [
        ["CPU", 8, 34],
        ["RAM", 8, 80],
        ["STORAGE", 8, 126],
        ["BATTERY", 8, 172],
        ["DISPLAY", 520, 34],
        ["GPU", 520, 80],
        ["THERMAL", 520, 126],
        ["NETWORK", 520, 172],
        ["PORTS", 520, 218],
      ],
      box: { x: 218, y: 34, w: 184, h: 184 },
    },
    PHONE: {
      chassis:
        '<rect class="outline" x="256" y="26" width="108" height="252" rx="15"/><path class="detail" d="M294 38h32M298 266h24"/>',
      nodes: [
        ["CPU", 8, 32],
        ["RAM", 8, 78],
        ["STORAGE", 8, 124],
        ["BATTERY", 8, 170],
        ["SENSORS", 8, 216],
        ["DISPLAY", 520, 32],
        ["CAMERA", 520, 78],
        ["AUDIO", 520, 124],
        ["NETWORK", 520, 170],
        ["THERMAL", 520, 216],
      ],
      box: { x: 256, y: 26, w: 108, h: 252 },
    },
    TABLET: {
      chassis:
        '<rect class="outline" x="222" y="34" width="176" height="236" rx="10"/><path class="detail" d="M250 46h120"/>',
      nodes: [
        ["CPU", 8, 40],
        ["RAM", 8, 86],
        ["STORAGE", 8, 132],
        ["BATTERY", 8, 178],
        ["DISPLAY", 520, 40],
        ["CAMERA", 520, 86],
        ["AUDIO", 520, 132],
        ["NETWORK", 520, 178],
        ["SENSORS", 520, 222],
      ],
      box: { x: 222, y: 34, w: 176, h: 236 },
    },
    CONSOLE: {
      chassis:
        '<rect class="outline" x="218" y="66" width="184" height="152" rx="5"/><path class="detail" d="M240 88h140M240 198h90"/>',
      nodes: [
        ["CPU", 8, 54],
        ["GPU", 8, 100],
        ["RAM", 8, 146],
        ["STORAGE", 8, 192],
        ["NETWORK", 520, 54],
        ["AUDIO", 520, 100],
        ["PORTS", 520, 146],
        ["THERMAL", 520, 192],
      ],
      box: { x: 218, y: 66, w: 184, h: 152 },
    },
    UNKNOWN: {
      chassis:
        '<rect class="outline" x="242" y="56" width="136" height="190" rx="6" stroke-dasharray="5 4"/><text class="empty-mark mark-q" x="310" y="160">?</text>',
      nodes: [
        ["CPU", 8, 56],
        ["RAM", 8, 102],
        ["STORAGE", 8, 148],
        ["NETWORK", 520, 56],
        ["THERMAL", 520, 102],
        ["SYSTEM", 520, 148],
      ],
      box: { x: 242, y: 56, w: 136, h: 190 },
    },
  };

  function topologyFor(detail) {
    const cls = (detail.device && detail.device.device_class) || "UNKNOWN";
    return TOPOLOGY[cls] || TOPOLOGY.UNKNOWN;
  }

  function componentPanel(detail) {
    const results = detail.results || [];
    const layout = topologyFor(detail);
    const byComponent = new Map();
    for (const result of results) {
      if (!byComponent.has(result.component)) byComponent.set(result.component, []);
      byComponent.get(result.component).push(result);
    }
    const box = layout.box;
    const leaders = layout.nodes
      .map(([, x, y]) => {
        const anchorX = x < 300 ? box.x : box.x + box.w;
        const anchorY = Math.max(box.y + 14, Math.min(box.y + box.h - 14, y + NODE_H / 2));
        return `<line class="leader" x1="${x + NODE_W}" y1="${y + NODE_H / 2}" x2="${anchorX}" y2="${anchorY}"/>`;
      })
      .join("");

    const nodes = layout.nodes
      .map(([name, x, y]) => {
        const tone = componentTone(byComponent.get(name));
        const slug = statusSlug(tone);
        const active = S.component === name ? 'aria-pressed="true"' : 'aria-pressed="false"';
        return `<g class="node ${slug}" role="button" tabindex="0" data-component="${attr(
          name,
        )}" ${active} aria-label="${attr(
          `${shortComponent(name)} ${componentLabel(name)}: ${statusLabel(tone)}`,
        )}">
          <rect x="${x}" y="${y}" width="${NODE_W}" height="${NODE_H}" rx="2"/>
          <circle class="lamp-dot" cx="${x + 9}" cy="${y + NODE_H / 2}" r="2.8"/>
          <text x="${x + NODE_W / 2 + 3}" y="${y + 15.5}">${esc(shortComponent(name))}</text>
        </g>`;
      })
      .join("");

    const channels = [...byComponent.keys()]
      .sort((a, b) => a.localeCompare(b))
      .map((name) => {
        const tone = componentTone(byComponent.get(name));
        const pressed = S.component === name ? 'aria-pressed="true"' : 'aria-pressed="false"';
        return `<button class="channel ${statusSlug(tone)}" type="button" data-component="${attr(
          name,
        )}" ${pressed}><span class="lamp" aria-hidden="true"></span>${esc(componentLabel(name))}</button>`;
      })
      .join("");

    const selected = S.component === "ALL" ? null : byComponent.get(S.component);
    let readout;
    if (selected) {
      const counts = countStatuses(selected);
      readout = `<strong>${esc(componentLabel(S.component))}</strong>
        <span>${esc(t("ov-executed", "Executed"))} <span class="mono">${selected.length}</span></span>
        <span>${esc(t("status-pass", "Pass"))} <span class="mono">${counts.PASS}</span></span>
        <span>${esc(t("status-fail", "Fail"))} <span class="mono">${counts.FAIL}</span></span>
        <span>${esc(t("status-warning", "Warning"))} <span class="mono">${counts.WARNING}</span></span>
        <button class="btn" type="button" data-action="clear-component">${esc(
          t("common-all", "All"),
        )}</button>`;
    } else {
      readout = `<span>${esc(
        t("ov-map-hint", "Select a component on the map to filter the result ledger."),
      )}</span>`;
    }

    return `<section class="panel reveal">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("sec-components", "Component map"))}</h2>
        <span class="panel-note">${esc(
          detail.device && detail.device.device_class ? detail.device.device_class : "UNKNOWN",
        )}</span>
      </div>
      <div class="panel-body">
        <div class="topo-wrap">
          <svg class="topo" viewBox="0 0 620 300" role="group" aria-label="${attr(
            t("sec-components", "Component map"),
          )}">
            ${layout.chassis}
            ${leaders}
            ${nodes}
          </svg>
          <div class="channel-strip">${channels || `<span class="small faint">${esc(
            t("common-empty", "Nothing stored"),
          )}</span>`}</div>
          <div class="channel-readout">${readout}</div>
        </div>
      </div>
    </section>`;
  }

  function shortComponent(name) {
    const map = { STORAGE: "STOR", NETWORK: "NET", THERMAL: "TEMP", BATTERY: "BATT", SENSORS: "SENS" };
    return map[name] || name;
  }

  // ---------------------------------------------------------------- results

  function filteredResults(detail) {
    let results = detail.results || [];
    if (S.component !== "ALL") results = results.filter((row) => row.component === S.component);
    if (S.status !== "ALL") results = results.filter((row) => statusSlug(row.status) === S.status);
    if (S.query.trim()) {
      const needle = S.query.trim().toLowerCase();
      results = results.filter(
        (row) =>
          String(row.test_id).toLowerCase().includes(needle) ||
          String(row.component).toLowerCase().includes(needle) ||
          String(row.notes || []).toLowerCase().includes(needle),
      );
    }
    return results;
  }

  function resultsPanel(detail, options = {}) {
    const all = detail.results || [];
    const rows = filteredResults(detail);
    const counts = countStatuses(all);
    const statuses = [
      ["ALL", t("common-all", "All"), all.length],
      ["pass", t("status-pass", "Pass"), counts.PASS],
      ["warning", t("status-warning", "Warning"), counts.WARNING],
      ["fail", t("status-fail", "Fail"), counts.FAIL],
      ["inconclusive", t("status-inconclusive", "Inconclusive"), counts.INCONCLUSIVE],
      ["not-available", t("status-not-available", "Not available"), counts.NOT_AVAILABLE],
      ["not-tested", t("status-not-tested", "Not tested"), counts.NOT_TESTED],
    ];
    const filters = options.compact
      ? ""
      : `<div class="filters">
          <label class="search">
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m16.5 16.5 4 4"/></svg>
            <input id="result-search" type="search" value="${attr(S.query)}"
              placeholder="${attr(t("ov-search-results", "Filter test id or component"))}"
              aria-label="${attr(t("ov-search-results", "Filter test id or component"))}">
          </label>
          <div class="seg" role="group" aria-label="${attr(t("ov-status-filter", "Status filter"))}">
            ${statuses
              .map(
                ([slug, label, count]) => `<button type="button" data-status="${slug}"
                  ${S.status === slug ? 'aria-pressed="true"' : 'aria-pressed="false"'}>${esc(
                    label,
                  )} <span class="mono">${count}</span></button>`,
              )
              .join("")}
          </div>
        </div>`;

    const body = rows.length
      ? `<div class="result-scroll"><table class="result-table">
          <caption class="sr-only">${esc(t("sec-results", "Result ledger"))}</caption>
          <thead><tr>
            <th scope="col">${esc(t("ov-test", "Test"))}</th>
            <th scope="col">${esc(t("ov-component", "Component"))}</th>
            <th scope="col">${esc(t("ov-status", "Status"))}</th>
            <th scope="col">${esc(t("ov-confidence", "Confidence"))}</th>
            <th scope="col" class="right">${esc(t("ov-duration", "Duration"))}</th>
            <th scope="col" class="right">${esc(t("ov-evidence-count", "Evidence"))}</th>
          </tr></thead>
          <tbody>${rows
            .map(
              (row) => `<tr>
                <td class="tid"><button type="button" class="result-open" data-result="${attr(row.id)}">${esc(
                  row.test_id,
                )}</button></td>
                <td>${esc(componentLabel(row.component))}</td>
                <td>${chip(row.status)}</td>
                <td><span class="meter" aria-hidden="true"><i data-meter="${Math.round(
                  (Number(row.confidence) || 0) * 100,
                )}"></i></span><span class="sr-only">${Math.round(
                  (Number(row.confidence) || 0) * 100,
                )}%</span></td>
                <td class="num"><bdi dir="ltr">${esc(fmtDuration(row.duration_ms))}</bdi></td>
                <td class="num">${(row.evidence || []).length}</td>
              </tr>`,
            )
            .join("")}</tbody>
        </table></div>`
      : emptyState(
          t("ov-no-results", "No result matches this filter."),
          t("ov-no-results-hint", "Clear the filter to see every stored result."),
        );

    return `<section class="panel reveal" id="results-panel">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("sec-results", "Result ledger"))}</h2>
        <span class="panel-note">${rows.length} / ${all.length}</span>
      </div>
      ${filters}
      ${body}
    </section>`;
  }

  // ---------------------------------------------------------------- drawer

  function openResult(resultId) {
    const detail = S.detail;
    if (!detail) return;
    const result = (detail.results || []).find((row) => String(row.id) === String(resultId));
    if (!result) return;
    const root = qs("#drawer-root");
    S.lastFocus = document.activeElement;
    const notes = (result.notes || []).map((note) => `<li>${esc(note)}</li>`).join("");
    const measurements = (result.measurements || []).length
      ? `<table class="measure-table">
          <thead><tr><th>${esc(t("ov-name", "Name"))}</th><th class="right">${esc(
            t("ov-value", "Value"),
          )}</th><th>${esc(t("ov-unit", "Unit"))}</th><th>${esc(t("ov-source", "Source"))}</th></tr></thead>
          <tbody>${(result.measurements || [])
            .map(
              (row) => `<tr><td class="name">${esc(row.name)}</td>
                <td class="num">${esc(fmtNumber(row.value, 4))}</td>
                <td>${esc(row.unit)}</td>
                <td class="name">${esc(row.source)}</td></tr>`,
            )
            .join("")}</tbody></table>`
      : `<p class="small faint">${esc(t("ov-no-measurements", "This test stored no measurements."))}</p>`;

    const evidence = (result.evidence || []).length
      ? `<ul class="evidence-list">${(result.evidence || [])
          .map((row) => {
            const validity =
              row.payload_valid === true ? "valid" : row.payload_valid === false ? "invalid" : "unknown";
            const label =
              validity === "valid"
                ? t("ov-hash-valid", "Payload matches")
                : validity === "invalid"
                  ? t("ov-hash-invalid", "Payload altered")
                  : t("ov-hash-unknown", "No payload stored");
            return `<li class="evidence">
              <div class="evidence-top">
                <span class="evidence-desc">${esc(row.description)}</span>
                <span class="tag">${esc(row.kind)}</span>
              </div>
              <span class="evidence-hash">sha256 ${esc(row.sha256)}</span>
              <span class="evidence-hash">${esc(row.path || t("ov-inline-payload", "in database"))} · ${fmtNumber(
                row.bytes_len,
                0,
              )} B</span>
              <span class="hash-flag ${validity}">${esc(label)}</span>
            </li>`;
          })
          .join("")}</ul>`
      : `<p class="small faint">${esc(t("ov-no-evidence", "This test stored no evidence."))}</p>`;

    root.innerHTML = `<div class="drawer-backdrop" data-action="close-drawer"></div>
      <aside class="drawer" role="dialog" aria-modal="true" aria-labelledby="drawer-title-title">
        <div class="drawer-head">
          <div>
            <h2 class="drawer-title" id="drawer-title-title">${esc(result.test_id)}</h2>
            <p class="drawer-sub">${esc(componentLabel(result.component))} · ${esc(
              fmtDate(result.finished_at),
            )}</p>
          </div>
          <button class="drawer-close" type="button" data-action="close-drawer"
            aria-label="${attr(t("action-close", "Close"))}">✕</button>
        </div>
        <div class="drawer-body">
          <div>${chip(result.status)}</div>
          <div>
            <p class="section-label">${esc(t("ov-result", "Result"))}</p>
            <dl class="kv-list">
              ${field(t("status-confidence", "Confidence"), `${fmtNumber((Number(result.confidence) || 0) * 100, 0)}%`)}
              ${field(t("ov-duration", "Duration"), fmtDuration(result.duration_ms))}
              ${field(t("ov-started", "Started"), fmtDate(result.started_at))}
              ${field(t("ov-finished", "Finished"), fmtDate(result.finished_at))}
              ${field(t("ov-error-code", "Error code"), result.error_code)}
              ${field(t("ov-error", "Error"), result.error_message)}
            </dl>
          </div>
          ${notes ? `<div><p class="section-label">${esc(t("report-notes", "Notes"))}</p><ul class="small">${notes}</ul></div>` : ""}
          <div>
            <p class="section-label">${esc(t("report-measurements", "Measurements"))}</p>
            ${measurements}
          </div>
          <div>
            <p class="section-label">${esc(t("report-evidence", "Evidence"))}</p>
            ${evidence}
          </div>
        </div>
      </aside>`;

    qsa("[data-action='close-drawer']", root).forEach((node) =>
      node.addEventListener("click", closeDrawer),
    );
    root.dataset.open = "true";
    qs(".drawer-close", root).focus();
    document.addEventListener("keydown", drawerKeys);
    drawerBodyOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const shell = qs(".shell");
    if (shell) shell.setAttribute("inert", "");
  }

  function drawerKeys(event) {
    const root = qs("#drawer-root");
    if (!root || root.dataset.open !== "true") return;
    if (event.key === "Escape") {
      event.preventDefault();
      closeDrawer();
      return;
    }
    if (event.key !== "Tab") return;
    const focusable = qsa(
      "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])",
      root,
    ).filter(
      (node) =>
        !node.hasAttribute("disabled") &&
        !node.hidden &&
        !node.closest("[inert], [aria-hidden='true']") &&
        node.getClientRects().length > 0,
    );
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  function closeDrawer() {
    const root = qs("#drawer-root");
    if (!root) return;
    root.innerHTML = "";
    delete root.dataset.open;
    document.removeEventListener("keydown", drawerKeys);
    document.body.style.overflow = drawerBodyOverflow;
    const shell = qs(".shell");
    if (shell) shell.removeAttribute("inert");
    if (S.lastFocus && document.contains(S.lastFocus)) S.lastFocus.focus();
    else main().focus();
  }

  // ---------------------------------------------------------------- bindings

  let drawerBodyOverflow = "";

  function bindView() {
    qsa("[data-view]", main()).forEach((node) => {
      if (node.dataset.action) return;
      node.addEventListener("click", () => go(node.dataset.view));
    });
    qsa("[data-action='refresh']", main()).forEach((node) =>
      node.addEventListener("click", async () => {
        S.runsAt = 0;
        S.detailId = null;
        S.detail = null;
        S.summary = null;
        if (S.view === "benchmarks") S.benchmarks = null;
        await render();
      }),
    );
    qsa("[data-action='retry']", main()).forEach((node) =>
      node.addEventListener("click", () => {
        void render();
      }),
    );

    if (S.view === "diagnostic") {
      bindRunSelect();
      qsa("[data-component]", main()).forEach((node) =>
        node.addEventListener("click", () => toggleComponent(node.dataset.component)),
      );
      qsa(".topo .node[data-component]", main()).forEach((node) =>
        node.addEventListener("keydown", (event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            toggleComponent(node.dataset.component);
          }
        }),
      );
      qsa("[data-action='clear-component']", main()).forEach((node) =>
        node.addEventListener("click", () => {
          S.component = "ALL";
          void render();
        }),
      );
      qsa("[data-status]", main()).forEach((node) =>
        node.addEventListener("click", () => {
          S.status = node.dataset.status;
          void render();
        }),
      );
      const search = qs("#result-search", main());
      if (search) {
        let timer = 0;
        search.addEventListener("input", () => {
          window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            S.query = search.value;
            void render();
          }, 180);
        });
      }
      bindResultRows();
    }

    if (S.view === "overview") bindResultRows();

    if (S.view === "catalogue") {
      qsa("[data-action='clear-filter']", main()).forEach((node) =>
        node.addEventListener("click", () => {
          S.query = "";
          void render();
        }),
      );
      const search = qs("#catalogue-search", main());
      if (search) {
        let timer = 0;
        search.addEventListener("input", () => {
          window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            S.query = search.value;
            void render();
          }, 180);
        });
      }
    }

    if (S.view === "reports") bindReports();
  }

  function bindResultRows() {
    qsa("[data-result]", main()).forEach((node) =>
      node.addEventListener("click", () => openResult(node.dataset.result)),
    );
  }

  function toggleComponent(name) {
    S.component = S.component === name ? "ALL" : name;
    S.status = "ALL";
    render()
      .then(() => {
        const panel = qs("#results-panel", main());
        if (panel) {
          const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
          panel.scrollIntoView({ block: "nearest", behavior: reduced ? "auto" : "smooth" });
        }
      })
      .catch((error) => toast(error.message || String(error)));
  }

  // ---------------------------------------------------------------- diagnostic

  async function renderDiagnostic(token) {
    if (!S.runs || Date.now() - S.runsAt > 15000) {
      const runs = await api("/api/runs?limit=50");
      if (token !== renderToken) return "";
      S.runs = runs;
      S.runsAt = Date.now();
    }
    const firstRun = S.runs[0]?.id;
    const target = S.runId || S.detailId || firstRun;
    if (!target) {
      return `<div class="sheet">${sheetHead(
        t("nav-diagnostics", "Diagnostics"),
        t("diag-title", "Diagnostic record"),
        t("diag-record-sub", "Every stored test verdict, with the evidence behind it."),
      )}<div class="panel"><div class="panel-body">${emptyState(
        t("dash-no-runs", "No inspection has been stored yet."),
        t("dash-start-hint", "Run an inspection with persistence enabled, then refresh this console."),
        "devicelab inspect --db devicelab.db",
      )}</div></div></div>`;
    }
    if (S.detailId !== target || !S.detail) {
      const runChanged = S.detailId !== target;
      const nextDetail = await api(`/api/runs/${encodeURIComponent(target)}`);
      if (token !== renderToken) return "";
      const currentTarget = S.runId || S.detailId || ((S.runs || [])[0] && S.runs[0].id);
      if (currentTarget !== target) return "";
      S.detail = nextDetail;
      S.detailId = target;
      S.runId = target;
      if (runChanged) {
        S.component = "ALL";
        S.status = "ALL";
        S.query = "";
      }
    }
    const detail = S.detail;
    if (!detail) throw new Error("the selected run could not be read");
    const select = `<label class="sr-only" for="run-select">${esc(t("ov-select-run", "Inspection"))}</label>
      <select id="run-select" class="select select-wide">${(S.runs || [])
        .map(
          (run) => `<option value="${attr(run.id)}" ${run.id === detail.id ? "selected" : ""}>
            ${esc(shortId(run.id))} · ${esc(fmtDate(run.started_at))}</option>`,
        )
        .join("")}</select>`;
    return `<div class="sheet">
      ${sheetHead(
        t("nav-diagnostics", "Diagnostics"),
        t("diag-title", "Diagnostic record"),
        t(
          "diag-record-sub",
          "Every stored test verdict, with the evidence behind it. Hashes are recomputed from the stored payloads.",
        ),
        select,
      )}
      <div class="grid-main">
        <div class="stack">
          ${specimenPanel(detail)}
          ${componentPanel(detail)}
          ${resultsPanel(detail)}
        </div>
        <div class="stack">
          ${scorePanel(detail)}
          ${findingsPanel(detail)}
          ${reportsMiniPanel(detail)}
        </div>
      </div>
    </div>`;
  }

  function reportsMiniPanel(detail) {
    const reports = detail.reports || [];
    const body = reports.length
      ? `<table class="table-plain">
          <caption class="sr-only">${esc(t("nav-reports", "Reports"))}</caption>
          <thead><tr>
            <th scope="col">${esc(t("ov-format", "Format"))}</th>
            <th scope="col">${esc(t("report-fingerprint", "SHA-256"))}</th>
          </tr></thead>
          <tbody>${reports
            .map(
              (row) => `<tr><td>${esc(row.format.toUpperCase())}</td>
                <td class="mono small"><bdi dir="ltr">${esc(shortHash(row.sha256))}</bdi><span class="sr-only">${esc(
                  row.sha256,
                )}</span></td></tr>`,
            )
            .join("")}</tbody></table>`
      : `<div class="panel-body"><p class="small muted">${esc(
          t("report-none", "No report was generated for this run."),
        )}</p></div>`;
    return `<section class="panel reveal">
      <div class="panel-head">
        <h2 class="panel-title">${esc(t("nav-reports", "Reports"))}</h2>
        <span class="panel-note">${reports.length}</span>
      </div>
      <div class="panel-body flush">${body}</div>
    </section>`;
  }

  function bindRunSelect() {
    const select = qs("#run-select");
    if (!select) return;
    select.addEventListener("change", () => go("diagnostic", select.value));
  }

  // ---------------------------------------------------------------- reports

  function renderReportRows(reports) {
    if (!reports.length) {
      return `<tr><td colspan="5"><div class="empty"><strong>${esc(
        t("report-none", "No report was generated for this run."),
      )}</strong><span>${esc(
        t("ov-reports-hint", "Generate renditions with the CLI --reports flag."),
      )}</span><code>devicelab inspect --reports ./reports</code></div></td></tr>`;
    }
    return reports
      .map(
        (row) => `<tr>
          <td><span class="tag copper">${esc(row.format.toUpperCase())}</span></td>
          <td class="mono small hash-cell" title="${attr(row.sha256)}"><bdi dir="ltr">${esc(
            shortHash(row.sha256),
          )}</bdi><span class="sr-only">${esc(row.sha256)}</span></td>
          <td class="mono small hash-cell" title="${attr(row.fingerprint)}"><bdi dir="ltr">${esc(
            shortHash(row.fingerprint),
          )}</bdi><span class="sr-only">${esc(row.fingerprint)}</span></td>
          <td class="small dim path-cell"><bdi dir="auto">${esc(
            row.path || t("ov-inline-payload", "in database"),
          )}</bdi></td>
          <td class="small">${esc(fmtDate(row.created_at))}</td>
        </tr>`,
      )
      .join("");
  }

  function selectedReportRun(runs) {
    return S.reportRun && runs.some((run) => run.id === S.reportRun) ? S.reportRun : runs[0]?.id;
  }

  async function renderReports(token) {
    if (!S.runs || Date.now() - S.runsAt > 15000) {
      const nextRuns = await api("/api/runs?limit=50");
      if (token !== renderToken) return "";
      S.runs = nextRuns;
      S.runsAt = Date.now();
    }
    const runs = S.runs || [];
    if (runs.length === 0) {
      return `<div class="sheet">${sheetHead(
        t("nav-reports", "Reports"),
        t("report-title", "Stored reports"),
        t("report-subtitle", "Every stored run, its renditions and the hash recorded for each file."),
      )}<div class="panel"><div class="panel-body">${emptyState(
        t("dash-no-runs", "No inspection has been stored yet."),
        t("report-none", "No report was generated for this run."),
        "devicelab inspect --reports ./reports --db devicelab.db",
      )}</div></div></div>`;
    }
    const selectedId = selectedReportRun(runs);
    if (S.detailId !== selectedId || !S.detail || S.detail.id !== selectedId) {
      const nextDetail = await api(`/api/runs/${encodeURIComponent(selectedId)}`);
      if (token !== renderToken) return "";
      const currentSelection = selectedReportRun(S.runs || runs);
      if (currentSelection !== selectedId) return "";
      S.detail = nextDetail;
      S.detailId = selectedId;
    }
    const detail = S.detail;
    if (!detail) throw new Error("the selected run could not be read");
    const reports = detail.reports || [];
    const rows = renderReportRows(reports);

    return `<div class="sheet">
      ${sheetHead(
        t("nav-reports", "Reports"),
        t("report-title", "Stored reports"),
        t("report-subtitle", "Every stored run, its renditions and the hash recorded for each file."),
        `<label class="sr-only" for="report-run">${esc(t("ov-select-run", "Inspection"))}</label>
         <select id="report-run" class="select select-wide">${runs
           .map(
             (run) => `<option value="${attr(run.id)}" ${run.id === selectedId ? "selected" : ""}>
               ${esc(shortId(run.id))} · ${esc(fmtDate(run.started_at))}</option>`,
           )
           .join("")}</select>`,
      )}
      <section class="panel reveal">
        <div class="panel-head">
          <h2 class="panel-title">${esc(t("ov-run-record", "Run record"))}</h2>
          ${chip(runVerdict(detail), "", t("ov-verdict-hint", "Derived from the stored test statuses; not a certification."))}
        </div>
        <div class="panel-body">
          <dl class="kv-list">
            ${field(t("table-run", "Run"), detail.id, true)}
            ${field(t("device-model", "Model"), [detail.device.manufacturer, detail.device.model].filter(Boolean).join(" ") || "—")}
            ${field(t("table-coverage", "Coverage"), `${fmtNumber(pct(detail.coverage), 1)}%`)}
            ${field(t("ov-grade", "Grade"), detail.assessment ? gradeLabel(detail.assessment.grade) : t("common-na", "n/a"))}
            ${field(t("nav-reports", "Reports"), String(reports.length))}
          </dl>
        </div>
      </section>
      <section class="panel reveal mt">
        <div class="panel-head"><h2 class="panel-title">${esc(
          t("sec-reports", "Renditions"),
        )}</h2></div>
        <div class="panel-body flush"><div class="result-scroll">
          <table class="table-plain">
            <caption class="sr-only">${esc(t("sec-reports", "Renditions"))}</caption>
            <thead><tr>
              <th scope="col">${esc(t("ov-format", "Format"))}</th>
              <th scope="col">${esc(t("report-fingerprint", "SHA-256"))}</th>
              <th scope="col">${esc(t("ov-fingerprint", "Device fingerprint"))}</th>
              <th scope="col">${esc(t("ov-path", "Path"))}</th>
              <th scope="col">${esc(t("report-generated", "Generated"))}</th>
            </tr></thead>
            <tbody>${rows}</tbody>
          </table>
        </div></div>
      </section>
    </div>`;
  }

  function bindReports() {
    const select = qs("#report-run");
    if (!select) return;
    select.addEventListener("change", () => {
      S.reportRun = select.value;
      S.detailId = null;
      void render();
    });
  }

  // ---------------------------------------------------------------- catalogue

  async function renderCatalogue() {
    if (!S.definitions) S.definitions = await api("/api/definitions");
    const definitions = S.definitions || [];
    const query = S.query.trim().toLowerCase();
    const filtered = query
      ? definitions.filter(
          (definition) =>
            String(definition.id || "").toLowerCase().includes(query) ||
            String(definition.name_en || "").toLowerCase().includes(query) ||
            String(definition.name_ar || "").toLowerCase().includes(query) ||
            String(definition.component || "").toLowerCase().includes(query) ||
            componentLabel(definition.component).toLowerCase().includes(query),
        )
      : definitions;
    const groups = new Map();
    for (const definition of filtered) {
      const key = definition.component;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(definition);
    }
    const cards = [...groups.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(
        ([component, items]) => `<section class="panel reveal">
          <div class="panel-head">
            <h2 class="panel-title">${esc(componentLabel(component))}</h2>
            <span class="panel-note">${items.length}</span>
          </div>
          <div class="panel-body"><div class="card-grid">${items
            .map(
              (definition) => `<article class="test-card">
                <div class="top">
                  <div>
                    <div class="name">${esc(pick(definition.name_en, definition.name_ar))}</div>
                    <div class="tid">${esc(definition.id)}</div>
                  </div>
                  <span class="tag ${definition.risk === "HIGH" ? "copper" : ""}">${esc(definition.risk)}</span>
                </div>
                <div class="meta">
                  <span class="tag">${esc(definition.min_mode)}</span>
                  <span class="tag">${esc(fmtDuration(definition.estimated_ms))}</span>
                  ${definition.requires_privilege ? `<span class="tag copper">${esc(t("diag-privilege", "Privilege"))}</span>` : ""}
                  ${definition.exclusive ? `<span class="tag">${esc(t("diag-exclusive", "Exclusive"))}</span>` : ""}
                </div>
                <div class="meta">${
                  (definition.platforms || []).length
                    ? definition.platforms.map((p) => `<span class="tag">${esc(p)}</span>`).join("")
                    : `<span class="tag">${esc(t("common-all", "All"))}</span>`
                }</div>
              </article>`,
            )
            .join("")}</div></div>
        </section>`,
      )
      .join("");

    return `<div class="sheet">
      ${sheetHead(
        t("nav-catalogue", "Test catalogue"),
        t("diag-catalogue", "Test catalogue"),
        t(
          "ov-catalogue-sub",
          "The compiled test definitions: what can run, on which platform, at what risk.",
        ),
        `<label class="search search-wide">
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m16.5 16.5 4 4"/></svg>
          <input id="catalogue-search" type="search" value="${attr(S.query)}"
            placeholder="${attr(t("ov-search-tests", "Filter test id or name"))}"
            aria-label="${attr(t("ov-search-tests", "Filter test id or name"))}">
        </label>`,
      )}
      <p class="small muted list-count">${filtered.length} / ${definitions.length} ${esc(
        t("common-tests", "tests"),
      )}</p>
      <div class="stack">${
        cards ||
        `${emptyState(
          query ? t("ov-no-results", "No result matches this filter.") : t("common-empty", "Nothing stored"),
          query ? t("ov-no-results-hint", "Clear the filter to see every stored result.") : "",
        )}${
          query
            ? `<button class="btn" type="button" data-action="clear-filter">${esc(t("common-all", "All"))}</button>`
            : ""
        }`
      }</div>
    </div>`;
  }

  // ---------------------------------------------------------------- benchmarks

  async function renderBenchmarks() {
    if (!S.benchmarks) S.benchmarks = await api("/api/benchmarks?limit=200");
    const rows = S.benchmarks || [];
    const body = rows.length
      ? `<div class="result-scroll"><table class="table-plain">
          <thead><tr>
            <th>${esc(t("bench-metric", "Metric"))}</th>
            <th class="right">${esc(t("bench-score", "Score"))}</th>
            <th>${esc(t("bench-unit", "Unit"))}</th>
            <th>${esc(t("bench-conditions", "Conditions"))}</th>
            <th>${esc(t("bench-when", "Recorded"))}</th>
          </tr></thead>
          <tbody>${rows
            .map(
              (row) => `<tr>
                <td class="mono">${esc(row.benchmark)}</td>
                <td class="num">${esc(fmtNumber(row.score, 4))}</td>
                <td>${esc(row.unit)}</td>
                <td>${conditionsChips(row.conditions)}</td>
                <td class="small dim">${esc(fmtDate(row.created_at))}</td>
              </tr>`,
            )
            .join("")}</tbody></table></div>`
      : `<div class="panel-body">${emptyState(
          t("bench-empty", "No benchmark has been recorded in this database."),
          t(
            "bench-empty-hint",
            "Benchmarks are only stored when the operator asks for persistence, so a missing row is not a zero score.",
          ),
          "devicelab bench --db devicelab.db",
        )}</div>`;
    return `<div class="sheet">
      ${sheetHead(
        t("nav-benchmarks", "Benchmarks"),
        t("bench-title", "Benchmark records"),
        t(
          "bench-subtitle",
          "Raw scores from stored benchmark runs, with the conditions that produced them. No synthetic normalisation.",
        ),
        refreshButton("benchmarks"),
      )}
      <section class="panel reveal"><div class="panel-body flush">${body}</div></section>
    </div>`;
  }

  function conditionsChips(conditions) {
    if (!conditions || typeof conditions !== "object") return `<span class="faint">—</span>`;
    const keys = ["suite", "platform", "simulation"];
    return keys
      .filter((key) => conditions[key] !== undefined && conditions[key] !== null)
      .map(
        (key) =>
          `<span class="tag ${key === "simulation" && conditions[key] ? "copper" : ""}">${esc(key)}=${esc(
            String(conditions[key]),
          )}</span>`,
      )
      .join(" ");
  }

  // ---------------------------------------------------------------- languages

  async function renderLanguages() {
    let loaded = true;
    if (!LOCALES.length) loaded = await loadLocaleIndex();
    if (!loaded) return errorPanel(new Error(localeLoadError || t("common-error", "The console could not read the inspection store.")), "languages");
    if (LOCALES.length === 0) {
      return `<div class="sheet">${sheetHead(
        t("nav-languages", "Languages"),
        t("settings-language", "Language"),
        t("ov-languages-sub", "Measured coverage against the canonical key set."),
      )}<div class="panel"><div class="panel-body">${emptyState(
        t("common-empty", "Nothing stored"),
        t("common-na", "n/a"),
      )}</div></div></div>`;
    }
    const complete = LOCALES.filter((locale) => locale.missing === 0 && (locale.unknown_keys || []).length === 0);
    const rows = [...LOCALES]
      .sort((a, b) => b.percent - a.percent || a.code.localeCompare(b.code))
      .map(
        (locale) => `<tr>
          <th scope="row" class="native" lang="${attr(locale.code)}" dir="${attr(
            locale.direction === "Rtl" ? "rtl" : "ltr",
          )}">${esc(locale.native_name)}</th>
          <td>${esc(locale.english_name)}</td>
          <td class="mono">${esc(locale.code)}</td>
          <td><span class="tag">${esc(locale.direction === "Rtl" ? "RTL" : "LTR")}</span></td>
          <td>${esc(locale.status)}</td>
          <td class="num">${locale.translated} / ${locale.canonical}</td>
          <td><span class="meter" aria-hidden="true"><i data-meter="${Math.round(locale.percent)}"></i></span></td>
          <td class="num">${fmtNumber(locale.percent, 1)}%</td>
          <td class="small ${locale.unknown_keys && locale.unknown_keys.length ? "faint" : "dim"}">${
            locale.unknown_keys && locale.unknown_keys.length ? esc(locale.unknown_keys.join(", ")) : "—"
          }</td>
        </tr>`,
      )
      .join("");
    return `<div class="sheet">
      ${sheetHead(
        t("nav-languages", "Languages"),
        t("settings-language", "Language"),
        t(
          "ov-languages-sub",
          "Measured coverage against the canonical key set. A draft locale is labelled as a draft, never as reviewed.",
        ),
      )}
      <div class="notice"><span class="tag copper">${complete.length} / ${LOCALES.length}</span>
        <span>${esc(t("languages-note", "Coverage counts every canonical key, including keys added for this console."))}</span></div>
      <section class="panel reveal"><div class="panel-body flush">
        <table class="table-plain">
          <caption class="sr-only">${esc(t("ov-languages-sub", "Measured coverage"))}</caption>
          <thead><tr>
            <th scope="col">${esc(t("ov-language", "Language"))}</th>
            <th scope="col">${esc(t("ov-english-name", "English name"))}</th>
            <th scope="col">${esc(t("ov-code", "Code"))}</th>
            <th scope="col">${esc(t("ov-direction", "Direction"))}</th>
            <th scope="col">${esc(t("ov-review", "Review"))}</th>
            <th scope="col" class="right">${esc(t("ov-translated", "Translated"))}</th>
            <th scope="col">${esc(t("status-coverage", "Coverage"))}</th>
            <th scope="col" class="right">%</th>
            <th scope="col">${esc(t("ov-unknown-keys", "Unknown keys"))}</th>
          </tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div></section>
    </div>`;
  }

  // ---------------------------------------------------------------- about

  async function renderAbout() {
    if (!S.system) S.system = await api("/api/system");
    const system = S.system;
    const capabilities = system.capabilities || {};
    const capabilityRows = [
      ["smartctl", capabilities.smartctl],
      ["chromium", capabilities.chromium],
      ["llama-server", capabilities.llama_server],
      [t("ov-native-pdf", "Native PDF writer"), capabilities.pdf_native],
      [t("ov-real-hardware", "Real hardware provider"), capabilities.real_hardware],
    ]
      .map(
        ([label, present]) => `<tr>
          <td class="mono">${esc(label)}</td>
          <td>${chip(present ? "PASS" : "NOT_AVAILABLE")}</td>
          <td class="small dim">${esc(present ? t("ov-present", "present") : t("ov-absent", "not available"))}</td>
        </tr>`,
      )
      .join("");
    const platformRows = (system.platforms || [])
      .map(
        (platform) => `<tr>
          <td class="mono">${esc(platform.code)}</td>
          <td>${chip(platform.adapter ? "PASS" : "NOT_AVAILABLE")}</td>
          <td class="small dim">${esc(platform.status)}</td>
        </tr>`,
      )
      .join("");
    const limits = [
      t("lim-mobile", "No Android or iOS application ships in this build."),
      t("lim-plugin", "The WebAssembly plugin sandbox is not implemented; plugins are rejected, not silently ignored."),
      t("lim-adapters", "Windows and macOS adapters compile but have not been run on real hardware by this project."),
      t("lim-chrono", "One advisory in the time crate is documented in deny.toml instead of being patched silently."),
      t("lim-llm", "The AI analysis path is optional. Without a local model the deterministic scoring is the only verdict."),
    ]
      .map(
        (line) => `<li>${esc(line)}</li>`,
      )
      .join("");

    return `<div class="sheet">
      ${sheetHead(
        t("nav-about", "About"),
        t("about-title", "About DeviceLab"),
        t("app-tagline", "Hardware diagnostics with verifiable evidence"),
      )}
      <div class="grid-main">
        <div class="stack">
          <section class="panel reveal">
            <div class="panel-head"><h2 class="panel-title">${esc(t("ov-build", "Build"))}</h2></div>
            <div class="panel-body"><dl class="kv-list">
              ${field(t("ov-product", "Product"), `${system.product} ${system.version}`, true)}
              ${field(t("ov-api", "API"), `v${system.api}`, true)}
              ${field(t("ov-developer", "Developer"), system.developer)}
              ${field(t("ov-licence", "Licence"), system.licence)}
              ${field(t("ov-os", "OS"), `${system.os} / ${system.arch}`)}
              ${field(t("ov-profile", "Profile"), system.build_profile)}
              ${field(t("ov-tests", "Tests"), fmtNumber(system.tests, 0))}
              ${field(t("dash-locales", "Locales"), fmtNumber(system.locales, 0))}
            </dl></div>
          </section>
          <section class="panel reveal">
            <div class="panel-head"><h2 class="panel-title">${esc(
              t("ov-limitations", "Documented limitations"),
            )}</h2></div>
            <div class="panel-body"><ul class="limit-list">${limits}</ul></div>
          </section>
        </div>
        <div class="stack">
          <section class="panel reveal">
            <div class="panel-head"><h2 class="panel-title">${esc(
              t("sec-capabilities", "Capabilities"),
            )}</h2></div>
            <div class="panel-body flush"><table class="table-plain"><tbody>${capabilityRows}</tbody></table></div>
          </section>
          <section class="panel reveal">
            <div class="panel-head"><h2 class="panel-title">${esc(
              t("sec-platforms", "Platforms"),
            )}</h2></div>
            <div class="panel-body flush"><table class="table-plain"><tbody>${platformRows}</tbody></table></div>
          </section>
          <section class="panel reveal">
            <div class="panel-head"><h2 class="panel-title">${esc(t("about-attribution", "Attribution"))}</h2></div>
            <div class="panel-body">
              <p class="small">${esc(
                t(
                  "ov-attribution-body",
                  "DeviceLab is developed by ZeidexSoft and published under the Apache License 2.0.",
                ),
              )}</p>
              <p class="small"><a href="https://zeidexsoft.com" target="_blank" rel="noreferrer">zeidexsoft.com</a></p>
            </div>
          </section>
        </div>
      </div>
    </div>`;
  }

  // ---------------------------------------------------------------- shared bits

  function emptyState(title, hint, command) {
    return `<div class="empty">
      <strong>${esc(title)}</strong>
      ${hint ? `<span>${esc(hint)}</span>` : ""}
      ${command ? `<code>${esc(command)}</code>` : ""}
    </div>`;
  }

  function pick(english, arabic) {
    if (S.locale === "ar" && arabic) return arabic;
    return english || arabic || "";
  }

  // ---------------------------------------------------------------- start

  function renderBootError(error) {
    renderToken += 1;
    applyTheme(document.documentElement.dataset.theme === "light" ? "light" : "dark");
    try {
      renderRail();
    } catch {
      /* Keep a usable boot error if navigation cannot render. */
    }
    applyStaticText();
    bindChrome();
    if (!routerBound) {
      routerBound = true;
      window.addEventListener("hashchange", route);
    }
    const root = main();
    root.removeAttribute("aria-busy");
    root.innerHTML = `<div class="sheet">${errorPanel(error, "overview")}</div>`;
    const retry = qs("[data-action='retry']", root);
    if (retry) {
      retry.addEventListener("click", async () => {
        try {
          await boot();
        } catch (retryError) {
          renderBootError(retryError);
        }
      });
    }
    toast(String(error.message || error));
  }

  boot().catch((error) => renderBootError(error));
})();
