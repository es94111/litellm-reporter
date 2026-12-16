(() => {
  "use strict";

  const MINUTE_MS = 60_000;
  const DAY_MS = 86_400_000;
  const LATENCY_WARNING_MS = 60_000;
  const TOKEN_WARNING_THRESHOLD = 100_000_000n;
  const TOKEN_DANGER_THRESHOLD = 200_000_000n;
  const DEFAULT_USER_ID = "default_user_id";

  // ---------- Decimal（以 BigInt 係數＋小數位數表示，避免浮點誤差） ----------

  function parseDecimal(value) {
    const source = String(value ?? "0").trim();
    const match = /^([+-]?)(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/.exec(source);
    if (!match || (match[2] === "" && !match[3])) {
      return { coefficient: 0n, scale: 0 };
    }
    const sign = match[1] === "-" ? -1n : 1n;
    const digits = `${match[2] || "0"}${match[3] || ""}`.replace(/^0+(?=\d)/, "");
    let coefficient = BigInt(digits || "0") * sign;
    let scale = (match[3] || "").length;
    const exponent = match[4] ? Number(match[4]) : 0;
    if (exponent > 0) {
      if (exponent >= scale) {
        coefficient *= 10n ** BigInt(exponent - scale);
        scale = 0;
      } else {
        scale -= exponent;
      }
    } else if (exponent < 0) {
      scale += -exponent;
    }
    return { coefficient, scale };
  }

  function alignDecimal(decimal, scale) {
    return decimal.coefficient * 10n ** BigInt(scale - decimal.scale);
  }

  function addDecimal(left, right) {
    const scale = Math.max(left.scale, right.scale);
    return {
      coefficient: alignDecimal(left, scale) + alignDecimal(right, scale),
      scale,
    };
  }

  function compareDecimal(left, right) {
    const scale = Math.max(left.scale, right.scale);
    const a = alignDecimal(left, scale);
    const b = alignDecimal(right, scale);
    return a < b ? -1 : a > b ? 1 : 0;
  }

  // 固定兩位小數，四捨五入（遠離零），與 Rust 端 Decimal 顯示一致。
  function formatDecimal2(decimal) {
    const negative = decimal.coefficient < 0n;
    const magnitude = negative ? -decimal.coefficient : decimal.coefficient;
    let hundredths;
    if (decimal.scale <= 2) {
      hundredths = magnitude * 10n ** BigInt(2 - decimal.scale);
    } else {
      const divisor = 10n ** BigInt(decimal.scale - 2);
      const quotient = magnitude / divisor;
      const remainder = magnitude % divisor;
      hundredths = remainder * 2n >= divisor ? quotient + 1n : quotient;
    }
    const whole = hundredths / 100n;
    const fraction = String(hundredths % 100n).padStart(2, "0");
    return `${negative && hundredths !== 0n ? "-" : ""}${whole}.${fraction}`;
  }

  // 百分比：先比照 Rust 保留四位小數，再顯示兩位小數。
  function percentScaled4(numerator, denominator) {
    if (!denominator) return 0n;
    const scaled = BigInt(numerator) * 1_000_000n;
    const divisor = BigInt(denominator);
    const quotient = scaled / divisor;
    const remainder = scaled % divisor;
    return remainder * 2n >= divisor ? quotient + 1n : quotient;
  }

  function formatPercent(numerator, denominator) {
    const scaled4 = percentScaled4(numerator, denominator);
    const hundredths =
      scaled4 % 100n >= 50n ? scaled4 / 100n + 1n : scaled4 / 100n;
    return `${hundredths / 100n}.${String(hundredths % 100n).padStart(2, "0")}%`;
  }

  function formatInteger(value) {
    const digits = String(value);
    const negative = digits.startsWith("-");
    const body = negative ? digits.slice(1) : digits;
    const grouped = body.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
    return negative ? `-${grouped}` : grouped;
  }

  // ---------- 時區換算（報表時區的牆鐘時間 <-> UTC） ----------

  const formatterCache = new Map();

  function zonedFormatter(timeZone) {
    if (!formatterCache.has(timeZone)) {
      formatterCache.set(
        timeZone,
        new Intl.DateTimeFormat("en-CA", {
          timeZone,
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hourCycle: "h23",
        }),
      );
    }
    return formatterCache.get(timeZone);
  }

  function zonedParts(epochMs, timeZone) {
    const parts = {};
    for (const part of zonedFormatter(timeZone).formatToParts(new Date(epochMs))) {
      if (part.type !== "literal") parts[part.type] = Number(part.value);
    }
    return parts;
  }

  function pad2(value) {
    return String(value).padStart(2, "0");
  }

  // UTC 時刻 -> 報表時區的 datetime-local 值（YYYY-MM-DDTHH:mm）。
  function utcToWallInput(epochMs, timeZone) {
    const parts = zonedParts(epochMs, timeZone);
    return `${parts.year}-${pad2(parts.month)}-${pad2(parts.day)}T${pad2(parts.hour % 24)}:${pad2(parts.minute)}`;
  }

  function formatZonedDateTime(epochMs, timeZone) {
    const parts = zonedParts(epochMs, timeZone);
    return `${parts.year}-${pad2(parts.month)}-${pad2(parts.day)} ${pad2(parts.hour % 24)}:${pad2(parts.minute)}:${pad2(parts.second)}`;
  }

  // 報表時區的牆鐘時間 -> UTC 時刻。以迭代修正時區偏移，
  // 夏令時間切換日也能得到正確邊界。
  function zonedTimeToUtc(wallValue, timeZone) {
    const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/.exec(
      String(wallValue || ""),
    );
    if (!match) return null;
    const [, year, month, day, hour, minute, second] = match.map(Number);
    const wanted = Date.UTC(year, month - 1, day, hour, minute, second || 0);
    let guess = wanted;
    for (let attempt = 0; attempt < 3; attempt += 1) {
      const parts = zonedParts(guess, timeZone);
      const seen = Date.UTC(
        parts.year,
        parts.month - 1,
        parts.day,
        parts.hour % 24,
        parts.minute,
        parts.second,
      );
      const correction = wanted - seen;
      if (correction === 0) break;
      guess += correction;
    }
    return guess;
  }

  // ---------- 紀錄正規化與彙總（定義與 Rust report.rs 一致） ----------

  function normalizeRecord(row) {
    return {
      requestId: row.request_id,
      keyGroup: row.key_group,
      keyAlias: row.key_alias,
      userId: row.user_id ?? null,
      userEmail: row.user_email ?? null,
      teamId: row.team_id ?? null,
      teamAlias: row.team_alias ?? null,
      organizationId: row.organization_id ?? null,
      organizationAlias: row.organization_alias ?? null,
      keyDeleted: row.key_deleted ?? null,
      model: row.model,
      provider: row.provider ?? null,
      status: row.status,
      cost: parseDecimal(row.cost),
      totalTokens: BigInt(row.total_tokens || 0),
      promptTokens: BigInt(row.prompt_tokens || 0),
      completionTokens: BigInt(row.completion_tokens || 0),
      startMs: Date.parse(row.start_time),
      endMs: Date.parse(row.end_time),
      latencyMs: Number(row.latency_ms || 0),
      ttftMs: row.ttft_ms == null ? null : Number(row.ttft_ms),
      cacheHit: Boolean(row.cache_hit),
      retries: Number(row.retries || 0),
      overheadMs:
        row.litellm_overhead_ms == null ? null : Number(row.litellm_overhead_ms),
    };
  }

  function percentile(values, percent) {
    if (values.length === 0) return null;
    const sorted = [...values].sort((a, b) => a - b);
    const position = Math.ceil((sorted.length * percent) / 100);
    return sorted[Math.max(position - 1, 0)];
  }

  function average(values) {
    if (values.length === 0) return null;
    const total = values.reduce((sum, value) => sum + BigInt(value), 0n);
    const count = BigInt(values.length);
    return Number((total + count / 2n) / count);
  }

  function peakConcurrency(records) {
    const events = [];
    for (const record of records) {
      if (record.endMs > record.startMs) {
        events.push([record.startMs, 1]);
        events.push([record.endMs, -1]);
      }
    }
    events.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    let current = 0;
    let peak = 0;
    for (const [, delta] of events) {
      current = Math.max(current + delta, 0);
      peak = Math.max(peak, current);
    }
    return peak;
  }

  function computeMetrics(records) {
    const requests = records.length;
    const successful = records.filter(
      (record) => record.status.toLowerCase() === "success",
    ).length;
    const failed = requests - successful;
    const latencies = records.map((record) => record.latencyMs);
    const ttfts = records
      .map((record) => record.ttftMs)
      .filter((value) => value != null);
    const overheads = records
      .map((record) => record.overheadMs)
      .filter((value) => value != null);
    const cacheHits = records.filter((record) => record.cacheHit).length;
    return {
      requests,
      successful,
      failed,
      cost: records.reduce(
        (total, record) => addDecimal(total, record.cost),
        { coefficient: 0n, scale: 0 },
      ),
      totalTokens: records.reduce((sum, record) => sum + record.totalTokens, 0n),
      promptTokens: records.reduce((sum, record) => sum + record.promptTokens, 0n),
      completionTokens: records.reduce(
        (sum, record) => sum + record.completionTokens,
        0n,
      ),
      averageLatencyMs: average(latencies) ?? 0,
      p50LatencyMs: percentile(latencies, 50) ?? 0,
      p95LatencyMs: percentile(latencies, 95) ?? 0,
      p99LatencyMs: percentile(latencies, 99) ?? 0,
      maxLatencyMs: latencies.reduce((max, value) => Math.max(max, value), 0),
      p50TtftMs: percentile(ttfts, 50),
      p95TtftMs: percentile(ttfts, 95),
      failureNumerator: failed,
      cacheHits,
      retries: records.reduce((sum, record) => sum + record.retries, 0),
      averageOverheadMs: average(overheads),
      p95OverheadMs: percentile(overheads, 95),
      peakConcurrency: peakConcurrency(records),
    };
  }

  function groupRecords(records, keyOf) {
    const groups = new Map();
    for (const record of records) {
      const key = keyOf(record);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(record);
    }
    return groups;
  }

  function firstByRequestId(records) {
    return [...records].sort((a, b) =>
      a.requestId < b.requestId ? -1 : a.requestId > b.requestId ? 1 : 0,
    )[0];
  }

  function compareRanking(left, right) {
    const byCost = compareDecimal(right.metrics.cost, left.metrics.cost);
    if (byCost !== 0) return byCost;
    if (right.metrics.requests !== left.metrics.requests) {
      return right.metrics.requests - left.metrics.requests;
    }
    if (left.sortName !== right.sortName) {
      return left.sortName < right.sortName ? -1 : 1;
    }
    return left.internalKey < right.internalKey
      ? -1
      : left.internalKey > right.internalKey
        ? 1
        : 0;
  }

  function rankingRows(records, keyOf, describe) {
    const rows = [];
    for (const [internalKey, group] of groupRecords(records, keyOf)) {
      const first = firstByRequestId(group);
      rows.push({
        internalKey,
        ...describe(first),
        metrics: computeMetrics(group),
        records: group,
      });
    }
    rows.sort(compareRanking);
    rows.forEach((row, index) => {
      row.rank = index + 1;
    });
    return rows;
  }

  function userDisplay(record) {
    return record.userEmail || record.userId || "未識別使用者";
  }


  // 最近 N 筆請求（新到舊），供金鑰排行展開明細。
  function latestRequests(records, count = 5) {
    return [...records]
      .sort(
        (a, b) =>
          b.startMs - a.startMs ||
          (a.requestId < b.requestId ? -1 : a.requestId > b.requestId ? 1 : 0),
      )
      .slice(0, count);
  }

  // 使用者各模型統計：請求數、Token、費用、失敗/總請求等，依費用排序。
  function modelBreakdown(records) {
    const rows = [];
    for (const [model, group] of groupRecords(records, (r) => r.model)) {
      rows.push({
        model,
        provider: firstByRequestId(group).provider || "",
        metrics: computeMetrics(group),
        latestStartMs: Math.max(...group.map((r) => r.startMs)),
      });
    }
    rows.sort(
      (a, b) =>
        compareDecimal(b.metrics.cost, a.metrics.cost) ||
        b.metrics.requests - a.metrics.requests ||
        (a.model < b.model ? -1 : a.model > b.model ? 1 : 0),
    );
    return rows;
  }

  // 預設區間：「今天」＝報表結束日（報表時區）當天 00:00 到區間結束。
  function todayRange(info, boundStartMs, boundEndMs, timeZone) {
    const start = zonedTimeToUtc(`${info.end_day}T00:00`, timeZone);
    if (start == null || start < boundStartMs || start >= boundEndMs) {
      return [boundStartMs, boundEndMs];
    }
    return [start, boundEndMs];
  }

  // 自動更新後的新區間：快速區間跟著新邊界重算；自訂區間保留原時間，
  // 若原本結束時間就是舊區間結尾（跟著最新），延伸到新結尾。
  function rangeAfterRefresh(preset, startMs, endMs, oldBounds, newBounds, info, timeZone) {
    const [newStart, newEnd] = newBounds;
    switch (preset) {
      case "today":
      case "last-day":
        return todayRange(info, newStart, newEnd, timeZone);
      case "24h":
        return [Math.max(newEnd - DAY_MS, newStart), newEnd];
      case "7d":
        return [Math.max(newEnd - 7 * DAY_MS, newStart), newEnd];
      case "30d":
        return [Math.max(newEnd - 30 * DAY_MS, newStart), newEnd];
      case "all":
        return [newStart, newEnd];
      default: {
        const start = Math.max(startMs, newStart);
        const end = endMs >= oldBounds[1] ? newEnd : Math.min(endMs, newEnd);
        return start < end ? [start, end] : todayRange(info, newStart, newEnd, timeZone);
      }
    }
  }

  // Node 測試入口；瀏覽器中 module 不存在，直接往下初始化 DOM。
  if (typeof module !== "undefined" && module.exports) {
    module.exports = {
      parseDecimal,
      formatDecimal2,
      compareDecimal,
      formatPercent,
      formatInteger,
      utcToWallInput,
      zonedTimeToUtc,
      normalizeRecord,
      computeMetrics,
      latestRequests,
      modelBreakdown,
      todayRange,
      rangeAfterRefresh,
    };
    return;
  }

  // ---------- DOM 初始化 ----------

  const dataElement = document.querySelector("#report-data");
  let payload = null;
  try {
    payload = dataElement ? JSON.parse(dataElement.textContent) : null;
  } catch {
    payload = null;
  }
  if (!payload?.report) return;

  let info = payload.report.info;
  const slo = payload.slo;
  const timeZone = info.timezone;
  let boundStartMs = Date.parse(info.start_utc);
  let boundEndMs = Date.parse(info.end_utc);
  let allRecords = (payload.report.records || []).map(normalizeRecord);

  const state = {
    startMs: boundStartMs,
    endMs: boundEndMs,
    preset: "all",
    pageSize: 20,
    filter: "",
    pages: { keys: 1, users: 1, models: 1, slow: 1, records: 1 },
    sorts: {},
    expanded: { keys: new Set(), users: new Set() },
    rows: { keys: [], users: [], models: [], slow: [], records: [] },
  };

  const tabs = Array.from(document.querySelectorAll("[role='tab']"));
  const panels = Array.from(document.querySelectorAll("[role='tabpanel']"));
  const filter = document.querySelector("[data-table-filter]");
  const filterStatus = document.querySelector("[data-filter-status]");
  const timeStartInput = document.querySelector("[data-time-start]");
  const timeEndInput = document.querySelector("[data-time-end]");
  const timeSummary = document.querySelector("[data-time-summary]");
  const timeError = document.querySelector("[data-time-error]");
  const presetButtons = Array.from(document.querySelectorAll("[data-time-preset]"));
  const shiftButtons = Array.from(document.querySelectorAll("[data-time-shift]"));
  const pageSizeSelect = document.querySelector("[data-page-size]");
  const pageInfo = document.querySelector("[data-pagination-info]");
  const pagePrev = document.querySelector("[data-page-prev]");
  const pageNext = document.querySelector("[data-page-next]");
  const pageJump = document.querySelector("[data-page-jump]");
  const pageGo = document.querySelector("[data-page-go]");

  const panelKinds = {
    "panel-keys": "keys",
    "panel-users": "users",
    "panel-models": "models",
    "panel-slow": "slow",
    "panel-records": "records",
  };

  function activePanel() {
    return panels.find((panel) => !panel.hidden);
  }

  function activeKind() {
    const panel = activePanel();
    return panel ? panelKinds[panel.id] : "keys";
  }

  function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = text;
    return node;
  }

  function tokenBadge(value) {
    const formatted = formatInteger(value);
    if (value > TOKEN_DANGER_THRESHOLD) {
      const badge = element("span", "token-badge is-danger", formatted);
      badge.title = "超過 200M Tokens";
      return badge;
    }
    if (value > TOKEN_WARNING_THRESHOLD) {
      const badge = element("span", "token-badge is-warning", formatted);
      badge.title = "超過 100M Tokens";
      return badge;
    }
    return document.createTextNode(formatted);
  }

  // ---------- 總覽與 SLO ----------

  function renderOverview(metrics) {
    const grid = document.querySelector("[data-overview-grid]");
    if (!grid) return;
    const cards = [
      ["總成本", `$${formatDecimal2(metrics.cost)}`],
      ["請求數", formatInteger(metrics.requests)],
      ["總 Token", null],
      [
        "失敗率",
        formatPercent(metrics.failureNumerator, metrics.requests),
      ],
      ["P95 延遲", `${formatInteger(metrics.p95LatencyMs)} ms`],
      ["尖峰並行", String(metrics.peakConcurrency)],
    ];
    grid.replaceChildren(
      ...cards.map(([label, value]) => {
        const card = element(
          "article",
          label === "總 Token" ? "metric metric-tokens" : "metric",
        );
        card.append(element("span", "metric-label", label));
        const strong = element("strong", "metric-value");
        if (value == null) {
          strong.append(tokenBadge(metrics.totalTokens));
        } else {
          strong.textContent = value;
        }
        card.append(strong);
        return card;
      }),
    );
  }

  function sloCard(label, actualText, status, statusClass) {
    const card = element("article", "slo");
    const left = element("span");
    left.append(element("span", "slo-label", label));
    left.append(element("strong", null, actualText));
    card.append(left);
    card.append(element("span", statusClass, status));
    return card;
  }

  function latencySlo(label, actual, target) {
    const breached = actual >= target;
    const warning = !breached && actual >= LATENCY_WARNING_MS;
    return sloCard(
      label,
      `${formatInteger(actual)} ms / ${formatInteger(target)} ms`,
      breached ? "超標" : warning ? "警告" : "符合",
      breached ? "status is-breach" : warning ? "status is-warning" : "status",
    );
  }

  function renderSlo(metrics) {
    const grid = document.querySelector("[data-slo-grid]");
    if (!grid || !slo) return;
    const failureActual = {
      coefficient: percentScaled4(metrics.failureNumerator, metrics.requests),
      scale: 4,
    };
    const failureTarget = parseDecimal(slo.failure_rate_percent);
    const failureBreached = compareDecimal(failureActual, failureTarget) > 0;
    const overhead = metrics.p95OverheadMs ?? 0;
    const overheadBreached = overhead > slo.p95_litellm_overhead_ms;
    grid.replaceChildren(
      latencySlo("P95 延遲", metrics.p95LatencyMs, slo.p95_latency_ms),
      latencySlo("P95 TTFT", metrics.p95TtftMs ?? 0, slo.p95_ttft_ms),
      sloCard(
        "失敗率",
        `${formatPercent(metrics.failureNumerator, metrics.requests)} / ${formatDecimal2(failureTarget)}%`,
        failureBreached ? "超標" : "符合",
        failureBreached ? "status is-breach" : "status",
      ),
      sloCard(
        "P95 LiteLLM overhead",
        `${formatInteger(overhead)} ms / ${formatInteger(slo.p95_litellm_overhead_ms)} ms`,
        overheadBreached ? "超標" : "符合",
        overheadBreached ? "status is-breach" : "status",
      ),
    );
  }

  // ---------- 資料表列 ----------

  function metricCells(metrics) {
    const cells = [];
    const add = (sortValue, content) => cells.push({ sortValue, content });
    add(metrics.cost, `$${formatDecimal2(metrics.cost)}`);
    add(metrics.requests, formatInteger(metrics.requests));
    add(metrics.totalTokens, tokenBadge(metrics.totalTokens));
    add(
      percentScaled4(metrics.failureNumerator, metrics.requests),
      `${formatInteger(metrics.failureNumerator)}/${formatInteger(metrics.requests)} (${formatPercent(metrics.failureNumerator, metrics.requests)})`,
    );
    add(metrics.p95LatencyMs, formatInteger(metrics.p95LatencyMs));
    add(metrics.p95TtftMs ?? 0, formatInteger(metrics.p95TtftMs ?? 0));
    add(
      percentScaled4(metrics.cacheHits, metrics.requests),
      formatPercent(metrics.cacheHits, metrics.requests),
    );
    add(metrics.retries, formatInteger(metrics.retries));
    add(metrics.peakConcurrency, formatInteger(metrics.peakConcurrency));
    return cells;
  }

  function textCell(value, sortValue) {
    return { sortValue: sortValue ?? value, content: value };
  }

  function userCell(value) {
    if (value === DEFAULT_USER_ID) {
      return { sortValue: value, content: "預設", title: DEFAULT_USER_ID };
    }
    return textCell(value);
  }

  function requestIdCell(requestId) {
    const visible = [...requestId].slice(0, 8).join("");
    const shortened =
      [...requestId].length > 8 ? `${visible}…` : requestId;
    return {
      sortValue: requestId,
      content: shortened,
      className: "request-id-cell",
      copyRequestId: requestId,
      title: "雙擊複製完整 Request ID",
    };
  }

  function buildRows(records) {
    const keys = rankingRows(
      records,
      (record) => record.keyGroup,
      (first) => ({
        sortName: first.keyAlias,
        cells: [
          textCell(first.keyAlias),
          userCell(first.userEmail || first.userId || "未識別"),
          textCell(first.teamAlias || first.teamId || "未識別"),
        ],
        search:
          `${first.keyAlias} ${first.userEmail || ""} ${first.userId || ""} ${first.teamAlias || ""}`.toLowerCase(),
      }),
    );
    const users = rankingRows(
      records,
      (record) => record.userId || record.userEmail || "unidentified",
      (first) => ({
        sortName: userDisplay(first),
        cells: [userCell(userDisplay(first)), userCell(first.userId || "")],
        search:
          `${userDisplay(first)} ${first.userEmail || ""} ${first.userId || ""}`.toLowerCase(),
      }),
    );
    const models = rankingRows(
      records,
      (record) => record.model,
      (first) => ({
        sortName: first.model,
        cells: [textCell(first.model), textCell(first.provider || "")],
        search: `${first.model} ${first.provider || ""}`.toLowerCase(),
      }),
    );
    for (const row of keys) row.detail = "key-latest";
    for (const row of users) row.detail = "user-models";
    for (const row of [...keys, ...users, ...models]) {
      row.cells = [
        { sortValue: row.rank, content: String(row.rank) },
        ...row.cells,
        ...metricCells(row.metrics),
      ];
    }

    const slow = [...records]
      .sort(
        (a, b) =>
          b.latencyMs - a.latencyMs ||
          (a.requestId < b.requestId ? -1 : a.requestId > b.requestId ? 1 : 0),
      )
      .slice(0, 100)
      .map((record, index) => ({
        search:
          `${record.requestId} ${record.keyAlias} ${userDisplay(record)} ${record.model}`.toLowerCase(),
        cells: [
          { sortValue: index + 1, content: String(index + 1) },
          requestIdCell(record.requestId),
          textCell(new Date(record.startMs).toISOString(), record.startMs),
          textCell(record.keyAlias),
          userCell(userDisplay(record)),
          textCell(record.model),
          textCell(record.status),
          { sortValue: record.cost, content: `$${formatDecimal2(record.cost)}` },
          { sortValue: record.latencyMs, content: formatInteger(record.latencyMs) },
          {
            sortValue: record.ttftMs ?? 0,
            content: record.ttftMs == null ? "" : formatInteger(record.ttftMs),
          },
        ],
      }));

    const recordRows = [...records]
      .sort(
        (a, b) =>
          b.startMs - a.startMs ||
          (a.requestId < b.requestId ? -1 : a.requestId > b.requestId ? 1 : 0),
      )
      .map((record) => ({
        search:
          `${record.requestId} ${record.keyAlias} ${userDisplay(record)} ${record.model} ${record.status}`.toLowerCase(),
        cells: [
          textCell(formatZonedDateTime(record.startMs, timeZone), record.startMs),
          requestIdCell(record.requestId),
          textCell(record.keyAlias),
          userCell(userDisplay(record)),
          textCell(record.model),
          textCell(record.status),
          { sortValue: record.cost, content: `$${formatDecimal2(record.cost)}` },
          { sortValue: record.totalTokens, content: tokenBadge(record.totalTokens) },
          { sortValue: record.latencyMs, content: formatInteger(record.latencyMs) },
          {
            sortValue: record.ttftMs ?? 0,
            content: record.ttftMs == null ? "" : formatInteger(record.ttftMs),
          },
        ],
      }));

    return { keys, users, models, slow, records: recordRows };
  }

  function compareSortValues(left, right) {
    if (left && typeof left === "object" && "coefficient" in left) {
      return compareDecimal(left, right);
    }
    if (typeof left === "bigint" || typeof right === "bigint") {
      const a = BigInt(left);
      const b = BigInt(right);
      return a < b ? -1 : a > b ? 1 : 0;
    }
    if (typeof left === "number" && typeof right === "number") {
      return left - right;
    }
    return String(left).localeCompare(String(right), undefined, {
      numeric: true,
      sensitivity: "base",
    });
  }

  function visibleRows(kind) {
    let rows = state.rows[kind];
    if (state.filter) {
      rows = rows.filter((row) => row.search.includes(state.filter));
    }
    const sort = state.sorts[kind];
    if (sort) {
      rows = [...rows].sort((a, b) => {
        const comparison = compareSortValues(
          a.cells[sort.column]?.sortValue,
          b.cells[sort.column]?.sortValue,
        );
        return sort.ascending ? comparison : -comparison;
      });
    }
    return rows;
  }


  function detailTable(headers, rows) {
    const table = element("table", "detail-table");
    const thead = document.createElement("thead");
    const headRow = document.createElement("tr");
    for (const header of headers) headRow.append(element("th", null, header));
    thead.append(headRow);
    const tbody = document.createElement("tbody");
    for (const cells of rows) {
      const tr = document.createElement("tr");
      for (const cell of cells) {
        const td = document.createElement("td");
        if (typeof cell === "string") td.textContent = cell;
        else td.append(cell);
        tr.append(td);
      }
      tbody.append(tr);
    }
    table.append(thead, tbody);
    return table;
  }

  function detailRow(row, colspan) {
    const tr = element("tr", "detail-row");
    const td = document.createElement("td");
    td.colSpan = colspan;
    if (row.detail === "key-latest") {
      td.append(element("p", "detail-title", `最近 5 筆請求（目前區間共 ${formatInteger(row.metrics.requests)} 筆）`));
      td.append(
        detailTable(
          ["時間", "模型", "使用者", "狀態", "Token", "費用", "延遲 (ms)", "Request ID"],
          latestRequests(row.records, 5).map((record) => [
            formatZonedDateTime(record.startMs, timeZone),
            record.model,
            userDisplay(record),
            record.status,
            tokenBadge(record.totalTokens),
            `$${formatDecimal2(record.cost)}`,
            formatInteger(record.latencyMs),
            record.requestId,
          ]),
        ),
      );
    } else if (row.detail === "user-models") {
      td.append(element("p", "detail-title", "各模型使用統計（目前區間）"));
      td.append(
        detailTable(
          ["模型", "Provider", "請求數", "Token", "Prompt", "Completion", "費用", "失敗/總請求", "失敗率", "P95 延遲 (ms)", "最近請求"],
          modelBreakdown(row.records).map((item) => [
            item.model,
            item.provider,
            formatInteger(item.metrics.requests),
            tokenBadge(item.metrics.totalTokens),
            formatInteger(item.metrics.promptTokens),
            formatInteger(item.metrics.completionTokens),
            `$${formatDecimal2(item.metrics.cost)}`,
            `${formatInteger(item.metrics.failureNumerator)}/${formatInteger(item.metrics.requests)}`,
            formatPercent(item.metrics.failureNumerator, item.metrics.requests),
            formatInteger(item.metrics.p95LatencyMs),
            formatZonedDateTime(item.latestStartMs, timeZone),
          ]),
        ),
      );
    }
    tr.append(td);
    return tr;
  }

  function renderPanel(kind) {
    const panel = panels.find((item) => panelKinds[item.id] === kind);
    const body = panel?.querySelector("tbody");
    if (!body) return;
    const rows = visibleRows(kind);
    const totalPages =
      state.pageSize === "all"
        ? 1
        : Math.max(Math.ceil(rows.length / state.pageSize), 1);
    state.pages[kind] = Math.min(Math.max(state.pages[kind], 1), totalPages);
    const page = state.pages[kind];
    const pageRows =
      state.pageSize === "all"
        ? rows
        : rows.slice((page - 1) * state.pageSize, page * state.pageSize);

    if (pageRows.length === 0) {
      const tr = element("tr", "empty-row");
      const td = element("td", null, "此區間沒有資料");
      td.colSpan = panel.querySelectorAll("thead th").length || 1;
      tr.append(td);
      body.replaceChildren(tr);
    } else {
      const rendered = [];
      for (const row of pageRows) {
        const tr = document.createElement("tr");
        tr.dataset.search = row.search;
        const expanded =
          row.detail && state.expanded[kind]?.has(row.internalKey);
        row.cells.forEach((cell, cellIndex) => {
          const td = document.createElement("td");
          if (cell.className) td.className = cell.className;
          if (cell.title) td.title = cell.title;
          if (cell.copyRequestId) {
            td.dataset.copyRequestId = cell.copyRequestId;
          }
          if (row.detail && cellIndex === 1 && typeof cell.content === "string") {
            const button = element(
              "button",
              "expand-toggle",
              `${expanded ? "▾" : "▸"} ${cell.content}`,
            );
            button.type = "button";
            button.setAttribute("aria-expanded", String(Boolean(expanded)));
            button.title =
              row.detail === "key-latest"
                ? "展開此金鑰最近 5 筆請求"
                : "展開此使用者各模型統計";
            button.dataset.expandKind = kind;
            button.dataset.expandKey = row.internalKey;
            td.append(button);
          } else if (typeof cell.content === "string") {
            td.textContent = cell.content;
          } else {
            td.append(cell.content);
          }
          tr.append(td);
        });
        rendered.push(tr);
        if (expanded) {
          rendered.push(
            detailRow(row, panel.querySelectorAll("thead th").length || row.cells.length),
          );
        }
      }
      body.replaceChildren(...rendered);
    }

    if (kind === activeKind()) {
      const from = rows.length === 0 ? 0 : (page - 1) * (state.pageSize === "all" ? rows.length : state.pageSize) + 1;
      const to = state.pageSize === "all" ? rows.length : Math.min(page * state.pageSize, rows.length);
      if (filterStatus) {
        filterStatus.textContent = `顯示 ${from}–${to} / ${rows.length} 筆`;
      }
      if (pageInfo) {
        pageInfo.textContent = `第 ${page} / ${totalPages} 頁 · 共 ${formatInteger(rows.length)} 筆`;
      }
      if (pagePrev) pagePrev.disabled = page <= 1;
      if (pageNext) pageNext.disabled = page >= totalPages;
      if (pageJump) {
        pageJump.max = String(totalPages);
        pageJump.value = String(page);
      }
    }
  }

  function renderAllPanels() {
    for (const kind of Object.keys(state.rows)) {
      renderPanel(kind);
    }
  }

  // ---------- 時間切換 ----------

  function selectedRecords() {
    return allRecords.filter(
      (record) => record.startMs >= state.startMs && record.startMs < state.endMs,
    );
  }

  function rangeLabelText() {
    const start = utcToWallInput(state.startMs, timeZone).replace("T", " ");
    const end = utcToWallInput(state.endMs - MINUTE_MS, timeZone).replace("T", " ");
    return `${start} – ${end}`;
  }

  function syncTimeControls() {
    if (timeStartInput) {
      timeStartInput.value = utcToWallInput(state.startMs, timeZone);
    }
    if (timeEndInput) {
      timeEndInput.value = utcToWallInput(state.endMs - MINUTE_MS, timeZone);
    }
    for (const button of presetButtons) {
      button.classList.toggle(
        "is-active",
        button.dataset.timePreset === state.preset,
      );
    }
    for (const button of shiftButtons) {
      const direction = Number(button.dataset.timeShift);
      const shifted = shiftWindow(direction);
      button.disabled = !shifted;
    }
  }

  function applyTimeRange(startMs, endMs, preset, { updateUrl = true, preserveUi = false } = {}) {
    state.startMs = Math.max(startMs, boundStartMs);
    state.endMs = Math.min(endMs, boundEndMs);
    state.preset = preset;
    if (!preserveUi) {
      state.expanded.keys.clear();
      state.expanded.users.clear();
      for (const kind of Object.keys(state.pages)) state.pages[kind] = 1;
    }
    if (timeError) timeError.hidden = true;

    const records = selectedRecords();
    const metrics = computeMetrics(records);
    renderOverview(metrics);
    renderSlo(metrics);
    state.rows = buildRows(records);
    renderAllPanels();
    syncTimeControls();

    if (timeSummary) {
      timeSummary.textContent = `目前顯示 ${rangeLabelText()}（${timeZone}）· ${formatInteger(records.length)} 筆紀錄`;
    }
    const stamp = document.querySelector("[data-range-label]");
    if (stamp) stamp.textContent = rangeLabelText();
    const startUtc = document.querySelector("[data-range-start-utc]");
    const endUtc = document.querySelector("[data-range-end-utc]");
    const isoUtc = (ms) => new Date(ms).toISOString().replace(".000Z", "+00:00");
    if (startUtc) startUtc.textContent = isoUtc(state.startMs);
    if (endUtc) endUtc.textContent = isoUtc(state.endMs);
    document.title = `LiteLLM 每日脈動 · ${rangeLabelText()}`;
    saveUiState();

    if (updateUrl) {
      try {
        const url = new URL(window.location.href);
        url.searchParams.set(
          "from",
          utcToWallInput(state.startMs, timeZone),
        );
        url.searchParams.set(
          "to",
          utcToWallInput(state.endMs - MINUTE_MS, timeZone),
        );
        window.history.replaceState(null, "", url);
      } catch {
        // file:// 等環境可能不允許改寫網址，忽略即可。
      }
    }
  }

  function presetRange(preset) {
    switch (preset) {
      case "today":
      case "last-day":
        return todayRange(info, boundStartMs, boundEndMs, timeZone);
      case "24h":
        return [boundEndMs - DAY_MS, boundEndMs];
      case "7d":
        return [boundEndMs - 7 * DAY_MS, boundEndMs];
      case "30d":
        return [boundEndMs - 30 * DAY_MS, boundEndMs];
      default:
        return [boundStartMs, boundEndMs];
    }
  }

  // 把目前視窗依報表時區的曆日平移一天；超出報表區間時回傳 null。
  function shiftWindow(direction) {
    const startWall = utcToWallInput(state.startMs, timeZone);
    const endWall = utcToWallInput(state.endMs - MINUTE_MS, timeZone);
    const shiftDate = (wall) => {
      const [date, time] = wall.split("T");
      const [year, month, day] = date.split("-").map(Number);
      const shifted = new Date(Date.UTC(year, month - 1, day + direction));
      const shiftedDate = `${shifted.getUTCFullYear()}-${pad2(shifted.getUTCMonth() + 1)}-${pad2(shifted.getUTCDate())}`;
      return `${shiftedDate}T${time}`;
    };
    const startMs = zonedTimeToUtc(shiftDate(startWall), timeZone);
    const endMs =
      zonedTimeToUtc(shiftDate(endWall), timeZone) + MINUTE_MS;
    if (startMs == null || startMs < boundStartMs || endMs > boundEndMs) {
      return null;
    }
    return [startMs, endMs];
  }

  function applyManualTime() {
    const startMs = zonedTimeToUtc(timeStartInput?.value, timeZone);
    const endMinuteMs = zonedTimeToUtc(timeEndInput?.value, timeZone);
    const endMs = endMinuteMs == null ? null : endMinuteMs + MINUTE_MS;
    if (
      startMs == null ||
      endMs == null ||
      startMs >= endMs ||
      startMs < boundStartMs ||
      endMs > boundEndMs
    ) {
      if (timeError) {
        timeError.textContent =
          "開始時間必須早於結束時間，且兩者都要在報表區間內；目前顯示的資料未變更。";
        timeError.hidden = false;
      }
      return;
    }
    applyTimeRange(startMs, endMs, "custom");
  }

  presetButtons.forEach((button) => {
    button.addEventListener("click", () => {
      const [startMs, endMs] = presetRange(button.dataset.timePreset);
      applyTimeRange(startMs, endMs, button.dataset.timePreset);
    });
  });
  shiftButtons.forEach((button) => {
    button.addEventListener("click", () => {
      const shifted = shiftWindow(Number(button.dataset.timeShift));
      if (shifted) applyTimeRange(shifted[0], shifted[1], "custom");
    });
  });
  timeStartInput?.addEventListener("change", applyManualTime);
  timeEndInput?.addEventListener("change", applyManualTime);

  // ---------- 頁籤、篩選、排序、分頁 ----------

  function activateTab(tab, { preserveFilter = false } = {}) {
    const target = tab.getAttribute("aria-controls");
    tabs.forEach((item) => {
      const selected = item === tab;
      item.setAttribute("aria-selected", String(selected));
      item.tabIndex = selected ? 0 : -1;
    });
    panels.forEach((panel) => {
      panel.hidden = panel.id !== target;
    });
    if (filter) {
      if (!preserveFilter) {
        filter.value = "";
        state.filter = "";
      }
      filter.placeholder = tab.dataset.filterPlaceholder ?? "篩選目前資料表";
    }
    renderPanel(activeKind());
    saveUiState();
  }

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => activateTab(tab));
    tab.addEventListener("keydown", (event) => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      let next = index;
      if (event.key === "Home") {
        next = 0;
      } else if (event.key === "End") {
        next = tabs.length - 1;
      } else {
        const direction = event.key === "ArrowRight" ? 1 : -1;
        next = (index + direction + tabs.length) % tabs.length;
      }
      tabs[next].focus();
      activateTab(tabs[next]);
    });
  });

  filter?.addEventListener("input", () => {
    state.filter = filter.value.trim().toLocaleLowerCase();
    state.pages[activeKind()] = 1;
    renderPanel(activeKind());
    saveUiState();
  });

  document.querySelectorAll(".sort-button").forEach((button) => {
    button.addEventListener("click", () => {
      const panel = button.closest("[role='tabpanel']");
      const kind = panel ? panelKinds[panel.id] : null;
      if (!kind) return;
      const column = Number(button.dataset.column);
      const current = state.sorts[kind];
      const ascending = !(current?.column === column && current.ascending);
      state.sorts[kind] = { column, ascending };
      panel.querySelectorAll(".sort-button").forEach((item) => {
        item.removeAttribute("data-direction");
      });
      button.dataset.direction = ascending ? "asc" : "desc";
      state.pages[kind] = 1;
      renderPanel(kind);
      saveUiState();
    });
  });

  pageSizeSelect?.addEventListener("change", () => {
    state.pageSize =
      pageSizeSelect.value === "all" ? "all" : Number(pageSizeSelect.value);
    for (const kind of Object.keys(state.pages)) state.pages[kind] = 1;
    renderAllPanels();
    saveUiState();
  });
  pagePrev?.addEventListener("click", () => {
    const kind = activeKind();
    state.pages[kind] = Math.max(state.pages[kind] - 1, 1);
    renderPanel(kind);
    saveUiState();
  });
  pageNext?.addEventListener("click", () => {
    const kind = activeKind();
    state.pages[kind] += 1;
    renderPanel(kind);
    saveUiState();
  });
  function jumpToPage() {
    const kind = activeKind();
    const target = Number(pageJump?.value);
    if (Number.isFinite(target) && target >= 1) {
      state.pages[kind] = Math.floor(target);
      renderPanel(kind);
      saveUiState();
    }
  }
  pageGo?.addEventListener("click", jumpToPage);
  pageJump?.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      jumpToPage();
    }
  });

  document.addEventListener("click", (event) => {
    const button = event.target.closest?.(".expand-toggle");
    if (!button) return;
    const kind = button.dataset.expandKind;
    const key = button.dataset.expandKey;
    if (!state.expanded[kind]) return;
    if (state.expanded[kind].has(key)) state.expanded[kind].delete(key);
    else state.expanded[kind].add(key);
    renderPanel(kind);
    saveUiState();
  });

  // ---------- Request ID 複製 ----------

  function legacyCopy(value) {
    const textarea = document.createElement("textarea");
    textarea.value = value;
    textarea.setAttribute("readonly", "");
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.select();
    try {
      return document.execCommand("copy");
    } catch {
      return false;
    } finally {
      textarea.remove();
    }
  }

  async function copyRequestId(cell) {
    const value = cell.dataset.copyRequestId;
    if (!value) return;
    let copied = false;
    if (navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(value);
        copied = true;
      } catch {
        copied = false;
      }
    }
    if (!copied) copied = legacyCopy(value);
    if (!copied) return;
    const originalTitle = cell.title;
    cell.dataset.copyStatus = "copied";
    cell.title = "已複製完整 Request ID";
    window.setTimeout(() => {
      delete cell.dataset.copyStatus;
      cell.title = originalTitle;
    }, 1500);
  }

  document.addEventListener("dblclick", (event) => {
    const cell = event.target.closest?.("[data-copy-request-id]");
    if (!cell) return;
    event.preventDefault();
    void copyRequestId(cell);
  });


  // ---------- UI 狀態保存/還原（重新整理不切換畫面） ----------

  const UI_STATE_KEY = "litellm-reporter-ui-v1";

  function saveUiState() {
    try {
      const activeTab = tabs.find(
        (tab) => tab.getAttribute("aria-selected") === "true",
      );
      window.sessionStorage.setItem(
        UI_STATE_KEY,
        JSON.stringify({
          preset: state.preset,
          startWall: utcToWallInput(state.startMs, timeZone),
          endWall: utcToWallInput(state.endMs - MINUTE_MS, timeZone),
          tabId: activeTab?.id ?? null,
          filter: state.filter,
          pageSize: state.pageSize,
          pages: state.pages,
          sorts: state.sorts,
          expanded: {
            keys: [...state.expanded.keys],
            users: [...state.expanded.users],
          },
          scrollY: window.scrollY,
        }),
      );
    } catch {
      // sessionStorage 不可用時略過，不影響報表本身。
    }
  }

  function loadUiState() {
    try {
      const raw = window.sessionStorage.getItem(UI_STATE_KEY);
      return raw ? JSON.parse(raw) : null;
    } catch {
      return null;
    }
  }

  let scrollSaveTimer = null;
  window.addEventListener(
    "scroll",
    () => {
      if (scrollSaveTimer) return;
      scrollSaveTimer = window.setTimeout(() => {
        scrollSaveTimer = null;
        saveUiState();
      }, 250);
    },
    { passive: true },
  );
  window.addEventListener("beforeunload", saveUiState);

  // ---------- 自動更新：原地換資料，不重新載入頁面 ----------

  let refreshInFlight = false;

  async function refreshInPlace() {
    if (refreshInFlight || document.hidden) return;
    refreshInFlight = true;
    try {
      const response = await fetch(window.location.pathname, {
        cache: "no-store",
        headers: { accept: "text/html" },
      });
      if (!response.ok) return;
      const doc = new DOMParser().parseFromString(
        await response.text(),
        "text/html",
      );
      const nextData = doc.querySelector("#report-data");
      if (!nextData) return;
      const nextPayload = JSON.parse(nextData.textContent);
      const nextInfo = nextPayload?.report?.info;
      if (!nextInfo || nextInfo.generated_at === info.generated_at) return;

      const oldBounds = [boundStartMs, boundEndMs];
      info = nextInfo;
      boundStartMs = Date.parse(info.start_utc);
      boundEndMs = Date.parse(info.end_utc);
      allRecords = (nextPayload.report.records || []).map(normalizeRecord);

      const nextFooter = doc.querySelector(".footer > span:last-child");
      const footer = document.querySelector(".footer > span:last-child");
      if (nextFooter && footer) footer.textContent = nextFooter.textContent;
      for (const input of [timeStartInput, timeEndInput]) {
        if (!input) continue;
        input.min = utcToWallInput(boundStartMs, timeZone);
        input.max = utcToWallInput(boundEndMs - MINUTE_MS, timeZone);
      }

      const [startMs, endMs] = rangeAfterRefresh(
        state.preset,
        state.startMs,
        state.endMs,
        oldBounds,
        [boundStartMs, boundEndMs],
        info,
        timeZone,
      );
      // preserveUi：頁籤、篩選、排序、分頁、展開與捲動位置都不動。
      applyTimeRange(startMs, endMs, state.preset, { preserveUi: true });
    } catch {
      // 更新失敗就保留目前畫面，下一輪再試。
    } finally {
      refreshInFlight = false;
    }
  }

  function startAutoRefresh() {
    // 部署包裝應使用專用 meta；舊版 http-equiv refresh 在部分瀏覽器
    // 即使移除元素也取消不了已排程的重新載入，所以不要再產生它。
    const meta =
      document.querySelector('meta[name="litellm-reporter-refresh"]') ||
      document.querySelector('meta[http-equiv="refresh" i]');
    if (!meta) return;
    const seconds = Number.parseInt(meta.getAttribute("content") || "", 10);
    if (!Number.isFinite(seconds) || seconds < 30) return;
    if (!/^https?:$/.test(window.location.protocol)) return;
    // 改由 JS 原地更新，移除 meta refresh 避免整頁重新載入切換畫面。
    meta.remove();
    window.setInterval(refreshInPlace, seconds * 1000);
  }

  // ---------- 初始區間（支援 ?from=...&to=... 深連結） ----------

  const savedUi = loadUiState();

  function wallRange(startWall, endWall) {
    const startMs = zonedTimeToUtc(startWall, timeZone);
    const endMinuteMs = zonedTimeToUtc(endWall, timeZone);
    if (
      startMs == null ||
      endMinuteMs == null ||
      startMs >= endMinuteMs + MINUTE_MS ||
      startMs < boundStartMs ||
      endMinuteMs + MINUTE_MS > boundEndMs
    ) {
      return null;
    }
    return [startMs, endMinuteMs + MINUTE_MS];
  }

  function initialRange() {
    try {
      const params = new URLSearchParams(window.location.search);
      const from = params.get("from");
      const to = params.get("to");
      if (from && to) {
        const range = wallRange(from, to);
        if (range) {
          // 網址與上次操作相同時沿用上次的快速區間種類，否則視為自訂深連結。
          const preset =
            savedUi && savedUi.startWall === from && savedUi.endWall === to
              ? savedUi.preset
              : "custom";
          return [...range, preset];
        }
      }
    } catch {
      // 網址解析失敗時往下用保存狀態或預設區間。
    }
    if (savedUi?.startWall && savedUi?.endWall) {
      const range = wallRange(savedUi.startWall, savedUi.endWall);
      if (range) return [...range, savedUi.preset || "custom"];
    }
    const [startMs, endMs] = todayRange(info, boundStartMs, boundEndMs, timeZone);
    return [startMs, endMs, "today"];
  }

  // 還原上次的頁籤、篩選、排序、分頁、展開與每頁筆數。
  if (savedUi) {
    if (savedUi.pageSize) {
      state.pageSize = savedUi.pageSize;
      if (pageSizeSelect) pageSizeSelect.value = String(savedUi.pageSize);
    }
    if (savedUi.pages) Object.assign(state.pages, savedUi.pages);
    if (savedUi.sorts) state.sorts = savedUi.sorts;
    if (savedUi.expanded) {
      state.expanded.keys = new Set(savedUi.expanded.keys || []);
      state.expanded.users = new Set(savedUi.expanded.users || []);
    }
    if (typeof savedUi.filter === "string") {
      state.filter = savedUi.filter;
      if (filter) filter.value = savedUi.filter;
    }
    const savedTab = tabs.find((tab) => tab.id === savedUi.tabId);
    if (savedTab) activateTab(savedTab, { preserveFilter: true });
  }

  const [initialStart, initialEnd, initialPreset] = initialRange();
  applyTimeRange(initialStart, initialEnd, initialPreset, {
    updateUrl: false,
    preserveUi: Boolean(savedUi),
  });
  if (savedUi?.scrollY) {
    window.requestAnimationFrame(() =>
      window.scrollTo(0, savedUi.scrollY),
    );
  }
  startAutoRefresh();
})();
