/* =============================================================================
 * KITE :: PROGRESSIVE ENHANCEMENT + THEME SYSTEM
 * =============================================================================
 * Modern ES6+ implementation.
 * Adds: heading IDs, auto TOC, smooth scroll, scrollspy, in-page search,
 * card filtering, keyboard accessibility, and theme picker.
 * ========================================================================= */
(() => {
  "use strict";

  // --- HELPERS ---
  const slug = (text) =>
    text
      .toLowerCase()
      .trim()
      .replace(/[^\p{L}\p{N}]+/gu, "-")
      .replace(/^-+|-+$/g, "");

  const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

  const debounce = (fn, ms) => {
    let t;
    return (...args) => {
      clearTimeout(t);
      t = setTimeout(() => fn(...args), ms);
    };
  };

  const el = (tag, cls, html) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (html != null) e.innerHTML = html;
    return e;
  };

  // --- SEARCH HIGHLIGHTING ---
  const clearHighlights = (root) => {
    root.querySelectorAll("mark.kite-hit").forEach((m) => {
      m.replaceWith(document.createTextNode(m.textContent));
    });
    root.normalize();
  };

  const highlight = (root, query) => {
    if (!query) return;
    const rx = new RegExp(`(${escapeRe(query)})`, "gi");
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => {
        if (!n.nodeValue.trim()) return NodeFilter.FILTER_REJECT;
        const p = n.parentNode;
        if (p && p.closest("mark, script, style, button"))
          return NodeFilter.FILTER_REJECT;
        rx.lastIndex = 0;
        return rx.test(n.nodeValue)
          ? NodeFilter.FILTER_ACCEPT
          : NodeFilter.FILTER_REJECT;
      },
    });

    const targets = [];
    let n;
    while ((n = walker.nextNode())) targets.push(n);

    targets.forEach((node) => {
      const frag = document.createDocumentFragment();
      const s = node.nodeValue;
      let last = 0;
      let m;
      rx.lastIndex = 0;

      while ((m = rx.exec(s))) {
        if (m.index > last)
          frag.appendChild(document.createTextNode(s.slice(last, m.index)));
        const mark = el("mark", "kite-hit");
        mark.textContent = m[0];
        frag.appendChild(mark);
        last = m.index + m[0].length;
        if (m.index === rx.lastIndex) rx.lastIndex++;
      }
      if (last < s.length)
        frag.appendChild(document.createTextNode(s.slice(last)));
      node.parentNode.replaceChild(frag, node);
    });
  };

  const makeSearch = (placeholder, onInput) => {
    const box = el("div", "kite-search");
    const input = el("input");
    input.type = "search";
    input.setAttribute("aria-label", placeholder);
    input.placeholder = placeholder;
    box.appendChild(input);
    input.addEventListener(
      "input",
      debounce(() => onInput(input.value.trim()), 150),
    );
    return box;
  };

  // --- SMOOTH SCROLL ---
  const enableSmoothScroll = () => {
    document.querySelectorAll('a[href^="#"]').forEach((anchor) => {
      anchor.addEventListener("click", function (e) {
        if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
        const targetId = this.getAttribute("href").slice(1);
        const targetEl = document.getElementById(targetId);
        if (targetEl) {
          e.preventDefault();
          targetEl.scrollIntoView({
            behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth",
            block: "start",
          });
          history.pushState(null, null, `#${targetId}`);
        }
      });
    });
  };

  // --- DOC ENHANCEMENT ---
  const enhanceDoc = (article) => {
    const sections = Array.from(article.querySelectorAll(".kite-section"));
    const headings = article.querySelectorAll(
      ".kite-section h2, .kite-section h3",
    );

    headings.forEach((h) => {
      if (!h.id)
        h.id =
          slug(h.textContent) || `s-${Math.random().toString(36).slice(2, 7)}`;
      const sec = h.closest(".kite-section");
      if (sec && !sec.id) sec.id = `section-${h.id}`;
    });

    const toc = article.querySelector("nav.kite-toc");
    let empty = null;

    if (toc) {
      if (toc.hasAttribute("data-auto")) {
        const ol = el("ol");
        article.querySelectorAll(".kite-section h2").forEach((h) => {
          const li = el("li");
          const a = el("a");
          a.href = `#${h.closest(".kite-section").id}`;
          const title = h.cloneNode(true);
          title.querySelectorAll(".kite-badge").forEach((badge) => badge.remove());
          a.textContent = title.textContent.trim();
          li.appendChild(a);
          ol.appendChild(li);
        });
        const oldList = toc.querySelector("ol, ul");
        oldList ? oldList.replaceWith(ol) : toc.appendChild(ol);
      }

      const sectionText = new Map(sections.map((sec) => [sec, sec.textContent.toLowerCase()]));
      const search = makeSearch("Поиск по документу…", (q) => {
        clearHighlights(article);
        let anyVisible = false;
        sections.forEach((sec) => {
          if (sec.contains(toc)) return;
          const hit =
            !q || sectionText.get(sec).includes(q.toLowerCase());
          sec.classList.toggle("is-hidden", !hit);
          const link = toc.querySelector(`a[href="#${CSS.escape(sec.id)}"]`);
          link?.closest("li")?.classList.toggle("is-hidden", !hit);
          if (hit) {
            anyVisible = true;
            if (q) highlight(sec, q);
          }
        });
        if (empty) empty.classList.toggle("is-shown", !!q && !anyVisible);
      });

      const heading = toc.querySelector("h2");
      heading ? heading.after(search) : toc.prepend(search);

      empty = el("p", "kite-empty", "Ничего не найдено.");
      toc.after(empty);

      // Scrollspy
      const links = {};
      toc.querySelectorAll('a[href^="#"]').forEach((a) => {
        links[a.getAttribute("href").slice(1)] = a;
      });

      const spy = new IntersectionObserver(
        (entries) => {
          // Find the topmost intersecting entry
          const visible = entries.filter((e) => e.isIntersecting);
          if (visible.length && links[visible[0].target.id]) {
            Object.values(links).forEach((a) =>
              a.classList.remove("is-active"),
            );
            links[visible[0].target.id].classList.add("is-active");
          }
        },
        { rootMargin: "-10% 0px -70% 0px", threshold: 0 },
      );

      article
        .querySelectorAll(".kite-section[id]")
        .forEach((s) => spy.observe(s));
    }
  };

  // --- INDEX ENHANCEMENT ---
  const enhanceIndex = (container) => {
    const cards = Array.from(container.querySelectorAll(".kite-card"));
    const empty = el("div", "kite-empty",
      '<img src="./assets/lost.png" alt="" width="58" height="58"> Нет совпадений. Измените запрос или фильтр.');
    const controls = el("div", "kite-filters");
    const count = el("output");
    const star = el("img");
    star.src = "./assets/stars.png";
    star.width = star.height = 32;
    star.alt = "";
    const filters = ["Все", "Active", "APPROVED", "Experimental", "Draft"];
    let active = filters[0];
    const filter = () => {
      const q = search.querySelector("input").value.trim().toLowerCase();
      const number = q.match(/^(?:kite\s*)?0*(\d+)$/i);
      let total = 0;
      for (const card of cards) {
        const matches = number
          ? Number(card.querySelector(".kite-card-num").textContent) === Number(number[1])
          : card.textContent.toLowerCase().includes(q);
        const show = matches && (active === filters[0] ||
          card.querySelector(".kite-status").textContent.trim() === active);
        card.classList.toggle("is-hidden", !show);
        if (show) total++;
      }
      count.textContent = `${total} из ${cards.length}`;
      if (total === 1) count.prepend(star);
      empty.classList.toggle("is-shown", !total);
      container.hidden = !total;
    };
    const search = makeSearch("Номер KITE, тема или вопрос", filter);
    for (const label of filters) {
      const button = el("button", null, label);
      button.type = "button";
      button.setAttribute("aria-pressed", label === active);
      button.addEventListener("click", () => {
        active = label;
        for (const b of controls.querySelectorAll("button"))
          b.setAttribute("aria-pressed", b === button);
        filter();
      });
      controls.append(button);
    }
    controls.append(count);
    container.before(search, controls);
    container.after(empty);
    filter();
  };

  const initReader = (article) => {
    const mast = article.querySelector(".kite-mast");
    if (mast && article.parentElement === document.body) article.prepend(mast);
    const search = article.querySelector('input[type="search"]');
    if (search && article.parentElement === document.body) {
      document.addEventListener("keydown", (event) => {
        if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey ||
            event.target.closest("input, textarea, select, [contenteditable]")) return;
        event.preventDefault();
        search.focus();
        search.select();
      });
    }
    if ("ResizeObserver" in window) {
      const observer = new ResizeObserver((entries) => {
        for (const { target } of entries) {
          const overflows = target.scrollWidth > target.clientWidth + 1;
          target.previousElementSibling.hidden = !overflows;
          if (overflows) target.tabIndex = 0;
          else target.removeAttribute("tabindex");
        }
      });
      for (const table of article.querySelectorAll(".kite-table")) {
        const hint = el("p", "kite-scroll-note", "Прокрутите таблицу по горизонтали");
        hint.hidden = true;
        table.before(hint);
        observer.observe(table);
      }
    }
    for (const block of article.querySelectorAll(".kite-code[data-lang]")) {
      const code = block.querySelector("pre");
      if (!code || !navigator.clipboard) continue;
      const copy = el("button", "kite-copy", "Копировать");
      copy.type = "button";
      let reset;
      copy.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(code.textContent);
          copy.textContent = "Скопировано";
        } catch {
          const range = document.createRange();
          range.selectNodeContents(code);
          const selection = window.getSelection();
          selection.removeAllRanges();
          selection.addRange(range);
          copy.textContent = "Текст выделен";
        }
        clearTimeout(reset);
        reset = setTimeout(() => { copy.textContent = "Копировать"; }, 2000);
      });
      block.append(copy);
    }
  };

  // Built-in themes are local stylesheets. User CSS is opt-in.
  const THEMES = [
    ["original", "KITE Standard", "#ffacd6"],
    ["material1", "Material Design 1", "#ff7043"],
    ["material2", "Material Design 2", "#bb86fc"],
    ["material3", "Material Design 3", "#d0bcff"],
    ["shadcn", "shadcn/ui · Zinc", "#e4e4e7"],
    ["tokyo-night", "Tokyo Night", "#7aa2f7"],
    ["zed-miku", "Zed · Hatsune Miku", "#39c5bb"],
  ];

  const initThemes = () => {
    const mast = document.querySelector("body > .kite .kite-mast");
    if (!mast) return;
    const picker = el("details", "kite-picker");
    const summary = el("summary", null, "Тема");
    const bar = el("div", "kite-theme-bar");
    bar.id = "kite-theme-bar";
    bar.setAttribute("role", "group");
    bar.setAttribute("aria-label", "Выбор темы");
    picker.append(summary, bar);
    mast.append(picker);
    const base = document.querySelector('link[href*="kite.css"]').href;
    const custom = el("details", "kite-custom");
    const form = el("form", "kite-theme-panel");
    const input = el("input");
    input.type = "url";
    input.required = true;
    input.placeholder = "https://example.com/theme.css";
    input.setAttribute("aria-label", "URL своей темы");
    const save = el("button", null, "Применить");
    const reset = el("button", null, "Сбросить");
    reset.type = "button";
    form.append(input, save, reset);
    custom.append(el("summary", null, "Своя тема CSS"), form);
    const error = el("output");
    const buttons = new Map();
    let pending;
    const select = (id, remember = true) => {
      const href = id === "custom" ? input.value.trim() :
        id === "original" ? null : new URL(`themes/kite-${id}.css`, base).href;
      if (pending) pending.remove();
      error.textContent = "";
      const commit = (link) => {
        document.getElementById("kite-theme-override")?.remove();
        if (link) link.id = "kite-theme-override";
        pending = null;
        buttons.forEach((button, key) => {
          button.setAttribute("aria-pressed", key === id);
        });
        custom.classList.toggle("is-active", id === "custom");
        if (remember) {
          try {
            localStorage.setItem("kite-theme", id);
            if (id === "custom") localStorage.setItem("kite-theme-custom-url", href);
            else localStorage.removeItem("kite-theme-custom-url");
          } catch {}
        }
      };
      if (!href) return commit(null);
      const link = document.createElement("link");
      pending = link;
      link.rel = "stylesheet";
      link.href = href;
      link.onload = () => { if (link === pending) commit(link); };
      link.onerror = () => {
        if (link !== pending) return;
        link.remove();
        pending = null;
        error.textContent = "Не удалось загрузить тему. Проверьте адрес.";
      };
      document.head.append(link);
    };
    for (const [id, name, color] of THEMES) {
      const button = el("button", "kite-theme-swatch");
      button.type = "button";
      button.dataset.themeId = id;
      button.style.setProperty("--sample", color);
      button.textContent = name;
      button.addEventListener("click", () => select(id));
      buttons.set(id, button);
      bar.append(button);
    }
    bar.append(custom, error);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      select("custom");
    });
    reset.addEventListener("click", () => {
      input.value = "";
      select("original");
    });
    document.addEventListener("click", (event) => {
      if (picker.open && !picker.contains(event.target)) picker.open = false;
    });
    document.addEventListener("keydown", (event) => {
      if (picker.open && event.key === "Escape") {
        picker.open = false;
        summary.focus();
      }
    });
    picker.addEventListener("toggle", () => {
      if (!picker.open) custom.open = false;
    });
    select("original", false);
    try {
      const saved = localStorage.getItem("kite-theme");
      input.value = localStorage.getItem("kite-theme-custom-url") || "";
      if (buttons.has(saved) || (saved === "custom" && input.checkValidity()))
        select(saved, false);
    } catch {}
  };

  // --- BOOT ---
  const init = () => {
    document.querySelectorAll("article.kite").forEach(enhanceDoc);
    document.querySelectorAll("[data-kite-index]").forEach(enhanceIndex);
    document.querySelectorAll("article.kite").forEach(initReader);
    enableSmoothScroll();
    initThemes();
  };

  document.readyState === "loading"
    ? document.addEventListener("DOMContentLoaded", init)
    : init();
})();
