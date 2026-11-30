// "Do it for me": the Bot works in your current Chrome tab — reads it, clicks, types, scrolls and
// goes to addresses — one step at a time, showing each step. It asks you first before anything
// that buys, pays, sends, deletes or submits, and never types into password boxes.
"use strict";

const AGENT_STEPS = 20;
const RISKY = /\b(buy|pay|purchase|order|checkout|check out|place order|send|submit|post|publish|delete|remove|confirm|book|subscribe|transfer|sign up|register|unsubscribe)\b/i;

const AGENT_TOOLS = [
  { name: "read_page", description: "Reads the current tab: its title, address, main text and a numbered list of the buttons, links and boxes you can use. Do this first, and again after each change.", params: {} },
  { name: "click", description: "Clicks the numbered button or link from read_page.", params: { n: { type: "integer", description: "The number from read_page" } }, required: ["n"] },
  { name: "type", description: "Types text into the numbered box from read_page (replacing what's there). Set enter to true to press Enter after.", params: { n: { type: "integer" }, text: { type: "string" }, enter: { type: "boolean" } }, required: ["n", "text"] },
  { name: "scroll", description: "Scrolls the page up or down by about a screen.", params: { direction: { type: "string", enum: ["up", "down"] } }, required: ["direction"] },
  { name: "go_to", description: "Opens a web address in this tab (https only).", params: { url: { type: "string" } }, required: ["url"] }
];

// ---------- What runs inside the page ----------
function pageRead() {
  const seen = [];
  let n = 0;
  document.querySelectorAll("[data-botchat-n]").forEach((e) => e.removeAttribute("data-botchat-n"));
  const visible = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 2 && r.height > 2 && s.visibility !== "hidden" && s.display !== "none"; };
  const label = (e) => (e.getAttribute("aria-label") || e.innerText || e.value || e.placeholder || e.title || e.name || e.alt || "").replace(/\s+/g, " ").trim().slice(0, 80);
  document.querySelectorAll('a[href], button, input, textarea, select, [role="button"], [role="link"], [role="tab"], [role="menuitem"], [contenteditable="true"]').forEach((e) => {
    if (n >= 150 || !visible(e) || e.disabled) return;
    const kind = e.tagName === "A" ? "link" : e.tagName === "INPUT" ? `box (${e.type || "text"})` : e.tagName === "TEXTAREA" || e.isContentEditable ? "box" : e.tagName === "SELECT" ? "list" : "button";
    if (e.type === "hidden") return;
    n++;
    e.setAttribute("data-botchat-n", String(n));
    seen.push(`[${n}] ${kind}: ${label(e) || "(no label)"}${e.type === "password" ? " (password: you can't type here)" : ""}`);
  });
  const text = (document.body ? document.body.innerText : "").replace(/\n{3,}/g, "\n\n").slice(0, 6000);
  return { title: document.title, url: location.href, text, items: seen.join("\n") };
}
function pageAct(act, n, text, enter) {
  const e = document.querySelector(`[data-botchat-n="${n}"]`);
  if (act === "scroll") { window.scrollBy({ top: (text === "up" ? -1 : 1) * window.innerHeight * 0.85, behavior: "instant" }); return "Scrolled " + text + "."; }
  if (!e) return "There's no [" + n + "] now: read the page again.";
  e.scrollIntoView({ block: "center", behavior: "instant" });
  if (act === "click") { e.focus(); e.click(); return "Clicked."; }
  if (act === "type") {
    if (e.type === "password") return "Refused: Bot Chat never types into password boxes. Ask the person to type it themselves.";
    e.focus();
    if (e.isContentEditable) { e.textContent = text; e.dispatchEvent(new InputEvent("input", { bubbles: true })); }
    else {
      const proto = e.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : e.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
      const set = Object.getOwnPropertyDescriptor(proto, "value").set; set.call(e, text);
      e.dispatchEvent(new Event("input", { bubbles: true })); e.dispatchEvent(new Event("change", { bubbles: true }));
    }
    if (enter) {
      e.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", keyCode: 13, bubbles: true }));
      if (e.form && !e.isContentEditable) { if (e.form.requestSubmit) e.form.requestSubmit(); else e.form.submit(); }
    }
    return "Typed.";
  }
  return "Unknown step.";
}
function labelOf(n) { const e = document.querySelector(`[data-botchat-n="${n}"]`); return e ? (e.getAttribute("aria-label") || e.innerText || e.value || e.title || "").trim().slice(0, 80) : ""; }

// ---------- Running the steps ----------
async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab || !/^https?:/.test(tab.url || "")) throw new Error("Open a normal web page first (Bot Chat can't work on Chrome's own pages).");
  return tab;
}
async function inPage(tabId, func, args) {
  const [res] = await chrome.scripting.executeScript({ target: { tabId }, func, args: args || [] });
  return res.result;
}
async function settle(tabId) {
  for (let i = 0; i < 20; i++) {
    const t = await chrome.tabs.get(tabId).catch(() => null);
    if (!t || t.status === "complete") break;
    await new Promise((r) => setTimeout(r, 300));
  }
  await new Promise((r) => setTimeout(r, 400));
}
async function runTool(name, input, step) {
  const tab = await activeTab();
  if (name === "read_page") { step("Reading the page"); const p = await inPage(tab.id, pageRead); return `Title: ${p.title}\nAddress: ${p.url}\n\nWhat you can use:\n${p.items || "(nothing)"}\n\nPage text:\n${p.text}`; }
  if (name === "scroll") { step("Scrolling " + (input.direction || "down")); return inPage(tab.id, pageAct, ["scroll", 0, input.direction || "down", false]); }
  if (name === "go_to") {
    const url = String(input.url || "");
    if (!/^https:\/\//.test(url)) return "Only https addresses can be opened.";
    step("Opening " + new URL(url).hostname);
    await chrome.tabs.update(tab.id, { url }); await settle(tab.id);
    return "Opened. Read the page to see it.";
  }
  const n = Number(input.n);
  const what = await inPage(tab.id, labelOf, [n]);
  if (name === "click") {
    if (RISKY.test(what) && !confirm(`Your Bot wants to click "${what}" on ${new URL(tab.url).hostname}. Is that OK?`)) return "The person said no to that click. Don't do it; tell them what you were about to do and stop.";
    step(`Clicking "${what || "#" + n}"`);
    const r = await inPage(tab.id, pageAct, ["click", n, "", false]); await settle(tab.id); return r;
  }
  if (name === "type") {
    if (input.enter && RISKY.test(what) && !confirm(`Your Bot wants to type into "${what}" and press Enter. Is that OK?`)) return "The person said no. Stop and tell them.";
    step(`Typing into "${what || "#" + n}"`);
    const r = await inPage(tab.id, pageAct, ["type", n, String(input.text || ""), !!input.enter]); if (input.enter) await settle(tab.id); return r;
  }
  return "Unknown tool.";
}

// One request with tools, in each company's own format; returns { text, calls: [{id, name, input}] , raw }.
async function askWithTools(c, msgs, system, signal) {
  const ai = AIS[c.ai];
  if (ai.kind === "messages") {
    const r = await fetch(ai.base + "/messages", { method: "POST", signal, headers: { "content-type": "application/json", "x-api-key": c.key, "anthropic-version": "2023-06-01", "anthropic-dangerous-direct-browser-access": "true" },
      body: JSON.stringify({ model: c.model, max_tokens: 2000, system, messages: msgs, tools: AGENT_TOOLS.map((t) => ({ name: t.name, description: t.description, input_schema: { type: "object", properties: t.params, required: t.required || [] } })) }) });
    if (!r.ok) throw new Error(`The AI said no (${r.status}). ${(await r.text()).slice(0, 160)}`);
    const v = await r.json();
    return { text: (v.content || []).filter((b) => b.type === "text").map((b) => b.text).join("\n"), calls: (v.content || []).filter((b) => b.type === "tool_use").map((b) => ({ id: b.id, name: b.name, input: b.input || {} })), raw: { role: "assistant", content: v.content } };
  }
  const tools = AGENT_TOOLS.map((t) => ({ type: "function", function: { name: t.name, description: t.description, parameters: { type: "object", properties: t.params, required: t.required || [] } } }));
  if (ai.kind === "chat") {
    const r = await fetch(ai.base + "/chat/completions", { method: "POST", signal, headers: { "content-type": "application/json", authorization: "Bearer " + c.key },
      body: JSON.stringify({ model: c.model, max_tokens: 2000, messages: [{ role: "system", content: system }].concat(msgs), tools }) });
    if (!r.ok) throw new Error(`The AI said no (${r.status}). ${(await r.text()).slice(0, 160)}`);
    const m = (await r.json()).choices[0].message;
    return { text: m.content || "", calls: (m.tool_calls || []).map((t) => ({ id: t.id, name: t.function.name, input: JSON.parse(t.function.arguments || "{}") })), raw: m };
  }
  const r = await fetch(ai.base + "/api/chat", { method: "POST", signal, headers: { "content-type": "application/json" },
    body: JSON.stringify({ model: c.model, messages: [{ role: "system", content: system }].concat(msgs), tools, stream: false, think: false, keep_alive: "30m", options: { num_ctx: 8192 } }) });
  if (!r.ok) throw new Error(`Ollama said no (${r.status}).`);
  const m = (await r.json()).message || {};
  return { text: m.content || "", calls: (m.tool_calls || []).map((t, i) => ({ id: "call" + i, name: t.function.name, input: t.function.arguments || {} })), raw: m };
}

// The whole job: steps until the Bot answers in words (or the step limit).
async function doItForMe(c, msgs, system, signal, step) {
  const ai = AIS[c.ai];
  const convo = msgs.slice();
  system += "\n\nYou are now working in the person's current Chrome tab with your tools (read_page, click, type, scroll, go_to). Read the page first, then take one step at a time and read again to check it worked. Say in your final reply what you did and what they should check. Stop and ask before anything that buys, pays, sends, deletes, books or submits on their behalf; Bot Chat also asks them for those. Never type passwords, card numbers or codes: ask the person to type those themselves.";
  for (let i = 0; i < AGENT_STEPS; i++) {
    if (signal.aborted) throw new DOMException("Stopped", "AbortError");
    const r = await askWithTools(c, convo, system, signal);
    if (!r.calls.length) return r.text || "Done.";
    convo.push(r.raw);
    for (const call of r.calls) {
      let out;
      try { out = await runTool(call.name, call.input, step); } catch (e) { out = "That step failed: " + (e.message || e); }
      out = String(out).slice(0, 12000);
      if (ai.kind === "messages") {
        const last = convo[convo.length - 1];
        if (last.role === "user" && Array.isArray(last.content) && last.content[0] && last.content[0].type === "tool_result") last.content.push({ type: "tool_result", tool_use_id: call.id, content: out });
        else convo.push({ role: "user", content: [{ type: "tool_result", tool_use_id: call.id, content: out }] });
      } else if (ai.kind === "chat") convo.push({ role: "tool", tool_call_id: call.id, content: out });
      else convo.push({ role: "tool", content: out });
    }
  }
  return "I've taken as many steps as I'm allowed for one job. Tell me if you'd like me to carry on.";
}
