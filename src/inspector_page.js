(() => {
  if (window.__mdfInspInit) return;
  window.__mdfInspInit = true;

  const logs = [];
  const MAX_LOGS = 80;
  let selectedPath = [0];

  function pushLog(level, args) {
    const text = Array.from(args).map(a => {
      try {
        return typeof a === "object" ? JSON.stringify(a) : String(a);
      } catch {
        return String(a);
      }
    }).join(" ");
    logs.push({ level, text, time: new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" }) });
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
    budget.count--;
    const tag = (el.tagName || "").toLowerCase();
    if (!tag) return null;
    const children = [];
    const maxCh = Math.min(el.children ? el.children.length : 0, 24);
    for (let i = 0; i < maxCh; i++) {
      const ch = serializeNode(el.children[i], path.concat(i), depth + 1, budget);
      if (ch) children.push(ch);
    }
    let text = "";
    if (children.length === 0) {
      text = (el.textContent || "").trim().slice(0, 60);
    }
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
      "display", "position", "width", "height", "margin", "padding",
      "color", "background-color", "font-size", "font-family",
      "font-weight", "line-height", "border", "border-radius",
      "flex-direction", "justify-content", "align-items", "gap"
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

  function highlight(el) {
    if (!el || !el.getBoundingClientRect) return;
    const r = el.getBoundingClientRect();
    let box = document.getElementById("__mdf_insp_hl");
    if (!box) {
      box = document.createElement("div");
      box.id = "__mdf_insp_hl";
      box.style.cssText = "position:fixed;pointer-events:none;z-index:2147483646;border:2px solid #0a84ff;background:rgba(10,132,255,0.16);border-radius:3px;transition:all 0.12s;";
      (document.body || document.documentElement).appendChild(box);
    }
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    box.style.display = "block";
    clearTimeout(window.__mdfHlTimer);
    window.__mdfHlTimer = setTimeout(() => { if (box) box.style.display = "none"; }, 1800);
  }

  function sendSnapshot() {
    if (!window.ipc) return;
    const tree = serializeNode(document.documentElement, [], 0, { count: 260 });
    const el = nodeByPath(selectedPath);
    const payload = JSON.stringify({
      tree,
      selectedPath,
      styles: getStyles(el),
      logs,
    });
    window.ipc.postMessage(JSON.stringify({ cmd: "inspector_data", payload }));
  }

  window.__mdfInspector = {
    refresh() {
      sendSnapshot();
    },
    select(path) {
      selectedPath = Array.isArray(path) ? path : [];
      const el = nodeByPath(selectedPath);
      highlight(el);
      sendSnapshot();
    },
    setStyle(path, prop, value) {
      const el = nodeByPath(path);
      if (el && el.style) {
        el.style.setProperty(prop, value);
        highlight(el);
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
