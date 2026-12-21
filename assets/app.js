'use strict';
(() => {
  // UI elements precede the document, so these win over any clashing heading id.
  const $ = (id) => document.getElementById(id);
  const root = document.documentElement;
  const doc = $('pk-doc'), outline = $('pk-outline'), toastBox = $('pk-toast');
  const findBar = $('pk-find'), query = $('pk-query'), count = $('pk-count');
  const send = (cmd, value) => window.ipc.postMessage(JSON.stringify({ cmd, value }));
  const store = {
    get: (key) => { try { return localStorage.getItem(key); } catch { return null; } },
    set: (key, value) => { try { localStorage.setItem(key, value); } catch { /* not persisted */ } },
  };

  // ---- Content -----------------------------------------------------------

  let current = '';
  const scrolls = new Map();
  // HTML of each top-level block before highlighting, to spot unchanged ones.
  let sources = [...doc.children].map((el) => el.outerHTML);

  function parse(html) {
    const template = document.createElement('template');
    template.innerHTML = html;
    return [...template.content.children];
  }

  /** Swap only the blocks that changed, holding the reader's place. */
  function patch(html) {
    const next = parse(html);
    const nextSources = next.map((el) => el.outerHTML);
    const old = [...doc.children];
    const shortest = Math.min(old.length, next.length);
    let head = 0, tail = 0;
    while (head < shortest && sources[head] === nextSources[head]) head++;
    while (tail < shortest - head && sources[old.length - 1 - tail] === nextSources[next.length - 1 - tail]) tail++;

    const kept = [...old.slice(0, head), ...old.slice(old.length - tail)];
    const anchor = kept.find((el) => el.getBoundingClientRect().bottom > 0);
    const before = anchor?.getBoundingClientRect().top;
    const after = old[old.length - tail] ?? null;
    old.slice(head, old.length - tail).forEach((el) => el.remove());
    for (const el of next.slice(head, next.length - tail)) doc.insertBefore(el, after);
    if (anchor) scrollBy(0, anchor.getBoundingClientRect().top - before);
    sources = nextSources;
  }

  function show({ html, key, title, fragment, reload }) {
    if (reload) {
      patch(html);
    } else {
      scrolls.set(current, scrollY);
      const blocks = parse(html);
      sources = blocks.map((el) => el.outerHTML);
      doc.replaceChildren(...blocks);
      if (fragment) jump(fragment);
      else scrollTo(0, scrolls.get(key) ?? 0);
    }
    current = key;
    document.title = title;
    if (!outline.hidden) buildOutline();
    if (!findBar.hidden) search(false);
  }

  function highlight(pairs) {
    const html = new Map(pairs);
    for (const el of doc.querySelectorAll('code[data-hl]')) {
      const value = html.get(el.dataset.hl);
      if (value === undefined || el.dataset.done) continue;
      el.innerHTML = value;
      el.dataset.done = '1';
    }
    if (!findBar.hidden) search(false);
  }

  // ---- Links -------------------------------------------------------------

  function jump(fragment) {
    let id = fragment;
    try { id = decodeURIComponent(fragment); } catch { /* use as written */ }
    if (!id) return scrollTo(0, 0);
    const byId = (value) => doc.querySelector(`[id="${CSS.escape(value)}"], a[name="${CSS.escape(value)}"]`);
    const target = byId(id) ?? byId(id.toLowerCase());
    if (!target) return;
    for (let el = target.closest('details'); el; el = el.parentElement.closest('details')) el.open = true;
    target.scrollIntoView();
  }

  document.addEventListener('click', (event) => {
    const link = event.target.closest?.('a[href]');
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute('href');
    if (href.startsWith('#')) jump(href.slice(1));
    else send('link', href);
  });

  // ---- Outline -----------------------------------------------------------

  let entries = [];
  function buildOutline() {
    const headings = [...doc.querySelectorAll('h1, h2, h3, h4')].filter((h) => h.textContent.trim());
    const top = Math.min(...headings.map((h) => +h.tagName[1]));
    entries = headings.map((heading) => {
      const item = document.createElement('button');
      item.type = 'button';
      item.textContent = heading.textContent.trim();
      item.dataset.level = heading.tagName[1] - top;
      item.addEventListener('click', () => heading.scrollIntoView());
      return { heading, item };
    });
    outline.replaceChildren(...entries.map((entry) => entry.item));
    if (!entries.length) outline.textContent = 'No headings';
    markOutline();
  }

  function markOutline() {
    let active = 0;
    entries.forEach(({ heading }, i) => { if (heading.getBoundingClientRect().top < 80) active = i; });
    entries.forEach(({ item }, i) => {
      if (i !== active) item.removeAttribute('aria-current');
      else if (!item.hasAttribute('aria-current')) {
        item.setAttribute('aria-current', 'true');
        item.scrollIntoView({ block: 'nearest' });
      }
    });
  }

  function toggleOutline(open = outline.hidden) {
    outline.hidden = !open;
    root.classList.toggle('pk-with-outline', open);
    store.set('outline', open ? '1' : '');
    if (open) buildOutline();
  }

  let ticking = false;
  addEventListener('scroll', () => {
    if (ticking || outline.hidden) return;
    ticking = true;
    requestAnimationFrame(() => { ticking = false; markOutline(); });
  }, { passive: true });

  // ---- Find --------------------------------------------------------------

  const canHighlight = 'highlights' in CSS;
  let matches = [], active = -1;

  function search(move = true) {
    const previous = active;
    matches = [];
    active = -1;
    const needle = query.value.toLowerCase();
    if (needle) {
      // Match over joined text, so hits can span inline elements and tokens.
      const nodes = [], starts = [];
      let text = '';
      const walker = document.createTreeWalker(doc, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        nodes.push(walker.currentNode);
        starts.push(text.length);
        text += walker.currentNode.data;
      }
      const lower = text.toLowerCase();
      const haystack = lower.length === text.length ? lower : text;
      let n = 0;
      const locate = (offset) => {
        while (n + 1 < starts.length && starts[n + 1] <= offset) n++;
        return [nodes[n], offset - starts[n]];
      };
      for (let at = haystack.indexOf(needle); at >= 0; at = haystack.indexOf(needle, at + needle.length)) {
        const range = document.createRange();
        range.setStart(...locate(at));
        const [node, offset] = locate(at + needle.length - 1);
        range.setEnd(node, offset + 1);
        matches.push(range);
      }
    }
    if (canHighlight) CSS.highlights.set('pk-match', new Highlight(...matches));
    if (!matches.length) { select(-1, false); return; }
    if (!move) { select(Math.min(Math.max(previous, 0), matches.length - 1), false); return; }
    const visible = matches.findIndex((range) => range.getBoundingClientRect().top >= 0);
    select(visible < 0 ? 0 : visible, true);
  }

  function select(index, scroll) {
    active = index;
    count.textContent = query.value ? `${index + 1} of ${matches.length}` : '';
    const range = matches[index];
    if (canHighlight) CSS.highlights.set('pk-active', range ? new Highlight(range) : new Highlight());
    if (!range || !scroll) return;
    for (let el = range.startContainer.parentElement.closest('details'); el; el = el.parentElement.closest('details')) el.open = true;
    const { top, bottom } = range.getBoundingClientRect();
    if (top < 60 || bottom > innerHeight - 40) scrollBy(0, top - innerHeight / 3);
  }

  const step = (by) => {
    if (findBar.hidden) return openFind();
    if (matches.length) select((active + by + matches.length) % matches.length, true);
  };
  function openFind() {
    const selected = getSelection().toString().trim();
    findBar.hidden = false;
    if (selected && !selected.includes('\n')) query.value = selected;
    query.focus();
    query.select();
    search();
  }
  function closeFind() {
    findBar.hidden = true;
    if (canHighlight) CSS.highlights.clear();
    query.blur();
  }
  query.addEventListener('input', () => search());
  findBar.addEventListener('submit', (event) => event.preventDefault());
  $('pk-prev').addEventListener('click', () => step(-1));
  $('pk-next').addEventListener('click', () => step(1));
  $('pk-done').addEventListener('click', closeFind);

  // ---- Appearance --------------------------------------------------------

  let toastTimer;
  function toast(message) {
    toastBox.textContent = message;
    toastBox.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toastBox.hidden = true; }, 2200);
  }

  function setTheme(theme) {
    if (theme === 'light' || theme === 'dark') root.dataset.theme = theme;
    else delete root.dataset.theme;
    send('theme', theme);
  }
  function cycleTheme() {
    const next = { light: 'dark', dark: 'system' }[root.dataset.theme] ?? 'light';
    setTheme(next);
    store.set('theme', next);
    toast(`Theme: ${next}`);
  }

  let zoom = 1;
  function setZoom(value) {
    zoom = Math.min(3, Math.max(0.5, Math.round(value * 10) / 10)) || 1;
    root.style.fontSize = `${zoom * 100}%`;
    store.set('zoom', zoom);
  }

  // ---- Commands ----------------------------------------------------------

  const commands = {
    'find': openFind,
    'find-next': () => step(1),
    'find-previous': () => step(-1),
    'outline': () => toggleOutline(),
    'theme': cycleTheme,
    'zoom-in': () => setZoom(zoom + 0.1),
    'zoom-out': () => setZoom(zoom - 0.1),
    'zoom-reset': () => setZoom(1),
  };
  const run = (name) => (commands[name] ? commands[name]() : send(name));

  // On macOS the menu bar owns these shortcuts.
  const isMac = navigator.platform.startsWith('Mac');
  const shortcuts = {
    'o': 'open', 'r': 'reload', 'w': 'close', 'p': 'print', 'f': 'find', 'g': 'find-next',
    'G': 'find-previous', '\\': 'outline', 'T': 'theme', '=': 'zoom-in', '+': 'zoom-in',
    '-': 'zoom-out', '0': 'zoom-reset', '[': 'back', ']': 'forward',
  };
  addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !findBar.hidden) return closeFind();
    if (event.key === 'Enter' && event.target === query) {
      event.preventDefault();
      return step(event.shiftKey ? -1 : 1);
    }
    if (isMac) return;
    const name = event.ctrlKey && !event.altKey ? shortcuts[event.key]
      : event.altKey ? { ArrowLeft: 'back', ArrowRight: 'forward' }[event.key]
      : event.key === 'F5' ? 'reload' : undefined;
    if (!name) return;
    event.preventDefault();
    run(name);
  });

  setTheme(store.get('theme'));
  setZoom(parseFloat(store.get('zoom')) || 1);
  if (store.get('outline')) toggleOutline(true);

  window.peek = { show, highlight, run, toast };
  send('ready');
})();
