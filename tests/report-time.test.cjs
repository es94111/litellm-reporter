"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const report = require("../assets/report.js");

function record(overrides = {}) {
  return report.normalizeRecord({
    request_id: "req-1",
    key_group: "key-1",
    key_alias: "alias-a",
    user_id: "user-1",
    user_email: "student@example.com",
    model: "model-a",
    status: "success",
    cost: "0.1",
    total_tokens: 100,
    prompt_tokens: 60,
    completion_tokens: 40,
    start_time: "2026-07-23T00:00:00Z",
    end_time: "2026-07-23T00:00:02Z",
    latency_ms: 2000,
    ttft_ms: 250,
    cache_hit: false,
    retries: 1,
    litellm_overhead_ms: 10,
    ...overrides,
  });
}

test("牆鐘時間與 UTC 依報表時區互轉", () => {
  const start = report.zonedTimeToUtc("2026-07-23T00:00", "Asia/Taipei");
  assert.equal(new Date(start).toISOString(), "2026-07-22T16:00:00.000Z");
  assert.equal(report.utcToWallInput(start, "Asia/Taipei"), "2026-07-23T00:00");
});

test("夏令時間切換日的邊界正確", () => {
  const springStart = report.zonedTimeToUtc(
    "2026-03-08T00:00",
    "America/New_York",
  );
  const springEnd = report.zonedTimeToUtc(
    "2026-03-09T00:00",
    "America/New_York",
  );
  assert.equal((springEnd - springStart) / 3_600_000, 23);

  const autumnStart = report.zonedTimeToUtc(
    "2026-11-01T00:00",
    "America/New_York",
  );
  const autumnEnd = report.zonedTimeToUtc(
    "2026-11-02T00:00",
    "America/New_York",
  );
  assert.equal((autumnEnd - autumnStart) / 3_600_000, 25);
});

test("無效牆鐘時間回傳 null", () => {
  assert.equal(report.zonedTimeToUtc("", "Asia/Taipei"), null);
  assert.equal(report.zonedTimeToUtc("2026/07/23", "Asia/Taipei"), null);
});

test("Decimal 成本以 BigInt 精確加總並四捨五入顯示", () => {
  const metrics = report.computeMetrics([
    record({ cost: "0.1" }),
    record({ request_id: "req-2", cost: "0.2" }),
    record({ request_id: "req-3", cost: "0.005" }),
  ]);
  assert.equal(report.formatDecimal2(metrics.cost), "0.31");
  assert.equal(report.formatDecimal2(report.parseDecimal("2.675")), "2.68");
  assert.equal(report.formatDecimal2(report.parseDecimal("-1.005")), "-1.01");
  assert.equal(
    report.compareDecimal(
      report.parseDecimal("0.30000000000000004"),
      report.parseDecimal("0.3"),
    ),
    1,
  );
});

test("彙總定義與 Rust 端一致：百分位、失敗率、尖峰並行", () => {
  const metrics = report.computeMetrics([
    record({ request_id: "req-1", latency_ms: 2000 }),
    record({
      request_id: "req-2",
      latency_ms: 4000,
      start_time: "2026-07-23T00:00:01Z",
      end_time: "2026-07-23T00:00:05Z",
      status: "failure",
      cache_hit: true,
    }),
    record({
      request_id: "req-3",
      latency_ms: 1000,
      start_time: "2026-07-23T00:00:03Z",
      end_time: "2026-07-23T00:00:04Z",
    }),
  ]);
  assert.equal(metrics.requests, 3);
  assert.equal(metrics.failed, 1);
  assert.equal(report.formatPercent(metrics.failureNumerator, metrics.requests), "33.33%");
  assert.equal(report.formatPercent(metrics.cacheHits, metrics.requests), "33.33%");
  assert.equal(metrics.p50LatencyMs, 2000);
  assert.equal(metrics.p95LatencyMs, 4000);
  assert.equal(metrics.averageLatencyMs, 2333);
  assert.equal(metrics.peakConcurrency, 2);
  assert.equal(metrics.totalTokens, 300n);
  assert.equal(report.formatInteger(1234567), "1,234,567");
});

test("空區間彙總為零", () => {
  const metrics = report.computeMetrics([]);
  assert.equal(metrics.requests, 0);
  assert.equal(report.formatDecimal2(metrics.cost), "0.00");
  assert.equal(report.formatPercent(0, 0), "0.00%");
  assert.equal(metrics.p95TtftMs, null);
});

test("預設區間是今天（報表結束日當天）", () => {
  const info = { end_day: "2026-12-16" };
  const boundStart = report.zonedTimeToUtc("2026-11-17T00:00", "Asia/Taipei");
  const boundEnd = report.zonedTimeToUtc("2026-12-17T00:00", "Asia/Taipei");
  const [start, end] = report.todayRange(info, boundStart, boundEnd, "Asia/Taipei");
  assert.equal(report.utcToWallInput(start, "Asia/Taipei"), "2026-12-16T00:00");
  assert.equal(end, boundEnd);
});

test("金鑰最近 5 筆請求依時間新到舊", () => {
  const records = Array.from({ length: 8 }, (_, i) =>
    record({
      request_id: `req-${i}`,
      model: `model-${i}`,
      start_time: `2026-07-23T0${i}:00:00Z`,
      end_time: `2026-07-23T0${i}:00:02Z`,
    }),
  );
  const latest = report.latestRequests(records, 5);
  assert.deepEqual(
    latest.map((r) => r.requestId),
    ["req-7", "req-6", "req-5", "req-4", "req-3"],
  );
});

test("使用者各模型統計含請求數、Token、費用與失敗數", () => {
  const rows = report.modelBreakdown([
    record({ request_id: "a1", model: "model-a", cost: "0.30" }),
    record({ request_id: "a2", model: "model-a", cost: "0.10", status: "failure" }),
    record({ request_id: "b1", model: "model-b", cost: "0.50", total_tokens: 300 }),
  ]);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].model, "model-b");
  assert.equal(rows[1].model, "model-a");
  assert.equal(rows[1].metrics.requests, 2);
  assert.equal(rows[1].metrics.failed, 1);
  assert.equal(rows[1].metrics.totalTokens, 200n);
  assert.equal(report.formatDecimal2(rows[1].metrics.cost), "0.40");
});

test("自動更新後區間不切換：今天跟著新邊界、自訂保留原時間", () => {
  const tz = "Asia/Taipei";
  const day = 86_400_000;
  const oldBounds = [
    report.zonedTimeToUtc("2026-11-17T00:00", tz),
    report.zonedTimeToUtc("2026-12-17T00:00", tz),
  ];
  const newBounds = [oldBounds[0] + day, oldBounds[1] + day];
  const info = { end_day: "2026-12-17" };
  const today = report.rangeAfterRefresh(
    "today", oldBounds[1] - day, oldBounds[1], oldBounds, newBounds, info, tz,
  );
  assert.equal(report.utcToWallInput(today[0], tz), "2026-12-17T00:00");
  assert.equal(today[1], newBounds[1]);

  const customStart = report.zonedTimeToUtc("2026-12-10T08:00", tz);
  const customEnd = report.zonedTimeToUtc("2026-12-12T08:00", tz);
  assert.deepEqual(
    report.rangeAfterRefresh("custom", customStart, customEnd, oldBounds, newBounds, info, tz),
    [customStart, customEnd],
  );
  // 自訂結束時間原本跟著最新時，延伸到新結尾。
  assert.deepEqual(
    report.rangeAfterRefresh("custom", customStart, oldBounds[1], oldBounds, newBounds, info, tz),
    [customStart, newBounds[1]],
  );
});
