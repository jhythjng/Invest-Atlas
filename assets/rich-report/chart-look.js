"use strict";

// How a chart looks inside a post: the app's colours and typeface, text that
// follows the post's text size, Korean dates, and room worked out from the
// size of that text. Whatever the author set in the chart stays as written,
// except that text sizes are scaled from the 12 px they are written for.
const AtlasChartLook = (() => {
  // Checked for colour-blind separation and contrast on the app's surfaces;
  // the order matters, neighbours are the pairs that stay apart.
  const palettes = {
    light: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"],
    dark: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"],
  };
  const ramps = {light: ["#e3effc", "#8dbef2", "#257de0", "#0f4a8f"], dark: ["#1b2c42", "#23558f", "#338ced", "#a9d2ff"]};
  const months = Array.from({length: 12}, (_, i) => (i + 1) + "월");
  const korean = {
    time: {
      month: months, monthAbbr: months,
      dayOfWeek: ["일요일", "월요일", "화요일", "수요일", "목요일", "금요일", "토요일"],
      dayOfWeekAbbr: ["일", "월", "화", "수", "목", "금", "토"],
    },
    legend: {selector: {all: "모두", inverse: "반전"}},
    toolbox: {
      brush: {title: {rect: "사각형 선택", polygon: "올가미 선택", lineX: "가로 선택", lineY: "세로 선택", keep: "선택 유지", clear: "선택 해제"}},
      dataView: {title: "차트 데이터 보기", lang: ["차트 데이터", "닫기", "새로고침"]},
      dataZoom: {title: {zoom: "영역 확대", back: "확대 되돌리기"}},
      magicType: {title: {line: "선 그래프로", bar: "막대그래프로", stack: "쌓아 보기", tiled: "나란히 보기"}},
      restore: {title: "처음 상태로"},
      saveAsImage: {title: "차트 이미지 저장", lang: ["오른쪽 단추를 눌러 저장하세요"]},
    },
    series: {typeNames: {
      pie: "원그래프", bar: "막대그래프", line: "선 그래프", scatter: "산점도", effectScatter: "강조 산점도",
      radar: "방사형 차트", tree: "트리", treemap: "트리맵", boxplot: "상자 그림", candlestick: "봉 차트",
      k: "봉 차트", heatmap: "히트맵", map: "지도", parallel: "평행 좌표", lines: "선", graph: "관계도",
      sankey: "흐름도", funnel: "깔때기 차트", gauge: "게이지", pictorialBar: "그림 막대", themeRiver: "주제 흐름",
      sunburst: "선버스트", custom: "사용자 차트", chart: "차트",
    }},
    aria: {
      general: {withTitle: "\"{title}\"에 관한 차트입니다.", withoutTitle: "차트입니다."},
      series: {
        single: {prefix: "", withName: " 종류는 {seriesType}, 이름은 {seriesName}입니다.", withoutName: " 종류는 {seriesType}입니다."},
        multiple: {
          prefix: " 계열은 {seriesCount}개입니다.",
          withName: " {seriesId}번째 계열은 {seriesName}, {seriesType}입니다.",
          withoutName: " {seriesId}번째 계열은 {seriesType}입니다.",
          separator: {middle: "", end: ""},
        },
      },
      data: {
        allData: " 자료: ", partialData: " 처음 {displayCnt}개 자료: ",
        withName: "{name} {value}", withoutName: "{value}", separator: {middle: ", ", end: ". "},
      },
    },
  };

  /** The size of labels in a chart for a post set at `size`. */
  const labelSize = size => Math.max(12, Math.min(22, Math.round(size * .83)));

  function theme({dark, size, family, colors, up, down}) {
    const {surface, subtle, ink, muted, border} = colors;
    const text = (color = muted, extra = {}) => ({color, fontSize: size, fontFamily: family, ...extra});
    const axis = () => ({
      axisLine: {lineStyle: {color: border}}, axisTick: {show: false},
      axisLabel: {...text(), hideOverlap: true, margin: Math.round(size * .7)},
      nameTextStyle: text(), splitLine: {lineStyle: {color: border, width: 1}},
      splitArea: {show: false}, minorSplitLine: {lineStyle: {color: border}},
    });
    const values = {...axis(), axisLine: {show: false, lineStyle: {color: border}}};
    const names = {...axis(), axisLine: {show: true, lineStyle: {color: muted}}, splitLine: {show: false, lineStyle: {color: border}}};
    const label = {...text(ink), textBorderWidth: 0};
    const quiet = {lineStyle: {color: muted}};
    return {
      darkMode: dark, color: palettes[dark ? "dark" : "light"], backgroundColor: "transparent",
      textStyle: {color: ink, fontFamily: family, fontSize: size},
      title: {left: 14, top: 8, textStyle: text(ink, {fontSize: Math.round(size * 1.25), fontWeight: 600}), subtextStyle: text()},
      legend: {textStyle: text(ink), itemGap: Math.round(size * 1.4), itemWidth: Math.round(size * 1.3), itemHeight: Math.round(size * .75),
        inactiveColor: border, pageIconColor: ink, pageIconInactiveColor: border, pageTextStyle: text()},
      tooltip: {backgroundColor: subtle, borderColor: border, borderWidth: 1, padding: [8, 12], textStyle: text(ink),
        axisPointer: {lineStyle: {color: muted}, crossStyle: {color: muted}, label: {backgroundColor: border, color: ink, fontSize: size}}},
      categoryAxis: names, timeAxis: names, valueAxis: values, logAxis: values,
      parallel: {lineStyle: {width: 2, opacity: .8}},
      radar: {axisName: text(ink), axisLine: {lineStyle: {color: border}}, splitLine: {lineStyle: {color: border}}, splitArea: {show: false}},
      polar: {}, angleAxis: axis(), radiusAxis: axis(), parallelAxis: {...axis(), axisLine: {show: true, lineStyle: {color: muted}}},
      visualMap: {textStyle: text(), inRange: {color: ramps[dark ? "dark" : "light"]}},
      dataZoom: {borderColor: "transparent", backgroundColor: subtle, fillerColor: dark ? "#ffffff14" : "#00000010",
        dataBackground: {...quiet, areaStyle: {color: muted, opacity: .12}}, selectedDataBackground: {...quiet, areaStyle: {color: muted, opacity: .2}},
        handleStyle: {color: surface, borderColor: muted}, moveHandleStyle: {color: border}, moveHandleSize: 5, textStyle: text()},
      timeline: {label: text(), lineStyle: {color: border}, controlStyle: {color: muted, borderColor: muted}, checkpointStyle: {color: ink}},
      toolbox: {iconStyle: {borderColor: muted}, emphasis: {iconStyle: {borderColor: ink, textFill: ink}}},
      line: {symbol: "circle", symbolSize: 7, lineStyle: {width: 2.5}, label},
      bar: {barMaxWidth: Math.round(size * 3.6), barGap: "10%", label},
      pie: {label, itemStyle: {borderColor: surface, borderWidth: 2}, percentPrecision: 1},
      scatter: {symbolSize: 11, label}, effectScatter: {symbolSize: 11, label},
      candlestick: {barMaxWidth: size * 3, itemStyle: {color: up, borderColor: up, color0: down, borderColor0: down}},
      boxplot: {itemStyle: {color: subtle, borderColor: palettes[dark ? "dark" : "light"][0]}},
      heatmap: {itemStyle: {borderColor: surface, borderWidth: 2}},
      treemap: {itemStyle: {borderColor: surface, gapWidth: 2}, label: {fontSize: size, fontFamily: family}, breadcrumb: {itemStyle: {color: subtle, textStyle: text(ink)}}},
      sunburst: {itemStyle: {borderColor: surface}, label: {fontSize: size, fontFamily: family}},
      funnel: {label, itemStyle: {borderColor: surface, borderWidth: 2}},
      sankey: {label, lineStyle: {opacity: .35}}, graph: {label, lineStyle: {color: muted}}, tree: {label},
      gauge: {axisLabel: text(), title: text(), detail: {color: ink, fontSize: Math.round(size * 2), fontFamily: family},
        axisLine: {lineStyle: {color: [[1, border]]}}, splitLine: {lineStyle: {color: muted}}, axisTick: {lineStyle: {color: muted}}},
    };
  }

  /** Text sizes written in the chart, for 12 px labels, follow the post. */
  function scaleText(value, size) {
    if (!value || typeof value !== "object") return;
    if (Array.isArray(value)) {
      if (typeof value[0] === "object" || value.some(item => item && typeof item === "object")) value.forEach(item => scaleText(item, size));
      return;
    }
    if (Number.isFinite(value.fontSize)) {
      const next = Math.round(Math.max(size * .9, value.fontSize * size / 12));
      if (Number.isFinite(value.lineHeight)) value.lineHeight = Math.round(value.lineHeight * next / value.fontSize);
      value.fontSize = next;
    }
    for (const [key, item] of Object.entries(value)) if (key !== "source") scaleText(item, size);
  }

  /** A copy of the options with every label in one typeface. */
  function setFace(value, family) {
    if (Array.isArray(value)) return value.map(item => setFace(item, family));
    if (!value || Object.getPrototypeOf(value) !== Object.prototype) return value;
    return Object.fromEntries(Object.entries(value).map(([key, item]) =>
      [key, key === "fontFamily" ? family : key === "source" ? item : setFace(item, family)]));
  }

  /** The chart's one title, to be set as the head of its frame. */
  function takeTitle(options, root) {
    if (options.options || options.media || options.timeline || Array.isArray(root.title) && root.title.length !== 1) return null;
    const title = [root.title].flat()[0];
    if (!title || title.show === false || typeof title.text !== "string" || !title.text.trim()) return null;
    const plain = value => typeof value === "string" ? value.replace(/\{[^{}|]+\|([^{}]*)\}/g, "$1").replace(/\s*\n\s*/g, " ").trim() : "";
    delete root.title;
    return {text: plain(title.text), subtext: plain(title.subtext)};
  }

  const length = item => Array.isArray(item?.data) ? item.data.length : 0;
  function points(root, series) {
    return Math.max(0, ...[root.xAxis, root.yAxis].flat().map(length), ...series.map(length),
      ...[root.dataset].flat().map(item => Array.isArray(item?.source) ? item.source.length - 1 : 0));
  }

  /** Marks and labels the author left to the renderer. */
  function marks(root, series, count) {
    const plain = item => item.label === undefined && item.labelLayout === undefined;
    const pies = series.length > 0 && series.every(item => item.type === "pie");
    for (const item of series) {
      if (item.type === "line") item.showSymbol ??= count <= 24;
      if (item.type === "bar" && !item.stack) item.itemStyle = {borderRadius: 2, ...item.itemStyle};
      // Nodes with no places of their own stand in a circle, by name.
      if (item.type === "graph" && item.layout === undefined && ![item.data ?? item.nodes].flat().some(node => node?.x != null)) {
        item.layout = "circular";
        if (plain(item)) item.label = {show: true, position: "right"};
      }
      if (item.type === "pie" && plain(item)) item.label = {formatter: "{b}  {d}%"};
    }
    // A round chart fills its frame's height, leaving a line for its labels.
    for (const radar of [root.radar].flat()) if (radar && !radar.center) radar.radius ??= "72%";
    if (pies && series.length === 1 && !series[0].center && !["left", "right", "top", "bottom"].some(side => side in series[0])) series[0].radius ??= "70%";
    const only = series.length === 1 ? series[0] : null;
    if (only?.type === "bar" && count <= 12 && plain(only) && only.coordinateSystem !== "polar" && !only.stack && !root.dataset) {
      only.label = {show: true, position: "outside"};
    }
    // The values stand in the cells while there is room to read them.
    const cells = series.find(item => item.type === "heatmap");
    if (cells && plain(cells) && series.length === 1 && Array.isArray(cells.data) && cells.data.length <= 120) {
      cells.label = {show: true, color: "#ffffff", textBorderColor: "#00000090", textBorderWidth: 2};
    }
    // Room past the longest bar for its value.
    const beside = only?.type === "bar" && only.label?.show && only.label.position === "outside";
    return {pies, beside};
  }

  /** The room around the plot, from the size of the text that stands in it. */
  function grid(root, {size, title, legend, slider, vertical, beside}) {
    const axes = key => [root[key]].flat().filter(Boolean);
    const [bottom] = axes("xAxis");
    if (bottom?.name && bottom.nameLocation === undefined) {
      bottom.nameLocation = "middle";
      bottom.nameGap ??= Math.round(size * 2.1);
    }
    // One set of grid lines, the first scale's.
    axes("yAxis").slice(1).forEach(axis => {
      if (axis.type && axis.type !== "value") return;
      axis.splitLine ??= {show: false};
    });
    // The colour scale lies under the plot when the author gave it no place.
    let scale = 0;
    for (const map of axes("visualMap")) {
      if (map.show === false || map.type === "piecewise" || map.pieces || map.orient || ["left", "right", "top", "bottom"].some(side => side in map)) continue;
      Object.assign(map, {orient: "horizontal", left: "center", bottom: 10, itemWidth: 12, itemHeight: 180, text: map.text ?? [String(map.max ?? ""), String(map.min ?? "")]});
      scale = size + 22;
    }
    const named = axes("yAxis").some(axis => axis.name && ["end", undefined].includes(axis.nameLocation));
    const top = (title ? size * 2.6 : 0) + (legend ? size * 2.1 : 0) + (named ? size * 2.2 : size * .8) + 8;
    return {
      left: 14, right: vertical ? 40 : beside && bottom?.type === "value" ? size * 4 : 22, top: Math.round(top),
      bottom: Math.round((bottom?.name && bottom.nameLocation === "middle" ? size * 1.7 : 0) + (slider ? 42 : 12) + scale),
      containLabel: true,
    };
  }

  return {palettes, korean, labelSize, theme, scaleText, setFace, takeTitle, points, marks, grid};
})();

if (typeof module !== "undefined") module.exports = AtlasChartLook;
