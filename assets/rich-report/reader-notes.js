"use strict";

// Offsets use DOM UTF-16 units. Across revisions only an unambiguous contextual match is accepted.
window.AtlasReaderNotes = (() => {
  const el = id => document.getElementById(id);
  const dialog = el("note-dialog"), toolbar = el("selection-tools"), library = el("note-library");
  const list = el("note-items"), article = el("report");
  const selector = "p,h1,h2,h3,h4,h5,h6,td,th,li";
  let enabled = false, version = "", notes = [], selected = null, ranges = new Map();
  let blocks = [], targetsLoaded = false;
  function blockOf(node) {
    const block = (node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement)?.closest(selector);
    return block && article.contains(block) && !block.closest(".rich-block,.article-identity,.katex,[hidden]") ? block : null;
  }
  function capture() {
    const selection = getSelection();
    if (source !== stored || draftPreview !== null || !enabled || !selection?.rangeCount || selection.isCollapsed || dialog.open) return null;
    const range = selection.getRangeAt(0);
    const block = blockOf(range.startContainer);
    if (!block || !blocks.includes(block) || block !== blockOf(range.endContainer)) return null;
    const quote = range.toString();
    if (!quote.trim() || quote.length > 2000) return null;
    const prefix = range.cloneRange();
    prefix.selectNodeContents(block);
    prefix.setEnd(range.startContainer, range.startOffset);
    const offset = prefix.toString().length, text = block.textContent;
    if (text.slice(offset, offset + quote.length) !== quote) return null;
    const end = offset + quote.length;
    return {version, block:blocks.indexOf(block), offset, quote,
      before:text.slice(Math.max(0,offset-48),offset), after:text.slice(end,end+48)};
  }
  function domRange(block, start, end) {
    const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
    let base = 0, range = null, node;
    while ((node = walker.nextNode())) {
      const limit = base + node.length;
      if (!range && start < limit) {
        range = document.createRange();
        range.setStart(node,start-base);
      }
      if (range && end <= limit) { range.setEnd(node,end-base); return range; }
      base = limit;
    }
    return null;
  }
  function locate(note) {
    const expected = blocks[note.block];
    if (note.version === version) {
      if (expected?.textContent.slice(note.offset,note.offset+note.quote.length) !== note.quote) return null;
      return domRange(expected,note.offset,note.offset+note.quote.length);
    }
    const needle = note.before + note.quote + note.after;
    let match = null;
    for (const block of blocks) {
      const text = block.textContent, index = text.indexOf(needle);
      if (index < 0) continue;
      if (match || text.indexOf(needle,index+1) >= 0) return null;
      const offset = index + note.before.length;
      match = domRange(block,offset,offset+note.quote.length);
    }
    return match;
  }
  function paint() {
    toolbar.hidden = true;
    ranges = new Map();
    if (enabled) {
      blocks = Array.from(article.querySelectorAll(selector)).filter(node =>
        blockOf(node) === node && !node.querySelector(selector));
      for (const n of notes) {
        const range = locate(n);
        if (range) ranges.set(n.id,range);
      }
    }
    if (window.Highlight && CSS.highlights) CSS.highlights.set("atlas-notes",new Highlight(...ranges.values()));
    library.textContent = notes.length ? "연구 메모 · " + notes.length : "연구 메모";
  }
  async function request(path, change) {
    const response = await fetch(path,change ? {method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(change)} : {});
    if (!response.ok) throw new Error("메모를 읽거나 저장하지 못했습니다. 문서를 다시 열어 확인하세요.");
    return response.json();
  }
  function message(error) { el("note-error").textContent = error.message; }
  function rows() {
    list.replaceChildren();
    if (!notes.length) list.textContent = "아직 저장한 강조나 메모가 없습니다.";
    for (const note of notes) {
      const row = document.createElement("section"), quote = document.createElement("blockquote");
      quote.textContent = note.quote;
      const p = document.createElement("p"); p.textContent = note.memo;
      const jump = document.createElement("button"), range = ranges.get(note.id);
      jump.textContent = range ? "본문으로" : "위치 확인 필요"; jump.disabled = !range;
      jump.onclick = () => { dialog.close(); range.startContainer.parentElement.scrollIntoView({block:"center"}); };
      row.append(quote,p);
      for (const [kind,id] of [["stock",note.stock],["thesis",note.thesis]]) {
        if (!id) continue;
        const label = document.createElement("small");
        label.textContent = (kind === "stock" ? "관련 종목 · " : "투자 가설 · ") +
          (Array.from(el("note-"+kind).options).find(o=>o.value===id)?.textContent ?? "기존 기록");
        row.append(label);
      }
      const remove = document.createElement("button"); remove.textContent = "×"; remove.ariaLabel = "메모 삭제";
      remove.onclick = async () => {
        remove.disabled = true;
        try { await request("notes",{action:"remove",id:note.id}); notes = await request("notes"); paint(); rows(); }
        catch(error) { message(error); remove.disabled = false; }
      };
      row.append(jump,remove); list.append(row);
    }
  }
  async function open(entry) {
    selected = entry;
    toolbar.hidden = true;
    el("note-error").textContent = "";
    el("note-form").hidden = !entry; list.hidden = Boolean(entry);
    el("note-quote").textContent = entry?.quote ?? "";
    el("note-memo").value = ""; el("note-stock").value = ""; el("note-thesis").value = "";
    dialog.showModal();
    try {
      if (!targetsLoaded) {
        for (const [kind,id,name] of await request("note-targets")) el("note-"+kind).add(new Option(name,id));
        targetsLoaded = true;
      }
      notes = await request("notes"); paint(); rows();
    } catch(error) { message(error); }
  }
  document.addEventListener("selectionchange", () => {
    if (!enabled || dialog.open || !document.documentElement.hasAttribute("data-reading")) { toolbar.hidden = true; return; }
    const entry = capture();
    toolbar.hidden = !entry;
    if (entry) {
      const rect = getSelection().getRangeAt(0).getBoundingClientRect();
      toolbar.style.left = Math.max(6,Math.min(innerWidth-toolbar.offsetWidth-6,rect.left))+"px";
      toolbar.style.top = Math.max(4,Math.min(innerHeight-toolbar.offsetHeight-4,rect.bottom+5))+"px";
      selected = entry;
    }
  });
  toolbar.onpointerdown = event => event.preventDefault();
  el("note-add").onclick = () => { if (selected) open(selected); };
  el("note-copy").onclick = () => { if (selected) copyText(selected.quote,"선택한 문장을 복사했습니다."); };
  library.onclick = () => open(null);
  el("note-close").onclick = () => dialog.close();
  el("note-save").onclick = async () => {
    if (!selected) return;
    const save = el("note-save"); save.disabled = true;
    try {
      const note = {...selected,id:crypto.randomUUID(),memo:el("note-memo").value,stock:el("note-stock").value,thesis:el("note-thesis").value};
      await request("notes",{action:"add",note});
      notes = await request("notes"); getSelection().removeAllRanges(); paint(); dialog.close();
    } catch(error) { message(error); } finally { save.disabled = false; }
  };
  return {
    async init(state) {
      enabled = state.canAnnotate === true; version = state.version;
      library.hidden = !enabled;
      if (enabled) {
        try { notes = await request("notes"); } catch(error) { library.title = error.message; }
      }
    },
    version(value) { version = value; },
    paint,
  };
})();
