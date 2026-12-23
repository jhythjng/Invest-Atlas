"use strict";

const AtlasVisualLayout = (() => {
  function ratio(value) {
    if (typeof value === "string") {
      const parts = /^\s*(\d+(?:\.\d+)?)\s*[:/]\s*(\d+(?:\.\d+)?)\s*$/.exec(value);
      if (!parts) return undefined;
      value = Number(parts[1]) / Number(parts[2]);
    }
    return typeof value === "number" && Number.isFinite(value) ? value : undefined;
  }

  function kind(root, series) {
    const types = series.map(item => item?.type);
    if (types.includes("heatmap")) return "heatmap";
    if (types.length && types.every(type => type === "pie" || type === "ring")) return "pie";
    if (types.some(type => type === "candlestick") ||
        types.includes("line") && [root.xAxis].flat().some(axis => axis?.type === "time")) return "time";
    if (types.some(type => ["scatter", "effectScatter"].includes(type))) return "scatter";
    if (types.some(type => ["bar", "pictorialBar", "waterfall"].includes(type))) {
      return [root.yAxis].flat().some(axis => axis?.type === "category") ? "horizontalBar" : "bar";
    }
    return types.includes("line") ? "line" : "other";
  }

  function plan(policy, root, series, dimensions = {}) {
    const type = kind(root, series);
    const [width, defaultHeight] = policy.charts[type];
    let height = defaultHeight;
    if (type === "horizontalBar") {
      const rows = Math.max(0, ...[root.yAxis].flat().map(axis => axis?.data?.length ?? 0),
        ...series.map(item => item?.data?.length ?? 0));
      const {rowHeight, surround, heightLimit} = policy.horizontalRows;
      height = Math.min(heightLimit, Math.max(defaultHeight, rows * rowHeight + surround));
    }
    const nativeRatio = dimensions.ratio ??
        (dimensions.width && dimensions.height ? dimensions.width / dimensions.height : width / height);
    const preferredWidth = dimensions.width ?? (dimensions.height ? dimensions.height * nativeRatio : width);
    // A chart whose width the author did not set is as wide as the text.
    const rows = type === "horizontalBar" ? height : undefined;
    return {type, ratio: nativeRatio, width: Math.min(policy.bounds.chartWidth[1], preferredWidth),
      explicit: Boolean(dimensions.width || dimensions.height || dimensions.ratio),
      column: dimensions.width ? undefined : {
        ratio: dimensions.ratio ?? policy.column[type] ?? policy.column.other,
        height: dimensions.height ?? (dimensions.ratio ? undefined : rows),
      }};
  }

  /** Where a chart that fills the text column stands: its share of the
      column, its shape, and a fixed height for rows of bars. */
  function column(chart, preferences, display = {}) {
    const chosen = ratio(display.ratio);
    return {
      scale: display.fit ? 10 : (display.scale ?? preferences.chartScale) / 100,
      ratio: chosen ?? chart.column.ratio,
      height: chosen || display.fit ? undefined : chart.column.height,
      free: Boolean(chosen || display.fit),
    };
  }

  function size(policy, chart, preferences, display = {}) {
    const scale = display.scale ?? preferences.chartScale;
    const maximum = display.fit ? policy.bounds.chartWidth[1]
      : chart.explicit ? policy.bounds.chartWidth[1] : preferences.chartMaximum;
    const aspect = ratio(display.ratio) ?? chart.ratio;
    const preferred = display.fit ? maximum : chart.width * scale / 100;
    return {
      ratio: aspect,
      width: Math.round(Math.min(preferred, maximum, policy.bounds.chartHeight[1] * aspect)),
    };
  }

  return {ratio, plan, size, column};
})();

if (typeof module !== "undefined") module.exports = AtlasVisualLayout;
