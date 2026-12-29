(() => {
  if (window.__mdfInspInit) return;
  window.__mdfInspInit = true;

  const logs = [];
  const netLogs = [];
  const MAX_LOGS = 100;
  let selectedPath = [0];
  let pickerActive = false;

  function pushLog(level, args) {
    const text = Array.from(args).map(a => {
      try {
        return typeof a === "object" ? JSON.stringify(a) : String(a);
      } catch {
        return String(a);
      }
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
  window.addEventListener("error", (e) => pushLog("error", [e.message || "Script error"]));

  function pushNet(entry) {
    netLogs.unshift(entry);
    if (netLogs.length > MAX_LOGS) netLogs.pop();
  }

  if (window.fetch) {
    const origFetch = window.fetch.bind(window);
    window.fetch = async (input, init) => {
      const url = typeof input === "string" ? input : (input?.url || String(input));
      const method = (init?.method || "GET").toUpperCase();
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
    if (el.id === "__mdf_insp_hl") return null;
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
    if (!el) return { computed: {}, inline: "" };
    const cs = window.getComputedStyle(el);
    const props = [
      "display", "position", "top", "left", "width", "height",
      "margin", "padding", "color", "background-color", "font-size",
      "font-family", "font-weight", "line-height", "border", "border-radius",
      "flex-direction", "justify-content", "align-items", "gap", "z-index", "overflow"
    ];
    const computed = {};
    for (const p of props) computed[p] = cs.getPropertyValue(p);
    return {
      tag: (el.tagName || "").toLowerCase(),
      id: el.id || "",
      cls: typeof el.className === "string" ? el.className.trim() : "",
      inline: el.getAttribute("style") || "",
      computed,
    };
  }

  function readStorage(store) {
    const out = [];
    try {
      for (let i = 0; i < Math.min(store.length, 50); i++) {
        const k = store.key(i);
        out.push({ key: k, value: String(store.getItem(k) || "").slice(0, 120) });
      }
    } catch {}
    return out;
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

  function sendSnapshot() {
    if (!window.ipc) return;
    const tree = serializeNode(document.documentElement, [], 0, { count: 280 });
    const el = nodeByPath(selectedPath);
    const payload = JSON.stringify({
      tree,
      selectedPath,
      styles: getStyles(el),
      logs,
      network: netLogs,
      storage: {
        local: readStorage(window.localStorage),
        session: readStorage(window.sessionStorage),
        cookie: document.cookie || "",
      },
      pickerActive,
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
    refresh() {
      sendSnapshot();
    },
    startPicker() {
      pickerActive = !pickerActive;
      sendSnapshot();
    },
    select(path) {
      selectedPath = Array.isArray(path) ? path : [];
      const el = nodeByPath(selectedPath);
      highlight(el, false);
      sendSnapshot();
    },
    setStyle(path, prop, value) {
      const el = nodeByPath(path);
      if (el && el.style) {
        el.style.setProperty(prop, value);
        highlight(el, false);
      }
      sendSnapshot();
    },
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
