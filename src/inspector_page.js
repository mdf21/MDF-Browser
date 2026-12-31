(() => {
  if (window.__mdfInspInit) return;
  window.__mdfInspInit = true;

  const logs = [];
  const netLogs = [];
  const changes = [];
  const watchExprs = ["location.href", "document.title"];
  const dbgEvents = [];
  let watchXhrPattern = "";
  let watchDomSelector = "";
  let watchClickEvents = false;
  let domObserver = null;
  const MAX_LOGS = 120;
  let selectedPath = [0];
  let pickerActive = false;
  let netOffline = false;
  let netSlowMs = 0;

  function pushLog(level, args) {
    const text = Array.from(args).map(a => {
      try { return typeof a === "object" ? JSON.stringify(a) : String(a); }
      catch { return String(a); }
    }).join(" ");
    logs.push({
      level,
      text,
      time: new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" }),
    });
    if (logs.length > MAX_LOGS) logs.shift();
  }

  for (const lvl of ["log", "info", "warn", "error"]) {
    const orig = console[lvl]?.bind(console);
    console[lvl] = (...args) => {
      pushLog(lvl, args);
      if (orig) orig(...args);
    };
  }
  window.addEventListener("error", (e) => {
    pushLog("error", [e.message || "Script error", e.filename ? `(${e.filename}:${e.lineno})` : ""]);
  });
  window.addEventListener("unhandledrejection", (e) => {
    pushLog("error", ["Unhandled Promise Rejection:", e.reason?.message || String(e.reason)]);
  });
  window.addEventListener("click", (e) => {
    if (!watchClickEvents || pickerActive) return;
    const t = e.target;
    const desc = t ? `<${t.tagName.toLowerCase()}${t.id ? "#" + t.id : ""}>` : "unknown";
    dbgEvents.unshift(`[click] ${desc} at (${e.clientX},${e.clientY})`);
    if (dbgEvents.length > 50) dbgEvents.pop();
  }, true);

  function pushNet(entry) {
    netLogs.unshift(entry);
    if (netLogs.length > MAX_LOGS) netLogs.pop();
  }

  if (window.fetch) {
    const origFetch = window.fetch.bind(window);
    window.fetch = async (input, init) => {
      const url = typeof input === "string" ? input : (input?.url || String(input));
      const method = (init?.method || "GET").toUpperCase();
      if (netOffline) {
        pushNet({ method, url, status: "OFFLINE", ms: 0, type: "fetch" });
        throw new TypeError("Simulated offline in MDF DevTools");
      }
      if (netSlowMs > 0) await new Promise(r => setTimeout(r, netSlowMs));
      if (watchXhrPattern && url.includes(watchXhrPattern)) {
        dbgEvents.unshift(`[XHR/fetch match] ${method} ${url}`);
        if (dbgEvents.length > 50) dbgEvents.pop();
      }
      const t0 = performance.now();
      try {
        const res = await origFetch(input, init);
        pushNet({ method, url, status: res.status, ms: Math.round(performance.now() - t0), type: "fetch" });
        return res;
      } catch (err) {
        pushNet({ method, url, status: "ERR", ms: Math.round(performance.now() - t0), type: "fetch" });
        throw err;
      }
    };
  }

  const origXhrOpen = XMLHttpRequest.prototype.open;
  const origXhrSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function(method, url) {
    this.__mdfNet = { method: String(method || "GET").toUpperCase(), url: String(url || "") };
    return origXhrOpen.apply(this, arguments);
  };
  XMLHttpRequest.prototype.send = function() {
    const meta = this.__mdfNet || { method: "GET", url: "" };
    const t0 = performance.now();
    this.addEventListener("loadend", () => {
      pushNet({ method: meta.method, url: meta.url, status: this.status || "ERR", ms: Math.round(performance.now() - t0), type: "xhr" });
    });
    return origXhrSend.apply(this, arguments);
  };

  function pathOf(el) {
    const path = [];
    let cur = el;
    while (cur && cur !== document.documentElement && cur.parentElement) {
      const idx = Array.prototype.indexOf.call(cur.parentElement.children, cur);
      if (idx < 0) break;
      path.unshift(idx);
      cur = cur.parentElement;
    }
    return path;
  }

  function nodeByPath(path) {
    let cur = document.documentElement;
    if (!cur || !Array.isArray(path)) return document.body || document.documentElement;
    for (const idx of path) {
      if (!cur.children || idx < 0 || idx >= cur.children.length) break;
      cur = cur.children[idx];
    }
    return cur;
  }

  function serializeNode(el, path, depth, budget) {
    if (!el || budget.count <= 0 || depth > 7) return null;
    if (el.id === "__mdf_insp_hl" || el.id === "__mdf_render_style") return null;
    budget.count--;
    const tag = (el.tagName || "").toLowerCase();
    if (!tag) return null;
    const children = [];
    const maxCh = Math.min(el.children ? el.children.length : 0, 24);
    for (let i = 0; i < maxCh; i++) {
      const ch = serializeNode(el.children[i], path.concat(i), depth + 1, budget);
      if (ch) children.push(ch);
    }
    const text = children.length === 0 ? (el.textContent || "").trim().slice(0, 60) : "";
    return {
      tag,
      id: el.id || "",
      cls: typeof el.className === "string" ? el.className.trim().slice(0, 60) : "",
      text,
      path,
      children,
    };
  }

  function getStyles(el) {
    if (!el) return { computed: {}, box: {} };
    const cs = window.getComputedStyle(el);
    const props = [
      "display", "position", "top", "left", "width", "height",
      "margin", "padding", "color", "background-color", "font-size",
      "font-family", "font-weight", "line-height", "border", "border-radius",
      "flex-direction", "justify-content", "align-items", "gap", "z-index", "overflow"
    ];
    const computed = {};
    for (const p of props) computed[p] = cs.getPropertyValue(p);
    const r = el.getBoundingClientRect ? el.getBoundingClientRect() : { width: 0, height: 0 };
    const box = {
      w: Math.round(r.width), h: Math.round(r.height),
      mt: cs.marginTop, mr: cs.marginRight, mb: cs.marginBottom, ml: cs.marginLeft,
      bt: cs.borderTopWidth, br: cs.borderRightWidth, bb: cs.borderBottomWidth, bl: cs.borderLeftWidth,
      pt: cs.paddingTop, pr: cs.paddingRight, pb: cs.paddingBottom, pl: cs.paddingLeft,
    };
    return {
      tag: (el.tagName || "").toLowerCase(),
      id: el.id || "",
      cls: typeof el.className === "string" ? el.className.trim() : "",
      outerHtml: (el.outerHTML || "").slice(0, 12000),
      computed,
      box,
    };
  }

  function readStorage(store) {
    const out = [];
    try {
      for (let i = 0; i < Math.min(store.length, 60); i++) {
        const k = store.key(i);
        out.push({ key: k, value: String(store.getItem(k) || "").slice(0, 140) });
      }
    } catch {}
    return out;
  }

  function collectSources() {
    const styles = Array.from(document.querySelectorAll("style")).map((s, i) => ({
      index: i,
      len: (s.textContent || "").length,
      text: (s.textContent || "").slice(0, 6000),
    }));
    const scripts = Array.from(document.querySelectorAll("script")).map((s, i) => {
      let host = location.host || "local";
      if (s.src) {
        try { host = new URL(s.src, location.href).host || host; } catch {}
      }
      return {
        index: i,
        host,
        src: s.src || `<inline script #${i}>`,
        len: (s.textContent || "").length,
        code: s.src ? `// External script: ${s.src}\n// (Loaded from ${host})` : (s.textContent || "").slice(0, 8000),
      };
    });
    const iframes = Array.from(document.querySelectorAll("iframe")).map(f => f.src || "(about:blank)").slice(0, 15);
    const watches = watchExprs.map(expr => {
      try {
        const val = (0, eval)(expr);
        return { expr, val: typeof val === "object" ? JSON.stringify(val) : String(val) };
      } catch (err) {
        return { expr, val: "Error: " + (err?.message || String(err)) };
      }
    });
    return {
      styles,
      scripts,
      iframes,
      indexHtml: ("<!DOCTYPE html>\n" + document.documentElement.outerHTML).slice(0, 12000),
      watches,
      dbgEvents,
      watchXhrPattern,
      watchDomSelector,
      watchClickEvents,
    };
  }

  function collectPerf() {
    const nav = performance.getEntriesByType?.("navigation")?.[0];
    const paints = performance.getEntriesByType?.("paint") || [];
    const fcp = paints.find(p => p.name === "first-contentful-paint");
    const mem = performance.memory ? {
      usedMB: (performance.memory.usedJSHeapSize / 1048576).toFixed(1),
      totalMB: (performance.memory.totalJSHeapSize / 1048576).toFixed(1),
      limitMB: (performance.memory.jsHeapSizeLimit / 1048576).toFixed(0),
    } : null;
    return {
      domNodes: document.getElementsByTagName("*").length,
      dcl: nav ? Math.round(nav.domContentLoadedEventEnd) : 0,
      load: nav ? Math.round(nav.loadEventEnd) : 0,
      fcp: fcp ? Math.round(fcp.startTime) : 0,
      mem,
    };
  }

  function collectAudit() {
    const imgs = Array.from(document.querySelectorAll("img"));
    const noAlt = imgs.filter(i => !i.hasAttribute("alt") || !i.alt.trim()).length;
    const h1Count = document.querySelectorAll("h1").length;
    const hasLang = !!document.documentElement.getAttribute("lang");
    const hasTitle = !!(document.title || "").trim();
    const hasViewport = !!document.querySelector('meta[name="viewport"]');
    const isHttps = location.protocol === "https:";
    const insecureLinks = Array.from(document.querySelectorAll("a[href^='http://'],img[src^='http://'],script[src^='http://']")).length;
    const errCount = logs.filter(l => l.level === "error").length;

    const issues = [];
    if (!hasTitle) issues.push({ sev: "warn", msg: "Missing <title> tag" });
    if (!hasLang) issues.push({ sev: "warn", msg: "Missing lang attribute on <html>" });
    if (!hasViewport) issues.push({ sev: "warn", msg: "Missing viewport meta tag for mobile" });
    if (noAlt > 0) issues.push({ sev: "warn", msg: `${noAlt} <img> element(s) missing alt text` });
    if (h1Count === 0) issues.push({ sev: "info", msg: "No <h1> heading found" });
    if (!isHttps) issues.push({ sev: "error", msg: `Insecure protocol: ${location.protocol}` });
    if (insecureLinks > 0) issues.push({ sev: "warn", msg: `${insecureLinks} insecure http:// resource/link(s)` });
    if (errCount > 0) issues.push({ sev: "error", msg: `${errCount} JavaScript console error(s)` });

    const score = Math.max(20, 100 - issues.length * 10);
    return {
      score,
      isHttps,
      origin: location.origin,
      protocol: location.protocol,
      hasCsp: !!document.querySelector('meta[http-equiv="Content-Security-Policy"]'),
      issues,
      headings: Array.from(document.querySelectorAll("h1,h2,h3,h4")).slice(0, 30).map(h => ({
        tag: h.tagName.toLowerCase(),
        text: (h.textContent || "").trim().slice(0, 50),
      })),
    };
  }

  function collectResources() {
    return (performance.getEntriesByType?.("resource") || []).slice(-60).map(r => ({
      method: "RES",
      url: r.name,
      status: r.initiatorType || "res",
      ms: Math.round(r.duration || 0),
    }));
  }

  function collectMediaAndAnim() {
    const media = Array.from(document.querySelectorAll("video,audio,img")).slice(0, 40).map(el => ({
      tag: el.tagName.toLowerCase(),
      src: el.currentSrc || el.src || "(no src)",
      size: el.tagName === "IMG" ? `${el.naturalWidth}×${el.naturalHeight}` : `${el.videoWidth || 0}×${el.videoHeight || 0}`,
    }));
    const anims = (document.getAnimations ? document.getAnimations() : []).slice(0, 30).map((a, i) => ({
      index: i,
      name: a.animationName || a.id || "transition",
      state: a.playState,
    }));
    const layers = Array.from(document.querySelectorAll("*")).filter(el => {
      const z = window.getComputedStyle(el).zIndex;
      return z && z !== "auto" && z !== "0";
    }).slice(0, 30).map(el => ({
      tag: el.tagName.toLowerCase() + (el.id ? "#" + el.id : ""),
      z: window.getComputedStyle(el).zIndex,
      pos: window.getComputedStyle(el).position,
    }));
    const sheets = Array.from(document.styleSheets || []);
    let totalRules = 0;
    let matchedRules = 0;
    for (const sh of sheets) {
      try {
        for (const rule of sh.cssRules || []) {
          if (rule.selectorText) {
            totalRules++;
            try { if (document.querySelector(rule.selectorText)) matchedRules++; } catch {}
          }
        }
      } catch {}
    }
    return { media, anims, layers, coverage: { totalRules, matchedRules } };
  }

  function detectTechnologies() {
    const found = [];
    const add = (cat, name, ver, conf, color) => {
      if (!found.some(x => x.name === name && x.cat === cat)) {
        found.push({ cat, name, ver: ver || "", conf: conf || 95, color: color || "#0a84ff" });
      }
    };
    const html = document.documentElement?.outerHTML?.slice(0, 40000) || "";
    const srcs = Array.from(document.querySelectorAll("script[src],link[href]")).map(e => (e.src || e.href || "").toLowerCase());
    const hasSrc = (re) => srcs.some(s => re.test(s));
    const gen = document.querySelector('meta[name="generator"]')?.content || "";

    // JavaScript Frameworks & Libraries
    if (window.React || window.__REACT_DEVTOOLS_GLOBAL_HOOK__ || document.querySelector("[data-reactroot]")) {
      add("JavaScript frameworks", "React", window.React?.version, 99, "#61dafb");
    }
    if (window.__NEXT_DATA__ || hasSrc(/_next\/static/)) add("Web frameworks", "Next.js", "", 99, "#ffffff");
    if (window.Vue || window.__VUE__ || document.querySelector("[data-v-]")) add("JavaScript frameworks", "Vue.js", window.Vue?.version, 99, "#42b883");
    if (window.__NUXT__ || hasSrc(/\/_nuxt\//)) add("Web frameworks", "Nuxt.js", "", 99, "#00dc82");
    if (window.angular || document.querySelector("[ng-version]")) {
      add("JavaScript frameworks", "Angular", document.querySelector("[ng-version]")?.getAttribute("ng-version"), 99, "#dd0031");
    }
    if (window.Alpine || document.querySelector("[x-data]")) add("JavaScript frameworks", "Alpine.js", "", 95, "#77c1d2");
    if (window.htmx || document.querySelector("[hx-get],[hx-post]")) add("JavaScript libraries", "htmx", "", 95, "#3d72d7");
    if (window.jQuery || window.$?.fn?.jquery) add("JavaScript libraries", "jQuery", window.jQuery?.fn?.jquery || window.$?.fn?.jquery, 100, "#0769ad");
    if (window.gsap) add("JavaScript frameworks", "GSAP", window.gsap?.version, 99, "#88ce02");
    if (window.Swiper || hasSrc(/swiper/)) add("JavaScript libraries", "Swiper", "", 95, "#0080ff");
    if (window.Typed || hasSrc(/typed(\.min)?\.js/)) add("JavaScript libraries", "typed.js", "", 95, "#9ca3af");
    if (window.Chart) add("JavaScript libraries", "Chart.js", "", 95, "#ff6384");
    if (window.litHtmlVersions) add("JavaScript libraries", "lit-html", Object.keys(window.litHtmlVersions)[0], 99, "#324fff");
    if (window.__core_js_shared__ || window["__core-js_shared__"]) {
      const v = window["__core-js_shared__"]?.versions?.[0]?.version;
      add("JavaScript libraries", "core-js", v, 99, "#e5a00d");
    }

    // UI Frameworks & Fonts
    if (hasSrc(/tailwind/) || /\b(flex|grid|px-\d|py-\d|bg-\w+-\d00|text-\w+-\d00)\b/.test(html)) {
      add("UI frameworks", "Tailwind CSS", "", 85, "#38bdf8");
    }
    if (hasSrc(/bootstrap/) || (document.querySelector(".container,.row") && document.querySelector(".btn,.navbar"))) {
      add("UI frameworks", "Bootstrap", "", 90, "#7952b3");
    }
    if (hasSrc(/font-?awesome|fontawesome/)) add("Font scripts", "Font Awesome", "", 99, "#528dd7");
    if (hasSrc(/fonts\.googleapis\.com/)) add("Font scripts", "Google Fonts", "", 100, "#4285f4");

    // CMS & Platforms
    if (/wordpress/i.test(gen) || hasSrc(/wp-content|wp-includes/)) add("CMS", "WordPress", gen.match(/WordPress\s+([\d.]+)/i)?.[1], 99, "#21759b");
    if (/blogger/i.test(gen) || /blogspot\.com|blogger\.com/i.test(location.host) || hasSrc(/blogger\.com/)) add("Blogs", "Blogger", "", 99, "#ff5722");
    if (/shopify/i.test(html) || window.Shopify) add("Ecommerce", "Shopify", "", 99, "#95bf47");
    if (/wix\.com/i.test(html)) add("CMS", "Wix", "", 95, "#faad4d");

    // Analytics, PaaS, CDN, Maps, Performance, Misc
    if (window.gtag || window.ga || hasSrc(/googletagmanager\.com|google-analytics\.com/)) add("Analytics", "Google Analytics", "", 99, "#e37400");
    if (window.DD_RUM || hasSrc(/datadoghq/)) add("Analytics", "Datadog", "", 99, "#632ca6");
    if (window.fbq || hasSrc(/connect\.facebook\.net/)) add("Analytics", "Facebook Pixel", "", 99, "#1877f2");
    if (window.Sentry) add("Analytics", "Sentry", "", 99, "#362d59");
    if (/github\.io$/i.test(location.host)) add("PaaS", "GitHub Pages", "", 100, "#f5f5f7");
    if (/vercel\.app$/i.test(location.host)) add("PaaS", "Vercel", "", 99, "#ffffff");
    if (/netlify\.app$/i.test(location.host)) add("PaaS", "Netlify", "", 99, "#00c7b7");
    if (hasSrc(/cdnjs\.cloudflare\.com/)) add("CDN", "cdnjs", "", 100, "#d9643a");
    if (hasSrc(/ajax\.googleapis\.com/)) add("CDN", "Google Hosted Libraries", "", 100, "#4285f4");
    if (/cloudflare/i.test(html)) add("CDN", "Cloudflare", "", 90, "#f38020");
    if (window.google?.maps || hasSrc(/maps\.google|maps\.googleapis/) || document.querySelector('iframe[src*="google.com/maps"]')) {
      add("Maps", "Google Maps", "", 100, "#34a853");
    }
    if (window.Turbo) add("Performance", "Turbo", "", 95, "#00a8e8");
    if (document.querySelector("[fetchpriority]")) add("Performance", "Priority Hints", "", 100, "#f59e0b");
    if (document.querySelector('link[type="application/rss+xml"],link[type="application/atom+xml"]')) add("Miscellaneous", "RSS", "", 100, "#f26522");
    if (document.querySelector('meta[property^="og:"]')) add("Miscellaneous", "Open Graph", "", 100, "#3b82f6");
    if (document.querySelector('script[type="application/ld+json"]')) add("SEO", "JSON-LD", "", 99, "#10b981");
    if ("serviceWorker" in navigator && navigator.serviceWorker.controller) add("Miscellaneous", "Service Worker", "", 100, "#8b5cf6");

    return found;
  }

  function highlight(el, persist) {
    if (!el || !el.getBoundingClientRect) return;
    const r = el.getBoundingClientRect();
    let box = document.getElementById("__mdf_insp_hl");
    if (!box) {
      box = document.createElement("div");
      box.id = "__mdf_insp_hl";
      box.style.cssText = "position:fixed;pointer-events:none;z-index:2147483646;border:2px solid #0a84ff;background:rgba(10,132,255,0.16);border-radius:3px;";
      (document.body || document.documentElement).appendChild(box);
    }
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    box.style.display = "block";
    clearTimeout(window.__mdfHlTimer);
    if (!persist) {
      window.__mdfHlTimer = setTimeout(() => { if (box) box.style.display = "none"; }, 1800);
    }
  }

  function sendSnapshot(extra) {
    if (!window.ipc) return;
    const tree = serializeNode(document.documentElement, [], 0, { count: 280 });
    const el = nodeByPath(selectedPath);
    const payload = JSON.stringify({
      tree,
      selectedPath,
      styles: getStyles(el),
      logs,
      network: netLogs.concat(collectResources()),
      storage: {
        local: readStorage(window.localStorage),
        session: readStorage(window.sessionStorage),
        cookie: document.cookie || "",
      },
      sources: collectSources(),
      perf: collectPerf(),
      audit: collectAudit(),
      extras: collectMediaAndAnim(),
      techStack: detectTechnologies(),
      changes,
      netCond: { offline: netOffline, slowMs: netSlowMs },
      ua: navigator.userAgent,
      pickerActive,
      searchResults: extra?.searchResults || null,
    });
    window.ipc.postMessage(JSON.stringify({ cmd: "inspector_data", payload }));
  }

  window.addEventListener("mousemove", (e) => {
    if (!pickerActive) return;
    const target = document.elementFromPoint(e.clientX, e.clientY);
    if (target && target.id !== "__mdf_insp_hl") highlight(target, true);
  }, true);

  window.addEventListener("click", (e) => {
    if (!pickerActive) return;
    e.preventDefault();
    e.stopPropagation();
    pickerActive = false;
    const target = document.elementFromPoint(e.clientX, e.clientY);
    if (target && target.id !== "__mdf_insp_hl") {
      selectedPath = pathOf(target);
      highlight(target, false);
    }
    sendSnapshot();
  }, true);

  window.__mdfInspector = {
    refresh() { sendSnapshot(); },
    startPicker() { pickerActive = !pickerActive; sendSnapshot(); },
    select(path) {
      selectedPath = Array.isArray(path) ? path : [];
      highlight(nodeByPath(selectedPath), false);
      sendSnapshot();
    },
    setStyle(path, prop, value) {
      const el = nodeByPath(path);
      if (el && el.style) {
        el.style.setProperty(prop, value);
        changes.unshift(`<${el.tagName.toLowerCase()}> ${prop}: ${value}`);
        if (changes.length > 50) changes.pop();
        highlight(el, false);
      }
      sendSnapshot();
    },
    editHtml(path, html) {
      const el = nodeByPath(path);
      if (el) {
        const tag = el.tagName.toLowerCase();
        if (tag === "html") {
          document.documentElement.innerHTML = html;
        } else if (el.parentElement) {
          el.outerHTML = html;
        }
        changes.unshift(`<${tag}> HTML edited`);
        if (changes.length > 50) changes.pop();
      }
      sendSnapshot();
    },
    deleteNode(path) {
      const el = nodeByPath(path);
      if (el && el.parentElement && el.tagName.toLowerCase() !== "body" && el.tagName.toLowerCase() !== "html") {
        const tag = el.tagName.toLowerCase();
        el.remove();
        selectedPath = path.slice(0, -1);
        changes.unshift(`<${tag}> deleted`);
        if (changes.length > 50) changes.pop();
      }
      sendSnapshot();
    },
    updateInlineStyle(index, cssText) {
      const el = document.querySelectorAll("style")[index];
      if (el) {
        el.textContent = cssText;
        changes.unshift(`<style>[${index}] updated (${cssText.length} chars)`);
      }
      sendSnapshot();
    },
    setStorage(kind, key, value) {
      try {
        const st = kind === "session" ? window.sessionStorage : window.localStorage;
        if (value === null) st.removeItem(key); else st.setItem(key, value);
      } catch {}
      sendSnapshot();
    },
    setNetCond(offline, slowMs) {
      netOffline = !!offline;
      netSlowMs = Number(slowMs) || 0;
      sendSnapshot();
    },
    setRender(mode, enabled) {
      let st = document.getElementById("__mdf_render_style");
      if (!st) {
        st = document.createElement("style");
        st.id = "__mdf_render_style";
        document.head?.appendChild(st);
      }
      const rules = window.__mdfRenderRules || (window.__mdfRenderRules = {});
      rules[mode] = !!enabled;
      let css = "";
      if (rules.outlines) css += "* { outline: 1px solid rgba(255,90,90,0.45) !important; }\n";
      if (rules.grayscale) css += "html { filter: grayscale(1) !important; }\n";
      if (rules.dark) css += "html { filter: invert(0.92) hue-rotate(180deg) !important; }\n";
      st.textContent = css;
    },
    searchAll(query) {
      const q = String(query || "").trim().toLowerCase();
      const hits = [];
      if (q) {
        document.querySelectorAll("*").forEach(el => {
          if (hits.length >= 40) return;
          const txt = (el.outerHTML || "").slice(0, 180);
          if (txt.toLowerCase().includes(q)) hits.push(txt.replace(/\s+/g, " "));
        });
      }
      sendSnapshot({ searchResults: hits });
    },
    clearLogs() { logs.length = 0; sendSnapshot(); },
    clearNet() { netLogs.length = 0; sendSnapshot(); },
    addWatch(expr) {
      const e = String(expr || "").trim();
      if (e && !watchExprs.includes(e)) watchExprs.push(e);
      sendSnapshot();
    },
    removeWatch(idx) {
      if (idx >= 0 && idx < watchExprs.length) watchExprs.splice(idx, 1);
      sendSnapshot();
    },
    setXhrWatch(pat) { watchXhrPattern = String(pat || "").trim(); sendSnapshot(); },
    setClickWatch(on) { watchClickEvents = !!on; sendSnapshot(); },
    setDomWatch(sel) {
      watchDomSelector = String(sel || "").trim();
      if (domObserver) { domObserver.disconnect(); domObserver = null; }
      if (watchDomSelector) {
        try {
          const target = document.querySelector(watchDomSelector);
          if (target) {
            domObserver = new MutationObserver((muts) => {
              dbgEvents.unshift(`[DOM ${muts[0]?.type || "mutation"}] ${watchDomSelector}`);
              if (dbgEvents.length > 50) dbgEvents.pop();
            });
            domObserver.observe(target, { attributes: true, childList: true, subtree: true });
          }
        } catch {}
      }
      sendSnapshot();
    },
    clearDbgEvents() { dbgEvents.length = 0; sendSnapshot(); },
    eval(code) {
      pushLog("info", ["> " + code]);
      try {
        const res = (0, eval)(code);
        pushLog("log", [res === undefined ? "undefined" : res]);
      } catch (err) {
        pushLog("error", [err?.message || String(err)]);
      }
      sendSnapshot();
    },
  };
})();
