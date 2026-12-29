(() => {
  if (window.__mdfCtxInit) return;
  window.__mdfCtxInit = true;

  let host = null;

  function closeMenu() {
    if (host) {
      host.remove();
      host = null;
    }
  }

  function postIpc(payload) {
    if (window.ipc) {
      window.ipc.postMessage(JSON.stringify({ cmd: "context", raw: JSON.stringify(payload) }));
    }
  }

  function openInTab(url) {
    if (window.ipc) {
      window.ipc.postMessage(JSON.stringify({ cmd: "open_in_tab", url }));
    }
  }

  function savePageHtml() {
    const html = "<!DOCTYPE html>\n" + document.documentElement.outerHTML;
    const blob = new Blob([html], { type: "text/html;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    const safeTitle = (document.title || "page").replace(/[\\/:*?"<>|]+/g, "_").slice(0, 60);
    a.href = url;
    a.download = safeTitle + ".html";
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function openMenu(x, y, link, sel) {
    closeMenu();
    host = document.createElement("div");
    host.style.cssText = "position:fixed;inset:0;z-index:2147483647;pointer-events:none;";
    const shadow = host.attachShadow({ mode: "open" });

    const style = document.createElement("style");
    style.textContent = `
      .menu {
        position: fixed;
        min-width: 248px;
        background: rgba(34, 34, 37, 0.96);
        backdrop-filter: blur(18px);
        -webkit-backdrop-filter: blur(18px);
        border: 1px solid rgba(255, 255, 255, 0.13);
        border-radius: 12px;
        box-shadow: 0 14px 38px rgba(0, 0, 0, 0.48);
        color: #f5f5f7;
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
        font-size: 13px;
        padding: 6px;
        pointer-events: auto;
        user-select: none;
      }
      .top-icons {
        display: grid;
        grid-template-columns: repeat(4, 1fr);
        gap: 4px;
        padding: 2px 2px 6px;
        border-bottom: 1px solid rgba(255, 255, 255, 0.10);
        margin-bottom: 4px;
      }
      .icon-btn {
        height: 32px;
        border: none;
        border-radius: 8px;
        background: transparent;
        color: #d1d1d6;
        cursor: pointer;
        display: flex;
        align-items: center;
        justify-content: center;
      }
      .icon-btn:hover { background: rgba(255, 255, 255, 0.10); color: #ffffff; }
      .icon-btn svg { width: 16px; height: 16px; stroke: currentColor; fill: none; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
      .item {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 7px 10px;
        border-radius: 7px;
        cursor: pointer;
        color: #f5f5f7;
      }
      .item:hover { background: #0a84ff; color: #ffffff; }
      .sep { height: 1px; background: rgba(255, 255, 255, 0.10); margin: 4px 6px; }
      .badge { font-size: 11px; opacity: 0.72; }
    `;

    const menu = document.createElement("div");
    menu.className = "menu";

    const top = document.createElement("div");
    top.className = "top-icons";
    const icons = [
      { title: "Back", svg: '<polyline points="15 18 9 12 15 6"/>', fn: () => postIpc({ cmd: "back" }) },
      { title: "Forward", svg: '<polyline points="9 18 15 12 9 6"/>', fn: () => postIpc({ cmd: "forward" }) },
      { title: "Reload", svg: '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/>', fn: () => postIpc({ cmd: "reload" }) },
      { title: "Bookmark", svg: '<polygon points="12 3 14.9 8.9 21.4 9.8 16.7 14.4 17.8 20.9 12 17.8 6.2 20.9 7.3 14.4 2.6 9.8 9.1 8.9 12 3"/>', fn: () => postIpc({ cmd: "toggle_bookmark" }) }
    ];
    for (const ic of icons) {
      const b = document.createElement("button");
      b.className = "icon-btn";
      b.title = ic.title;
      b.innerHTML = `<svg viewBox="0 0 24 24">${ic.svg}</svg>`;
      b.onclick = () => { closeMenu(); ic.fn(); };
      top.appendChild(b);
    }
    menu.appendChild(top);

    function addItem(label, rightText, fn) {
      const row = document.createElement("div");
      row.className = "item";
      const l = document.createElement("span");
      l.textContent = label;
      row.appendChild(l);
      if (rightText) {
        const r = document.createElement("span");
        r.className = "badge";
        r.textContent = rightText;
        row.appendChild(r);
      }
      row.onclick = () => { closeMenu(); fn(); };
      menu.appendChild(row);
    }

    function addSep() {
      const s = document.createElement("div");
      s.className = "sep";
      menu.appendChild(s);
    }

    if (link) {
      addItem("Open Link in New Tab", "", () => openInTab(link));
      addItem("Copy Link Address", "", () => navigator.clipboard?.writeText(link));
      addSep();
    }
    if (sel) {
      addItem("Copy", "Ctrl+C", () => navigator.clipboard?.writeText(sel));
      addItem("Ask Gemini (Selection)", "↗", () => {
        navigator.clipboard?.writeText(sel);
        postIpc({ cmd: "ask_ai", text: sel });
      });
      addSep();
    }

    addItem("Save Page As...", "Ctrl+S", savePageHtml);
    addItem("Select All", "Ctrl+A", () => document.execCommand("selectAll"));
    addSep();
    addItem("Ask Gemini", "›", () => postIpc({ cmd: "ask_ai", text: sel }));
    addSep();
    addItem("View Page Source", "", () => postIpc({ cmd: "view_page_source" }));
    addItem("Responsive Design Mode", "", () => postIpc({ cmd: "toggle_responsive" }));
    addItem("Inspect", "F12", () => postIpc({ cmd: "inspect_element" }));

    shadow.append(style, menu);
    (document.body || document.documentElement).appendChild(host);

    const rect = menu.getBoundingClientRect();
    const px = Math.min(x, Math.max(8, window.innerWidth - rect.width - 8));
    const py = Math.min(y, Math.max(8, window.innerHeight - rect.height - 8));
    menu.style.left = px + "px";
    menu.style.top = py + "px";
  }

  window.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    e.stopPropagation();
    const link = e.target?.closest?.("a[href]")?.href || "";
    const sel = window.getSelection()?.toString().trim() || "";
    openMenu(e.clientX, e.clientY, link, sel);
  }, true);

  window.addEventListener("mousedown", (e) => {
    if (host && !e.composedPath().includes(host)) closeMenu();
  }, true);
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeMenu();
  }, true);
  window.addEventListener("scroll", closeMenu, true);
  window.addEventListener("resize", closeMenu, true);
  window.addEventListener("blur", closeMenu, true);
})();
