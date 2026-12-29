"use strict";

// The page shows a saved record. Changes made here are a what-if: they are calculated by the same Rust core that
// made the record, and they are gone when the page closes.
//
// All text in a record comes from agents and web pages. It is only ever inserted as text, never as HTML.

const record = JSON.parse(byId("record").textContent);
const KINDS = { fact: "Fact", actual: "Actual", assumption: "Assumption", forecast: "Forecast" };
const FIELDS = {
  low: "Low",
  middle: "Middle",
  high: "High",
  value: "Value",
  probability: "Probability",
  fixed_value: "Fixed value",
};
const BASIS = {
  sourced: "Sourced",
  judgment: "Judgment",
  method_default: "Rule of the method, not evidence",
  reconstructed: "Worked back from a known answer",
};
const FLIPS = "Could change the answer on its own";
const HELP = "Click a block to open it, and a row to see where its number comes from.";

let core;
let graph = record.graph;
let results = record.results;
let openBlocks = null;
let selected = null;
let zoom = null;

start();

async function start() {
  const bytes = Uint8Array.from(atob(byId("core").textContent.trim()), (c) => c.charCodeAt(0));
  core = (await WebAssembly.instantiate(bytes)).instance.exports;
  byId("title").textContent = graph.title;
  byId("legend").append(
    ...["fact", "assumption", "forecast"].map((kind) => element("span", {}, [dot(kind), KINDS[kind]])),
    element("span", {}, [warning(), FLIPS]),
    element("span", {}, ["Thicker line: moves the answer more"]),
    element("span", {}, [HELP]),
  );
  byId("open-all").onclick = () => openOnly(blockIds());
  byId("close-all").onclick = () => openOnly([]);
  byId("zoom-in").onclick = () => setZoom(currentZoom() * 1.2);
  byId("zoom-out").onclick = () => setZoom(currentZoom() / 1.2);
  byId("fit").onclick = () => setZoom(null);
  byId("undo").onclick = undo;
  byId("diagram").addEventListener("click", activate);
  byId("diagram").addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      activate(event);
    }
  });
  addEventListener("resize", () => setZoom(zoom));
  show();
  centreOnAnswer();
}

/** Sends one request to the Rust core and returns the single entry of its response. */
function ask(request) {
  const bytes = new TextEncoder().encode(JSON.stringify(request));
  const address = core.allocate(bytes.length);
  new Uint8Array(core.memory.buffer, address, bytes.length).set(bytes);
  const answer = BigInt.asUintN(64, core.run(address, bytes.length));
  core.release(address, bytes.length);
  const [start, length] = [Number(answer >> 32n), Number(answer & 0xffffffffn)];
  const text = new TextDecoder().decode(new Uint8Array(core.memory.buffer, start, length));
  core.release(start, length);
  const [[kind, content]] = Object.entries(JSON.parse(text));
  if (kind === "unreadable") throw new Error(content);
  return { kind, content };
}

/** Writes one value, or a range when given two. */
const format = (values, unit) => ask({ command: "format", values: [[[values].flat(), unit]] }).content[0];

function show() {
  drawDiagram();
  showAnswer();
  showPanel();
}

function drawDiagram() {
  const options = { style: "page", open: openBlocks };
  const text = ask({ command: "draw", graph, results, options }).content;
  const svg = new DOMParser().parseFromString(text, "image/svg+xml").documentElement;
  byId("diagram").replaceChildren(document.adoptNode(svg));
  setZoom(zoom);
  markSelected();
}

function currentZoom() {
  const svg = byId("diagram").firstChild;
  return svg.clientWidth / svg.viewBox.baseVal.width;
}

/** Without a value the diagram fits the window, but never shrinks so far that it can't be read. */
function setZoom(value) {
  zoom = value;
  const svg = byId("diagram").firstChild;
  const { width, height } = svg.viewBox.baseVal;
  const scale = value ?? Math.min(1, Math.max(0.6, byId("diagram").clientWidth / width));
  svg.setAttribute("width", width * scale);
  svg.setAttribute("height", height * scale);
}

/** A diagram that is wider than its window opens at the block with the answer, and not at an empty corner. */
function centreOnAnswer() {
  const diagram = byId("diagram");
  const metric = graph.decision?.metric;
  const card = metric && diagram.querySelector(`[data-metrics~="${CSS.escape(metric)}"]`);
  if (!card) return;
  const [block, frame] = [card, diagram].map((node) => node.getBoundingClientRect());
  diagram.scrollLeft += block.left + block.width / 2 - (frame.left + frame.width / 2);
}

const blockIds = () => [...byId("diagram").querySelectorAll("[data-block]")].map((card) => card.dataset.block);

const openIds = () =>
  [...byId("diagram").querySelectorAll('[aria-expanded="true"]')].map((card) => card.dataset.block);

function openOnly(blocks) {
  openBlocks = blocks;
  drawDiagram();
}

function activate(event) {
  const row = event.target.closest(".row");
  if (row) {
    const [[kind, id]] = Object.entries(row.dataset);
    select({ kind, id });
    return;
  }
  const block = event.target.closest(".card")?.dataset.block;
  if (!block || block === "all cases") return;
  const open = new Set(openIds());
  if (!open.delete(block)) open.add(block);
  openOnly([...open]);
  byId("diagram")
    .querySelector(`[data-block="${CSS.escape(block)}"]`)
    .focus();
}

/** Shows one metric, case or event in the panel, and opens the block that holds it. */
function select(target) {
  selected = target;
  const card =
    target?.kind === "metric" && byId("diagram").querySelector(`[data-metrics~="${CSS.escape(target.id)}"]`);
  if (card && card.getAttribute("aria-expanded") === "false") openOnly([...openIds(), card.dataset.block]);
  markSelected();
  showPanel();
  focusPanel();
  byId("panel").scrollTop = 0;
}

function markSelected() {
  const diagram = byId("diagram");
  diagram.querySelectorAll(".selected, .connected").forEach((node) => node.classList.remove("selected", "connected"));
  if (!selected) return;
  const row = diagram.querySelector(`[data-${selected.kind}="${CSS.escape(selected.id)}"]`);
  const card = row?.parentNode.querySelector(".card");
  if (!card) return;
  row.classList.add("selected");
  card.classList.add("selected");
  diagram.querySelectorAll(".link").forEach((link) => {
    const isConnected = [link.dataset.from, link.dataset.to].includes(card.dataset.block);
    link.classList.toggle("connected", isConnected);
  });
}

function showAnswer() {
  const { decision } = results;
  byId("what-if").hidden = graph === record.graph;
  const status = `As of ${graph.as_of}${record.is_draft ? " · Draft" : ""}`;
  if (!decision) {
    byId("answer").textContent = status;
    byId("what-if-text").textContent = "What-if, not saved.";
    return;
  }
  const { name, unit } = metricById(decision.metric);
  const answer = answerWhen(decision.is_above);
  byId("answer").replaceChildren(
    element("strong", {}, [answer]),
    `. ${name}: ${format(decision.value, unit)} · ${status}`,
  );
  byId("what-if-text").textContent =
    `What-if, not saved: ${answer}. ${name} goes from ${format(record.results.decision.value, unit)}` +
    ` to ${format(decision.value, unit)}.`;
}

/** Applies a change to a copy of the graph. Returns the problems if the core rejects it. */
function change(edit) {
  const changed = structuredClone(graph);
  edit(changed);
  // As many draws as the record has, so that only the change itself can move a number.
  const { draws, seed } = record.results;
  const options = { draws, seed };
  const { kind, content } = ask({ command: "calculate", graph: changed, options });
  if (kind === "problems") return content;
  [graph, results] = [changed, content];
  show();
  focusPanel();
  return [];
}

function undo() {
  [graph, results] = [record.graph, record.results];
  show();
}

// ---------------------------------------------------------------------------------------------------------------
// The panel

function showPanel() {
  const views = { metric: showMetric, case: showCase, event: showEvent };
  const content = selected ? views[selected.kind](selected.id) : showOverview();
  byId("panel").replaceChildren(...present(content));
}

/** Moves the keyboard to the panel. The button that was used is gone, so the focus would jump to the top of the page. */
const focusPanel = () => byId("panel").focus({ preventScroll: true });

const backButton = () => button("← All assumptions", () => select(null));

function showOverview() {
  const { decision, break_test: tests } = results;
  if (!decision) return [element("p", { className: "quiet" }, [HELP])];
  const sorted = tests.toSorted((a, b) => chanceOfChange(b) - chanceOfChange(a));
  const likely = sorted.filter((test) => test.flips_answer);
  const noEffect = sorted.filter(hasNoEffect);
  const unlikely = sorted.filter((test) => !likely.includes(test) && !noEffect.includes(test));
  const link = (test) =>
    button(nameOf(test), () => select({ kind: test.is_event ? "event" : "metric", id: test.id }), "link-button");
  const group = (title, found, mark) =>
    found.length > 0 && [
      element("div", { className: "group" }, [
        element("h3", {}, [mark, title]),
        element("span", { className: "quiet" }, ["Chance it does"]),
      ]),
      found.map((test) =>
        element("div", { className: "test" }, [
          element("div", { className: "test-name" }, [link(test), element("strong", {}, [chanceText(test)])]),
          testBar(test),
          test.flips_answer && element("p", { className: "tipping-point" }, [warning(), tippingPoint(test)]),
        ]),
      ),
    ];
  return [
    element("h2", {}, ["What could change the answer"]),
    element("p", { className: "quiet" }, [
      `${graph.decision.meaning} Each bar moves one assumption from its low to its high, while all others stay put.`,
    ]),
    answerKey(),
    group(FLIPS, likely, warning()),
    group("Unlikely to change it on its own", unlikely),
    noEffect.length > 0 && [
      element("div", { className: "group" }, [element("h3", {}, ["No effect on the answer"])]),
      noEffect.map((test) => element("div", { className: "test" }, [link(test)])),
    ],
  ];
}

// ---------------------------------------------------------------------------------------------------------------
// The break test: what one wrong assumption does to the answer

const answerWhen = (isAbove) => graph.decision[isAbove ? "answer_if_above" : "answer_if_not_above"];

const isYesOrNo = (test) => test.is_event || metricById(test.id).unit === "yes/no";

/** The same small allowance for rounding as in the core. */
const isOver = (value, line) => value - line > 1e-12 * Math.max(Math.abs(value), Math.abs(line));

/** Both ends of a test, the one with the lower decision first. */
function endsOf(test) {
  const unit = isYesOrNo(test) ? "yes/no" : metricById(test.id).unit;
  const { above, is_above: isAbove } = results.decision;
  return [
    { value: test.low, chance: 1 - test.middle, decision: test.decision_at_low },
    { value: test.high, chance: test.middle, decision: test.decision_at_high },
  ]
    .map((end) => ({
      ...end,
      text: format(end.value, unit),
      changes: end.decision === null || isOver(end.decision, above) !== isAbove,
    }))
    .sort((a, b) => (a.decision ?? -Infinity) - (b.decision ?? -Infinity));
}

/** The answer comes out the same at both ends, apart from the last digits of a search for it. */
const hasNoEffect = (test) => !test.flips_answer && test.swing !== null && Math.abs(test.swing) < 1e-6;

const hasUnknownChance = (test) => test.flips_answer && !isYesOrNo(test) && test.break_even_value === null;

/** How likely the assumption is to be so wrong that the answer changes. */
function chanceOfChange(test) {
  if (hasUnknownChance(test)) return 1; // Listed first, because it leaves no answer at all.
  // Without a break-even value a change is very unlikely, but not impossible.
  if (!isYesOrNo(test)) return test.chance_beyond_break_even ?? Number.MIN_VALUE;
  const chances = endsOf(test).map((end) => (end.changes ? end.chance : 0));
  return chances[0] + chances[1];
}

function chanceText(test) {
  const chance = chanceOfChange(test);
  if (hasUnknownChance(test)) return "Unknown";
  return chance >= 0.01 || isYesOrNo(test) ? `${Math.round(100 * chance)}%` : "Under 1%";
}

/** Says in one sentence what has to happen for the answer to change. */
function tippingPoint(test) {
  const other = answerWhen(!results.decision.is_above);
  const undefinedEnd = endsOf(test).find((end) => end.decision === null);
  if (undefinedEnd) return `There is no answer if this is ${undefinedEnd.text.toLowerCase()}.`;
  if (isYesOrNo(test)) {
    const changing = endsOf(test).filter((end) => end.changes);
    const assumed = `We assume a ${format(test.middle, "chance")} chance of yes.`;
    if (changing.length) return `${other} if the answer is ${changing[0].text.toLowerCase()}. ${assumed}`;
  } else if (test.break_even_value !== null) {
    const side = test.break_even_value < test.middle ? "below" : "above";
    const [limit, assumed] = [test.break_even_value, test.middle].map((n) => format(n, metricById(test.id).unit));
    return `${other} if this ends up ${side} ${limit}. We assume ${assumed}.`;
  }
  return `${answerWhen(results.decision.is_above)} in every likely outcome of this, as long as the rest is right.`;
}

/** Which side of a bar means which answer. Amber is always the answer that isn't today's. */
function answerKey() {
  const { is_above: isAbove, value, metric } = results.decision;
  const side = (above) =>
    element("span", {}, [element("i", { className: above === isAbove ? "same" : "other" }), answerWhen(above)]);
  const today = element("span", {}, [
    element("i", { className: "today" }),
    `Today: ${format(value, metricById(metric).unit)}`,
  ]);
  return element("div", { className: "key" }, [side(false), side(true), today]);
}

/** The decision from one end of an assumption to the other, on one scale for all assumptions. */
function testBar(test) {
  const { above, value: today, is_above: isAbove, metric } = results.decision;
  const { unit } = metricById(metric);
  const known = (entry) => [entry.decision_at_low, entry.decision_at_high].filter((value) => value !== null);
  const all = [above, today, ...results.break_test.flatMap(known)];
  const [least, most] = [Math.min(...all), Math.max(...all)];
  const margin = 0.03 * (most - least || 1);
  const place = (value) => (100 * (value - least + margin)) / (most - least + 2 * margin);
  const part = (className, from, to) => {
    const piece = element("i", { className });
    piece.style.left = `${from}%`;
    piece.style.width = `${Math.max(0, to - from)}%`;
    return piece;
  };
  const [from, to] = [Math.min(today, ...known(test)), Math.max(today, ...known(test))].map(place);
  const line = place(above);
  const [left, right] = isAbove ? ["other", "same"] : ["same", "other"];
  const track = element("div", { className: "track" }, [
    part(`zone ${left}`, 0, line),
    part(`zone ${right}`, line, 100),
    from < line && part(`bar ${left}`, from, Math.min(to, line)),
    to > line && part(`bar ${right}`, Math.max(from, line), to),
    part("today", place(today), place(today)),
  ]);
  const ends = endsOf(test).map((end) =>
    element("span", {}, [element("strong", {}, [format(end.decision, unit)]), ` if ${end.text.toLowerCase()}`]),
  );
  return element("div", { className: "test-bar" }, [track, element("div", { className: "ends" }, ends)]);
}

function breakTestView(test) {
  if (hasNoEffect(test)) return element("p", {}, ["The answer stays the same, whatever this turns out to be."]);
  return [
    element("h3", {}, [test.flips_answer && warning(), `If only this is wrong${periodOf(test)}`]),
    element("p", {}, [`${tippingPoint(test)} The chance of a different answer is ${chanceText(test).toLowerCase()}.`]),
    answerKey(),
    testBar(test),
    element("p", { className: "quiet" }, [graph.decision.meaning]),
  ];
}

// ---------------------------------------------------------------------------------------------------------------
// One metric, case or event

function showMetric(id) {
  const metric = metricById(id);
  const result = results.metrics[id];
  const claims = graph.claims.filter((claim) => claim.metric === id);
  const [only] = result.periods;
  const isSingle = result.periods.length === 1;
  const tests = results.break_test.filter((entry) => entry.id === id);
  return [
    backButton(),
    heading(result.kind, metric.name),
    element("p", { className: "quiet" }, [metric.definition]),
    isSingle && element("p", { className: "big" }, [format(only.value, metric.unit)]),
    isSingle && only.spread && spreadView(only.spread, metric, result.kind),
    whatIfFields(claims, metric),
    tests.map(breakTestView),
    isSingle && only.by_case && [
      element("h3", {}, ["By case"]),
      table(["Case", "Value"], results.cases.map((entry, i) => [entry.name, format(only.by_case[i], metric.unit)])),
    ],
    !isSingle && [
      element("h3", {}, ["By period"]),
      table(
        ["Period", "Value", "80% range"],
        result.periods.map((entry) => [
          [dot(entry.kind), periodText(entry.period)],
          format(entry.value, metric.unit),
          entry.spread ? rangeText(entry.spread, metric.unit) : "",
        ]),
      ),
    ],
    Object.hasOwn(results.unsolved, id) && unsolvedView(results.unsolved[id]),
    claims.map((claim) => claimView(claim, metric, claims.length > 1)),
    metricList("Calculated from", result.inputs),
    metricList("Used by", Object.keys(results.metrics).filter((other) => results.metrics[other].inputs.includes(id))),
  ];
}

function claimView(claim, metric, isOneOfMany) {
  const id = claim.id ?? claim.metric;
  const settlement = (graph.settlements ?? []).find((entry) => entry.metric === metric.id && entry.rejected === id);
  const content = [
    settlement && element("p", { className: "notice" }, [`Not used. ${settlement.reasoning}`]),
    isOneOfMany && enteredNumbers(claim, metric),
    claim.formula && [element("h3", {}, ["Formula"]), element("code", {}, [claim.formula])],
    evidenceView(claim),
    claim.range_reasoning && [
      element("h3", {}, ["Width of the range"]),
      element("p", { className: "reason" }, [claim.range_reasoning]),
      element("p", { className: "quiet" }, [BASIS[claim.range_basis]]),
    ],
    claim.driven_by && Object.keys(claim.driven_by).length > 0 && [
      element("h3", {}, ["Moves together with"]),
      element("ul", {}, Object.entries(claim.driven_by).map(([cause, strength]) => {
        const { name } = graph.causes.find((entry) => entry.id === cause);
        return element("li", {}, [`${name}, strength ${Number(strength.toFixed(2))}`]);
      })),
    ],
  ];
  if (!isOneOfMany) return content;
  const periods = [claim.period].flat();
  const label = periods.length > 1 ? `${periodText(periods[0])} to ${periodText(periods.at(-1))}` : periodText(periods[0]);
  const name = claim.id ? `${claim.id}, ` : "";
  return element("details", {}, [element("summary", {}, [name + label + (settlement ? " (not used)" : "")]), content]);
}

const enteredFields = (claim) => Object.keys(FIELDS).filter((name) => typeof claim[name] === "number");

/** What was typed into one of several claims. The values above only show the claims that are used. */
function enteredNumbers(claim, metric) {
  const parts = enteredFields(claim).map((name) => `${FIELDS[name]} ${format(claim[name], metric.unit)}`);
  return parts.length > 0 && element("p", {}, [`${parts.join(", ")}.`]);
}

function evidenceView(entry) {
  const checked = { true: "Checked against the original source.", false: "Not checked against the original source." };
  return [
    element("h3", {}, ["Reasoning"]),
    element("p", { className: "reason" }, [entry.reasoning]),
    element("p", { className: "quiet" }, [
      `${BASIS[entry.basis]} · ${entry.set_by.name} (${entry.set_by.kind}), ${entry.set_on}`,
    ]),
    checked[entry.verified] && element("p", { className: "quiet" }, [checked[entry.verified]]),
    element("h3", {}, ["Sources"]),
    entry.sources?.length ? element("ul", {}, entry.sources.map(sourceView)) : element("p", {}, [entry.why_no_source]),
  ];
}

function sourceView(source) {
  const parts = [];
  if (source.document) parts.push(source.document);
  // Anything other than a web address, such as javascript:, stays plain text.
  if (/^https?:\/\//.test(source.url ?? "")) {
    parts.push(element("a", { href: source.url, target: "_blank", rel: "noopener noreferrer" }, [source.url]));
  } else if (source.url) {
    parts.push(source.url);
  }
  if (source.published_on) parts.push(source.published_on);
  return element("li", {}, parts.flatMap((part, i) => (i ? [" · ", part] : [part])));
}

function unsolvedView({ cases, draws }) {
  const where = [...cases, draws && `${format(draws / results.draws, "chance")} of draws`].filter(Boolean);
  return element("p", { className: "notice" }, [
    `No exact answer in: ${where.join(", ")}. The formula only searches a limited range,` +
      " so the end of that range is shown.",
  ]);
}

const rangeText = (spread, unit) => format([spread.percentile_10, spread.percentile_90], unit);

function spreadView(spread, metric, kind) {
  if (metric.unit === "yes/no") {
    return element("p", {}, [`Yes in ${format(spread.average, "chance")} of all draws, over all cases.`]);
  }
  const average = format(spread.average, metric.unit);
  const text = `Over all cases and draws: 80% range ${rangeText(spread, metric.unit)}, expected value ${average}.`;
  const { histogram } = spread;
  if (!histogram) return element("p", { className: "quiet" }, [text]);
  const count = histogram.shares.length;
  const largest = Math.max(...histogram.shares);
  const step = (histogram.to - histogram.from) / count;
  const bars = histogram.shares.map((share, i) => {
    const height = (64 * share) / largest;
    const [from, to] = [histogram.from + i * step, histogram.from + (i + 1) * step];
    const label = `${format([from, to], metric.unit)}: ${format(share, "chance")} of draws`;
    const shape = { x: i * 10 + 1, y: 72 - height, width: 8, height, rx: 1.5, class: `bar ${kind}` };
    return vector("rect", shape, [vector("title", {}, [label])]);
  });
  const chart = vector("svg", { viewBox: `0 0 ${count * 10} 72`, preserveAspectRatio: "none", role: "img" }, bars);
  chart.setAttribute("aria-label", text);
  const ends = [histogram.from, histogram.to].map((end) => element("span", {}, [format(end, metric.unit)]));
  return [
    element("p", { className: "quiet" }, [text]),
    element("figure", { className: "histogram" }, [chart, element("figcaption", {}, ends)]),
  ];
}

/** Number fields for the parts of an assumption that a reader may want to change. */
function whatIfFields(claims, metric) {
  if (claims.length !== 1 || claims[0].kind !== "assumption") return null;
  const [claim] = claims;
  const shown = enteredFields(claim);
  if (!shown.length) return null;
  const index = graph.claims.indexOf(claim);
  const own = (graph.cases ?? []).filter((entry) => entry.changes?.some((edit) => edit.metric === metric.id));
  const meaning =
    "middle" in claim ? " One outcome in ten should land below low, half below middle, and one in ten above high." : "";
  const reach = own.length
    ? `Cases with their own number move by the same amount: ${own.map((c) => c.name).join(", ")}.`
    : "Applies to every case.";
  const note = `In ${metric.unit}.${meaning} ${reach}`;
  return numberForm(shown, claim, note, (changed, values) => {
    const centre = "middle" in values ? "middle" : shown[0];
    const step = values[centre] - claim[centre];
    Object.assign(changed.claims[index], values);
    const edits = changed.cases?.flatMap((entry) => entry.changes ?? []) ?? [];
    for (const edit of edits.filter((entry) => entry.metric === metric.id)) {
      for (const name of Object.keys(FIELDS)) if (name in edit) edit[name] = moved(edit[name], step);
    }
  });
}

/** One number, or one for every period. */
const moved = (value, step) => (Array.isArray(value) ? value.map((one) => one + step) : value + step);

/** A field for each of `names`, starting at the numbers in `entry`. `apply` writes the new ones into a graph. */
function numberForm(names, entry, note, apply) {
  const problems = element("div");
  const inputs = names.map((name) => element("input", { type: "number", step: "any", value: entry[name], name }));
  const submit = (event) => {
    event.preventDefault();
    const isComplete = inputs.every((input) => Number.isFinite(input.valueAsNumber));
    const values = Object.fromEntries(inputs.map((input) => [input.name, input.valueAsNumber]));
    const found = isComplete
      ? change((changed) => apply(changed, values))
      : [{ problem: "A field is empty or not a number", fix: "Fill in every field." }];
    const texts = found.map((entry) => element("p", { className: "problem" }, [`${entry.problem}. ${entry.fix}`]));
    problems.replaceChildren(...texts);
  };
  const labels = names.map((name, i) => element("label", {}, [FIELDS[name], inputs[i]]));
  return [
    element("h3", {}, ["What if"]),
    element("form", { onsubmit: submit }, [
      element("div", { className: "fields" }, labels),
      element("p", { className: "quiet" }, [note]),
      element("button", {}, ["Recalculate"]),
      problems,
    ]),
  ];
}

function showCase(id) {
  const index = graph.cases.findIndex((entry) => entry.id === id);
  const entry = graph.cases[index];
  const { weight } = results.cases[index];
  const isByAnswer = typeof entry.weight === "object";
  const event = isByAnswer && graph.events.find((other) => other.id === entry.weight.event);
  const rows = (entry.changes ?? []).map((edit) => {
    const { name } = metricById(edit.metric);
    const open = button(name, () => select({ kind: "metric", id: edit.metric }), "link-button");
    const reason = edit.reasoning !== entry.reasoning && element("p", { className: "quiet" }, [edit.reasoning]);
    return [[open, reason], valueInCase(edit.metric, index)];
  });
  return [
    backButton(),
    element("h2", {}, [`Case: ${entry.name}`]),
    element("p", { className: "big" }, [`Weight ${format(weight, "chance")}`]),
    event && element("p", {}, [
      `${format(entry.weight.if_yes, "chance")} if "${event.question}" is answered yes, ` +
        `${format(entry.weight.if_no, "chance")} if no.`,
    ]),
    evidenceView(entry),
    rows.length > 0 && [element("h3", {}, ["What it assumes differently"]), table(["Assumption", "In this case"], rows)],
  ];
}

function valueInCase(id, index) {
  const { unit } = metricById(id);
  const values = results.metrics[id].periods.map((entry) => entry.by_case?.[index] ?? entry.value);
  return format(values.length > 1 ? [values[0], values.at(-1)] : values, unit);
}

function showEvent(id) {
  const index = graph.events.findIndex((entry) => entry.id === id);
  const entry = graph.events[index];
  const test = results.break_test.find((other) => other.id === id);
  return [
    backButton(),
    element("h2", {}, [`Event: ${entry.name}`]),
    element("p", {}, [entry.question]),
    element("p", { className: "big" }, [`${format(entry.probability, "chance")} yes`]),
    element("p", { className: "quiet" }, [`The answer is known on ${entry.resolves_on}.`]),
    numberForm(
      ["probability"],
      entry,
      "From 0 to 1. Changes the weight of every case that depends on it.",
      (changed, values) => Object.assign(changed.events[index], values),
    ),
    test && breakTestView(test),
    evidenceView(entry),
  ];
}

function metricList(title, ids) {
  if (!ids.length) return null;
  const items = ids.map((id) => {
    const open = button(metricById(id).name, () => select({ kind: "metric", id }), "link-button");
    return element("li", {}, [open]);
  });
  return [element("h3", {}, [title]), element("ul", {}, items)];
}

const metricById = (id) => graph.metrics.find((metric) => metric.id === id);
const nameOf = (test) =>
  test.is_event ? graph.events.find((entry) => entry.id === test.id).name : metricById(test.id).name + periodOf(test);
/** The period of a break test, when the metric has a test for more than one. */
const periodOf = (test) => {
  const isOnly = results.break_test.filter((other) => other.id === test.id).length <= 1;
  return test.is_event || isOnly ? "" : `, ${periodText(test.period)}`;
};
const periodText = (period) => (period.start ? `${period.start} to ${period.end}` : period.end);

// ---------------------------------------------------------------------------------------------------------------
// Building elements

function byId(id) {
  return document.getElementById(id);
}

function element(name, properties = {}, children = []) {
  const node = Object.assign(document.createElement(name), properties);
  node.append(...present(children));
  return node;
}

/** Flattens nested lists and drops the parts that a condition left out. */
const present = (children) => children.flat(Infinity).filter((child) => child || child === 0);

function vector(name, attributes, children) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", name);
  Object.entries(attributes).forEach(([key, value]) => node.setAttribute(key, value));
  node.append(...children);
  return node;
}

function button(label, onclick, className = "") {
  return element("button", { type: "button", onclick, className }, [label]);
}

function dot(kind) {
  const mark = element("span", { className: "dot" });
  mark.style.background = `var(--${kind === "actual" ? "fact" : kind})`;
  return mark;
}

/** The mark that the diagram defines. */
function warning() {
  const shape = vector("use", { href: "#warning-mark" }, []);
  return vector("svg", { class: "mark", viewBox: "0 0 13 12", role: "img", "aria-label": FLIPS }, [shape]);
}

function heading(kind, name) {
  return [element("p", { className: "quiet" }, [dot(kind), KINDS[kind]]), element("h2", {}, [name])];
}

function table(titles, rows) {
  const row = (cells, name) => element("tr", {}, cells.map((cell) => element(name, {}, [cell])));
  return element("table", {}, [
    element("thead", {}, [row(titles, "th")]),
    element("tbody", {}, rows.map((cells) => row(cells, "td"))),
  ]);
}
